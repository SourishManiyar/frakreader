//! What the user has done to one paper: its highlights, what was put right in its index, the
//! outline if that was changed, and how to undo all of it, in one order. Of the highlights it is known what the PDF holds itself and what
//! has changed. What happens to those on a page when one is added or cut is decided in
//! `frakreader_analysis::highlights`, what the viewer does with them is in `viewer/highlights.rs`.
//!
//! A page has the highlights of the PDF until the user changes something on it. From then on
//! it has a list of its own, which takes the place of those. So nothing is shown twice, and
//! what has to be saved into the PDF is every page with a list of its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use frakreader_analysis::TextLayer;
use frakreader_analysis::highlights::{Mark, Words, arrange};
use frakreader_analysis::outline::{Edit, is_sound};
use frakreader_model::{Correction, Highlight, OutlineItem, Rgb, Target};
use frakreader_pdf::{PageHighlights, Writable};
use frakreader_store::{Highlights, Lost, PageOfHighlights, SaveTarget};

use crate::saver::Changes;

/// How many changes can be undone.
const UNDO: usize = 200;

/// What a page had before a change, and what it has after it.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    page: usize,
    before: Vec<Mark>,
    after: Vec<Mark>,
}

/// Something that can be taken back as a whole.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Marks(Vec<Change>),
    /// What was there instead of what is there now.
    Corrections {
        before: Vec<Correction>,
        after: Vec<Correction>,
    },
    Entries(Edit),
    /// Another outline takes the place of the one before. Nothing is that of the paper itself.
    Outline {
        before: Option<Vec<OutlineItem>>,
        after: Option<Vec<OutlineItem>>,
        edit: Edit,
    },
}

/// What has changed when a step was taken back or done again.
#[derive(Clone, Debug, PartialEq)]
pub enum Stepped {
    /// The highlights of this page, and maybe of others.
    Page(usize),
    /// These corrections are gone, and those are there.
    Corrections {
        gone: Vec<Correction>,
        back: Vec<Correction>,
    },
    /// The outline, in this way.
    Outline(Edit),
}

#[derive(Clone, Debug, Default)]
pub struct Book {
    /// The highlights in the PDF, of the pages read so far.
    in_file: HashMap<usize, Vec<Mark>>,
    /// Pages that differ from that.
    changed: BTreeMap<usize, Vec<Mark>>,
    /// Those of an earlier version of the paper that are not found in this one.
    lost: Vec<Lost>,
    /// In the order in which they were made.
    corrections: Vec<Correction>,
    /// The outline as the user has changed it. Nothing as long as it is that of the paper.
    outline: Option<Vec<OutlineItem>>,
    /// The one that was written into the PDF while this is open. As long as it is the same, nothing is
    /// edited.
    outline_in_file: Option<Vec<OutlineItem>>,
    /// Whether the outline goes into the PDF as well, once the user was asked that.
    pub outline_goes: Option<bool>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Where they are to be saved.
    pub target: Option<SaveTarget>,
    pub writable: Writable,
    /// Pages and other things that are not in the database yet.
    unsaved_pages: BTreeSet<usize>,
    unsaved_lost: bool,
    unsaved_target: bool,
    /// Those that were added or taken away, by when they were made.
    unsaved_corrections: BTreeSet<i64>,
    unsaved_outline: bool,
}

/// Whether two lists look the same to a reader.
fn is_same(a: &[Mark], b: &[Mark]) -> bool {
    let is_in = |mark: &Mark| b.iter().any(|b| b.highlight.is_same(&mark.highlight));
    a.len() == b.len() && a.iter().all(is_in)
}

fn to_saved(mark: &Mark, secret: bool) -> frakreader_store::Highlight {
    let Highlight {
        areas,
        colour,
        note,
    } = mark.highlight.clone();
    let words = mark.words.clone().filter(|_| !secret);
    frakreader_store::Highlight {
        areas,
        colour,
        note: (!secret || note.is_empty()).then_some(note),
        words: words.map(|words| frakreader_store::Words {
            text: words.text,
            before: words.before,
            after: words.after,
        }),
    }
}

/// Stands for a note that was not saved, because the paper has a password, until the PDF has
/// been read. Nobody would write this.
const SECRET_NOTE: &str = "\0";

fn from_saved(saved: frakreader_store::Highlight) -> Mark {
    Mark {
        highlight: Highlight {
            areas: saved.areas,
            colour: saved.colour,
            note: saved.note.unwrap_or_else(|| SECRET_NOTE.into()),
        },
        words: saved.words.map(|words| Words {
            text: words.text,
            before: words.before,
            after: words.after,
        }),
    }
}

