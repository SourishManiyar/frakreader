//! What the viewer does with highlights. They belong to a paper: all tabs with the same one
//! share them, also if it is open from two files.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use frakreader_analysis::TextLayer;
use frakreader_analysis::highlights::{self as rules, Mark};
use frakreader_model::{Correction, Highlight, OutlineItem, Point, Rect, Rgb};
use frakreader_render::{Place, Strip, Turn, View, Want};
use frakreader_store::{FileHash, Highlights};
use iced::widget::operation;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Color, Element, Rectangle, Size, Task, Vector};

use super::pins::Beside;
use super::{DocumentId, Load, Message, PagesRead, Viewer};
use crate::highlight_bar::{self, InBar};
use crate::highlight_list::{self, InList, Row};
use crate::highlights::Book;
use crate::panel;
use crate::preview::cards;
use crate::preview::place::place;
use crate::reach::Part;
use crate::selection::{Selection, Unit};
use crate::sidebar;
use crate::split::Pane;
use crate::style::{self, INKS, Style};
use crate::tab::Tab;

/// Pages looked through at a time for the list.
const PAGES_AT_ONCE: usize = 64;

/// Highlights of pages by their number, as they were read.
pub type PagesOfHighlights = Vec<(usize, Vec<Highlight>)>;

/// A selection that is becoming a highlight. Pages out of view have to be read first.
#[derive(Debug)]
pub struct Making {
    selection: Selection,
    colour: Rgb,
    /// What the pages will have.
    pages: BTreeMap<usize, Vec<Mark>>,
}

impl Making {
    pub fn missing(&self) -> impl Iterator<Item = usize> {
        let pages = self.selection.pages();
        pages.filter(|page| !self.pages.contains_key(page))
    }

    /// The text of a page is there. What the PDF has on it must be known as well.
    pub fn add(&mut self, page: usize, layer: &TextLayer, book: &Book) {
        if !book.has_read(page) || !self.missing().any(|missing| missing == page) {
            return;
        }
        let marks = book.on_page(page);
        let new = rules::add(marks, layer, self.selection.on_page(page), self.colour);
        self.pages
            .insert(page, new.unwrap_or_else(|| marks.to_vec()));
    }
}

impl Viewer {
    pub(super) fn book(&self, tab: &Tab) -> Option<&Book> {
        self.books.get(&tab.id)
    }

    pub(super) fn active_book(&mut self) -> &mut Book {
        let id = self.tab().id;
        self.books.entry(id).or_default()
    }

    /// The database has been asked about a paper.
    pub(super) fn found_highlights(
        &mut self,
        id: DocumentId,
        hash: FileHash,
        saved: Highlights,
        corrections: Vec<Correction>,
        outline: Option<Vec<OutlineItem>>,
    ) {
        // Another file with the same contents may be open. What it has is newer.
        let twin = self
            .tabs
            .iter()
            .find(|t| t.id != id && t.hash == Some(hash));
        let twin = twin.and_then(|tab| self.books.get(&tab.id)).cloned();
        let book = self.books.entry(id).or_default();
        match twin {
            Some(twin) => book.copy_from(&twin),
            None => {
                book.load(saved);
                book.load_corrections(corrections);
                book.load_outline(outline);
            }
        }
        self.show_outline(id, None);
        // Most often the index comes later.
        self.correct(id, None);
        self.look_for_lost(id);
    }

    /// Gives what is new about a paper to other files with the same contents.
    pub(super) fn share(&mut self, id: DocumentId) {
        let hash = self.of(id).find_map(|tab| tab.hash);
        let Some(book) = self.books.get(&id).filter(|_| hash.is_some()).cloned() else {
            return;
        };
        let same = self
            .tabs
            .iter()
            .filter(|tab| tab.id != id && tab.hash == hash);
        for other in same.map(|tab| tab.id).collect::<Vec<_>>() {
            let known = self.books.entry(other).or_default();
            let is_corrected = known.corrections() != book.corrections();
            let has_changed = known.outline() != book.outline();
            known.copy_from(&book);
            if has_changed {
                self.show_outline(other, None);
            }
            if is_corrected {
                self.correct(other, None);
            }
        }
    }

