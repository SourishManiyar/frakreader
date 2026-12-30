//! An outline that is written into a PDF, and read back.

mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{fixture, one_at_a_time};
use frakreader_model::{
    Destination, Highlight, OutlineItem, Password, Point, Rect, Rgb, Target, WebAddress,
};
use frakreader_pdf::{Backend, Changes, Document, Error, NewOutline, PageHighlights, Pdfium};

fn save(from: &Path, password: Option<&str>, changes: Changes, to: &Path) -> Result<usize, Error> {
    let password = password.map(|password| Password::new(password.into()));
    let out = File::create(to).unwrap();
    let mut saving = Pdfium::load()?.save(from, password, changes, to, out)?;
    let mut steps = 1;
    while !saving.go_on()? {
        steps += 1;
    }
    Ok(steps)
}

fn page(page: usize, point: Option<(f32, f32)>, zoom: Option<f32>) -> Option<Target> {
    Some(Target::Page(Destination {
        page,
        point: point.map(|(x, y)| Point { x, y }),
        zoom,
    }))
}

fn item(title: &str, level: u16, target: Option<Target>) -> OutlineItem {
    OutlineItem {
        title: title.into(),
        level,
        target,
    }
}

fn web() -> Option<Target> {
    WebAddress::new("https://example.org/a(b)?c=%5C").map(Target::Web)
}

/// Everything that a title may have, and every kind of place.
fn all_sorts() -> Vec<OutlineItem> {
    vec![
        item(
            "1 Einführung – «Größe»",
            0,
            page(0, Some((70.0, 100.5)), None),
        ),
        item(
            "1.1 Χώροι ∇ × ℝⁿ ⊂ 𝔽",
            1,
            page(0, Some((0.0, 300.25)), Some(1.5)),
        ),
        item(r"\alpha (unmatched ( and \\ ) )) \", 2, page(0, None, None)),
        item("Теорема и 定理 और", 2, web()),
        item("nowhere", 3, None),
        item(&"long ä ".repeat(42), 1, page(0, Some((70.0, 0.0)), None)),
        item(
            "<</Title(x)>> endobj 5 0 R % stream",
            0,
            page(0, Some((1.0, 799.0)), None),
        ),
    ]
    .into_iter()
    .map(|own| OutlineItem {
        title: OutlineItem::one_line(&own.title),
        ..own
    })
    .collect()
}

fn outline(items: Vec<OutlineItem>, folded: &[usize]) -> Changes {
    Changes {
        pages: Vec::new(),
        outline: Some(NewOutline {
            items,
            folded: folded.to_vec(),
        }),
    }
}

fn open_with(path: &Path, password: Option<&str>) -> Box<dyn Document> {
    Pdfium::load().unwrap().open(path, password).unwrap()
}

fn read(document: &dyn Document) -> Vec<OutlineItem> {
    loop {
        if let Some(items) = document.outline().unwrap() {
            return items;
        }
    }
}

fn new_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("frakreader-outline-{}-{name}", std::process::id()))
}

fn titles(items: &[OutlineItem]) -> Vec<(String, u16)> {
    let all = items.iter().map(|own| (own.title.clone(), own.level));
    all.collect()
}

/// With both ways to list the objects of a file, with object streams, and with passwords.
#[test]
fn an_outline_is_read_back_as_it_was_written() {
    let _guard = one_at_a_time();
    let papers = [
        ("two-column-linked.pdf", None),
        ("outline-type3.pdf", None),
        ("squares.pdf", None),
        ("password-aes.pdf", Some("Erdős 42")),
        ("password-rc4.pdf", Some("walk")),
    ];
    for (name, password) in papers {
        let to = new_file(name);
        let old = fs::read(fixture(name)).unwrap();
        save(&fixture(name), password, outline(all_sorts(), &[0]), &to)
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        let new = fs::read(&to).unwrap();
        assert!(new.starts_with(&old), "{name}");
        assert!(
            new.len() - old.len() < 6000,
            "{name}: {}",
            new.len() - old.len()
        );
        let found = read(&*open_with(&to, password));
        assert_eq!(titles(&found), titles(&all_sorts()), "{name}");
        assert_eq!(found[3].target, web(), "{name}");
        let Some(Target::Page(place)) = &found[1].target else {
            panic!("{name}: it leads nowhere");
        };
        assert!((place.point.unwrap().y - 300.25).abs() < 0.1, "{name}");
        assert_eq!(place.zoom, Some(1.5));
        // Once more over that, and then none at all.
        let again = new_file("again.pdf");
        let one = vec![item("only one", 0, page(0, None, None))];
        save(&to, password, outline(one.clone(), &[]), &again).unwrap();
        assert_eq!(titles(&read(&*open_with(&again, password))), titles(&one));
        save(&again, password, outline(Vec::new(), &[]), &to).unwrap();
        assert_eq!(read(&*open_with(&to, password)), [], "{name}");
        for path in [to, again] {
            fs::remove_file(path).unwrap();
        }
    }
}

