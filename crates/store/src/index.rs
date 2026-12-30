//! What a paper contains and what its references point to, by the hash of its contents.
//!
//! One piece of bytes for each paper: it is only read and written as a whole, and it can be
//! built anew at any time. What cannot be read is as good as not there.

use frakreader_model::{
    Aim, Destination, Entry, Index, Mention, Note, OutlineItem, Place, Point, Proof, Rect, Source,
    Target, Thing, ThingKind, WebAddress,
};
use rusqlite::{OptionalExtension, params};

use crate::{FileHash, Result, Store};

/// How the bytes are arranged. Raise it when that changes.
const FORMAT: u8 = 6;
/// Those before: the first without footnotes, two without [`Thing::free`], and all without
/// [`Index::outline`]. They are still read,
/// to try whether corrections that were made with older rules find their place.
const WITHOUT_NOTES: u8 = 3;
const WITHOUT_FREE: u8 = 4;
const WITHOUT_OUTLINE: u8 = 5;

/// By their number. Corrections have these as well, so none may change its place.
pub const KINDS: [ThingKind; 7] = [
    ThingKind::Result,
    ThingKind::Equation,
    ThingKind::Section,
    ThingKind::Figure,
    ThingKind::Table,
    ThingKind::Algorithm,
    ThingKind::Item,
];

#[derive(Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn byte(&mut self, byte: u8) {
        self.0.push(byte);
    }

    /// Seven bits in each byte, the lowest ones first. Most numbers are small.
    pub fn number(&mut self, number: usize) {
        let mut left = number;
        while left >= 0x80 {
            self.byte(left as u8 | 0x80);
            left >>= 7;
        }
        self.byte(left as u8);
    }

    pub fn text(&mut self, text: &str) {
        self.number(text.len());
        self.0.extend(text.as_bytes());
    }

    /// Empty is as good as nothing.
    fn maybe(&mut self, text: Option<&String>) {
        self.text(text.map_or("", String::as_str));
    }

    pub fn place(&mut self, place: &Place) {
        self.number(place.page);
        self.byte(place.column);
        let Rect {
            left,
            top,
            right,
            bottom,
        } = place.area;
        for side in [left, top, right, bottom] {
            self.0.extend(side.to_le_bytes());
        }
    }

    pub fn places(&mut self, places: &[Place]) {
        self.number(places.len());
        places.iter().for_each(|place| self.place(place));
    }
}

fn to_bytes(index: &Index) -> Vec<u8> {
    let mut bytes = Bytes::default();
    bytes.byte(FORMAT);
    bytes.byte(index.high_links.into());
    bytes.byte(index.has_text.into());
    bytes.number(index.things.len());
    for thing in &index.things {
        let kind = KINDS.iter().position(|kind| *kind == thing.kind);
        bytes.number(kind.unwrap_or(0));
        bytes.text(&thing.name);
        bytes.text(&thing.label);
        bytes.text(&thing.title);
        bytes.place(&thing.start);
        bytes.place(&thing.end);
        bytes.places(&thing.also);
        bytes.number(thing.inside.map_or(0, |inside| inside + 1));
    }
    bytes.number(index.proofs.len());
    for proof in &index.proofs {
        bytes.number(proof.of.len());
        proof.of.iter().for_each(|thing| bytes.number(*thing));
        bytes.byte(proof.confidence);
        bytes.place(&proof.start);
        bytes.place(&proof.end);
        bytes.byte(proof.named.into());
    }
    bytes.number(index.entries.len());
    for entry in &index.entries {
        bytes.text(&entry.label);
        bytes.text(&entry.text);
        bytes.maybe(entry.arxiv.as_ref());
        bytes.maybe(entry.doi.as_ref());
        bytes.text(&entry.authors);
        bytes.text(&entry.title);
        bytes.place(&entry.start);
        bytes.place(&entry.end);
    }
    bytes.number(index.mentions.len());
    for mention in &index.mentions {
        bytes.places(&mention.places);
        bytes.text(&mention.text);
        bytes.text(&mention.part);
        match &mention.aim {
            None => bytes.byte(0),
            Some(Aim::Thing(thing)) => {
                bytes.byte(1);
                bytes.number(*thing);
            }
            Some(Aim::Entry(entry)) => {
                bytes.byte(2);
                bytes.number(*entry);
            }
            Some(Aim::Web(address)) => {
                bytes.byte(3);
                bytes.text(address.as_str());
            }
        }
        bytes.byte(mention.confidence);
        bytes.byte((mention.source == Source::Link).into());
        bytes.text(&mention.sentence);
        bytes.number(mention.at.start);
        bytes.number(mention.at.end);
    }
    bytes.number(index.notes.len());
    for note in &index.notes {
        bytes.place(&note.place);
        bytes.places(note.mark.as_slice());
    }
    let things = index.things.iter().map(|thing| thing.free);
    for free in things.chain(index.entries.iter().map(|entry| entry.free)) {
        bytes.0.extend(free.to_le_bytes());
    }
    bytes.number(index.outline.len());
    for item in &index.outline {
        bytes.text(&item.title);
        bytes.number(item.level.into());
        // An inferred entry always leads to a place on a page.
        let to = match &item.target {
            Some(Target::Page(to)) => *to,
            _ => Destination {
                page: 0,
                point: None,
                zoom: None,
            },
        };
        bytes.number(to.page);
        let Point { x, y } = to.point.unwrap_or_default();
        for side in [x, y] {
            bytes.0.extend(side.to_le_bytes());
        }
    }
    bytes.0
}

