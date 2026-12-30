//! Highlights in a PDF: reading them, and writing others into a copy.

mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use common::{fixture, made, one_at_a_time, open_path};
use frakreader_model::{Highlight, Image, Password, PixelFormat, PixelSize, Rect, Rgb};
use frakreader_pdf::{Backend, Changes, Document, Error, PageHighlights, Pdfium, Writable};

const YELLOW: Rgb = Rgb([255, 224, 90]);
const GREEN: Rgb = Rgb([150, 230, 120]);

fn path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn mark(left: f32, top: f32, colour: Rgb) -> Highlight {
    let area = |top| Rect {
        left,
        top,
        right: left + 80.0,
        bottom: top + 11.0,
    };
    Highlight {
        areas: vec![area(top), area(top + 14.0)],
        colour,
        note: String::new(),
    }
}

/// Writes these highlights and compares, as the app does. Returns the number of steps.
fn save(
    from: &Path,
    password: Option<&str>,
    pages: &[(usize, &[Highlight])],
    to: &Path,
) -> Result<usize, Error> {
    let pages = pages.iter().map(|(page, highlights)| PageHighlights {
        page: *page,
        highlights: highlights.to_vec(),
    });
    let password = password.map(|password| Password::new(password.into()));
    let out = File::create(to).unwrap();
    let changes = Changes {
        pages: pages.collect(),
        outline: None,
    };
    let mut saving = Pdfium::load()?.save(from, password, changes, to, out)?;
    let mut steps = 1;
    while !saving.go_on()? {
        steps += 1;
    }
    Ok(steps)
}

fn draw(document: &dyn Document, page: usize) -> Image {
    let size = PixelSize {
        width: 500,
        height: 700,
    };
    document.render(page, size, size.all()).unwrap()
}

fn assert_same(found: &[Highlight], wanted: &[Highlight]) {
    assert_eq!(found.len(), wanted.len(), "{found:?}");
    for wanted in wanted {
        assert!(found.iter().any(|f| f.is_same(wanted)), "{found:?}");
    }
}

#[test]
fn saved_highlights_are_read_back_and_nothing_else_changes() {
    let _guard = one_at_a_time();
    // With both ways to list the objects of a file, and with passwords.
    let papers = [
        ("two-column-linked.pdf", None),
        ("password-aes.pdf", Some("Erdős 42")),
        ("password-rc4.pdf", Some("walk")),
    ];
    for (name, password) in papers {
        let (old, new) = (fixture(name), path(&format!("saved-{name}")));
        let before = fs::read(&old).unwrap();
        let marks = [mark(100.0, 200.0, YELLOW), mark(300.0, 210.0, GREEN)];
        save(&old, password, &[(0, &marks)], &new).unwrap();
        assert_eq!(fs::read(&old).unwrap(), before, "{name}");
        let after = fs::read(&new).unwrap();
        assert!(after.starts_with(&before), "{name}");
        let backend = Pdfium::load().unwrap();
        let new = backend.open(&new, password).unwrap();
        assert_same(&new.highlights(0).unwrap(), &marks);
        // They are left out of the picture, which so stays grey.
        assert_eq!(draw(&*new, 0).format, PixelFormat::Grey);
        assert_eq!(new.writable(), Writable::Yes);
        if password.is_some() {
            let without = backend.open(&path(&format!("saved-{name}")), None);
            assert!(matches!(without, Err(Error::Password)), "{name}");
        }
    }
}

#[test]
fn saving_again_and_again_adds_little_and_doubles_nothing() {
    let _guard = one_at_a_time();
    let mut from = fixture("links-linked.pdf");
    let first = fs::metadata(&from).unwrap().len();
    let mut marks: Vec<Highlight> = Vec::new();
    for round in 0..6u8 {
        // Now and then one is removed or gets another colour.
        match round {
            3 => drop(marks.remove(0)),
            4 => marks[0].colour = GREEN,
            _ => marks.push(mark(100.0, 100.0 + 40.0 * f32::from(round), YELLOW)),
        }
        let to = path(&format!("again-{round}.pdf"));
        save(&from, None, &[(1, &marks)], &to).unwrap();
        let document = open_path(&to);
        assert_same(&document.highlights(1).unwrap(), &marks);
        assert!(document.highlights(0).unwrap().is_empty());
        from = to;
    }
    let grown = fs::metadata(&from).unwrap().len() - first;
    assert!(grown < 12_000, "{grown} bytes");
}

