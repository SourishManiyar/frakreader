//! What the keys do, where no text field and no menu takes them.

use frakreader_render::{Fit, Spread};
use iced::Task;
use iced::keyboard::{self, key::Named};
use iced::widget::operation;

use super::{ARROW, Message, Overlay, Viewer};
use crate::graph_view::InGraph;
use crate::opened::Open;
use crate::reach::{self, Part, To};
use crate::sidebar;
use crate::tab::Tab;
use crate::window::PAGE;

/// What a key does among things that are reached with Tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AmongButtons {
    Go(To),
    /// Scrolls what they are in, by so many pages of it.
    Scroll(f32),
    /// To its beginning or its end.
    End(f32),
    /// The one with the keyboard has heard it already, or there is none.
    Use,
}

pub(super) fn among_buttons(key: &keyboard::Key, shift: bool) -> Option<AmongButtons> {
    let keyboard::Key::Named(named) = key else {
        return None;
    };
    Some(match named {
        Named::Tab if shift => AmongButtons::Go(To::Previous),
        Named::ArrowUp | Named::ArrowLeft => AmongButtons::Go(To::Previous),
        Named::Tab | Named::ArrowDown | Named::ArrowRight => AmongButtons::Go(To::Next),
        Named::PageUp => AmongButtons::Scroll(-1.0),
        Named::PageDown => AmongButtons::Scroll(1.0),
        Named::Home => AmongButtons::End(0.0),
        Named::End => AmongButtons::End(1.0),
        Named::Enter | Named::Space => AmongButtons::Use,
        _ => return None,
    })
}

/// How far a key reads on in the box, where a line and a page are so high.
pub(super) fn reads_on(key: &keyboard::Key, shift: bool, line: f32, page: f32) -> Option<f32> {
    let keyboard::Key::Named(named) = key else {
        return None;
    };
    Some(match named {
        Named::ArrowDown => line,
        Named::ArrowUp => -line,
        Named::PageDown => page,
        Named::PageUp => -page,
        Named::Space if shift => -page,
        Named::Space => page,
        _ => return None,
    })
}

