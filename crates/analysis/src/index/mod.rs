//! What a paper contains and what its references point to, built one page at a time. The
//! characters of a page are not kept once it has been read.
//!
//! - `flow` puts the text into the order of reading, without the edges of the pages.
//! - `things` and `bibliography` find what references can point to.
//! - `mentions` finds what looks like a reference.
//! - `notes` finds the footnotes, and where the text refers to them.
//! - `resolve` decides at the end what belongs together, and how sure that is.
//! - `proofs` finds where proofs are, and decides at the end what they prove.
//! - `outline` makes an outline of the headings, for papers that bring none.

mod bibliography;
pub mod cited;
mod flow;
mod mentions;
pub mod names;
mod notes;
mod outline;
pub mod proofs;
mod resolve;
mod things;
pub mod web;

use std::collections::{HashMap, VecDeque};

use frakreader_model::{Index, Note, Place, Size, ThingKind};

use crate::passage::{Layout, Needs, Pages, headings, passage};
use crate::text::TextLayer;
use bibliography::Bibliography;
use flow::{Flow, Letter, Role, Rows};
use mentions::Candidate;
use things::{Contents, Draft};

pub use proofs::is_division;
pub use resolve::SHOWN;

/// The version of the rules. **Raise it whenever the index of any paper changes**, so that
/// what was kept of older rules is built anew.
pub const RULES: u32 = 15;

/// How much of the text of a page is looked at again with the next one, in letters: at least
/// a sentence.
const OVERLAP: usize = 420;
/// A statement does not go over more pages than this.
const LONGEST: usize = 5;
/// So many pages are read before the first one is looked at, to know the size of the text.
const AHEAD: usize = 3;
/// And so many at most, if two sizes have about as many letters: an abstract, footnotes and
/// captions can be most of the first pages.
const MOST_AHEAD: usize = 8;

/// The last pages, to find where a statement ends.
#[derive(Default)]
struct Recent {
    first: usize,
    layouts: VecDeque<Layout>,
    /// There are no pages after these.
    ended: bool,
}

impl Pages for Recent {
    fn count(&self) -> usize {
        let known = self.first + self.layouts.len();
        if self.ended { known } else { known + 1 }
    }
    fn layout(&self, page: usize) -> Option<&Layout> {
        self.layouts.get(page.checked_sub(self.first)?)
    }
}

/// Builds the index of a paper. The pages have to come in order.
#[derive(Default)]
pub struct Builder {
    pages: usize,
    /// Pages that were not looked at yet.
    ahead: Vec<(TextLayer, Size)>,
    /// The number of letters of each size, in halves of a point.
    sizes: HashMap<u32, usize>,
    recent: Recent,
    drafts: Vec<Draft>,
    ends: Vec<Option<Place>>,
    /// Drafts whose end is still looked for.
    waiting: Vec<usize>,
    contents: Vec<Contents>,
    items: Vec<resolve::Item>,
    bibliography: Bibliography,
    candidates: Vec<Candidate>,
    proofs: proofs::Proofs,
    notes: Vec<Note>,
    headings: outline::Headings,
    /// The end of the text so far, and how much of it was dealt with.
    text: Vec<Letter>,
    done: usize,
    /// The first and the last lines of the pages, without numbers, and how often each was
    /// seen.
    edges: HashMap<String, usize>,
    /// Which drafts and candidates are on such a line.
    on_edge: Vec<(Place, String)>,
}

