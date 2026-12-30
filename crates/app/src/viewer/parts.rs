//! Which part of the window has the keyboard, and what the keys do in it. F6 goes from part to part,
//! Tab and the arrows go around in one, and Esc leads back to the pages.
//!
//! In a list the keyboard is at a row, which the viewer knows, because only the rows in view are
//! widgets. Everything else that can be clicked is a [`crate::reach::Reach`].

use iced::Task;
use iced::keyboard::{self, key::Named};
use iced::widget::operation;
use iced::widget::scrollable::{AbsoluteOffset, RelativeOffset};

use super::keys::{AmongButtons, among_buttons};
use super::{DocumentId, Message, Overlay, Saving, Viewer};
use crate::corrections::{self, InCorrections};
use crate::highlight_list::{self, InList};
use crate::needs::{self, InNeeds};
use crate::panel::{InPanel, Kind};
use crate::reach::{self, Part, To};
use crate::style::INKS;
use crate::usages::{self, InUsages};
use crate::{settings, sidebar};

/// A list that the keyboard can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Outline,
    Pages,
    Panel(Kind),
    /// The boxes of the graph over the pages.
    Graph,
}

/// Where the keyboard is, as long as nothing covers the window.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Keyboard {
    pub part: Part,
    /// It is at a row of the list there, and not at a button.
    in_rows: bool,
    row: usize,
    /// The list that this row is of.
    of: Option<(DocumentId, List)>,
    /// Where it was before the graph covered the pages.
    before: Part,
    /// The last thing that was pressed was a key. Then a menu that opens gets the keyboard.
    pub is_used: bool,
}

/// How many rows Page Up and Page Down go.
const PAGE: usize = 10;

/// And how far these go in the settings, in logical pixels.
const SETTINGS_PAGE: f32 = 300.0;

/// The row that a key leads to in every list, from this one. There are rows up to `last`.
fn row_step(key: &keyboard::Key, row: usize, last: usize) -> Option<usize> {
    let keyboard::Key::Named(named) = key else {
        return None;
    };
    Some(match named {
        Named::ArrowUp => row.saturating_sub(1),
        Named::ArrowDown => (row + 1).min(last),
        Named::PageUp => row.saturating_sub(PAGE),
        Named::PageDown => (row + PAGE).min(last),
        Named::Home => 0,
        Named::End => last,
        _ => return None,
    })
}

impl Viewer {
    /// The part that hears the keys now.
    pub(crate) fn keyboard_at(&self) -> Part {
        if matches!(self.saving, Some(Saving::Asking(..))) {
            Part::Question
        } else if self.is_covered() || self.menu.is_some() || self.choosing_now.is_some() {
            Part::Over
        } else {
            self.keyboard.part
        }
    }

    fn is_covered(&self) -> bool {
        self.overlay != Overlay::None
    }

    /// What covers everything else, if its buttons are reached with Tab.
    pub(super) fn covering(&self) -> Option<Part> {
        let at = self.keyboard_at();
        (at == Part::Question || at == Part::Over && self.is_covered()).then_some(at)
    }

    fn has_part(&self, part: Part) -> bool {
        match part {
            Part::Pages => !self.is_large(self.active),
            Part::Graph => self.is_large(self.active),
            Part::Sidebar => self.side_widths().0 > 0.0,
            Part::Panel => self.side_widths().1 > 0.0,
            Part::Toolbar | Part::Tabs => true,
            Part::Box => self.tab().popup.is_some(),
            Part::Colours => self.bar_bounds().is_some(),
            Part::Over | Part::Question => false,
        }
    }

    fn list_in(&self, part: Part) -> Option<List> {
        match part {
            Part::Sidebar => Some(match self.sidebar.kind {
                sidebar::Kind::Outline => List::Outline,
                sidebar::Kind::Pages => List::Pages,
            }),
            Part::Panel => Some(List::Panel(self.panel.kind)),
            Part::Graph => Some(List::Graph),
            _ => None,
        }
    }

