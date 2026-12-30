//! Puts a new file in the place of an old one, or next to it as a copy, so that whatever
//! goes wrong the old one is still there, whole.
//!
//! The new one is written under another name in the same folder. Only when it is complete,
//! has been checked and is on the disk does it take the place of the old one, in one step.
//! If the app is stopped before that, the unfinished file stays behind. The next time it is
//! used again.

use std::ffi::OsString;
use std::fs::{self, File, Metadata};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use frakreader_model::FileStamp;

/// Why nothing was saved. The old file is as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Another program has changed the file since it was opened.
    Changed,
    /// The file must not be written.
    ReadOnly,
    /// It belongs to somebody else, and the new one would not.
    Owner,
    Other(String),
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Other(match error.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "the disk is full".into(),
            ErrorKind::PermissionDenied => "the folder cannot be written".into(),
            _ => error.to_string(),
        })
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Changed => write!(f, "another program has changed it since it was opened"),
            Self::ReadOnly => write!(f, "it is read-only"),
            Self::Owner => write!(f, "it belongs to somebody else"),
            Self::Other(why) => write!(f, "{why}"),
        }
    }
}

/// The file itself, where a symbolic link leads to it. One that does not exist yet is in the
/// folder where it is going to be.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let folder = path
                .parent()
                .filter(|folder| !folder.as_os_str().is_empty());
            let folder = fs::canonicalize(folder.unwrap_or(Path::new(".")))?;
            let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
            Ok(folder.join(name))
        }
        other => other,
    }
}

/// A name in the same folder for something unfinished.
fn unfinished_name(path: &Path, what: &str) -> PathBuf {
    let mut name = OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(format!(".frakreader-{what}"));
    path.with_file_name(name)
}

/// A file that is removed again unless it is kept.
pub struct Unfinished {
    pub path: PathBuf,
    /// It is locked as long as this is open, so that two windows do not use it at once.
    file: File,
    keep: bool,
}

