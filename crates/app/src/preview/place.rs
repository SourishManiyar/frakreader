//! Where a preview goes: inside the window, and never over any part of its link.

use iced::{Point, Rectangle, Size};

/// Between the link and the preview, and between the preview and the edge of the window.
const SPACE: f32 = 8.0;
/// How far a preview begins to the left of its link.
const BEFORE: f32 = 28.0;
/// Less than this is not worth looking at, in height and width.
const LEAST: Size = Size::new(180.0, 64.0);

/// Finds the place for a card of this size within `room`. Below the link if it fits there,
/// else above it, else where there is more space, which then cuts it off. In a low window it
/// goes beside the link. Nothing if there is no space anywhere.
pub fn place(room: Rectangle, link: &[Rectangle], card: Size) -> Option<Rectangle> {
    let room = room.shrink(SPACE);
    let whole = link.iter().copied().reduce(|a, b| a.union(&b));
    let Some(whole) = whole else {
        // The link is not in view.
        let size = card.min(room.size());
        let left = room.x + (room.width - size.width) / 2.0;
        return Some(Rectangle::new(Point::new(left, room.y), size));
    };
    let width = card.width.min(room.width);
    let top = whole.y - SPACE;
    let bottom = whole.y + whole.height + SPACE;
    let above = (top.min(room.y + room.height) - room.y).max(0.0);
    let below = (room.y + room.height - bottom.max(room.y)).max(0.0);
    let start = link.iter().map(|part| part.x).fold(f32::INFINITY, f32::min);
    let left = (start - BEFORE).clamp(room.x, room.x + room.width - width);
    let least = LEAST.height.min(card.height);
    let is_below = card.height <= below || card.height > above && below >= above;
    let height = card.height.min(if is_below { below } else { above });
    if height >= least {
        let y = if is_below {
            bottom.max(room.y)
        } else {
            top.min(room.y + room.height) - height
        };
        return Some(Rectangle::new(
            Point::new(left, y),
            Size::new(width, height),
        ));
    }

    // Beside it, where the whole height can be used.
    let before = whole.x - SPACE - room.x;
    let after = room.x + room.width - (whole.x + whole.width + SPACE);
    let width = card.width.min(before.max(after));
    if width < LEAST.width.min(card.width) || room.height < least {
        return None;
    }
    let height = card.height.min(room.height);
    let y = whole.y.clamp(room.y, room.y + room.height - height);
    let x = if after >= before {
        whole.x + whole.width + SPACE
    } else {
        whole.x - SPACE - width
    };
    Some(Rectangle::new(Point::new(x, y), Size::new(width, height)))
}

/// The place for a card about something that is right of `room`: at the right edge, as high up as that.
pub fn before(room: Rectangle, own: Rectangle, card: Size) -> Rectangle {
    let size = card.min(room.shrink(SPACE).size());
    let at = Point::new(room.x + room.width - size.width - SPACE, own.y);
    inside(room, Rectangle::new(at, size))
}

/// The place for a card about a box, where it covers as few others of these as possible: below it,
/// above it, or at a side. Nothing if there is no space for it.
pub fn around(
    room: Rectangle,
    own: Rectangle,
    others: &[Rectangle],
    card: Size,
) -> Option<Rectangle> {
    let below = place(room, &[own], card);
    let size = card.min(room.shrink(SPACE).size());
    let beside = |x: f32| {
        let free = if x < own.x {
            own.x - room.x
        } else {
            room.x + room.width - own.x - own.width
        };
        let is_free = free >= size.width + 2.0 * SPACE;
        let y = own.y + (own.height - size.height) / 2.0;
        is_free.then(|| inside(room, Rectangle::new(Point::new(x, y), size)))
    };
    let above = (own.y - SPACE - size.height >= room.y + SPACE).then(|| {
        let at = Point::new(own.x - BEFORE, own.y - SPACE - size.height);
        inside(room, Rectangle::new(at, size))
    });
    let right = beside(own.x + own.width + SPACE);
    let left = beside(own.x - SPACE - size.width);
    let edges = [room.x + room.width, room.x].map(beside);
    let all = [below, above, right, left, edges[0], edges[1]];
    let covers = |at: &Rectangle| others.iter().filter(|other| at.intersects(other)).count();
    // The first one of the best.
    all.into_iter().flatten().min_by_key(covers)
}

/// How high a card can be whose upper side is at `y`.
pub fn below(room: Rectangle, y: f32) -> f32 {
    let room = room.shrink(SPACE);
    room.height - (y - room.y).clamp(0.0, room.height)
}

