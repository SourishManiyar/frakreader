//! What frakreader remembers between sessions, in an SQLite database: open tabs, the place in
//! every document read so far, and settings.
//!
//! Nothing here may keep the app from starting. If the database cannot be used, the app
//! starts without it and [`Opening::notice`] says so.
//!
//! **Several windows** share one database. Each is a program of its own with its own tabs,
//! and holds a lock file while it runs. A new window takes over the tabs of all windows
//! that no longer run, so nothing is lost when two are closed one after the other, or
//! crash.

mod corrections;
mod hash;
mod highlights;
mod index;
mod outline;
mod salvage;
mod schema;

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use frakreader_model::{FileStamp, Point, Rect};
pub use hash::{FileHash, hash_file};
pub use highlights::{Copy, Highlight, Highlights, Lost, PageOfHighlights, SaveTarget, Words};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, TransactionBehavior, params};

const NAME: &str = "state.db";
/// How long to wait for another window that is writing.
const PATIENCE: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    None,
    Width,
    Page,
}

/// Which pages are beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spread {
    Single,
    Pairs,
    PairsAfterFirst,
}

/// A place in a document. See `frakreader_render::Spot`, which has the same fields.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub below: f64,
    pub scale: f64,
    pub fit: Fit,
    /// The width and height of the window, in physical pixels.
    pub window: (u32, u32),
    /// The screen's physical pixels per logical pixel, for which the scale was meant.
    pub density: f64,
    /// Quarter turns clockwise.
    pub turn: u8,
    pub spread: Spread,
}

/// How a tab is joined with the next one, to be seen together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    /// The next one is below it, not beside it.
    pub below: bool,
    /// The part of the space that belongs to the first, from 0 to 1.
    pub share: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub path: PathBuf,
    /// Known a moment after the file was first opened.
    pub hash: Option<FileHash>,
    /// Nothing if the document was never shown.
    pub view: Option<View>,
    pub split: Option<Split>,
}

/// A result that the user has pinned: where it is, not what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Pin {
    /// Where it begins.
    pub page: usize,
    pub point: Option<Point>,
    /// The parts of pages that it covers, in points.
    pub parts: Vec<(usize, Rect)>,
    /// How sure it is that this was meant, up to 100. Nothing if the document says so.
    pub inferred: Option<u8>,
}

/// A number for each name. What they mean is up to the app, so a new one needs no change
/// here, and those of a newer version are kept.
pub type Settings = BTreeMap<String, f64>;

/// What is saved again and again while the app runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub settings: Settings,
}

/// What came of opening the database.
pub struct Opening {
    /// Nothing if this session cannot be saved.
    pub store: Option<Store>,
    pub state: State,
    /// What the user should know.
    pub notice: Option<String>,
}

/// The open database, for one window.
pub struct Store {
    connection: Connection,
    window: i64,
    /// Held, and thereby locked, while the window runs.
    _lock: File,
}

