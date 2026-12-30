//! What the viewer does when the user changes an outline. That goes on in a [`Draft`] beside the outline
//! that is shown, in the view that `editor.rs` draws. What each change makes of the levels is decided in
//! `frakreader_analysis::outline`. Once it is applied, the changed outline belongs to the paper and is
//! kept in its [`Book`](crate::highlights::Book), so that one order of steps undoes everything.

use std::time::Duration;

use frakreader_analysis::TextLayer;
use frakreader_analysis::outline::{self, Edit, end};
use frakreader_model::{Destination, OutlineItem, Point, Target};
use iced::Task;
use iced::keyboard::{self, key::Named};
use iced::widget::operation;

use super::{DocumentId, InSaving, Message, Viewer};
use crate::draft::{Draft, Field};
use crate::drag::Held;
use crate::editor::{self, Drop, FIELD};
use crate::menu::{Act, Of};
use crate::outline::Outline;
use crate::reach::{self, Part};
use crate::selection;
use crate::sidebar;
use crate::tab::Tab;

/// An entry that is to lead to what is seen begins so much higher, in points. The pages get a little wider
/// when the editor closes, and the entry should still be the one that is read then.
const LIFT: f32 = 4.0;

/// What is done in the outline, besides what its menus offer.
#[derive(Clone, Debug)]
pub enum InOutline {
    /// The button went down on an entry.
    Hold(usize),
    /// Something about an entry is to be typed.
    Type(usize, Field),
    Typed(String),
    Enter,
    /// Something was clicked. Says whether the field is still being typed into.
    Clicked(bool),
    Add,
    /// Takes the last change back, or does it again.
    Step(bool),
    /// Shows where the chosen entry leads.
    GoThere,
    /// Lets it lead to what is seen.
    LeadHere,
    Apply,
    Cancel,
    Reload,
}

/// Something about the chosen entry is being typed.
#[derive(Clone, Debug)]
struct Typing {
    id: DocumentId,
    item: usize,
    field: Field,
    typed: String,
}

/// The user wants to change an outline that has not been read yet, perhaps with a new entry.
struct Waiting {
    id: DocumentId,
    new: Option<OutlineItem>,
}

/// What the user is doing to an outline at the moment.
#[derive(Default)]
pub(super) struct Editing {
    typing: Option<Typing>,
    pub held: Option<Held>,
    waiting: Option<Waiting>,
    /// Whether the outline is to go into the PDF as well, while that is being asked.
    pub goes: bool,
}

/// The line of the text at a place in it, and where that begins.
fn line(layer: &TextLayer, char: usize) -> Option<(String, Point)> {
    let range = layer.line(char);
    let areas = layer.areas(range.clone());
    let first = areas.first()?;
    let top = areas.iter().map(|area| area.top).fold(first.top, f32::min);
    let title = OutlineItem::one_line(&layer.text(range));
    let at = Point {
        x: first.left,
        y: top,
    };
    (!title.is_empty()).then_some((title, at))
}

/// The first line that is seen below this height of a page. One that is cut off there counts while at
/// least half of it is in view. In a scan the letters begin above their ink, so nobody sees that they are
/// cut off.
fn first_line(layer: &TextLayer, y: f64) -> Option<(String, Point)> {
    let chars = layer.page().chars.iter().enumerate();
    let mut below: Vec<_> = chars
        .filter(|(_, own)| f64::from(own.bounds.bottom) > y && !own.value.is_whitespace())
        .collect();
    below.sort_by(|(_, a), (_, b)| a.bounds.top.total_cmp(&b.bounds.top));
    below.into_iter().find_map(|(char, _)| {
        // All of the line decides, and not a sign that hangs below it.
        let areas = layer.areas(layer.line(char));
        let top = areas.iter().map(|area| area.top).reduce(f32::min)?;
        let bottom = areas.iter().map(|area| area.bottom).reduce(f32::max)?;
        let is_seen = f64::from(top.midpoint(bottom)) >= y;
        is_seen.then(|| line(layer, char)).flatten()
    })
}

impl Tab {
    /// A new entry for the selected words, or for the line at this point of the window, or else for
    /// the top of what is seen.
    fn new_entry(&self, pointed: Option<(f64, f64)>) -> Option<OutlineItem> {
        let view = self.view.as_ref()?;
        let selected = self
            .selection
            .filter(|own| !own.is_empty())
            .and_then(|own| {
                let mut words = Vec::new();
                let mut first = None;
                for page in own.pages() {
                    let layer = self.text(page)?;
                    let range = own.on_page(page);
                    let area = layer.areas(range.clone()).into_iter().next();
                    first = first.or(area.map(|area| {
                        (
                            page,
                            Point {
                                x: area.left,
                                y: area.top,
                            },
                        )
                    }));
                    words.push(layer.text(range));
                }
                let title = OutlineItem::one_line(&words.join(" "));
                first
                    .filter(|_| !title.is_empty())
                    .map(|(page, at)| (title, page, at))
            });
        let under = || {
            let (x, y) = pointed?;
            let (page, point) = view.point_at(x, y)?;
            let layer = self.text(page)?;
            let (title, at) = line(layer, layer.char_at(point, None)?)?;
            Some((title, page, at))
        };
        let top = || {
            let (page, y) = view.reading_point(0.0);
            let first = self.text(page).and_then(|layer| first_line(layer, y));
            let (title, at) = first.unwrap_or_else(|| {
                let at = Point {
                    x: 0.0,
                    y: y as f32,
                };
                (format!("Page {}", page + 1), at)
            });
            (title, page, at)
        };
        let (title, page, point) = selected.or_else(under).unwrap_or_else(top);
        Some(OutlineItem {
            title,
            level: 0,
            target: Some(Target::Page(Destination {
                page,
                point: Some(point),
                zoom: None,
            })),
        })
    }
}