impl Book {
    /// What there is on a page, as far as it is known.
    pub fn on_page(&self, page: usize) -> &[Mark] {
        let marks = self.changed.get(&page).or_else(|| self.in_file.get(&page));
        marks.map_or(&[], Vec::as_slice)
    }

    /// Whether the highlights that the PDF has on this page have been read.
    pub fn has_read(&self, page: usize) -> bool {
        self.in_file.contains_key(&page)
    }

    /// Whether the PDF has some on this page.
    pub fn has_own(&self, page: usize) -> bool {
        self.in_file
            .get(&page)
            .is_some_and(|marks| !marks.is_empty())
    }

    /// All highlights in the order of the paper, by their page and place on it. Of the
    /// given colour only, if there is one.
    pub fn list(&self, colour: Option<Rgb>) -> Vec<(usize, usize)> {
        let pages: BTreeSet<usize> = self
            .in_file
            .keys()
            .chain(self.changed.keys())
            .copied()
            .collect();
        let marks = pages.into_iter().flat_map(|page| {
            let marks = self.on_page(page).iter().enumerate();
            marks.map(move |(index, mark)| (page, index, mark))
        });
        let wanted = |mark: &Mark| colour.is_none_or(|colour| mark.highlight.colour == colour);
        let marks = marks.filter(|(.., mark)| wanted(mark));
        marks.map(|(page, index, _)| (page, index)).collect()
    }

    pub fn lost(&self) -> &[Lost] {
        &self.lost
    }

    /// The PDF has these on a page.
    pub fn read(&mut self, page: usize, found: Vec<Highlight>) {
        if self.has_read(page) {
            return;
        }
        let found: Vec<Mark> = found.into_iter().map(Mark::from).collect();
        if let Some(marks) = self.changed.get_mut(&page) {
            for mark in marks.iter_mut().filter(|m| m.highlight.note == SECRET_NOTE) {
                let named = |note: &str| Highlight {
                    note: note.into(),
                    ..mark.highlight.clone()
                };
                let same = found.iter().map(|found| &found.highlight);
                let mut same = same.filter(|f| !f.note.is_empty() && named(&f.note).comes_from(f));
                mark.highlight.note = same.next().map(|f| f.note.clone()).unwrap_or_default();
            }
        }
        self.in_file.insert(page, found);
        self.settle(page);
    }

    /// A page that has what the PDF has needs no list of its own.
    fn settle(&mut self, page: usize) {
        if let (Some(mine), Some(file)) = (self.changed.get(&page), self.in_file.get(&page))
            && is_same(mine, file)
        {
            self.changed.remove(&page);
            self.unsaved_pages.insert(page);
        }
    }

    /// The text of a page is known, so the words of its highlights can be read.
    pub fn read_words(&mut self, page: usize, layer: &TextLayer) {
        let lists = [self.in_file.get_mut(&page), self.changed.get_mut(&page)];
        for marks in lists.into_iter().flatten() {
            if marks.iter().any(|mark| mark.words.is_none()) {
                arrange(marks, layer);
            }
        }
    }

    fn put(&mut self, page: usize, marks: Vec<Mark>) {
        self.changed.insert(page, marks);
        self.unsaved_pages.insert(page);
        self.settle(page);
    }

    /// Changes some pages in one step, which can be undone. Returns whether anything is
    /// different then.
    pub fn change(&mut self, pages: Vec<(usize, Vec<Mark>)>) -> bool {
        let pages = pages.into_iter().map(|(page, after)| Change {
            page,
            before: self.on_page(page).to_vec(),
            after,
        });
        let changes: Vec<Change> = pages.filter(|c| !is_same(&c.before, &c.after)).collect();
        if changes.is_empty() {
            return false;
        }
        for change in &changes {
            self.put(change.page, change.after.clone());
        }
        self.note(Step::Marks(changes));
        true
    }

    fn note(&mut self, step: Step) {
        self.redo.clear();
        self.undo.push(step);
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
    }

    pub fn corrections(&self) -> &[Correction] {
        &self.corrections
    }

    /// Adds corrections and takes others away, by when they were made, in one step that can be
    /// undone.
    pub fn put_right(&mut self, new: Vec<Correction>, old: &[i64]) {
        let is_old = |own: &&Correction| old.contains(&own.made);
        let before: Vec<Correction> = self.corrections.iter().filter(is_old).cloned().collect();
        if new.is_empty() && before.is_empty() {
            return;
        }
        self.exchange(&before, &new);
        self.note(Step::Corrections { before, after: new });
    }

