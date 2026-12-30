//! The line of text that a link leads to.

use frakreader_model::{Char, PageText, Point, Rect};

use crate::lines::union;

/// How far to look below a target, in points. LaTeX puts it a little above the text, and
/// further above a displayed formula.
const BELOW: f32 = 40.0;
/// How far the text may start to the left and right of a target, in points. The label in
/// a list of references is indented.
const LEFT: f32 = 4.0;
const RIGHT: f32 = 24.0;
/// Where to look if nothing is there, as with a formula in the middle of the column.
const FAR_RIGHT: f32 = 250.0;

/// Where the first line of the text at a target is: the start of a theorem or a reference,
/// a heading, or a formula with what stands above and below its signs, but without its
/// number. Nothing if there is no text, as on a scan or above a figure.
pub fn line_at(page: &PageText, target: Point) -> Option<Rect> {
    let is_ink = |c: &Char| {
        !c.value.is_whitespace() && c.bounds.right > c.bounds.left && c.bounds.bottom > c.bounds.top
    };
    let first_within = |right: f32| {
        let near = |c: &Char| {
            let below = middle(&c.bounds) - target.y;
            let beside = c.bounds.left - target.x;
            is_ink(c) && below > 0.0 && below < BELOW && beside > -LEFT && beside < right
        };
        // The highest one, and of those on the same line the first.
        let candidates = page.chars.iter().enumerate().filter(|(_, c)| near(c));
        let height = |c: &Char| middle(&c.bounds);
        let (_, top) = candidates
            .clone()
            .min_by(|(_, a), (_, b)| height(a).total_cmp(&height(b)))?;
        let same_line = height(top) + top.size.max(4.0) / 2.0;
        let line = candidates.clone().filter(|(_, c)| height(c) < same_line);
        let highest = line.min_by(|(_, a), (_, b)| a.bounds.left.total_cmp(&b.bounds.left))?;
        // Unless it is the small upper limit of a sum. The formula starts further left.
        let (_, limit) = highest;
        let formula = candidates.filter(|(_, c)| {
            c.size > 1.2 * limit.size
                && c.bounds.left < limit.bounds.left
                && c.bounds.top < limit.bounds.bottom + 0.5 * c.size
        });
        let leftmost = formula.min_by(|(_, a), (_, b)| a.bounds.left.total_cmp(&b.bounds.left));
        leftmost.or(Some(highest))
    };
    let (first, start) = first_within(RIGHT).or_else(|| first_within(FAR_RIGHT))?;

    // Follow the text from there. It goes on in the order of reading, so that the other
    // column is never next, however narrow the space between them.
    let size = start.size.max(4.0);
    let line = start.bounds;
    let mut bounds = line;
    let shared = |c: &Rect| c.bottom.min(line.bottom) - c.top.max(line.top);
    // Backwards first: the target may be in the middle of a word, as above a table.
    for c in page.chars[..first].iter().rev().filter(|c| is_ink(c)) {
        let gap = bounds.left - c.bounds.right;
        if !(-3.0 * size..1.6 * size).contains(&gap) || shared(&c.bounds) < -0.7 * size {
            break;
        }
        bounds = union(bounds, c.bounds);
    }
    for c in page.chars[first + 1..].iter().filter(|c| is_ink(c)) {
        let c = &c.bounds;
        let gap = c.left - bounds.right;
        let back = -gap > 3.0 * size;
        let enough = if back {
            // The next line, or the lower part of a fraction.
            c.left >= bounds.left - 1.0 && shared(c) > 0.15 * (line.bottom - line.top)
        } else {
            shared(c) > -0.7 * size
        };
        if gap > 1.6 * size || !enough {
            break;
        }
        bounds = union(bounds, *c);
    }
    Some(bounds)
}

