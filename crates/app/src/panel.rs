//! The panel on the right with the results that are pinned in a paper, or its highlights
//! (`highlight_list.rs`). Only those in view become widgets and are rendered.

use std::ops::Range;

use iced::widget::{button, column, container, mouse_area, row, scrollable, shader, space, text};
use iced::{Center, Element, Fill, Padding, mouse};

use crate::preview::excerpt::Paper;
use crate::sidebar;
use crate::style::{self, Icon, Named, Style};
use crate::viewer::Message;

pub const ID: &str = "pinned";
/// How narrow and wide it may be, in logical pixels.
const WIDTHS: (f32, f32) = (180.0, 900.0);
/// The height of what is not known yet.
const UNKNOWN: f32 = 90.0;
/// Beside the results, around the paper of each, and between two of them.
const SIDE: f32 = 12.0;
const MARGIN: f32 = 10.0;
const GAP: f32 = 12.0;

/// What is listed in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Pinned,
    Highlights,
    Usages,
    /// What a result depends on.
    Needs,
    /// What the user has put right. At the top it has only a small symbol, as there is no room for a
    /// fifth name. The menu of the toolbar and the word "Corrected" lead to it as well.
    Corrections,
}

impl Kind {
    pub fn next(self) -> Self {
        match self {
            Self::Pinned => Self::Highlights,
            Self::Highlights => Self::Usages,
            Self::Usages => Self::Needs,
            Self::Needs => Self::Corrections,
            Self::Corrections => Self::Pinned,
        }
    }
}

impl Kind {
    pub const ALL: [Self; 5] = [
        Self::Pinned,
        Self::Highlights,
        Self::Usages,
        Self::Needs,
        Self::Corrections,
    ];

    /// "Usages 7", or without a number if there are none.
    fn name(self, count: usize) -> String {
        let name = match self {
            Self::Pinned => "Pinned",
            Self::Highlights => "Highlights",
            Self::Usages => "Usages",
            Self::Needs => "Needs",
            Self::Corrections => "Corrections",
        };
        match count {
            0 => name.to_owned(),
            count => format!("{name} {count}"),
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Pinned => Icon::Pin,
            Self::Highlights => Icon::Marker,
            Self::Usages => Icon::Uses,
            Self::Needs => Icon::Needs,
            Self::Corrections => Icon::Pencil,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub shown: bool,
    pub kind: Kind,
    /// In logical pixels, as the user wants it. The window may be too small for that.
    pub width: f32,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            shown: false,
            kind: Kind::Pinned,
            width: 400.0,
        }
    }
}

impl Panel {
    pub fn drag_to(&mut self, width: f32) {
        if width.is_finite() {
            self.width = width.clamp(WIDTHS.0, WIDTHS.1);
        }
    }

    /// The width where there is so much room for it. It is not shown if that is too little.
    pub fn width_in(&self, room: f32) -> f32 {
        if self.shown && room >= WIDTHS.0 {
            self.width.min(room)
        } else {
            0.0
        }
    }
}

/// What is done with a result in the panel, by its place in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InPanel {
    Go(usize),
    Remove(usize),
    /// Changes places with the one above it.
    Up(usize),
    Down(usize),
}

/// The width for the paper, in a panel this wide.
pub fn paper_width(panel: f32) -> f32 {
    (panel - 2.0 * (SIDE + MARGIN)).max(1.0)
}

/// Where the results are in the list, in logical pixels.
pub struct Rows {
    /// The top of each, and the end of the last one.
    tops: Vec<f32>,
    title: f32,
}

impl Rows {
    /// Given the height of the paper of each, if it is known.
    pub fn new(style: &Style, heights: impl Iterator<Item = Option<f32>>) -> Self {
        let title = style.row();
        let mut tops = vec![0.0];
        let mut top = 0.0;
        for height in heights {
            top += title + height.unwrap_or(UNKNOWN) + 2.0 * MARGIN + GAP;
            tops.push(top);
        }
        Self { tops, title }
    }

    pub fn count(&self) -> usize {
        self.tops.len() - 1
    }

    /// How far a list of this height is scrolled, if it should be scrolled this far.
    pub fn offset(&self, offset: f32, height: f32) -> f32 {
        let end = (self.tops[self.count()] - height).max(0.0);
        offset.clamp(0.0, end)
    }

    /// Those seen in a list of this height that is scrolled this far.
    pub fn in_view(&self, offset: f32, height: f32) -> Range<usize> {
        let offset = self.offset(offset, height);
        let first = self.tops.partition_point(|top| *top <= offset);
        let end = self.tops.partition_point(|top| *top < offset + height);
        let first = first.saturating_sub(1).min(self.count());
        first..end.clamp(first, self.count())
    }