#[derive(Debug)]
pub enum Error {
    Database(rusqlite::Error),
    File(io::Error),
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::File(error)
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(error) => error.fmt(f),
            Self::File(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

/// Why the database cannot be used as it is.
enum Trouble {
    /// Its contents make no sense.
    Damaged,
    /// It can be read at best.
    NotWritable,
    /// Something else, which may pass.
    Other,
}

impl Error {
    fn trouble(&self) -> Trouble {
        match self {
            Self::File(error) => match error.kind() {
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    Trouble::NotWritable
                }
                _ => Trouble::Other,
            },
            Self::Database(error) => match error.sqlite_error_code() {
                Some(ErrorCode::ReadOnly | ErrorCode::CannotOpen | ErrorCode::PermissionDenied) => {
                    Trouble::NotWritable
                }
                Some(
                    ErrorCode::DatabaseBusy
                    | ErrorCode::DatabaseLocked
                    | ErrorCode::SystemIoFailure
                    | ErrorCode::DiskFull
                    | ErrorCode::OutOfMemory,
                ) => Trouble::Other,
                // Also tables or columns that are missing or hold something else.
                _ => Trouble::Damaged,
            },
        }
    }
}

/// Opens the database in this folder, or makes a new one. Always returns, within about a
/// second at worst.
pub fn open(folder: &Path) -> Opening {
    let fresh = |notice: String| Opening {
        store: None,
        state: State::default(),
        notice: Some(notice),
    };
    let error = match try_open(folder) {
        Ok(opening) => return opening,
        Err(error) => error,
    };
    match error.trouble() {
        Trouble::Damaged => match set_aside(folder) {
            Ok(kept) => match begin_anew(folder, &kept) {
                Ok((opening, taken_over)) => Opening {
                    notice: Some(if taken_over {
                        format!(
                            "What frakreader had saved was damaged. Your highlights, corrections, outlines \
                             and pins were taken over as far as they could be read, so please look at them. \
                             The damaged file is kept as {}",
                            kept.display()
                        )
                    } else {
                        format!(
                            "The saved tabs and places could not be read. frakreader has started afresh \
                             and kept the damaged file as {}",
                            kept.display()
                        )
                    }),
                    ..opening
                },
                Err(error) => fresh(format!("Tabs and places will not be saved: {error}")),
            },
            Err(moving) => fresh(format!(
                "The saved tabs and places are damaged ({error}) and could not be set aside \
                 ({moving}). This session will not be saved"
            )),
        },
        Trouble::NotWritable => {
            let state = read_only(folder).unwrap_or_default();
            Opening {
                state,
                ..fresh(format!(
                    "This session will not be saved, because frakreader cannot write to {}",
                    folder.display()
                ))
            }
        }
        Trouble::Other => fresh(format!(
            "The saved tabs and places are not available, and this session will not be \
             saved: {error}"
        )),
    }
}

/// The settings alone, before the window is there, so it changes nothing and hardly waits.
/// Empty if there are none, or if they cannot be read right now.
pub fn settings(folder: &Path) -> Settings {
    let read = || -> Result<Settings> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
        let connection = Connection::open_with_flags(folder.join(NAME), flags)?;
        connection.busy_timeout(Duration::from_millis(30))?;
        read_settings(&connection)
    };
    read().unwrap_or_default()
}

fn read_settings(connection: &Connection) -> Result<Settings> {
    let mut settings = connection.prepare("SELECT name, value FROM setting")?;
    let settings = settings.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(settings.collect::<rusqlite::Result<_>>()?)
}

fn connect(folder: &Path) -> Result<Connection> {
    let connection = Connection::open(folder.join(NAME))?;
    connection.busy_timeout(PATIENCE)?;
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(connection)
}

/// Whether a later version has changed the database. It must then be left alone.
fn is_newer(connection: &Connection) -> Result<bool> {
    Ok(schema::version(connection)? > schema::STEPS.len() as i64)
}

fn newer() -> Opening {
    Opening {
        store: None,
        state: State::default(),
        notice: Some(
            "The saved tabs and places are from a newer version of frakreader. They are left as they \
             are, and this session will not be saved"
                .into(),
        ),
    }
}

fn try_open(folder: &Path) -> Result<Opening> {
    create_private(folder)?;
    create_private(&folder.join("windows"))?;
    let mut connection = connect(folder)?;
    if is_newer(&connection)? {
        return Ok(newer());
    }
    let check: String = connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    schema::upgrade(&mut connection, schema::STEPS)?;
    let (window, lock, state) = take_over(&mut connection, &folder.join("windows"))?;
    Ok(Opening {
        store: Some(Store {
            connection,
            window,
            _lock: lock,
        }),
        state,
        notice: None,
    })
}

/// Makes a new database with what can be read of the damaged one, and says whether that was anything.
fn begin_anew(folder: &Path, damaged: &Path) -> Result<(Opening, bool)> {
    let mut opening = try_open(folder)?;
    let store = opening.store.as_mut();
    let copied = store.map(|store| salvage::salvage(damaged, &mut store.connection));
    let copied = copied.and_then(rusqlite::Result::ok).unwrap_or(0);
    Ok((opening, copied > 0))
}

/// Which papers someone reads is nobody else's business.
fn create_private(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// Renames the database, with the journal that belongs to it. Returns its new name.
fn set_aside(folder: &Path) -> io::Result<PathBuf> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let mut number = now.unwrap_or_default().as_secs();
    let kept = loop {
        let name = folder.join(format!("damaged-{number}.db"));
        if !name.exists() {
            break name;
        }
        number += 1;
    };
    fs::rename(folder.join(NAME), &kept)?;
    let journal = folder.join(format!("{NAME}-journal"));
    if journal.exists() {
        fs::rename(journal, kept.with_extension("db-journal"))?;
    }
    Ok(kept)
}