fn middle(rect: &Rect) -> f32 {
    (rect.top + rect.bottom) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters 5 wide and 10 high.
    fn page(parts: &[(&str, f32, f32)]) -> PageText {
        let chars = parts.iter().flat_map(|(text, left, top)| {
            text.chars().enumerate().map(move |(i, value)| {
                let left = left + 5.0 * i as f32;
                Char {
                    value,
                    font: 0,
                    size: if *text == "n" { 7.0 } else { 10.0 },
                    bounds: Rect {
                        left,
                        top: *top,
                        right: left + 5.0,
                        bottom: top + 10.0,
                    },
                }
            })
        });
        PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars: chars.collect(),
        }
    }

    fn at(page: &PageText, x: f32, y: f32) -> Option<[f32; 4]> {
        let r = line_at(page, Point { x, y })?;
        Some([r.left, r.top, r.right, r.bottom])
    }

    #[test]
    fn the_first_line_is_found_and_nothing_else() {
        let text = page(&[
            ("before.", 50.0, 88.0),
            ("Lemma 2. All", 50.0, 106.0),
            ("is well.", 50.0, 118.0),
            // The other column, close by and at the same height.
            ("Other text", 115.0, 106.0),
        ]);
        assert_eq!(at(&text, 49.5, 100.0), Some([50.0, 106.0, 110.0, 116.0]));
        assert_eq!(at(&text, 115.0, 100.0), Some([115.0, 106.0, 165.0, 116.0]));
    }

    #[test]
    fn a_reference_starts_at_its_indented_label() {
        let text = page(&[("[1] A. Name", 56.0, 109.0), ("Title.", 71.0, 121.0)]);
        assert_eq!(at(&text, 50.0, 100.0), Some([56.0, 109.0, 111.0, 119.0]));
    }

    #[test]
    fn a_formula_includes_limits_and_fractions_but_not_its_number() {
        let text = page(&[
            ("Sn+T=X", 100.0, 106.0),
            ("n", 125.0, 95.0),
            ("i=1", 122.0, 118.0),
            ("abcdefghij", 137.0, 99.0),
            ("klmnopqrst", 137.0, 113.0),
            ("(1.1)", 270.0, 106.0),
            ("Text", 50.0, 140.0),
        ]);
        assert_eq!(at(&text, 100.0, 90.0), Some([100.0, 95.0, 187.0, 128.0]));
    }

    #[test]
    fn a_formula_in_the_middle_of_the_column_is_found() {
        let text = page(&[("x=y", 180.0, 112.0), ("(2)", 280.0, 112.0)]);
        assert_eq!(at(&text, 50.0, 100.0), Some([180.0, 112.0, 195.0, 122.0]));
    }

    #[test]
    fn a_line_is_marked_from_its_start_even_if_the_target_is_further_right() {
        let text = page(&[("above", 60.0, 86.0), ("Graph", 60.0, 106.0)]);
        assert_eq!(at(&text, 78.0, 100.0), Some([60.0, 106.0, 85.0, 116.0]));
    }

    fn char(value: char, size: f32, [left, top, right, bottom]: [f32; 4]) -> Char {
        Char {
            value,
            font: 0,
            size,
            bounds: Rect {
                left,
                top,
                right,
                bottom,
            },
        }
    }

    fn of(chars: Vec<Char>) -> PageText {
        PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars,
        }
    }

    /// A letter with its middle this far below the target and its left side this far to the
    /// right of it.
    #[test]
    fn a_line_starts_near_the_target() {
        let found = |right: f32, below: f32| {
            let (x, y) = (50.0 + right, 95.0 + below);
            let page = of(vec![char('a', 10.0, [x, y, x + 5.0, y + 10.0])]);
            at(&page, 50.0, 100.0).is_some()
        };
        for (right, below) in [(0.0, 1.0), (0.0, 39.0), (-3.5, 5.0), (240.0, 5.0)] {
            assert!(found(right, below), "{right}, {below}");
        }
        for (right, below) in [(0.0, -1.0), (0.0, 41.0), (-4.5, 5.0), (260.0, 5.0)] {
            assert!(!found(right, below), "{right}, {below}");
        }
        // What is further right only counts if nothing is near.
        let both = page(&[("far", 150.0, 101.0), ("near", 60.0, 112.0)]);
        assert_eq!(at(&both, 50.0, 100.0), Some([60.0, 112.0, 80.0, 122.0]));
    }

    #[test]
    fn what_is_not_drawn_starts_no_line() {
        for empty in [
            char(' ', 10.0, [50.0, 101.0, 55.0, 111.0]),
            char('a', 10.0, [50.0, 101.0, 50.0, 111.0]),
            char('a', 10.0, [50.0, 105.0, 55.0, 105.0]),
        ] {
            let mut page = page(&[("Text", 52.0, 113.0)]);
            page.chars.insert(0, empty);
            assert_eq!(at(&page, 50.0, 100.0), Some([52.0, 113.0, 72.0, 123.0]));
        }
    }

    /// The limit of a sum is higher than the formula, which starts further left.
    #[test]
    fn a_small_limit_leads_to_its_formula() {
        let with = |size: f32, left: f32, top: f32| {
            // The formula is set after its limit, so that the marked line shows which of
            // the two was the start.
            let limit = char('n', size, [70.0, 101.0, 75.0, 108.0]);
            let formula = char('S', 10.0, [left, top, left + 8.0, top + 10.0]);
            let bounds = at(&of(vec![limit, formula]), 50.0, 100.0).unwrap();
            [bounds[0], bounds[1]]
        };
        assert_eq!(with(7.0, 60.0, 106.0), [60.0, 101.0]);
        assert_eq!(
            with(7.0, 60.0, 112.95),
            [60.0, 101.0],
            "as low as it can be"
        );
        assert_eq!(with(7.0, 60.0, 114.0), [70.0, 101.0], "too far below");
    }

    /// Whatever their sizes, the first line counts and not a larger one below it.
    #[test]
    fn small_text_at_the_target_is_not_passed_over() {
        let mut chars = Vec::new();
        for (i, value) in "small".chars().enumerate() {
            let left = 50.0 + 4.0 * i as f32;
            chars.push(char(value, 7.0, [left, 400.0, left + 4.0, 407.0]));
        }
        for (i, value) in "LARGE".chars().enumerate() {
            let left = 50.0 + 8.0 * i as f32;
            chars.push(char(value, 14.0, [left, 416.0, left + 8.0, 430.0]));
        }
        assert_eq!(
            at(&of(chars), 50.0, 395.0),
            Some([50.0, 400.0, 70.0, 407.0])
        );
        // Letters of one line differ a little in height.
        let line = of(vec![
            char('a', 10.0, [50.0, 104.0, 55.0, 110.0]),
            char('"', 10.0, [55.0, 101.0, 60.0, 105.0]),
        ]);
        assert_eq!(at(&line, 50.0, 100.0), Some([50.0, 101.0, 60.0, 110.0]));
    }

    #[test]
    fn a_line_ends_at_wide_spaces_and_other_heights() {
        // A second word after a space this wide, and this much lower.
        let end = |gap: f32, lower: f32| {
            let next = 70.0 + gap;
            let page = page(&[("Word", 50.0, 106.0), ("next", next, 106.0 + lower)]);
            at(&page, 50.0, 100.0).unwrap()[2] - 70.0 > 0.0
        };
        assert!(end(15.0, 0.0) && end(15.0, 16.0) && end(15.0, -16.0));
        assert!(!end(17.0, 0.0) && !end(5.0, 18.0) && !end(5.0, -18.0));
        // The same before the start, which lies in the middle of the line.
        let start = |gap: f32, lower: f32| {
            let left = 80.0 - gap - 20.0;
            let page = page(&[("Word", left, 106.0 + lower), ("next", 80.0, 106.0)]);
            at(&page, 79.0, 100.0).unwrap()[0] < 80.0
        };
        assert!(start(15.0, 0.0) && start(15.0, 16.0));
        assert!(!start(17.0, 0.0) && !start(5.0, 18.0));
    }

    /// The lower half of a fraction starts under the upper one.
    #[test]
    fn going_back_far_means_a_fraction_or_the_next_line() {
        let with = |left: f32, top: f32| {
            let page = page(&[("x=abcdefghij", 50.0, 106.0), ("klm", left, top)]);
            let bounds = at(&page, 50.0, 100.0).unwrap();
            [bounds[0], bounds[3]]
        };
        assert_eq!(
            with(60.0, 112.0),
            [50.0, 122.0],
            "at nearly the same height"
        );
        assert_eq!(with(60.0, 115.0), [50.0, 116.0], "too low");
        assert_eq!(
            with(40.0, 112.0),
            [50.0, 116.0],
            "further left than the line"
        );
        assert_eq!(with(49.5, 112.0), [49.5, 122.0]);
    }

    #[test]
    fn a_page_without_text_there_gives_nothing() {
        assert_eq!(at(&page(&[]), 50.0, 100.0), None);
        let far = page(&[("Text", 50.0, 160.0), ("Text", 400.0, 104.0)]);
        assert_eq!(at(&far, 50.0, 100.0), None);
        assert_eq!(at(&far, f32::NAN, 100.0), None);
    }
}
