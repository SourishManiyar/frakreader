//! What a paper contains and what its references point to, as worked out from its text.

use std::ops::Range;

use crate::{OutlineItem, Point, Rect, WebAddress};

/// An area on a page. Places are in the order of reading: page, column, height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub page: usize,
    /// 0 for what goes over the whole page, 1 and 2 for its two columns.
    pub column: u8,
    pub area: Rect,
}

impl Place {
    /// A little above it, as a link of a document would give it.
    pub fn point(&self) -> Point {
        Point {
            x: self.area.left,
            y: self.area.top - 2.0,
        }
    }

    /// Whether it comes before the other one when the paper is read.
    pub fn is_before(&self, other: &Self) -> bool {
        let order = |place: &Self| (place.page, place.column);
        order(self) < order(other) || order(self) == order(other) && self.area.top < other.area.top
    }
}

/// What a reference can point to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThingKind {
    /// A theorem, a lemma, a definition or the like.
    Result,
    Equation,
    Section,
    Figure,
    Table,
    Algorithm,
    /// A numbered part of a result, "(ii)".
    Item,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub kind: ThingKind,
    /// What it is called: "Theorem", "Section". Empty for formulas and items.
    pub name: String,
    /// "3.2", "A", without brackets. Empty if it has no number.
    pub label: String,
    /// What is written beside it: the title of a section, or "Zorn" in "Lemma 2 (Zorn)".
    pub title: String,
    /// The line it begins with.
    pub start: Place,
    /// How far above its start the line before it is, up to the middle of that, in points. A link
    /// that leads further up shows that line first. Infinite if nothing is above it.
    pub free: f32,
    /// The last part of what belongs to it.
    pub end: Place,
    /// Where else it is stated, as in the introduction.
    pub also: Vec<Place>,
    /// The result that this formula or item is a part of.
    pub inside: Option<usize>,
}

/// An entry of the bibliography.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// "12" or "Ath1", without brackets. Empty if entries are known by author and year.
    pub label: String,
    /// All of it but the label, as it is written.
    pub text: String,
    /// "math/9508203", without a version if none is printed.
    pub arxiv: Option<String>,
    pub doi: Option<String>,
    /// Those of the first paper in it, as they are printed. Empty where they cannot be told
    /// from the rest.
    pub authors: String,
    pub title: String,
    pub start: Place,
    /// How far above its start the line before it is, up to the middle of that, in points. A link
    /// that leads further up shows that line first. Infinite if nothing is above it.
    pub free: f32,
    pub end: Place,
}

/// What a mention points to.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim {
    /// One of [`Index::things`].
    Thing(usize),
    /// One of [`Index::entries`].
    Entry(usize),
    /// An address that is printed in the paper.
    Web(WebAddress),
}

/// How it is known where a mention points to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The document has a link there.
    Link,
    Inferred,
    /// The user has said so. Never in an index as the rules made it.
    ByHand,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// One for each part of a line.
    pub places: Vec<Place>,
    /// As it is written, "Theorem 3.2" also for the second number of "Theorems 2.1 and 3.2".
    pub text: String,
    /// The part of the target that is meant: "(ii)", or "Theorem 5" of another paper.
    pub part: String,
    /// Nothing if it is not known.
    pub aim: Option<Aim>,
    /// How sure this is, from 0 to 100.
    pub confidence: u8,
    pub source: Source,
    /// The words around it. Empty where it is not in a sentence, as in a table of contents.
    pub sentence: String,
    /// Where it is in these, in bytes.
    pub at: Range<usize>,
}

/// Where a proof is, and what it proves. It is always inferred.
#[derive(Clone, Debug, PartialEq)]
pub struct Proof {
    /// Some of [`Index::things`]. Empty if that is not clear.
    pub of: Vec<usize>,
    /// How sure that is, from 0 to 100.
    pub confidence: u8,
    /// Its heading, "Proof of Theorem 1.1.", as far as that says what is proved.
    pub start: Place,
    /// Its last line.
    pub end: Place,
    /// The heading says what it proves. Else that is known only from where it stands.
    pub named: bool,
}

/// A footnote.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub place: Place,
    /// Where the text refers to it. Nothing if that is not clear.
    pub mark: Option<Place>,
}

/// Something that a result needs or does not need, because the user has said so.
#[derive(Clone, Debug, PartialEq)]
pub struct NeedByHand {
    /// One of [`Index::things`].
    pub of: usize,
    pub on: Aim,
    /// Of a cited paper: "Theorem 5".
    pub part: String,
    pub needed: bool,
}

/// What the user has put right, as far as nothing else in the index says so. Empty in an index
/// as the rules made it, and never saved with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ByHand {
    pub needs: Vec<NeedByHand>,
    /// The proofs whose place, end or result was put right, by their number.
    pub proofs: Vec<usize>,
    /// The results of which the end was, by their number.
    pub ends: Vec<usize>,
}

/// Everything that is known about a paper.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    /// In the order of reading.
    pub things: Vec<Thing>,
    /// In the order of reading. One may be inside another.
    pub proofs: Vec<Proof>,
    pub entries: Vec<Entry>,
    /// In the order of reading.
    pub mentions: Vec<Mention>,
    /// In the order of reading.
    pub notes: Vec<Note>,
    /// The headings of the paper, for a sidebar where the document brings no outline. Empty if they
    /// are not clear enough. See `frakreader_analysis::outline`.
    pub outline: Vec<OutlineItem>,
    /// The links of the document lead far above what they name, and some to another page.
    pub high_links: bool,
    /// There are letters on its pages. A scan has none.
    pub has_text: bool,
    pub by_hand: ByHand,
}

impl Index {
    /// Where a mention leads in this document.
    pub fn target(&self, mention: &Mention) -> Option<Place> {
        match mention.aim.as_ref()? {
            Aim::Thing(thing) => self.things.get(*thing).map(|thing| thing.start),
            Aim::Entry(entry) => self.entries.get(*entry).map(|entry| entry.start),
            Aim::Web(_) => None,
        }
    }
}