    fn exchange(&mut self, old: &[Correction], new: &[Correction]) {
        let is_old = |own: &Correction| old.iter().any(|old| old.made == own.made);
        self.corrections.retain(|own| !is_old(own));
        self.corrections.extend(new.iter().cloned());
        self.corrections.sort_by_key(|own| own.made);
        let changed = old.iter().chain(new).map(|own| own.made);
        self.unsaved_corrections.extend(changed);
    }

    /// The outline as the user has changed it, if so.
    pub fn outline(&self) -> Option<&[OutlineItem]> {
        let is_other = self.outline != self.outline_in_file;
        self.outline.as_deref().filter(|_| is_other)
    }

    /// Changes the outline in one step that can be undone. `shown` is what it was before.
    pub fn change_outline(&mut self, shown: &[OutlineItem], edit: Edit) {
        let step = match &mut self.outline {
            Some(items) => {
                edit.apply(items);
                Step::Entries(edit)
            }
            None => {
                let mut items = shown.to_vec();
                edit.apply(&mut items);
                self.outline = Some(items.clone());
                Step::Outline {
                    before: None,
                    after: Some(items),
                    edit,
                }
            }
        };
        self.unsaved_outline = true;
        self.note(step);
    }

    /// Takes another outline instead of the one that is `shown`, in one step that can be undone: that of
    /// the paper itself, `own`, or `instead` of it another one. Returns how it has changed.
    pub fn replace_outline(
        &mut self,
        shown: &[OutlineItem],
        own: &[OutlineItem],
        instead: Option<Vec<OutlineItem>>,
    ) -> Option<Edit> {
        let instead = instead.or_else(|| self.outline_in_file.clone());
        if self.outline == instead {
            return None;
        }
        let new = instead.as_deref().unwrap_or(own);
        // The entries may be the same, and only the word "Edited" goes.
        let edit = Edit::between(shown, new).unwrap_or_default();
        let before = std::mem::replace(&mut self.outline, instead.clone());
        self.unsaved_outline = true;
        self.note(Step::Outline {
            before,
            after: instead,
            edit: edit.clone(),
        });
        Some(edit)
    }

    /// Takes back the last change, or with `again` the last one that was taken back. Returns
    /// what is different then: the first page with other highlights, corrections or the outline.
    pub fn step(&mut self, again: bool) -> Option<Stepped> {
        let step = if again {
            self.redo.pop()
        } else {
            self.undo.pop()
        }?;
        let stepped = match &step {
            Step::Marks(changes) => {
                for change in changes {
                    let marks = if again { &change.after } else { &change.before };
                    self.put(change.page, marks.clone());
                }
                Stepped::Page(changes.first()?.page)
            }
            Step::Corrections { before, after } => {
                let (gone, back) = if again {
                    (before, after)
                } else {
                    (after, before)
                };
                self.exchange(gone, back);
                Stepped::Corrections {
                    gone: gone.clone(),
                    back: back.clone(),
                }
            }
            Step::Entries(edit) => {
                let edit = if again { edit.clone() } else { edit.inverse() };
                edit.apply(self.outline.get_or_insert_default());
                self.unsaved_outline = true;
                Stepped::Outline(edit)
            }
            Step::Outline {
                before,
                after,
                edit,
            } => {
                self.outline.clone_from(if again { after } else { before });
                self.unsaved_outline = true;
                Stepped::Outline(if again { edit.clone() } else { edit.inverse() })
            }
        };
        let other = if again {
            &mut self.undo
        } else {
            &mut self.redo
        };
        other.push(step);
        Some(stepped)
    }

    /// Puts what was found again into its place. This is not a step of the user.
    pub fn found(&mut self, page: usize, marks: Vec<Mark>) {
        self.put(page, marks);
    }

    pub fn set_lost(&mut self, lost: Vec<Lost>) {
        self.unsaved_lost |= self.lost != lost;
        self.lost = lost;
    }

    pub fn set_target(&mut self, target: SaveTarget) {
        self.unsaved_target |= self.target.as_ref() != Some(&target);
        self.target = Some(target);
    }

    // The database.

    /// What was saved about this paper. What the user has done meanwhile stays.
    pub fn load(&mut self, saved: Highlights) {
        for (page, content) in saved.pages {
            if content.changed && !self.changed.contains_key(&page) {
                let marks = content.highlights.into_iter().map(from_saved).collect();
                self.changed.insert(page, marks);
                self.settle(page);
            }
        }
        if self.lost.is_empty() {
            self.lost = saved.lost;
        }
        self.target = self.target.take().or(saved.target);
    }

