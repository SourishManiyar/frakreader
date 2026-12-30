//! What the viewer does with menus, and while a line, a result or an entry is being chosen to put
//! something right.

use std::sync::Arc;

use frakreader_analysis::choose::{Choice, at_point};
use frakreader_analysis::correct::{Refused, anchor, check_end, is_same_place, reference_at};
use frakreader_analysis::highlights::{Mark, arrange};
use frakreader_analysis::{
    SHOWN, TextLayer, column_of, line_near, lines_of, usages, where_it_ends,
};
use frakreader_model::{
    Aim, Anchor, Change, Correction, Highlight, Index, Place, Quote, Rect, Rgb, ThingKind, Was,
};
use frakreader_render::Fit;
use iced::keyboard::{self, key::Named};
use iced::widget::operation;
use iced::{Element, Point, Rectangle, Size, Task};

use super::{Message, PagesRead, Viewer};
use crate::choosing::{self, Asked, Choosing, FIELD, InChoice};
use crate::menu::{Act, InMenu, Menu, Of};
use crate::needs::{self, On, Row};
use crate::page::{Choose, Origin};
use crate::panel::Kind;
use crate::preview::rules::WholeLink;
use crate::style::Style;
use crate::tab::Tab;

/// A proof that the user shows is looked through for its end on so many pages at most.
const LONGEST: usize = 12;

/// What can be put right in a row.
pub fn acts_of_row(found: &needs::Found, row: Row) -> Vec<Act> {
    let of_mention = [Act::RowLeadsElsewhere(row), Act::RowNoReference(row)];
    let mut acts = match row {
        Row::Need { doubtful: true, .. } => vec![Act::IsRight(row), Act::NotNeeded(row)],
        Row::Need { .. } => vec![Act::NotNeeded(row)],
        Row::Sentence { .. } => return of_mention.to_vec(),
        _ => Vec::new(),
    };
    // If there are several, each has a row of its own.
    if found
        .need_in(&row)
        .is_some_and(|need| need.mentions.len() == 1)
    {
        acts.push(of_mention[0]);
    }
    acts
}

/// The number of the mention that a row is about, if it is one.
fn mention_of_row(found: &needs::Found, row: &Row) -> Option<usize> {
    match (row, found.need_in(row)) {
        (Row::Sentence { mention, .. }, _) => Some(*mention),
        (_, Some(need)) => need.mentions.first().copied(),
        _ => None,
    }
}

fn acts_of_proof(proof: usize) -> [Act; 3] {
    [
        Act::ProofEnds(proof),
        Act::Proves(proof),
        Act::NoProof(proof),
    ]
}

/// The reference that a correction is about.
struct Reference {
    places: Vec<Place>,
    was: Was,
    quote: Option<Quote>,
    words: String,
    part: String,
    is_paper: bool,
}

impl Tab {
    pub(super) fn found_needs(&self) -> Option<&needs::Found> {
        self.needs.as_ref()?.found.as_ref()
    }

    /// An area of a page with the column that it is in, as far as the page was read.
    fn place(&self, page: usize, area: Rect) -> Place {
        let size = self.view.as_ref().and_then(|view| view.known_size(page));
        let layout = self.text(page).zip(size);
        let layout = layout.map(|(text, size)| frakreader_analysis::Layout::new(text, size));
        let column = layout.map_or(0, |layout| column_of(&layout, &area));
        Place { page, column, area }
    }

    /// The words at these places, with those around them, as far as the page was read.
    fn quote(&self, places: &[Place]) -> Option<Quote> {
        let layer = self.text(places.first()?.page)?;
        let page = places[0].page;
        let areas = places.iter().filter(|place| place.page == page);
        let mut marks = [Mark::from(Highlight {
            areas: areas.map(|place| place.area).collect(),
            colour: Rgb([0; 3]),
            note: String::new(),
        })];
        arrange(&mut marks, layer);
        let [mark] = marks;
        mark.words
            .filter(|words| !words.text.is_empty())
            .map(|words| Quote {
                before: words.before,
                words: words.text,
                after: words.after,
            })
    }

    /// What stands at these places, to be corrected. If the user has corrected it before, it is the same
    /// thing once more.
    fn reference(
        &self,
        known: &[Correction],
        base: &Index,
        places: Vec<Place>,
        otherwise: Was,
    ) -> Option<Reference> {
        let index = self.ready_index()?;
        let now = reference_at(index, &places);
        let is_paper = now.is_some_and(|now| matches!(now.aim, Some(Aim::Entry(_))));
        let part = now.map_or_else(String::new, |now| now.part.clone());
        let before = known.iter().rev().find_map(|own| match &own.change {
            Change::Reference {
                places: own,
                was,
                quote,
                ..
            } if is_same_place(own, &places) => Some((own, was, quote)),
            _ => None,
        });
        if let Some((places, was, quote)) = before {
            let words = match (quote, was) {
                (Some(quote), _) => quote.words.clone(),
                (None, Was::Reference(text)) => text.clone(),
                _ => String::new(),
            };
            return Some(Reference {
                places: places.clone(),
                was: was.clone(),
                quote: quote.clone(),
                words,
                part,
                is_paper,
            });
        }
        let known = reference_at(base, &places);
        let known =
            known.filter(|known| otherwise != Was::Words || is_same_place(&known.places, &places));
        Some(match known {
            Some(known) => Reference {
                places: known.places.clone(),
                was: Was::Reference(known.text.clone()),
                quote: None,
                words: known.text.clone(),
                part,
                is_paper,
            },
            None => {
                let quote = self.quote(&places);
                Reference {
                    words: quote
                        .as_ref()
                        .map_or_else(String::new, |own| own.words.clone()),
                    places,
                    was: otherwise,
                    quote,
                    part,
                    is_paper,
                }
            }
        })
    }

