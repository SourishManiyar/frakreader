//! What the app asks of the desktop. Everything here depends on the platform.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use frakreader_model::WebAddress;

/// Lets the user choose files in the desktop's own dialog, which starts in this folder.
/// Gives an empty list if the user cancels, and nothing if no dialog can be shown.
pub async fn choose_files(folder: Option<PathBuf>) -> Option<Vec<PathBuf>> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Open")
        // The portal tells capitals from small letters.
        .add_filter("PDF", &["pdf", "PDF"])
        .add_filter("All files", &["*"]);
    if let Some(folder) = folder {
        dialog = dialog.set_directory(folder);
    }
    let files = dialog.pick_files().await?;
    let paths = files.iter().map(|file| file.path().to_owned());
    // `zenity`, which is used without a portal, gives an empty name on cancelling.
    Some(paths.filter(|path| !path.as_os_str().is_empty()).collect())
}

/// Lets the user name a copy of a paper in the desktop's own dialog. Gives nothing in the
/// answer if the user cancels, and no answer if no dialog can be shown.
pub async fn name_copy(paper: PathBuf) -> Option<Option<PathBuf>> {
    let name = paper.file_stem().unwrap_or_default().to_string_lossy();
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Save a copy")
        .set_file_name(format!("{name} (highlights).pdf"))
        .add_filter("PDF", &["pdf", "PDF"]);
    if let Some(folder) = paper.parent() {
        dialog = dialog.set_directory(folder);
    }
    // It does not tell a dialog that was cancelled from one that could not be shown.
    let file = dialog.save_file().await;
    let file = file.map(|file| file.path().to_owned());
    Some(
        file.filter(|path| !path.as_os_str().is_empty())
            .map(with_ending),
    )
}

/// Some dialogs leave it to the program to add the ending.
fn with_ending(path: PathBuf) -> PathBuf {
    match path.extension() {
        Some(ending) if ending.eq_ignore_ascii_case("pdf") => path,
        _ => {
            let mut name = path.into_os_string();
            name.push(".pdf");
            name.into()
        }
    }
}

/// Hands a PDF to the desktop's own print dialog, as it is, and waits until that is closed.
/// `Ok` also if the user cancels. The dialog closes if the app does.
pub async fn print(file: PathBuf, title: String) -> Result<(), String> {
    let (done, answer) = iced::futures::channel::oneshot::channel();
    let thread = std::thread::Builder::new().name("print".into());
    thread
        .spawn(move || done.send(print_and_wait(&file, &title)))
        .map_err(|error| error.to_string())?;
    answer
        .await
        .unwrap_or_else(|_| Err("it ended unexpectedly".into()))
}