    /// What was put right in this paper before, by this window or another one.
    pub fn load_corrections(&mut self, saved: Vec<Correction>) {
        for own in saved {
            let is_known = self.corrections.iter().any(|known| known.made == own.made);
            // What was taken back a moment ago may still have been in the database.
            if !is_known && !self.unsaved_corrections.contains(&own.made) {
                self.corrections.push(own);
            }
        }
        self.corrections.sort_by_key(|own| own.made);
    }

    /// The outline as the user has changed it before. What was done meanwhile stays.
    pub fn load_outline(&mut self, saved: Option<Vec<OutlineItem>>) {
        if self.outline.is_none() && !self.unsaved_outline {
            self.outline = saved.filter(|items| is_sound(items));
        }
    }

    /// What has changed since this was last asked for. `secret` papers have a password.
    pub fn take_unsaved(&mut self, secret: bool) -> Changes {
        // Titles are text of the paper.
        let outline = std::mem::take(&mut self.unsaved_outline) && !secret;
        let corrections = std::mem::take(&mut self.unsaved_corrections).into_iter();
        let corrections = corrections.map(|made| {
            let own = self.corrections.iter().find(|own| own.made == made);
            let own = own.cloned().map(|own| Correction {
                change: if secret {
                    own.change.without_text()
                } else {
                    own.change
                },
                ..own
            });
            (made, own)
        });
        let corrections = corrections.collect();
        let pages = std::mem::take(&mut self.unsaved_pages).into_iter();
        let pages = pages.map(|page| {
            let content = PageOfHighlights {
                changed: self.changed.contains_key(&page),
                highlights: self
                    .on_page(page)
                    .iter()
                    .map(|m| to_saved(m, secret))
                    .collect(),
            };
            (
                page,
                (content.changed || !content.highlights.is_empty()).then_some(content),
            )
        });
        Changes {
            corrections,
            outline: outline.then(|| self.outline().map(<[_]>::to_vec)),
            pages: pages.collect(),
            lost: std::mem::take(&mut self.unsaved_lost).then(|| self.lost.clone()),
            target: std::mem::take(&mut self.unsaved_target)
                .then(|| self.target.clone())
                .flatten(),
        }
    }

    /// Another file with the same contents is open. It has the same highlights.
    pub fn copy_from(&mut self, other: &Self) {
        *self = Self {
            // Which is only a matter of the file.
            writable: self.writable,
            unsaved_pages: BTreeSet::new(),
            unsaved_lost: false,
            unsaved_target: false,
            unsaved_corrections: BTreeSet::new(),
            unsaved_outline: false,
            ..other.clone()
        };
    }

    // Saving into a PDF.

    /// Whether there are highlights that the PDF does not hold, or that it holds and should not.
    pub fn has_marks_to_write(&self) -> bool {
        !self.changed.is_empty()
    }

    /// The outline that goes into the PDF, as the user has said so.
    pub fn outline_to_write(&self) -> Option<&[OutlineItem]> {
        self.outline().filter(|_| self.outline_goes == Some(true))
    }

    /// The same as long as the user was not asked: only who wants to keep it out is not reminded.
    fn outline_to_save(&self) -> Option<&[OutlineItem]> {
        self.outline().filter(|_| self.outline_goes != Some(false))
    }

    /// Whether there is something that the PDF does not hold.
    pub fn differs_from_file(&self) -> bool {
        self.has_marks_to_write() || self.outline_to_save().is_some()
    }

    /// The same for the place where the user saves them.
    pub fn is_unsaved(&self) -> bool {
        match &self.target {
            Some(SaveTarget::Copy(copy)) => copy.saved != self.fingerprint(),
            _ => self.differs_from_file(),
        }
    }

    pub fn to_write(&self) -> Vec<PageHighlights> {
        let pages = self.changed.iter().map(|(page, marks)| PageHighlights {
            page: *page,
            highlights: marks.iter().map(|mark| mark.highlight.clone()).collect(),
        });
        pages.collect()
    }

