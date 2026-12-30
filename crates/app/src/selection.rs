//! What is selected in a document, and collecting its text.
//!
//! What belongs to a word or a line, and which column the cursor is in, is decided in
//! `frakreader-analysis`.

use std::collections::BTreeMap;
use std::ops::Range;

use frakreader_analysis::TextLayer;
use frakreader_model::Point;

/// A place between two characters: the page, and the number of the one after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Caret {
    page: usize,
    char: usize,
}

/// What one more step of the cursor adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Character,
    Word,
    Line,
}

impl Unit {
    /// From the number of clicks.
    pub fn of(clicks: u8) -> Self {
        match clicks {
            0 | 1 => Self::Character,
            2 => Self::Word,
            _ => Self::Line,
        }
    }
}

/// From where the button went down to where the cursor is. With words and lines, both ends
/// are ranges, and all of them stays selected in either direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    from: (Caret, Caret),
    to: (Caret, Caret),
    unit: Unit,
    /// The character last under the cursor, which says in which column it is.
    near: Caret,
}

fn unit_at(
    layer: &TextLayer,
    page: usize,
    point: Point,
    unit: Unit,
    near: Option<usize>,
) -> Option<((Caret, Caret), Caret)> {
    let char = layer.char_at(point, near)?;
    let range = match unit {
        Unit::Character => {
            let caret = layer.caret_at(point, near)?;
            caret..caret
        }
        Unit::Word => layer.word(char),
        Unit::Line => layer.line(char),
    };
    let caret = |char| Caret { page, char };
    Some(((caret(range.start), caret(range.end)), caret(char)))
}

impl Selection {
    /// Nothing if the page has no text.
    pub fn start(layer: &TextLayer, page: usize, point: Point, unit: Unit) -> Option<Self> {
        let (here, near) = unit_at(layer, page, point, unit, None)?;
        Some(Self {
            from: here,
            to: here,
            unit,
            near,
        })
    }

    /// The cursor is here now. A page without text changes nothing.
    pub fn extend(&mut self, layer: &TextLayer, page: usize, point: Point) {
        let near = (self.near.page == page).then_some(self.near.char);
        if let Some((here, near)) = unit_at(layer, page, point, self.unit, near) {
            (self.to, self.near) = (here, near);
        }
    }

    fn ends(&self) -> (Caret, Caret) {
        (self.from.0.min(self.to.0), self.from.1.max(self.to.1))
    }

    pub fn is_empty(&self) -> bool {
        let (start, end) = self.ends();
        start == end
    }

    pub fn pages(&self) -> std::ops::RangeInclusive<usize> {
        let (start, end) = self.ends();
        start.page..=end.page
    }

    /// The selected characters of a page. The end may lie beyond its last one.
    pub fn on_page(&self, page: usize) -> Range<usize> {
        let (start, end) = self.ends();
        if !self.pages().contains(&page) {
            return 0..0;
        }
        let from = if page == start.page { start.char } else { 0 };
        let to = if page == end.page {
            end.char
        } else {
            usize::MAX
        };
        from..to
    }
}

/// The text of a selection while it is being put together. Pages that are not in view have
/// to be read first, and are not kept.
#[derive(Debug)]
pub struct Copying {
    selection: Selection,
    pages: BTreeMap<usize, String>,
    /// Only for pasting with the middle button of the mouse.
    pub primary: bool,
}

impl Copying {
    pub fn new(selection: Selection, primary: bool) -> Self {
        Self {
            selection,
            pages: BTreeMap::new(),
            primary,
        }
    }

    pub fn missing(&self) -> impl Iterator<Item = usize> {
        let pages = self.selection.pages();
        pages.filter(|page| !self.pages.contains_key(page))
    }

    /// Takes what is selected on this page.
    pub fn add(&mut self, page: usize, layer: &TextLayer) {
        if self.selection.pages().contains(&page) {
            let text = layer.text(self.selection.on_page(page));
            self.pages.insert(page, text);
        }
    }

    /// The whole text, once every page has been added.
    pub fn finish(&self) -> Option<String> {
        if self.missing().next().is_some() {
            return None;
        }
        let pages = self.pages.values().map(|text| text.trim_end());
        let pages: Vec<&str> = pages.filter(|text| !text.is_empty()).collect();
        Some(pages.join("\n"))
    }
}

