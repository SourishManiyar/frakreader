//! The small squares that end proofs. The one of `amsthm` is no letter: four thin bars are
//! drawn. Others are one black area.

use frakreader_model::Rect;

/// How long and how thick the sides are, in points.
const SIDE: std::ops::RangeInclusive<f32> = 3.5..=13.0;
const THIN: f32 = 1.2;
/// Lines that should meet are no further apart than this.
const NEAR: f32 = 0.8;

fn size(area: &Rect) -> (f32, f32) {
    (area.right - area.left, area.bottom - area.top)
}

/// Whether a shape that is drawn may be a square, or one of its sides.
pub fn is_small(area: &Rect) -> bool {
    let (width, height) = size(area);
    let longest = width.max(height);
    longest.is_finite() && SIDE.contains(&longest)
}

/// Whether it can only be a side of one.
pub fn is_bar(area: &Rect) -> bool {
    let (width, height) = size(area);
    width.min(height) < THIN
}

/// The squares among small shapes that are drawn.
pub fn squares(shapes: &[Rect]) -> Vec<Rect> {
    let is_thin = |length: f32| length < THIN;
    let whole = shapes.iter().filter(|shape| {
        let (width, height) = size(shape);
        SIDE.contains(&width) && SIDE.contains(&height) && (0.6..1.7).contains(&(width / height))
    });
    let mut found: Vec<Rect> = whole.copied().collect();
    let upright = |shape: &&Rect| is_thin(size(shape).0);
    let level = |shape: &&Rect| is_thin(size(shape).1);
    for (number, left) in shapes
        .iter()
        .enumerate()
        .filter(|(_, shape)| upright(shape))
    {
        // The sides of one are drawn one after the other.
        let next = shapes[number + 1..].iter().take(4);
        let near = |a: f32, b: f32| (a - b).abs() < NEAR;
        let right = next.filter(upright).find(|right| {
            near(right.top, left.top)
                && near(right.bottom, left.bottom)
                && SIDE.contains(&(right.right - left.left))
        });
        let Some(right) = right else { continue };
        let from = number.saturating_sub(4);
        let joins = |bar: &&Rect| {
            near(bar.left, left.left.min(left.right)) && near(bar.right, right.left)
                || near(bar.left, left.left) && near(bar.right, right.right)
                || near(bar.left, left.right) && near(bar.right, right.left)
        };
        let around = &shapes[from..(number + 6).min(shapes.len())];
        let mut bars = around.iter().filter(level).filter(joins);
        let at_edge = |bar: &Rect| near(bar.top, left.top) || near(bar.bottom, left.bottom);
        if bars.any(at_edge) {
            found.push(Rect {
                left: left.left,
                top: left.top,
                right: right.right,
                bottom: left.bottom,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: f32, top: f32, width: f32, height: f32) -> Rect {
        Rect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    /// As `amsthm` draws it: a side, the upper and the lower one, and the other side.
    fn open(left: f32, top: f32) -> [Rect; 4] {
        [
            area(left, top, 0.4, 6.8),
            area(left + 0.4, top, 6.0, 0.4),
            area(left + 0.4, top + 6.4, 6.0, 0.4),
            area(left + 6.4, top, 0.4, 6.8),
        ]
    }

    #[test]
    fn a_square_of_four_bars_and_a_black_one_are_found() {
        let found = squares(&open(100.0, 50.0));
        assert_eq!(found.len(), 1);
        assert!((found[0].right - 106.8).abs() < 0.01, "{found:?}");
        assert_eq!(squares(&[area(10.0, 10.0, 6.0, 6.0)]).len(), 1);
        let two = [open(100.0, 50.0), open(100.0, 90.0)].concat();
        assert_eq!(squares(&two).len(), 2);
    }

    #[test]
    fn other_lines_are_no_squares() {
        // The bars of a fraction and of a root, and two sides without an end.
        assert!(squares(&[area(10.0, 10.0, 12.0, 0.4), area(30.0, 10.0, 5.0, 0.4)]).is_empty());
        assert!(squares(&[area(10.0, 10.0, 0.4, 7.0), area(17.0, 10.0, 0.4, 7.0)]).is_empty());
        let uneven = [area(10.0, 10.0, 0.4, 7.0), area(17.0, 14.0, 0.4, 7.0)];
        assert!(squares(&uneven).is_empty());
        // Too large, and too flat.
        assert!(squares(&[area(10.0, 10.0, 20.0, 20.0), area(10.0, 10.0, 12.0, 4.0)]).is_empty());
        assert!(!is_small(&area(0.0, 0.0, 200.0, 0.4)) && !is_small(&area(0.0, 0.0, 1.0, 1.0)));
        assert!(!is_small(&area(0.0, 0.0, f32::NAN, f32::INFINITY)));
        assert!(is_small(&area(0.0, 0.0, 0.4, 6.8)));
        assert!(is_bar(&area(0.0, 0.0, 0.4, 6.8)) && !is_bar(&area(0.0, 0.0, 5.0, 5.0)));
    }
}