    /// Tells apart what is to be written.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        for (page, marks) in &self.changed {
            (page, marks.len()).hash(&mut hasher);
            for mark in marks {
                (&mark.highlight.colour, &mark.highlight.note).hash(&mut hasher);
                for area in &mark.highlight.areas {
                    let sides = [area.left, area.top, area.right, area.bottom];
                    sides.map(f32::to_bits).hash(&mut hasher);
                }
            }
        }
        // Without one it is the number that older copies are known by.
        for item in self.outline_to_save().into_iter().flatten() {
            (&item.title, item.level).hash(&mut hasher);
            if let Some(Target::Page(to)) = &item.target {
                (to.page, to.point.map(|at| at.y.to_bits())).hash(&mut hasher);
            }
        }
        hasher.finish()
    }

    /// What is to be known about the paper once these pages are in its PDF.
    pub fn as_saved(&self, secret: bool) -> Highlights {
        let pages = self.changed.iter().filter(|(_, marks)| !marks.is_empty());
        let pages = pages.map(|(page, marks)| {
            let content = PageOfHighlights {
                changed: false,
                highlights: marks.iter().map(|mark| to_saved(mark, secret)).collect(),
            };
            (*page, content)
        });
        Highlights {
            pages: pages.collect(),
            lost: self.lost.clone(),
            target: Some(SaveTarget::File),
        }
    }

    /// The PDF has this outline now, and before it had `own`. What was done before can still be
    /// undone, which then is a change of the new one.
    pub fn outline_written(&mut self, own: &[OutlineItem], written: Vec<OutlineItem>) {
        for step in self.undo.iter_mut().chain(&mut self.redo) {
            if let Step::Outline { before, after, .. } = step {
                for side in [before, after] {
                    side.get_or_insert_with(|| own.to_vec());
                }
            }
        }
        if self.outline.is_none() {
            self.outline = Some(own.to_vec());
        }
        self.outline_in_file = Some(written);
    }

    /// The PDF holds these now. The user may have gone on meanwhile.
    pub fn written(&mut self, pages: Vec<PageHighlights>) {
        for PageHighlights { page, highlights } in pages {
            let words = |highlight: &Highlight| {
                let marks = self.on_page(page).iter();
                let mut marks = marks.filter(|mark| mark.highlight.is_same(highlight));
                marks.next().and_then(|mark| mark.words.clone())
            };
            let marks = highlights.into_iter().map(|highlight| Mark {
                words: words(&highlight),
                highlight,
            });
            let marks = marks.collect();
            self.in_file.insert(page, marks);
            self.settle(page);
        }
        // Whatever differs now belongs to the new file.
        self.unsaved_pages = self.changed.keys().copied().collect();
        // Corrections have gone along. But one may have been made or taken back meanwhile.
        let steps = self.undo.iter().chain(&self.redo);
        let steps = steps.filter_map(|step| match step {
            Step::Corrections { before, after } => Some(before.iter().chain(after)),
            _ => None,
        });
        let own = self.corrections.iter().chain(steps.flatten());
        self.unsaved_corrections = own.map(|own| own.made).collect();
        // So has the outline, and that may have been changed as well.
        self.unsaved_outline = true;
        self.target = Some(SaveTarget::File);
    }
}

#[cfg(test)]
mod tests {
    use frakreader_analysis::outline;
    use frakreader_model::Rect;
    use frakreader_store::Copy;

    use super::*;

    const RED: Rgb = Rgb([255, 0, 0]);
    const BLUE: Rgb = Rgb([0, 0, 255]);

    fn highlight(left: f32, colour: Rgb) -> Highlight {
        let area = Rect {
            left,
            top: 10.0,
            right: left + 5.0,
            bottom: 20.0,
        };
        Highlight {
            areas: vec![area],
            colour,
            note: String::new(),
        }
    }

    fn marks(highlights: &[&Highlight]) -> Vec<Mark> {
        let marks = highlights.iter().map(|highlight| (*highlight).clone());
        marks.map(Mark::from).collect()
    }

    fn on(book: &Book, page: usize) -> Vec<Highlight> {
        let marks = book.on_page(page).iter();
        marks.map(|mark| mark.highlight.clone()).collect()
    }

    #[test]
    fn those_of_the_pdf_are_there_once_and_can_be_changed_and_removed() {
        let (one, two) = (highlight(1.0, RED), highlight(9.0, BLUE));
        let mut book = Book::default();
        assert!(!book.has_read(3) && book.on_page(3).is_empty());
        book.read(3, vec![one.clone(), two.clone()]);
        assert!(!book.is_unsaved());
        assert_eq!(on(&book, 3).len(), 2);
        assert!(book.change(vec![(3, marks(&[&two]))]));
        assert_eq!(on(&book, 3), std::slice::from_ref(&two));
        assert!(book.is_unsaved());
        // It is not read again over what the user has done.
        book.read(3, vec![one.clone()]);
        assert_eq!(on(&book, 3), std::slice::from_ref(&two));
        assert!(!book.change(vec![(3, marks(&[&two]))]), "nothing new");
        // Back to what the PDF has: there is nothing to save.
        assert!(book.change(vec![(3, marks(&[&two, &one]))]));
        assert!(!book.is_unsaved());
        assert_eq!(book.list(None), [(3, 0), (3, 1)]);
        assert_eq!(book.list(Some(BLUE)).len(), 1);
    }