/// How an outline that is shown in a list is scrolled, after a change. The first row in view that is
/// still there stays where it is.
fn scrolled(
    outline: &mut Outline,
    change: impl FnOnce(&mut Outline),
    edit: &Edit,
    (offset, height, each): (f32, f32, f32),
) -> f32 {
    let first = (offset / each).ceil().max(0.0) as usize;
    let last = ((offset + height) / each) as usize;
    let rows = outline.rows().iter().copied().enumerate();
    let mut seen = rows.skip(first).take(last.saturating_sub(first) + 1);
    let range = edit.range();
    let anchor = seen.find(|(_, item)| !range.contains(item));
    change(outline);
    let anchor = anchor.and_then(|(row, item)| Some((row, outline.row_of(edit.moved(item)?)?)));
    let moved = anchor.map_or(0.0, |(old, new)| (new as f32 - old as f32) * each);
    let most = (outline.rows().len() as f32 * each - height).max(0.0);
    (offset + moved).clamp(0.0, most.max(0.0))
}

impl Viewer {
    // Showing it.

    /// The outline of a paper is another one in its book. All tabs with that paper follow.
    pub(super) fn show_outline(&mut self, id: DocumentId, edit: Option<&Edit>) {
        let style = self.style();
        let (each, height) = (sidebar::row_height(&style), self.outline_height(&style));
        let edited = self.books.get(&id).and_then(|book| book.outline());
        for tab in self.tabs.iter_mut().filter(|tab| tab.id == id) {
            let Some(outline) = &mut tab.outline else {
                continue;
            };
            let found = match edit {
                Some(_) => None,
                None => Edit::between(outline.items(), edited.unwrap_or(outline.own())),
            };
            let change = |outline: &mut Outline| outline.show(edited, edit);
            match edit.or(found.as_ref()) {
                Some(edit) => {
                    let place = (tab.outline_offset, height, each);
                    tab.outline_offset = scrolled(outline, change, edit, place);
                }
                None => change(outline),
            }
        }
    }

    /// The active paper has another outline now. The keyboard stays at its entry, and nothing else moves.
    pub(super) fn outline_changed(&mut self, edit: &Edit) -> Task<Message> {
        let id = self.tab().id;
        let at = self
            .keyboard_in_outline()
            .filter(|_| self.tab().draft.is_none());
        let at = at.and_then(|row| self.tab().outline.as_ref()?.rows().get(row).copied());
        self.show_outline(id, Some(edit));
        self.share(id);
        let to = at.map(|at| edit.moved(at).unwrap_or(edit.about()));
        let row = to.and_then(|to| self.tab().outline.as_ref()?.row_of(to));
        if let Some(row) = row {
            self.set_outline_row(row);
        }
        // It is still the same section, on another row perhaps.
        self.current_row = self.tab().current_row(self.space_above());
        if self.sees_outline() {
            self.scroll_sidebar()
        } else {
            Task::none()
        }
    }

    pub(super) fn sees_outline(&self) -> bool {
        self.sees_sidebar() && self.sidebar.kind == sidebar::Kind::Outline
    }

    /// Whether an entry of the outline that is shown is in view.
    pub(super) fn sees_entry(&self, item: usize) -> bool {
        let style = self.style();
        let (each, height) = (sidebar::row_height(&style), self.outline_height(&style));
        let tab = self.tab();
        let (row, offset) = match (&tab.draft, &tab.outline) {
            (Some(draft), _) => (Some(item), draft.offset),
            (None, outline) => {
                let row = outline.as_ref().and_then(|own| own.row_of(item));
                (row, tab.outline_offset)
            }
        };
        self.sees_outline()
            && row.is_none_or(|row| sidebar::scroll_to_show(row, offset, height, each).is_none())
    }

    // Reaching it.

    /// The entry where the keyboard is.
    pub(super) fn entry_with_keys(&self) -> Option<usize> {
        let row = self.keyboard_in_outline()?;
        if let Some(draft) = &self.tab().draft {
            return draft.at();
        }
        let outline = self.tab().outline.as_ref()?;
        outline.rows().get(row).copied()
    }

    /// Whether the outline is being changed, and is seen.
    pub(crate) fn sees_draft(&self) -> bool {
        self.sees_outline() && self.tab().draft.is_some()
    }

