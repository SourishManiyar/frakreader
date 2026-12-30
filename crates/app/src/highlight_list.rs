//! The list of all highlights of a paper, in the panel on the right. Only the rows in view
//! become widgets.

use std::ops::Range;

use frakreader_model::Rgb;
use iced::widget::{button, column, container, row, scrollable, space};
use iced::{Center, Color, Element, Fill, Length, Padding, border};

use crate::look::Reading;
use crate::style::{self, INKS, Icon, LEAST, Style};
use crate::viewer::Message;

pub const ID: &str = "highlights";
const SIDE: f32 = 12.0;
/// Of the words of a highlight.
const LONGEST: usize = 160;

/// What was done in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InList {
    /// Goes to a highlight, by its page and place on it.
    Go(usize, usize),
    Remove(usize, usize),
    /// Forgets one that was not found again.
    Forget(usize),
    /// Shows only this colour, or all.
    Only(Option<Rgb>),
}

/// One row, ready to be drawn.
pub struct Row {
    pub colour: Rgb,
    /// Nothing until they are known.
    pub words: Option<String>,
    pub page: usize,
    /// Where it is. Nothing for one that was not found again.
    pub place: Option<(usize, usize)>,
}

/// The rows in a list of this height, with `count` of them, that is scrolled this far.
pub fn in_view(style: &Style, count: usize, offset: f32, height: f32) -> Range<usize> {
    let each = style.two_lines();
    let end = (count as f32 * each - height).max(0.0);
    let offset = offset.clamp(0.0, end);
    let first = (offset / each) as usize;
    let last = ((offset + height) / each).ceil() as usize;
    first.min(count)..last.min(count)
}

pub fn row_height(style: &Style) -> f32 {
    style.two_lines()
}

/// The height of what is above the rows.
pub fn head_height(style: &Style) -> f32 {
    style.head()
}

fn dot<'a>(colour: Color, line: Color, side: f32) -> Element<'a, Message> {
    let dot = container(space().width(side).height(side));
    dot.style(move |_| container::Style {
        border: border::rounded(side / 2.0).width(1).color(line),
        ..container::background(colour)
    })
    .into()
}

/// The first words on one line.
pub fn first_words(words: &str) -> String {
    let mut line = String::new();
    for word in words.split_whitespace() {
        if line.chars().count() > LONGEST {
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    line
}

/// A row of colours, to see only one of them.
fn colours<'a>(style: &Style, reading: Reading, only: Option<Rgb>) -> Element<'a, Message> {
    let side = style.small_side();
    let line = style.colours.soft;
    let choice = |content: Element<'a, Message>, value: Option<Rgb>, width: Length| {
        let beside = if width == Length::Shrink { 7 } else { 5 };
        let press = if only == value { None } else { value };
        let content = container(content).center_y(side).padding([0, beside]);
        let choice = button(content.width(width).align_x(Center))
            .on_press(Message::InList(InList::Only(press)))
            .padding(0)
            .style(style.plain(only == value));
        style.reached(choice, true)
    };
    let all = choice(style.note("All").into(), None, Length::Shrink);
    let inks = INKS.map(|ink| {
        let colour = style::on_paper(ink.on_white, reading);
        choice(
            dot(colour, line, side - 12.0),
            Some(ink.on_white),
            LEAST.into(),
        )
    });
    let all: Vec<Element<'_, Message>> = std::iter::once(all).chain(inks).collect();
    container(row(all).spacing(2).align_y(Center))
        .padding([0.0, SIDE - 4.0])
        .height(head_height(style))
        .align_y(Center)
        .into()
}

/// `found` is the number of rows before those that were not found again. `entry` gives the
/// row with a number.
#[allow(clippy::too_many_arguments)] // what a list is made of
pub fn view<'a>(
    style: &Style,
    reading: Reading,
    count: usize,
    only: Option<Rgb>,
    offset: f32,
    height: f32,
    is_reading: bool,
    has_text: bool,
    keyboard: Option<usize>,
    entry: impl Fn(usize) -> Row,
) -> Element<'a, Message> {
    let content: Element<'_, Message> = if count == 0 {
        let note = match only {
            _ if is_reading => "Looking for highlights…",
            Some(_) => "Nothing is highlighted in this colour.",
            _ if !has_text => {
                "This paper has no text, so nothing can be highlighted in it. It may be a scan."
            }
            None => {
                "Nothing is highlighted in this paper. Select some text, then choose a colour \
                 in the bar beside it, or press H for the colour used last."
            }
        };
        container(style.note(note))
            .padding([4.0, SIDE + 2.0])
            .into()
    } else {
        let each = style.two_lines();
        let shown = in_view(style, count, offset, height);
        let above = shown.start as f32 * each;
        let below = (count - shown.end) as f32 * each;
        let rows = shown.map(|index| {
            let row = self::row_of(&style.without_keys(), reading, index, each, entry(index));
            style.list_row(row, keyboard == Some(index))
        });
        let list = column![space().height(above)]
            .extend(rows)
            .push(space().height(below));
        scrollable(list.width(Fill))
            .id(ID)
            .width(Fill)
            .height(Fill)
            .on_scroll(|viewport| Message::PanelScrolled(viewport.absolute_offset().y))
            .style(style.scroll())
            .into()
    };
    column![colours(style, reading, only), content].into()
}

fn row_of<'a>(
    style: &Style,
    reading: Reading,
    index: usize,
    height: f32,
    entry: Row,
) -> Element<'a, Message> {
    let page = format!("p. {}", entry.page + 1);
    let (page, act) = match entry.place {
        Some((page_of, place)) => (page, Some(InList::Go(page_of, place))),
        None => (format!("{page}, not found in this version"), None),
    };
    let words = match entry.words {
        Some(words) if words.is_empty() => style.small_name("No text"),
        Some(words) => style.name(first_words(&words)),
        None => style.small_name("…"),
    };
    let words = column![style.whole(words), style.small_name(page)];
    let colour = style::on_paper(entry.colour, reading);
    let dot = dot(colour, style.colours.soft, style.size(14.0));
    let content = row![dot, words.width(Fill)].spacing(11).align_y(Center);
    let go = button(container(content).center_y(Fill))
        .on_press_maybe(act.map(Message::InList))
        .padding([0, 6])
        .width(Fill)
        .height(height - 4.0)
        .clip(true)
        .style(style.plain(false));
    let remove = match entry.place {
        Some((page, place)) => InList::Remove(page, place),
        None => InList::Forget(index),
    };
    let remove = Some(Message::InList(remove));
    let remove = style.small_button(Icon::Trash, "Remove it (Delete)", remove, false);
    container(row![go, remove].align_y(Center))
        .height(height)
        .padding(Padding {
            left: SIDE - 6.0,
            right: SIDE,
            ..Padding::ZERO
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    #[test]
    fn only_the_rows_in_view_are_made() {
        let style = Style::new(&Prefs::default(), None);
        let each = style.two_lines();
        let rows = |count, offset: f32| in_view(&style, count, offset * each, 10.0 * each);
        assert_eq!(rows(1000, 0.0), 0..10);
        assert_eq!(rows(1000, 100.5), 100..111);
        // Scrolled past the end, after some were removed.
        assert_eq!(rows(20, 500.0), 10..20);
        assert_eq!(rows(3, 1.0), 0..3);
        assert_eq!(rows(0, 5.0), 0..0);
    }

    #[test]
    fn the_first_words_are_one_short_line() {
        assert_eq!(first_words(" let\nthe  graph "), "let the graph");
        assert!(first_words(&"graph ".repeat(900)).len() < 200);
    }
}