    #[test]
    fn every_step_can_be_taken_back_and_done_again() {
        let mut book = Book::default();
        let (one, two) = (highlight(1.0, RED), highlight(9.0, BLUE));
        assert_eq!(book.step(false), None);
        book.change(vec![(1, marks(&[&one]))]);
        // One step over two pages.
        let both = marks(&[&one, &two]);
        book.change(vec![(1, both.clone()), (2, marks(&[&two]))]);
        assert_eq!(book.step(false), Some(Stepped::Page(1)));
        assert_eq!((on(&book, 1).len(), on(&book, 2).len()), (1, 0));
        assert_eq!(book.step(false), Some(Stepped::Page(1)));
        assert!(on(&book, 1).is_empty());
        assert_eq!(book.step(false), None);
        assert_eq!(book.step(true), Some(Stepped::Page(1)));
        assert_eq!(book.step(true), Some(Stepped::Page(1)));
        assert_eq!((on(&book, 1).len(), on(&book, 2).len()), (2, 1));
        // Something new, and there is nothing to be done again.
        book.step(false);
        book.change(vec![(5, marks(&[&two]))]);
        assert_eq!(book.step(true), None);
        for left in 0..2 * UNDO {
            book.change(vec![(7, marks(&[&highlight(left as f32, RED)]))]);
        }
        assert_eq!(book.undo.len(), UNDO);
    }

    fn need(made: i64) -> Correction {
        use frakreader_model::{Anchor, Change, Identity, Place};
        let place = Place {
            page: 1,
            column: 0,
            area: highlight(1.0, RED).areas[0],
        };
        let what = Identity {
            kind: None,
            name: "secret".into(),
            label: "secret".into(),
        };
        let what = Some(what);
        let own = Anchor { place, what };
        let (part, needed) = (Some("secret".into()), true);
        let change = Change::Need {
            of: own.clone(),
            on: own,
            part,
            needed,
        };
        Correction { made, change }
    }

    fn made(book: &Book) -> Vec<i64> {
        book.corrections().iter().map(|own| own.made).collect()
    }

    #[test]
    fn corrections_and_highlights_are_taken_back_in_one_order() {
        let mut book = Book::default();
        book.put_right(vec![need(1)], &[]);
        book.change(vec![(1, marks(&[&highlight(1.0, RED)]))]);
        // The second one takes the place of the first one.
        book.put_right(vec![need(2)], &[1]);
        assert_eq!(made(&book), [2]);
        let stepped = |gone, back| Some(Stepped::Corrections { gone, back });
        assert_eq!(book.step(false), stepped(vec![need(2)], vec![need(1)]));
        assert_eq!((made(&book), on(&book, 1).len()), (vec![1], 1));
        assert_eq!(book.step(false), Some(Stepped::Page(1)));
        assert_eq!((made(&book), on(&book, 1).len()), (vec![1], 0));
        assert_eq!(book.step(false), stepped(vec![need(1)], vec![]));
        assert_eq!(book.step(false), None);
        for _ in 0..3 {
            book.step(true);
        }
        assert_eq!((made(&book), on(&book, 1).len()), (vec![2], 1));
        // All of them at once is one step, and nothing is none.
        book.put_right(vec![need(3)], &[]);
        book.put_right(Vec::new(), &[2, 3]);
        book.put_right(Vec::new(), &[2, 3]);
        assert!(made(&book).is_empty());
        book.step(false);
        assert_eq!(made(&book), [2, 3]);
    }

    #[test]
    fn each_correction_is_saved_by_itself_and_only_once() {
        let mut book = Book::default();
        book.load_corrections(vec![need(1), need(2)]);
        assert!(book.take_unsaved(false).is_empty());
        book.put_right(vec![need(3)], &[1]);
        // The answer of the database comes late.
        book.load_corrections(vec![need(1), need(2)]);
        assert_eq!(made(&book), [2, 3]);
        let changes = book.take_unsaved(false);
        let wanted = BTreeMap::from([(1, None), (3, Some(need(3)))]);
        assert_eq!(changes.corrections, wanted);
        assert!(book.take_unsaved(false).is_empty());
        // With a password only the places.
        book.put_right(vec![need(4)], &[]);
        let changes = book.take_unsaved(true);
        assert!(!format!("{changes:?}").contains("secret"), "{changes:?}");
        assert_eq!(changes.corrections.len(), 1);
        assert!(format!("{:?}", book.corrections()).contains("secret"));
        // While the paper was written anew, one was made and one was taken back.
        book.put_right(vec![need(5)], &[2]);
        book.take_unsaved(false);
        book.written(Vec::new());
        let changes = book.take_unsaved(false).corrections;
        let known: Vec<_> = changes
            .iter()
            .map(|(made, own)| (*made, own.is_some()))
            .collect();
        assert_eq!(
            known,
            [(1, false), (2, false), (3, true), (4, true), (5, true)]
        );
    }

