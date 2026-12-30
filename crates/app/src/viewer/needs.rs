//! What the viewer does with the list of what a result depends on.

use frakreader_model::{Destination, Place, Target};
use iced::keyboard::{self, key::Named};
use iced::time::Instant;
use iced::widget::operation;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Element, Task};

use super::{Message, Viewer};
use crate::menu::Act;
use crate::needs::{self, Asked, Found, InNeeds, Known, Row, Step};
use crate::panel::Kind;
use crate::preview::rules::WholeLink;
use crate::reach::Part;
use crate::style::Style;
use crate::tab::{Indexed, Tab};

impl Tab {
    /// The index is there, or another one.
    pub(crate) fn renew_needs(&mut self) {
        let Some(mut asked) = self.needs.take() else {
            return;
        };
        let topic = self.topic(&asked.link);
        asked.found = topic.and_then(|topic| {
            let index = self.ready_index()?;
            Some(Found::new(index, needs::result_of(index, topic)?))
        });
        self.needs = Some(asked);
    }

    pub(super) fn known_needs(&self) -> Known<'_> {
        let has_paper = self.path.is_some();
        match (self.ready_index(), &self.needs) {
            (Some(index), _) if !index.has_text => Known::NoText,
            (_, None) => Known::Nothing,
            (None, Some(_)) if has_paper => Known::NotReady,
            (None, Some(_)) => Known::Nothing,
            (Some(index), Some(asked)) => match &asked.found {
                Some(found) => Known::Found(index, asked, found),
                None => Known::Unknown,
            },
        }
    }

    fn is_add_line(&self, row: usize) -> bool {
        let found = self.needs.as_ref().and_then(|asked| asked.found.as_ref());
        found.is_some_and(|found| found.rows.get(row) == Some(&Row::Add))
    }

    fn is_doubtful_line(&self, row: usize) -> bool {
        let found = self.needs.as_ref().and_then(|asked| asked.found.as_ref());
        found.is_some_and(|found| matches!(found.rows.get(row), Some(Row::Doubtful { .. })))
    }

    /// Does something with what was found. The index stays as it is.
    fn with_needs<R>(
        &mut self,
        act: impl FnOnce(&frakreader_model::Index, &mut Asked) -> R,
    ) -> Option<R> {
        let Indexed::Ready(index) = &self.index else {
            return None;
        };
        self.needs.as_mut().map(|asked| act(index, asked))
    }
}

impl Viewer {
    /// Lists what the result depends on that the box shows, and moves the keyboard there.
    /// With a key, if the keyboard is there already, the row that it is at goes to the top.
    pub(super) fn find_needs(&mut self, key: bool) -> Task<Message> {
        if key && let Some(task) = self.new_top_in_graph() {
            return task;
        }
        let row = self.tab().needs.as_ref().and_then(|asked| asked.cursor);
        let row = row.filter(|_| key && self.is_in_needs());
        self.panel.shown = true;
        self.panel.kind = Kind::Needs;
        let tab = self.tab();
        let popup = tab.popup.as_ref().map(|popup| popup.link);
        // A reference that is chosen counts while the keyboard is on the pages.
        let link = popup.or_else(|| self.asked_link().filter(|_| row.is_none()));
        let asked = tab.needs.as_ref();
        let is_new = |link: &WholeLink| !asked.is_some_and(|asked| asked.link.is_same(link));
        match (link.filter(|link| row.is_none() || is_new(link)), row) {
            (Some(link), _) => self.ask_about(link),
            (None, Some(row)) => return self.in_needs(InNeeds::Top(row)),
            (None, None) => {
                if let Some(asked) = &mut self.tab_mut().needs {
                    (asked.cursor, asked.offset) = (Some(0), 0.0);
                }
            }
        }
        self.scroll_panel()
    }