/// Asks the portal, <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Print.html>.
#[cfg(target_os = "linux")]
fn print_and_wait(file: &Path, title: &str) -> Result<(), String> {
    use std::sync::mpsc;
    use std::time::Duration;

    use dbus::arg::{PropMap, Variant};
    use dbus::{blocking::Connection, message::MatchRule};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    enum Heard {
        Answer(dbus::Path<'static>, u32),
        Gone,
    }

    let file = std::fs::File::open(file).map_err(|error| error.to_string())?;
    let ask = || -> Result<u32, dbus::Error> {
        let bus = Connection::new_session()?;
        let (heard, hear) = mpsc::channel();
        // Before asking, so that no answer can be missed.
        let gone = heard.clone();
        bus.add_match(
            MatchRule::new_signal("org.freedesktop.portal.Request", "Response"),
            move |(code,): (u32,), _, message| {
                if let Some(path) = message.path() {
                    let _ = heard.send(Heard::Answer(path.into_static(), code));
                }
                true
            },
        )?;
        bus.add_match(
            MatchRule::new_signal("org.freedesktop.DBus", "NameOwnerChanged"),
            move |(name, _, owner): (String, String, String), _, _| {
                if name == PORTAL && owner.is_empty() {
                    let _ = gone.send(Heard::Gone);
                }
                true
            },
        )?;
        let path = "/org/freedesktop/portal/desktop";
        // The portal may have to be started first.
        let portal = bus.with_proxy(PORTAL, path, Duration::from_secs(25));
        let token = Variant(Box::new("frakreader".to_owned()) as Box<dyn dbus::arg::RefArg>);
        let options = PropMap::from([("handle_token".to_owned(), token)]);
        // The first is the window the dialog belongs to. Iced does not give its name.
        let arguments = ("", title, file, options);
        let (request,): (dbus::Path<'static>,) =
            portal.method_call("org.freedesktop.portal.Print", "Print", arguments)?;
        loop {
            while let Ok(heard) = hear.try_recv() {
                match heard {
                    Heard::Answer(path, code) if path == request => return Ok(code),
                    Heard::Answer(..) => {}
                    Heard::Gone => return Ok(2),
                }
            }
            bus.process(Duration::from_secs(60))?;
        }
    };
    match ask() {
        // Printed, or cancelled by the user.
        Ok(0 | 1) => Ok(()),
        Ok(_) => Err("the print dialog ended without printing".into()),
        Err(error) => Err(match error.name() {
            Some(
                "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.UnknownMethod"
                | "org.freedesktop.DBus.Error.UnknownInterface",
            ) => "it needs xdg-desktop-portal, with the part for your desktop".into(),
            _ => error.message().unwrap_or("no answer").to_owned(),
        }),
    }
}

#[cfg(not(target_os = "linux"))]
fn print_and_wait(_file: &Path, _title: &str) -> Result<(), String> {
    Err("it is not supported on this system yet".into())
}

/// Puts text where Ctrl+V finds it.
pub fn copy<Message: Send + 'static>(text: String) -> iced::Task<Message> {
    iced::clipboard::write(text)
}

/// Puts selected text where the middle button of the mouse finds it. Only X11 and Wayland
/// have such a place.
pub fn copy_selected<Message: Send + 'static>(text: String) -> iced::Task<Message> {
    if cfg!(target_os = "linux") {
        iced::clipboard::write_primary(text)
    } else {
        iced::Task::none()
    }
}

/// The name of the font the desktop uses for its own windows, if it says so. GNOME and
/// the desktops made from it do. This starts another program, so not on the UI thread.
#[cfg(target_os = "linux")]
pub fn interface_font() -> Option<String> {
    let mut command = Command::new("gsettings");
    command.args(["get", "org.gnome.desktop.interface", "font-name"]);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let output = command.output().ok()?;
    font_family(&String::from_utf8(output.stdout).ok()?)
}

#[cfg(not(target_os = "linux"))]
pub fn interface_font() -> Option<String> {
    None
}

/// Whether the desktop lets things move, if it says so. As above, this starts another program.
#[cfg(target_os = "linux")]
pub fn moves() -> Option<bool> {
    let mut command = Command::new("gsettings");
    command.args(["get", "org.gnome.desktop.interface", "enable-animations"]);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    let output = command.output().ok()?;
    yes_or_no(&String::from_utf8(output.stdout).ok()?)
}

#[cfg(not(target_os = "linux"))]
pub fn moves() -> Option<bool> {
    None
}

#[cfg(target_os = "linux")]
fn yes_or_no(answer: &str) -> Option<bool> {
    answer.trim().parse().ok()
}

/// The family in a description such as `'Ubuntu Sans Bold 11'`.
#[cfg(target_os = "linux")]
fn font_family(description: &str) -> Option<String> {
    const STYLES: [&str; 8] = [
        "Light",
        "Regular",
        "Medium",
        "Semi-Bold",
        "Bold",
        "Italic",
        "Oblique",
        "Condensed",
    ];
    let description = description.trim().trim_matches('\'').replace(',', " ");
    let mut words: Vec<&str> = description.split_whitespace().collect();
    if words.last()?.parse::<f32>().is_ok() {
        words.pop();
    }
    while words.len() > 1 && words.last().is_some_and(|word| STYLES.contains(word)) {
        words.pop();
    }
    (!words.is_empty()).then(|| words.join(" "))
}