/// Reads bytes from the front. Nothing if they end too early or make no sense.
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    pub fn number(&mut self) -> Option<usize> {
        let mut number = 0_usize;
        for shift in (0..usize::BITS).step_by(7) {
            let byte = self.byte()?;
            number |= usize::from(byte & 0x7f).checked_shl(shift)?;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    pub fn text(&mut self) -> Option<String> {
        let length = self.number()?;
        String::from_utf8(self.take(length)?.to_vec()).ok()
    }

    fn maybe(&mut self) -> Option<Option<String>> {
        Some(Some(self.text()?).filter(|text| !text.is_empty()))
    }

    pub fn side(&mut self) -> Option<f32> {
        let bytes = self.take(4)?.try_into().ok()?;
        Some(f32::from_le_bytes(bytes))
    }

    pub fn place(&mut self) -> Option<Place> {
        Some(Place {
            page: self.number()?,
            column: self.byte()?,
            area: Rect {
                left: self.side()?,
                top: self.side()?,
                right: self.side()?,
                bottom: self.side()?,
            },
        })
    }

    /// Room is only made for what is there, whatever the number says.
    pub fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        (0..self.number()?).map(|_| one(self)).collect()
    }

    fn thing(&mut self) -> Option<Thing> {
        Some(Thing {
            kind: *KINDS.get(self.number()?)?,
            name: self.text()?,
            label: self.text()?,
            title: self.text()?,
            start: self.place()?,
            free: f32::INFINITY,
            end: self.place()?,
            also: self.list(Self::place)?,
            inside: self.number()?.checked_sub(1),
        })
    }

    fn proof(&mut self) -> Option<Proof> {
        Some(Proof {
            of: self.list(Self::number)?,
            confidence: self.byte()?,
            start: self.place()?,
            end: self.place()?,
            named: self.byte()? == 1,
        })
    }

    fn entry(&mut self) -> Option<Entry> {
        Some(Entry {
            label: self.text()?,
            text: self.text()?,
            arxiv: self.maybe()?,
            doi: self.maybe()?,
            authors: self.text()?,
            title: self.text()?,
            start: self.place()?,
            free: f32::INFINITY,
            end: self.place()?,
        })
    }

    fn mention(&mut self) -> Option<Mention> {
        let mention = Mention {
            places: self.list(Self::place)?,
            text: self.text()?,
            part: self.text()?,
            aim: match self.byte()? {
                0 => None,
                1 => Some(Aim::Thing(self.number()?)),
                2 => Some(Aim::Entry(self.number()?)),
                3 => Some(Aim::Web(WebAddress::new(&self.text()?)?)),
                _ => return None,
            },
            confidence: self.byte()?,
            source: if self.byte()? == 1 {
                Source::Link
            } else {
                Source::Inferred
            },
            sentence: self.text()?,
            at: self.number()?..self.number()?,
        };
        mention
            .sentence
            .get(mention.at.clone())
            .is_some()
            .then_some(mention)
    }
}

