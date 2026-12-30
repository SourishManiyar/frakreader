//! What the viewer does with the reference that has the keyboard: it goes to it, follows it, and opens
//! the box of it.

use frakreader_render::Place;
use iced::keyboard::{self, key::Named};
use iced::widget::{container, pin, stack};
use iced::{Element, Rectangle, mouse};

use super::keys::reads_on;
use super::{ARROW, Message, Viewer};
use crate::chosen::{Among, Next, Way};
use crate::page::Origin;
use crate::preview::rules::WholeLink;
use crate::reach::Part;
use crate::style::Style;
use crate::tab::Tab;

/// Where a frame goes that leaves so much space around something, all in logical pixels but its place.
fn around(part: &Place, space: f32, scale_factor: f32) -> Rectangle {
    let logical = |pixels: f64| pixels as f32 / scale_factor;
    Rectangle {
        x: logical(part.left),
        y: logical(part.top),
        width: logical(part.width),
        height: logical(part.height),
    }
    .expand(space)
}

/// The space that is left above and below a chosen reference, in logical pixels.
const AROUND: f64 = 60.0;

impl Viewer {
    /// The next one, or the one before it.
    pub(super) fn choose_next(&mut self, way: Way) {
        self.leave_part();
        self.page_input = None;
        self.go_on_choosing(way);
    }

    /// Goes on where the links of a page were not known yet.
    pub(super) fn wait_for_chosen(&mut self) {
        if let Some(way) = self.tab_mut().choosing.take() {
            self.go_on_choosing(way);
        }
    }

    fn go_on_choosing(&mut self, way: Way) {
        let allowed = self.prefs.inferred;
        let space = AROUND * f64::from(self.scale_factor);
        let tab = self.tab_mut();
        match tab.choose_next(way, allowed) {
            Next::At(_) => self.show_chosen(),
            Next::Unknown(page) => {
                tab.choosing = Some(way);
                let Some(view) = &mut tab.view else { return };
                if !view.pages_in_view().contains(&page) {
                    // The nearer end of that page, which is then read.
                    let window = f64::from(view.window().height);
                    let Some(own) = view.whole_page_from_window(page) else {
                        return;
                    };
                    let by = if way.forward {
                        own.top + space - window
                    } else {
                        own.top + own.height - space
                    };
                    view.scroll_by(0.0, by);
                }
            }
            Next::None => {}
        }
    }

    /// Scrolls to the chosen one if it is out of view. That is no jump.
    fn show_chosen(&mut self) {
        let space = AROUND * f64::from(self.scale_factor);
        if let Some(by) = self.tab().scroll_to_chosen(space) {
            self.pane.glide = None;
            if let Some(view) = &mut self.tab_mut().view {
                view.scroll_by(0.0, by);
            }
        }
    }

    /// The link that the keys are about: that of the box, or else the chosen one.
    pub(super) fn asked_link(&self) -> Option<WholeLink> {
        let tab = self.tab();
        let popup = tab.popup.as_ref().map(|popup| popup.link);
        popup.or_else(|| tab.whole_link(tab.chosen()?.id))
    }

    /// Whether the arrows move what is in the box: it belongs to the chosen one.
    fn is_reading_box(&self) -> bool {
        let tab = self.tab();
        let link = tab.chosen().and_then(|own| tab.whole_link(own.id));
        let popup = tab.popup.as_ref();
        link.zip(popup)
            .is_some_and(|(link, popup)| popup.is_for(&link))
            && self.box_scrolls()
    }

    /// A key that means something while a reference is chosen. Says whether it did.
    pub(super) fn chosen_key(&mut self, key: &keyboard::Key, shift: bool) -> bool {
        let Some(chosen) = self.tab().chosen() else {
            return false;
        };
        let is_seen = !self.tab().chosen_in_view().is_empty();
        match key.as_ref() {
            keyboard::Key::Named(Named::Enter) if !is_seen => {
                self.show_chosen();
                true
            }
            keyboard::Key::Named(Named::Enter) => {
                match chosen.id.origin {
                    Origin::Own => self.open_box(chosen.id),
                    // The setting holds for the keyboard as well.
                    Origin::Index if !self.prefs.inferred.links => {}
                    _ => self.follow(chosen.id),
                }
                true
            }
            keyboard::Key::Character("b") => {
                self.show_chosen();
                self.open_box(chosen.id);
                true
            }
            _ => self.is_reading_box() && self.read_on_in_box(key, shift),
        }
    }

    /// Scrolls the box with a key. Says whether it was one for that.
    pub(super) fn read_on_in_box(&mut self, key: &keyboard::Key, shift: bool) -> bool {
        let page = self.room().height * 0.4;
        let Some(by) = reads_on(key, shift, ARROW as f32, page) else {
            return false;
        };
        let y = -by * self.scale_factor;
        self.scroll_box(mouse::ScrollDelta::Pixels { x: 0.0, y });
        true
    }

    /// The frame around the chosen reference of a tab, over its pages.
    pub(crate) fn chosen_frame<'a>(&self, style: &Style, tab: &Tab) -> Element<'a, Message> {
        let colours = style.on_paper(self.prefs.look.reading);
        let around = |part: Place, space: f32| {
            let around = around(&part, space, self.scale_factor);
            let frame = container(iced::widget::space());
            let frame = frame.width(around.width).height(around.height);
            (frame, around.position())
        };
        let is_there = self.keyboard_at() == Part::Pages;
        let chosen = tab.chosen_in_view().into_iter().filter(|_| is_there);
        let chosen = chosen.map(|part| {
            let (frame, at) = around(part, 3.0);
            pin(frame.style(colours.keyboard_frame()))
                .position(at)
                .into()
        });
        // The match that one is at, which else only has another colour than the others.
        let matches = tab.matches_in_view().into_iter();
        let current = matches.filter(|(_, is_current)| *is_current);
        let current = current.map(|(part, _)| {
            let (frame, at) = around(part, 1.0);
            pin(frame.style(colours.match_frame())).position(at).into()
        });
        stack(chosen.chain(current)).into()
    }

    /// A step with Tab, or with N.
    pub(super) fn way_of(key: &keyboard::Key, shift: bool) -> Option<Way> {
        let among = match key.as_ref() {
            keyboard::Key::Named(Named::Tab) => Among::References,
            keyboard::Key::Character("n" | "N") => Among::Things,
            _ => return None,
        };
        Some(Way {
            among,
            forward: !shift,
        })
    }
}

#[cfg(test)]
mod tests;