    /// The same, and the keys are for it.
    pub(super) fn draft_has_keys(&self) -> bool {
        self.sees_draft() && self.keyboard.part == Part::Sidebar
    }

    /// What a key does in the outline while it is changed. Nothing if it means nothing there.
    pub(super) fn draft_key(
        &mut self,
        key: &keyboard::Key,
        shift: bool,
        item: usize,
    ) -> Option<Task<Message>> {
        if let Some(act) = Self::act_of_key(key, shift, item) {
            return Some(self.act_on_outline(act));
        }
        Some(match key.as_ref() {
            keyboard::Key::Named(Named::Enter | Named::F2) => self.type_into(item, Field::Title),
            keyboard::Key::Named(Named::Space) => self.in_outline(InOutline::GoThere),
            keyboard::Key::Character("v") => self.in_outline(InOutline::LeadHere),
            _ => return None,
        })
    }

    fn act_of_key(key: &keyboard::Key, shift: bool, item: usize) -> Option<Act> {
        let keyboard::Key::Named(named) = key else {
            return None;
        };
        Some(match (named, shift) {
            (Named::ArrowUp, true) => Act::Up(item),
            (Named::ArrowDown, true) => Act::Down(item),
            (Named::ArrowLeft | Named::Tab, true) => Act::Outdent(item),
            (Named::ArrowRight, true) | (Named::Tab, false) => Act::Indent(item),
            (Named::Delete, true) => Act::DeleteAlone(item),
            (Named::Delete, false) => Act::DeleteAll(item),
            _ => return None,
        })
    }

    /// The upper right corner of a menu: below the row, or below the button at the top.
    pub(super) fn menu_in_outline(&self, of: Of) -> iced::Point {
        let style = self.style();
        let each = sidebar::row_height(&style);
        let tab = self.tab();
        let right = self.side_widths().0 - 8.0;
        let y = match of {
            Of::Entry(item) | Of::AllOfEntry(item) => {
                let (row, offset) = match (&tab.draft, &tab.outline) {
                    (Some(draft), _) => (Some(item), draft.offset),
                    (None, outline) => (
                        outline.as_ref().and_then(|own| own.row_of(item)),
                        tab.outline_offset,
                    ),
                };
                self.top_of_entries() + (row.unwrap_or(0) + 1) as f32 * each - offset
            }
            _ => self.pages_area(self.window_height).y + sidebar::head_height(&style),
        };
        iced::Point::new(right, y)
    }

    // Beginning and ending.

    /// Shows the outline as a list that can be changed, at this entry or at the section that is read.
    pub(super) fn edit_outline(&mut self, item: Option<usize>) -> Task<Message> {
        self.sidebar.shown = true;
        self.sidebar.kind = sidebar::Kind::Outline;
        self.make_room_for_sidebar();
        if self.tab().draft.is_some() {
            return match self.tab().draft.as_ref().and_then(Draft::at) {
                Some(at) => self.choose_entry(item.unwrap_or(at)),
                None => Task::none(),
            };
        }
        let current = || {
            let row = self.tab().current_row(self.space_above())?;
            self.tab().outline.as_ref()?.rows().get(row).copied()
        };
        let at = item.or_else(|| self.entry_with_keys()).or_else(current);
        let from_pages = self.keyboard.part != Part::Sidebar;
        let tab = self.tab_mut();
        let Some(outline) = &tab.outline else {
            // It is read as soon as the sidebar is there.
            let id = tab.id;
            let new = None;
            self.editing.waiting.get_or_insert(Waiting { id, new });
            return Task::none();
        };
        let mut draft = Draft::new(outline.items(), at.unwrap_or(0));
        draft.from_pages = from_pages;
        tab.draft = Some(draft);
        self.choose_entry(at.unwrap_or(0))
    }

    /// Chooses an entry of the draft, gives it the keyboard and brings it into view.
    pub(super) fn choose_entry(&mut self, item: usize) -> Task<Message> {
        if let Some(draft) = &mut self.tab_mut().draft {
            draft.choose(item);
        }
        self.show_chosen_entry()
    }

    fn show_chosen_entry(&mut self) -> Task<Message> {
        let at = self.tab().draft.as_ref().and_then(Draft::at);
        self.keys_to_outline(at.unwrap_or(0));
        self.show_outline_row(at.unwrap_or(0))
    }

    /// The outline is shown again as it is read, and the keyboard is where it was.
    fn end_editing(&mut self) -> Option<Draft> {
        self.editing.typing = None;
        self.editing.held = None;
        let draft = self.tab_mut().draft.take()?;
        if draft.from_pages && self.keyboard.part == Part::Sidebar {
            self.leave_part();
        }
        // It is where it was before, and goes on only when another section is read.
        self.current_row = self.tab().current_row(self.space_above());
        Some(draft)
    }

