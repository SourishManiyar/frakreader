//! What is saved about highlights.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use frakreader_model::{FileStamp, Rect, Rgb};
use frakreader_store::{
    Copy, FileHash, Highlight, Highlights, Lost, PageOfHighlights, Pin, SaveTarget, Store, Words,
    open,
};

const OLD: FileHash = FileHash([1; 32]);
const NEW: FileHash = FileHash([2; 32]);
const STAMP: FileStamp = FileStamp {
    bytes: 10,
    modified: 20,
};

fn folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("frakreader-marks-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

fn store(folder: &Path) -> Store {
    open(folder).store.expect("it opens")
}

fn highlight(text: &str) -> Highlight {
    let area = |top| Rect {
        left: 72.1,
        top,
        right: 300.7,
        bottom: top + 11.3,
    };
    Highlight {
        areas: vec![area(100.0), area(112.5)],
        colour: Rgb([255, 1, 128]),
        note: Some("a note".into()),
        words: Some(Words {
            text: text.into(),
            before: "Let".into(),
            after: "be".into(),
        }),
    }
}

fn page(changed: bool, texts: &[&str]) -> PageOfHighlights {
    PageOfHighlights {
        changed,
        highlights: texts.iter().map(|text| highlight(text)).collect(),
    }
}

fn pages(pages: &[(usize, PageOfHighlights)]) -> BTreeMap<usize, Option<PageOfHighlights>> {
    let pages = pages.iter().cloned();
    pages.map(|(page, content)| (page, Some(content))).collect()
}

#[test]
fn highlights_come_back_page_by_page() {
    let folder = folder("back");
    let mut db = store(&folder);
    let target = SaveTarget::Copy(Copy {
        path: "/papers/copy.pdf".into(),
        stamp: STAMP,
        saved: u64::MAX - 3,
    });
    let lost = [Lost {
        page: 9,
        colour: Rgb([0, 0, 0]),
        in_file: true,
        note: None,
        words: None,
    }];
    let first = pages(&[(3, page(true, &["a", "b"])), (4, page(false, &["c"]))]);
    db.set_highlights(OLD, &first, Some(&lost), Some(&target))
        .unwrap();
    // Only what is given is replaced, also by nothing at all.
    let next = BTreeMap::from([
        (3, Some(page(true, &[]))),
        (4, None),
        (7, Some(page(true, &["d"]))),
    ]);
    db.set_highlights(OLD, &next, None, None).unwrap();
    drop(db);
    let db = store(&folder);
    let expected = Highlights {
        pages: BTreeMap::from([(3, page(true, &[])), (7, page(true, &["d"]))]),
        lost: lost.to_vec(),
        target: Some(target),
    };
    assert_eq!(db.highlights(OLD).unwrap(), expected);
    assert_eq!(db.highlights(NEW).unwrap(), Highlights::default());
    fs::remove_dir_all(folder).unwrap();
}

/// As when LaTeX has been run again.
#[test]
fn those_of_an_earlier_version_are_never_dropped() {
    let folder = folder("version");
    let mut db = store(&folder);
    let path = Path::new("/papers/mine.pdf");
    db.remember_version(path, STAMP, OLD).unwrap();
    let marks = pages(&[(3, page(true, &["a", "b"])), (4, page(false, &["c"]))]);
    db.set_highlights(OLD, &marks, None, None).unwrap();
    // Another file at another place has nothing to do with it.
    db.remember_version(Path::new("/papers/other.pdf"), STAMP, NEW)
        .unwrap();
    assert!(db.highlights(NEW).unwrap().lost.is_empty());

    db.remember_version(path, STAMP, NEW).unwrap();
    let found = db.highlights(NEW).unwrap();
    let texts: Vec<_> = found
        .lost
        .iter()
        .map(|l| (l.page, l.in_file, l.words.clone().unwrap().text))
        .collect();
    let text = |page, in_file, text: &str| (page, in_file, text.to_owned());
    assert_eq!(
        texts,
        [text(3, false, "a"), text(3, false, "b"), text(4, true, "c")]
    );
    assert_eq!(
        db.highlights(OLD).unwrap().pages.len(),
        2,
        "the old one keeps them"
    );

    // Once more, before they were looked for: they go along.
    let third = FileHash([3; 32]);
    db.remember_version(path, STAMP, third).unwrap();
    assert_eq!(db.highlights(third).unwrap().lost.len(), 3);
    // Back to a version that has some of its own.
    db.remember_version(path, STAMP, OLD).unwrap();
    assert!(db.highlights(OLD).unwrap().lost.is_empty());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn all_that_belongs_to_a_paper_goes_along_when_it_is_saved() {
    let folder = folder("succeed");
    let mut db = store(&folder);
    let path = Path::new("/papers/mine.pdf");
    db.remember_version(path, STAMP, OLD).unwrap();
    let pin = Pin {
        inferred: None,
        page: 2,
        point: None,
        parts: Vec::new(),
    };
    db.set_pins(OLD, std::slice::from_ref(&pin)).unwrap();
    let index = frakreader_model::Index {
        proofs: Vec::new(),
        high_links: true,
        ..Default::default()
    };
    db.set_index(OLD, 7, &index).unwrap();
    db.set_highlights(OLD, &pages(&[(3, page(true, &["a"]))]), None, None)
        .unwrap();
    let now = Highlights {
        pages: BTreeMap::from([(3, page(false, &["a"]))]),
        lost: Vec::new(),
        target: Some(SaveTarget::File),
    };
    let later = FileStamp { bytes: 12, ..STAMP };
    db.succeed((OLD, NEW), path, later, &now, false).unwrap();
    assert_eq!(db.highlights(NEW).unwrap(), now);
    assert_eq!(db.pins(NEW).unwrap(), [pin]);
    assert_eq!(db.index(NEW, 7).unwrap(), Some(index));
    assert_eq!(db.known(path, later).unwrap(), Some(NEW));
    // Opening it again is no new version.
    db.remember_version(path, later, NEW).unwrap();
    assert_eq!(db.highlights(NEW).unwrap(), now);
    fs::remove_dir_all(folder).unwrap();
}

/// Everything that the user has made in a paper.
fn work(store: &mut Store) {
    let content = pages(&[
        (1, page(true, &["one", "two"])),
        (4, page(true, &["three"])),
    ]);
    store.set_highlights(OLD, &content, None, None).unwrap();
    let pin = Pin {
        page: 2,
        point: None,
        parts: Vec::new(),
        inferred: None,
    };
    store.set_pins(OLD, &[pin]).unwrap();
    let item = frakreader_model::OutlineItem {
        title: "Mine".into(),
        level: 0,
        target: None,
    };
    store.set_outline(OLD, Some(&[item])).unwrap();
    let area = highlight("").areas[0];
    let at = frakreader_model::Place {
        page: 1,
        column: 0,
        area,
    };
    let change = frakreader_model::Change::ProofEnd { at, end: at };
    let correction = frakreader_model::Correction { made: 7, change };
    let all = BTreeMap::from([(7, Some(correction))]);
    store.change_corrections(OLD, &all).unwrap();
}

fn texts(found: &Highlights) -> Vec<&str> {
    let all = found.pages.values().flat_map(|page| &page.highlights);
    all.map(|own| own.words.as_ref().map_or("?", |words| &words.text))
        .collect()
}

#[test]
fn a_value_that_makes_no_sense_hides_no_highlight() {
    let nonsense = [
        ("UPDATE highlight SET colour = 'red' WHERE words = 'two'", 3),
        ("UPDATE highlight SET note = x'ff' WHERE words = 'two'", 3),
        (
            "UPDATE highlight SET before = 5, after = x'00' WHERE words = 'two'",
            3,
        ),
        (
            "UPDATE highlighted_page SET changed = 'maybe' WHERE page = 1",
            3,
        ),
        ("INSERT INTO save_target VALUES (x'01', 1, 2, 3, 4)", 3),
        ("UPDATE save_target SET copy = 8, bytes = 'many'", 3),
        (
            "INSERT INTO lost_highlight (hash, page, colour, in_file) SELECT hash, 'x', 'y', 'z' FROM highlight",
            3,
        ),
        // Nothing says where it was, so it cannot be drawn.
        ("UPDATE highlight SET areas = 'here' WHERE words = 'two'", 2),
    ];
    for (number, (nonsense, shown)) in nonsense.into_iter().enumerate() {
        let folder = folder(&format!("nonsense-{number}"));
        let mut store = store(&folder);
        work(&mut store);
        let file = Some(&SaveTarget::File);
        store
            .set_highlights(OLD, &BTreeMap::new(), None, file)
            .unwrap();
        let raw = rusqlite::Connection::open(folder.join("state.db")).unwrap();
        raw.execute(nonsense, []).unwrap();
        let found = store.highlights(OLD).expect(nonsense);
        assert_eq!(texts(&found).len(), shown, "{nonsense}: {found:?}");
        assert!(texts(&found).contains(&"three"));
        // One without a place is listed as not found, with its words.
        let lost = found.lost.iter().filter_map(|lost| lost.words.as_ref());
        assert_eq!(lost.count(), 3 - shown, "{nonsense}: {found:?}");
    }
}

/// Fills one page of the file, which holds the beginning of this table.
fn wreck(folder: &Path, table: &str) {
    let file = folder.join("state.db");
    let raw = rusqlite::Connection::open(&file).unwrap();
    let root = "SELECT rootpage FROM sqlite_schema WHERE name = ?";
    let root: u32 = raw.query_row(root, [table], |row| row.get(0)).unwrap();
    let size: u32 = raw
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    drop(raw);
    let (root, size) = (root as usize, size as usize);
    let mut bytes = fs::read(&file).unwrap();
    bytes[(root - 1) * size..root * size].fill(0xa5);
    fs::write(file, bytes).unwrap();
}

#[test]
fn what_the_user_has_made_outlives_a_damaged_database() {
    type Damage = (&'static str, fn(&Path));
    let damage: [Damage; 5] = [
        ("setting", |folder| wreck(folder, "setting")),
        ("tab", |folder| wreck(folder, "tab")),
        ("index", |folder| wreck(folder, "highlight_place")),
        ("paper-index", |folder| wreck(folder, "paper_index")),
        ("value", |folder| {
            let raw = rusqlite::Connection::open(folder.join("state.db")).unwrap();
            let add = "INSERT INTO setting VALUES ('dark', 'very')";
            raw.execute(add, []).unwrap();
        }),
    ];
    for (name, damage) in damage {
        let folder = folder(&format!("outlives-{name}"));
        let mut before = store(&folder);
        work(&mut before);
        drop(before);
        damage(&folder);
        let opening = open(&folder);
        let notice = opening.notice.expect("the user is told");
        assert!(notice.contains("highlights"), "{notice}");
        let store = opening.store.expect("a new one was made");
        assert_eq!(
            texts(&store.highlights(OLD).unwrap()),
            ["one", "two", "three"],
            "{name}"
        );
        assert_eq!(store.pins(OLD).unwrap().len(), 1, "{name}");
        assert_eq!(store.corrections(OLD).unwrap().len(), 1, "{name}");
        assert_eq!(
            store.outline(OLD).unwrap().unwrap()[0].title,
            "Mine",
            "{name}"
        );
        // And from now on it is as before.
        drop(store);
        let opening = open(&folder);
        assert_eq!(opening.notice, None, "{name}");
        let store = opening.store.unwrap();
        assert_eq!(texts(&store.highlights(OLD).unwrap()).len(), 3, "{name}");
    }
}

/// Of a table that is damaged itself, the rows that can still be read.
#[test]
fn highlights_beside_damaged_ones_are_taken_over() {
    let folder = folder("beside");
    let mut store = store(&folder);
    for number in 0..200 {
        let content = pages(&[(number, page(true, &["a", "b"]))]);
        store.set_highlights(OLD, &content, None, None).unwrap();
    }
    drop(store);
    // A page in the middle of the table.
    let file = folder.join("state.db");
    let mut bytes = fs::read(&file).unwrap();
    let word = b"a note";
    let at = bytes.windows(word.len()).enumerate();
    let found: Vec<usize> = at
        .filter(|(_, own)| own == word)
        .map(|(at, _)| at / 4096)
        .collect();
    let middle = found[found.len() / 2] * 4096;
    bytes[middle..middle + 4096].fill(0xa5);
    fs::write(&file, bytes).unwrap();
    let opening = open(&folder);
    assert!(opening.notice.is_some());
    let found = opening.store.unwrap().highlights(OLD).unwrap();
    let count = texts(&found).len();
    assert!((350..400).contains(&count), "{count} of 400");
}
