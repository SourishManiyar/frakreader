//! Settings that must be in the environment before the program starts.
//!
//! **OpenGL or Vulkan.** OpenGL needs less memory with a paper open and draws the same
//! pixels, so it comes first and Vulkan is the fallback. Iced
//! takes this choice only from the environment, and a program can open its event loop
//! only once.
//!
//! **Returning memory.** Once a large block has been freed, glibc keeps blocks of that
//! size for itself instead of returning them to the system. Tiles come and go all the
//! time, and this costs about 10 MB. A fixed threshold turns it off.
//!
//! So the program replaces itself with a copy that has the variables set, and again with
//! the next backend if the first one fails to start. This takes about 2 ms.

use std::ffi::OsStr;

/// Read by Iced. A value set by the user always wins.
const BACKEND: &str = "WGPU_BACKEND";
/// Read by Iced. Without it, Iced would fall back to drawing in software, which leaves the
/// pages blank.
const RENDERER: &str = "ICED_BACKEND";
/// Read by glibc. Blocks from this size on go back to the system when they are freed.
const MALLOC: (&str, &str) = ("MALLOC_MMAP_THRESHOLD_", "65536");
/// Set by us: the backend we chose, or [`USER`]. Tells the copy that it is one.
const OURS: &str = "FRAKREADER_GRAPHICS";
const USER: &str = "user";

const ORDER: [&str; 2] = ["gl", "vulkan"];

/// The next backend to try after `tried`, if the choice is ours.
fn next(tried: &OsStr) -> Option<&'static str> {
    let tried = ORDER.iter().position(|name| tried == *name)?;
    ORDER.get(tried + 1).copied()
}

/// What is missing, if there is no desktop to open a window on, as over a network.
#[cfg(target_os = "linux")]
pub fn no_desktop() -> Option<&'static str> {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    let any = ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
        .into_iter()
        .any(is_set);
    (!any).then_some("frakreader needs a desktop: neither WAYLAND_DISPLAY nor DISPLAY is set")
}

#[cfg(not(target_os = "linux"))]
pub fn no_desktop() -> Option<&'static str> {
    None
}

/// Restarts the program with our settings, unless this is the restarted copy. Returns
/// only then, or if restarting failed, which leaves the choices to Iced and glibc.
pub fn prepare() {
    if std::env::var_os(OURS).is_none() {
        let chosen = std::env::var_os(BACKEND).is_some();
        restart(if chosen { None } else { Some(ORDER[0]) });
    }
}

/// Restarts the program with the next backend after one failed to start. Returns if there
/// is none left, or if the user made the choice.
pub fn try_next_backend() {
    if let Some(backend) = std::env::var_os(OURS).and_then(|tried| next(&tried)) {
        restart(Some(backend));
    }
}

/// Programs started from here must not get the settings meant for this one: a browser
/// would then draw with our choice of graphics backend.
pub fn remove_our_settings(command: &mut std::process::Command) {
    let Some(ours) = std::env::var_os(OURS) else {
        return;
    };
    command.env_remove(OURS);
    let mut remove = |name: &str, value: &OsStr| {
        if std::env::var_os(name).is_some_and(|current| current == value) {
            command.env_remove(name);
        }
    };
    remove(MALLOC.0, OsStr::new(MALLOC.1));
    if ours != USER {
        remove(RENDERER, OsStr::new("wgpu"));
        remove(BACKEND, &ours);
    }
}

#[cfg(unix)]
fn restart(backend: Option<&str>) {
    use std::os::unix::process::CommandExt;

    let mut args = std::env::args_os();
    let (Ok(program), Some(name)) = (std::env::current_exe(), args.next()) else {
        return;
    };
    let mut command = std::process::Command::new(program);
    command.arg0(name).args(args);
    command.env(OURS, backend.unwrap_or(USER));
    let mut default = |name: &str, value: &str| {
        if std::env::var_os(name).is_none() {
            command.env(name, value);
        }
    };
    default(MALLOC.0, MALLOC.1);
    if let Some(backend) = backend {
        default(RENDERER, "wgpu");
        command.env(BACKEND, backend);
    }
    let error = command.exec();
    eprintln!("could not restart with the right settings: {error}");
}

#[cfg(not(unix))]
fn restart(_backend: Option<&str>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vulkan_follows_opengl_and_the_users_choice_is_final() {
        assert_eq!(next(OsStr::new("gl")), Some("vulkan"));
        assert_eq!(next(OsStr::new("vulkan")), None);
        assert_eq!(next(OsStr::new(USER)), None);
    }
}