    /// Makes what the user has changed the outline of the paper, in one step.
    pub(super) fn apply_draft(&mut self) -> Task<Message> {
        drop(self.take_typed());
        if self.tab().outline.is_none() {
            return self.say("The paper is still being opened. Apply the changes in a moment.");
        }
        let Some(draft) = self.end_editing() else {
            return Task::none();
        };
        let Some(outline) = &self.tab().outline else {
            return Task::none();
        };
        let (shown, own) = (outline.items().to_vec(), outline.own().to_vec());
        let was_edited = outline.is_edited();
        let Some(edit) = draft.edit(&shown) else {
            return self.scroll_sidebar();
        };
        let book = self.active_book();
        if draft.items() == own {
            // It is that of the paper again.
            book.replace_outline(&shown, &own, None);
        } else {
            book.change_outline(&shown, edit.clone());
        }
        drop(self.outline_changed(&edit));
        let row = draft.at().and_then(|at| {
            let outline = self.tab().outline.as_ref()?;
            outline.row_of(at)
        });
        let shown = match row {
            Some(row) => {
                if self.keyboard_in_outline().is_some() {
                    self.set_outline_row(row);
                }
                self.show_outline_row(row)
            }
            None => self.scroll_sidebar(),
        };
        Task::batch([shown, self.warn_of_password(was_edited)])
    }

    pub(super) fn drop_draft(&mut self) -> Task<Message> {
        match self.end_editing() {
            Some(_) => self.scroll_sidebar(),
            None => Task::none(),
        }
    }

    /// Esc drops the changes, but if there are any, only when it is pressed twice.
    pub(super) fn leave_draft(&mut self) -> Task<Message> {
        match &mut self.tab_mut().draft {
            Some(draft) if draft.is_changed() && !draft.is_warned => {
                draft.is_warned = true;
                self.say(
                    "The outline has changes that are not applied. Ctrl+Enter applies them, and Esc \
                     once more drops them.",
                )
            }
            _ => self.drop_draft(),
        }
    }

    /// Whether a tab stays open, as changes of its outline would be lost. The second time it does not.
    pub(super) fn keeps_draft(&mut self, tab: usize) -> bool {
        let name = self.tabs[tab].name().to_string();
        let draft = self.tabs[tab].draft.as_mut();
        let Some(draft) = draft.filter(|own| own.is_changed() && !own.is_warned) else {
            return false;
        };
        draft.is_warned = true;
        self.notice = Some(format!(
            "The outline of “{name}” has changes that are not applied. Apply them, or close it once \
             more to drop them."
        ));
        true
    }

    // Changing it.

    /// Changes the draft in one step. Nothing if there is nothing to change.
    fn change_draft(&mut self, edit: Option<Edit>) -> Task<Message> {
        let (Some(edit), Some(draft)) = (edit, &mut self.tab_mut().draft) else {
            return Task::none();
        };
        draft.change(edit);
        self.show_chosen_entry()
    }

    /// Takes back the last change of the draft, or does it again.
    pub(super) fn step_draft(&mut self, again: bool) -> Task<Message> {
        self.editing.typing = None;
        let draft = &mut self.tab_mut().draft;
        if !draft.as_mut().is_some_and(|draft| draft.step(again)) {
            return Task::none();
        }
        self.show_chosen_entry()
    }

    /// What is changed in a paper with a password is not written down anywhere.
    fn warn_of_password(&mut self, was_edited: bool) -> Task<Message> {
        if was_edited || self.tab().password.is_none() {
            return Task::none();
        }
        self.say(
            "This paper has a password, so its outline is not saved. The changes last until the \
             paper is closed, unless you save it into the PDF.",
        )
    }

    pub(super) fn say(&mut self, words: impl Into<String>) -> Task<Message> {
        self.said = Some(words.into());
        self.wait_to_unsay()
    }

    /// Those of its acts that would do nothing now.
    pub(super) fn greyed(&self, acts: &[Act]) -> Vec<Act> {
        let tab = self.tab();
        let Some(outline) = &tab.outline else {
            return Vec::new();
        };
        let items = tab.draft.as_ref().map_or(outline.items(), Draft::items);
        let greyed = |act: &&Act| match act {
            Act::CreateOutline => tab.headings_as_outline().is_none_or(|found| found == items),
            Act::ExpandAll => !outline.can_fold_all(false),
            Act::CollapseAll => !outline.can_fold_all(true),
            Act::BackToPdf => outline.own() == items,
            Act::SaveOutline => items.is_empty() && outline.is_missing(),
            _ => false,
        };
        acts.iter().filter(greyed).copied().collect()
    }