/// A page with what other programs may have left there: a highlight with a note and the
/// window for that, an underline, one that is hidden, one that is slanted, and one that has
/// neither an appearance nor corners.
fn annotated(name: &str, page: &str) -> PathBuf {
    let annotation = |kind: &str, more: &str| format!("<</Type/Annot/Subtype/{kind}{more}>>");
    let corners = "/Rect[100 700 200 712]/QuadPoints[100 712 200 712 100 700 200 700]";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        format!(
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Resources<<>>{page}\
             /Annots[4 0 R 5 0 R 6 0 R 7 0 R 8 0 R 9 0 R]>>"
        ),
        annotation("Underline", &format!("/C[1 0 0]{corners}")),
        annotation(
            "Highlight",
            &format!("/C[1 0 0]/CA 0.5/Contents(Why?)/T(Ann)/NM(x1)/Popup 6 0 R{corners}"),
        ),
        annotation("Popup", "/Parent 5 0 R/Rect[300 700 400 760]"),
        annotation("Highlight", &format!("/F 2/C[0 1 0]{corners}")),
        annotation(
            "Highlight",
            "/C[0 1 0]/Rect[300 300 400 400]/QuadPoints[300 310 390 400 310 300 400 390]",
        ),
        annotation("Highlight", "/C[0 0 1]/Rect[100 600 200 612]"),
    ];
    drop(made(name, &objects));
    path(name)
}

#[test]
fn highlights_of_other_programs_are_read_and_the_rest_stays_with_pdfium() {
    let _guard = one_at_a_time();
    let document = open_path(&annotated("annotated.pdf", ""));
    let found = document.highlights(0).unwrap();
    let area = Rect {
        left: 100.0,
        top: 88.0,
        right: 200.0,
        bottom: 100.0,
    };
    // Half as strong as its colour says.
    let noted = Highlight {
        areas: vec![area],
        colour: Rgb([255, 128, 128]),
        note: "Why?".into(),
    };
    let bare = Highlight {
        areas: vec![Rect {
            top: 188.0,
            bottom: 200.0,
            ..area
        }],
        colour: Rgb([0, 0, 255]),
        note: String::new(),
    };
    assert_same(&found, &[noted, bare]);
    let image = draw(&*document, 0);
    let pixel = |x: usize, y: usize| {
        // The page has 600 by 800 points.
        let at = (y * 700 / 800 * 500 + x * 500 / 600) * 4;
        [image.pixels[at], image.pixels[at + 1], image.pixels[at + 2]]
    };
    assert_eq!(pixel(150, 94), [255; 3], "the highlight is left to the app");
    assert_ne!(pixel(350, 450), [255; 3], "not the slanted one");
    let red = (88..104).any(|y| pixel(150, y)[1] < 200);
    assert!(red, "nor the underline");
}

#[test]
fn a_note_stays_with_its_highlight_and_goes_with_it() {
    let _guard = one_at_a_time();
    let old = annotated("noted.pdf", "");
    let found = open_path(&old).highlights(0).unwrap();
    let noted = found.iter().find(|h| !h.note.is_empty()).unwrap();
    let others: Vec<Highlight> = found
        .iter()
        .filter(|h| h.note.is_empty())
        .cloned()
        .collect();

    let recoloured = Highlight {
        colour: GREEN,
        ..noted.clone()
    };
    let wanted = [&others[..], &[recoloured]].concat();
    let new = path("noted-green.pdf");
    save(&old, None, &[(0, &wanted)], &new).unwrap();
    assert_same(&open_path(&new).highlights(0).unwrap(), &wanted);
    let added = |new: &Path| {
        let (old, new) = (fs::read(&old).unwrap(), fs::read(new).unwrap());
        String::from_utf8_lossy(&new[old.len()..]).into_owned()
    };
    let text = added(&new);
    assert!(text.contains("(Ann)") && text.contains("(x1)"), "{text}");

    let new = path("noted-gone.pdf");
    save(&old, None, &[(0, &others)], &new).unwrap();
    assert_same(&open_path(&new).highlights(0).unwrap(), &others);
    let text = added(&new);
    // The highlight and the window of its note, and nothing else.
    assert!(text.contains("4 0 R  7 0 R  8 0 R  9 0 R"), "{text}");
}

/// A page that the file itself turns, and one that shows only a part of its paper.
#[test]
fn areas_are_right_on_pages_that_are_turned_or_cut() {
    let _guard = one_at_a_time();
    for (name, page) in [
        ("turned-90.pdf", "/Rotate 90"),
        ("turned-180.pdf", "/Rotate 180"),
        ("cut.pdf", "/CropBox[50 60 550 700]"),
    ] {
        let old = annotated(name, page);
        let marks = [mark(120.0, 150.0, YELLOW)];
        let new = path(&format!("marked-{name}"));
        save(&old, None, &[(0, &marks)], &new).unwrap();
        assert_same(&open_path(&new).highlights(0).unwrap(), &marks);
    }
}

