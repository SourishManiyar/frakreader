//! Links and the outline: what there is and where it leads.

mod common;

use common::{made, one_at_a_time, open};
use frakreader_model::{Destination, Link, OutlineItem, PageText, PixelSize, Point, Target};
use frakreader_pdf::Document;

fn links(document: &dyn Document, page: usize) -> Vec<Link> {
    // Each call gets further, so a page with few targets needs few of them.
    for _ in 0..200 {
        if let Some(links) = document.links(page).expect("the page can be read") {
            return links;
        }
    }
    panic!("the links are never finished");
}

fn destination(link: &Link) -> Destination {
    match &link.target {
        Target::Page(destination) => *destination,
        other => panic!("{other:?} is not a page"),
    }
}

/// The characters whose middle lies in the link.
fn text_in(text: &PageText, link: &Link) -> String {
    let area = link.bounds;
    let inside = text.chars.iter().filter(|c| {
        let x = (c.bounds.left + c.bounds.right) / 2.0;
        let y = (c.bounds.top + c.bounds.bottom) / 2.0;
        (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
    });
    inside.map(|c| c.value).collect::<String>().trim().into()
}

/// The text from this point on, down the page, as far as a heading or equation reaches.
fn text_below(text: &PageText, point: Point) -> String {
    let below = text.chars.iter().filter(|c| {
        let middle = (c.bounds.top + c.bounds.bottom) / 2.0;
        (point.y..point.y + 50.0).contains(&middle)
    });
    below.map(|c| c.value).collect()
}

/// Every reference in the linked fixtures shows a number. That number must be found just
/// below the place the link leads to, in the form in which it is announced there.
#[test]
fn each_link_leads_to_what_it_names() {
    let _guard = one_at_a_time();
    let mut checked = 0;
    for name in [
        "links-linked.pdf",
        "shared-numbering-linked.pdf",
        "heading-styles-linked.pdf",
        "two-column-linked.pdf",
    ] {
        let document = open(name);
        let texts: Vec<_> = (0..document.page_count())
            .map(|page| document.text(page).expect("text extracts"))
            .collect();
        for page in 0..document.page_count() {
            for link in links(&*document, page) {
                let Target::Page(target) = link.target else {
                    continue;
                };
                let number = text_in(&texts[page], &link);
                let point = target.point.expect("hyperref gives a point");
                let found = text_below(&texts[target.page], point);
                let announced = [
                    format!("Theorem {number}"),
                    format!("THEOREM {number}"),
                    format!("Lemma {number}"),
                    format!("Proposition {number}"),
                    format!("Corollary {number}"),
                    format!("Definition {number}"),
                    format!("Remark {number}"),
                    format!("({number})"),
                    format!("[{number}]"),
                ];
                let is_section = found.trim_start().starts_with(&number);
                assert!(
                    is_section || announced.iter().any(|a| found.contains(a.as_str())),
                    "{name}: {number:?} on page {page} leads to {target:?}: {found:?}"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 15, "only {checked} links were checked");
}

#[test]
fn a_link_over_a_line_end_is_several_boxes_and_dangerous_ones_are_left_out() {
    let _guard = one_at_a_time();
    let document = open("links-linked.pdf");
    let links = links(&*document, 0);
    let text = document.text(0).expect("text extracts");
    let web: Vec<(&str, String)> = links
        .iter()
        .filter_map(|link| match &link.target {
            Target::Web(address) => Some((address.as_str(), text_in(&text, link))),
            Target::Page(_) => None,
        })
        .collect();
    let pond = "https://example.org/pond?stones=9&rest=1#top";
    let parts: Vec<&String> = web
        .iter()
        .filter(|(to, _)| *to == pond)
        .map(|(_, t)| t)
        .collect();
    assert_eq!(parts.len(), 3, "{web:?}");
    assert!(parts[0].starts_with("a page of the parish"));
    assert!(parts[2].ends_with("line"), "{parts:?}");
    assert!(
        web.iter()
            .any(|(to, text)| *to == "mailto:warden@example.org" && text == "the warden")
    );
    // The two others on this page start a program and open a file.
    assert_eq!(links.len(), 5 + 3 + 1);
}

/// A document with pages of the given attributes. The first page has these annotations.
/// Pages are objects 3, 4 and so on.
fn with_annotations(name: &str, pages: &[&str], annotations: &str) -> Box<dyn Document> {
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", i + 3)).collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R/Dests<</good[4 0 R/XYZ 100 700 2]/lost 99 0 R/loop/loop>>>>"
            .to_owned(),
        format!(
            "<</Type/Pages/Kids[{}]/Count {}>>",
            kids.join(" "),
            pages.len()
        ),
    ];
    for (number, attributes) in pages.iter().enumerate() {
        let annotations = if number == 0 { annotations } else { "" };
        objects.push(format!(
            "<</Type/Page/Parent 2 0 R{attributes}/Annots[{annotations}]>>"
        ));
    }
    made(name, &objects)
}

const PLAIN: &str = "/MediaBox[0 0 600 800]";

fn link(what: &str) -> String {
    format!("<</Type/Annot/Subtype/Link/Rect[10 700 60 720]{what}>>")
}

#[test]
fn every_form_of_destination_gives_its_page_and_point() {
    let _guard = one_at_a_time();
    let at = |x, y| Some(Point { x, y });
    let cases = [
        ("/Dest[4 0 R/XYZ 100 700 2]", at(100.0, 100.0), Some(2.0)),
        ("/Dest[4 0 R/XYZ 100 700 0]", at(100.0, 100.0), None),
        ("/Dest[4 0 R/XYZ null 700 null]", at(0.0, 100.0), None),
        ("/Dest[4 0 R/XYZ null null null]", None, None),
        ("/Dest[4 0 R/Fit]", None, None),
        ("/Dest[4 0 R/FitH 650]", at(0.0, 150.0), None),
        ("/Dest[4 0 R/FitR 20 30 200 500]", at(20.0, 300.0), None),
        ("/Dest/good", at(100.0, 100.0), Some(2.0)),
        ("/A<</S/GoTo/D/good>>", at(100.0, 100.0), Some(2.0)),
        ("/A<</S/GoTo/D[4 0 R/Fit]>>", None, None),
        // A position that makes no sense still leads to the page.
        ("/Dest[4 0 R/XYZ]", None, None),
        ("/Dest[4 0 R/Nonsense 1 2 3]", None, None),
    ];
    for (what, point, zoom) in cases {
        let document = with_annotations("destinations.pdf", &[PLAIN, PLAIN], &link(what));
        let found = links(&*document, 0);
        assert_eq!(found.len(), 1, "{what}");
        let target = destination(&found[0]);
        assert_eq!((target.page, target.zoom), (1, zoom), "{what}");
        match (target.point, point) {
            (Some(a), Some(b)) => {
                assert!(
                    (a.x - b.x).abs() < 0.1 && (a.y - b.y).abs() < 0.1,
                    "{what} {a:?}"
                );
            }
            (a, b) => assert_eq!(a, b, "{what}"),
        }
        let bounds = found[0].bounds;
        assert!((bounds.top - 80.0).abs() < 0.1 && (bounds.bottom - 100.0).abs() < 0.1);
    }
}

#[test]
fn a_cropped_or_turned_page_moves_the_point() {
    let _guard = one_at_a_time();
    for (attributes, x, y) in [
        ("/MediaBox[0 0 600 800]/CropBox[50 60 550 740]", 50.0, 40.0),
        ("/MediaBox[0 0 600 800]/Rotate 90", 700.0, 100.0),
        ("/MediaBox[-100 -100 500 700]", 200.0, 0.0),
    ] {
        let to = link("/Dest[4 0 R/XYZ 100 700 null]");
        let document = with_annotations("cropped.pdf", &[PLAIN, attributes], &to);
        let point = destination(&links(&*document, 0)[0]).point.unwrap();
        assert!(
            (point.x - x).abs() < 0.1 && (point.y - y).abs() < 0.1,
            "{attributes}: {point:?}"
        );
    }
}

#[test]
fn broken_and_dangerous_links_are_left_out() {
    let _guard = one_at_a_time();
    let bad = [
        "",
        "/Dest[99 0 R/XYZ 0 0 0]",
        "/Dest[7/XYZ 0 0 0]",
        "/Dest[-1/Fit]",
        "/Dest[]",
        "/Dest 5",
        "/Dest/missing",
        "/Dest/lost",
        "/Dest/loop",
        "/A 77 0 R",
        "/A<</S/GoTo>>",
        "/A<</S/GoTo/D/missing>>",
        "/A<</S/GoToR/F(other.pdf)/D[1/Fit]>>",
        "/A<</S/GoToE/F(other.pdf)/D[1/Fit]>>",
        "/A<</S/Launch/F(/usr/bin/true)>>",
        "/A<</S/JavaScript/JS(app.alert(1))>>",
        "/A<</S/URI/URI(file:///etc/passwd)>>",
        "/A<</S/URI/URI(javascript:1)>>",
        "/A<</S/URI/URI()>>",
        "/A<</S/URI>>",
    ];
    for what in bad {
        let document = with_annotations("broken.pdf", &[PLAIN, PLAIN], &link(what));
        assert_eq!(links(&*document, 0), [], "{what}");
    }
    // One of them does not hide the others, nor does a box without an area.
    let good = link("/Dest[4 0 R/Fit]");
    let flat = "<</Subtype/Link/Rect[10 10 10 10]/Dest[4 0 R/Fit]>>";
    let all = bad.map(link).join(" ") + flat + &good;
    let document = with_annotations("mixed.pdf", &[PLAIN, PLAIN], &all);
    assert_eq!(links(&*document, 0).len(), 1);
}

/// A point off the page is reported as it is. `frakreader-render` stops at the page's edge.
#[test]
fn a_point_off_the_page_is_no_error() {
    let _guard = one_at_a_time();
    for what in ["99999 -99999", "1e30 1e30", "-5 1e39"] {
        let to = link(&format!("/Dest[4 0 R/XYZ {what} 1]"));
        let document = with_annotations("off.pdf", &[PLAIN, PLAIN], &to);
        let target = destination(&links(&*document, 0)[0]);
        assert_eq!(target.page, 1);
        assert!(
            target
                .point
                .is_none_or(|p| p.x.is_finite() && p.y.is_finite())
        );
    }
}

/// PDFium finds the next link from any annotation, so one after a note is found twice.
#[test]
fn links_among_other_annotations_are_listed_once() {
    let _guard = one_at_a_time();
    let note = "<</Subtype/Text/Rect[0 0 9 9]>>";
    let (a, b) = (link("/Dest[4 0 R/Fit]"), link("/Dest[3 0 R/Fit]"));
    let all = format!("{note}{note}{a}{note}{b}{note}");
    let document = with_annotations("notes.pdf", &[PLAIN, PLAIN], &all);
    let pages: Vec<usize> = links(&*document, 0)
        .iter()
        .map(|link| destination(link).page)
        .collect();
    assert_eq!(pages, [1, 0]);
}

/// Each target page has to be opened once, which must not hold up rendering.
#[test]
fn links_to_very_many_pages_come_in_several_steps() {
    let _guard = one_at_a_time();
    let pages = vec![PLAIN; 2000];
    let all: String = (0..2000)
        .map(|i| link(&format!("/Dest[{} 0 R/XYZ 0 {i} 0]", i + 3)))
        .collect();
    let document = with_annotations("many.pdf", &pages, &all);
    let mut slowest = std::time::Duration::ZERO;
    for _ in 0..3000 {
        let start = std::time::Instant::now();
        let links = document.links(0).unwrap();
        slowest = slowest.max(start.elapsed());
        if let Some(links) = links {
            assert_eq!(links.len(), 2000);
            assert_eq!(destination(&links[1999]).page, 1999);
            println!("slowest step {slowest:?}");
            return;
        }
    }
    panic!("the links are never finished");
}

/// Reading links must not cost a scan its decoded image: the open page stays open.
#[test]
fn reading_links_of_another_page_changes_nothing_about_rendering() {
    let _guard = one_at_a_time();
    let document = open("links-linked.pdf");
    let size = PixelSize {
        width: 600,
        height: 776,
    };
    let before = document.render(1, size, size.all()).unwrap();
    assert!(!links(&*document, 0).is_empty());
    assert!(document.links(17).is_err(), "there is no such page");
    assert!(document.render(1, size, size.all()).unwrap() == before);
}

fn outline(document: &dyn Document) -> Vec<OutlineItem> {
    for _ in 0..2000 {
        if let Some(outline) = document.outline().expect("the outline can be read") {
            return outline;
        }
    }
    panic!("the outline is never finished");
}

#[test]
fn the_outline_names_the_sections_and_leads_to_them() {
    let _guard = one_at_a_time();
    let document = open("links-linked.pdf");
    let outline = outline(&*document);
    let entries: Vec<(&str, u16)> = outline.iter().map(|i| (&*i.title, i.level)).collect();
    let expected = [
        ("The path", 0),
        ("Stones", 1),
        ("A rest", 0),
        ("Where to rest", 1),
        ("Several rests", 0),
        ("Counting", 1),
    ];
    assert_eq!(entries, expected);
    for item in &outline {
        let Some(Target::Page(target)) = item.target else {
            panic!("{item:?} leads nowhere");
        };
        let text = document.text(target.page).expect("text extracts");
        let found = text_below(&text, target.point.expect("a point"));
        assert!(found.contains(&item.title), "{item:?} leads to {found:?}");
    }
    assert_eq!(self::outline(&*open("links-plain.pdf")), []);
}

/// A document of three pages whose outline has these entries. The first is object 10.
fn with_outline(name: &str, entries: &[String]) -> Box<dyn Document> {
    let page = "<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]>>".to_owned();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R/Outlines 6 0 R>>".to_owned(),
        "<</Type/Pages/Kids[3 0 R 4 0 R 5 0 R]/Count 3>>".to_owned(),
        page.clone(),
        page.clone(),
        page,
        "<</Type/Outlines/First 10 0 R/Last 10 0 R>>".to_owned(),
        "null".to_owned(),
        "null".to_owned(),
        "null".to_owned(),
    ];
    objects.extend_from_slice(entries);
    made(name, &objects)
}

#[test]
fn an_outline_that_contains_itself_ends() {
    let _guard = one_at_a_time();
    let entry = |title, links| format!("<</Title({title}){links}/Dest[4 0 R/XYZ 0 700 0]>>");
    let entries = [
        entry("a", "/First 11 0 R/Next 12 0 R"),
        entry("b", "/First 10 0 R/Next 11 0 R"), // its own grandchild and its own sibling
        entry("c", "/Next 10 0 R/First 12 0 R"),
    ];
    let outline = outline(&*with_outline("cyclic.pdf", &entries));
    let found: Vec<(&str, u16)> = outline.iter().map(|i| (&*i.title, i.level)).collect();
    assert_eq!(found, [("a", 0), ("b", 1), ("c", 0)]);
}

#[test]
fn a_very_deep_outline_is_flattened_and_a_very_long_one_is_cut() {
    let _guard = one_at_a_time();
    let chain = |link: &str, length: usize| -> Vec<String> {
        (0..length)
            .map(|i| format!("<</Title({i})/{link} {} 0 R>>", i + 11))
            .collect()
    };
    let deep = outline(&*with_outline("deep.pdf", &chain("First", 3000)));
    assert_eq!(deep.len(), 3000);
    assert_eq!((deep[2].level, deep[2999].level), (2, 15));
    let long = with_outline("long.pdf", &chain("Next", 20_000));
    let start = std::time::Instant::now();
    assert!(long.outline().unwrap().is_none());
    println!("reading 5000 entries takes {:?}", start.elapsed());
    let long = outline(&*long);
    assert_eq!((long.len(), &*long[4999].title), (5000, "4999"));
}

/// One long title that every entry refers to makes a small file with a huge outline.
#[test]
fn endless_titles_do_not_fill_the_memory() {
    let _guard = one_at_a_time();
    let mut entries: Vec<String> = (0..1000)
        .map(|i| format!("<</Title 1010 0 R/Next {} 0 R>>", i + 11))
        .collect();
    entries.push(format!("({})", "long ".repeat(50_000)));
    let outline = outline(&*with_outline("titles.pdf", &entries));
    assert!((1..20).contains(&outline.len()), "{}", outline.len());
    assert!(outline.iter().all(|item| item.title.len() <= 300));
}

#[test]
fn entries_without_a_usable_target_stay_in_the_outline() {
    let _guard = one_at_a_time();
    let entries = [
        "<</Title(part)/First 11 0 R/Next 14 0 R>>",
        "<</Title(file)/A<</S/GoToR/F(x.pdf)/D[1/Fit]>>/Next 12 0 R>>",
        "<</Title(web)/A<</S/URI/URI(https://a.org)>>/Next 13 0 R>>",
        "<</Title(gone)/Dest[99 0 R/Fit]>>",
        "<</Dest[5 0 R/Fit]>>",
    ]
    .map(String::from);
    let outline = outline(&*with_outline("targets.pdf", &entries));
    let page = |item: &OutlineItem| match &item.target {
        None => "none".to_owned(),
        Some(Target::Web(address)) => address.as_str().to_owned(),
        Some(Target::Page(to)) => to.page.to_string(),
    };
    let found: Vec<(&str, u16, String)> = outline
        .iter()
        .map(|item| (&*item.title, item.level, page(item)))
        .collect();
    let expected = [
        ("part", 0, "none"),
        ("file", 1, "none"),
        ("web", 1, "https://a.org"),
        ("gone", 1, "none"),
        ("…", 0, "2"),
    ];
    assert_eq!(found, expected.map(|(t, l, p)| (t, l, p.to_owned())));
}

/// The user's files are never modified, whatever is done with them.
#[test]
fn files_stay_exactly_as_they_are() {
    let _guard = one_at_a_time();
    let folder = common::fixture("");
    let mut checked = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        // Those with a password have a test of their own.
        if !name.ends_with(".pdf") || name.starts_with("password") {
            continue;
        }
        let state = || {
            let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
            (std::fs::read(&path).unwrap(), modified)
        };
        let before = state();
        let document = common::open_path(&path);
        outline(&*document);
        let size = PixelSize {
            width: 300,
            height: 400,
        };
        for page in 0..document.page_count() {
            links(&*document, page);
            document.text(page).unwrap();
            document.render(page, size, size.all()).unwrap();
        }
        document.rest();
        drop(document);
        assert!(state() == before, "{} has changed", path.display());
        checked += 1;
    }
    assert!(checked >= 10, "only {checked} files");
}