/// A line without what changes from page to page.
fn without_numbers(row: &str) -> String {
    let letters = row.chars().filter(|c| c.is_alphabetic());
    letters.flat_map(char::to_lowercase).collect()
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of the page that is wanted next.
    pub fn next_page(&self) -> usize {
        self.pages + self.ahead.len()
    }

    /// The lines of the printed table of contents on the pages so far: number, title and place.
    pub fn contents(&mut self) -> Vec<(String, String, Place)> {
        self.catch_up();
        let lines = self.contents.iter();
        lines
            .map(|line| (line.label.clone(), line.title.clone(), line.place))
            .collect()
    }

    /// Reads a page.
    pub fn add(&mut self, layer: TextLayer, size: Size) {
        for c in &layer.page().chars {
            if c.value.is_alphabetic() && c.size.is_finite() {
                let size = (c.size.clamp(0.0, 200.0) * 2.0).round() as u32;
                *self.sizes.entry(size).or_default() += 1;
            }
        }
        self.ahead.push((layer, size));
        let known = self.ahead.len() >= AHEAD && self.knows_size();
        if self.pages > 0 || known || self.ahead.len() >= MOST_AHEAD {
            self.catch_up();
        }
    }

    /// The size that most letters have, in halves of a point. The smaller one settles ties, so
    /// that the result is always the same.
    fn usual_size(&self) -> Option<u32> {
        let sizes = self.sizes.iter();
        let usual = sizes.max_by_key(|(size, count)| (**count, u32::MAX - **size));
        usual.map(|(size, _)| *size)
    }

    /// Whether the size of the text can be told from the pages so far: no larger size has
    /// nearly as many letters.
    fn knows_size(&self) -> bool {
        let Some(usual) = self.usual_size() else {
            return true;
        };
        let larger = self.sizes.iter().filter(|(size, _)| **size > usual + 1);
        let most = larger.map(|(_, count)| *count).max().unwrap_or(0);
        most * 4 < self.sizes[&usual]
    }

    fn catch_up(&mut self) {
        for (layer, size) in std::mem::take(&mut self.ahead) {
            self.read(&layer, size);
        }
    }

    fn read(&mut self, layer: &TextLayer, size: Size) {
        let page = self.pages;
        self.pages += 1;
        let usual = self.usual_size().map(|size| size as f32 / 2.0);
        let layout = Layout::with_size(layer, size, usual);
        let mut rows = Rows::new(&layout);
        self.mark_edges(&mut rows, &layout, page);
        self.bibliography.read(&mut rows, &layout, page);
        let found = things::find(&mut rows, &layout, layer, page);
        for mut draft in found.drafts {
            let float = [ThingKind::Figure, ThingKind::Table, ThingKind::Algorithm];
            // A link may lead to a picture, whose name is below it.
            if !float.contains(&draft.kind)
                && let Some(row) = (0..rows.all.len()).find(|r| rows.place(*r, page) == draft.start)
            {
                let is_formula = draft.kind == ThingKind::Equation;
                (draft.start, draft.free) = rows.start(row, page, is_formula);
            }
            if matches!(draft.kind, ThingKind::Result) {
                self.waiting.push(self.drafts.len());
            }
            self.drafts.push(draft);
            self.ends.push(None);
        }
        let listed = self.contents.len();
        self.contents.extend(found.contents);
        self.headings.read(&outline::Page {
            rows: &rows,
            layout: &layout,
            layer,
            number: page,
            usual,
            contents: &self.contents,
            listed: &self.contents[listed..],
        });
        self.items.extend(found.items);
        self.proofs.read(&rows, &layout, layer, page);
        self.notes.extend(notes::find(&rows, layer, page));
        let flow = Flow::new(layer, &rows, page);
        self.bibliography.take(&flow.listed);
        self.read_text(flow.text, false);
        for part in [flow.asides, flow.listed] {
            let mut found = mentions::scan(&part);
            // Entries are not about this paper.
            if part
                .iter()
                .any(|l| rows.roles.get(l.row as usize) == Some(&Role::Listed))
            {
                found.retain(|found| matches!(found.form, mentions::Form::Address(_)));
            }
            let known = self.candidates.len();
            self.candidates
                .extend(mentions::candidates(&part, found, known, |_| true));
        }
        drop(rows);
        self.recent.layouts.push_back(layout);
        self.find_ends();
    }

    /// Marks the lines at the top and the bottom that were there on the pages before, too.
    fn mark_edges(&mut self, rows: &mut Rows<'_>, layout: &Layout, page: usize) {
        let mut ends: Vec<usize> = Vec::new();
        for column in 0..3 {
            let mut own = (0..rows.all.len()).filter(|i| rows.all[*i].0 == column);
            let first = own.next();
            ends.extend(first);
            ends.extend(own.next_back());
        }
        for index in ends {
            let row = rows.all[index].2;
            let text = without_numbers(&row.string());
            // "Proposition 4.2." and "Proposition 4.3." may begin one page after the other. "ON THE
            // KITE ALGORITHM 29" reads like a result as well, but it is no line of the text: see
            // `without_edges`.
            // A running head may repeat the title of a section, which is larger than the text.
            let is_title = row.size
                > 1.1
                    * layout
                        .em
                        .max(self.usual_size().map_or(0.0, |s| s as f32 / 2.0));
            if text.chars().count() < 4 || is_title || headings::result(row, layout, true).is_some()
            {
                continue;
            }
            let seen = self.edges.entry(text.clone()).or_default();
            *seen += 1;
            if *seen > 2 {
                rows.roles[index] = Role::Edge;
            } else {
                self.on_edge.push((rows.place(index, page), text));
            }
        }
    }

    /// Looks for references in the text up to the beginning of its last sentence, as the rest
    /// may go on on the next page.
    fn read_text(&mut self, new: Vec<Letter>, last: bool) {
        if !self.text.is_empty() && !new.is_empty() {
            // Pages are joined like lines. "3.2" may follow "Theorem".
            let space = Letter {
                c: ' ',
                ..Letter::BREAK
            };
            self.text.push(space);
        }
        self.text.extend(new);
        let text = &self.text;
        let end = if last {
            text.len()
        } else {
            let from = text.len().saturating_sub(OVERLAP).max(self.done);
            let ends = |at: &usize| {
                text[*at].c == '\n'
                    || text[*at].c == '.' && text.get(at + 1).is_some_and(|l| l.c == ' ')
            };
            // The last sentence, unless it is too short to say where it belongs.
            let near = text.len().saturating_sub(12).max(from);
            let at = (from..near).rev().find(ends);
            at.map_or(from, |at| at + 1)
        };
        let found = mentions::scan(text);
        let done = self.done;
        let accept =
            |letters: &std::ops::Range<usize>| letters.start >= done && letters.start < end;
        let known = self.candidates.len();
        let new = mentions::candidates(text, found, known, accept);
        self.candidates.extend(new);
        let keep = end.saturating_sub(OVERLAP);
        self.text.drain(..keep);
        self.done = end - keep;
    }

    /// Finds where the statements end that began on the pages so far.
    fn find_ends(&mut self) {
        let mut waiting = std::mem::take(&mut self.waiting);
        waiting.retain(|index| {
            let start = self.drafts[*index].start;
            if start.page < self.recent.first {
                return false;
            }
            match passage(&self.recent, start.page, Some(start.point())) {
                Ok(passage) => {
                    let last = passage.parts.last();
                    self.ends[*index] = last.map(|part| Place {
                        page: part.page,
                        column: self.column_of(part.page, part.area.left, part.area.right),
                        area: part.area,
                    });
                    false
                }
                Err(Needs(_)) => true,
            }
        });
        // Pages from the first one that is still needed on.
        let needed = waiting
            .iter()
            .map(|index| self.drafts[*index].start.page)
            .min();
        let last = self.pages.saturating_sub(1);
        let from = needed
            .unwrap_or(last)
            .max((last + 1).saturating_sub(LONGEST));
        while self.recent.first < from {
            self.recent.layouts.pop_front();
            self.recent.first += 1;
        }
        self.waiting = waiting;
    }

    fn column_of(&self, page: usize, left: f32, right: f32) -> u8 {
        let Some([_, one, two]) = self.recent.layout(page).map(|l| l.columns.as_slice()) else {
            return 0;
        };
        let middle = (one.bounds.right + two.bounds.left) / 2.0;
        if right < middle + 5.0 {
            1
        } else if left > middle - 5.0 {
            2
        } else {
            0
        }
    }

    /// Puts everything together. No page may come after this.
    pub fn finish(mut self) -> Index {
        self.catch_up();
        self.read_text(Vec::new(), true);
        self.recent.ended = true;
        self.find_ends();
        // What was at the edge of a page before it was clear that it is there on every page.
        let edges = &self.edges;
        let mut places = self
            .on_edge
            .iter()
            .filter(|(_, text)| edges[text] > 2)
            .peekable();
        if places.peek().is_some() {
            let places: Vec<Place> = places.map(|(place, _)| *place).collect();
            let on_edge = |place: &Place| {
                let from = places.partition_point(|edge| edge.page < place.page);
                let here = places[from..]
                    .iter()
                    .take_while(|edge| edge.page == place.page);
                here.into_iter().any(|edge| {
                    edge.area.top - 1.0 < place.area.top
                        && place.area.bottom < edge.area.bottom + 1.0
                })
            };
            let keep: Vec<bool> = self.drafts.iter().map(|d| !on_edge(&d.start)).collect();
            let mut kept = keep.iter();
            self.drafts.retain(|_| *kept.next().unwrap_or(&true));
            self.proofs.retain(|place| !on_edge(place));
            self.headings.retain(|place| !on_edge(place));
            let mut kept = keep.iter();
            self.ends.retain(|_| *kept.next().unwrap_or(&true));
            for candidate in &mut self.candidates {
                if candidate.places.first().is_some_and(on_edge) {
                    // Others count on its number, so it stays without a place.
                    candidate.places.clear();
                }
            }
        }
        let outline = self.headings.finish().map(|(outline, sections)| {
            things::add_sections(&mut self.drafts, &mut self.ends, sections);
            outline
        });
        let mut index = resolve::resolve(resolve::Read {
            drafts: self.drafts,
            ends: self.ends,
            contents: self.contents,
            items: self.items,
            entries: self.bibliography.finish(),
            candidates: self.candidates,
            notes: self.notes,
        });
        index.has_text = !self.sizes.is_empty();
        index.outline = outline.unwrap_or_default();
        index.proofs = self.proofs.resolve(&index);
        index
    }
}

#[cfg(test)]
pub(crate) mod tests;
