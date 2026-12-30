//! The database on disk, always in a temporary folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use frakreader_model::{FileStamp, Point, Rect};
use frakreader_store::{
    FileHash, Fit, Opening, Pin, Split, Spread, State, Store, Tab, View, hash_file, open,
};
use rusqlite::Connection;

/// A folder of its own for each test, empty at first.
fn folder(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    writable(&folder, true);
    let _ = fs::remove_dir_all(&folder);
    folder
}

#[cfg(unix)]
fn writable(path: &Path, yes: bool) {
    use std::os::unix::fs::PermissionsExt;

    let mode = if yes { 0o700 } else { 0o500 };
    for path in [path.to_owned(), path.join("windows")] {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    }
}

fn view(page: usize) -> View {
    View {
        page,
        x: -3.25,
        y: 123.456_789_012_345,
        below: -48.0,
        scale: 1.657_142_857,
        fit: Fit::Width,
        window: (986, 1041),
        density: 1.25,
        turn: (page % 4) as u8,
        spread: [Spread::Single, Spread::Pairs, Spread::PairsAfterFirst][page % 3],
    }
}

fn tab(path: &str, page: usize) -> Tab {
    Tab {
        path: path.into(),
        hash: None,
        view: Some(view(page)),
        split: None,
    }
}

fn state(tabs: Vec<Tab>, active: usize) -> State {
    State {
        tabs,
        active,
        settings: [("dark", 1.0), ("width", 312.5)]
            .map(|(name, value)| (name.into(), value))
            .into(),
    }
}

fn good(folder: &Path) -> (Store, State) {
    let opening = open(folder);
    assert_eq!(opening.notice, None);
    (opening.store.expect("it can be saved"), opening.state)
}

fn paths(state: &State) -> Vec<&str> {
    let paths = state.tabs.iter().map(|tab| tab.path.to_str().unwrap());
    paths.collect()
}

#[test]
fn everything_comes_back_exactly() {
    let folder = folder("round-trip");
    let (mut store, empty) = good(&folder);
    assert_eq!(empty, State::default());
    let never_shown = Tab {
        path: "/never/shown.pdf".into(),
        hash: None,
        view: None,
        split: None,
    };
    let saved = state(vec![tab("/a.pdf", 3), never_shown, tab("/b.pdf", 0)], 2);
    // Each save replaces the one before.
    store
        .save(&state(vec![tab("/old.pdf", 1)], 0), &[])
        .unwrap();
    store.save(&saved, &[]).unwrap();
    drop(store);
    let (_, state) = good(&folder);
    assert_eq!(state, saved);
}

#[test]
fn split_views_come_back_also_with_the_same_file_twice() {
    let split = |below, share| Some(Split { below, share });
    let joined = |path, page, split| Tab {
        split,
        ..tab(path, page)
    };
    let folder = folder("split");
    let (mut store, _) = good(&folder);
    let tabs = vec![
        joined("/a.pdf", 3, split(false, 0.375)),
        tab("/a.pdf", 9),
        joined("/b.pdf", 1, split(true, 0.5)),
        tab("/c.pdf", 2),
    ];
    let saved = state(tabs, 1);
    store.save(&saved, &[]).unwrap();
    drop(store);
    let (store, back) = good(&folder);
    assert_eq!(back, saved);

    // Another window has some of the files as well. Nothing stays joined with a tab that
    // is not there.
    let (mut other, _) = good(&folder);
    let tabs = vec![
        joined("/d.pdf", 0, split(false, 0.5)),
        tab("/c.pdf", 0),
        tab("/e.pdf", 0),
    ];
    other.save(&state(tabs, 0), &[]).unwrap();
    drop((store, other));
    let (_, both) = good(&folder);
    let splits: Vec<bool> = both.tabs.iter().map(|tab| tab.split.is_some()).collect();
    assert_eq!(
        paths(&both),
        ["/d.pdf", "/c.pdf", "/e.pdf", "/a.pdf", "/a.pdf", "/b.pdf"]
    );
    assert_eq!(splits, [true, false, false, true, false, false]);
}

#[cfg(unix)]
#[test]
fn paths_need_not_be_valid_text() {
    use std::os::unix::ffi::OsStringExt;

    let folder = folder("bytes");
    let (mut store, _) = good(&folder);
    let odd = PathBuf::from(std::ffi::OsString::from_vec(b"/\xff\xfe '\n.pdf".to_vec()));
    let mut saved = state(vec![tab("/a.pdf", 3)], 0);
    saved.tabs[0].path.clone_from(&odd);
    store.save(&saved, &[]).unwrap();
    drop(store);
    assert_eq!(good(&folder).1.tabs[0].path, odd);
}

