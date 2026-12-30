//! References that the document has no link for, as the index has found them. On the page they
//! work like links, as far as the two settings allow it.

use frakreader_analysis::SHOWN;
use frakreader_model::{Aim, Destination, Index, Link, Mention, Place, Rect, Source, Target};

/// What is less sure than this says so.
const LOW: u8 = 80;
/// A link of the document is at the same place if it covers this much of one of the two.
const COVERED: f32 = 0.3;

/// What the user wants of references without a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowed {
    /// They can be clicked.
    pub links: bool,
    /// They show what they lead to.
    pub previews: bool,
}

impl Allowed {
    pub const ALL: Self = Self {
        links: true,
        previews: true,
    };

    /// Whether anything can be done with a reference that leads there. An address has no
    /// preview.
    pub fn any(self, target: &Target) -> bool {
        self.links || self.previews && matches!(target, Target::Page(_))
    }
}

/// How sure the app is of what it has worked out itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sure {
    Yes,
    Low,
}

impl Sure {
    /// As it is saved.
    pub fn confidence(self) -> u8 {
        match self {
            Self::Yes => 95,
            Self::Low => 75,
        }
    }

    pub fn of(confidence: u8) -> Self {
        if confidence < LOW {
            Self::Low
        } else {
            Self::Yes
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Yes => "Inferred",
            Self::Low => "Inferred, low confidence",
        }
    }
}

/// What the title of a preview says besides what is shown.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Nothing if the document itself says where this leads.
    pub inferred: Option<Sure>,
    /// The part that is meant: "Theorem 5" of another paper, or "(ii)".
    pub part: String,
    /// The user has put it right.
    pub by_hand: bool,
}

/// What is said of something that the user has put right. A click on it leads to the list of all
/// that.
pub const CORRECTED: &str = "Corrected";

impl About {
    /// What stands beside the title.
    pub fn label(&self) -> Option<&'static str> {
        if self.by_hand {
            return Some(CORRECTED);
        }
        self.inferred.map(Sure::label)
    }

    /// "Reference \[12\], Theorem 5", "Lemma 2.1(ii)"
    pub fn title(&self, title: &str) -> String {
        match self.part.as_str() {
            "" => title.to_owned(),
            part if title.is_empty() || title.ends_with(part) => title.to_owned(),
            part if part.starts_with('(') => format!("{title}{part}"),
            part => format!("{title}, {part}"),
        }
    }
}

/// One part of a reference on a page: one for each line that it is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// Its number among the mentions of the index. All parts of one have the same.
    pub mention: usize,
    pub link: Link,
    /// The user has said so.
    pub by_hand: bool,
}

fn area(rect: &Rect) -> f32 {
    (rect.right - rect.left).max(0.0) * (rect.bottom - rect.top).max(0.0)
}

fn shared(a: &Rect, b: &Rect) -> Rect {
    Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    }
}

fn covers(link: &Rect, place: &Rect) -> bool {
    area(&shared(link, place)) > COVERED * area(link).min(area(place)).max(0.1)
}

/// Where a mention leads, if that is sure enough to be shown.
pub fn target(index: &Index, mention: &Mention) -> Option<Target> {
    if mention.confidence < SHOWN {
        return None;
    }
    if let Some(Aim::Web(address)) = &mention.aim {
        return Some(Target::Web(address.clone()));
    }
    let place = index.target(mention)?;
    Some(Target::Page(Destination {
        page: place.page,
        point: Some(place.point()),
        zoom: None,
    }))
}