    /// Hands over what is not in the database yet.
    pub(super) fn save_highlights(&mut self) {
        let Some(saver) = &self.saver else { return };
        for tab in &self.tabs {
            let (Some(hash), Some(book)) = (tab.hash, self.books.get_mut(&tab.id)) else {
                continue;
            };
            let changes = book.take_unsaved(tab.password.is_some());
            if !changes.is_empty() {
                saver.save_highlights(hash, changes);
            }
        }
    }

    /// Forgets papers that are no longer open.
    pub(super) fn drop_old_books(&mut self) {
        let tabs = &self.tabs;
        let is_open = |id: &DocumentId| tabs.iter().any(|tab| tab.id == *id);
        self.books.retain(|id, _| is_open(id));
        self.indexes.retain(|id, _| is_open(id));
    }

    // Making and changing them.

    /// Highlights what is selected, as soon as all of it is known.
    pub(super) fn highlight(&mut self, colour: Rgb) {
        self.prefs.ink = colour;
        self.pane.offer = false;
        let selection = self.tab_mut().selection.take_if(|s| !s.is_empty());
        let Some(selection) = selection else { return };
        let mut making = Making {
            selection,
            colour,
            pages: BTreeMap::new(),
        };
        let book = self.books.entry(self.tabs[self.active].id).or_default();
        for page in selection.pages() {
            if let Some(layer) = self.tabs[self.active].text(page) {
                making.add(page, layer, book);
            }
        }
        self.pane.making = Some(making);
        self.finish_making();
    }

    pub(super) fn finish_making(&mut self) {
        let done = |making: &mut Making| making.missing().next().is_none();
        if let Some(making) = self.pane.making.take_if(done) {
            self.change_pages(making.pages.into_iter().collect());
        }
    }

    pub(super) fn change_pages(&mut self, pages: Vec<(usize, Vec<Mark>)>) {
        let id = self.tab().id;
        if self.active_book().change(pages) {
            self.pane.picked = None;
            self.other.picked = None;
            self.share(id);
        }
    }

    /// The button was let go without having moved. If a highlight is there, it can be
    /// changed.
    pub(super) fn pick(&mut self, (x, y): (f64, f64)) {
        let tab = self.tab();
        let place = tab.view.as_ref().and_then(|view| view.point_at(x, y));
        self.pane.picked = place.and_then(|(page, point)| {
            let marks = self.book(tab)?.on_page(page);
            Some((page, rules::at(marks, point)?))
        });
    }

    /// The parts of a highlight on all the pages that it runs over. They can only be told
    /// where the text of those pages is there.
    fn whole(&self, page: usize, index: usize) -> Vec<(usize, usize)> {
        let tab = self.tab();
        let mut parts = vec![(page, index)];
        let Some(book) = self.book(tab) else {
            return parts;
        };
        for forward in [false, true] {
            let mut last = (page, index);
            loop {
                let next = if forward {
                    Some(last.0 + 1)
                } else {
                    last.0.checked_sub(1)
                };
                let reaches = |(page, index): (usize, usize), end: bool| {
                    let mark = book.on_page(page).get(index)?;
                    let (start, to_end) = tab.text(page)?.reaches(&mark.highlight.areas);
                    (if end { to_end } else { start }).then_some(mark.highlight.colour)
                };
                let (Some(next), Some(colour)) = (next, reaches(last, forward)) else {
                    break;
                };
                let mut others = 0..book.on_page(next).len();
                let other = others.find(|index| reaches((next, *index), !forward) == Some(colour));
                let Some(other) = other else { break };
                last = (next, other);
                parts.push(last);
            }
        }
        parts
    }

