//! Finds the highlights of an earlier version of a paper again, as after running LaTeX. That
//! happens once for each paper that has any, after everything that is wanted for the view.
//! What is not found stays in the list and is said to be missing.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use frakreader_analysis::TextLayer;
use frakreader_analysis::highlights::{self as rules, Words, find_again};
use frakreader_render::View;
use iced::Task;

use super::{DocumentId, Load, Message, PagesRead, Viewer};

type Shared<T> = Arc<Mutex<Vec<(usize, T)>>>;

/// Something about pages has been read.
#[derive(Clone, Debug)]
pub enum Read {
    /// Their text as it is searched.
    Texts(Shared<String>),
    /// Their text with the places of all letters.
    Layers(Shared<TextLayer>),
}

/// The place of a lost one: its number, the page and the part of its text.
type Match = (usize, usize, Range<usize>);

/// How far it has come.
#[derive(Debug)]
pub enum LostSearch {
    Begin,
    /// Waits for the render thread.
    Waiting(Vec<Match>),
    Texts(Vec<String>),
    Matched(Vec<Match>),
}

fn take<T>(shared: &Shared<T>) -> Vec<(usize, T)> {
    std::mem::take(&mut *shared.lock().unwrap_or_else(PoisonError::into_inner))
}

impl Viewer {
    /// Begins if there is something to look for.
    pub(super) fn look_for_lost(&mut self, id: DocumentId) {
        let book = self.books.get(&id);
        if book.is_some_and(|book| book.lost().iter().any(|lost| lost.words.is_some())) {
            self.lost.insert(id, LostSearch::Begin);
        }
    }

    pub(super) fn looks_for_lost(&self, id: DocumentId) -> bool {
        self.lost.contains_key(&id)
    }

    /// Does the next step for the active paper, if there is one and what it needs is there.
    pub(super) fn look_on_for_lost(&mut self) -> Task<Message> {
        let id = self.tab().id;
        let pages = self.tab().view.as_ref().map(View::pages);
        let (Some(pages), Load::Open, Some(thread)) = (pages, &self.tab().load, &self.thread)
        else {
            return Task::none();
        };
        match self.lost.get(&id) {
            Some(LostSearch::Begin) => {
                let (read, receiver) = PagesRead::new();
                for page in 0..pages {
                    let read = Arc::clone(&read);
                    thread.text(
                        id,
                        page,
                        Box::new(move |text| {
                            let layer = TextLayer::new(text.unwrap_or_default());
                            read.add(page, layer.searchable());
                        }),
                    );
                }
                self.lost.insert(id, LostSearch::Waiting(Vec::new()));
                Task::perform(receiver, move |texts| {
                    let texts = Arc::new(Mutex::new(texts.unwrap_or_default()));
                    Message::Lost(id, Read::Texts(texts))
                })
            }
            // Those that the PDF has must be known, or some would be there twice.
            Some(LostSearch::Texts(_)) if !self.knows_all_marks(id, pages) => Task::none(),
            Some(LostSearch::Texts(texts)) => {
                let matches = self.match_lost(id, texts);
                self.lost.insert(id, LostSearch::Matched(matches));
                self.look_on_for_lost()
            }
            Some(LostSearch::Matched(matches)) => {
                let matches = matches.clone();
                let pages: BTreeSet<usize> = matches.iter().map(|(_, page, _)| *page).collect();
                if pages.is_empty() {
                    self.finish_lost(id, &matches, &[]);
                    return Task::none();
                }
                let (read, receiver) = PagesRead::new();
                for page in pages {
                    let read = Arc::clone(&read);
                    let layer = move |text| read.add(page, TextLayer::new(text));
                    let reply = move |text: Result<_, _>| layer(text.unwrap_or_default());
                    thread.text(id, page, Box::new(reply));
                }
                self.lost.insert(id, LostSearch::Waiting(matches));
                Task::perform(receiver, move |layers| {
                    let layers = Arc::new(Mutex::new(layers.unwrap_or_default()));
                    Message::Lost(id, Read::Layers(layers))
                })
            }
            Some(LostSearch::Waiting(_)) | None => Task::none(),
        }
    }

    fn knows_all_marks(&self, id: DocumentId, pages: usize) -> bool {
        let book = self.books.get(&id);
        (0..pages).all(|page| book.is_some_and(|book| book.has_read(page)))
    }

    fn match_lost(&self, id: DocumentId, texts: &[String]) -> Vec<Match> {
        let Some(book) = self.books.get(&id) else {
            return Vec::new();
        };
        let lost = book.lost().iter().enumerate();
        let matches = lost.filter_map(|(index, lost)| {
            let words = lost.words.as_ref()?;
            let words = Words {
                text: words.text.clone(),
                before: words.before.clone(),
                after: words.after.clone(),
            };
            let (page, bytes) = find_again(&words, texts)?;
            Some((index, page, bytes))
        });
        matches.collect()
    }

    pub(super) fn read_for_lost(&mut self, id: DocumentId, read: Read) {
        let Some(LostSearch::Waiting(matches)) = self.lost.remove(&id) else {
            return;
        };
        let tab = self.of(id).next();
        let pages = tab.filter(|tab| tab.load == Load::Open);
        let pages = pages.and_then(|tab| Some(tab.view.as_ref()?.pages()));
        let Some(pages) = pages else {
            // It was closed meanwhile. Once it is open again, it begins anew.
            self.lost.insert(id, LostSearch::Begin);
            return;
        };
        match read {
            Read::Texts(found) => {
                let mut texts = vec![String::new(); pages];
                for (page, text) in take(&found) {
                    if let Some(place) = texts.get_mut(page) {
                        *place = text;
                    }
                }
                self.lost.insert(id, LostSearch::Texts(texts));
            }
            Read::Layers(layers) => self.finish_lost(id, &matches, &take(&layers)),
        }
    }

    /// Puts what was found into its place. The rest stays lost.
    fn finish_lost(&mut self, id: DocumentId, matches: &[Match], layers: &[(usize, TextLayer)]) {
        self.lost.remove(&id);
        let Some(book) = self.books.get_mut(&id) else {
            return;
        };
        let lost = book.lost().to_vec();
        let pages = self.tabs.iter().find(|tab| tab.id == id);
        let pages = pages.and_then(|tab| Some(tab.view.as_ref()?.pages()));
        // Then this file comes from one into which they were saved, and another program has
        // taken out what is missing. That is no loss.
        let was_saved = (0..pages.unwrap_or(0)).any(|page| book.has_own(page));
        let mut left = Vec::new();
        for (index, lost) in lost.into_iter().enumerate() {
            if was_saved && lost.in_file {
                continue;
            }
            let found = matches.iter().find(|(number, ..)| *number == index);
            let new = found.and_then(|(_, page, bytes)| {
                let (_, layer) = layers.iter().find(|(number, _)| number == page)?;
                let chars = layer.chars_of(bytes.clone());
                let areas = layer.areas(chars.clone());
                let mut marks = rules::add(book.on_page(*page), layer, chars, lost.colour)?;
                if let Some(note) = lost.note.as_ref().filter(|note| !note.is_empty()) {
                    let area = areas.first()?;
                    let centre = frakreader_model::Point {
                        x: (area.left + area.right) / 2.0,
                        y: (area.top + area.bottom) / 2.0,
                    };
                    let place = rules::at(&marks, centre)?;
                    marks[place].highlight.note.clone_from(note);
                }
                Some((*page, marks))
            });
            match new {
                Some((page, marks)) => book.found(page, marks),
                None => left.push(lost),
            }
        }
        book.set_lost(left);
    }
}