#[test]
fn a_file_that_ends_without_a_new_line_or_begins_with_something_else() {
    let _guard = one_at_a_time();
    let bytes = fs::read(annotated("plain.pdf", "")).unwrap();
    let marks = [mark(120.0, 150.0, YELLOW)];
    let cut = path("no-new-line.pdf");
    fs::write(&cut, bytes.trim_ascii_end()).unwrap();
    let new = path("no-new-line-saved.pdf");
    save(&cut, None, &[(0, &marks)], &new).unwrap();
    assert_same(&open_path(&new).highlights(0).unwrap(), &marks);

    // All places in it are wrong by some bytes. Either it is right, or it is refused.
    let late = path("late.pdf");
    fs::write(&late, [b"HTTP/1.1 200 OK\r\n\r\n", &bytes[..]].concat()).unwrap();
    if save(&late, None, &[(0, &marks)], &new).is_ok() {
        assert_same(&open_path(&new).highlights(0).unwrap(), &marks);
    }
}

#[test]
fn a_damaged_file_is_never_made_worse() {
    let _guard = one_at_a_time();
    let good = fs::read(fixture("links-linked.pdf")).unwrap();
    let marks = [mark(120.0, 150.0, YELLOW)];
    for cut in [good.len() / 2, good.len() - 400, good.len() - 20] {
        let old = path("damaged.pdf");
        fs::write(&old, &good[..cut]).unwrap();
        let new = path("damaged-saved.pdf");
        let saved = save(&old, None, &[(0, &marks)], &new);
        assert_eq!(fs::read(&old).unwrap(), &good[..cut]);
        assert!(
            saved.is_err(),
            "cut at {cut}: it has no list of its objects"
        );
    }
}

#[test]
fn a_paper_that_forbids_changes_says_so() {
    let _guard = one_at_a_time();
    // It opens without a password, but allows nothing.
    let backend = Pdfium::load().unwrap();
    let document = backend.open(&fixture("forbidden.pdf"), None).unwrap();
    assert_eq!(document.writable(), Writable::Forbidden);
    let owner = backend.open(&fixture("forbidden.pdf"), Some("owner of the paper"));
    assert_eq!(owner.unwrap().writable(), Writable::Yes);
}

#[test]
fn a_signed_paper_says_so() {
    let _guard = one_at_a_time();
    let objects = |signature: &str| {
        [
            "<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[4 0 R]/SigFlags 3>>>>".to_owned(),
            "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
            "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Annots[4 0 R]>>".into(),
            format!("<</Type/Annot/Subtype/Widget/FT/Sig/T(S)/Rect[0 0 0 0]{signature}>>"),
            "<</Type/Sig/Filter/Adobe.PPKLite/ByteRange[0 1 2 3]/Contents<30820102>>>".into(),
        ]
    };
    let signed = made("signed.pdf", &objects("/V 5 0 R"));
    assert_eq!(signed.writable(), Writable::Signed);
    let empty = made("not-signed-yet.pdf", &objects(""));
    assert_eq!(empty.writable(), Writable::Yes);
}

/// Where the last object of this kind is, and its number.
fn last_object(bytes: &[u8], what: &str) -> Option<(usize, u32)> {
    let at = |what: &str, end: usize| {
        let mut all = bytes[..end].windows(what.len());
        all.rposition(|own| own == what.as_bytes())
    };
    let found = at(what, bytes.len())?;
    let start = at(" 0 obj", found)?;
    let digits = bytes[..start].iter().rev();
    let digits = digits.take_while(|byte| byte.is_ascii_digit()).count();
    let number = std::str::from_utf8(&bytes[start - digits..start]).ok()?;
    Some((found, number.parse().ok()?))
}