    /// Changes every part of a highlight: gives it another colour, or removes it.
    fn change_mark(&mut self, page: usize, index: usize, colour: Option<Rgb>) {
        let parts = self.whole(page, index);
        let tab = self.tab();
        let Some(book) = self.book(tab) else { return };
        let pages = parts.into_iter().map(|(page, index)| {
            let marks = book.on_page(page);
            let marks = match colour {
                Some(colour) => rules::recolour(marks, index, colour, tab.text(page)),
                None => {
                    let mut marks = marks.to_vec();
                    if index < marks.len() {
                        marks.remove(index);
                    }
                    marks
                }
            };
            (page, marks)
        });
        let pages = pages.collect();
        self.change_pages(pages);
    }

    pub(super) fn in_bar(&mut self, action: InBar) -> Task<Message> {
        match (self.pane.picked.take(), action) {
            (Some((page, index)), InBar::Colour(colour)) => {
                self.prefs.ink = colour;
                self.change_mark(page, index, Some(colour));
            }
            (Some((page, index)), InBar::Remove) => self.change_mark(page, index, None),
            (None, InBar::Colour(colour)) => self.highlight(colour),
            (_, InBar::Refer) => return self.make_reference(),
            (None, InBar::Remove) => {}
        }
        Task::none()
    }

    // What they need.

    /// Pages in view whose highlights are not known yet, and those beside them.
    pub(super) fn pages_without_marks(&self, tab: &Tab) -> (Vec<usize>, Vec<usize>) {
        let book = self.book(tab);
        tab.pages_that(|page| book.is_none_or(|book| !book.has_read(*page)))
    }

    /// What a highlight that is being made waits for.
    pub(super) fn wants_of_making(&self, tab: &Tab, pane: &Pane) -> Vec<Want> {
        let Some(making) = &pane.making else {
            return Vec::new();
        };
        let book = self.book(tab);
        let missing = making.missing().take(super::COPIED_AT_ONCE);
        let wants = missing.flat_map(|page| {
            let marks = book.is_none_or(|book| !book.has_read(page));
            let marks = marks.then_some(Want::Highlights(page));
            marks.into_iter().chain([Want::Text(page)])
        });
        wants.collect()
    }

    // Drawing.

    /// The highlights on the pages in view, and where they are in the window.
    pub(crate) fn inked_in_view(&self, tab: &Tab) -> Vec<(Place, Color)> {
        let (Some(view), Some(book)) = (&tab.view, self.book(tab)) else {
            return Vec::new();
        };
        let reading = self.prefs.look.reading;
        let marks = view.pages_in_view().flat_map(|page| {
            let marks = book.on_page(page).iter();
            marks.map(move |mark| (page, &mark.highlight))
        });
        let places = marks.flat_map(|(page, highlight)| {
            let colour = style::highlight(highlight.colour, reading);
            let places = highlight
                .areas
                .iter()
                .filter_map(move |a| view.place_of(page, a));
            places.map(move |place| (place, colour))
        });
        places.collect()
    }

    /// The same on a part of a strip, as in a preview.
    pub(super) fn inked_on(
        &self,
        tab: &Tab,
        strip: &Strip,
        from: f64,
        to: f64,
    ) -> Vec<(Place, Color)> {
        let Some(book) = self.book(tab) else {
            return Vec::new();
        };
        let reading = self.prefs.look.reading;
        let pages = strip.pages(from, to).into_iter();
        let marks = pages.flat_map(|page| {
            let marks = book.on_page(page).iter();
            marks.map(move |mark| (page, &mark.highlight))
        });
        let places = marks.flat_map(|(page, highlight)| {
            let colour = style::highlight(highlight.colour, reading);
            let places = highlight.areas.iter();
            let places = places.flat_map(move |area| strip.places_of(page, area, from, to));
            places.map(move |place| (place, colour))
        });
        places.collect()
    }