    pub(super) fn ask_about(&mut self, link: WholeLink) {
        let tab = self.tab_mut();
        let large = tab.needs.as_ref().is_some_and(|asked| asked.large);
        tab.needs = Some(Asked {
            link,
            found: None,
            offset: 0.0,
            cursor: Some(0),
            drawn: None,
            large,
        });
        tab.renew_needs();
    }

    /// Asks about the result in the box, if there is one that was not asked about yet.
    pub(super) fn ask_needs(&mut self) {
        let tab = self.tab();
        let popup = tab.popup.as_ref().map(|popup| popup.link);
        let link = popup.or_else(|| self.asked_link().filter(|_| !self.is_in_needs()));
        let asked = tab.needs.as_ref().map(|asked| asked.link);
        let is_new = |link: &WholeLink| !asked.is_some_and(|asked| asked.is_same(link));
        if let Some(link) = link.filter(is_new) {
            self.ask_about(link);
        }
    }

    /// Another result goes to the top. The way leads back from there.
    pub(super) fn put_at_top(&mut self, top: usize) -> Task<Message> {
        let keyboard = self.is_in_needs();
        let changed = self.tab_mut().with_needs(|index, asked| {
            let found = asked.found.as_mut()?;
            found.go_to(index, top);
            Some(())
        });
        if changed.flatten().is_some() {
            return self.show_new_top(keyboard);
        }
        Task::none()
    }

    pub(super) fn in_needs(&mut self, action: InNeeds) -> Task<Message> {
        if matches!(action, InNeeds::Go(row) if self.tab().is_add_line(row)) {
            return self.act_on(Act::Add, None);
        }
        // "3 more are doubtful" leads nowhere, so Enter opens it.
        let action = match action {
            InNeeds::Go(row) if self.tab().is_doubtful_line(row) => InNeeds::Toggle(row),
            action => action,
        };
        let go = |place: Place| {
            Target::Page(Destination {
                page: place.page,
                point: Some(place.point()),
                zoom: None,
            })
        };
        let tab = self.tab_mut();
        let keyboard = tab
            .needs
            .as_ref()
            .is_some_and(|asked| asked.cursor.is_some());
        match action {
            InNeeds::Go(_) | InNeeds::GoToTop | InNeeds::Proof(_) => {
                let place = tab.with_needs(|index, asked| {
                    let found = asked.found.as_ref()?;
                    match action {
                        InNeeds::Go(row) => needs::place_of(index, found, row),
                        InNeeds::Proof(proof) => index.proofs.get(proof).map(|own| own.start),
                        _ => index.things.get(found.top).map(|own| own.start),
                    }
                });
                if let Some(place) = place.flatten() {
                    self.go_to_target(go(place));
                }
            }
            InNeeds::Toggle(row) => {
                tab.with_needs(|index, asked| {
                    let found = asked.found.as_mut()?;
                    found.toggle(index, row);
                    asked.cursor = keyboard.then_some(row);
                    Some(())
                });
            }
            InNeeds::Show(row) => {
                let topic = tab.with_needs(|_, asked| needs::topic_of(asked.found.as_ref()?, row));
                let link = topic.flatten().and_then(|topic| self.tab().own_link(topic));
                if let Some(link) = link {
                    self.show_in_box(link);
                }
            }
            InNeeds::Top(row) => {
                let top = tab.with_needs(|index, asked| {
                    let found = asked.found.as_ref()?;
                    needs::result_of(index, needs::topic_of(found, row)?)
                });
                if let Some(top) = top.flatten() {
                    return self.put_at_top(top);
                }
            }
            InNeeds::Back => {
                let changed = tab.with_needs(|index, asked| {
                    let found = asked.found.as_mut();
                    found.is_some_and(|found| found.go_back(index))
                });
                if changed == Some(true) {
                    return self.show_new_top(keyboard);
                }
            }
        }
        Task::none()
    }

    fn show_new_top(&mut self, keyboard: bool) -> Task<Message> {
        if let Some(asked) = &mut self.tab_mut().needs {
            asked.offset = 0.0;
            asked.cursor = keyboard.then_some(0);
        }
        self.scroll_needs()
    }