    /// The places of all parts of a link.
    fn places_of(&self, link: &WholeLink) -> Vec<Place> {
        let index = self.ready_index();
        if matches!(link.origin, Origin::Index | Origin::ByHand)
            && let Some(mention) = self.mention_of(link).and_then(|m| index?.mentions.get(m))
        {
            return mention.places.clone();
        }
        let parts = link.parts().filter_map(|part| self.link(part));
        parts
            .map(|part| self.place(link.page, part.bounds))
            .collect()
    }
}

impl Viewer {
    // Menus.

    /// Where the menu of something goes: the upper right corner, below its button.
    fn menu_at(&self, of: Of) -> Point {
        let style = self.style();
        let list = self.corner_of_list(&style);
        let right = self.window_width - 12.0;
        let tab = self.tab();
        let found = tab.ready_index().zip(tab.found_needs());
        let head = found.map_or(0.0, |(index, found)| {
            needs::head_height(&style, index, found)
        });
        match of {
            Of::Entry(_) | Of::AllOfEntry(_) | Of::Outline => self.menu_in_outline(of),
            Of::Result => Point::new(right, list + needs::title_height(&style)),
            Of::Proof(proof) => {
                let proofs = found.map(|(index, found)| needs::proofs_of(index, found));
                let line = proofs.and_then(|all| all.iter().position(|own| *own == proof));
                let below = needs::proof_line_end(&style, line.unwrap_or(0));
                Point::new(right, list + below)
            }
            Of::Row(row) | Of::All(row) => {
                let width = self.side_widths().1;
                let tops = found.map_or_else(Vec::new, |(index, found)| {
                    needs::tops(&style, index, &found.rows, width)
                });
                let end = tops.get(row + 1).copied().unwrap_or(0.0);
                let offset = tab.needs.as_ref().map_or(0.0, |asked| asked.offset);
                Point::new(right, list + head + end - offset)
            }
            Of::Box(_) | Of::Arrow(_) => self.menu_in_graph(of).unwrap_or(Point::new(right, list)),
            Of::Reference => {
                let card = self.popup_card(self.active);
                let bounds = card.map_or(Rectangle::default(), |card| card.bounds);
                let below = crate::preview::Frame::new(&style, 1.0, false).header;
                Point::new(bounds.x + bounds.width - 8.0, bounds.y + below)
            }
        }
    }

    /// How far the list in the panel is below the upper edge of the window.
    fn corner_of_list(&self, style: &Style) -> f32 {
        self.pages_area(self.window_height).y + crate::sidebar::head_height(style)
    }

    pub(super) fn acts(&self, of: Of) -> Vec<Act> {
        if matches!(of, Of::Entry(_) | Of::AllOfEntry(_) | Of::Outline) {
            return self.acts_of_outline(of);
        }
        let tab = self.tab();
        let Some(index) = tab.ready_index() else {
            return Vec::new();
        };
        if of == Of::Reference {
            let is_reference = |link: &WholeLink| link.origin != Origin::Own;
            let shown = tab.popup.as_ref().map(|popup| popup.link);
            return match shown.filter(is_reference) {
                Some(_) => vec![Act::LeadsElsewhere, Act::NoReference],
                None => Vec::new(),
            };
        }
        let Some(found) = tab.found_needs() else {
            return Vec::new();
        };
        let row_of = |row: usize| found.rows.get(row).copied().unwrap_or(Row::Add);
        // Everything about a result.
        let result = |mut all: Vec<Act>, of: usize| {
            all.push(Act::Add);
            match needs::proofs_of_result(index, found, of).as_slice() {
                [] => all.push(Act::ProofIs),
                // With several it is not clear which one is meant.
                [first, ..] => {
                    all.extend(acts_of_proof(*first));
                    all.push(Act::AnotherProof);
                }
            }
            all.push(Act::StatementEnds);
            all
        };
        let proofs = needs::proofs_of(index, found);
        match of {
            Of::Result if proofs.is_empty() => vec![Act::StatementEnds],
            Of::Result => vec![Act::StatementEnds, Act::AnotherProof],
            Of::Proof(proof) => acts_of_proof(proof).to_vec(),
            Of::Row(row) => acts_of_row(found, row_of(row)),
            Of::All(row) => result(acts_of_row(found, row_of(row)), found.top),
            Of::Arrow(arrow) => {
                let row = tab.drawn().and_then(|drawn| drawn.row(arrow));
                row.map_or_else(Vec::new, |row| acts_of_row(found, row))
            }
            Of::Box(at) => {
                let Some(drawn) = tab.drawn() else {
                    return Vec::new();
                };
                let row = drawn.only_arrow_to(at).and_then(|arrow| drawn.row(arrow));
                let acts = row.map_or_else(Vec::new, |row| acts_of_row(found, row));
                match drawn.result(at) {
                    Some(of) => result(acts, of),
                    None => acts,
                }
            }
            Of::Reference | Of::Entry(_) | Of::AllOfEntry(_) | Of::Outline => Vec::new(),
        }
    }

