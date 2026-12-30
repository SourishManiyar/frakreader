//! What the preview of a link shows once the index is there, from the letters of a page to the
//! lines that are seen.

use super::*;
use crate::index::tests::{PAGE, index, page};
use crate::passage::{Kind, Layout, Pages, Passage, passage};
use crate::text::TextLayer;

const FULL: &str = "We have a word here, and now more of them for a full line.";

struct Paper {
    index: Index,
    layouts: Vec<Layout>,
    stops: HashMap<usize, Vec<Point>>,
}

impl Pages for Paper {
    fn count(&self) -> usize {
        self.layouts.len()
    }
    fn layout(&self, page: usize) -> Option<&Layout> {
        self.layouts.get(page)
    }
    fn stops(&self, page: usize) -> &[Point] {
        self.stops.get(&page).map_or(&[], Vec::as_slice)
    }
}

type Line<'a> = (&'a str, f32, f32);

/// A paper with this sentence on its first page, and these lines on the second one.
fn paper(sentence: &str, second: &[Line]) -> Paper {
    let first = page(&[
        (FULL, 50.0, 60.0),
        (FULL, 50.0, 72.0),
        (sentence, 50.0, 84.0),
        (FULL, 50.0, 96.0),
    ]);
    let pages = vec![first, page(second)];
    let layouts = pages.iter().map(|page: &TextLayer| Layout::new(page, PAGE));
    Paper {
        layouts: layouts.collect(),
        index: index(pages),
        stops: HashMap::new(),
    }
}

/// Three entries. The first ends with a short line of digits, the second with words, and the
/// third has only one line.
const ENTRIES: [Line; 8] = [
    ("*References|", 50.0, 140.0),
    (
        "[1] C. Durrett, Kites of all kinds, in: Kites and strings,",
        50.0,
        180.0,
    ),
    ("175-194.", 70.0, 192.0),
    (
        "[2] A. Nobody, More kites, a second volume with many of them,",
        50.0,
        204.0,
    ),
    ("Imaginary Press, 1995.", 70.0, 216.0),
    (
        "[3] B. Nobody, The last kite, Imaginary Press, 1996.",
        50.0,
        228.0,
    ),
    (
        "[4] D. Nobody, No kites, a third volume without any of them,",
        50.0,
        240.0,
    ),
    ("Imaginary Press, 1997.", 70.0, 252.0),
];
/// Where each of the entries begins, and where its last line does.
const PLACES: [(f32, f32); 4] = [
    (180.0, 192.0),
    (204.0, 216.0),
    (228.0, 228.0),
    (240.0, 252.0),
];
const CITING: &str = "This is in [1], and in [2], and in [3], and also in [4] now.";

impl Paper {
    /// The links on the numbers of the entries, each this far above what it names.
    fn links(&self, above: f32) -> Vec<(usize, Link)> {
        let mentions = self.index.mentions.iter();
        let links = mentions.map(|mention| {
            let start = self.index.target(mention).expect("they all lead somewhere");
            let to = Destination {
                page: start.page,
                point: Some(Point {
                    x: 40.0,
                    y: start.area.top - above,
                }),
                zoom: None,
            };
            let place = &mention.places[0];
            let link = Link {
                bounds: place.area,
                target: Target::Page(to),
            };
            (place.page, link)
        });
        links.collect()
    }

    /// Shows the links as the app does: they are corrected, and previews know where the others lead.
    fn open(&mut self, mut links: Vec<(usize, Link)>) -> Vec<Passage> {
        compare(&mut self.index, &links);
        for (page, link) in &mut links {
            correct(&self.index, *page, std::slice::from_mut(link));
        }
        links
            .iter()
            .for_each(|(_, link)| add_stop(&mut self.stops, link));
        let shown = links.iter().map(|(_, link)| {
            let Target::Page(to) = link.target else {
                panic!("it leads to a page")
            };
            passage(self, to.page, to.point).expect("all pages are known")
        });
        shown.collect()
    }
}

#[track_caller]
fn shows(found: &Passage, label: &str, (first, last): (f32, f32)) {
    assert_eq!(
        (found.kind, found.title.as_deref()),
        (Kind::Reference, Some(label)),
        "{found:?}"
    );
    let [part] = found.parts.as_slice() else {
        panic!("{found:?}")
    };
    let top = (first - 7.0..=first).contains(&part.area.top);
    let bottom = (last + 10.0..=last + 17.0).contains(&part.area.bottom);
    assert!(top && bottom, "{label} from {first} to {last}: {found:?}");
}