/// Both in one file, in one go.
#[test]
fn highlights_and_the_outline_are_written_together() {
    let _guard = one_at_a_time();
    let from = fixture("outline-article-linked.pdf");
    let to = new_file("both.pdf");
    let area = Rect {
        left: 150.0,
        top: 200.0,
        right: 260.0,
        bottom: 211.0,
    };
    let mark = Highlight {
        areas: vec![area],
        colour: Rgb([255, 214, 0]),
        note: "ä".into(),
    };
    let mut items = read(&*open_with(&from, None));
    items.remove(1);
    let changes = Changes {
        pages: vec![PageHighlights {
            page: 0,
            highlights: vec![mark.clone()],
        }],
        ..outline(items.clone(), &[0])
    };
    save(&from, None, changes, &to).unwrap();
    let document = open_with(&to, None);
    let found = document.highlights(0).unwrap();
    assert!(found.len() == 1 && found[0].is_same(&mark), "{found:?}");
    assert_eq!(titles(&read(&*document)), titles(&items));
    fs::remove_file(to).unwrap();
}

/// Of a file that is cut off or spoilt, nothing is written that looks as if it were right.
#[test]
fn a_damaged_file_is_refused_or_comes_out_right() {
    let _guard = one_at_a_time();
    let good = fs::read(fixture("outline-article-linked.pdf")).unwrap();
    let from = new_file("damaged.pdf");
    let to = new_file("damaged-new.pdf");
    let mut written = 0;
    for cut in [10, 40, 200, 2000, good.len() / 2] {
        let mut bad = good.clone();
        bad.truncate(good.len() - cut);
        fs::write(&from, &bad).unwrap();
        if save(&from, None, outline(all_sorts(), &[]), &to).is_ok() {
            written += 1;
            assert!(fs::read(&to).unwrap().starts_with(&bad));
            assert_eq!(titles(&read(&*open_with(&to, None))), titles(&all_sorts()));
        }
    }
    println!("{written} of 5 could be written");
    let _ = (fs::remove_file(from), fs::remove_file(to));
}