/// Keeps something that was moved, or whose window has changed, inside of it.
pub fn inside(room: Rectangle, card: Rectangle) -> Rectangle {
    let room = room.shrink(SPACE);
    let size = Size::new(card.width.min(room.width), card.height.min(room.height));
    Rectangle::new(
        Point::new(
            card.x.clamp(room.x, room.x + room.width - size.width),
            card.y.clamp(room.y, room.y + room.height - size.height),
        ),
        size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    #[test]
    fn about_a_box_it_leaves_its_neighbours_free() {
        let room = rect(0.0, 0.0, 1000.0, 800.0);
        let own = rect(300.0, 300.0, 100.0, 30.0);
        let card = Size::new(400.0, 200.0);
        let free = around(room, own, &[], card).unwrap();
        assert_eq!(
            Some(free),
            place(room, &[own], card),
            "below, as for a link"
        );
        let below = rect(300.0, 400.0, 100.0, 30.0);
        let above = rect(300.0, 200.0, 100.0, 30.0);
        for others in [&[below][..], &[above], &[above, below]] {
            let at = around(room, own, others, card).unwrap();
            assert!(!at.intersects(&own));
            assert!(others.iter().all(|other| !at.intersects(other)));
            assert!(at.x >= SPACE && at.x + at.width <= 1000.0 - SPACE);
        }
        // Too wide to go beside it.
        let card = Size::new(900.0, 200.0);
        let at = around(room, own, &[below], card).unwrap();
        assert!(at.y + at.height <= own.y);
        let small = rect(0.0, 0.0, 50.0, 40.0);
        assert!(around(small, rect(10.0, 10.0, 20.0, 20.0), &[], card).is_none());
    }

    const ROOM: Rectangle = Rectangle {
        x: 260.0,
        y: 100.0,
        width: 1000.0,
        height: 800.0,
    };

    #[test]
    fn below_if_it_fits_else_above_else_where_there_is_more_space() {
        let card = Size::new(600.0, 200.0);
        let at = |y: f32, card: Size| place(ROOM, &[rect(500.0, y, 60.0, 14.0)], card).unwrap();
        assert_eq!(at(300.0, card), rect(472.0, 322.0, 600.0, 200.0));
        assert_eq!(at(800.0, card), rect(472.0, 592.0, 600.0, 200.0));
        let high = Size::new(600.0, 5000.0);
        assert_eq!(at(300.0, high), rect(472.0, 322.0, 600.0, 570.0));
        assert_eq!(at(700.0, high), rect(472.0, 108.0, 600.0, 584.0));
    }

    #[test]
    fn a_low_window_has_it_beside_the_link() {
        let room = rect(0.0, 0.0, 900.0, 100.0);
        let link = rect(500.0, 45.0, 60.0, 14.0);
        let found = place(room, &[link], Size::new(400.0, 300.0)).unwrap();
        assert_eq!(found, rect(92.0, 8.0, 400.0, 84.0));
        assert_eq!(
            place(
                rect(0.0, 0.0, 300.0, 100.0),
                &[rect(100.0, 45.0, 80.0, 14.0)],
                Size::new(400.0, 300.0)
            ),
            None
        );
    }

    /// Any window, any link, any card.
    #[test]
    fn it_stays_in_the_window_and_never_covers_any_part_of_the_link() {
        let mut found = 0;
        for width in [150.0, 430.0, 1000.0, 2500.0] {
            for height in [60.0, 200.0, 700.0, 1400.0] {
                let room = rect(40.0, 90.0, width, height);
                for (x, y) in [
                    (0.0, 0.0),
                    (0.3, 0.5),
                    (0.9, 0.1),
                    (0.95, 0.97),
                    (0.5, 1.02),
                ] {
                    let first = rect(40.0 + x * width, 90.0 + y * height, 70.0, 14.0);
                    let second = rect(50.0, first.y + 16.0, 40.0, 14.0);
                    for link in [vec![first], vec![first, second]] {
                        for card in [Size::new(300.0, 50.0), Size::new(640.0, 900.0)] {
                            let Some(place) = place(room, &link, card) else {
                                assert!(height < 250.0, "{room:?} {link:?}");
                                continue;
                            };
                            found += 1;
                            assert!(place.is_within(&room), "{place:?} in {room:?}");
                            assert!(place.width > 0.0 && place.height > 0.0);
                            for part in &link {
                                assert!(!place.intersects(part), "{place:?} covers {part:?}");
                            }
                        }
                    }
                }
            }
        }
        assert!(found > 200, "{found}");
    }

    #[test]
    fn a_card_that_was_moved_away_comes_back() {
        assert_eq!(
            inside(ROOM, rect(-500.0, 5000.0, 600.0, 200.0)),
            rect(268.0, 692.0, 600.0, 200.0)
        );
        assert_eq!(
            inside(ROOM, rect(300.0, 300.0, 600.0, 200.0)),
            rect(300.0, 300.0, 600.0, 200.0)
        );
        let small = rect(0.0, 0.0, 300.0, 200.0);
        assert!(inside(small, rect(0.0, 0.0, 600.0, 600.0)).is_within(&small));
        // Not even a window without any space is a reason to stop.
        inside(rect(0.0, 0.0, 5.0, 5.0), rect(0.0, 0.0, 600.0, 600.0));
        place(rect(0.0, 0.0, 5.0, 5.0), &[], Size::new(600.0, 600.0));
    }
}