    fn round_trip(book: &mut Book, secret: bool) -> (Book, Highlights) {
        let changes = book.take_unsaved(secret);
        assert!(book.take_unsaved(secret).is_empty(), "only once");
        let saved = Highlights {
            pages: changes
                .pages
                .into_iter()
                .filter_map(|(p, c)| Some((p, c?)))
                .collect(),
            lost: changes.lost.unwrap_or_default(),
            target: changes.target,
        };
        let mut again = Book::default();
        again.load(saved.clone());
        (again, saved)
    }

    #[test]
    fn a_restart_brings_everything_back() {
        let (one, two) = (highlight(1.0, RED), highlight(9.0, BLUE));
        let mut book = Book::default();
        book.read(1, vec![one.clone()]);
        book.read(2, vec![one.clone()]);
        // The only one of a page is removed: this must be known as well.
        book.change(vec![(1, Vec::new()), (3, marks(&[&two]))]);
        book.set_target(SaveTarget::File);
        let (mut again, _) = round_trip(&mut book, false);
        assert_eq!(again.target, Some(SaveTarget::File));
        for page in 1..=3 {
            let in_file = if page < 3 {
                vec![one.clone()]
            } else {
                Vec::new()
            };
            again.read(page, in_file);
            assert_eq!(on(&again, page), on(&book, page), "page {page}");
        }
        assert!(again.take_unsaved(false).is_empty());
    }

    #[test]
    fn nothing_that_is_written_in_a_paper_with_a_password_is_saved() {
        let noted = Highlight {
            note: "secret".into(),
            ..highlight(1.0, RED)
        };
        let mut book = Book::default();
        book.read(1, vec![noted.clone(), highlight(9.0, RED)]);
        let mut mark = Mark::from(highlight(30.0, BLUE));
        mark.words = Some(Words {
            text: "secret".into(),
            ..Words::default()
        });
        let recoloured = Highlight {
            colour: BLUE,
            ..noted.clone()
        };
        book.change(vec![(1, vec![recoloured.clone().into(), mark])]);
        let (mut again, saved) = round_trip(&mut book, true);
        assert!(!format!("{saved:?}").contains("secret"), "{saved:?}");
        // The note is found in the PDF again.
        again.read(1, vec![noted, highlight(9.0, RED)]);
        assert_eq!(on(&again, 1)[0], recoloured);
        assert_eq!(on(&again, 1)[1], highlight(30.0, BLUE));
    }

    #[test]
    fn after_saving_the_pdf_has_them_and_undo_still_works() {
        let (one, two) = (highlight(1.0, RED), highlight(9.0, BLUE));
        let mut book = Book::default();
        book.read(1, vec![one.clone()]);
        book.read(4, Vec::new());
        book.change(vec![(1, marks(&[&one, &two]))]);
        let written = book.to_write();
        assert_eq!(written.len(), 1);
        let saved = book.as_saved(false);
        assert!(!saved.pages[&1].changed && saved.pages[&1].highlights.len() == 2);
        // One more while it is being written.
        book.change(vec![(4, marks(&[&one]))]);
        book.written(written);
        assert_eq!(on(&book, 1).len(), 2);
        assert_eq!(book.to_write().len(), 1, "only the new one is left");
        book.step(false);
        assert!(!book.is_unsaved());
        // Now the one is gone that is in the PDF.
        book.step(false);
        assert_eq!(on(&book, 1), [one]);
        assert!(book.is_unsaved());
        book.step(true);
        assert!(!book.is_unsaved(), "it is just as in the PDF");
    }