/// How another program sees it, where that is there.
#[test]
fn other_programs_see_the_same_outline() {
    let _guard = one_at_a_time();
    let to = new_file("others.pdf");
    let from = fixture("references-linked.pdf");
    save(&from, None, outline(all_sorts(), &[0]), &to).unwrap();
    let run = |program: &str, arguments: &[&str]| {
        let mut command = Command::new(program);
        let output = command.args(arguments).output().ok()?;
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let path = to.to_str().unwrap();
    if let Some(seen) = run("mutool", &["show", path, "outline"]) {
        let lines: Vec<&str> = seen.lines().collect();
        assert_eq!(lines.len(), all_sorts().len(), "{seen}");
        // Folded, and open.
        assert!(
            lines[0].starts_with('+') && lines[1].starts_with('-'),
            "{seen}"
        );
        assert!(lines[1].contains("Χώροι ∇ × ℝⁿ ⊂ 𝔽"), "{seen}");
    }
    let arguments = ["-xml", "-i", "-stdout", "-l", "1", path];
    if let Some(seen) = run("pdftohtml", &arguments) {
        assert!(seen.contains("Теорема и 定理 और"), "{seen}");
        assert!(seen.contains("Χώροι ∇ × ℝⁿ ⊂ 𝔽"), "{seen}");
    }
    fs::remove_file(to).unwrap();
}

/// A full disk, or an end at any moment: the old file is only read.
#[test]
fn whatever_breaks_off_leaves_the_old_file_as_it_was() {
    let _guard = one_at_a_time();
    let from = new_file("source.pdf");
    fs::copy(fixture("outline-article-linked.pdf"), &from).unwrap();
    let before = fs::read(&from).unwrap();
    let to = new_file("broken-off.pdf");
    let pdfium = Pdfium::load().unwrap();
    let steps = save(&from, None, outline(all_sorts(), &[]), &to).unwrap();
    assert!(steps > 5, "{steps}");
    for stop in 0..steps {
        let out = File::create(&to).unwrap();
        let changes = outline(all_sorts(), &[]);
        let mut saving = pdfium.save(&from, None, changes, &to, out).unwrap();
        for _ in 0..stop {
            assert!(!saving.go_on().unwrap(), "it is finished only in the end");
        }
        drop(saving);
        assert!(fs::read(&from).unwrap() == before);
    }
    // Every write fails there.
    let full = File::options().write(true).open("/dev/full").unwrap();
    let changes = outline(all_sorts(), &[]);
    let mut saving = pdfium.save(&from, None, changes, &to, full).unwrap();
    let failed = loop {
        match saving.go_on() {
            Ok(false) => {}
            other => break other,
        }
    };
    assert!(matches!(failed, Err(Error::Write(_))), "{failed:?}");
    // What was written is not what was wanted: it is noticed.
    let out = File::create(&to).unwrap();
    let mut saving = pdfium
        .save(&from, None, outline(all_sorts(), &[]), &to, out)
        .unwrap();
    let mut spoilt = false;
    let noticed = loop {
        let now = fs::read(&to).unwrap_or_default();
        if !spoilt && now.len() > before.len() {
            let at = now
                .windows(5)
                .rposition(|own| own == b"Einf\xfc")
                .or_else(|| now.windows(6).rposition(|own| own == b"/Title"));
            let mut now = now;
            now[at.unwrap() + 7] = b'?';
            fs::write(&to, now).unwrap();
            spoilt = true;
        }
        match saving.go_on() {
            Ok(false) => {}
            other => break other,
        }
    };
    assert!(spoilt && noticed.is_err(), "{noticed:?}");
    for path in [from, to] {
        fs::remove_file(path).unwrap();
    }
}

/// Whatever can be typed or pasted into the field for a title. Only one that begins with the signs that
/// tell another encoding, such as "þÿ", is refused, as no program could tell it from that.
#[test]
fn every_title_that_a_user_can_give_is_written() {
    let _guard = one_at_a_time();
    let to = new_file("titles.pdf");
    let long = "𝔼".repeat(OutlineItem::LONGEST);
    let all = [
        "\u{feff}x",
        "x\u{feff}",
        "a\u{0}b",
        ")",
        "(",
        "\\",
        "\\)",
        "2.1 𝔼[X]\u{301}",
        "\u{301}",
        "<</Type",
        "endobj",
        "stream\nendstream",
        "\u{ad}soft",
        "a\u{200d}b",
        "\u{202e}back",
        "\u{fffe}",
        "\u{fffd}",
        "\u{e000}",
        "\u{1b}en\u{1b}x",
        "-",
        "/",
        "%",
        "\u{a0}",
        "€ • – “”",
        "ﬁ",
        &long,
    ];
    let mut refused = Vec::new();
    let papers = [
        ("squares.pdf", None),
        ("password-aes.pdf", Some("Erdős 42")),
        ("password-rc4.pdf", Some("walk")),
    ];
    for title in all.map(OutlineItem::one_line) {
        if title.is_empty() {
            continue;
        }
        for (name, password) in papers {
            let items = vec![item(&title, 0, page(0, None, None))];
            let saved = save(&fixture(name), password, outline(items, &[]), &to);
            if saved.is_err() {
                refused.push((name, title.clone()));
            }
        }
    }
    let _ = fs::remove_file(&to);
    assert!(refused.is_empty(), "{refused:?}");
}