/// Closing a tab must not lose the place in its document, wherever the file is next time.
#[test]
fn a_document_is_known_by_its_contents() {
    let folder = folder("contents");
    let (mut store, _) = good(&folder);
    let file = folder.join("first.pdf");
    fs::write(&file, "some paper").unwrap();
    let (hash, stamp) = hash_file(&file, || true).unwrap().unwrap();
    assert_eq!(store.known(&file, stamp).unwrap(), None);
    assert_eq!(store.place(hash).unwrap(), None);
    store.remember_version(&file, stamp, hash).unwrap();
    let mut open = tab(file.to_str().unwrap(), 5);
    open.hash = Some(hash);
    store.save(&state(vec![open], 0), &[]).unwrap();
    store.save(&state(vec![], 0), &[(hash, view(7))]).unwrap();
    store.save(&state(vec![], 0), &[]).unwrap();
    drop(store);

    let (store, _) = good(&folder);
    assert_eq!(store.known(&file, stamp).unwrap(), Some(hash));
    let moved = folder.join("renamed.pdf");
    fs::rename(&file, &moved).unwrap();
    let (same, stamp) = hash_file(&moved, || true).unwrap().unwrap();
    assert_eq!(store.known(&moved, stamp).unwrap(), None);
    assert_eq!(store.place(same).unwrap(), Some(view(7)));
    // Another size or time means other contents.
    let bytes = stamp.bytes + 1;
    let changed = FileStamp { bytes, ..stamp };
    assert_eq!(store.known(&file, changed).unwrap(), None);
    fs::write(&moved, "another version").unwrap();
    let (other, _) = hash_file(&moved, || true).unwrap().unwrap();
    assert_ne!(other, hash);
}

#[test]
fn hashing_can_be_stopped_and_missing_files_are_errors() {
    let folder = folder("hashing");
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.pdf");
    fs::write(&file, vec![7; 3_000_000]).unwrap();
    assert!(hash_file(&file, || false).unwrap().is_none());
    assert!(hash_file(&folder.join("none.pdf"), || true).is_err());
    let expected = "blake3 of three million sevens";
    let (FileHash(hash), _) = hash_file(&file, || true).unwrap().expect(expected);
    assert_eq!(hash, *blake3::hash(&vec![7; 3_000_000]).as_bytes());
}

/// Each window keeps its own tabs. The next one to start gets those of all that are gone.
#[test]
fn two_windows_do_not_overwrite_each_other() {
    let folder = folder("two-windows");
    let (mut first, _) = good(&folder);
    first
        .save(&state(vec![tab("/a.pdf", 1), tab("/b.pdf", 2)], 1), &[])
        .unwrap();
    let (mut second, tabs) = good(&folder);
    assert_eq!(tabs.tabs, [], "the first window still has them");
    second
        .save(&state(vec![tab("/c.pdf", 3), tab("/a.pdf", 9)], 1), &[])
        .unwrap();
    first
        .save(&state(vec![tab("/a.pdf", 1), tab("/b.pdf", 5)], 0), &[])
        .unwrap();
    drop(second);
    drop(first);
    let (mut third, state) = good(&folder);
    assert_eq!(paths(&state), ["/c.pdf", "/a.pdf", "/b.pdf"]);
    assert_eq!(state.active, 1);
    assert_eq!(state.tabs[2].view, Some(view(5)));
    // They are now its own. They do not come back after they have been closed.
    third.save(&State::default(), &[]).unwrap();
    drop(third);
    assert_eq!(good(&folder).1.tabs, []);
}

/// A window that crashes right after it has started, before it saves for the first time.
#[test]
fn tabs_survive_a_crash_right_after_the_start() {
    let folder = folder("crash");
    let (mut store, _) = good(&folder);
    store.save(&state(vec![tab("/a.pdf", 1)], 0), &[]).unwrap();
    drop(store);
    for _ in 0..3 {
        let (store, state) = good(&folder);
        assert_eq!(paths(&state), ["/a.pdf"]);
        drop(store);
    }
    // No files pile up either.
    assert_eq!(fs::read_dir(folder.join("windows")).unwrap().count(), 1);
}