impl Reader<'_> {
    fn outline_item(&mut self) -> Option<OutlineItem> {
        Some(OutlineItem {
            title: self.text()?,
            level: self.number()?.try_into().ok()?,
            target: Some(Target::Page(Destination {
                page: self.number()?,
                point: Some(Point {
                    x: self.side()?,
                    y: self.side()?,
                }),
                zoom: None,
            })),
        })
    }

    fn note(&mut self) -> Option<Note> {
        let place = self.place()?;
        let marks = self.list(Self::place)?;
        (marks.len() < 2).then(|| Note {
            place,
            mark: marks.first().copied(),
        })
    }
}

fn from_bytes(bytes: &[u8]) -> Option<Index> {
    let mut reader = Reader(bytes);
    let format = reader.byte()?;
    if ![WITHOUT_NOTES, WITHOUT_FREE, WITHOUT_OUTLINE, FORMAT].contains(&format) {
        return None;
    }
    let mut index = Index {
        high_links: reader.byte()? == 1,
        has_text: reader.byte()? == 1,
        things: reader.list(Reader::thing)?,
        proofs: reader.list(Reader::proof)?,
        entries: reader.list(Reader::entry)?,
        mentions: reader.list(Reader::mention)?,
        notes: match format {
            WITHOUT_NOTES => Vec::new(),
            _ => reader.list(Reader::note)?,
        },
        by_hand: Default::default(),
        outline: Vec::new(),
    };
    if format >= WITHOUT_OUTLINE {
        for thing in &mut index.things {
            thing.free = reader.side()?;
        }
        for entry in &mut index.entries {
            entry.free = reader.side()?;
        }
    }
    if format == FORMAT {
        index.outline = reader.list(Reader::outline_item)?;
    }
    let (things, entries) = (index.things.len(), index.entries.len());
    let is_there = |aim: &Option<Aim>| match aim {
        Some(Aim::Thing(thing)) => *thing < things,
        Some(Aim::Entry(entry)) => *entry < entries,
        _ => true,
    };
    let sane = reader.0.is_empty()
        && index.mentions.iter().all(|m| is_there(&m.aim))
        && index
            .proofs
            .iter()
            .all(|p| p.of.iter().all(|t| *t < things))
        && index
            .things
            .iter()
            .all(|t| t.inside.is_none_or(|i| i < things));
    sane.then_some(index)
}

impl Store {
    /// The index of a document, if it was built by these rules.
    pub fn index(&self, hash: FileHash, rules: u32) -> Result<Option<Index>> {
        let select = "SELECT content FROM paper_index WHERE hash = ? AND rules = ?";
        let content = self
            .connection
            .query_row(select, params![hash.0, rules], |row| {
                Ok(from_bytes(row.get_ref(0)?.as_blob()?))
            });
        Ok(content.optional()?.flatten())
    }

