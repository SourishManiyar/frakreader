//! Two tabs seen together, beside or below each other. They stay ordinary tabs: the first
//! of them says how it is joined with the one after it.

use frakreader_model::PixelSize;
use frakreader_render::Plan;
use iced::time::Instant;

use crate::page::LinkId;
use crate::preview::Excerpt;
use crate::preview::rules::Hover;
use crate::selection::Copying;
use crate::viewer::highlights::Making;
use crate::viewer::previews::{Needed, Seen};
use crate::{scroll_bar, splitter};

/// The line above the pages, in logical pixels. It is coloured on the side that has the
/// keyboard.
pub const LINE: f32 = 3.0;
/// The bar stays in the middle while it is dragged this near to it, in logical pixels.
const SNAP: f32 = 10.0;
/// How small and large one side can be made.
const SHARES: (f32, f32) = (0.15, 0.85);

/// One of two sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// On the left or above.
    First,
    Second,
}

/// How a tab is joined with the next one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Split {
    /// The next one is below it, not beside it.
    pub below: bool,
    /// The part of the space that belongs to the first.
    share: f32,
}

impl Split {
    pub fn new(below: bool, share: f32) -> Self {
        let share = if share.is_finite() { share } else { 0.5 };
        Self {
            below,
            share: share.clamp(SHARES.0, SHARES.1),
        }
    }

    pub fn share(self) -> f32 {
        self.share
    }

    /// The share after the bar was moved by this much. `room` is what both sides have
    /// together. The middle holds it a little.
    pub fn moved(self, by: f32, room: f32) -> f32 {
        let share = self.share + by / room;
        if ((share - 0.5) * room).abs() <= SNAP {
            0.5
        } else {
            share
        }
    }

    /// The parts of both sides, for a layout that divides space in whole numbers.
    pub fn portions(self) -> [u16; 2] {
        let first = (self.share * 10_000.0).round() as u16;
        [first, 10_000 - first]
    }

    /// The space for the pages of both sides, given that of a single tab in the same window.
    /// It may be a pixel off, as the layout has the last word.
    pub fn sides(self, single: PixelSize, scale: f32) -> [PixelSize; 2] {
        let (width, height) = (single.width as f32 / scale, single.height as f32 / scale);
        let size = |width: f32, height: f32| {
            let side = |length: f32| (length * scale).round().max(0.0) as u32;
            PixelSize {
                width: side(width),
                height: side(height),
            }
        };
        self.portions().map(|portion| {
            let part = f32::from(portion) / 10_000.0;
            if self.below {
                size(width, (height - splitter::WITH_DOTS) * part - LINE)
            } else {
                let room = width + scroll_bar::WIDTH - splitter::WITH_DOTS;
                size(room * part - scroll_bar::WIDTH, height - LINE)
            }
        })
    }

    /// The other way round.
    pub fn single(self, [first, second]: [PixelSize; 2], scale: f32) -> PixelSize {
        let pixels = |length: f32| (length * scale).round() as u32;
        if self.below {
            let between = pixels(2.0 * LINE + splitter::WITH_DOTS);
            PixelSize {
                width: first.width,
                height: first.height + second.height + between,
            }
        } else {
            PixelSize {
                width: first.width + second.width + pixels(scroll_bar::WIDTH + splitter::WITH_DOTS),
                height: first.height + pixels(LINE),
            }
        }
    }
}

/// What goes on in the space for the pages of one tab in view. It is gone when another tab
/// is selected.
#[derive(Default)]
pub struct Pane {
    /// In physical pixels.
    pub bounds: PixelSize,
    pub plan: Plan,
    /// Where a smooth scroll is heading.
    pub glide: Option<f64>,
    /// When the zoom last changed, until it has settled.
    pub zoomed: Option<Instant>,
    /// The link under the cursor.
    pub hovered: Option<LinkId>,
    /// Where the cursor is while text is being selected, and whether it has moved since the
    /// button went down.
    pub drag: Option<((f64, f64), bool)>,
    /// Text that is about to be copied.
    pub copying: Option<Copying>,
    /// Some text was selected and let go, so the colours for highlights are offered.
    pub offer: bool,
    /// The highlight that was clicked: its page and its place on that.
    pub picked: Option<(usize, usize)>,
    /// A highlight for which pages have to be read first.
    pub making: Option<Making>,
    /// The preview of the link under the cursor, and what it shows.
    pub hover: Hover,
    /// Where the box of the graph is in the window that this preview belongs to, if not to a link.
    pub beside: Option<iced::Rectangle>,
    pub excerpt: Option<Excerpt>,
    /// What previews need to be read and rendered.
    pub needed: Needed,
    /// Where the page was, to notice that it moves.
    pub seen: Option<Seen>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_and_what_is_between_them_fill_the_space() {
        let single = PixelSize {
            width: 1486,
            height: 1000,
        };
        for scale in [1.0, 1.25, 2.0] {
            for split in [
                Split::new(false, 0.5),
                Split::new(true, 0.5),
                Split::new(false, 0.3),
                Split::new(true, 0.85),
            ] {
                let back = split.single(split.sides(single, scale), scale);
                let near = |a: u32, b: u32| a.abs_diff(b) <= 2;
                assert!(near(back.width, single.width), "{split:?} {back:?}");
                assert!(near(back.height, single.height), "{split:?} {back:?}");
            }
        }
        let [first, second] = Split::new(false, 0.5).sides(single, 1.0);
        assert_eq!(first, second);
        assert_eq!(first.height, 997);
    }

    /// The bar is drawn in the middle meanwhile, so the cursor gets ahead of it.
    #[test]
    fn the_bar_stops_in_the_middle_and_can_be_moved_on() {
        let mut split = Split::new(false, 0.4);
        let at = |split: Split| split.share() * 1000.0;
        let mut cursor = at(split);
        let mut seen = Vec::new();
        while cursor < 520.0 {
            cursor += 4.0;
            split = Split::new(false, split.moved(cursor - at(split), 1000.0));
            seen.push(at(split).round());
        }
        assert_eq!(seen[..3], [404.0, 408.0, 412.0]);
        assert_eq!(
            seen[21..],
            [
                488.0, 500.0, 500.0, 500.0, 500.0, 500.0, 512.0, 516.0, 520.0
            ]
        );
        assert_eq!(split.moved(-20.0, 1000.0), 0.5, "and from the other side");
    }

    #[test]
    fn no_side_disappears() {
        assert_eq!(Split::new(false, 0.0).share(), 0.15);
        assert_eq!(Split::new(false, 7.0).share(), 0.85);
        assert_eq!(Split::new(false, f32::NAN).share(), 0.5);
        // In a window too small for both.
        let tiny = PixelSize {
            width: 20,
            height: 5,
        };
        let [first, _] = Split::new(false, 0.15).sides(tiny, 1.0);
        assert_eq!(first.width, 0);
    }
}