    /// Whether the keyboard is in the list or in the graph.
    pub(super) fn is_in_needs(&self) -> bool {
        let asked = self.tab().needs.as_ref();
        let is_seen = self.side_widths().1 > 0.0 && self.panel.kind == Kind::Needs;
        (is_seen || self.is_large(self.active))
            && asked.is_some_and(|asked| asked.cursor.is_some() && asked.found.is_some())
    }

    /// The keyboard goes back to the pages.
    pub(super) fn leave_needs(&mut self) -> bool {
        let was_there = self.is_in_needs();
        if let Some(asked) = &mut self.tab_mut().needs {
            asked.cursor = None;
        }
        if was_there {
            self.keyboard.part = Part::Pages;
        }
        was_there
    }

    /// A key while the keyboard is in the list. Nothing if it means nothing there.
    pub(super) fn needs_key(&mut self, key: &keyboard::Key) -> Option<Task<Message>> {
        let row = self.tab().needs.as_ref()?.cursor?;
        if self.shows_graph() {
            return self.graph_key(key);
        }
        let step = match key.as_ref() {
            keyboard::Key::Named(Named::ArrowUp) => Step::Up,
            keyboard::Key::Named(Named::ArrowDown) => Step::Down,
            keyboard::Key::Named(Named::ArrowRight) => Step::In,
            keyboard::Key::Named(Named::ArrowLeft) => Step::Out,
            keyboard::Key::Named(Named::Enter) => return Some(self.in_needs(InNeeds::Go(row))),
            keyboard::Key::Named(Named::Backspace) => return Some(self.in_needs(InNeeds::Back)),
            _ => return None,
        };
        let style = self.style();
        let (height, (_, width)) = (self.list_height(&style), self.side_widths());
        self.tab_mut().with_needs(|index, asked| {
            asked.step(index, step);
            let (row, found) = (asked.cursor?, asked.found.as_ref()?);
            let tops = needs::tops(&style, index, &found.rows, width);
            let height = (height - needs::head_height(&style, index, found)).max(1.0);
            if let Some(offset) = needs::scroll_to_show(&tops, row, asked.offset, height) {
                asked.offset = offset;
            }
            Some(())
        });
        Some(self.scroll_needs())
    }

    pub(super) fn scroll_needs(&self) -> Task<Message> {
        let y = self.tab().needs.as_ref().map_or(0.0, |asked| asked.offset);
        operation::scroll_to(needs::ID, AbsoluteOffset { x: 0.0, y })
    }

    pub(super) fn count_needs(&self) -> usize {
        let found = self
            .tab()
            .needs
            .as_ref()
            .and_then(|asked| asked.found.as_ref());
        let direct = found.and_then(Found::direct);
        direct.map_or(0, |needs| needs.all.len())
    }

    pub(super) fn needs_list(&self, style: &Style) -> Element<'_, Message> {
        let (_, width) = self.side_widths();
        let known = self.tab().known_needs();
        let graph = self.shows_graph() && !self.is_large(self.active);
        let graph = graph.then(|| self.graph_options(self.active));
        needs::view(style, &known, (width, self.list_height(style)), graph)
    }

    /// How long the whole tree takes of the result that depends on most.
    pub(super) fn time_needs(&self) {
        let Some(index) = self.tab().ready_index() else {
            return;
        };
        let start = Instant::now();
        let depends = frakreader_analysis::depends::Dependencies::new(index);
        let once = start.elapsed();
        let (mut worst, mut most) = (std::time::Duration::ZERO, 0);
        for top in 0..index.things.len() {
            let start = Instant::now();
            let tree = depends.tree(index, top);
            if tree.len() > most {
                (worst, most) = (once + start.elapsed(), tree.len());
            }
        }
        println!("whole_tree: {worst:.1?}, of {most} results");
    }
}

#[cfg(test)]
mod tests;