    /// What can be done with the outline, or while it is changed with an entry of it.
    pub(super) fn acts_of_outline(&self, of: Of) -> Vec<Act> {
        let Some(outline) = &self.tab().outline else {
            return Vec::new();
        };
        let item = match of {
            Of::Entry(item) | Of::AllOfEntry(item) => Some(item),
            _ => None,
        };
        let Some(draft) = &self.tab().draft else {
            return vec![
                Act::EditOutline(item),
                Act::CreateOutline,
                Act::ExpandAll,
                Act::CollapseAll,
            ];
        };
        let items = draft.items();
        let mut acts = Vec::new();
        if let Some(item) = item {
            if item >= items.len() {
                return acts;
            }
            acts.extend([Act::Rename(item), Act::AddAfter(item)]);
            let moves = [
                (outline::up(items, item).is_some(), Act::Up(item)),
                (outline::down(items, item).is_some(), Act::Down(item)),
                (outline::indent(items, item).is_some(), Act::Indent(item)),
                (outline::outdent(items, item).is_some(), Act::Outdent(item)),
            ];
            let can = moves.into_iter().filter(|(can, _)| *can);
            acts.extend(can.map(|(_, act)| act));
            if draft.has_children(item) {
                acts.extend([Act::DeleteAll(item), Act::DeleteAlone(item)]);
            } else {
                acts.push(Act::Delete(item));
            }
        }
        if !matches!(of, Of::Entry(_)) {
            acts.push(Act::CreateOutline);
            if !outline.is_inferred() && !outline.is_missing() {
                acts.push(Act::BackToPdf);
            }
            acts.push(Act::SaveOutline);
        }
        acts
    }

    pub(super) fn act_on_outline(&mut self, act: Act) -> Task<Message> {
        match act {
            Act::EditOutline(item) => return self.edit_outline(item),
            Act::ExpandAll => return self.fold_all(false),
            Act::CollapseAll => return self.fold_all(true),
            Act::CreateOutline => return self.create_outline(),
            _ => {}
        }
        let taken = self.take_typed();
        let Some(draft) = &self.tab().draft else {
            return taken;
        };
        let items = draft.items();
        let edit = match act {
            Act::Rename(item) => return self.type_into(item, Field::Title),
            Act::AddAfter(item) => return self.add_entry(Some(item)),
            Act::BackToPdf => return self.back_to_pdf(),
            Act::SaveOutline => return self.save_outline(),
            Act::Up(item) => outline::up(items, item),
            Act::Down(item) => outline::down(items, item),
            Act::Indent(item) => outline::indent(items, item),
            Act::Outdent(item) => outline::outdent(items, item),
            Act::Delete(item) | Act::DeleteAlone(item) => outline::remove(items, item, false),
            Act::DeleteAll(item) => outline::remove(items, item, true),
            _ => return taken,
        };
        if edit.is_none() {
            // The buttons are about it all the same.
            return Task::batch([taken, self.show_chosen_entry()]);
        }
        Task::batch([taken, self.change_draft(edit)])
    }

    /// Folds or unfolds all entries. The section that is read stays in view.
    fn fold_all(&mut self, fold: bool) -> Task<Message> {
        let at = self.entry_with_keys();
        let Some(outline) = &mut self.tab_mut().outline else {
            return Task::none();
        };
        outline.fold_all(fold);
        let row = at.and_then(|at| outline.row_of(at));
        let count = outline.rows().len();
        if let Some(row) = row {
            self.set_outline_row(row);
        }
        self.current_row = None;
        let style = self.style();
        let height = count as f32 * sidebar::row_height(&style);
        let most = (height - self.outline_height(&style)).max(0.0);
        let tab = self.tab_mut();
        tab.outline_offset = tab.outline_offset.min(most);
        self.scroll_sidebar()
    }

    /// Puts the outline that is made from the headings into the draft. It takes the place of the one
    /// that there is only when it is applied.
    fn create_outline(&mut self) -> Task<Message> {
        let Some(found) = self.tab().headings_as_outline() else {
            return Task::none();
        };
        drop(self.take_typed());
        drop(self.edit_outline(None));
        let Some(draft) = &mut self.tab_mut().draft else {
            return Task::none();
        };
        draft.is_inferred |= draft.replace(&found);
        self.show_chosen_entry()
    }

    /// The same with that of the PDF.
    fn back_to_pdf(&mut self) -> Task<Message> {
        let own = self.tab().outline.as_ref().map(|own| own.own().to_vec());
        let (Some(own), Some(draft)) = (own, &mut self.tab_mut().draft) else {
            return Task::none();
        };
        draft.replace(&own);
        draft.is_inferred = false;
        self.show_chosen_entry()
    }

    /// Applies the draft and asks where to save the outline. An inferred one is taken as it is, which is
    /// a change of what the paper brings.
    fn save_outline(&mut self) -> Task<Message> {
        let mut task = self.apply_draft();
        if let Some(outline) = &self.tab().outline
            && !outline.is_edited()
        {
            let items = outline.items().to_vec();
            let book = self.active_book();
            if let Some(edit) = book.replace_outline(&items, &items, Some(items.clone())) {
                task = self.outline_changed(&edit);
            }
        }
        Task::batch([task, self.go_on_saving(InSaving::Ask)])
    }

    // New entries.

    /// Adds an entry behind this one and what is below it, or where it belongs by its place.
    pub(super) fn add_entry(&mut self, after: Option<usize>) -> Task<Message> {
        let taken = self.take_typed();
        let pointed = self.pointed.get().filter(|_| after.is_none());
        let Some(new) = self.tab().new_entry(pointed) else {
            return taken;
        };
        self.pane.offer = false;
        let shown = self.edit_outline(None);
        if self.tab().draft.is_none() {
            let id = self.tab().id;
            self.editing.waiting = Some(Waiting { id, new: Some(new) });
            return taken;
        }
        Task::batch([taken, shown, self.put_entry(new, after)])
    }