    fn count_rows(&self, list: List) -> usize {
        let tab = self.tab();
        match list {
            List::Outline => match (&tab.draft, &tab.outline) {
                (Some(draft), _) => draft.items().len(),
                (None, outline) => outline.as_ref().map_or(0, |own| own.rows().len()),
            },
            List::Pages => tab.view.as_ref().map_or(0, |view| view.pages()),
            List::Panel(Kind::Pinned) => tab.pins.len(),
            List::Panel(Kind::Highlights) => self.count_listed(),
            List::Panel(Kind::Usages) => tab.usages.as_ref().map_or(0, |asked| asked.count()),
            List::Panel(Kind::Corrections) => self.listed_corrections().len(),
            List::Panel(Kind::Needs) | List::Graph => {
                let found = tab.needs.as_ref().and_then(|asked| asked.found.as_ref());
                found.map_or(0, |found| found.rows.len())
            }
        }
    }

    /// The row with the keyboard in the list of this part. That of what a result needs is kept there.
    pub(crate) fn row_at(&self, part: Part) -> Option<usize> {
        if self.keyboard_at() != part || !self.keyboard.in_rows {
            return None;
        }
        let last = self.count_rows(self.list_in(part)?).checked_sub(1)?;
        Some(self.keyboard.row.min(last))
    }

    /// The row of the outline where the keyboard is.
    pub(super) fn keyboard_in_outline(&self) -> Option<usize> {
        let is_there = self.keyboard.part == Part::Sidebar && self.keyboard.in_rows;
        let of = Some((self.tab().id, List::Outline));
        let is_there = is_there && self.keyboard.of == of && self.sees_outline();
        is_there.then_some(self.keyboard.row)
    }

    /// Gives the keyboard to a row of the outline.
    pub(super) fn keys_to_outline(&mut self, row: usize) {
        self.leave_part();
        self.page_input = None;
        self.keyboard.part = Part::Sidebar;
        self.keyboard.in_rows = true;
        self.keyboard.of = Some((self.tab().id, List::Outline));
        self.keyboard.row = row;
    }

    pub(super) fn set_outline_row(&mut self, row: usize) {
        self.keyboard.row = row;
    }

    pub(super) fn show_outline_row(&mut self, row: usize) -> Task<Message> {
        self.show_row(List::Outline, row)
    }

    /// What opened or closed may have moved the keyboard, or taken the part away that it was in.
    pub(super) fn settle_keyboard(&mut self) {
        let is_large = self.is_large(self.active);
        if self.is_in_needs() {
            let part = if is_large { Part::Graph } else { Part::Panel };
            if self.keyboard.part != part && is_large {
                self.keyboard.before = self.keyboard.part;
            }
            if self.keyboard.part == Part::Graph && !is_large && self.keyboard.before != part {
                // It is where it was before the graph.
                self.keyboard.part = self.keyboard.before;
                self.leave_needs();
            } else {
                (self.keyboard.part, self.keyboard.in_rows) = (part, true);
            }
        }
        if !self.has_part(self.keyboard.part) {
            self.keyboard.part = if is_large { Part::Graph } else { Part::Pages };
            self.keyboard.in_rows = false;
        }
    }

    /// Whether Esc leads back to the pages.
    pub(super) fn is_away(&self) -> bool {
        !matches!(self.keyboard.part, Part::Pages | Part::Graph)
    }

    /// The keyboard goes back to the pages.
    pub(super) fn leave_part(&mut self) {
        self.leave_needs();
        self.keyboard.part = Part::Pages;
        self.keyboard.in_rows = false;
    }

    /// To the next part that is there. The two sides of a split view are two of them.
    pub(super) fn next_part(&mut self, forward: bool) -> Task<Message> {
        let from = self.keyboard.part;
        let first = self.split().map(|(first, _)| first);
        if from == Part::Pages && first.is_some_and(|first| (first == self.active) == forward) {
            return self.switch_side();
        }
        let to = from.next(forward, |part| self.has_part(part));
        let switch = match first {
            Some(first) if to == Part::Pages && (first == self.active) != forward => {
                self.switch_side()
            }
            _ => Task::none(),
        };
        Task::batch([switch, self.enter(to)])
    }