    /// The same on the small picture of a page that is this large, in physical pixels.
    pub(crate) fn inked_on_small(
        &self,
        view: &View,
        page: usize,
        (width, height): (f64, f64),
        turn: Turn,
    ) -> Vec<(Place, Color)> {
        let marks = self
            .book(self.tab())
            .map_or(&[][..], |book| book.on_page(page));
        let size = view.size(page);
        let reading = self.prefs.look.reading;
        let whole = turn.back_size((width, height));
        let part = |x: f32, y: f32| {
            let at = (
                f64::from(x / size.width) * whole.0,
                f64::from(y / size.height) * whole.1,
            );
            turn.point(at, whole)
        };
        let places = marks.iter().flat_map(|mark| {
            let colour = style::highlight(mark.highlight.colour, reading);
            mark.highlight.areas.iter().map(move |area| {
                let a = part(area.left, area.top);
                let b = part(area.right, area.bottom);
                let place = Place {
                    left: a.0.min(b.0),
                    top: a.1.min(b.1),
                    width: (a.0 - b.0).abs(),
                    height: (a.1 - b.1).abs(),
                };
                (place, colour)
            })
        });
        places.collect()
    }

    /// What the bar is for, if it is shown: the places it must not cover, and the highlight.
    fn bar_target(&self) -> Option<(Vec<Place>, Option<&Mark>)> {
        let tab = self.tab();
        if self.pane.drag.is_some_and(|(_, moved)| moved) {
            return None;
        }
        if let Some((page, index)) = self.pane.picked {
            let (view, mark) = (
                tab.view.as_ref()?,
                self.book(tab)?.on_page(page).get(index)?,
            );
            let areas = mark.highlight.areas.iter();
            let places = areas.filter_map(|area| view.place_of(page, area));
            return Some((places.collect(), Some(mark)));
        }
        let some = tab.selection.is_some_and(|selection| !selection.is_empty());
        (self.pane.offer && some).then(|| (tab.selection_in_view(), None))
    }

    /// Where the bar is in the window. Nothing if there is no room beside the text: then the
    /// key H is still there.
    pub(super) fn bar_bounds(&self) -> Option<Rectangle> {
        let (places, _) = self.bar_target()?;
        if places.is_empty() || self.choosing_now.is_some() {
            return None;
        }
        let corner = self.corner_of(self.active);
        let logical = |pixels: f64| pixels as f32 / self.scale_factor;
        let size = |width: f64, height: f64| Size::new(logical(width), logical(height));
        let window = self.pane.bounds;
        let room = Rectangle::new(corner, size(window.width.into(), window.height.into()));
        let covered: Vec<Rectangle> = places
            .iter()
            .filter_map(|p| {
                let at = corner + Vector::new(logical(p.left), logical(p.top));
                Rectangle::new(at, size(p.width, p.height)).intersection(&room)
            })
            .collect();
        if covered.is_empty() {
            return None;
        }
        let bar = highlight_bar::size(&self.style());
        let bounds = place(room, &covered, bar)?;
        (bounds.size() == bar).then_some(bounds)
    }

