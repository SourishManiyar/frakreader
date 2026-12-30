//! Where a result, a formula or a paper is used.

use frakreader_model::{Aim, Entry, Index, Place, Rect, Source, Thing, ThingKind};

use crate::index::SHOWN;
use crate::lines::union;

/// The mentions that lead to something, by their number, in the order of reading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usages {
    pub sure: Vec<usize>,
    /// Those that are not shown on the page either.
    pub doubtful: Vec<usize>,
}

/// Finds all mentions of something. A line of the table of contents is none, and neither is
/// the place where a result is stated once more.
pub fn usages(index: &Index, aim: &Aim) -> Usages {
    let mut found = Usages::default();
    for (number, mention) in index.mentions.iter().enumerate() {
        if mention.aim.as_ref() != Some(aim) || mention.sentence.is_empty() {
            continue;
        }
        if mention.source == Source::Link || mention.confidence >= SHOWN {
            found.sure.push(number);
        } else {
            found.doubtful.push(number);
        }
    }
    found
}

/// What a page holds itself: the first lines of its results, the numbers of its formulas and
/// its entries, and where they are.
pub fn on_page(index: &Index, page: usize) -> Vec<(Aim, Rect)> {
    let things = index.things.iter().enumerate();
    let things = things.filter(|(_, thing)| thing.kind != ThingKind::Item);
    let things = things.flat_map(|(number, thing)| {
        let places = std::iter::once(&thing.start).chain(&thing.also);
        places.map(move |place| (Aim::Thing(number), *place))
    });
    let entries = index.entries.iter().enumerate();
    let entries = entries.flat_map(|(number, entry)| {
        let parts = entry_parts(entry).into_iter();
        parts.map(move |place| (Aim::Entry(number), place))
    });
    let all = things.chain(entries);
    all.filter(|(_, place)| place.page == page)
        .map(|(aim, place)| (aim, place.area))
        .collect()
}

/// One area if it does not go over a column or a page.
fn entry_parts(entry: &Entry) -> Vec<Place> {
    let (start, end) = (entry.start, entry.end);
    if (start.page, start.column) == (end.page, end.column) {
        let area = union(start.area, end.area);
        return vec![Place { area, ..start }];
    }
    vec![start, end]
}

/// What something is called: "Theorem 3.2", "Equation (4.1)", "Reference \[12\]".
pub fn name(index: &Index, aim: &Aim) -> String {
    match aim {
        Aim::Thing(number) => index.things.get(*number).map_or_else(String::new, of_thing),
        Aim::Entry(number) => match index.entries.get(*number) {
            Some(entry) if !entry.label.is_empty() => format!("Reference [{}]", entry.label),
            Some(entry) if !entry.authors.is_empty() => entry.authors.clone(),
            _ => "Reference".into(),
        },
        Aim::Web(address) => address.as_str().to_owned(),
    }
}