/// In the folder for the data of all programs.
#[cfg(unix)]
const FOLDER: &str = "frakreader";

/// The folder for what the app remembers, if the user has one. It may not exist yet.
#[cfg(unix)]
pub fn data_folder() -> Option<PathBuf> {
    let set = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    data_folder_in(set, std::env::home_dir().as_deref())
}

/// The rules of the XDG base directory specification: a relative path is to be ignored.
#[cfg(unix)]
fn data_folder_in(set: Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    let base = set.filter(|path| path.is_absolute());
    let base = base.or_else(|| Some(home?.join(".local/share")))?;
    Some(base.join(FOLDER))
}

#[cfg(not(unix))]
pub fn data_folder() -> Option<PathBuf> {
    None
}

/// The addresses that a test would have opened.
#[cfg(test)]
pub mod opened {
    use std::cell::RefCell;

    use frakreader_model::WebAddress;

    thread_local! {
        static OPENED: RefCell<Vec<WebAddress>> = const { RefCell::new(Vec::new()) };
    }

    pub fn note(address: &WebAddress) {
        OPENED.with_borrow_mut(|opened| opened.push(address.clone()));
    }

    pub fn take() -> Vec<String> {
        let opened = OPENED.take();
        opened.iter().map(|a| a.as_str().to_owned()).collect()
    }
}

/// Never starts a browser from a test.
#[cfg(test)]
pub fn open(address: &WebAddress) -> std::io::Result<()> {
    opened::note(address);
    Ok(())
}

/// Opens an address in the user's web browser or mail program. Returns at once.
#[cfg(all(target_os = "linux", not(test)))]
pub fn open(address: &WebAddress) -> std::io::Result<()> {
    let mut command = command(address);
    let mut child = command.spawn()?;
    // Without this a finished child stays in the process table until the app quits.
    std::thread::Builder::new()
        .name("browser".into())
        .stack_size(64 * 1024)
        .spawn(move || child.wait())?;
    Ok(())
}

/// No shell is involved, so nothing in the address is interpreted.
#[cfg(target_os = "linux")]
fn command(address: &WebAddress) -> Command {
    let mut command = Command::new("xdg-open");
    command.arg(address.as_str());
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::startup::remove_our_settings(&mut command);
    command
}

#[cfg(not(any(target_os = "linux", test)))]
pub fn open(_address: &WebAddress) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_follows_the_xdg_rules() {
        let home = Some(Path::new("/home/me"));
        let folder = |set: Option<&str>, home| data_folder_in(set.map(PathBuf::from), home);
        let default = Some(PathBuf::from("/home/me/.local/share/frakreader"));
        assert_eq!(folder(None, home), default);
        assert_eq!(folder(Some(""), home), default);
        assert_eq!(folder(Some("relative"), home), default);
        assert_eq!(folder(Some("/data"), home), Some("/data/frakreader".into()));
        assert_eq!(folder(Some("/data"), None), Some("/data/frakreader".into()));
        assert_eq!(folder(None, None), None);
    }

    #[test]
    fn the_family_is_taken_from_the_description_of_a_font() {
        let family = |text| font_family(text);
        assert_eq!(family("'Ubuntu Sans 11'\n"), Some("Ubuntu Sans".into()));
        assert_eq!(
            family("'Cantarell Bold Italic 10.5'"),
            Some("Cantarell".into())
        );
        assert_eq!(family("'Medium'"), Some("Medium".into()));
        assert_eq!(family("''"), None);
        assert_eq!(family(""), None);
    }

    #[test]
    fn the_desktop_says_whether_things_move() {
        assert_eq!(yes_or_no("true\n"), Some(true));
        assert_eq!(yes_or_no("false\n"), Some(false));
        assert_eq!(yes_or_no("No such schema\n"), None);
    }

    #[test]
    fn an_address_is_one_argument_whatever_is_in_it() {
        let address = WebAddress::new("https://a.org/?x=1&y=$(z);'\" w").unwrap();
        let command = command(&address);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["https://a.org/?x=1&y=$(z);'\" w"]);
    }
}