/// How fast to scroll while text is being selected, in logical pixels per second. `at` is
/// where the cursor is along a side of this length. Near an edge and beyond it, the page
/// moves, the further the faster.
pub fn scroll_speed(at: f64, length: f64) -> f64 {
    const EDGE: f64 = 24.0;
    const PER_PIXEL: f64 = 14.0;
    const FASTEST: f64 = 3000.0;

    // A very small window has no room for edges.
    let edge = EDGE.min(length / 4.0);
    let beyond = if at < edge {
        at - edge
    } else if at > length - edge {
        at - (length - edge)
    } else {
        0.0
    };
    (beyond * PER_PIXEL).clamp(-FASTEST, FASTEST)
}

#[cfg(test)]
pub mod tests {
    use frakreader_model::{Char, PageText, Rect};

    use super::*;

    /// Lines 12 apart from 100 down, of letters 5 wide from 50 on.
    pub fn page(lines: &[&str]) -> PageText {
        let mut chars = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            for (column, value) in line.chars().chain(['\n']).enumerate() {
                let (left, top) = (50.0 + 5.0 * column as f32, 100.0 + 12.0 * row as f32);
                let width = if value.is_whitespace() { 0.0 } else { 5.0 };
                chars.push(Char {
                    value,
                    font: 0,
                    size: 10.0,
                    bounds: Rect {
                        left,
                        top,
                        right: left + width,
                        bottom: top + 9.0,
                    },
                });
            }
        }
        PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars,
        }
    }

    fn layer() -> TextLayer {
        TextLayer::new(page(&["some words here", "and more below"]))
    }

    fn at(column: f32, row: f32) -> Point {
        Point {
            x: 50.0 + 5.0 * column,
            y: 104.0 + 12.0 * row,
        }
    }

    fn copy(selection: Selection, pages: &[usize]) -> Option<String> {
        let mut copying = Copying::new(selection, false);
        pages.iter().for_each(|page| copying.add(*page, &layer()));
        copying.finish()
    }

    #[test]
    fn letters_words_and_lines_are_selected_in_both_directions() {
        let layer = layer();
        for (unit, expected) in [
            (Unit::Character, ["ords here and m", "e w"]),
            (Unit::Word, ["words here and more", "some words"]),
            (
                Unit::Line,
                ["some words here and more below", "some words here"],
            ),
        ] {
            let start = Selection::start(&layer, 3, at(6.1, 0.0), unit).unwrap();
            for (to, expected) in [(at(5.1, 1.0), expected[0]), (at(3.1, 0.0), expected[1])] {
                let mut selection = start;
                selection.extend(&layer, 3, to);
                assert_eq!(copy(selection, &[3]).unwrap(), expected, "{unit:?}");
            }
        }
        let click = Selection::start(&layer, 3, at(6.1, 0.0), Unit::Character).unwrap();
        assert!(click.is_empty());
    }

    #[test]
    fn a_selection_over_several_pages_waits_for_all_of_them() {
        let layer = layer();
        let mut selection = Selection::start(&layer, 7, at(11.1, 0.0), Unit::Character).unwrap();
        selection.extend(&layer, 5, at(9.1, 1.0));
        assert_eq!(selection.pages(), 5..=7);
        assert_eq!(copy(selection, &[5, 7]), None);
        assert_eq!(
            copy(selection, &[7, 6, 5, 9]).unwrap(),
            "below\nsome words here and more below\nsome words"
        );
        assert_eq!(selection.on_page(4), 0..0);
        assert_eq!(selection.on_page(6), 0..usize::MAX);
    }

    #[test]
    fn the_page_moves_only_near_the_edges_and_faster_beyond_them() {
        let speed = |at| scroll_speed(at, 500.0);
        assert_eq!((speed(100.0), speed(400.0)), (0.0, 0.0));
        assert!(speed(499.0) > 0.0 && speed(560.0) > 2.0 * speed(499.0));
        assert_eq!(speed(-60.0), -speed(560.0));
        assert_eq!(speed(1e9), 3000.0);
        assert_eq!(scroll_speed(5.0, 10.0), 0.0);
    }
}
