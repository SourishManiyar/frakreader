//! What the viewer does with pinned results. They belong to the paper with the keyboard, and
//! all tabs with the same paper share them.

use frakreader_render::{Strip, Tile};
use frakreader_store::{FileHash, Pin};
use iced::widget::scrollable::AbsoluteOffset;
use iced::widget::{operation, space};
use iced::{Element, Task};

use super::{DocumentId, Message, Viewer};
use crate::panel::{self, Entry, InPanel, Kind, Rows};
use crate::preview::pins::Pinned;
use crate::reach::Part;
use crate::sidebar;
use crate::splitter;
use crate::style::Style;

/// What is always left for the pages, and what the panel may take from the sidebar, in
/// logical pixels.
const PAGES: f32 = 200.0;
const LEAST: f32 = 180.0;

/// What is shown beside the pages of the active tab, and is needed for that.
#[derive(Default)]
pub(super) struct Beside {
    pub texts: Vec<usize>,
    /// Pages whose highlights are needed.
    pub marks: Vec<usize>,
    pub tiles: Vec<Tile>,
}

impl Viewer {
    /// The widths of the sidebar and of the panel. Both together leave some room for the
    /// pages. The sidebar has as much as it wants, but for the least that the panel needs. If
    /// that would leave it too little to be of use, it gives way.
    pub fn side_widths(&self) -> (f32, f32) {
        let window = self.window_width;
        if !self.panel.shown {
            return (self.sidebar_in(window), 0.0);
        }
        let room = window - PAGES - 2.0 * splitter::WIDTH;
        let sidebar = self.sidebar_in(window);
        let sidebar = if room < LEAST {
            sidebar
        } else if room - LEAST < sidebar::NARROWEST {
            // There is no room for both.
            0.0
        } else {
            sidebar.min(room - LEAST)
        };
        (sidebar, self.panel.width_in(room - sidebar))
    }

    /// The width of the sidebar, if it was alone. While the outline is changed, its buttons have room.
    fn sidebar_in(&self, window: f32) -> f32 {
        let mut own = self.sidebar;
        if own.kind == sidebar::Kind::Outline && self.tab().draft.is_some() {
            own.width = own.width.max(crate::editor::width(&self.style()));
        }
        own.width_in(window)
    }

    pub(super) fn list_height(&self, style: &Style) -> f32 {
        sidebar::list_height(style, self.sidebar_height())
    }

    /// How each pinned result is drawn, if that is known.
    fn pin_strips(&self) -> Vec<Option<Strip>> {
        let (_, width) = self.side_widths();
        let width = f64::from(panel::paper_width(width) * self.scale_factor).floor();
        let tab = self.tab();
        let strip = |pin: &Pinned| {
            let view = tab.view.as_ref()?;
            // The pages may be small because of the panel.
            pin.strip(view, width, view.scale().max(self.actual_size()))
        };
        tab.pins.iter().map(strip).collect()
    }

    fn pin_rows(&self, style: &Style, strips: &[Option<Strip>]) -> Rows {
        let heights = strips.iter().map(|strip| {
            let height = strip.as_ref()?.height();
            Some(height as f32 / self.scale_factor)
        });
        Rows::new(style, heights)
    }

    /// The part of a strip that is seen, in physical pixels.
    fn part_of_pin(&self, rows: &Rows, index: usize, height: f32) -> (f64, f64) {
        let (from, to) = rows.part_in_view(index, self.tab().pins_offset, height);
        let pixels = |length: f32| f64::from(length * self.scale_factor);
        (pixels(from).floor(), pixels(to).ceil())
    }

    /// Finds out what the pinned results in view need.
    pub(super) fn prepare_pins(&mut self) -> Beside {
        let mut beside = Beside::default();
        self.prepare_list(&mut beside);
        let hidden = self.side_widths().1 <= 0.0 || self.panel.kind != Kind::Pinned;
        if hidden || self.tab().pins.is_empty() {
            return beside;
        }
        let style = self.style();
        let height = self.list_height(&style);
        let strips = self.pin_strips();
        let rows = self.pin_rows(&style, &strips);
        for index in rows.in_view(self.tab().pins_offset, height) {
            if let Some(strip) = &strips[index] {
                let (from, to) = self.part_of_pin(&rows, index, height);
                let slices = strip.slices(from, to);
                beside.tiles.extend(slices.iter().map(|slice| slice.tile));
                beside.marks.extend(strip.pages(from, to));
            }
            let tab = self.tab_mut();
            let mut pin = tab.pins[index].clone();
            let missing = tab.name_pin(&mut pin);
            tab.pins[index] = pin;
            beside.texts.extend(missing);
        }
        beside
    }

    /// Adds what the box shows and closes the box.
    pub(super) fn pin_box(&mut self) -> Task<Message> {
        let tab = self.tab_mut();
        let pin = tab.pin_of_box();
        let Some(pin) = pin else { return Task::none() };
        tab.popup = None;
        self.panel.shown = true;
        self.panel.kind = Kind::Pinned;
        let mut pins = self.tab().pins.clone();
        let index = pins.iter().position(|old| old.is_same(&pin));
        let index = index.unwrap_or_else(|| {
            pins.push(pin);
            let index = pins.len() - 1;
            self.set_pins(pins);
            index
        });
        self.show_pin(index)
    }

    /// Whether what the box of a tab shows is pinned already.
    pub(super) fn is_pinned(&self, tab: usize) -> bool {
        let tab = &self.tabs[tab];
        let pin = tab.pin_of_box();
        pin.is_some_and(|pin| tab.pins.iter().any(|old| old.is_same(&pin)))
    }