/// Links that lead onto the last line of the entry before, be it digits, words, or the only one.
#[test]
fn a_link_one_line_too_high_shows_the_entry_that_it_names() {
    let mut paper = paper(CITING, &ENTRIES);
    let links = paper.links(9.0);
    assert_eq!(links.len(), 4);
    let shown = paper.open(links);
    assert!(!paper.index.high_links, "they are not that high");
    for (number, found) in shown.iter().enumerate() {
        shows(found, &format!("[{}]", number + 1), PLACES[number]);
    }
}

/// Also if the links are right otherwise, and one alone is not.
#[test]
fn each_link_is_judged_on_its_own() {
    let mut paper = paper(CITING, &ENTRIES);
    let mut links = paper.links(3.0);
    links[1] = paper.links(9.0).swap_remove(1);
    let own = links.clone();
    shows(&paper.open(links)[1], "[2]", PLACES[1]);
    let changed = own
        .iter()
        .map(|(page, link)| corrected(&paper.index, *page, link).is_some());
    assert_eq!(changed.collect::<Vec<_>>(), [false, true, false, false]);
}

/// Where there is space between the entries, a link may lead far up and still show the right one.
#[test]
fn a_link_with_no_line_in_between_stays_as_it_is() {
    let spread: Vec<Line> = ENTRIES
        .iter()
        .enumerate()
        .map(|(row, (text, left, top))| {
            let entry = [0, 0, 0, 1, 1, 2, 3, 3][row];
            (*text, *left, top + 14.0 * entry as f32)
        })
        .collect();
    let mut paper = paper(CITING, &spread);
    let links = paper.links(16.0);
    let own = links.clone();
    for (number, found) in paper.open(links).iter().enumerate() {
        let (first, last) = PLACES[number];
        let down = 14.0 * number as f32;
        shows(
            found,
            &format!("[{}]", number + 1),
            (first + down, last + down),
        );
    }
    for (page, link) in &own {
        assert_eq!(corrected(&paper.index, *page, link), None);
    }
}

/// The index may not know what a number means. Then the height says it, and what counts as cited is what
/// is shown, and not the entry before.
#[test]
fn what_is_not_understood_counts_for_the_entry_that_is_shown() {
    let counted = |above: f32, unknown: &[usize]| {
        let mut paper = paper(CITING, &ENTRIES);
        let links = paper.links(above);
        for number in unknown {
            paper.index.mentions[*number].aim = None;
        }
        compare(&mut paper.index, &links);
        let aims = paper
            .index
            .mentions
            .iter()
            .map(|mention| mention.aim.clone());
        let own = links
            .iter()
            .map(|(page, link)| leads_to(&paper.index, *page, link));
        assert!(
            own.eq(aims.clone()),
            "it is the same in the list of usages and in the box"
        );
        let entry = |aim: Option<Aim>| match aim {
            Some(Aim::Entry(entry)) => entry + 1,
            other => panic!("{other:?}"),
        };
        aims.map(entry).collect::<Vec<_>>()
    };
    for above in [2.0, 6.0, 9.0, 12.0] {
        // The others say how far above the entries links lead here, also where the one before is as
        // near.
        for unknown in [0, 1, 2, 3] {
            assert_eq!(
                counted(above, &[unknown]),
                [1, 2, 3, 4],
                "{unknown}, {above}"
            );
        }
    }
    // If nothing says it, the end of an entry means the next one, but the first line means its own.
    assert_eq!(counted(12.0, &[0, 1, 2, 3]), [1, 2, 3, 3]);
    assert_eq!(counted(3.0, &[0, 1, 2, 3]), [1, 2, 3, 4]);
}

#[test]
fn where_links_lead_far_too_high_the_height_says_nothing() {
    let mut paper = paper(CITING, &ENTRIES);
    let links = paper.links(3.0);
    paper.index.mentions[0].aim = None;
    let counted = |index: &Index, number: usize| {
        let (page, link) = &links[number];
        leads_to(index, *page, link)
    };
    assert_eq!(counted(&paper.index, 0), Some(Aim::Entry(0)));
    paper.index.high_links = true;
    assert_eq!(counted(&paper.index, 0), None);
    assert_eq!(counted(&paper.index, 1), Some(Aim::Entry(1)));
}