    /// Gives the keyboard to a part: to its list, or else to the first button.
    fn enter(&mut self, part: Part) -> Task<Message> {
        self.leave_part();
        self.page_input = None;
        self.keyboard.part = part;
        let list = self.list_in(part).filter(|list| self.count_rows(*list) > 0);
        let Some(list) = list else {
            let first = if part == Part::Pages {
                Task::none()
            } else {
                reach::step(part, To::First)
            };
            return reach::unfocus().chain(first);
        };
        self.go_to_rows(list)
    }

    /// The keyboard goes to the rows of a list: to the one where it was, or that is read now.
    fn go_to_rows(&mut self, list: List) -> Task<Message> {
        let of = Some((self.tab().id, list));
        let now = match list {
            List::Outline => match &self.tab().draft {
                Some(draft) => draft.at(),
                None => self.tab().current_row(self.space_above()),
            },
            List::Pages => self.tab().view.as_ref().map(|view| view.current_page()),
            _ => None,
        };
        if self.keyboard.of != of {
            self.keyboard.row = 0;
        }
        self.keyboard.row = now.unwrap_or(self.keyboard.row);
        (self.keyboard.of, self.keyboard.in_rows) = (of, true);
        let row = self.keyboard.row.min(self.count_rows(list) - 1);
        if matches!(list, List::Panel(Kind::Needs) | List::Graph)
            && let Some(asked) = &mut self.tab_mut().needs
        {
            asked.cursor = Some(row);
        }
        reach::unfocus().chain(self.show_row(list, row))
    }

    /// The keyboard goes from the rows of a list to the buttons of its part.
    fn leave_rows(&mut self) {
        if let Some(row) = self.tab().needs.as_ref().and_then(|asked| asked.cursor)
            && self.is_in_needs()
        {
            let part = self.keyboard.part;
            self.leave_needs();
            (self.keyboard.part, self.keyboard.row) = (part, row);
            let list = self.list_in(part);
            self.keyboard.of = list.map(|list| (self.tab().id, list));
        }
        self.keyboard.in_rows = false;
    }

    /// A key while a menu of the toolbar, the settings or a question is open. Nothing if it means
    /// nothing there.
    pub(super) fn covering_key(
        &mut self,
        part: Part,
        key: &keyboard::Key,
        shift: bool,
    ) -> Option<Task<Message>> {
        let id = settings::CONTENT;
        Some(match among_buttons(key, shift)? {
            AmongButtons::Go(to) => reach::step(part, to),
            AmongButtons::Scroll(pages) => {
                let y = pages * SETTINGS_PAGE;
                operation::scroll_by(id, AbsoluteOffset { x: 0.0, y })
            }
            AmongButtons::End(y) => operation::snap_to(id, RelativeOffset { x: 0.0, y }),
            AmongButtons::Use => Task::none(),
        })
    }

    /// A key while the keyboard is in a part beside the pages. Nothing if it means nothing there.
    pub(super) fn part_key(&mut self, key: &keyboard::Key, shift: bool) -> Option<Task<Message>> {
        let part = self.keyboard.part;
        if part == Part::Pages {
            return None;
        }
        let list = self.list_in(part).filter(|list| self.count_rows(*list) > 0);
        let button = among_buttons(key, shift);
        // In an outline that is being changed Tab is for the levels.
        let is_level = self.keyboard.in_rows && list == Some(List::Outline) && self.sees_draft();
        if *key == keyboard::Key::Named(Named::Tab) && !is_level {
            self.leave_rows();
        } else if let Some(list) = list {
            if self.keyboard.in_rows {
                return self.row_key(list, key, shift);
            }
            let is_arrow = matches!(button, Some(AmongButtons::Go(_)));
            return is_arrow.then(|| self.go_to_rows(list));
        }
        let is_space = *key == keyboard::Key::Named(Named::Space);
        if part == Part::Box && !is_space && self.read_on_in_box(key, shift) {
            return Some(Task::none());
        }
        match button? {
            AmongButtons::Go(to) => Some(reach::step(part, to)),
            AmongButtons::Use => Some(Task::none()),
            // The pages scroll.
            AmongButtons::Scroll(_) | AmongButtons::End(_) => None,
        }
    }