    /// The part of the paper of one that is seen, from its top.
    pub fn part_in_view(&self, index: usize, offset: f32, height: f32) -> (f32, f32) {
        let offset = self.offset(offset, height);
        let paper = self.tops[index] + self.title + MARGIN;
        let end = self.tops[index + 1] - GAP - MARGIN - paper;
        let at = |y: f32| (y - paper).clamp(0.0, end);
        (at(offset), at(offset + height))
    }

    /// Where to scroll so that this one can be seen, if it cannot.
    pub fn scroll_to_show(&self, index: usize, offset: f32, height: f32) -> Option<f32> {
        let offset = self.offset(offset, height);
        let (top, end) = (self.tops[index], self.tops[index + 1]);
        let seen = top >= offset && end - GAP <= offset + height;
        // The beginning matters more than the end.
        let to = if top < offset || end - top > height {
            top
        } else {
            end - height
        };
        (!seen).then(|| self.offset(to, height))
    }
}

/// One result, ready to be drawn.
pub struct Entry {
    pub title: String,
    pub label: Option<&'static str>,
    pub page: usize,
    /// Its paper and the height of that. Nothing until it is known how large it is.
    pub paper: Option<(Paper, f32)>,
}

/// The panel with one of its lists, and with how many entries they have. `below` comes under
/// the list.
pub fn view<'a>(
    style: &Style,
    width: f32,
    kind: Kind,
    counts: [usize; 5],
    list: Element<'a, Message>,
    below: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    if width <= 0.0 {
        return space().width(0).into();
    }
    let kinds = Kind::ALL.into_iter().zip(counts);
    let kinds = kinds.map(|(kind, count)| Named {
        icon: kind.icon(),
        name: kind.name(count),
        value: kind,
        is_small: kind == Kind::Corrections,
    });
    let kinds = kinds.collect();
    let head = style.names(
        kinds,
        kind,
        width - 2.0 * (SIDE - 4.0),
        Message::ShowInPanel,
    );
    let head = container(head)
        .padding([0.0, SIDE - 4.0])
        .height(sidebar::head_height(style))
        .align_y(Center);
    let list = container(list).width(Fill).height(Fill);
    container(column![head, list].push(below))
        .width(width)
        .height(Fill)
        .clip(true)
        .style(style.filled(style.colours.panel))
        .into()
}

/// The pinned results. `entry` gives what belongs to a place in the list.
pub fn pinned<'a>(
    style: &Style,
    rows: &Rows,
    offset: f32,
    height: f32,
    has_text: bool,
    keyboard: Option<usize>,
    entry: impl Fn(usize) -> Entry,
) -> Element<'a, Message> {
    let style = &style.without_keys();
    let count = rows.count();
    if count == 0 {
        let note = if has_text {
            "Nothing is pinned in this paper. Right-click a link, then press the pin in the box that \
             opens."
        } else {
            "Nothing is pinned in this paper. It has no text, so only what its own links lead to can \
             be pinned. It may be a scan."
        };
        container(style.note(note))
            .padding([4.0, SIDE + 2.0])
            .into()
    } else {
        let shown = rows.in_view(offset, height);
        let above = rows.tops[shown.start];
        let below = rows.tops[count] - rows.tops[shown.end];
        let entries = shown.map(|index| {
            let high = rows.tops[index + 1] - rows.tops[index];
            let element = self::entry(style, index, count, rows.title, entry(index));
            container(style.list_row(element, keyboard == Some(index)))
                .height(high)
                .padding(Padding {
                    left: SIDE,
                    right: SIDE,
                    bottom: GAP,
                    top: 0.0,
                })
                .into()
        });
        let list = column![space().height(above)]
            .extend(entries)
            .push(space().height(below));
        scrollable(list.width(Fill))
            .id(ID)
            .width(Fill)
            .height(Fill)
            .on_scroll(|viewport| Message::PanelScrolled(viewport.absolute_offset().y))
            .style(style.scroll())
            .into()
    }
}

