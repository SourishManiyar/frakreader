//! The pages as small pictures, in the sidebar. They are the low-resolution pages that the
//! tile cache keeps anyway, so most of them are there already. Only those in view become
//! widgets and are rendered.

use std::ops::Range;

use frakreader_model::Size;
use iced::widget::{column, container, mouse_area, scrollable, shader, space};
use iced::{Center, Element, Fill, border, mouse};

use crate::look::Look;
use crate::page::Thumbnail;
use crate::sidebar;
use crate::style::Style;
use crate::viewer::Message;

pub const ID: &str = "thumbnails";
/// Around a picture, for the frame of the current page.
const FRAME: f32 = 4.0;
/// Beside the pictures, together, and the widest that one gets.
const SIDES: f32 = 56.0;
const WIDEST: f32 = 300.0;
/// Between a page number and the next picture.
const GAP: f32 = 10.0;

/// Where the pictures are in the list, in logical pixels.
pub struct Row {
    /// The width of a picture without its frame.
    width: f32,
    /// The height of a page number.
    label: f32,
    /// The top of each page, and the end of the last one.
    tops: Vec<f32>,
}

impl Row {
    /// `sidebar` is its width.
    pub fn new(style: &Style, sidebar: f32, sizes: impl Iterator<Item = Size>) -> Self {
        let width = (sidebar - SIDES).clamp(40.0, WIDEST).round();
        let label = style.height(24.0);
        let mut tops = vec![GAP];
        let mut top = GAP;
        for size in sizes {
            top += high(width, size) + 2.0 * FRAME + label + GAP;
            tops.push(top);
        }
        Self { width, label, tops }
    }

    fn pages(&self) -> usize {
        self.tops.len() - 1
    }

    /// The pages seen in a list of this height that is scrolled this far.
    pub fn in_view(&self, offset: f32, height: f32) -> Range<usize> {
        let first = self.tops.partition_point(|top| *top <= offset.max(0.0));
        let end = self.tops.partition_point(|top| *top < offset + height);
        let first = first.saturating_sub(1).min(self.pages());
        first..end.clamp(first, self.pages())
    }

    /// Where to scroll so that a page can be seen whole, if it cannot.
    pub fn scroll_to_show(&self, page: usize, offset: f32, height: f32) -> Option<f32> {
        let (top, end) = (*self.tops.get(page)?, *self.tops.get(page + 1)?);
        let seen = top >= offset && end - GAP <= offset + height;
        (!seen).then(|| ((top + end - height) / 2.0).max(0.0))
    }
}

/// The height of a picture. A very long page is cut.
fn high(width: f32, size: Size) -> f32 {
    (width * size.height / size.width)
        .clamp(10.0, 3.0 * width)
        .round()
}

/// `picture` gives the small picture of a page for a width and height, as soon as it has
/// been rendered.
pub fn view<'a>(
    style: &Style,
    row: &Row,
    offset: f32,
    height: f32,
    (current, keyboard): (usize, Option<usize>),
    look: Look,
    picture: impl Fn(usize, f32, f32) -> Thumbnail,
) -> Element<'a, Message> {
    let shown = row.in_view(offset, height);
    let above = row.tops[shown.start];
    let below = row.tops[row.pages()] - row.tops[shown.end];
    let (accent, paper) = (style.colours.accent, crate::style::paper(look.reading));
    let pictures = shown.map(|page| {
        let on = page == current;
        let high = row.tops[page + 1] - row.tops[page] - 2.0 * FRAME - row.label - GAP;
        let picture = shader(picture(page, row.width, high))
            .width(row.width)
            .height(high);
        let paper = container(picture).style(style.filled(paper));
        let frame = container(paper)
            .padding(FRAME)
            .style(move |_| container::Style {
                border: border::rounded(4)
                    .width(if on { 3 } else { 0 })
                    .color(accent),
                ..container::Style::default()
            });
        let number = style.note((page + 1).to_string());
        let number = if on { number.color(accent) } else { number };
        let number = container(number).height(row.label).align_y(Center);
        let entry = style.list_row(
            column![frame, number].align_x(Center),
            keyboard == Some(page),
        );
        let entry = mouse_area(entry)
            .on_press(Message::GoToPage(page))
            .interaction(mouse::Interaction::Pointer);
        container(entry)
            .width(Fill)
            .align_x(Center)
            .padding(iced::Padding {
                bottom: GAP,
                ..iced::Padding::ZERO
            })
            .into()
    });
    let list = column![space().height(above)]
        .extend(pictures)
        .push(space().height(below));
    scrollable(list.width(Fill))
        .id(ID)
        .width(Fill)
        .height(Fill)
        .on_scroll(|viewport| {
            Message::SidebarScrolled(sidebar::Kind::Pages, viewport.absolute_offset().y)
        })
        .style(style.scroll())
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    const A4: Size = Size {
        width: 595.0,
        height: 842.0,
    };

    fn row(pages: usize) -> Row {
        let style = Style::new(&Prefs::default(), None);
        let wide = Size {
            width: 842.0,
            height: 595.0,
        };
        let size = |page| if page % 5 == 3 { wide } else { A4 };
        Row::new(&style, 260.0, (0..pages).map(size))
    }

    #[test]
    fn only_pages_in_view_are_shown_and_none_is_missing() {
        let row = row(1000);
        for offset in [0.0, 137.0, 5000.0, 80_000.0, 1e9] {
            let pages = row.in_view(offset, 700.0);
            assert!(pages.len() <= 5, "{pages:?}");
            for page in 0..1000 {
                let seen = row.tops[page + 1] > offset && row.tops[page] < offset + 700.0;
                assert!(!seen || pages.contains(&page), "{page} at {offset}");
            }
        }
        assert_eq!(row.in_view(-50.0, 700.0).start, 0);
        assert_eq!(self::row(0).in_view(0.0, 700.0), 0..0);
    }

    #[test]
    fn a_page_out_of_view_is_brought_into_view() {
        let row = row(50);
        assert_eq!(row.scroll_to_show(0, 0.0, 700.0), None);
        for (page, offset) in [(20, 0.0), (3, 9000.0), (49, 0.0)] {
            let to = row.scroll_to_show(page, offset, 700.0).expect("it is not");
            assert_eq!(row.scroll_to_show(page, to, 700.0), None);
        }
        assert_eq!(row.scroll_to_show(50, 0.0, 700.0), None);
    }

    #[test]
    fn strange_pages_stay_small() {
        let long = Size {
            width: 1.0,
            height: 1e5,
        };
        assert_eq!(high(200.0, long), 600.0);
        let wide = Size {
            width: 1e5,
            height: 1.0,
        };
        assert_eq!(high(200.0, wide), 10.0);
    }
}