    fn row_key(&mut self, list: List, key: &keyboard::Key, shift: bool) -> Option<Task<Message>> {
        if matches!(list, List::Panel(Kind::Needs) | List::Graph) {
            let row = self.tab().needs.as_ref()?.cursor?;
            return match key.as_ref() {
                keyboard::Key::Named(Named::Space) => {
                    self.needs_key(&keyboard::Key::Named(Named::Enter))
                }
                keyboard::Key::Character("b") if list != List::Graph => {
                    Some(self.in_needs(InNeeds::Show(row)))
                }
                _ if shift => None,
                _ => self.needs_key(key),
            };
        }
        let last = self.count_rows(list).checked_sub(1)?;
        let row = self.keyboard.row.min(last);
        let is_draft = list == List::Outline && self.sees_draft();
        if is_draft && let Some(task) = self.draft_key(key, shift, row) {
            return Some(task);
        }
        let to = match key.as_ref() {
            // The buttons are above the entries, and Tab goes on from there.
            keyboard::Key::Named(Named::ArrowUp) if is_draft && row == 0 => {
                self.leave_rows();
                return Some(reach::step(Part::Sidebar, To::First));
            }
            _ if is_draft => row_step(key, row, last)?,
            keyboard::Key::Named(Named::ArrowUp) if shift && list == List::Panel(Kind::Pinned) => {
                self.in_panel(InPanel::Up(row));
                row.saturating_sub(1)
            }
            keyboard::Key::Named(Named::ArrowDown)
                if shift && list == List::Panel(Kind::Pinned) =>
            {
                self.in_panel(InPanel::Down(row));
                (row + 1).min(last)
            }
            keyboard::Key::Named(Named::ArrowLeft) if list == List::Outline => {
                self.fold(row, true)?
            }
            keyboard::Key::Named(Named::ArrowRight) if list == List::Outline => {
                self.fold(row, false)?
            }
            // Nothing is beside a row of the others, and the pages stay where they are.
            keyboard::Key::Named(Named::ArrowLeft | Named::ArrowRight) => row,
            keyboard::Key::Named(Named::Enter | Named::Space) => return self.use_row(list, row),
            keyboard::Key::Named(Named::Delete) => return self.remove_row(list, row),
            keyboard::Key::Character("c") if list == List::Panel(Kind::Corrections) => {
                let (own, why) = self.listed_corrections().get(row).copied()?;
                let made = own.made;
                why?;
                return Some(self.in_corrections(InCorrections::Again(made)));
            }
            keyboard::Key::Character(digit) if list == List::Panel(Kind::Highlights) => {
                let number: usize = digit.parse().ok()?;
                let ink = INKS.get(number.checked_sub(1)?)?;
                self.recolour_row(row, ink.on_white);
                row
            }
            _ => row_step(key, row, last)?,
        };
        self.keyboard.row = to;
        if is_draft && let Some(draft) = &mut self.tab_mut().draft {
            draft.choose(to);
        }
        Some(self.show_row(list, to))
    }

    /// Folds an entry of the outline, or unfolds it. What cannot be folded leads to the entry above
    /// it, and what is open to the first one in it.
    fn fold(&mut self, row: usize, fold: bool) -> Option<usize> {
        let outline = self.tab_mut().outline.as_mut()?;
        let item = *outline.rows().get(row)?;
        let level = outline.item(item)?.level;
        if outline.has_children(item) && outline.is_folded(item) != fold {
            outline.toggle(item);
            return Some(row);
        }
        if !fold {
            return Some(row + usize::from(outline.has_children(item)));
        }
        let mut above = outline.rows()[..row].iter();
        let parent =
            above.rposition(|item| outline.item(*item).is_some_and(|own| own.level < level));
        Some(parent.unwrap_or(row))
    }