impl Viewer {
    pub(super) fn key(&mut self, event: &keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return Task::none();
        };
        // The page behind the settings stays as it is.
        let closes = modifiers.control() && key.as_ref() == keyboard::Key::Character(",");
        let part = self.keyboard_at();
        let covers = matches!(self.overlay, Overlay::Settings(_)) && !closes;
        if covers || part == Part::Question {
            let task = self.covering_key(part, key, modifiers.shift());
            return task.unwrap_or_else(Task::none);
        }
        if self.menu.is_some() {
            return self.menu_key(key);
        }
        if self.choosing_now.is_some() {
            return self.choice_key(key, modifiers.alt());
        }
        if self.typed_field().is_some() {
            return match self.field_key(key, *modifiers) {
                Some(task) => task,
                None => Task::batch([self.take_typed(), self.key(event)]),
            };
        }
        if key.as_ref() != keyboard::Key::Character("b") {
            // Whoever reads on with the keys does not mean the line where the mouse was left.
            self.pointed.set(None);
        }
        if modifiers.control() {
            return self.control_key(key, modifiers.shift());
        }
        if !modifiers.alt() && !modifiers.logo() {
            let shift = modifiers.shift();
            let task = match self.covering() {
                Some(part) => self.covering_key(part, key, shift),
                None => self.part_key(key, shift),
            };
            if let Some(task) = task {
                return task;
            }
            if let Some(way) = Self::way_of(key, modifiers.shift()) {
                self.choose_next(way);
                // Or the next letters would go into a field that was typed into.
                return reach::unfocus();
            }
            if self.chosen_key(key, modifiers.shift()) {
                return Task::none();
            }
        }
        if modifiers.alt() {
            match key.as_ref() {
                keyboard::Key::Named(Named::ArrowLeft) => self.retrace(Tab::back),
                keyboard::Key::Named(Named::ArrowRight) => self.retrace(Tab::forward),
                _ => {}
            }
        } else if key.as_ref() == keyboard::Key::Named(Named::F9) && modifiers.shift() {
            self.sidebar.shown = true;
            self.make_room_for_sidebar();
            return self.handle(Message::ShowInSidebar(match self.sidebar.kind {
                sidebar::Kind::Outline => sidebar::Kind::Pages,
                sidebar::Kind::Pages => sidebar::Kind::Outline,
            }));
        } else if key.as_ref() == keyboard::Key::Named(Named::F8) && modifiers.shift() {
            self.panel.shown = true;
            return self.handle(Message::ShowInPanel(self.panel.kind.next()));
        } else if key.as_ref() == keyboard::Key::Character("h") && !modifiers.logo() {
            return self.handle(Message::Highlight);
        } else if key.as_ref() == keyboard::Key::Character("u") && !modifiers.logo() {
            return self.handle(Message::Usages);
        } else if key.as_ref() == keyboard::Key::Character("t") && !modifiers.logo() {
            return self.handle(Message::Needs);
        } else if key.as_ref() == keyboard::Key::Character("g") && !modifiers.logo() {
            return self.handle(Message::InGraph(InGraph::Large));
        } else if key.as_ref() == keyboard::Key::Character("c") && !modifiers.logo() {
            return self.open_menu_by_key();
        } else if key.as_ref() == keyboard::Key::Character("r") && !modifiers.logo() {
            return self.make_reference();
        } else if key.as_ref() == keyboard::Key::Character("b") && !modifiers.logo() {
            return self.add_entry(None);
        } else if key.as_ref() == keyboard::Key::Named(Named::F2) {
            return self.edit_outline(None);
        } else if key.as_ref() == keyboard::Key::Character("o") && !modifiers.logo() {
            return self.handle(Message::OpenCited);
        } else if key.as_ref() == keyboard::Key::Named(Named::F8) {
            return self.handle(Message::TogglePanel);
        } else if key.as_ref() == keyboard::Key::Named(Named::F6) {
            return self.next_part(!modifiers.shift());
        } else if key.as_ref() == keyboard::Key::Named(Named::F3) {
            let message = match self.tab().search {
                Some(_) => Message::SearchNext(!modifiers.shift()),
                None => Message::OpenSearch,
            };
            return self.handle(message);
        } else if !modifiers.logo() {
            self.plain_key(key, modifiers.shift());
        }
        Task::none()
    }

    pub(super) fn control_key(&mut self, key: &keyboard::Key, shift: bool) -> Task<Message> {
        let count = self.tabs.len();
        if self.zoom_graph(key) {
            return Task::none();
        }
        match key.as_ref() {
            keyboard::Key::Named(Named::Enter) if self.sees_draft() => self.apply_draft(),
            keyboard::Key::Character("t" | "o") => self.handle(Message::ChooseFiles),
            keyboard::Key::Character(",") => self.handle(Message::ToggleSettings),
            keyboard::Key::Character("p") => self.handle(Message::Print),
            keyboard::Key::Character("s") => self.handle(Message::Save),
            keyboard::Key::Character("z") => self.handle(Message::UndoKey(shift)),
            keyboard::Key::Character("\\") => self.handle(Message::SplitTwice),
            keyboard::Key::Character("c") => self.handle(Message::Copy),
            keyboard::Key::Character("f") => self.handle(Message::OpenSearch),
            keyboard::Key::Character("r") if shift => self.handle(Message::TurnLeft),
            keyboard::Key::Character("r") => self.handle(Message::TurnRight),
            keyboard::Key::Character("w") => self.close_tab(self.active),
            keyboard::Key::Character("g") if self.tab().view.is_some() => {
                self.leave_part();
                operation::focus(PAGE).chain(operation::select_all(PAGE))
            }
            keyboard::Key::Named(Named::PageUp) if shift => self.shift_tab(false),
            keyboard::Key::Named(Named::PageDown) if shift => self.shift_tab(true),
            keyboard::Key::Named(Named::Tab) => {
                let step = if shift { count - 1 } else { 1 };
                self.select((self.active + step) % count)
            }
            _ => Task::none(),
        }
    }

    pub(super) fn plain_key(&mut self, key: &keyboard::Key, shift: bool) {
        match key.as_ref() {
            keyboard::Key::Character("d") => {
                self.prefs.look.reading = self.prefs.look.reading.next();
            }
            keyboard::Key::Named(Named::F9) if !shift => self.toggle_sidebar(),
            _ => {}
        }
        let Some(view) = &self.tab().view else { return };
        let (before, after) = (view.next_row(false), view.next_row(true));
        let sideways = view.max_x() > view.min_x();
        let arrow = ARROW * f64::from(self.scale_factor);
        // Keep a little of the old screen in view.
        let screen = f64::from(view.window().height) * 0.9;
        let screen_down = if shift { -screen } else { screen };
        match key.as_ref() {
            keyboard::Key::Named(named) => match named {
                Named::ArrowUp => self.scroll(0.0, -arrow, true),
                Named::ArrowDown => self.scroll(0.0, arrow, true),
                Named::ArrowLeft if sideways => self.scroll(-arrow, 0.0, true),
                Named::ArrowRight if sideways => self.scroll(arrow, 0.0, true),
                Named::ArrowLeft => self.go_to(before),
                Named::ArrowRight => self.go_to(after),
                Named::PageUp => self.scroll(0.0, -screen, true),
                Named::PageDown => self.scroll(0.0, screen, true),
                Named::Space => self.scroll(0.0, screen_down, true),
                Named::Home => self.jump(|view| view.scroll_to(0.0)),
                Named::End => self.jump(|view| view.scroll_to(f64::INFINITY)),
                _ => {}
            },
            keyboard::Key::Character("2") => drop(self.handle(Message::Spread(Spread::Pairs))),
            keyboard::Key::Character("3") => {
                drop(self.handle(Message::Spread(Spread::PairsAfterFirst)));
            }
            keyboard::Key::Character("w") => self.fit(Fit::Width),
            keyboard::Key::Character("f") => self.fit(Fit::Page),
            _ => {}
        }
    }

    /// Closes one thing: what covers everything else, else what was opened last.
    pub(super) fn escape(&mut self) -> Task<Message> {
        self.apply_text_size();
        if self.menu.take().is_some() || self.leave_choice() || self.leave_field() {
            self.replan();
            return Task::none();
        }
        let open = std::mem::take(&mut self.overlay) != Overlay::None;
        let open = open || self.stop_asking() || self.pane.picked.take().is_some();
        // A preview under the cursor and a number that is being typed are gone in a moment anyway.
        if open || self.close_hover() || self.page_input.take().is_some() {
            return Task::none();
        }
        match self.tab().opened.last() {
            Some(Open::Box) => self.tab_mut().popup = None,
            Some(Open::Reference) => self.tab_mut().chosen = None,
            Some(Open::Part) if !self.draft_has_keys() => self.leave_part(),
            Some(Open::Part | Open::Editing) => return self.leave_draft(),
            Some(Open::Arrow) => drop(self.close_arrow()),
            Some(Open::LargeGraph) => drop(self.leave_large()),
            Some(Open::Search) => self.tab_mut().search = None,
            Some(Open::Selection) => self.tab_mut().selection = None,
            // That of the other side, or a message.
            None if !self.close_boxes() => self.notice = None,
            None => {}
        }
        Task::none()
    }

    /// Notes what is open in the active tab, so that Esc closes the last thing first.
    pub(super) fn note_opened(&mut self) {
        let large = self.is_large(self.active);
        let away = self.is_away();
        let tab = self.tab();
        let selected = tab.selection.is_some_and(|own| !own.is_empty());
        let arrow = tab.drawn().is_some_and(|drawn| drawn.open.is_some());
        let (popup, chosen) = (tab.popup.is_some(), tab.chosen().is_some());
        let (search, editing) = (tab.search.is_some(), tab.draft.is_some());
        self.tab_mut().opened.note(|open| match open {
            Open::Selection => selected,
            Open::Search => search,
            Open::LargeGraph => large,
            Open::Arrow => arrow,
            Open::Part => away,
            Open::Editing => editing,
            Open::Reference => chosen,
            Open::Box => popup,
        });
    }
}

#[cfg(test)]
mod tests;