    pub(super) fn in_menu(&mut self, action: InMenu) -> Task<Message> {
        let menu = self.menu.take();
        match action {
            InMenu::Close => {}
            InMenu::Open(of) => {
                let items = self.acts(of);
                let at = self.menu_at(of);
                self.pane.hover.dismiss();
                // With a key the first one is ready to be taken.
                let about = match of {
                    Of::Box(at) => self.tab().drawn().and_then(|drawn| drawn.result(at)),
                    _ => None,
                };
                let is_new = menu.is_none_or(|menu| menu.items != items || menu.about != about);
                let greyed = self.greyed(&items);
                self.menu = (is_new && !items.is_empty()).then_some(Menu {
                    at,
                    items,
                    greyed,
                    about,
                    cursor: None,
                });
                if matches!(of, Of::All(_) | Of::AllOfEntry(_))
                    && let Some(menu) = &mut self.menu
                {
                    menu.step(true);
                }
            }
            InMenu::Choose(act) => {
                return self.act_on(act, menu.and_then(|menu| menu.about));
            }
        }
        Task::none()
    }

    /// The key that opens a menu: that of the row where the keyboard is, or else that of the box.
    pub(super) fn open_menu_by_key(&mut self) -> Task<Message> {
        let row = self.tab().needs.as_ref().and_then(|asked| asked.cursor);
        let row = row.filter(|_| self.is_in_needs() && !self.shows_graph());
        let of = match row {
            _ if let Some(of) = self.graph_menu() => of,
            _ if let Some(item) = self.entry_with_keys() => Of::AllOfEntry(item),
            _ if self.draft_has_keys() => Of::Outline,
            Some(row) => Of::All(row),
            None if !self.acts(Of::Reference).is_empty() => Of::Reference,
            None => return Task::none(),
        };
        let task = self.in_menu(InMenu::Open(of));
        if let Some(menu) = &mut self.menu {
            menu.cursor = None;
            menu.step(true);
        }
        task
    }

    pub(super) fn menu_key(&mut self, key: &keyboard::Key) -> Task<Message> {
        let Some(menu) = &mut self.menu else {
            return Task::none();
        };
        match key.as_ref() {
            keyboard::Key::Named(Named::ArrowDown) => menu.step(true),
            keyboard::Key::Named(Named::ArrowUp) => menu.step(false),
            keyboard::Key::Named(Named::Enter) => {
                let item = menu.cursor.and_then(|at| menu.items.get(at)).copied();
                if let Some(item) = item {
                    return self.in_menu(InMenu::Choose(item));
                }
            }
            _ => {}
        }
        Task::none()
    }

    // Putting right.

    fn need_of_row(&self, row: &Row, needed: bool) -> Option<Change> {
        let tab = self.tab();
        let (index, found) = (tab.ready_index()?, tab.found_needs()?);
        let Row::Need { of, .. } = row else {
            return None;
        };
        let (aim, part) = match &found.need_in(row)?.on {
            On::Result(thing) | On::Other(thing) => (Aim::Thing(*thing), String::new()),
            On::Paper(entry, part) => (Aim::Entry(*entry), part.clone()),
        };
        Some(Change::Need {
            of: anchor(index, &Aim::Thing(*of))?,
            on: anchor(index, &aim)?,
            part: Some(part),
            needed,
        })
    }