    /// What a click on the row does.
    fn use_row(&mut self, list: List, row: usize) -> Option<Task<Message>> {
        let message = match list {
            List::Outline => Message::GoToSection(*self.tab().outline.as_ref()?.rows().get(row)?),
            List::Pages => Message::GoToPage(row),
            List::Panel(Kind::Pinned) => Message::InPanel(InPanel::Go(row)),
            List::Panel(Kind::Highlights) => Message::InList(self.go_to_listed(row)?),
            List::Panel(Kind::Usages) => {
                Message::InUsages(match self.tab().usages.as_ref()?.row(row)? {
                    usages::Row::Mention { number, .. } => InUsages::Go(number),
                    usages::Row::More(_) => InUsages::Doubtful,
                })
            }
            List::Panel(Kind::Corrections) => {
                let made = self.listed_corrections().get(row)?.0.made;
                Message::InCorrections(InCorrections::Go(made))
            }
            List::Panel(Kind::Needs) | List::Graph => return None,
        };
        Some(self.handle(message))
    }

    /// What the cross in the row does.
    fn remove_row(&mut self, list: List, row: usize) -> Option<Task<Message>> {
        let message = match list {
            List::Panel(Kind::Pinned) => Message::InPanel(InPanel::Remove(row)),
            List::Panel(Kind::Highlights) => Message::InList(match self.go_to_listed(row) {
                Some(InList::Go(page, place)) => InList::Remove(page, place),
                _ => InList::Forget(row),
            }),
            List::Panel(Kind::Corrections) => {
                let made = self.listed_corrections().get(row)?.0.made;
                Message::InCorrections(InCorrections::TakeBack(made))
            }
            _ => return None,
        };
        Some(self.handle(message))
    }

    /// Scrolls a list as little as needed to see a row.
    fn show_row(&mut self, list: List, row: usize) -> Task<Message> {
        let style = self.style();
        let height = self.list_height(&style);
        let nearest = |each: f32, offset: f32, height: f32| {
            let top = row as f32 * each;
            needs::scroll_to_show(&[top, top + each], 0, offset, height).unwrap_or(offset)
        };
        match list {
            List::Outline => {
                let (each, height) = (sidebar::row_height(&style), self.outline_height(&style));
                let to = nearest(each, self.tab().list_of_outline(), height);
                *self.tab_mut().list_of_outline_mut() = to;
                self.scroll_sidebar()
            }
            List::Pages => {
                let offset = self.tab().thumbnails_offset;
                let view = self.tab().view.as_ref();
                let rows = view.map(|view| self.thumbnail_row(view));
                let to = rows.and_then(|rows| rows.scroll_to_show(row, offset, height));
                self.tab_mut().thumbnails_offset = to.unwrap_or(offset);
                self.scroll_sidebar()
            }
            List::Panel(Kind::Pinned) => self.show_pin(row),
            List::Panel(Kind::Highlights) => {
                let each = highlight_list::row_height(&style);
                let height = self.rows_height(&style);
                self.tab_mut().list_offset = nearest(each, self.tab().list_offset, height);
                self.scroll_panel()
            }
            List::Panel(Kind::Usages) => {
                let height = usages::rows_height(&style, height);
                let (_, width) = self.side_widths();
                let tab = self.tab();
                let to = tab.ready_index().zip(tab.usages.as_ref());
                let to = to.and_then(|(index, asked)| {
                    let tops = usages::tops(&style, index, asked, width);
                    needs::scroll_to_show(&tops, row, asked.offset, height)
                });
                if let Some((asked, to)) = self.tab_mut().usages.as_mut().zip(to) {
                    asked.offset = to;
                }
                self.scroll_panel()
            }
            List::Panel(Kind::Corrections) => {
                let tab = self.tab();
                let (offset, size) = (tab.corrections_offset, (self.side_widths().1, height));
                let to = tab.ready_index().and_then(|index| {
                    let rows = self.listed_corrections();
                    corrections::scroll_to_show(&style, index, &rows, row, offset, size)
                });
                self.tab_mut().corrections_offset = to.unwrap_or(offset);
                self.scroll_panel()
            }
            List::Panel(Kind::Needs) => self.scroll_needs(),
            List::Graph => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests;
