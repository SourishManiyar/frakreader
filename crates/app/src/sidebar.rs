//! The sidebar with the outline or the small pages. Only the rows in view become widgets, so
//! that a book with thousands of entries costs no more than a short paper.

use std::ops::Range;

use frakreader_model::Target;
use iced::widget::{button, column, container, mouse_area, row, scrollable, space, text};
use iced::{Center, Element, Fill};

use crate::menu::{InMenu, Of};
use crate::outline::Outline;
use crate::style::{Icon, Named, Style};
use crate::viewer::{InOutline, Message};

pub const ID: &str = "outline";
/// The height of the title, in logical pixels.
const HEAD: f32 = 42.0;
pub const INDENT: f32 = 14.0;
const FOLD: f32 = crate::style::LEAST;
/// How narrow and wide the sidebar may be, and what it always leaves for the pages.
const WIDTHS: (f32, f32) = (NARROWEST, 700.0);
pub const NARROWEST: f32 = 120.0;
const PAGES: f32 = 200.0;

/// What the sidebar shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Outline,
    Pages,
}

#[derive(Clone, Copy, Debug)]
pub struct Sidebar {
    pub shown: bool,
    pub kind: Kind,
    /// In logical pixels, as the user wants it. The window may be too small for that.
    pub width: f32,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            shown: false,
            kind: Kind::Outline,
            width: 260.0,
        }
    }
}

impl Sidebar {
    pub fn drag_to(&mut self, width: f32) {
        if width.is_finite() {
            self.width = width.clamp(WIDTHS.0, WIDTHS.1);
        }
    }

    /// The width in a window that is this wide.
    pub fn width_in(&self, window: f32) -> f32 {
        if self.shown {
            self.width.min(window - PAGES).max(0.0)
        } else {
            0.0
        }
    }
}

pub fn row_height(style: &Style) -> f32 {
    style.row()
}

/// The height of the title, here and in the panel on the other side.
pub fn head_height(style: &Style) -> f32 {
    style.height(HEAD)
}

/// The rows to turn into widgets, with one to spare at each end. Each is `row` high.
pub fn rows_in_view(count: usize, offset: f32, height: f32, row: f32) -> Range<usize> {
    let first = (offset.max(0.0) / row) as usize;
    let end = first + (height / row).ceil() as usize + 2;
    first.saturating_sub(1).min(count)..end.min(count)
}

/// Where to scroll so that this row can be seen, if it cannot. Each is `each` high.
pub fn scroll_to_show(row: usize, offset: f32, height: f32, each: f32) -> Option<f32> {
    let top = row as f32 * each;
    let seen = top >= offset && top + each <= offset + height;
    (!seen).then(|| (top - height / 3.0).max(0.0))
}

/// The space for the list, in a sidebar this high.
pub fn list_height(style: &Style, height: f32) -> f32 {
    height - head_height(style)
}

/// What is said once above the entries, if they are not just those of the PDF.
fn origin(outline: &Outline, is_secret: bool) -> Option<&'static str> {
    match (outline.is_edited(), outline.is_inferred()) {
        (true, _) if is_secret => Some("Edited, not saved"),
        (true, _) => Some("Edited"),
        (_, true) if !outline.is_empty() => Some("Inferred"),
        _ => None,
    }
}

/// The height of the line that says so.
pub fn line_height(style: &Style, outline: Option<&Outline>) -> f32 {
    let has_line = outline.is_some_and(|own| origin(own, false).is_some());
    if has_line { row_height(style) } else { 0.0 }
}

/// The space for the entries of the outline.
pub fn outline_height(style: &Style, outline: Option<&Outline>, height: f32) -> f32 {
    list_height(style, height) - line_height(style, outline)
}

/// What the outline shows.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub outline: Option<&'a Outline>,
    /// Stands there instead of an outline without entries.
    pub note: &'static str,
    /// The rows of the section that is read, and with the keyboard.
    pub current: Option<usize>,
    pub keyboard: Option<usize>,
    /// Changes are not saved, as the paper has a password.
    pub is_secret: bool,
    /// How far the entries are scrolled, and the height of the whole sidebar.
    pub offset: f32,
    pub height: f32,
}

/// The switch at the top and what it has chosen. Beside it is the button for the whole outline.
pub fn view<'a>(
    style: &Style,
    kind: Kind,
    width: f32,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    if width <= 0.0 {
        return space().width(0).into();
    }
    let kinds = [
        (Icon::List, "Outline", Kind::Outline),
        (Icon::Grid, "Pages", Kind::Pages),
    ];
    let kinds = kinds.map(|(icon, name, value)| Named {
        icon,
        name: name.into(),
        value,
        is_small: false,
    });
    let more = (kind == Kind::Outline).then(|| {
        let open = Message::InMenu(InMenu::Open(Of::Outline));
        style.small_button(Icon::More, "The outline (C)", Some(open), false)
    });
    let room = width - 16.0 - style.small_side();
    let head = style.names(kinds.into(), kind, room, Message::ShowInSidebar);
    let head = row![container(head).width(Fill)].push(more).align_y(Center);
    let head = container(head)
        .padding([0, 8])
        .height(head_height(style))
        .align_y(Center);
    container(column![head, content])
        .width(width)
        .height(Fill)
        .clip(true)
        .style(style.filled(style.colours.panel))
        .into()
}