    /// The bar, over the previews.
    pub(super) fn bar(&self) -> Element<'_, Message> {
        let reading = self.prefs.look.reading;
        let target = self.bar_bounds().zip(self.bar_target());
        let Some((bounds, (_, mark))) = target else {
            return cards::none();
        };
        let style = self.style().on_paper(reading);
        let style = style.with_keys(self.keyboard_at() == Part::Colours);
        let chosen = mark.map_or(self.prefs.ink, |mark| mark.highlight.colour);
        highlight_bar::view(&style, reading, bounds.position(), chosen, mark.is_some())
    }

    // The list.

    pub(super) fn count_listed(&self) -> usize {
        self.rows().len()
    }

    /// What a click on a row does. Nothing for one that was not found again.
    pub(super) fn go_to_listed(&self, row: usize) -> Option<InList> {
        let (page, place) = self.rows().get(row).copied()?.ok()?;
        Some(InList::Go(page, place))
    }

    pub(super) fn recolour_row(&mut self, row: usize, colour: Rgb) {
        if let Some(Ok((page, place))) = self.rows().get(row).copied() {
            self.change_mark(page, place, Some(colour));
        }
    }

    /// Whether the list can be seen.
    fn lists_highlights(&self) -> bool {
        self.side_widths().1 > 0.0 && self.panel.kind == panel::Kind::Highlights
    }

    pub(super) fn rows_height(&self, style: &Style) -> f32 {
        let height = sidebar::list_height(style, self.sidebar_height());
        (height - highlight_list::head_height(style)).max(0.0)
    }

    /// The rows of the list: the highlights in the order of the paper, then the ones that
    /// were not found again.
    fn rows(&self) -> Vec<Result<(usize, usize), usize>> {
        let tab = self.tab();
        let Some(book) = self.book(tab) else {
            return Vec::new();
        };
        let found = book.list(tab.only).into_iter().map(Ok);
        let lost = book.lost().iter().enumerate();
        let lost = lost.filter(|(_, lost)| tab.only.is_none_or(|only| lost.colour == only));
        found.chain(lost.map(|(index, _)| Err(index))).collect()
    }

    /// The text of these pages is needed for the rows in view.
    pub(super) fn prepare_list(&self, beside: &mut Beside) {
        if !self.lists_highlights() {
            return;
        }
        let style = self.style();
        let rows = self.rows();
        let (offset, height) = (self.tab().list_offset, self.rows_height(&style));
        let Some(book) = self.book(self.tab()) else {
            return;
        };
        for index in highlight_list::in_view(&style, rows.len(), offset, height) {
            if let Ok((page, place)) = rows[index]
                && book.on_page(page)[place].words.is_none()
                && !beside.texts.contains(&page)
            {
                beside.texts.push(page);
            }
        }
    }

    /// Looks through the pages of the paper for the list, some at a time, after everything
    /// that is wanted for the view.
    pub(super) fn look_through(&mut self) -> Task<Message> {
        let tab = self.tab();
        let id = tab.id;
        let (Some(view), Load::Open) = (&tab.view, &tab.load) else {
            return Task::none();
        };
        let wanted = self.lists_highlights() || self.looks_for_lost(id);
        if !wanted || self.looking_through.contains(&id) {
            return Task::none();
        }
        let book = self.book(tab);
        let missing = |page: &usize| book.is_none_or(|book| !book.has_read(*page));
        let pages: Vec<usize> = (0..view.pages())
            .filter(missing)
            .take(PAGES_AT_ONCE)
            .collect();
        let Some(thread) = self.thread.as_ref().filter(|_| !pages.is_empty()) else {
            return Task::none();
        };
        let (read, receiver) = PagesRead::new();
        for page in &pages {
            let (page, read) = (*page, Arc::clone(&read));
            thread.highlights(
                id,
                page,
                Box::new(move |found| read.add(page, found.unwrap_or_default())),
            );
        }
        drop(read);
        self.looking_through.push(id);
        Task::perform(receiver, move |found| {
            Message::LookedThrough(
                id,
                pages.clone(),
                Arc::new(Mutex::new(found.unwrap_or_default())),
            )
        })
    }

    pub(super) fn looked_through(
        &mut self,
        id: DocumentId,
        asked: &[usize],
        found: PagesOfHighlights,
    ) {
        self.looking_through.retain(|other| *other != id);
        let is_open = self.of(id).any(|tab| tab.load == Load::Open);
        let Some(book) = self.books.get_mut(&id) else {
            return;
        };
        for (page, found) in found {
            book.read(page, found);
        }
        if is_open {
            // Those that gave no answer must not be asked for again and again.
            for page in asked {
                book.read(*page, Vec::new());
            }
        }
    }

    pub(super) fn in_list(&mut self, action: InList) {
        match action {
            InList::Go(page, index) => {
                let marks = self
                    .book(self.tab())
                    .map_or(&[][..], |book| book.on_page(page));
                let area = marks
                    .get(index)
                    .and_then(|mark| mark.highlight.areas.first());
                if let Some(area) = area.copied() {
                    self.show_area(page, area);
                }
            }
            InList::Remove(page, index) => self.change_mark(page, index, None),
            InList::Forget(row) => {
                if let Some(Err(index)) = self.rows().get(row).copied() {
                    let id = self.tab().id;
                    let book = self.active_book();
                    let mut lost = book.lost().to_vec();
                    lost.remove(index);
                    book.set_lost(lost);
                    self.share(id);
                }
            }
            InList::Only(colour) => {
                let tab = self.tab_mut();
                (tab.only, tab.list_offset) = (colour, 0.0);
            }
        }
    }

    /// Goes to a highlight, in a way that can be undone by going back.
    fn show_area(&mut self, page: usize, area: Rect) {
        let Some(view) = &self.tab().view else { return };
        let height = f64::from(view.window().height);
        self.jump(|view| view.go_to_area(page, &area, height * 0.3));
    }

    pub(super) fn scroll_list(&self) -> Task<Message> {
        let y = self.tab().list_offset;
        operation::scroll_to(highlight_list::ID, AbsoluteOffset { x: 0.0, y })
    }

    /// The content of the panel, and how many highlights there are.
    pub(super) fn highlight_list<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let tab = self.tab();
        let rows = self.rows();
        let book = self.book(tab);
        let pages = tab.view.as_ref().map_or(0, View::pages);
        let is_reading = !(0..pages).all(|page| book.is_some_and(|book| book.has_read(page)));
        let height = self.rows_height(style);
        let reading = self.prefs.look.reading;
        let row = |index: usize| match (rows[index], book) {
            (Ok((page, place)), Some(book)) => {
                let mark = &book.on_page(page)[place];
                Row {
                    colour: mark.highlight.colour,
                    words: mark.words.as_ref().map(|words| words.text.clone()),
                    page,
                    place: Some((page, place)),
                }
            }
            (Err(lost), Some(book)) => {
                let lost = &book.lost()[lost];
                let words = lost.words.as_ref().map(|words| words.text.clone());
                Row {
                    colour: lost.colour,
                    words: Some(words.unwrap_or_default()),
                    page: lost.page,
                    place: None,
                }
            }
            _ => unreachable!("rows are made from the book"),
        };
        let (offset, count) = (tab.list_offset, rows.len());
        highlight_list::view(
            style,
            reading,
            count,
            tab.only,
            offset,
            height,
            is_reading,
            self.has_text(),
            self.row_at(Part::Panel),
            row,
        )
    }

    /// How many there are, as far as they are known.
    pub(super) fn count_highlights(&self) -> usize {
        self.book(self.tab())
            .map_or(0, |book| book.list(None).len() + book.lost().len())
    }

    /// Highlights a few words for the measurement, each time in another colour.
    pub(super) fn highlight_words(&mut self, page: usize, (place, of): (usize, usize)) {
        let selection = self.tab().text(page).and_then(|layer| {
            let middle = |char: usize| {
                let area = layer.areas(char..char + 1).into_iter().next()?;
                Some(Point {
                    x: (area.left + area.right) / 2.0,
                    y: (area.top + area.bottom) / 2.0,
                })
            };
            // Not a space, which has no area.
            let has_area = |char: &usize| middle(*char).is_some();
            let first = (layer.len() * place / of.max(1)..layer.len()).find(has_area)?;
            let mut selection = Selection::start(layer, page, middle(first)?, Unit::Word)?;
            if let Some(last) = middle(first + 12) {
                selection.extend(layer, page, last);
            }
            Some(selection)
        });
        self.tab_mut().selection = selection;
        self.highlight(INKS[place % INKS.len()].on_white);
    }

    /// Where the bar would be, for the point of a window. For tests.
    #[cfg(test)]
    pub(super) fn bar_at(&self) -> Option<iced::Point> {
        self.bar_bounds().map(|bounds| bounds.position())
    }
}

#[cfg(test)]
mod tests;