    /// Without `about` it is about the result at the top.
    pub(super) fn act_on(&mut self, act: Act, about: Option<usize>) -> Task<Message> {
        if act.is_of_outline() {
            return self.act_on_outline(act);
        }
        let tab = self.tab();
        let Some(index) = tab.ready_index() else {
            return Task::none();
        };
        let top = about.or(tab.found_needs().map(|found| found.top));
        let proof = |number: usize| index.proofs.get(number);
        match (act, top) {
            (Act::NotNeeded(row), _) => {
                if let Some(change) = self.need_of_row(&row, false) {
                    self.put_right(change, None);
                }
            }
            (Act::IsRight(row), _) => {
                if let Some(change) = self.need_of_row(&row, true) {
                    self.put_right(change, None);
                }
            }
            (Act::NoProof(number), _) => {
                if let Some(at) = proof(number).map(|proof| proof.start) {
                    self.put_right(Change::Proof { at, of: Vec::new() }, None);
                }
            }
            (Act::ProofEnds(number), _) => {
                let end = proof(number).map(|proof| proof.end);
                return self.choose(Asked::ProofEnd(number), end, end, None);
            }
            (Act::Proves(number), Some(top)) => {
                let at = proof(number).map(|proof| proof.start);
                let asked = Asked::Owner {
                    proof: number,
                    not: top,
                };
                return self.choose(asked, None, at, None);
            }
            (Act::StatementEnds, Some(top)) => {
                let own = index
                    .things
                    .get(top)
                    .map(|own| (own.start, own.end))
                    .unzip();
                return self.choose(Asked::StatementEnd(top), own.1, own.0, None);
            }
            (Act::ProofIs | Act::AnotherProof, Some(top)) => return self.show_proof(top, None),
            (Act::Add, Some(top)) => {
                let at = index.things.get(top).map(|own| own.start);
                return self.choose(Asked::Need(top), None, at, None);
            }
            (Act::LeadsElsewhere | Act::NoReference, _) => {
                return self.correct_box(act == Act::LeadsElsewhere);
            }
            (Act::RowLeadsElsewhere(row) | Act::RowNoReference(row), _) => {
                let mention = tab
                    .found_needs()
                    .and_then(|found| mention_of_row(found, &row));
                let places = mention.and_then(|number| index.mentions.get(number));
                let places = places.map(|mention| mention.places.clone());
                let elsewhere = matches!(act, Act::RowLeadsElsewhere(_));
                return places
                    .map_or_else(Task::none, |places| self.correct_places(places, elsewhere));
            }
            _ => {}
        }
        Task::none()
    }

    /// Asks where the proof of a result begins. One whose owner is not known is most likely the one.
    fn show_proof(&mut self, of: usize, instead: Option<i64>) -> Task<Message> {
        let Some(index) = self.tab().ready_index() else {
            return Task::none();
        };
        let Some(thing) = index.things.get(of) else {
            return Task::none();
        };
        let free = index.proofs.iter();
        let free = free.filter(|proof| proof.of.is_empty() || proof.confidence < SHOWN);
        let mut free = free.map(|proof| proof.start);
        let suggested = free.find(|start| thing.start.is_before(start));
        let show = suggested.unwrap_or(thing.end);
        self.choose(Asked::ProofStart(of), suggested, Some(show), instead)
    }

    fn known_corrections(&self) -> &[Correction] {
        let book = self.books.get(&self.tab().id);
        book.map_or(&[][..], |book| book.corrections())
    }

    /// The box shows something that is not meant, or was opened from words that refer to nothing.
    fn correct_box(&mut self, elsewhere: bool) -> Task<Message> {
        let tab = self.tab();
        let link = tab.popup.as_ref().map(|popup| popup.link);
        match link.map(|link| tab.places_of(&link)) {
            Some(places) => self.correct_places(places, elsewhere),
            None => Task::none(),
        }
    }

    /// The same for the reference at these places.
    fn correct_places(&mut self, places: Vec<Place>, elsewhere: bool) -> Task<Message> {
        let tab = self.tab();
        let base = self.indexes.get(&tab.id).map(|kept| &kept.base);
        let reference = base.and_then(|base| {
            let otherwise = Was::Reference(String::new());
            tab.reference(self.known_corrections(), base, places, otherwise)
        });
        reference.map_or_else(Task::none, |own| self.correct_reference(own, elsewhere))
    }

    fn correct_reference(&mut self, own: Reference, elsewhere: bool) -> Task<Message> {
        if elsewhere {
            let asked = Asked::Target {
                places: own.places,
                was: own.was,
                quote: own.quote,
                words: own.words,
                part: own.part,
                is_paper: own.is_paper,
            };
            return self.choose(asked, None, None, None);
        }
        let change = Change::Reference {
            places: own.places,
            was: own.was,
            to: None,
            part: String::new(),
            quote: own.quote,
        };
        self.put_right(change, None);
        Task::none()
    }

    /// The selected words refer to something.
    pub(super) fn make_reference(&mut self) -> Task<Message> {
        self.pane.offer = false;
        let tab = self.tab();
        let Some(selection) = tab.selection.filter(|selection| !selection.is_empty()) else {
            return Task::none();
        };
        let mut places = Vec::new();
        for page in selection.pages() {
            let Some(layer) = tab.text(page) else {
                return Task::none();
            };
            let areas = layer.areas(selection.on_page(page)).into_iter();
            places.extend(areas.map(|area| tab.place(page, area)));
        }
        let base = self.indexes.get(&tab.id).map(|kept| &kept.base);
        let own = base
            .filter(|_| !places.is_empty())
            .and_then(|base| tab.reference(self.known_corrections(), base, places, Was::Words));
        let Some(own) = own else {
            self.notice = Some("The paper is still being read. Try again in a moment.".into());
            return Task::none();
        };
        self.tab_mut().selection = None;
        self.correct_reference(own, true)
    }

    // Choosing.