#[test]
fn many_windows_starting_at_once_share_out_the_tabs() {
    let folder = folder("at-once");
    let (mut store, _) = good(&folder);
    store.save(&state(vec![tab("/a.pdf", 1)], 0), &[]).unwrap();
    drop(store);
    let openings: Vec<Opening> = std::thread::scope(|scope| {
        let start = || scope.spawn(|| open(&folder));
        let started: Vec<_> = (0..4).map(|_| start()).collect();
        started.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert!(
        openings
            .iter()
            .all(|o| o.notice.is_none() && o.store.is_some())
    );
    let tabs: usize = openings.iter().map(|o| o.state.tabs.len()).sum();
    assert_eq!(tabs, 1, "exactly one window has it");
}

#[test]
fn a_damaged_database_is_set_aside_and_the_app_starts() {
    type Wreck = (&'static str, fn(&Path));
    let wreck: [Wreck; 5] = [
        ("garbage", |file| fs::write(file, "not a database").unwrap()),
        ("cut", |file| {
            let bytes = fs::read(file).unwrap();
            fs::write(file, &bytes[..bytes.len() / 2]).unwrap();
        }),
        ("overwritten", |file| {
            let mut bytes = fs::read(file).unwrap();
            let length = bytes.len();
            bytes[4096..length].fill(0xa5);
            fs::write(file, bytes).unwrap();
        }),
        ("no-tables", |file| {
            let database = Connection::open(file).unwrap();
            database
                .execute_batch("PRAGMA foreign_keys = 0; DROP TABLE tab")
                .unwrap();
        }),
        ("nonsense", |file| {
            let database = Connection::open(file).unwrap();
            let nonsense = "UPDATE view SET scale = 'large', page = -7";
            database.execute(nonsense, []).unwrap();
        }),
    ];
    for (name, wreck) in wreck {
        let folder = folder(&format!("damaged-{name}"));
        let (mut store, _) = good(&folder);
        store.save(&state(vec![tab("/a.pdf", 1)], 0), &[]).unwrap();
        drop(store);
        wreck(&folder.join("state.db"));
        let before = fs::read(folder.join("state.db")).unwrap();
        let opening = open(&folder);
        let notice = opening.notice.expect("the user is told");
        assert!(notice.contains("damaged-"), "{name}: {notice}");
        let mut files = fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path());
        let kept = files.find(|f| f.to_string_lossy().contains("/damaged-1"));
        assert_eq!(
            fs::read(kept.expect("it is kept")).unwrap(),
            before,
            "{name}"
        );
        // Saving works again, and the next start is an ordinary one.
        let mut store = opening.store.expect("a new one was made");
        store.save(&state(vec![tab("/b.pdf", 1)], 0), &[]).unwrap();
        drop(store);
        assert_eq!(paths(&good(&folder).1), ["/b.pdf"], "{name}");
    }
}

#[test]
fn a_newer_database_is_left_alone() {
    let folder = folder("newer");
    let (mut store, _) = good(&folder);
    store.save(&state(vec![tab("/a.pdf", 1)], 0), &[]).unwrap();
    drop(store);
    let file = folder.join("state.db");
    let database = Connection::open(&file).unwrap();
    database.pragma_update(None, "user_version", 999).unwrap();
    drop(database);
    let before = fs::read(&file).unwrap();
    let opening = open(&folder);
    assert!(opening.store.is_none() && opening.state.tabs.is_empty());
    assert!(opening.notice.unwrap().contains("newer version"));
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_is_read_and_the_user_is_told() {
    let folder = folder("read-only");
    let (mut store, _) = good(&folder);
    let saved = state(vec![tab("/a.pdf", 1)], 0);
    store.save(&saved, &[]).unwrap();
    drop(store);
    writable(&folder, false);
    if fs::write(folder.join("probe"), "").is_ok() {
        return; // root may write anywhere
    }
    let opening = open(&folder);
    writable(&folder, true);
    assert_eq!(opening.state, saved);
    assert!(opening.store.is_none());
    assert!(opening.notice.unwrap().contains("cannot write"));

    // Nor can a folder be made inside it.
    writable(&folder, false);
    let opening = open(&folder.join("new"));
    writable(&folder, true);
    assert!(opening.store.is_none() && opening.notice.is_some());
}

/// Something else holds the database and does not let go.
#[test]
fn a_locked_database_does_not_stop_the_start_for_long() {
    let folder = folder("locked");
    let (mut store, _) = good(&folder);
    store.save(&state(vec![tab("/a.pdf", 1)], 0), &[]).unwrap();
    drop(store);
    let other = Connection::open(folder.join("state.db")).unwrap();
    other.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let start = Instant::now();
    let opening = open(&folder);
    assert!(start.elapsed().as_secs_f64() < 3.0, "{:?}", start.elapsed());
    assert!(opening.store.is_none() && opening.notice.is_some());
    drop(other);
    assert_eq!(paths(&good(&folder).1), ["/a.pdf"], "nothing is lost");
}

#[test]
fn numbers_that_are_none_do_not_stop_the_saving() {
    let folder = folder("nan");
    let (mut store, _) = good(&folder);
    let mut odd = tab("/a.pdf", usize::MAX);
    if let Some(view) = &mut odd.view {
        (view.x, view.scale) = (f64::NAN, f64::INFINITY);
    }
    store.save(&state(vec![odd], 99), &[]).unwrap();
    drop(store);
    let (_, state) = good(&folder);
    assert_eq!((paths(&state), state.active), (vec!["/a.pdf"], 0));
}

#[test]
fn replaced_places_do_not_pile_up() {
    let folder = folder("pile");
    let (mut store, _) = good(&folder);
    let mut open = tab("/a.pdf", 1);
    open.hash = Some(FileHash([1; 32]));
    for _ in 0..50 {
        store.save(&state(vec![open.clone()], 0), &[]).unwrap();
    }
    drop(store);
    let database = Connection::open(folder.join("state.db")).unwrap();
    let count = |table: &str| -> i64 {
        let query = format!("SELECT count(*) FROM {table}");
        database.query_row(&query, [], |row| row.get(0)).unwrap()
    };
    assert_eq!((count("view"), count("tab"), count("window")), (1, 1, 1));
}

/// Whether a pin was inferred comes back with it.
#[test]
fn a_pin_says_how_sure_it_is() {
    let (mut store, _) = good(&folder("pins-inferred"));
    let hash = FileHash([7; 32]);
    let pins = [None, Some(75), Some(95)].map(|inferred| Pin {
        inferred,
        ..pin(3, 1)
    });
    store.set_pins(hash, &pins).unwrap();
    assert_eq!(store.pins(hash).unwrap(), pins);
}

fn pin(page: usize, parts: usize) -> Pin {
    let area = |part: usize| Rect {
        left: 72.1,
        top: 100.3 + part as f32,
        right: 523.7,
        bottom: 200.9,
    };
    Pin {
        inferred: None,
        page,
        point: page.is_multiple_of(2).then_some(Point { x: 71.9, y: 99.7 }),
        parts: (0..parts).map(|part| (page + part, area(part))).collect(),
    }
}

#[test]
fn pins_come_back_in_their_order_and_belong_to_their_paper() {
    let folder = folder("pins");
    let (mut store, _) = good(&folder);
    let (one, two) = (FileHash([1; 32]), FileHash([2; 32]));
    assert_eq!(store.pins(one).unwrap(), []);
    let pins = [pin(7, 2), pin(2, 1), pin(4, 3)];
    store.set_pins(one, &pins).unwrap();
    store.set_pins(two, &[pin(9, 1)]).unwrap();
    drop(store);
    let (mut store, _) = good(&folder);
    assert_eq!(store.pins(one).unwrap(), pins);
    assert_eq!(store.pins(two).unwrap(), [pin(9, 1)]);
    // Moved and removed. Nothing of the old ones stays behind.
    store.set_pins(one, &pins[1..]).unwrap();
    assert_eq!(store.pins(one).unwrap(), pins[1..]);
    store.set_pins(one, &[]).unwrap();
    store.set_pins(two, &[]).unwrap();
    drop(store);
    let database = Connection::open(folder.join("state.db")).unwrap();
    let left = "SELECT (SELECT count(*) FROM pin) + (SELECT count(*) FROM pin_part)";
    let left: i64 = database.query_row(left, [], |row| row.get(0)).unwrap();
    assert_eq!(left, 0);
}

/// A paper may have a password, and what is written in it must not be found elsewhere.
#[test]
fn pins_hold_only_numbers() {
    let folder = folder("pins-numbers");
    drop(good(&folder));
    let database = Connection::open(folder.join("state.db")).unwrap();
    for table in ["pin", "pin_part"] {
        let columns = format!("SELECT name, type FROM pragma_table_info('{table}')");
        let mut columns = database.prepare(&columns).unwrap();
        let mut rows = columns.query([]).unwrap();
        while let Some(row) = rows.next().unwrap() {
            let (name, kind): (String, String) = (row.get(0).unwrap(), row.get(1).unwrap());
            let is_number = ["INTEGER", "REAL"].contains(&&*kind);
            assert!(is_number || name == "hash", "{table}.{name} is {kind}");
        }
    }
}

/// The app asks for them before it has a window.
#[test]
fn the_settings_can_be_read_alone_and_nothing_is_made_for_that() {
    let folder = folder("settings-alone");
    assert_eq!(frakreader_store::settings(&folder), BTreeMap::new());
    assert!(!folder.join("state.db").exists());
    let (mut store, _) = good(&folder);
    let settings: BTreeMap<_, _> = [("window_width".to_owned(), 800.0)].into();
    let state = State {
        settings: settings.clone(),
        ..State::default()
    };
    store.save(&state, &[]).unwrap();
    // Another window runs and holds the database open.
    assert_eq!(frakreader_store::settings(&folder), settings);
    drop(store);
    std::fs::write(folder.join("state.db"), "damaged").unwrap();
    assert_eq!(frakreader_store::settings(&folder), BTreeMap::new());
}
