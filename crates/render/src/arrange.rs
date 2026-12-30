use std::ops::Range;

use frakreader_model::{PixelSize, Point, Rect, Size};

/// How far pages are turned: this many quarters clockwise. Pages are always rendered as they
/// are, and turned when they are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn(u8);

impl Turn {
    /// Any number of quarter turns, of which only the last four count.
    pub fn new(quarters: u8) -> Self {
        Self(quarters % 4)
    }

    pub fn quarters(self) -> u8 {
        self.0
    }

    pub fn right(self) -> Self {
        Self::new(self.0 + 1)
    }

    pub fn left(self) -> Self {
        Self::new(self.0 + 3)
    }

    /// The size of a turned page, or back from that to the page.
    pub fn size(self, size: Size) -> Size {
        if self.0.is_multiple_of(2) {
            return size;
        }
        Size {
            width: size.height,
            height: size.width,
        }
    }

    pub fn pixels(self, size: PixelSize) -> PixelSize {
        if self.0.is_multiple_of(2) {
            return size;
        }
        PixelSize {
            width: size.height,
            height: size.width,
        }
    }

    /// Where a point of a page is on the turned page. `page` is the size before turning.
    pub fn point(self, (x, y): (f64, f64), page: (f64, f64)) -> (f64, f64) {
        match self.0 {
            0 => (x, y),
            1 => (page.1 - y, x),
            2 => (page.0 - x, page.1 - y),
            _ => (y, page.0 - x),
        }
    }

    /// The way back. `page` is the size before turning here as well.
    pub fn back(self, (x, y): (f64, f64), page: (f64, f64)) -> (f64, f64) {
        match self.0 {
            0 => (x, y),
            1 => (y, page.1 - x),
            2 => (page.0 - x, page.1 - y),
            _ => (page.0 - y, x),
        }
    }

    /// The size before turning of a page that has this size when it is turned.
    pub fn back_size(self, (width, height): (f64, f64)) -> (f64, f64) {
        if self.0.is_multiple_of(2) {
            (width, height)
        } else {
            (height, width)
        }
    }

    pub fn rect(self, rect: &Rect, page: Size) -> Rect {
        let page = (f64::from(page.width), f64::from(page.height));
        let corner = |x: f32, y: f32| self.point((x.into(), y.into()), page);
        let (a, b) = (corner(rect.left, rect.top), corner(rect.right, rect.bottom));
        Rect {
            left: a.0.min(b.0) as f32,
            top: a.1.min(b.1) as f32,
            right: a.0.max(b.0) as f32,
            bottom: a.1.max(b.1) as f32,
        }
    }

    pub fn page_point(self, x: f64, y: f64, page: Size) -> Point {
        let (x, y) = self.back((x, y), (page.width.into(), page.height.into()));
        Point {
            x: x as f32,
            y: y as f32,
        }
    }
}

/// Which pages are beside each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spread {
    #[default]
    Single,
    /// Two and two, from the first page on.
    Pairs,
    /// The same with the first page alone, as in a book with a cover.
    PairsAfterFirst,
}

impl Spread {
    /// The row with this page.
    pub fn row_of(self, page: usize) -> usize {
        match self {
            Self::Single => page,
            Self::Pairs => page / 2,
            Self::PairsAfterFirst => page.div_ceil(2),
        }
    }

    /// The number of rows for so many pages.
    pub fn rows(self, pages: usize) -> usize {
        pages.checked_sub(1).map_or(0, |last| self.row_of(last) + 1)
    }

    /// The pages of a row in a document of so many.
    pub fn pages_of(self, row: usize, pages: usize) -> Range<usize> {
        let (start, end) = match self {
            Self::Single => (row, row + 1),
            Self::Pairs => (2 * row, 2 * row + 2),
            Self::PairsAfterFirst => ((2 * row).saturating_sub(1), 2 * row + 1),
        };
        start.min(pages)..end.min(pages)
    }

    pub fn has_pairs(self) -> bool {
        self != Self::Single
    }
}

/// How the pages of a document are laid out. The reader chooses it for each document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arrangement {
    pub turn: Turn,
    pub spread: Spread,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_point_comes_back_and_four_turns_are_none() {
        let page = (600.0, 800.0);
        let point = (10.0, 20.0);
        let seen: Vec<_> = (0..4).map(|q| Turn::new(q).point(point, page)).collect();
        // The top left corner goes to the top right one first.
        assert_eq!(
            seen,
            [(10.0, 20.0), (780.0, 10.0), (590.0, 780.0), (20.0, 590.0)]
        );
        for quarters in 0..4 {
            let turn = Turn::new(quarters);
            assert_eq!(turn.back(turn.point(point, page), page), point);
            assert_eq!(turn.right().left(), turn);
        }
        assert_eq!(Turn::new(3).right(), Turn::default());
        assert_eq!(Turn::new(255).quarters(), 3);
    }

    #[test]
    fn every_page_is_in_one_row() {
        for spread in [Spread::Single, Spread::Pairs, Spread::PairsAfterFirst] {
            for pages in 0..9 {
                let rows = (0..spread.rows(pages)).map(|row| spread.pages_of(row, pages));
                let rows: Vec<_> = rows.collect();
                assert_eq!(
                    rows.iter().cloned().flatten().collect::<Vec<_>>(),
                    (0..pages).collect::<Vec<_>>()
                );
                for (number, row) in rows.into_iter().enumerate() {
                    assert!(!row.is_empty());
                    assert!(row.into_iter().all(|page| spread.row_of(page) == number));
                }
            }
        }
        assert_eq!(Spread::Pairs.pages_of(1, 9), 2..4);
        assert_eq!(Spread::PairsAfterFirst.pages_of(0, 9), 0..1);
        assert_eq!(Spread::PairsAfterFirst.pages_of(1, 9), 1..3);
    }
}