    /// Asks for something, and shows this place meanwhile.
    fn choose(
        &mut self,
        asked: Asked,
        suggested: Option<Place>,
        show: Option<Place>,
        instead: Option<i64>,
    ) -> Task<Message> {
        self.stop_moving();
        self.pane.hover.dismiss();
        self.said = None;
        // From the first line to the last one it is the same choice.
        let before = self.choosing_now.take().and_then(|before| before.back);
        let tab = self.tab();
        let back = before.or_else(|| tab.view.as_ref().map(super::View::spot));
        let mut choosing = Choosing::new(tab.id, asked, back);
        (choosing.suggested, choosing.instead) = (suggested, instead);
        if let Some(index) = tab.ready_index() {
            choosing.look(index);
        }
        let is_line = choosing.is_line();
        // A statement that ends too early or too late ends not far below its beginning. Of a proof that
        // is only known for its end.
        let begins = matches!(
            choosing.asked,
            Asked::StatementEnd(_) | Asked::ProofLast { .. }
        );
        self.choosing_now = Some(choosing);
        if is_line && let Some(view) = &mut self.tab_mut().view {
            // The whole page, so that the right line is most often in view at once. The view comes back
            // afterwards.
            let mut whole = view.clone();
            whole.set_fit(Fit::Page);
            if whole.scale() < view.scale() {
                *view = whole;
            }
        }
        if let Some(place) = show {
            self.show_place(&place, if begins { 0.1 } else { 0.5 });
        }
        if is_line {
            Task::none()
        } else {
            operation::focus(FIELD)
        }
    }

    /// Brings a line into view, unless it can be seen, with this part of the height above it. If what
    /// follows matters it has to be so far up. It is no jump that one can go back from.
    fn show_place(&mut self, place: &Place, above: f64) {
        let Some(view) = &mut self.tab_mut().view else {
            return;
        };
        let height = f64::from(view.window().height);
        let seen = view.place_of(place.page, &place.area);
        // The card covers the lower part.
        let most = if above < 0.5 { 0.3 } else { 0.75 };
        let is_seen = seen.is_some_and(|at| at.top > 0.0 && at.top + at.height < most * height);
        if !is_seen {
            view.go_to_area(place.page, &place.area, above * height);
        }
    }

    /// Whether something else is on the screen than what the choice is about.
    pub(super) fn is_choice_over(&self) -> bool {
        let choosing = self.choosing_now.as_ref();
        choosing.is_some_and(|choosing| choosing.document != self.tab().id)
    }

    /// The view goes back to where the reader was.
    fn end_choice(&mut self) -> Option<Choosing> {
        let choosing = self.choosing_now.take()?;
        if choosing.document == self.tab().id {
            self.stop_moving();
            if let (Some(spot), Some(view)) = (choosing.back, &mut self.tab_mut().view) {
                view.go_to_spot(spot);
            }
        }
        Some(choosing)
    }

    /// Leaves everything as it was. Returns whether anything was being chosen.
    pub(super) fn leave_choice(&mut self) -> bool {
        self.end_choice().is_some()
    }

    /// The line under a point of the window.
    fn line_at(&self, (x, y): (f64, f64)) -> Option<Place> {
        let tab = self.tab();
        let (page, point) = tab.view.as_ref()?.point_at(x, y)?;
        line_near(tab.layouts.get(&page)?, page, point)
    }

    /// Lays out the pages in view, so that their lines are known.
    pub(super) fn prepare_choice(&mut self) {
        let is_line = |choosing: &Choosing| choosing.is_line();
        if !self.choosing_now.as_ref().is_some_and(is_line) {
            return;
        }
        let tab = self.tab_mut();
        let (seen, _) = tab.pages_that(|_| true);
        for page in seen {
            if !tab.layouts.contains_key(&page) {
                tab.lay_out(page);
            }
        }
    }

    /// The line under the cursor, and the one that is suggested, where they are in the window.
    pub(crate) fn marked_lines(&self) -> [Option<frakreader_render::Place>; 2] {
        let choosing = self.choosing_now.as_ref().filter(|own| own.is_line());
        let Some(choosing) = choosing else {
            return [None; 2];
        };
        let view = self.tab().view.as_ref();
        let place =
            |line: Option<Place>| line.and_then(|line| view?.place_of(line.page, &line.area));
        let under = choosing.over.and_then(|over| self.line_at(over));
        let under = choosing.marked.or(under);
        [place(under), place(choosing.suggested)]
    }

    /// How the pages of the active side take clicks now.
    pub(crate) fn chooses(&self) -> Option<Choose> {
        let choosing = self.choosing_now.as_ref()?;
        Some(if choosing.is_line() {
            Choose::Line
        } else {
            Choose::Thing
        })
    }