fn lock_name(folder: &Path, window: i64) -> PathBuf {
    folder.join(format!("{window}.lock"))
}

/// The lock of a window, if that window does not run.
fn try_lock(folder: &Path, window: i64) -> io::Result<Option<File>> {
    let mut options = File::options();
    let file = options.create(true).truncate(false).write(true);
    let file = file.open(lock_name(folder, window))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

/// Makes a new window with the tabs of all that no longer run. In one step, so that no tab
/// is lost, or taken by two windows, whatever happens.
fn take_over(connection: &mut Connection, locks: &Path) -> Result<(i64, File, State)> {
    let change = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut gone = Vec::new();
    for window in windows(&change)? {
        // Kept until the end, so that the file can be removed.
        if let Some(lock) = try_lock(locks, window)? {
            gone.push((window, lock));
        }
    }
    let ids: Vec<i64> = gone.iter().map(|(window, _)| *window).collect();
    let state = read(&change, &ids)?;
    for window in &ids {
        change.execute("DELETE FROM window WHERE id = ?", [window])?;
    }
    change.execute("INSERT INTO window (active) VALUES (0)", [])?;
    let window = change.last_insert_rowid();
    let lock = try_lock(locks, window)?.ok_or_else(|| io::Error::other("a lock is taken"))?;
    write(&change, window, &state)?;
    change.commit()?;
    for window in ids {
        // One left behind does no harm.
        let _ = fs::remove_file(lock_name(locks, window));
    }
    Ok((window, lock, state))
}

/// The one saved last comes first.
fn windows(connection: &Connection) -> Result<Vec<i64>> {
    let mut query = connection.prepare("SELECT id FROM window ORDER BY id DESC")?;
    let ids = query.query_map([], |row| row.get(0))?;
    Ok(ids.collect::<rusqlite::Result<_>>()?)
}

fn read_only(folder: &Path) -> Result<State> {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY;
    let connection = Connection::open_with_flags(folder.join(NAME), flags)?;
    connection.busy_timeout(PATIENCE)?;
    if is_newer(&connection)? {
        return Ok(State::default());
    }
    let windows = windows(&connection)?;
    read(&connection, &windows)
}

const VIEW: &str = "page, x, y, below, scale, fit, width, height, density, turn, spread";

/// Reads the columns of [`VIEW`], from this one on.
fn view(row: &Row<'_>, first: usize) -> rusqlite::Result<View> {
    let fit: i64 = row.get(first + 5)?;
    let (turn, spread): (i64, i64) = (row.get(first + 9)?, row.get(first + 10)?);
    Ok(View {
        page: row.get::<_, i64>(first)?.try_into().unwrap_or(0),
        x: row.get(first + 1)?,
        y: row.get(first + 2)?,
        below: row.get(first + 3)?,
        scale: row.get(first + 4)?,
        fit: match fit {
            1 => Fit::Width,
            2 => Fit::Page,
            _ => Fit::None,
        },
        window: (row.get(first + 6)?, row.get(first + 7)?),
        density: row.get(first + 8)?,
        turn: turn.rem_euclid(4) as u8,
        spread: match spread {
            1 => Spread::Pairs,
            2 => Spread::PairsAfterFirst,
            _ => Spread::Single,
        },
    })
}

/// The tabs of these windows together. A file may be open twice in one window, but not once
/// more because of another one. The first window says which tab is the active one.
fn read(connection: &Connection, windows: &[i64]) -> Result<State> {
    let mut state = State::default();
    let mut seen = HashSet::new();
    let tabs = format!(
        "SELECT path, split, share, view.id, {VIEW} FROM tab LEFT JOIN view ON view.id = tab.view \
         WHERE window = ? ORDER BY position"
    );
    let mut tabs = connection.prepare(&tabs)?;
    for (index, window) in windows.iter().enumerate() {
        let mut rows = tabs.query([window])?;
        let first = state.tabs.len();
        while let Some(row) = rows.next()? {
            let path = path_from(row.get(0)?);
            let split: i64 = row.get(1)?;
            let share = row.get(2)?;
            let has_view = row.get::<_, Option<i64>>(3)?.is_some();
            let tab = Tab {
                view: if has_view { Some(view(row, 4)?) } else { None },
                hash: None,
                path,
                split: (split != 0).then_some(Split {
                    below: split == 2,
                    share,
                }),
            };
            if !seen.contains(&tab.path) {
                state.tabs.push(tab);
            } else if let Some(before) = state.tabs[first..].last_mut() {
                // It may have been joined with this one.
                before.split = None;
            }
        }
        if let Some(last) = state.tabs[first..].last_mut() {
            last.split = None;
        }
        seen.extend(state.tabs[first..].iter().map(|tab| tab.path.clone()));
        if index == 0 {
            let active = "SELECT active FROM window WHERE id = ?";
            let active: i64 = connection.query_row(active, [window], |row| row.get(0))?;
            state.active = usize::try_from(active).unwrap_or(0);
        }
    }
    state.active = state.active.min(state.tabs.len().saturating_sub(1));
    state.settings = read_settings(connection)?;
    Ok(state)
}

/// SQLite has no NaN, and would refuse it.
fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// Adds a view and returns its number.
fn add_view(connection: &Connection, view: &View) -> rusqlite::Result<i64> {
    let add = format!("INSERT INTO view ({VIEW}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)");
    connection.prepare(&add)?.execute(params![
        i64::try_from(view.page).unwrap_or(0),
        finite(view.x),
        finite(view.y),
        finite(view.below),
        finite(view.scale),
        match view.fit {
            Fit::None => 0,
            Fit::Width => 1,
            Fit::Page => 2,
        },
        view.window.0,
        view.window.1,
        finite(view.density),
        view.turn,
        match view.spread {
            Spread::Single => 0,
            Spread::Pairs => 1,
            Spread::PairsAfterFirst => 2,
        },
    ])?;
    Ok(connection.last_insert_rowid())
}

fn write(connection: &Connection, window: i64, state: &State) -> rusqlite::Result<()> {
    let active = i64::try_from(state.active).unwrap_or(0);
    let mine = params![active, window];
    // Put back if it is gone, so that saving never fails for good.
    let add = "INSERT INTO window (active, id) VALUES (?, ?) \
               ON CONFLICT (id) DO UPDATE SET active = excluded.active";
    connection.execute(add, mine)?;
    let old = "DELETE FROM tab WHERE window = ?";
    connection.execute(old, [window])?;
    for (position, tab) in state.tabs.iter().enumerate() {
        let view = match &tab.view {
            Some(view) => Some(add_view(connection, view)?),
            None => None,
        };
        let add = "INSERT INTO tab (window, position, path, view, split, share) \
                   VALUES (?, ?, ?, ?, ?, ?)";
        let path = path_bytes(&tab.path);
        let (split, share) = match tab.split {
            None => (0, 0.5),
            Some(split) => (1 + i64::from(split.below), finite(split.share)),
        };
        connection.prepare(add)?.execute(params![
            window,
            position as i64,
            path,
            view,
            split,
            share
        ])?;
        if let (Some(hash), Some(view)) = (&tab.hash, view) {
            set_place(connection, hash, view)?;
        }
    }
    for (name, value) in &state.settings {
        let set = "INSERT OR REPLACE INTO setting (name, value) VALUES (?, ?)";
        connection.execute(set, params![name, finite(*value)])?;
    }
    // What was replaced above.
    let unused = "DELETE FROM view WHERE id NOT IN (SELECT view FROM document) \
                  AND id NOT IN (SELECT view FROM tab WHERE view IS NOT NULL)";
    connection.execute(unused, [])?;
    Ok(())
}

fn set_place(connection: &Connection, hash: &FileHash, view: i64) -> rusqlite::Result<()> {
    let set = "INSERT OR REPLACE INTO document (hash, view) VALUES (?, ?)";
    connection.prepare(set)?.execute(params![hash.0, view])?;
    Ok(())
}

impl Store {
    /// Saves everything at once. `closed` are documents whose tabs are gone.
    pub fn save(&mut self, state: &State, closed: &[(FileHash, View)]) -> Result<()> {
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        for (hash, view) in closed {
            let view = add_view(&change, view)?;
            set_place(&change, hash, view)?;
        }
        write(&change, self.window, state)?;
        Ok(change.commit()?)
    }

    /// The hash of a file that was read before and has not changed since.
    pub fn known(&self, path: &Path, stamp: FileStamp) -> Result<Option<FileHash>> {
        let query = "SELECT hash FROM file WHERE path = ? AND bytes = ? AND modified = ?";
        let bytes = i64::try_from(stamp.bytes).unwrap_or(i64::MAX);
        let row = params![path_bytes(path), bytes, stamp.modified];
        let hash = self.connection.query_row(query, row, |row| row.get(0));
        Ok(hash.optional()?.map(FileHash))
    }

    /// Where the reader was last in a document.
    pub fn place(&self, hash: FileHash) -> Result<Option<View>> {
        let query = format!(
            "SELECT {VIEW} FROM document JOIN view ON view.id = document.view WHERE hash = ?"
        );
        let place = self
            .connection
            .query_row(&query, [hash.0], |row| view(row, 0));
        Ok(place.optional()?)
    }

    /// What is pinned in a document, in the order the user gave it.
    pub fn pins(&self, hash: FileHash) -> Result<Vec<Pin>> {
        let read = "SELECT page, x, y, inferred FROM pin WHERE hash = ? ORDER BY position";
        let mut read = self.connection.prepare(read)?;
        let pins = read.query_map([hash.0], |row| {
            // One value that makes no sense must not cost the others.
            let side = |column| row.get::<_, Option<f64>>(column).ok().flatten();
            let (x, y) = (side(1), side(2));
            Ok(Pin {
                page: page(row, 0).unwrap_or(0),
                point: x.zip(y).map(|(x, y)| Point {
                    x: x as f32,
                    y: y as f32,
                }),
                parts: Vec::new(),
                inferred: row
                    .get::<_, i64>(3)
                    .ok()
                    .and_then(|sure| u8::try_from(sure).ok())
                    .filter(|sure| (1..=100).contains(sure)),
            })
        })?;
        let mut pins: Vec<Pin> = pins.collect::<rusqlite::Result<_>>()?;
        // Positions count up from 0.
        let read = "SELECT position, page, left, top, right, bottom FROM pin_part \
                    WHERE hash = ? ORDER BY position, part";
        let mut read = self.connection.prepare(read)?;
        let mut rows = read.query([hash.0])?;
        while let Some(row) = rows.next()? {
            let part = || -> rusqlite::Result<_> {
                let side = |column| Ok::<_, rusqlite::Error>(row.get::<_, f64>(column)? as f32);
                let area = Rect {
                    left: side(2)?,
                    top: side(3)?,
                    right: side(4)?,
                    bottom: side(5)?,
                };
                Ok((page(row, 0)?, page(row, 1)?, area))
            };
            if let Ok((number, page, area)) = part()
                && let Some(pin) = pins.get_mut(number)
            {
                pin.parts.push((page, area));
            }
        }
        Ok(pins)
    }

    /// Replaces what is pinned in a document.
    pub fn set_pins(&mut self, hash: FileHash, pins: &[Pin]) -> Result<()> {
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        change.execute("DELETE FROM pin WHERE hash = ?", [hash.0])?;
        let number = |number: usize| i64::try_from(number).unwrap_or(0);
        let length = |length: f32| finite(length.into());
        for (position, pin) in pins.iter().enumerate() {
            let add = "INSERT INTO pin (hash, position, page, x, y, inferred) \
                       VALUES (?, ?, ?, ?, ?, ?)";
            change.prepare(add)?.execute(params![
                hash.0,
                number(position),
                number(pin.page),
                pin.point.map(|point| length(point.x)),
                pin.point.map(|point| length(point.y)),
                pin.inferred.unwrap_or(0),
            ])?;
            for (part, (page, area)) in pin.parts.iter().enumerate() {
                let add = "INSERT INTO pin_part \
                           (hash, position, part, page, left, top, right, bottom) \
                           VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
                change.prepare(add)?.execute(params![
                    hash.0,
                    number(position),
                    number(part),
                    number(*page),
                    length(area.left),
                    length(area.top),
                    length(area.right),
                    length(area.bottom),
                ])?;
            }
        }
        Ok(change.commit()?)
    }
}

/// A page, or another number that counts from 0.
fn page(row: &Row<'_>, column: usize) -> rusqlite::Result<usize> {
    Ok(row.get::<_, i64>(column)?.try_into().unwrap_or(0))
}

/// Paths on Unix need not be valid text.
#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec()
}

#[cfg(unix)]
fn path_from(bytes: Vec<u8>) -> PathBuf {
    let path: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(bytes);
    path.into()
}

#[cfg(not(unix))]
fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

#[cfg(not(unix))]
fn path_from(bytes: Vec<u8>) -> PathBuf {
    String::from_utf8_lossy(&bytes).into_owned().into()
}