fn of_thing(thing: &Thing) -> String {
    let name = match thing.kind {
        ThingKind::Equation => return format!("Equation ({})", thing.label),
        ThingKind::Item => return format!("Part ({})", thing.label),
        ThingKind::Section if thing.name.is_empty() => "Section",
        _ => thing.name.as_str(),
    };
    let name = format!("{name} {}", thing.label);
    let name = name.trim();
    if name.is_empty() {
        return thing.title.clone();
    }
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use frakreader_model::Mention;

    use super::*;

    fn place(page: usize, column: u8, top: f32) -> Place {
        Place {
            page,
            column,
            area: Rect {
                left: 100.0 * f32::from(column),
                top,
                right: 100.0 * f32::from(column) + 90.0,
                bottom: top + 10.0,
            },
        }
    }

    fn thing(kind: ThingKind, name: &str, label: &str, start: Place) -> Thing {
        Thing {
            kind,
            name: name.into(),
            label: label.into(),
            title: "Kites".into(),
            start,
            free: f32::INFINITY,
            end: start,
            also: Vec::new(),
            inside: None,
        }
    }

    fn mention(aim: Aim, confidence: u8, source: Source, sentence: &str) -> Mention {
        Mention {
            places: vec![place(3, 0, 50.0)],
            text: "Lemma 1".into(),
            part: String::new(),
            aim: Some(aim),
            confidence,
            source,
            sentence: sentence.into(),
            at: 0..0,
        }
    }

    fn index() -> Index {
        let entry = |label: &str, start, end| Entry {
            label: label.into(),
            text: String::new(),
            arxiv: None,
            doi: None,
            authors: "A. Adler".into(),
            title: String::new(),
            start,
            free: f32::INFINITY,
            end,
        };
        let mut lemma = thing(ThingKind::Result, "Lemma", "1", place(2, 0, 100.0));
        lemma.also = vec![place(0, 0, 300.0)];
        Index {
            notes: Vec::new(),
            things: vec![
                lemma,
                thing(ThingKind::Equation, "", "2.1", place(2, 0, 200.0)),
                thing(ThingKind::Item, "", "ii", place(2, 0, 120.0)),
                thing(ThingKind::Section, "", "3", place(2, 0, 400.0)),
                thing(ThingKind::Section, "", "", place(5, 0, 400.0)),
            ],
            entries: vec![
                entry("12", place(9, 1, 100.0), place(9, 1, 130.0)),
                entry("", place(9, 1, 700.0), place(9, 2, 50.0)),
            ],
            mentions: vec![
                mention(Aim::Thing(0), 95, Source::Inferred, "By Lemma 1."),
                mention(Aim::Thing(0), 60, Source::Inferred, "By 1."),
                mention(Aim::Thing(1), 95, Source::Inferred, "By (2.1)."),
                mention(Aim::Thing(0), 100, Source::Link, "See Lemma 1."),
                mention(Aim::Entry(0), 95, Source::Inferred, "See [12]."),
                // A line of the table of contents, or the lemma stated once more.
                mention(Aim::Thing(0), 95, Source::Inferred, ""),
            ],
            proofs: Vec::new(),
            high_links: false,
            has_text: true,
            outline: Vec::new(),
            by_hand: Default::default(),
        }
    }

    #[test]
    fn links_and_inferred_references_are_counted_alike_and_doubtful_ones_apart() {
        let found = usages(&index(), &Aim::Thing(0));
        assert_eq!((found.sure, found.doubtful), (vec![0, 3], vec![1]));
        let found = usages(&index(), &Aim::Entry(0));
        assert_eq!((found.sure, found.doubtful), (vec![4], vec![]));
        assert_eq!(usages(&index(), &Aim::Entry(1)), Usages::default());
        assert_eq!(usages(&Index::default(), &Aim::Thing(7)), Usages::default());
    }

    #[test]
    fn a_page_holds_headings_numbers_and_entries_but_no_items() {
        let index = index();
        let aims = |page| -> Vec<Aim> {
            let found = on_page(&index, page).into_iter();
            found.map(|(aim, _)| aim).collect()
        };
        assert_eq!(aims(2), [Aim::Thing(0), Aim::Thing(1), Aim::Thing(3)]);
        // Where a lemma is stated once more, it is the same one.
        assert_eq!(aims(0), [Aim::Thing(0)]);
        // An entry over two columns has two parts.
        assert_eq!(aims(9), [Aim::Entry(0), Aim::Entry(1), Aim::Entry(1)]);
        let (_, area) = &on_page(&index, 9)[0];
        assert_eq!((area.top, area.bottom), (100.0, 140.0));
        assert!(aims(4).is_empty());
    }

    #[test]
    fn everything_has_a_name() {
        let index = index();
        let names = |aim: Aim| name(&index, &aim);
        assert_eq!(names(Aim::Thing(0)), "Lemma 1");
        assert_eq!(names(Aim::Thing(1)), "Equation (2.1)");
        assert_eq!(names(Aim::Thing(2)), "Part (ii)");
        assert_eq!(names(Aim::Thing(3)), "Section 3");
        assert_eq!(names(Aim::Thing(4)), "Section");
        assert_eq!(names(Aim::Entry(0)), "Reference [12]");
        assert_eq!(names(Aim::Entry(1)), "A. Adler");
        assert_eq!(names(Aim::Entry(9)), "Reference");
    }
}