    /// Saves it instead of the one there was. Never for a document with a password: it holds
    /// much of the text.
    pub fn set_index(&mut self, hash: FileHash, rules: u32, index: &Index) -> Result<()> {
        let set = "INSERT OR REPLACE INTO paper_index (hash, rules, content) VALUES (?, ?, ?)";
        self.connection
            .execute(set, params![hash.0, rules, to_bytes(index)])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(page: usize) -> Place {
        Place {
            page,
            column: 2,
            area: Rect {
                left: 1.5,
                top: -2.0,
                right: 300.25,
                bottom: 1e9,
            },
        }
    }

    pub fn index() -> Index {
        let thing = |kind, inside| Thing {
            kind,
            name: "Théorème".into(),
            label: "3.2′".into(),
            title: String::new(),
            start: place(0),
            free: 12.5,
            end: place(700),
            also: vec![place(1), place(2)],
            inside,
        };
        let mention = |aim, source| Mention {
            places: vec![place(3)],
            text: "[12, Theorem 5]".into(),
            part: "Theorem 5".into(),
            aim,
            confidence: 75,
            source,
            sentence: "x".repeat(400),
            at: 7..300,
        };
        let web = WebAddress::new("https://arxiv.org/abs/math/9508203");
        Index {
            things: KINDS
                .iter()
                .enumerate()
                .map(|(n, kind)| thing(*kind, n.checked_sub(1)))
                .collect(),
            proofs: vec![Proof {
                of: vec![0, 6],
                confidence: 95,
                start: place(4),
                end: place(5),
                named: true,
            }],
            entries: vec![Entry {
                label: "12".into(),
                text: "A. Adler, Corners".into(),
                arxiv: Some("math/9508203".into()),
                doi: None,
                authors: "A. Adler".into(),
                title: "Corners".into(),
                start: place(9),
                free: 12.5,
                end: place(10),
            }],
            mentions: vec![
                mention(None, Source::Inferred),
                mention(Some(Aim::Thing(6)), Source::Link),
                mention(Some(Aim::Entry(0)), Source::Inferred),
                mention(web.map(Aim::Web), Source::Inferred),
            ],
            notes: vec![
                Note {
                    place: place(3),
                    mark: Some(place(2)),
                },
                Note {
                    place: place(4),
                    mark: None,
                },
            ],
            high_links: true,
            has_text: true,
            by_hand: Default::default(),
            outline: vec![heading("1 Kites", 0), heading("1.1 Red kites — α", 1)],
        }
    }

    fn heading(title: &str, level: u16) -> OutlineItem {
        OutlineItem {
            title: title.into(),
            level,
            target: Some(Target::Page(Destination {
                page: 300,
                point: Some(Point { x: 72.0, y: 99.5 }),
                zoom: None,
            })),
        }
    }

    #[test]
    fn an_index_is_read_as_it_was_written() {
        for index in [index(), Index::default()] {
            assert_eq!(from_bytes(&to_bytes(&index)), Some(index));
        }
        let mut bytes = Bytes::default();
        let numbers = [0, 1, 127, 128, 16_383, 16_384, usize::MAX];
        numbers.iter().for_each(|number| bytes.number(*number));
        let mut reader = Reader(&bytes.0);
        assert!(numbers.iter().all(|n| reader.number() == Some(*n)));
    }

    #[test]
    fn an_index_of_older_rules_is_still_read() {
        let mut index = Index {
            notes: Vec::new(),
            outline: Vec::new(),
            ..index()
        };
        let mut bytes = to_bytes(&index);
        assert_eq!(bytes.pop(), Some(0));
        bytes[0] = WITHOUT_OUTLINE;
        assert_eq!(from_bytes(&bytes), Some(index.clone()));
        let free = 4 * (index.things.len() + index.entries.len());
        bytes.truncate(bytes.len() - free);
        index.things.iter_mut().for_each(|t| t.free = f32::INFINITY);
        index
            .entries
            .iter_mut()
            .for_each(|e| e.free = f32::INFINITY);
        bytes[0] = WITHOUT_FREE;
        assert_eq!(from_bytes(&bytes), Some(index.clone()));
        assert_eq!(bytes.pop(), Some(0));
        bytes[0] = WITHOUT_NOTES;
        assert_eq!(from_bytes(&bytes), Some(index));
    }

    #[test]
    fn what_is_damaged_is_nothing_and_does_no_harm() {
        let good = to_bytes(&index());
        for end in 0..good.len() {
            assert_eq!(from_bytes(&good[..end]), None, "cut at {end}");
        }
        // Any byte may have changed, also one that says how much there is.
        for at in 0..good.len() {
            for new in [0, 1, 0x7f, 0xff] {
                let mut bytes = good.clone();
                bytes[at] = new;
                if let Some(index) = from_bytes(&bytes) {
                    assert!(index.mentions.iter().all(|m| m.aim.is_none()
                        || matches!(m.aim, Some(Aim::Web(_)))
                        || index.target(m).is_some()));
                }
            }
        }
        assert_eq!(from_bytes(&[&good[..], &[0]].concat()), None);
        assert_eq!(from_bytes(&[FORMAT + 1, 0, 0, 0, 0]), None);
        // One that an earlier version has saved, before there were proofs.
        assert_eq!(from_bytes(&[2, 0, 1, 0, 0, 0]), None);
    }
}