/// Papers made by LaTeX pack their pages. Some programs that have to repair a file, as it is damaged
/// elsewhere, take what is packed for newer than what is not, and would show the page as it was.
#[test]
fn a_page_that_was_packed_is_packed_again() {
    let _guard = one_at_a_time();
    let paper = fixture("links-linked.pdf");
    let old = fs::read(&paper).unwrap();
    let (_, packed_before) = last_object(&old, "/ObjStm").expect("the paper packs its objects");
    let marks = [mark(120.0, 150.0, YELLOW)];
    let new = path("packed.pdf");
    save(&paper, None, &[(0, &marks)], &new).unwrap();
    let bytes = fs::read(&new).unwrap();
    let added = &bytes[old.len()..];
    let (at, number) = last_object(added, "/ObjStm").expect("what is added is packed as well");
    // Such programs unpack in the order of the numbers.
    assert!(number > packed_before, "{number} after {packed_before}");
    let has = |what: &[u8]| added[at..].windows(what.len()).any(|own| own == what);
    assert!(has(b"/Annots") && has(b"/Type/Page"));
    assert_same(&open_path(&new).highlights(0).unwrap(), &marks);
    // Once more on top of it.
    let more = [mark(120.0, 150.0, YELLOW), mark(120.0, 300.0, GREEN)];
    let newer = path("packed-again.pdf");
    save(&new, None, &[(0, &more)], &newer).unwrap();
    assert_same(&open_path(&newer).highlights(0).unwrap(), &more);
    let bytes = fs::read(&newer).unwrap();
    let (_, last) = last_object(&bytes, "/ObjStm").unwrap();
    assert!(last > number, "{last} after {number}");
}

/// What is packed is encrypted as a whole, which only PDFium can do. So nothing changes there.
#[test]
fn a_page_of_a_paper_with_a_password_is_not_packed() {
    let _guard = one_at_a_time();
    for (name, password) in [
        ("password-aes.pdf", "Erdős 42"),
        ("password-rc4.pdf", "walk"),
    ] {
        let old = fs::read(fixture(name)).unwrap();
        let new = path("packed-password.pdf");
        let marks = [mark(120.0, 150.0, YELLOW)];
        save(&fixture(name), Some(password), &[(0, &marks)], &new).unwrap();
        let bytes = fs::read(&new).unwrap();
        assert_eq!(last_object(&bytes[old.len()..], "/ObjStm"), None, "{name}");
    }
}

/// MuPDF reads nothing after such an object, so it would never show the highlight.
#[test]
fn a_file_with_an_object_that_cannot_be_read_is_refused() {
    let _guard = one_at_a_time();
    let good = fs::read(fixture("links-linked.pdf")).unwrap();
    let old = path("unreadable-object.pdf");
    // Nothing leads to it, so that the paper itself is read as before.
    let what = b"\n9999 0 obj\n<</Broken(>>\nendobj\n";
    let mut bytes = good.clone();
    bytes.splice(good.len()..good.len(), what.iter().copied());
    let last = "startxref\n";
    let at = good
        .windows(last.len())
        .rposition(|own| own == last.as_bytes());
    bytes.extend_from_slice(&good[at.unwrap()..]);
    fs::write(&old, &bytes).unwrap();
    assert!(open_path(&old).page_count() > 0);
    let marks = [mark(120.0, 150.0, YELLOW)];
    let new = path("unreadable-object-saved.pdf");
    let saved = save(&old, None, &[(0, &marks)], &new);
    assert!(matches!(saved, Err(Error::Document(_))), "{saved:?}");
}

/// As when a highlight was made and removed again. PDFium then writes nothing but how the paper is
/// encrypted, if that had no number.
#[test]
fn a_paper_with_a_password_is_saved_without_a_change() {
    let _guard = one_at_a_time();
    for (name, password) in [
        ("password-aes.pdf", "Erdős 42"),
        ("password-rc4.pdf", "walk"),
    ] {
        let new = path("password-no-change.pdf");
        save(&fixture(name), Some(password), &[(0, &[])], &new).expect(name);
        let written = Pdfium::load().unwrap().open(&new, Some(password));
        assert_eq!(written.expect(name).highlights(0).unwrap(), [], "{name}");
    }
}

/// A wrong byte in what is packed: programs that repair such a file may read numbers in there that
/// belong to what is added.
#[test]
fn a_file_with_wrong_packed_objects_is_refused() {
    let _guard = one_at_a_time();
    let good = fs::read(fixture("links-linked.pdf")).unwrap();
    let (at, _) = last_object(&good, "/ObjStm").unwrap();
    let end = good[at..].windows(9).position(|own| own == b"endstream");
    let mut bytes = good.clone();
    // The last ones are only a sum, which nobody else looks at.
    bytes[at + end.unwrap() - 3] ^= 0x10;
    let old = path("wrong-packed.pdf");
    fs::write(&old, bytes).unwrap();
    assert!(open_path(&old).page_count() > 0);
    let marks = [mark(120.0, 150.0, YELLOW)];
    let saved = save(&old, None, &[(0, &marks)], &path("wrong-packed-saved.pdf"));
    assert!(matches!(saved, Err(Error::Document(_))), "{saved:?}");
}
