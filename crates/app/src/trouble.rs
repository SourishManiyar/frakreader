//! What to do when something goes wrong: where to report it, and in which words.
//!
//! A report says where in the program it was, never what the program was working on. The message of an
//! error may hold words of a paper, so it is left out. Nothing is sent: the user copies it.

use std::fs;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::brand;

/// In the folder with what is saved, until the next start.
const NAME: &str = "trouble.txt";

/// Where it was the last time, if anything was.
static LAST: OnceLock<String> = OnceLock::new();

/// A place in the source, without the folder in which the program was built.
fn short(place: &str) -> &str {
    let place = place
        .rsplit_once("/registry/src/")
        .map_or(place, |(_, own)| own);
    place.rfind("crates/").map_or(place, |at| &place[at..])
}

/// What to say in a report about the program and the computer.
fn about(session: Option<&str>, desktop: Option<&str>) -> String {
    let mut line = format!("{} {}", brand::NAME, brand::version());
    let system = [
        Some(std::env::consts::OS),
        Some(std::env::consts::ARCH),
        session,
        desktop,
    ];
    for part in system.into_iter().flatten().filter(|part| !part.is_empty()) {
        line += ", ";
        line += part;
    }
    line
}

/// The line that a report should have.
pub fn line() -> String {
    let [session, desktop] =
        ["XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP"].map(|name| std::env::var(name).ok());
    let line = about(session.as_deref(), desktop.as_deref());
    match LAST.get() {
        Some(place) => format!("{line}, trouble at {place}"),
        None => line,
    }
}

/// What to say in the window after a start, if the last one ended in trouble.
pub fn notice() -> Option<String> {
    LAST.get().map(|_| {
        format!(
            "{} had trouble the last time. Please report it: the settings say how, under About.",
            brand::NAME
        )
    })
}

/// Only what looks as we have written it.
fn read(folder: &Path) -> Option<String> {
    let place = fs::read_to_string(folder.join(NAME)).ok()?;
    let _ = fs::remove_file(folder.join(NAME));
    let is_place = |c: char| c.is_ascii_alphanumeric() || "/._-:".contains(c);
    let place = place.trim();
    (!place.is_empty() && place.len() < 300 && place.chars().all(is_place)).then(|| place.into())
}

fn note(info: &PanicHookInfo<'_>, folder: Option<&Path>) {
    let place = info
        .location()
        .map_or_else(String::new, |at| format!("{}:{}", at.file(), at.line()));
    let place = short(&place);
    eprintln!(
        "Something went wrong in {} at {place}.\nPlease report it at {}, with this line and what you \
         did before:\n  {}, trouble at {place}",
        brand::NAME,
        brand::REPORT,
        about(None, None)
    );
    if let Some(folder) = folder.filter(|folder| folder.is_dir()) {
        let _ = fs::write(folder.join(NAME), place);
    }
}

/// From now on what goes wrong is noted. `folder` is the one with what is saved, if there is one.
pub fn watch(folder: Option<PathBuf>) {
    if let Some(place) = folder.as_deref().and_then(read) {
        let _ = LAST.set(place);
    }
    std::panic::set_hook(Box::new(move |info| note(info, folder.as_deref())));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_where_it_was_and_nothing_else() {
        for (place, wanted) in [
            ("crates/app/src/main.rs:7", "crates/app/src/main.rs:7"),
            (
                "/home/me/frakreader/crates/pdf/src/raw.rs:9",
                "crates/pdf/src/raw.rs:9",
            ),
            (
                "/root/.cargo/registry/src/index-1/iced-0.14.0/src/a.rs:1",
                "index-1/iced-0.14.0/src/a.rs:1",
            ),
        ] {
            assert_eq!(short(place), wanted);
        }
        let line = about(Some("wayland"), Some("KDE"));
        assert!(
            line.starts_with("frakreader ") && line.ends_with(", wayland, KDE"),
            "{line}"
        );
    }

    #[test]
    fn it_is_read_once_and_only_if_it_is_a_place() {
        let folder =
            std::env::temp_dir().join(format!("frakreader-trouble-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(NAME);
        assert_eq!(read(&folder), None);
        fs::write(&file, "crates/app/src/main.rs:7\n").unwrap();
        assert_eq!(read(&folder).as_deref(), Some("crates/app/src/main.rs:7"));
        assert!(!file.exists());
        for bad in ["", "Theorem 2.1 says", &"a".repeat(999)] {
            fs::write(&file, bad).unwrap();
            assert_eq!(read(&folder), None);
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