    fn put_entry(&mut self, new: OutlineItem, after: Option<usize>) -> Task<Message> {
        let Some(draft) = &self.tab().draft else {
            return Task::none();
        };
        let items = draft.items();
        if items.len() >= OutlineItem::MOST {
            let most = OutlineItem::MOST;
            self.notice = Some(format!("An outline can have {most} entries, and no more."));
            return Task::none();
        }
        let (at, level) = match (after, &new.target) {
            (Some(after), _) => (
                end(items, after),
                items.get(after).map_or(0, |own| own.level),
            ),
            (None, Some(Target::Page(to))) => {
                outline::place_for(items, to.page, to.point.map_or(0.0, |point| point.y))
            }
            _ => (items.len(), 0),
        };
        let edit = outline::add(items, at, OutlineItem { level, ..new });
        let Some(item) = edit.as_ref().map(Edit::about) else {
            return Task::none();
        };
        let task = self.change_draft(edit);
        // Its title is there to be typed over.
        Task::batch([task, self.type_into(item, Field::Title)])
    }

    /// The outline of a paper has been read. Maybe the user has waited to change it.
    pub(super) fn go_on_editing(&mut self) -> Task<Message> {
        let id = self.tab().id;
        if self.tab().outline.is_none() {
            return Task::none();
        }
        let Some(waiting) = self.editing.waiting.take_if(|own| own.id == id) else {
            return Task::none();
        };
        let shown = self.edit_outline(None);
        let added = waiting.new.map(|new| self.put_entry(new, None));
        Task::batch([shown, added.unwrap_or_else(Task::none)])
    }

    // Typing.

    /// What is being typed about an entry of the active tab.
    pub(crate) fn typed_field(&self) -> Option<(usize, Field, &str)> {
        let own = self.editing.typing.as_ref()?;
        let is_here = own.id == self.tab().id && self.tab().draft.is_some();
        is_here.then_some((own.item, own.field, own.typed.as_str()))
    }

    /// Lets the user type something about an entry, and chooses it.
    pub(super) fn type_into(&mut self, item: usize, field: Field) -> Task<Message> {
        let show = self.show_field(item, field);
        if self.editing.typing.is_none() {
            return show;
        }
        show.chain(operation::focus(FIELD))
            .chain(operation::select_all(FIELD))
    }

    /// Shows the field for that, without giving it the keyboard.
    fn show_field(&mut self, item: usize, field: Field) -> Task<Message> {
        drop(self.take_typed());
        let id = self.tab().id;
        let own = self.tab().draft.as_ref();
        let Some(own) = own.and_then(|draft| draft.items().get(item)) else {
            return Task::none();
        };
        let typed = match (field, &own.target) {
            (Field::Title, _) => own.title.clone(),
            (Field::Page, Some(Target::Page(to))) => (to.page + 1).to_string(),
            (Field::Page, _) => String::new(),
            (Field::Height, Some(Target::Page(to))) => {
                format!("{:.0}", to.point.map_or(0.0, |point| point.y))
            }
            // It has no height as long as it has no page.
            (Field::Height, _) => return self.show_field(item, Field::Title),
        };
        self.editing.held = None;
        let show = self.choose_entry(item);
        self.editing.typing = Some(Typing {
            id,
            item,
            field,
            typed,
        });
        show
    }

    /// Leaves the field, and the entry as it was.
    pub(super) fn leave_field(&mut self) -> bool {
        self.editing.typing.take().is_some()
    }

    /// What was typed counts now.
    pub(super) fn take_typed(&mut self) -> Task<Message> {
        // If the tab was left, so was what was typed.
        let id = self.tab().id;
        let own = self.editing.typing.take().filter(|own| own.id == id);
        let Some((own, draft)) = own.zip(self.tab().draft.as_ref()) else {
            return Task::none();
        };
        let items = draft.items();
        let edit = match own.field {
            Field::Title => outline::rename(items, own.item, &own.typed),
            Field::Page | Field::Height => {
                let old = items.get(own.item).and_then(|item| item.target.as_ref());
                match self.typed_target(own.field, own.typed.trim(), old) {
                    Ok(target) => target.and_then(|target| outline::lead(items, own.item, target)),
                    Err(why) => return self.say(why),
                }
            }
        };
        self.change_draft(edit)
    }