/// The outline: a line about it, and its entries. It is only read here. The [`editor`](crate::editor)
/// changes it. `keys` is the style of what the keyboard reaches with Tab. The entries themselves have
/// keys of their own.
pub fn outline<'a>(style: &Style, keys: &Style, shown: Shown<'a>) -> Element<'a, Message> {
    let Some(outline) = shown.outline else {
        return space().into();
    };
    // Always the same widgets, or the list would lose its place.
    let line: Element<'_, Message> = match origin(outline, shown.is_secret) {
        Some(origin) => container(style.tag(origin))
            .padding([0, 14])
            .center_y(row_height(style))
            .into(),
        None => space().into(),
    };
    if outline.is_empty() {
        let icon = style.icon(Icon::Plus, 14.0);
        let label = row![icon, style.text("Add an entry").size(style.letters(14.0))];
        let label = label.spacing(8).align_y(Center);
        let add = button(container(label).center_y(Fill))
            .on_press(Message::InOutline(InOutline::Add))
            .padding([0, 10])
            .height(style.small_side())
            .style(style.plain(false));
        let words = if outline.is_edited() && !outline.is_missing() {
            "All entries of the outline are deleted."
        } else {
            shown.note
        };
        let note = column![style.note(words), keys.reached(add, true)].spacing(8);
        return column![line, container(note).padding([4, 14])].into();
    }
    let rows = outline.rows();
    let each = row_height(style);
    let seen = outline_height(style, Some(outline), shown.height);
    let made = rows_in_view(rows.len(), shown.offset, seen, each);
    let above = made.start as f32 * each;
    let below = (rows.len() - made.end) as f32 * each;
    let list = column![space().height(above)]
        .extend(made.map(|row| {
            let entry = entry(style, outline, rows[row], shown.current == Some(row));
            style.list_row(entry, shown.keyboard == Some(row))
        }))
        .push(space().height(below))
        .padding([0, 7]);
    let list = scrollable(list)
        .id(ID)
        .width(Fill)
        .height(Fill)
        .on_scroll(|viewport| Message::SidebarScrolled(Kind::Outline, viewport.absolute_offset().y))
        .style(style.scroll());
    column![line, list].into()
}

fn entry<'a>(
    style: &Style,
    outline: &'a Outline,
    item: usize,
    current: bool,
) -> Element<'a, Message> {
    let height = row_height(style);
    let Some(entry) = outline.item(item) else {
        return space().height(height).into();
    };
    let fold: Element<'_, Message> = if outline.has_children(item) {
        let sign = if outline.is_folded(item) {
            Icon::Right
        } else {
            Icon::Down
        };
        button(style.icon(sign, 14.0).height(height).center())
            .on_press(Message::Fold(item))
            .padding(0)
            .width(FOLD)
            .height(height)
            .style(style.plain(false))
            .into()
    } else {
        space().width(FOLD).into()
    };
    let title = style.whole(style.name(entry.title.clone()).width(Fill));
    let mut content = row![container(title).center_y(height)].spacing(8);
    if let Some(Target::Page(target)) = &entry.target {
        let page = text((target.page + 1).to_string()).font(style.font);
        let page = page.size(style.letters(14.0)).color(style.colours.soft);
        content = content.push(page.height(height).align_y(Center));
    }
    let entry_button = button(content)
        .on_press(Message::GoToSection(item))
        .padding([0, 8])
        .width(Fill)
        .height(height)
        .style(style.plain(current));
    let menu = Message::InMenu(InMenu::Open(Of::Entry(item)));
    row![
        space().width(f32::from(entry.level) * INDENT),
        fold,
        mouse_area(entry_button).on_right_press(menu),
    ]
    .height(height)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_in_view_are_made() {
        assert_eq!(rows_in_view(5000, 0.0, 260.0, 26.0), 0..12);
        let rows = rows_in_view(5000, 26_000.0, 260.0, 26.0);
        assert!(rows.contains(&1000) && rows.contains(&1010) && rows.len() < 15);
        // Scrolled past the end, after a part was folded.
        assert_eq!(rows_in_view(3, 26_000.0, 260.0, 26.0), 3..3);
        assert_eq!(rows_in_view(0, 0.0, 260.0, 26.0), 0..0);
        assert_eq!(rows_in_view(9, -5.0, 260.0, 26.0), 0..9);
    }

    #[test]
    fn a_row_out_of_view_is_brought_into_view() {
        assert_eq!(scroll_to_show(3, 0.0, 260.0, 26.0), None);
        for (row, offset) in [(10, 0.0), (100, 0.0), (5, 1000.0)] {
            let to = scroll_to_show(row, offset, 260.0, 26.0).expect("it is not in view");
            assert_eq!(scroll_to_show(row, to, 260.0, 26.0), None);
        }
    }

    #[test]
    fn the_width_stays_sensible() {
        let mut sidebar = Sidebar {
            shown: true,
            ..Sidebar::default()
        };
        sidebar.drag_to(-50.0);
        assert_eq!(sidebar.width_in(1000.0), 120.0);
        sidebar.drag_to(5000.0);
        assert_eq!(sidebar.width_in(1000.0), 700.0);
        // A small window does not change what the user wants.
        assert_eq!(sidebar.width_in(300.0), 100.0);
        assert_eq!(sidebar.width_in(100.0), 0.0);
        sidebar.drag_to(f32::NAN);
        assert_eq!(sidebar.width, 700.0);
    }
}