impl Unfinished {
    /// For something that will be at this path. Nobody else can read it yet.
    pub fn new(path: &Path, what: &str) -> Result<Self, Problem> {
        let path = unfinished_name(path, what);
        let mut options = File::options();
        options.read(true).write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = match options.clone().create_new(true).open(&path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                // It was left behind. Something else of that name is not touched.
                if !fs::symlink_metadata(&path)?.is_file() {
                    return Err(error.into());
                }
                options.open(&path)?
            }
            other => other?,
        };
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                return Err(Problem::Other("it is just being saved".into()));
            }
            // Some file systems have no locks.
            Err(fs::TryLockError::Error(_)) => {}
        }
        let new = Self {
            path,
            file,
            keep: false,
        };
        new.file.set_len(0)?;
        Ok(new)
    }

    pub fn file(&self) -> io::Result<File> {
        self.file.try_clone()
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Gives a file the permissions of another one, and its owner.
#[cfg(unix)]
fn like(file: &File, old: &Metadata) -> Result<(), Problem> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};

    let now = file.metadata()?;
    if (now.uid(), now.gid()) != (old.uid(), old.gid())
        && fchown(file, Some(old.uid()), Some(old.gid())).is_err()
    {
        return Err(Problem::Owner);
    }
    let mode = old.permissions().mode();
    if now.permissions().mode() != mode {
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn like(file: &File, old: &Metadata) -> Result<(), Problem> {
    Ok(file.set_permissions(old.permissions())?)
}

/// Writes a file and puts it at `path`.
///
/// - `expected` is what the file there must be like, before and after. Without it, there is
///   either no file yet or the user wants to replace it.
/// - `model` gives the permissions if there is no file yet.
/// - `write` gets the empty file and its path, and has to check what it has written.
/// - `finish` is told what the file will be like, just before it is put into its place.
pub fn replace<T>(
    path: &Path,
    expected: Option<FileStamp>,
    model: &Path,
    write: impl FnOnce(&Path, File) -> Result<(), Problem>,
    finish: impl FnOnce(&Path, FileStamp) -> Result<T, Problem>,
) -> Result<(PathBuf, FileStamp, T), Problem> {
    let path = real_path(path)?;
    let is_expected = || expected.is_none() || FileStamp::of(&path) == expected;
    if !is_expected() {
        return Err(Problem::Changed);
    }
    let exists = path.exists();
    if exists && let Err(error) = File::options().write(true).open(&path) {
        return Err(match error.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Problem::ReadOnly,
            _ => error.into(),
        });
    }
    let mut new = Unfinished::new(&path, "saving")?;
    write(&new.path, new.file()?)?;
    if exists {
        like(&new.file, &fs::metadata(&path)?)?;
    } else if let Ok(model) = fs::metadata(model) {
        // The folder may give it to another group, which is as it should be.
        new.file.set_permissions(model.permissions())?;
    }
    new.file.sync_all()?;
    let gone = || Problem::Other("the new file is gone".into());
    let stamp = FileStamp::of(&new.path).ok_or_else(gone)?;
    let finished = finish(&new.path, stamp)?;
    if !is_expected() {
        return Err(Problem::Changed);
    }
    fs::rename(&new.path, &path)?;
    new.keep = true;
    // So that the change of names is on the disk as well.
    if let Some(folder) = path.parent().and_then(|folder| File::open(folder).ok()) {
        let _ = folder.sync_all();
    }
    Ok((path, stamp, finished))
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("frakreader-rep-{}-{name}", std::process::id()));
        let _ = fs::set_permissions(&folder, fs::Permissions::from_mode(0o700));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn put(path: &Path, expected: Option<FileStamp>) -> Result<PathBuf, Problem> {
        let write = |_: &Path, mut file: File| Ok(file.write_all(b"new")?);
        let finish = |unfinished: &Path, stamp: FileStamp| {
            assert_eq!(FileStamp::of(unfinished), Some(stamp));
            Ok(())
        };
        let (path, stamp, ()) = replace(path, expected, path, write, finish)?;
        assert_eq!(FileStamp::of(&path), Some(stamp), "it was known before");
        Ok(path)
    }

    /// What is in the folder, with its contents.
    fn files(folder: &Path) -> Vec<(String, String)> {
        let files = fs::read_dir(folder).unwrap().map(|file| {
            let file = file.unwrap();
            let name = file.file_name().into_string().unwrap();
            (name, fs::read_to_string(file.path()).unwrap_or_default())
        });
        let mut files: Vec<_> = files.collect();
        files.sort();
        files
    }

    fn is(name: &str, content: &str) -> (String, String) {
        (name.into(), content.into())
    }

    #[test]
    fn the_new_file_takes_the_place_of_the_old_one_with_its_permissions() {
        let folder = folder("place");
        let file = folder.join("a.pdf");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let inside = folder.join("links");
        fs::create_dir(&inside).unwrap();
        let link = inside.join("link.pdf");
        symlink("../a.pdf", &link).unwrap();
        // Through a link: that stays a link.
        let path = put(&link, FileStamp::of(&file)).unwrap();
        assert_eq!(path, fs::canonicalize(&file).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(mode(&file), 0o640);
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        fs::remove_file(link).unwrap();
        fs::remove_dir(inside).unwrap();
        assert_eq!(files(&folder), [is("a.pdf", "new")]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn whatever_goes_wrong_the_old_file_stays() {
        let folder = folder("wrong");
        let file = folder.join("a.pdf");
        fs::write(&file, "old").unwrap();
        let stamp = FileStamp::of(&file);
        let full = |_: &Path, mut file: File| {
            file.write_all(b"ne")?;
            Err(io::Error::from(ErrorKind::StorageFull).into())
        };
        let error = replace(&file, stamp, &file, full, |_, _| Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "the disk is full");
        let good = |_: &Path, mut file: File| Ok(file.write_all(b"new")?);
        let refuse = |_: &Path, _| Err::<(), _>(Problem::Other("no".into()));
        assert!(replace(&file, stamp, &file, good, refuse).is_err());
        // Another program is faster.
        let meanwhile = |_: &Path, _| {
            fs::write(&file, "from another program")?;
            Ok(())
        };
        let changed = replace(&file, stamp, &file, good, meanwhile);
        assert_eq!(changed.unwrap_err(), Problem::Changed);
        assert_eq!(files(&folder), [is("a.pdf", "from another program")]);
        assert_eq!(put(&file, stamp), Err(Problem::Changed));
        assert_eq!(files(&folder), [is("a.pdf", "from another program")]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_must_not_be_written_is_not() {
        let folder = folder("read-only");
        let file = folder.join("a.pdf");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        assert_eq!(put(&file, None), Err(Problem::ReadOnly));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let error = put(&file, None).unwrap_err();
        assert_eq!(error.to_string(), "the folder cannot be written");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(files(&folder), [is("a.pdf", "old")]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_was_left_behind_is_used_again_and_nothing_else_is_touched() {
        let folder = folder("left");
        let file = folder.join("a.pdf");
        fs::write(&file, "old").unwrap();
        let left = folder.join(".a.pdf.frakreader-saving");
        fs::write(&left, "half of something that was long").unwrap();
        put(&file, None).unwrap();
        assert_eq!(files(&folder), [is("a.pdf", "new")]);
        // Another window is saving it.
        let other = Unfinished::new(&file, "saving").unwrap();
        let busy = put(&file, None).unwrap_err();
        assert!(busy.to_string().contains("just being saved"), "{busy}");
        drop(other);
        // A link of that name could lead anywhere.
        let precious = folder.join("precious");
        fs::write(&precious, "mine").unwrap();
        symlink(&precious, &left).unwrap();
        assert!(put(&file, None).is_err());
        assert_eq!(fs::read(&precious).unwrap(), b"mine");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_copy_gets_the_permissions_of_the_paper() {
        let folder = folder("copy");
        let file = folder.join("a.pdf");
        fs::write(&file, "old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        let copy = folder.join("b.pdf");
        let write = |_: &Path, mut file: File| Ok(file.write_all(b"new")?);
        let (path, ..) = replace(&copy, None, &file, write, |_, _| Ok(())).unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(files(&folder), [is("a.pdf", "old"), is("b.pdf", "new")]);
        fs::remove_dir_all(folder).unwrap();
    }
}
