//! What opens slides, fades or grows into its place: here it is noted what has just opened. See
//! `motion.rs`.

use iced::Task;

use super::{DocumentId, Message, Overlay, Viewer};
use crate::desktop;
use crate::motion::Part;

/// What was open before a message, in which paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Open {
    paper: DocumentId,
    parts: [bool; Part::ALL.len()],
    /// A preview was where the box opens. Then the box only takes its place.
    preview: bool,
    is_starting: bool,
}

impl Viewer {
    pub(super) fn what_is_open(&self) -> Open {
        let tab = self.tab();
        Open {
            paper: tab.id,
            parts: Part::ALL.map(|part| match part {
                Part::Sidebar => self.sees_sidebar(),
                Part::Panel => self.side_widths().1 > 0.0,
                Part::Box => tab.popup.is_some(),
                Part::Over => self.overlay != Overlay::None,
                Part::Menu => self.menu.is_some(),
                Part::Question => self.covering() == Some(crate::reach::Part::Question),
                Part::Graph => self.is_large(self.active),
            }),
            preview: self.pane.hover.is_open(),
            is_starting: self.is_starting(),
        }
    }

    /// Whether things move, as the user or else the desktop wants it.
    pub(crate) fn moves(&self) -> bool {
        self.prefs.motion.or(self.desktop_moves).unwrap_or(false)
    }

    /// Lets everything that was not there `before` begin its way, and ends that of what has closed.
    pub(super) fn move_what_opened(&mut self, before: Open) -> Task<Message> {
        let now = self.what_is_open();
        // Another paper has other things open, but nobody has opened them just now.
        let is_same = now.paper == before.paper && !before.is_starting;
        let mut opened = false;
        for ((part, was), is) in Part::ALL.into_iter().zip(before.parts).zip(now.parts) {
            if !is {
                self.motion.end(part);
            } else if !was && is_same && !(part == Part::Box && before.preview) {
                opened = true;
                if self.moves() {
                    self.motion.begin(part);
                }
            }
        }
        let is_known = self.prefs.motion.is_some() || self.desktop_moves.is_some();
        if opened && !is_known {
            // Nothing else is known until then, so this first one does not move.
            self.desktop_moves = Some(false);
            return Task::perform(
                async { desktop::moves().unwrap_or(true) },
                Message::DesktopMoves,
            );
        }
        Task::none()
    }

    /// For measuring: one thing after the other opens and closes, each for ten frames.
    pub(super) fn open_something(&mut self, frame: u32) -> Task<Message> {
        self.prefs.motion = Some(true);
        if !frame.is_multiple_of(10) {
            return Task::none();
        }
        self.handle(match frame / 10 % 6 {
            0 | 1 => Message::TogglePanel,
            2 | 3 => Message::ToggleSidebar,
            _ => Message::ToggleSettings,
        })
    }
}

#[cfg(test)]
mod tests;