    /// Scrolls the panel so that this one is in view.
    pub(super) fn show_pin(&mut self, index: usize) -> Task<Message> {
        let style = self.style();
        let height = self.list_height(&style);
        let rows = self.pin_rows(&style, &self.pin_strips());
        let offset = self.tab().pins_offset;
        if let Some(offset) = rows.scroll_to_show(index, offset, height) {
            self.tab_mut().pins_offset = offset;
        }
        self.scroll_panel()
    }

    /// Puts the list where it was in this tab.
    pub(super) fn scroll_panel(&self) -> Task<Message> {
        match self.panel.kind {
            Kind::Pinned => {}
            Kind::Highlights => return self.scroll_list(),
            Kind::Usages => return self.scroll_usages(),
            Kind::Needs => return self.scroll_needs(),
            Kind::Corrections => return self.scroll_corrections(),
        }
        let y = self.tab().pins_offset;
        operation::scroll_to(panel::ID, AbsoluteOffset { x: 0.0, y })
    }

    pub(super) fn in_panel(&mut self, action: InPanel) {
        let mut pins = self.tab().pins.clone();
        let count = pins.len();
        match action {
            InPanel::Go(index) if index < count => {
                self.go_to_target(pins[index].target());
                return;
            }
            InPanel::Remove(index) if index < count => {
                pins.remove(index);
            }
            InPanel::Up(index) if index > 0 && index < count => pins.swap(index, index - 1),
            InPanel::Down(index) if index + 1 < count => pins.swap(index, index + 1),
            // It was clicked just before the list changed.
            _ => return,
        }
        self.set_pins(pins);
    }

    /// Changes what is pinned in the paper of the active tab, wherever that is open.
    fn set_pins(&mut self, pins: Vec<Pinned>) {
        let (id, hash) = (self.tab().id, self.tab().hash);
        for tab in &mut self.tabs {
            if tab.id == id || hash.is_some() && tab.hash == hash {
                tab.pins.clone_from(&pins);
            }
        }
        if let Some(hash) = hash {
            self.save_pins(hash, &pins);
        }
    }

    fn save_pins(&self, hash: FileHash, pins: &[Pinned]) {
        if let Some(saver) = &self.saver {
            saver.save_pins(hash, pins.iter().map(Pinned::to_saved).collect());
        }
    }

    /// It is known now which paper this is, and what was pinned in it before. Something may
    /// have been pinned meanwhile.
    pub(super) fn found_pins(&mut self, id: DocumentId, hash: FileHash, saved: &[Pin]) {
        let same_paper = |tab: &&super::Tab| tab.id != id && tab.hash == Some(hash);
        // Another file with the same contents may be open. What it has is newer.
        let open = self.tabs.iter().find(same_paper);
        let mut pins = match open {
            Some(tab) => tab.pins.clone(),
            None => saved.iter().map(Pinned::from_saved).collect(),
        };
        let before = pins.len();
        let new = self.of(id).next().map(|tab| tab.pins.clone());
        for pin in new.into_iter().flatten() {
            if !pins.iter().any(|old| old.is_same(&pin)) {
                pins.push(pin);
            }
        }
        for tab in &mut self.tabs {
            if tab.id == id || tab.hash == Some(hash) {
                tab.pins.clone_from(&pins);
            }
        }
        if pins.len() > before {
            self.save_pins(hash, &pins);
        }
    }

    /// Whether there is any text in the paper, as far as is known.
    pub(super) fn has_text(&self) -> bool {
        let index = self.tab().ready_index();
        index.is_none_or(|index| index.has_text)
    }

    /// The panel on the right.
    pub(crate) fn beside<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let (_, width) = self.side_widths();
        if width <= 0.0 {
            return space().width(0).into();
        }
        let kind = self.panel.kind;
        let (list, below) = match kind {
            Kind::Pinned => (self.pinned(style), None),
            Kind::Highlights => (self.highlight_list(style), self.unsaved_note(style)),
            Kind::Usages => (self.usage_list(style), None),
            Kind::Needs => (self.needs_list(style), None),
            Kind::Corrections => (self.correction_list(style), None),
        };
        let counts = [
            self.tab().pins.len(),
            self.count_highlights(),
            self.count_usages(),
            self.count_needs(),
            self.listed_corrections().len(),
        ];
        panel::view(style, width, kind, counts, list, below)
    }

    fn pinned<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let strips = self.pin_strips();
        let rows = self.pin_rows(style, &strips);
        let height = self.list_height(style);
        let tab = self.tab();
        let keyboard = self.row_at(Part::Panel);
        let has_text = self.has_text();
        panel::pinned(
            style,
            &rows,
            tab.pins_offset,
            height,
            has_text,
            keyboard,
            |index| {
                let pin = &tab.pins[index];
                let paper = strips[index].as_ref().map(|strip| {
                    let (from, to) = self.part_of_pin(&rows, index, height);
                    let mut paper = self.paper(self.active, strip, from, to - from, false);
                    for piece in &mut paper.pieces {
                        piece.move_down(from);
                    }
                    for (place, _) in &mut paper.inked {
                        place.top += from;
                    }
                    (paper, strip.height() as f32 / self.scale_factor)
                });
                Entry {
                    title: pin.title().unwrap_or_default().to_owned(),
                    label: pin.label(),
                    page: pin.page(),
                    paper,
                }
            },
        )
    }
}

#[cfg(test)]
mod tests;