    #[test]
    fn with_a_copy_it_is_known_what_was_saved_into_it() {
        let mut book = Book::default();
        book.read(1, Vec::new());
        book.change(vec![(1, marks(&[&highlight(1.0, RED)]))]);
        let stamp = frakreader_model::FileStamp {
            bytes: 1,
            modified: 1,
        };
        let copy = Copy {
            path: "/copy.pdf".into(),
            stamp,
            saved: book.fingerprint(),
        };
        book.set_target(SaveTarget::Copy(copy));
        assert!(!book.is_unsaved());
        assert!(book.differs_from_file(), "but not into the paper itself");
        book.change(vec![(1, marks(&[&highlight(1.0, BLUE)]))]);
        assert!(book.is_unsaved());
        book.step(false);
        assert!(!book.is_unsaved());
    }

    fn entry(title: &str) -> OutlineItem {
        OutlineItem {
            title: title.into(),
            level: 0,
            target: None,
        }
    }

    #[test]
    fn an_outline_is_that_of_the_paper_until_it_is_changed_and_can_be_again() {
        let own = vec![entry("a"), entry("b")];
        let mut book = Book::default();
        assert_eq!(book.outline(), None);
        book.change_outline(&own, outline::rename(&own, 0, "x").unwrap());
        assert_eq!(book.outline(), Some(&[entry("x"), entry("b")][..]));
        assert_eq!(
            book.take_unsaved(false).outline,
            Some(Some(vec![entry("x"), entry("b")]))
        );
        assert!(book.take_unsaved(false).is_empty());
        // What was saved before does not come over it.
        book.load_outline(Some(vec![entry("old")]));
        let edited = book.outline().unwrap().to_vec();
        assert_eq!(edited.len(), 2);
        assert!(book.replace_outline(&edited, &own, None).is_some());
        assert_eq!(book.outline(), None);
        assert_eq!(book.replace_outline(&own, &own, None), None, "it is there");
        assert_eq!(book.take_unsaved(false).outline, Some(None));
        // The one from the headings instead of a poor one.
        let better = vec![entry("1 One")];
        book.replace_outline(&own, &own, Some(better.clone()));
        assert_eq!(book.outline(), Some(&better[..]));
        for wanted in [None, Some(&edited[..]), None] {
            assert!(matches!(book.step(false), Some(Stepped::Outline(_))));
            assert_eq!(book.outline(), wanted);
        }
        assert_eq!(book.step(false), None);
        for wanted in [Some(&edited[..]), None, Some(&better[..])] {
            book.step(true);
            assert_eq!(book.outline(), wanted);
        }
        // Of a paper with a password nothing leaves the window.
        assert!(book.take_unsaved(true).is_empty());
        // Damage in the database is no outline.
        let mut other = Book::default();
        let deep = OutlineItem {
            level: 3,
            ..entry("deep")
        };
        other.load_outline(Some(vec![deep]));
        assert_eq!(other.outline(), None);
        other.load_outline(Some(better.clone()));
        assert_eq!(other.outline(), Some(&better[..]));
        assert!(other.take_unsaved(false).is_empty());
    }

    /// Highlights, corrections and entries in any order, up to what can be undone.
    #[test]
    fn a_long_series_of_everything_is_undone_and_done_again() {
        let own: Vec<_> = ["a", "b", "c"].map(entry).into();
        let mut book = Book::default();
        let state = |book: &Book| {
            let pages: Vec<_> = (0..3).map(|page| on(book, page)).collect();
            (
                pages,
                book.corrections().to_vec(),
                book.outline().map(<[_]>::to_vec),
            )
        };
        let mut states = vec![state(&book)];
        for number in 0..UNDO {
            match number % 5 {
                0 => {
                    let mark = highlight(number as f32, RED);
                    book.change(vec![(number % 3, marks(&[&mark]))]);
                }
                1 => book.put_right(vec![need(number as i64)], &[]),
                4 if number % 3 == 0 => {
                    let shown = book.outline().unwrap_or(&own).to_vec();
                    book.replace_outline(&shown, &own, None);
                }
                _ => {
                    let shown = book.outline().unwrap_or(&own).to_vec();
                    let title = number.to_string();
                    let edit = match number % 2 {
                        0 => outline::add(&shown, 1, entry(&title)),
                        _ => outline::rename(&shown, 0, &title),
                    };
                    book.change_outline(&shown, edit.unwrap());
                }
            }
            if state(&book) != states[states.len() - 1] {
                states.push(state(&book));
            }
        }
        assert!(states.len() > 180, "{}", states.len());
        for wanted in states.iter().rev().skip(1) {
            assert!(book.step(false).is_some());
            assert_eq!(state(&book), *wanted);
        }
        assert_eq!(book.step(false), None);
        for wanted in &states[1..] {
            assert!(book.step(true).is_some());
            assert_eq!(state(&book), *wanted);
        }
    }
}