fn entry<'a>(
    style: &Style,
    index: usize,
    count: usize,
    height: f32,
    entry: Entry,
) -> Element<'a, Message> {
    let act = |action: InPanel| Message::InPanel(action);
    let small = |icon, hint: &'static str, message| style.small_button(icon, hint, message, false);
    let page = format!("p. {}", entry.page + 1);
    // The name gives way to what stands beside it.
    let word = entry
        .label
        .map_or(0.0, |label| style.tag_width(label) + 10.0);
    let beside = word + style.width_of(&page, 13.0) + 11.0;
    let name = style.name(entry.title).font(style.strong_font());
    let label = entry.label.map(|label| style.tag(label));
    let name = row![style.whole(name.leaving(beside))]
        .push(label)
        .push(style.note(page).wrapping(text::Wrapping::None));
    let name = button(name.spacing(10).align_y(Center).height(height))
        .on_press(act(InPanel::Go(index)))
        .padding([0, 2])
        .width(Fill)
        .height(height)
        .clip(true)
        .style(style.plain(false));
    let up = (index > 0).then_some(act(InPanel::Up(index)));
    let down = (index + 1 < count).then_some(act(InPanel::Down(index)));
    let title = row![
        name,
        small(Icon::Up, "Move it up (Shift+Up)", up),
        small(Icon::Down, "Move it down (Shift+Down)", down),
        small(
            Icon::Trash,
            "Remove it (Delete)",
            Some(act(InPanel::Remove(index)))
        ),
    ];
    let reading = entry.paper.as_ref().map(|(paper, _)| paper.look.reading);
    let content: Element<'_, Message> = match entry.paper {
        Some((paper, height)) => shader(paper).width(Fill).height(height).into(),
        None => space().width(Fill).height(UNKNOWN).into(),
    };
    let colours = style.colours;
    let background = reading.map_or(colours.raised, style::paper);
    let paper = container(content)
        .padding(MARGIN)
        .style(style.sheet(background));
    let paper = mouse_area(paper)
        .on_press(act(InPanel::Go(index)))
        .interaction(mouse::Interaction::Pointer);
    column![title.align_y(Center).height(height), paper].into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    fn rows(heights: &[Option<f32>]) -> Rows {
        let style = Style::new(&Prefs::default(), None);
        Rows::new(&style, heights.iter().copied())
    }

    #[test]
    fn only_those_in_view_are_made() {
        let rows = rows(&[Some(100.0); 40]);
        let each = rows.tops[1];
        assert_eq!(rows.in_view(0.0, 2.5 * each), 0..3);
        assert_eq!(rows.in_view(10.5 * each, 2.0 * each), 10..13);
        // Scrolled past the end, after some were removed.
        assert_eq!(rows.in_view(99.0 * each, 2.0 * each), 38..40);
        assert_eq!(super::tests::rows(&[]).in_view(50.0, 100.0), 0..0);
    }

    #[test]
    fn of_a_long_one_only_a_part_is_seen() {
        let rows = rows(&[Some(100.0), Some(3000.0), None]);
        let paper = rows.tops[1] + rows.title + MARGIN;
        assert_eq!(rows.part_in_view(1, paper + 700.0, 400.0), (700.0, 1100.0));
        assert_eq!(rows.part_in_view(1, 0.0, paper + 50.0), (0.0, 50.0));
        assert_eq!(rows.part_in_view(0, paper + 700.0, 400.0), (100.0, 100.0));
        let end = paper + 3000.0;
        assert_eq!(rows.part_in_view(1, end - 100.0, 150.0), (2900.0, 3000.0));
    }

    #[test]
    fn one_that_is_out_of_view_is_brought_into_view() {
        let rows = rows(&[Some(100.0), Some(100.0), Some(900.0), Some(100.0)]);
        let height = 400.0;
        assert_eq!(rows.scroll_to_show(0, 0.0, height), None);
        assert_eq!(rows.scroll_to_show(1, 0.0, height), None);
        // Too long to be seen whole: its beginning.
        assert_eq!(rows.scroll_to_show(2, 0.0, height), Some(rows.tops[2]));
        let end = rows.tops[4] - height;
        assert_eq!(rows.scroll_to_show(3, 0.0, height), Some(end));
        assert_eq!(rows.scroll_to_show(3, end, height), None);
        assert_eq!(rows.scroll_to_show(0, end, height), Some(0.0));
    }

    #[test]
    fn the_width_stays_sensible() {
        let mut panel = Panel {
            shown: true,
            ..Panel::default()
        };
        assert_eq!(panel.width_in(1000.0), 400.0);
        assert_eq!(panel.width_in(300.0), 300.0);
        assert_eq!(panel.width_in(100.0), 0.0, "too narrow to be of use");
        panel.drag_to(-10.0);
        assert_eq!(panel.width_in(1000.0), 180.0);
        panel.drag_to(f32::NAN);
        assert_eq!(panel.width, 180.0);
        panel.shown = false;
        assert_eq!(panel.width_in(1000.0), 0.0);
    }
}