    pub(super) fn in_choice(&mut self, action: InChoice) -> Task<Message> {
        let Some(choosing) = &mut self.choosing_now else {
            return Task::none();
        };
        match action {
            InChoice::Over(at) => {
                // The mouse takes over once it has moved.
                if choosing.over != Some(at) {
                    choosing.marked = None;
                }
                choosing.over = Some(at);
            }
            InChoice::Cancel => {
                self.leave_choice();
            }
            InChoice::Typed(typed) => {
                choosing.typed = typed;
                choosing.refused = None;
                self.look_for_choice();
            }
            InChoice::Click(at) if choosing.is_line() => {
                if let Some(line) = self.line_at(at) {
                    return self.take_line(line);
                }
            }
            InChoice::Click((x, y)) => {
                let wanted = choosing.asked.wanted();
                let tab = self.tab();
                let point = tab.view.as_ref().and_then(|view| view.point_at(x, y));
                let aim = point.and_then(|(page, point)| {
                    at_point(tab.ready_index()?, wanted?, page, point.x, point.y)
                });
                match aim {
                    Some(aim) => {
                        let part = String::new();
                        return self.take(Choice { aim, part });
                    }
                    None => self.refuse("Nothing that can be chosen stands there.".into()),
                }
                return operation::focus(FIELD);
            }
            InChoice::Pick(number) => {
                if let Some(choice) = choosing.found.get(number).cloned() {
                    return self.take(choice);
                }
            }
            InChoice::Enter if choosing.is_line() => {
                if let Some(line) = choosing.marked.or(choosing.suggested) {
                    return self.take_line(line);
                }
            }
            InChoice::Enter => {
                if let Some(choice) = choosing.found.get(choosing.cursor).cloned() {
                    return self.take(choice);
                }
            }
            InChoice::Suggested(document, first, end) => {
                let waits = matches!(&choosing.asked, Asked::ProofLast { at, .. } if *at == first);
                if choosing.document == document && waits && choosing.suggested.is_none() {
                    choosing.suggested = end;
                    if let Some(end) = end {
                        self.show_place(&end, 0.5);
                    }
                }
            }
        }
        Task::none()
    }

    fn look_for_choice(&mut self) {
        let index = self.indexes.get(&self.tab().id);
        let index = index.map(|kept| Arc::clone(&kept.corrected.index));
        if let (Some(choosing), Some(index)) = (&mut self.choosing_now, index) {
            choosing.look(&index);
        }
    }

    pub(super) fn choice_key(&mut self, key: &keyboard::Key, alt: bool) -> Task<Message> {
        let Some(choosing) = &mut self.choosing_now else {
            return Task::none();
        };
        let keyboard::Key::Named(named) = key.as_ref() else {
            return Task::none();
        };
        match named {
            Named::Enter => return self.in_choice(InChoice::Enter),
            Named::ArrowUp | Named::ArrowDown if !choosing.is_line() => {
                choosing.step(named == Named::ArrowDown);
            }
            Named::ArrowUp | Named::ArrowDown => self.mark_line(named == Named::ArrowDown),
            Named::ArrowLeft if alt => self.retrace(Tab::back),
            Named::ArrowRight if alt => self.retrace(Tab::forward),
            // The page still moves.
            Named::F9 => {}
            _ => self.plain_key(key, false),
        }
        Task::none()
    }