    /// Where an entry leads with this number. Nothing if it leads there already, or else why it cannot.
    fn typed_target(
        &self,
        field: Field,
        typed: &str,
        old: Option<&Target>,
    ) -> Result<Option<Target>, String> {
        let Some(view) = self.tab().view.as_ref().filter(|_| !typed.is_empty()) else {
            return Ok(None);
        };
        let pages = view.pages();
        let old = match old {
            Some(Target::Page(to)) => Some(*to),
            _ => None,
        };
        if field == Field::Page {
            let page = typed
                .parse()
                .ok()
                .and_then(|page: usize| page.checked_sub(1));
            return match page.filter(|page| *page < pages) {
                Some(page) if old.is_some_and(|old| old.page == page) => Ok(None),
                // The old height says nothing about another page.
                Some(page) => Ok(Some(Target::Page(Destination {
                    page,
                    point: Some(Point { x: 0.0, y: 0.0 }),
                    zoom: old.and_then(|old| old.zoom),
                }))),
                None => Err(format!(
                    "There is no page “{typed}”. The paper has pages 1 to {pages}."
                )),
            };
        }
        let Some(old) = old else {
            return Ok(None);
        };
        let at = old.point.unwrap_or(Point { x: 0.0, y: 0.0 });
        if format!("{:.0}", at.y) == typed {
            return Ok(None);
        }
        let highest = view
            .known_size(old.page)
            .map_or(f32::MAX, |size| size.height);
        match typed.replace(',', ".").parse::<f32>() {
            Ok(y) if y.is_finite() => Ok(Some(Target::Page(Destination {
                point: Some(Point {
                    y: y.clamp(0.0, highest),
                    ..at
                }),
                ..old
            }))),
            _ => Err(format!("“{typed}” is no height. It is a number of points.")),
        }
    }

    /// A key that the field has not taken for itself. Nothing if what was typed is taken first, and then
    /// the key does what it always does.
    pub(super) fn field_key(
        &mut self,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        let (item, field, _) = self.typed_field()?;
        let with_others = modifiers.control() || modifiers.alt() || modifiers.logo();
        let shift = modifiers.shift();
        Some(match key.as_ref() {
            keyboard::Key::Named(Named::Tab) if !with_others => {
                let act = if shift {
                    Act::Outdent(item)
                } else {
                    Act::Indent(item)
                };
                self.act_while_typing(act, field)
            }
            keyboard::Key::Named(Named::ArrowUp | Named::ArrowDown) if shift && !with_others => {
                let act = if key == &keyboard::Key::Named(Named::ArrowUp) {
                    Act::Up(item)
                } else {
                    Act::Down(item)
                };
                self.act_while_typing(act, field)
            }
            // To the same field of the next entry.
            keyboard::Key::Named(Named::ArrowUp) if !with_others => {
                self.type_into(item.saturating_sub(1), field)
            }
            keyboard::Key::Named(Named::ArrowDown) if !with_others => {
                let last = self.tab().draft.as_ref()?.items().len().saturating_sub(1);
                self.type_into((item + 1).min(last), field)
            }
            keyboard::Key::Named(Named::F2) => self.type_into(item, field.next()),
            keyboard::Key::Named(Named::Enter) if !with_others => self.take_typed(),
            // Iced's text fields do not undo, but the key must not reach the paper.
            keyboard::Key::Character("z") if modifiers.control() => Task::none(),
            keyboard::Key::Named(Named::F3 | Named::F6 | Named::F8 | Named::F9 | Named::Enter) => {
                return None;
            }
            keyboard::Key::Character(_) if with_others => return None,
            keyboard::Key::Named(Named::Tab | Named::PageUp | Named::PageDown) if with_others => {
                return None;
            }
            // Letters belong to the field, wherever the keyboard has gone.
            // So do others, such as Shift alone, which the field does not hear.
            _ => reach::keep(FIELD),
        })
    }

    /// Changes the entry whose title or place is being typed, which goes on after that.
    fn act_while_typing(&mut self, act: Act, field: Field) -> Task<Message> {
        let task = self.act_on_outline(act);
        let at = self.tab().draft.as_ref().and_then(Draft::at);
        let shown = at.map(|at| self.show_field(at, field));
        // The caret stays where it is.
        task.chain(shown.unwrap_or_else(Task::none))
            .chain(reach::keep(FIELD))
    }

    pub(super) fn in_outline(&mut self, action: InOutline) -> Task<Message> {
        match action {
            InOutline::Hold(item) if self.tab().draft.is_some() => {
                self.editing.held = Some(Held::new(item));
            }
            InOutline::Hold(_) | InOutline::Clicked(true) => {}
            InOutline::Type(item, field) => return self.type_into(item, field),
            InOutline::Typed(typed) => {
                if let Some(own) = &mut self.editing.typing {
                    own.typed = typed;
                }
            }
            InOutline::Enter | InOutline::Clicked(false) => return self.take_typed(),
            InOutline::Add => return self.add_entry(None),
            InOutline::Step(again) => {
                drop(self.take_typed());
                return self.step_draft(again);
            }
            InOutline::GoThere => {
                let taken = self.take_typed();
                let draft = self.tab().draft.as_ref();
                let own = draft.and_then(|draft| draft.items()[draft.at()?].target.clone());
                if let Some(target) = own {
                    self.go_to_target(target);
                }
                return taken;
            }
            InOutline::LeadHere => return self.lead_here(),
            InOutline::Apply => return self.apply_draft(),
            InOutline::Cancel => return self.drop_draft(),
            InOutline::Reload => {
                self.editing.typing = None;
                if let Some(draft) = &mut self.tab_mut().draft {
                    draft.reload();
                }
                return self.show_chosen_entry();
            }
        }
        Task::none()
    }

