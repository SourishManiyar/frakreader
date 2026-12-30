//! Dragging a tab: along the row, to put it elsewhere, or onto the pages, to see it together
//! with the tab that is there. An entry of the outline is held in the same way.

use iced::{Point, Rectangle, Vector};

/// How far a tab must be moved before it counts as dragged, not clicked. In logical pixels.
const SLACK: f32 = 6.0;

/// The button went down on a tab, or on an entry of the outline, and is still down.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    pub tab: usize,
    /// Where the cursor was first seen after that.
    from: Option<Point>,
    pub at: Point,
    /// It is being dragged.
    pub moving: bool,
}

impl Held {
    pub fn new(tab: usize) -> Self {
        Self {
            tab,
            from: None,
            at: Point::ORIGIN,
            moving: false,
        }
    }

    pub fn move_to(&mut self, at: Point) {
        self.at = at;
        self.moving |= self.from.get_or_insert(at).distance(at) > SLACK;
    }

    /// How far it is from where it was.
    pub fn moved(&self) -> Vector {
        self.from.map_or(Vector::ZERO, |from| self.at - from)
    }
}

/// What to do with a tab that was dragged along the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Change places with the tab it is joined with.
    Swap,
    /// Take it out, and put it in so that it gets this number. It is joined with none.
    To(usize),
}

/// `slot` is the tab under the cursor, or `count`, the number of tabs, past the last one.
/// Two that are joined stay next to each other: another tab only goes past both of them.
pub fn step(
    tab: usize,
    slot: usize,
    count: usize,
    pair_of: impl Fn(usize) -> Option<(usize, usize)>,
) -> Option<Step> {
    if slot == tab {
        return None;
    }
    if slot >= count {
        // The last tab is there already, unless it is to be taken out of a pair.
        let last = count - 1;
        return (tab != last || pair_of(tab).is_some()).then_some(Step::To(last));
    }
    match pair_of(slot) {
        Some((first, second)) if first == tab || second == tab => Some(Step::Swap),
        Some((_, second)) if slot > tab => (slot == second).then_some(Step::To(second)),
        Some((first, _)) => (slot == first).then_some(Step::To(first)),
        None => Some(Step::To(slot)),
    }
}

/// The half of the pages that a tab would get if it was let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Left,
    Right,
    Above,
    Below,
}

impl Zone {
    /// The half towards the nearest edge.
    pub fn at(point: Point, pages: Rectangle) -> Option<Self> {
        if !pages.contains(point) {
            return None;
        }
        let x = (point.x - pages.x) / pages.width;
        let y = (point.y - pages.y) / pages.height;
        let zones = [
            (x, Self::Left),
            (1.0 - x, Self::Right),
            (y, Self::Above),
            (1.0 - y, Self::Below),
        ];
        let nearest = zones.into_iter().min_by(|(a, _), (b, _)| a.total_cmp(b));
        nearest.map(|(_, zone)| zone)
    }

    pub fn is_first(self) -> bool {
        matches!(self, Self::Left | Self::Above)
    }

    pub fn is_below(self) -> bool {
        matches!(self, Self::Above | Self::Below)
    }

    pub fn part_of(self, pages: Rectangle) -> Rectangle {
        let mut part = pages;
        if self.is_below() {
            part.height /= 2.0;
        } else {
            part.width /= 2.0;
        }
        match self {
            Self::Right => part.x += part.width,
            Self::Below => part.y += part.height,
            Self::Left | Self::Above => {}
        }
        part
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_with_an_unsteady_hand_is_no_drag() {
        let mut held = Held::new(2);
        for x in [100.0, 103.0, 99.0, 105.0] {
            held.move_to(Point::new(x, 20.0));
            assert!(!held.moving);
        }
        held.move_to(Point::new(100.0, 28.0));
        // It stays a drag, also back where it began.
        held.move_to(Point::new(100.0, 20.0));
        assert!(held.moving);
    }

    /// Drags a tab over each slot in turn, and follows where it goes. 2 and 3 are joined.
    #[test]
    fn a_tab_goes_past_two_that_are_joined_but_never_between_them() {
        let pair = |tab| matches!(tab, 2 | 3).then_some((2, 3));
        let step = |tab, slot, pair| super::step(tab, slot, 6, pair);
        assert_eq!(step(0, 0, pair), None);
        assert_eq!(step(0, 1, pair), Some(Step::To(1)));
        assert_eq!(step(1, 2, pair), None);
        assert_eq!(step(1, 3, pair), Some(Step::To(3)));
        assert_eq!(step(5, 3, pair), None);
        assert_eq!(step(5, 2, pair), Some(Step::To(2)));
        // One of them changes sides, or leaves.
        assert_eq!(step(2, 3, pair), Some(Step::Swap));
        assert_eq!(step(3, 2, pair), Some(Step::Swap));
        assert_eq!(step(3, 4, pair), Some(Step::To(4)));
        assert_eq!(step(3, 1, pair), Some(Step::To(1)));
        // Past the end, also if it is the last one.
        let last = |tab| matches!(tab, 4 | 5).then_some((4, 5));
        assert_eq!(super::step(5, 6, 6, last), Some(Step::To(5)));
        assert_eq!(super::step(4, 6, 6, last), Some(Step::To(5)));
        assert_eq!(super::step(0, 6, 6, last), Some(Step::To(5)));
        assert_eq!(super::step(5, 6, 6, pair), None);
    }

    #[test]
    fn a_tab_gets_the_half_towards_the_nearest_edge() {
        let pages = Rectangle {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        let at = |x, y| Zone::at(Point::new(x, y), pages);
        assert_eq!(at(150.0, 300.0), Some(Zone::Left));
        assert_eq!(at(850.0, 400.0), Some(Zone::Right));
        assert_eq!(at(500.0, 80.0), Some(Zone::Above));
        assert_eq!(at(480.0, 600.0), Some(Zone::Below));
        assert_eq!(at(50.0, 300.0), None, "over the sidebar");
        for zone in [Zone::Left, Zone::Right, Zone::Above, Zone::Below] {
            let half = zone.part_of(pages);
            assert_eq!(half.area() * 2.0, pages.area());
            assert_eq!(Zone::at(half.center(), pages), Some(zone));
        }
    }
}