    /// The keyboard goes to the next line, or to the one before it: from the one that it is at, or
    /// that is suggested, or else to the first one in view.
    fn mark_line(&mut self, down: bool) {
        let Some(choosing) = &self.choosing_now else {
            return;
        };
        let now = choosing.marked.or(choosing.suggested);
        let tab = self.tab();
        let Some(view) = &tab.view else { return };
        let lines = |page: usize| tab.layouts.get(&page).map(|layout| lines_of(layout, page));
        let is_seen = |line: &Place| {
            let at = view.place_of(line.page, &line.area);
            at.is_some_and(|at| at.top >= 0.0)
        };
        let next = match now.filter(is_seen) {
            None => {
                let pages = view.pages_in_view();
                pages.filter_map(lines).flatten().find(is_seen)
            }
            Some(now) => {
                let own = lines(now.page).unwrap_or_default();
                let distance = |line: &Place| (line.area.top - now.area.top).abs();
                let same = own.iter().enumerate();
                let same = same.filter(|(_, line)| line.column == now.column);
                let at = same.min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)));
                let at = at.map_or(0, |(at, _)| at);
                if down {
                    let next = own.get(at + 1).copied();
                    next.or_else(|| lines(now.page + 1)?.first().copied())
                } else {
                    let before = at.checked_sub(1).and_then(|at| own.get(at).copied());
                    before.or_else(|| lines(now.page.checked_sub(1)?)?.last().copied())
                }
            }
        };
        let Some(next) = next else {
            // The next page is not in view yet, so its lines are not known.
            let named = if down {
                Named::ArrowDown
            } else {
                Named::ArrowUp
            };
            return self.plain_key(&keyboard::Key::Named(named), false);
        };
        if let Some(choosing) = &mut self.choosing_now {
            (choosing.marked, choosing.refused) = (Some(next), None);
        }
        self.show_place(&next, 0.5);
    }

    fn refuse(&mut self, why: String) {
        if let Some(choosing) = &mut self.choosing_now {
            choosing.refused = Some(why);
        }
    }

    /// A line was chosen.
    fn take_line(&mut self, line: Place) -> Task<Message> {
        let Some(asked) = self.choosing_now.as_ref().map(|own| own.asked.clone()) else {
            return Task::none();
        };
        let Some(index) = self.tab().ready_index() else {
            return Task::none();
        };
        let begins_at = |at: &Place| {
            let mut proofs = index.proofs.iter();
            proofs.position(|proof| {
                let start = &proof.start;
                (start.page, start.column) == (at.page, at.column)
                    && (start.area.top - at.area.top).abs() < 4.0
            })
        };
        let refused = match &asked {
            Asked::ProofEnd(proof) => index
                .proofs
                .get(*proof)
                .and_then(|own| check_end(index, &own.start, &line, Some(*proof))),
            Asked::StatementEnd(of) => index
                .things
                .get(*of)
                .and_then(|own| check_end(index, &own.start, &line, None)),
            Asked::ProofLast { at, .. } => check_end(index, at, &line, begins_at(at)),
            _ => None,
        };
        if let Some(refused) = refused {
            let why = match refused {
                Refused::Before => "That line is above the beginning.".to_owned(),
                Refused::InProof(other) => {
                    let of = index.proofs[other].of.first();
                    let of =
                        of.map_or_else(String::new, |of| usages::name(index, &Aim::Thing(*of)));
                    format!("That line is in the proof of {of}, which begins later.")
                }
            };
            self.refuse(why);
            return Task::none();
        }
        let change = match asked {
            Asked::ProofEnd(proof) => index.proofs.get(proof).map(|own| Change::ProofEnd {
                at: own.start,
                end: line,
            }),
            Asked::StatementEnd(of) => {
                anchor(index, &Aim::Thing(of)).map(|of| Change::StatementEnd { of, end: line })
            }
            Asked::ProofStart(of) => {
                // The heading that is known is the same place, whatever part of the line it is.
                let at = begins_at(&line).map_or(line, |proof| index.proofs[proof].start);
                let instead = self.choosing_now.as_ref().and_then(|own| own.instead);
                let task = self.choose(Asked::ProofLast { of, at }, None, Some(at), instead);
                return Task::batch([task, self.suggest_end(at)]);
            }
            Asked::ProofLast { of, at } => {
                let mut all = vec![of];
                // What the user has said about this proof stays.
                if let Some(own) = begins_at(&at)
                    && index.by_hand.proofs.contains(&own)
                {
                    all.extend(index.proofs[own].of.iter().filter(|other| **other != of));
                }
                let of = all.iter().filter_map(|of| anchor(index, &Aim::Thing(*of)));
                let of: Vec<Anchor> = of.collect();
                (!of.is_empty()).then_some(Change::NewProof { at, of, end: line })
            }
            _ => None,
        };
        self.finish_choice(change);
        Task::none()
    }

    fn finish_choice(&mut self, change: Option<Change>) {
        let instead = self.end_choice().and_then(|own| own.instead);
        if let Some(change) = change {
            self.put_right(change, instead);
        }
    }

    /// A result, a formula or an entry was chosen.
    fn take(&mut self, choice: Choice) -> Task<Message> {
        let Some(asked) = self.choosing_now.as_ref().map(|own| own.asked.clone()) else {
            return Task::none();
        };
        let Some(index) = self.tab().ready_index() else {
            return Task::none();
        };
        let Some(chosen) = anchor(index, &choice.aim) else {
            return Task::none();
        };
        let change = match asked {
            Asked::Owner { proof, not } => index.proofs.get(proof).map(|own| {
                // The other results that it proves stay.
                let others = own.of.iter().filter(|of| **of != not);
                let others = others.filter(|of| Aim::Thing(**of) != choice.aim);
                let others = others.filter_map(|of| anchor(index, &Aim::Thing(*of)));
                Change::Proof {
                    at: own.start,
                    of: std::iter::once(chosen).chain(others).collect(),
                }
            }),
            Asked::Need(of) => {
                if choice.aim == Aim::Thing(of) {
                    self.refuse("A result does not depend on itself.".into());
                    return operation::focus(FIELD);
                }
                anchor(index, &Aim::Thing(of)).map(|of| Change::Need {
                    of,
                    on: chosen,
                    part: Some(choice.part),
                    needed: true,
                })
            }
            Asked::Target {
                places,
                was,
                quote,
                part,
                is_paper,
                ..
            } => {
                let to_paper = matches!(choice.aim, Aim::Entry(_));
                let to_result = matches!(&choice.aim, Aim::Thing(thing)
                    if index.things[*thing].kind == ThingKind::Result);
                // "Theorem 5" stays one of the other paper, and "(ii)" a part of the other result.
                let part = match (choice.part.is_empty(), is_paper) {
                    (false, _) => choice.part,
                    (true, true) if to_paper => part,
                    (true, false) if to_result => part,
                    _ => String::new(),
                };
                Some(Change::Reference {
                    places,
                    was,
                    to: Some(chosen),
                    part,
                    quote,
                })
            }
            _ => None,
        };
        self.finish_choice(change);
        Task::none()
    }

    /// Reads the pages from this line on, up to the next thing that the index knows, to find where
    /// the proof ends that begins there.
    fn suggest_end(&self, at: Place) -> Task<Message> {
        let tab = self.tab();
        let kept = self.indexes.get(&tab.id);
        let (Some(thread), Some(kept), Some(view)) = (&self.thread, kept, &tab.view) else {
            return Task::none();
        };
        let index = Arc::clone(&kept.corrected.index);
        let things = index.things.iter().filter(|thing| match thing.kind {
            ThingKind::Section => !thing.label.is_empty(),
            kind => kind == ThingKind::Result,
        });
        let starts = things.map(|thing| thing.start);
        let starts = starts.chain(index.proofs.iter().map(|proof| proof.start));
        let next = starts.filter(|start| at.is_before(start) && start.page > at.page);
        let last = next.map(|start| start.page).min().unwrap_or(usize::MAX);
        let last = last
            .min(at.page + LONGEST)
            .min(view.pages().saturating_sub(1));
        let (read, receiver) = PagesRead::new();
        for page in at.page..=last {
            let Some(size) = view.known_size(page) else {
                continue;
            };
            let read = Arc::clone(&read);
            let reply = Box::new(move |text: Result<_, _>| {
                read.add(page, (TextLayer::new(text.unwrap_or_default()), size));
            });
            thread.text(tab.id, page, reply);
        }
        drop(read);
        let id = tab.id;
        Task::perform(receiver, move |pages| {
            let pages = pages.unwrap_or_default().into_iter();
            let mut pages: Vec<_> = pages
                .map(|(page, (text, size))| (page, text, size))
                .collect();
            pages.sort_by_key(|(page, ..)| *page);
            let end = where_it_ends(&index, &at, &pages);
            Message::Choosing(InChoice::Suggested(id, at, end))
        })
    }

    /// Asks once more for a correction that could not be applied.
    pub(super) fn make_anew(&mut self, made: i64) -> Task<Message> {
        let own = self.known_corrections().iter().find(|own| own.made == made);
        let Some(change) = own.map(|own| own.change.clone()) else {
            return Task::none();
        };
        let Some(index) = self.tab().ready_index() else {
            return Task::none();
        };
        let result = |of: &Anchor| match frakreader_analysis::correct::find(index, of, false) {
            Ok(Aim::Thing(thing)) if index.things[thing].kind == ThingKind::Result => Some(thing),
            _ => None,
        };
        let place = change.place();
        let words = match &change {
            Change::Reference {
                quote: Some(quote), ..
            } => quote.words.clone(),
            Change::Reference {
                was: Was::Reference(text),
                ..
            } => text.clone(),
            _ => String::new(),
        };
        match change {
            Change::StatementEnd { of, .. } => {
                if let Some(of) = result(&of) {
                    let end = index.things[of].end;
                    return self.choose(Asked::StatementEnd(of), Some(end), place, Some(made));
                }
            }
            Change::Need { of, .. } => {
                if let Some(of) = result(&of) {
                    return self.choose(Asked::Need(of), None, place, Some(made));
                }
            }
            Change::Proof { of, .. } | Change::NewProof { of, .. } => {
                if let Some(of) = of.first().and_then(result) {
                    return self.show_proof(of, Some(made));
                }
            }
            // The words are the same. What stood there is not asked for again.
            Change::Reference { places, quote, .. } => {
                let asked = Asked::Target {
                    was: Was::Words,
                    places,
                    quote,
                    words,
                    part: String::new(),
                    is_paper: false,
                };
                return self.choose(asked, None, place, Some(made));
            }
            Change::ProofEnd { .. } => {}
        }
        // There is nothing left that it could be about. The place says what to do.
        self.said = Some("What this was about is gone. Look at the place and begin there.".into());
        if let Some(place) = place {
            self.go_to_place(place);
        }
        self.wait_to_unsay()
    }

    // Drawing.

    /// Where the pages of the active side are in the window, in logical pixels.
    fn pages_room(&self) -> Rectangle {
        let logical = |pixels: u32| pixels as f32 / self.scale_factor;
        let window = self.pane.bounds;
        let size = Size::new(logical(window.width), logical(window.height));
        Rectangle::new(self.corner_of(self.active), size)
    }

    /// The card that says what to choose, or what was just done.
    pub(crate) fn choice_card(&self, style: &Style) -> Element<'_, Message> {
        let window = Size::new(self.window_width, self.window_height);
        let index = self.tab().ready_index();
        match (&self.choosing_now, index, &self.said) {
            (Some(own), Some(index), _) => {
                choosing::view(style, index, own, self.pages_room(), window)
            }
            (None, _, Some(words)) => choosing::said(style, words, self.pages_room(), window),
            _ => choosing::none(),
        }
    }

    pub(crate) fn open_menu(&self, style: &Style) -> Element<'_, Message> {
        let window = Size::new(self.window_width, self.window_height);
        match &self.menu {
            Some(menu) => crate::menu::view(style, menu, window),
            None => choosing::none(),
        }
    }

    /// Whether the list of what a result depends on shows this result.
    pub(super) fn lists_needs_of(&self, of: usize) -> bool {
        let found = self.tab().found_needs();
        self.side_widths().1 > 0.0
            && self.panel.kind == Kind::Needs
            && found.is_some_and(|found| found.top == of)
    }
}

#[cfg(test)]
mod tests;