    /// The chosen entry leads to what is seen now.
    fn lead_here(&mut self) -> Task<Message> {
        drop(self.take_typed());
        let space = self.space_above();
        let tab = self.tab();
        let Some((view, draft)) = tab.view.as_ref().zip(tab.draft.as_ref()) else {
            return Task::none();
        };
        let (page, y) = view.reading_point(space);
        let target = Target::Page(Destination {
            page,
            point: Some(Point {
                x: 0.0,
                y: (y as f32 - LIFT).max(0.0),
            }),
            zoom: None,
        });
        let edit = draft
            .at()
            .and_then(|at| outline::lead(draft.items(), at, target));
        self.change_draft(edit)
    }

    /// Something was clicked. If that was not the field, what was typed counts.
    pub(super) fn leave_field_by_click(&self) -> Task<Message> {
        if self.editing.typing.is_none() {
            return Task::none();
        }
        let typing = operation::is_focused(FIELD);
        typing.map(|typing| Message::InOutline(InOutline::Clicked(typing)))
    }

    /// The list was scrolled. Nothing can be typed into an entry that is out of view.
    pub(super) fn leave_field_out_of_view(&mut self) -> Task<Message> {
        match self.typed_field() {
            Some((item, field, _)) if field != Field::Height && !self.sees_entry(item) => {
                // Without going back to it.
                let offset = self.tab().draft.as_ref().map(|draft| draft.offset);
                drop(self.take_typed());
                if let Some((draft, offset)) = self.tab_mut().draft.as_mut().zip(offset) {
                    draft.offset = offset;
                }
                self.scroll_sidebar()
            }
            _ => Task::none(),
        }
    }

    // Dragging.

    /// The first entry is so far below the upper edge of the window, if nothing is scrolled.
    fn top_of_entries(&self) -> f32 {
        let (style, tab) = (self.style(), self.tab());
        let above = if tab.draft.is_some() {
            editor::above(&style)
        } else {
            sidebar::head_height(&style) + sidebar::line_height(&style, tab.outline.as_ref())
        };
        self.pages_area(self.window_height).y + above
    }

    /// Where the entry that is dragged would go.
    pub(crate) fn entry_drop(&self) -> Option<Drop> {
        let held = self.editing.held.filter(|held| held.moving)?;
        let draft = self.tab().draft.as_ref()?;
        let (items, each) = (draft.items(), sidebar::row_height(&self.style()));
        let (item, own) = (held.tab, items.get(held.tab)?);
        if held.at.x > self.side_widths().0 {
            return None;
        }
        let to = (held.at.y - self.top_of_entries() + draft.offset) / each;
        let mut to = (to.round().max(0.0) as usize).min(items.len());
        if (item..=end(items, item)).contains(&to) {
            // It stays, and only its level may be another one.
            to = item;
        }
        let levels = outline::levels_at(items, item, to)?;
        let steps = (held.moved().x / editor::SIDEWAYS).round() as i32;
        let level = i32::from(own.level) + steps;
        let level = level.clamp((*levels.start()).into(), (*levels.end()).into()) as u16;
        Some(Drop { item, to, level })
    }

    /// The button was let go. Nothing if no entry was held.
    pub(super) fn let_go_of_entry(&mut self) -> Option<Task<Message>> {
        let drop = self.entry_drop();
        let held = self.editing.held.take()?;
        let draft = self.tab().draft.as_ref()?;
        Some(match drop {
            Some(Drop { item, to, level }) => {
                let edit = outline::put(draft.items(), item, to, level);
                self.change_draft(edit)
            }
            None if held.moving => Task::none(),
            None => self.type_into(held.tab, Field::Title),
        })
    }

    /// How fast the list moves under an entry that is held at its edge, in logical pixels per second.
    pub(super) fn entry_speed(&self) -> f32 {
        let held = self.editing.held.filter(|held| held.moving);
        let Some((held, draft)) = held.zip(self.tab().draft.as_ref()) else {
            return 0.0;
        };
        let style = self.style();
        let (height, each) = (self.outline_height(&style), sidebar::row_height(&style));
        let most = (draft.items().len() as f32 * each - height).max(0.0);
        let at = held.at.y - self.top_of_entries();
        let speed = selection::scroll_speed(at.into(), height.into()) as f32;
        let stuck = speed < 0.0 && draft.offset <= 0.0 || speed > 0.0 && draft.offset >= most;
        if stuck { 0.0 } else { speed }
    }

    pub(super) fn scroll_held_entry(&mut self, elapsed: Duration) -> Task<Message> {
        let by = self.entry_speed() * elapsed.as_secs_f32();
        if by == 0.0 {
            return Task::none();
        }
        if let Some(draft) = &mut self.tab_mut().draft {
            draft.offset = (draft.offset + by).max(0.0);
        }
        self.scroll_sidebar()
    }
}

#[cfg(test)]
mod tests;