/// The references of a page that the document has no link for. `links` are those that it has
/// there. Where one is inside of another, the smaller one comes last, which is on top.
pub fn on_page(index: &Index, page: usize, links: &[Link]) -> Vec<Reference> {
    // Mentions are in the order of reading, and one can begin on the page before.
    let page_of = |mention: &Mention| mention.places.first().map_or(0, |place| place.page);
    let from = index.mentions.partition_point(|m| page_of(m) + 1 < page);
    let near = index.mentions[from..].iter().enumerate();
    let near = near.take_while(|(_, mention)| page_of(mention) <= page);
    let mut found: Vec<(f32, Vec<Reference>)> = Vec::new();
    for (number, mention) in near {
        let by_hand = match mention.source {
            Source::Link => continue,
            Source::Inferred => false,
            Source::ByHand => true,
        };
        let here = |place: &&Place| place.page == page;
        let places: Vec<Rect> = mention.places.iter().filter(here).map(|p| p.area).collect();
        let linked = |place: &Rect| links.iter().any(|link| covers(&link.bounds, place));
        if places.is_empty() || !by_hand && places.iter().any(linked) {
            continue;
        }
        let Some(target) = target(index, mention) else {
            continue;
        };
        let size = places.iter().map(area).sum();
        let parts = places.into_iter().map(|bounds| Reference {
            mention: from + number,
            link: Link {
                bounds,
                target: target.clone(),
            },
            by_hand,
        });
        found.push((size, parts.collect()));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().flat_map(|(_, parts)| parts).collect()
}

/// Which links of a page do nothing any more, because the user has said something else about
/// the same words.
pub fn hidden(index: &Index, page: usize, links: &[Link]) -> Vec<usize> {
    let own = index.mentions.iter();
    let own = own.filter(|mention| mention.source == Source::ByHand);
    let places = own.flat_map(|mention| &mention.places);
    let places: Vec<Rect> = places.filter(|p| p.page == page).map(|p| p.area).collect();
    if places.is_empty() {
        return Vec::new();
    }
    let is_hidden = |link: &Link| {
        // A small part of a longer link is one more reference in it.
        let shared = places
            .iter()
            .map(|place| area(&shared(&link.bounds, place)));
        shared.sum::<f32>() > 0.5 * area(&link.bounds)
    };
    let links = links.iter().enumerate();
    links
        .filter(|(_, l)| is_hidden(l))
        .map(|(at, _)| at)
        .collect()
}

#[cfg(test)]
pub mod tests {
    use frakreader_model::{Entry, Thing, ThingKind, WebAddress};

    use super::*;

    pub fn place(page: usize, left: f32, top: f32, right: f32) -> Place {
        Place {
            page,
            column: 0,
            area: Rect {
                left,
                top,
                right,
                bottom: top + 10.0,
            },
        }
    }

    pub fn mention(places: Vec<Place>, text: &str, aim: Aim, confidence: u8) -> Mention {
        Mention {
            places,
            text: text.into(),
            part: String::new(),
            aim: Some(aim),
            confidence,
            source: Source::Inferred,
            sentence: format!("This follows from {text} at once."),
            at: 18..18 + text.len(),
        }
    }

    /// Lemma 2.1 on page 20 and an entry \[12\] on page 21, without mentions.
    pub fn index() -> Index {
        let lemma = place(20, 80.0, 298.0, 300.0);
        let entry = place(21, 80.0, 298.0, 300.0);
        Index {
            outline: Vec::new(),
            notes: Vec::new(),
            things: vec![Thing {
                kind: ThingKind::Result,
                name: "Lemma".into(),
                label: "2.1".into(),
                title: String::new(),
                start: lemma,
                free: f32::INFINITY,
                end: lemma,
                also: Vec::new(),
                inside: None,
            }],
            entries: vec![Entry {
                label: "12".into(),
                text: "A. Nobody, More kites, J. Wind 12 (1995), 1-9.".into(),
                arxiv: None,
                doi: None,
                authors: String::new(),
                title: String::new(),
                start: entry,
                free: f32::INFINITY,
                end: entry,
            }],
            mentions: Vec::new(),
            proofs: Vec::new(),
            high_links: false,
            has_text: true,
            by_hand: Default::default(),
        }
    }

    fn found(index: &Index, links: &[Link]) -> Vec<(usize, f32)> {
        let found = on_page(index, 3, links).into_iter();
        found.map(|r| (r.mention, r.link.bounds.left)).collect()
    }

    #[test]
    fn only_what_is_sure_and_has_no_link_is_shown() {
        let mut index = index();
        let at = |left: f32| vec![place(3, left, 100.0, left + 50.0)];
        index.mentions = vec![
            mention(at(80.0), "Lemma 2.1", Aim::Thing(0), 95),
            mention(at(140.0), "[12]", Aim::Entry(0), 75),
            mention(at(200.0), "(2)", Aim::Thing(0), 60),
            Mention {
                source: Source::Link,
                ..mention(at(260.0), "Lemma 2.1", Aim::Thing(0), 100)
            },
            Mention {
                aim: None,
                ..mention(at(320.0), "Lemma 9", Aim::Thing(0), 95)
            },
        ];
        assert_eq!(found(&index, &[]), [(0, 80.0), (1, 140.0)]);
        // A link on "2.1" alone is enough, and so is one to the web.
        let link = |left: f32, target: Target| Link {
            bounds: place(3, left, 101.0, left + 15.0).area,
            target,
        };
        let page = Target::Page(Destination {
            page: 7,
            point: None,
            zoom: None,
        });
        assert_eq!(found(&index, &[link(115.0, page)]), [(1, 140.0)]);
        let web = Target::Web(WebAddress::new("https://a.org").unwrap());
        assert_eq!(found(&index, &[link(150.0, web)]), [(0, 80.0)]);
    }

    #[test]
    fn a_reference_over_two_lines_or_pages_has_its_parts_where_they_are() {
        let mut index = index();
        let lines = vec![place(3, 400.0, 100.0, 440.0), place(3, 80.0, 112.0, 95.0)];
        let pages = vec![place(3, 400.0, 700.0, 440.0), place(4, 80.0, 60.0, 95.0)];
        index.mentions = vec![
            mention(vec![place(2, 80.0, 50.0, 90.0)], "[12]", Aim::Entry(0), 95),
            mention(lines, "Lemma 2.1", Aim::Thing(0), 95),
            mention(pages, "Lemma 2.1", Aim::Thing(0), 95),
        ];
        assert_eq!(found(&index, &[]), [(1, 400.0), (1, 80.0), (2, 400.0)]);
        let next = on_page(&index, 4, &[]);
        assert_eq!((next.len(), next[0].mention), (1, 2));
        assert_eq!(on_page(&index, 9, &[]), []);
    }

    /// A citation in a line of the contents lies on top of the line.
    #[test]
    fn the_smaller_of_two_is_on_top() {
        let mut index = index();
        index.mentions = vec![
            mention(
                vec![place(3, 200.0, 99.0, 220.0)],
                "[12]",
                Aim::Entry(0),
                95,
            ),
            mention(
                vec![place(3, 80.0, 100.0, 300.0)],
                "2 Kites",
                Aim::Thing(0),
                95,
            ),
        ];
        assert_eq!(found(&index, &[]), [(1, 80.0), (0, 200.0)]);
    }

    #[test]
    fn the_title_names_the_part_that_is_meant() {
        let title = |title: &str, part: &str| {
            let about = About {
                inferred: Some(Sure::Yes),
                part: part.into(),
                by_hand: false,
            };
            about.title(title)
        };
        assert_eq!(
            title("Reference [12]", "Theorem 5"),
            "Reference [12], Theorem 5"
        );
        assert_eq!(title("Lemma 2.1", "(ii)"), "Lemma 2.1(ii)");
        assert_eq!(title("Lemma 2.1", ""), "Lemma 2.1");
        assert_eq!(
            title("", "Theorem 5"),
            "",
            "it is not known yet what is shown"
        );
        assert_eq!(Sure::of(75), Sure::Low);
        assert_eq!(Sure::of(90), Sure::Yes);
    }

    #[test]
    fn an_address_needs_links_and_a_result_either_of_the_two() {
        let web = Target::Web(WebAddress::new("https://a.org").unwrap());
        let page = target(&index(), &mention(vec![], "Lemma 2.1", Aim::Thing(0), 95)).unwrap();
        for (links, previews, both) in [
            (true, true, (true, true)),
            (true, false, (true, true)),
            (false, true, (false, true)),
            (false, false, (false, false)),
        ] {
            let allowed = Allowed { links, previews };
            assert_eq!((allowed.any(&web), allowed.any(&page)), both, "{allowed:?}");
        }
    }
}
