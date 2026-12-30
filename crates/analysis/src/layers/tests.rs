use std::time::{Duration, Instant};

use super::*;

const SIZE: (f32, f32) = (100.0, 30.0);

/// The same numbers every time.
pub struct Chance(pub u64);

impl Chance {
    pub fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

fn placed(count: usize, arrows: &[(usize, usize)]) -> Layers {
    checked(&vec![SIZE; count], arrows)
}

/// Whatever was asked for, these are always so.
fn checked(sizes: &[(f32, f32)], arrows: &[(usize, usize)]) -> Layers {
    let found = place(sizes, arrows, &Before::default());
    assert_eq!(
        (found.boxes.len(), found.lines.len()),
        (sizes.len(), arrows.len())
    );
    let faults = faults(sizes, arrows, &found);
    assert_eq!(
        (faults.overlaps, faults.through),
        (0, 0),
        "{sizes:?} {arrows:?}"
    );
    let inside = |spot: &Spot| {
        (-0.1..=found.width + 0.1).contains(&spot.x)
            && (-0.1..=found.height + 0.1).contains(&spot.y)
    };
    for (corner, size) in found.boxes.iter().zip(sizes) {
        let end = Spot {
            x: corner.x + size.0,
            y: corner.y + size.1,
        };
        assert!(inside(corner) && inside(&end), "{found:?}");
    }
    let mut known = std::collections::HashSet::new();
    for (line, arrow) in found.lines.iter().zip(arrows) {
        if arrow.0 == arrow.1 || !known.insert(*arrow) {
            assert!(line.is_empty());
            continue;
        }
        assert!(line.iter().all(inside), "{line:?}");
        // From the edge of one box to that of the other.
        let at_edge = |spot: Spot, of: usize| {
            let (from, size) = (found.boxes[of], sizes[of]);
            let beside = (from.x - 0.1..=from.x + size.0 + 0.1).contains(&spot.x);
            let level = (spot.y - from.y).abs() < 0.1 || (spot.y - from.y - size.1).abs() < 0.1;
            beside && level
        };
        assert!(at_edge(line[0], arrow.0), "{arrow:?} {line:?}");
        assert!(at_edge(line[line.len() - 1], arrow.1), "{arrow:?} {line:?}");
    }
    found
}

fn crossings_of(sizes: &[(f32, f32)], arrows: &[(usize, usize)]) -> usize {
    all_crossings(&checked(sizes, arrows))
}

#[test]
fn what_is_needed_stands_below_what_needs_it() {
    // 0 needs 1 and 3, and 1 needs 2, which needs 3.
    let arrows = [(0, 1), (1, 2), (2, 3), (0, 3)];
    let found = placed(4, &arrows);
    let y: Vec<f32> = found.boxes.iter().map(|spot| spot.y).collect();
    assert!(
        y[0] == 0.0 && y[0] < y[1] && y[1] < y[2] && y[2] < y[3],
        "{y:?}"
    );
    // The long arrow leads around the two boxes between.
    let long = &found.lines[3];
    assert!(long.len() > 4, "{long:?}");
    assert!(long.windows(2).all(|part| part[0].y <= part[1].y));
}

#[test]
fn a_circle_has_one_arrow_that_leads_up() {
    let arrows = [(0, 1), (1, 2), (2, 0)];
    let found = placed(3, &arrows);
    assert_eq!(found.boxes[0].y, 0.0);
    let up = |line: &Vec<Spot>| line[0].y > line[line.len() - 1].y;
    assert_eq!(
        found.lines.iter().map(up).collect::<Vec<_>>(),
        [false, false, true]
    );
    // Two that need each other have two arrows, which do not lie over each other.
    let found = placed(2, &[(0, 1), (1, 0)]);
    let middle = |line: &[Spot]| line[line.len() / 2].x;
    assert!(
        (middle(&found.lines[0]) - middle(&found.lines[1])).abs() > 5.0,
        "{found:?}"
    );
}

#[test]
fn small_and_odd_graphs_are_no_trouble() {
    assert_eq!(place(&[], &[], &Before::default()), Layers::default());
    let one = placed(1, &[(0, 0)]);
    assert_eq!(
        (one.width, one.height, one.boxes[0]),
        (100.0, 30.0, Spot::default())
    );
    // Twice the same, and to boxes that are not there.
    let found = place(
        &[SIZE, SIZE],
        &[(0, 1), (0, 1), (0, 7), (9, 1)],
        &Before::default(),
    );
    let drawn: Vec<bool> = found.lines.iter().map(|line| !line.is_empty()).collect();
    assert_eq!(drawn, [true, false, false, false]);
    // Sizes that make no sense, and boxes apart from each other.
    let found = place(
        &[(f32::NAN, -3.0), (f32::INFINITY, 0.0), SIZE],
        &[(0, 1)],
        &Before::default(),
    );
    assert!(found.width.is_finite() && found.height.is_finite());
    placed(5, &[(1, 2), (3, 4)]);
}

#[test]
fn arrows_that_need_not_cross_do_not() {
    // Pairs that are given crosswise.
    let arrows = [(0, 1), (0, 2), (0, 3), (1, 6), (2, 5), (3, 4)];
    assert_eq!(crossings_of(&[SIZE; 7], &arrows), 0);
    // A tree with three below each.
    let arrows: Vec<(usize, usize)> = (1..40).map(|to| ((to - 1) / 3, to)).collect();
    assert_eq!(crossings_of(&[SIZE; 40], &arrows), 0);
    // Three that all need the same three cross nine times at least.
    let mut arrows = vec![(0, 1), (0, 2), (0, 3)];
    arrows.extend((1..4).flat_map(|from| (4..7).map(move |to| (from, to))));
    assert_eq!(crossings_of(&[SIZE; 7], &arrows), 9);
}

#[test]
fn a_box_stands_in_the_middle_above_those_it_needs() {
    let found = placed(4, &[(0, 1), (0, 2), (0, 3)]);
    let middle = |of: usize| found.boxes[of].x + 50.0;
    assert!(
        (middle(0) - (middle(1) + middle(2) + middle(3)) / 3.0).abs() < 1.0,
        "{found:?}"
    );
    // They are as close to each other as they may be.
    assert!(
        (found.width - 3.0 * 100.0 - 2.0 * BESIDE).abs() < 1.0,
        "{}",
        found.width
    );
}

#[test]
fn boxes_of_different_sizes_share_a_layer() {
    let sizes = [SIZE, (40.0, 60.0), (200.0, 20.0), (80.0, 30.0)];
    let found = checked(&sizes, &[(0, 1), (0, 2), (1, 3), (2, 3)]);
    let middle = |of: usize| found.boxes[of].y + sizes[of].1 / 2.0;
    assert!((middle(1) - middle(2)).abs() < 0.1);
}

/// The sizes of boxes, and arrows.
type Made = (Vec<(f32, f32)>, Vec<(usize, usize)>);

/// A graph in which everything can be reached from 0, now and then with circles.
fn random(chance: &mut Chance) -> Made {
    let count = 1 + chance.next(30);
    let sizes = (0..count).map(|_| {
        (
            30.0 + chance.next(120) as f32,
            16.0 + chance.next(30) as f32,
        )
    });
    let sizes: Vec<(f32, f32)> = sizes.collect();
    let mut arrows: Vec<(usize, usize)> = (1..count).map(|to| (chance.next(to), to)).collect();
    for _ in 0..chance.next(2 * count) {
        let (a, b) = (chance.next(count), chance.next(count));
        // Few of them lead back.
        let back = chance.next(8) == 0;
        arrows.push(if back {
            (a.max(b), a.min(b))
        } else {
            (a.min(b), a.max(b))
        });
    }
    (sizes, arrows)
}

#[test]
fn in_a_thousand_graphs_nothing_lies_over_anything() {
    let mut chance = Chance(41);
    for _ in 0..1000 {
        let (sizes, arrows) = random(&mut chance);
        let found = checked(&sizes, &arrows);
        assert_eq!(
            found,
            place(&sizes, &arrows, &Before::default()),
            "the same every time"
        );
    }
}

#[test]
fn what_was_there_keeps_its_order() {
    let mut chance = Chance(43);
    let (mut same, mut all) = (0, 0);
    let (mut stay, mut boxes) = (0, 0);
    for _ in 0..200 {
        let (sizes, mut arrows) = random(&mut chance);
        let first = place(&sizes, &arrows, &Before::default());
        let middle = |found: &Layers, of: usize| found.boxes[of].x + sizes[of].0 / 2.0;
        if arrows.is_empty() {
            continue;
        }
        let gone = chance.next(arrows.len());
        arrows.remove(gone);
        let mut before = Before {
            boxes: first.places.iter().copied().map(Some).collect(),
            arrows: first.ways.clone(),
        };
        before.arrows.remove(gone);
        let second = place(&sizes, &arrows, &before);
        let found = faults(&sizes, &arrows, &second);
        assert_eq!((found.overlaps, found.through), (0, 0));
        // Nothing takes more room than before, so all of it can stay.
        boxes += sizes.len();
        let by = middle(&second, 0) - middle(&first, 0);
        let stays = |of: &usize| (middle(&second, *of) - middle(&first, *of) - by).abs() < 1.0;
        stay += (0..sizes.len()).filter(stays).count();
        // Two beside each other that are still in one layer.
        for a in 0..sizes.len() {
            for b in 0..a {
                let level = |of: &Layers| {
                    let y = |box_: usize| of.boxes[box_].y + sizes[box_].1 / 2.0;
                    (y(a) - y(b)).abs() < 0.1
                };
                if level(&first) && level(&second) {
                    all += 1;
                    let left = |of: &Layers| middle(of, a) < middle(of, b);
                    same += usize::from(left(&first) == left(&second));
                }
            }
        }
    }
    assert!(all > 1000 && same * 100 > all * 95, "{same} of {all}");
    assert!(stay * 100 > boxes * 97, "{stay} of {boxes}");
}

#[test]
fn what_is_as_near_as_possible_keeps_its_distance() {
    assert_eq!(settle(&[(0.0, 1.0), (50.0, 1.0)], &[10.0]), [0.0, 50.0]);
    // Both want the same place, and one of them more than the other.
    assert_eq!(settle(&[(5.0, 1.0), (5.0, 1.0)], &[10.0]), [0.0, 10.0]);
    assert_eq!(settle(&[(5.0, 1.0), (5.0, 3.0)], &[10.0]), [-2.5, 7.5]);
    // The wrong way round.
    assert_eq!(settle(&[(20.0, 1.0), (0.0, 1.0)], &[10.0]), [5.0, 15.0]);
    assert_eq!(settle(&[], &[]), [0.0; 0]);
}

#[test]
fn faults_are_noticed() {
    let sizes = [(10.0, 10.0); 3];
    let spot = |x: f32, y: f32| Spot { x, y };
    let picture = |boxes: [Spot; 3], lines: Vec<Vec<Spot>>| Layers {
        boxes: boxes.to_vec(),
        lines,
        ..Layers::default()
    };
    let apart = [spot(0.0, 0.0), spot(0.0, 40.0), spot(0.0, 20.0)];
    let through = vec![vec![spot(5.0, 10.0), spot(5.0, 40.0)]];
    let found = faults(&sizes, &[(0, 1)], &picture(apart, through));
    assert_eq!((found.overlaps, found.through), (0, 1));
    let around = vec![vec![spot(12.0, 10.0), spot(12.0, 40.0)]];
    assert_eq!(
        faults(&sizes, &[(0, 1)], &picture(apart, around)).through,
        0
    );
    // Along the edge, and slanting past a corner.
    let edge = vec![vec![spot(10.0, 10.0), spot(10.0, 40.0)]];
    assert_eq!(faults(&sizes, &[(0, 1)], &picture(apart, edge)).through, 0);
    let slanting = vec![vec![spot(8.0, 10.0), spot(30.0, 32.0)]];
    assert_eq!(
        faults(&sizes, &[(0, 1)], &picture(apart, slanting)).through,
        0
    );
    let over = [spot(0.0, 0.0), spot(9.0, 9.0), spot(50.0, 0.0)];
    let lines = vec![
        vec![spot(0.0, 100.0), spot(10.0, 110.0)],
        vec![spot(0.0, 110.0), spot(10.0, 100.0)],
    ];
    let over = picture(over, lines);
    let found = faults(&sizes, &[(0, 1), (1, 0)], &over);
    assert_eq!(
        (found.overlaps, found.through, all_crossings(&over)),
        (1, 0, 1)
    );
}

#[test]
fn a_large_graph_takes_little_time() {
    let mut chance = Chance(47);
    let mut arrows: Vec<(usize, usize)> = (1..300)
        .map(|to| (to - 1 - chance.next(to.min(40)), to))
        .collect();
    while arrows.len() < 900 {
        let to = 1 + chance.next(299);
        arrows.push((to - 1 - chance.next(to.min(60)), to));
    }
    let sizes = vec![SIZE; 300];
    let start = Instant::now();
    let found = place(&sizes, &arrows, &Before::default());
    let took = start.elapsed();
    assert!(found.lines.iter().any(|line| !line.is_empty()));
    // Without optimisation, and beside other tests.
    assert!(took < Duration::from_secs(10), "{took:?}");
}

/// 0 needs 1, 2 and 3 beside each other, 1 needs 4, and 3 needs nothing.
#[test]
fn boxes_and_arrows_are_found_by_place_and_by_key() {
    let (sizes, arrows) = ([SIZE; 5], [(0, 1), (0, 2), (0, 3), (1, 4)]);
    let found = checked(&sizes, &arrows);
    for (number, corner) in found.boxes.iter().enumerate() {
        let inside = Spot {
            x: corner.x + 99.0,
            y: corner.y + 1.0,
        };
        assert_eq!(found.box_at(&sizes, inside), Some(number));
        let below = Spot {
            y: corner.y + 31.0,
            ..inside
        };
        assert_eq!(found.box_at(&sizes, below), None);
    }
    for (number, line) in found.lines.iter().enumerate() {
        let (a, b) = (line[line.len() / 2 - 1], line[line.len() / 2]);
        let beside = |by: f32| Spot {
            x: (a.x + b.x) / 2.0 + by,
            y: (a.y + b.y) / 2.0,
        };
        assert_eq!(found.arrow_at(beside(2.0), 5.0), Some(number));
        assert_eq!(found.arrow_at(beside(4000.0), 5.0), None);
    }
    let next = |from, way| found.next(&sizes, &arrows, from, way);
    let mut row = [1, 2, 3];
    row.sort_by(|a, b| found.boxes[*a].x.total_cmp(&found.boxes[*b].x));
    let [left, middle, right] = row;
    assert_eq!(next(0, Way::Down), Some(middle));
    assert_eq!(next(left, Way::Right), Some(middle));
    assert_eq!(next(right, Way::Left), Some(middle));
    assert_eq!(
        (next(left, Way::Left), next(right, Way::Right)),
        (None, None)
    );
    assert_eq!((next(1, Way::Down), next(4, Way::Up)), (Some(4), Some(1)));
    // Nothing leads on from here, but there is something below.
    assert_eq!(next(3, Way::Down), Some(4));
    assert_eq!(
        (next(0, Way::Up), next(4, Way::Down), next(9, Way::Up)),
        (None, None, None)
    );
}

/// Something new is needed: it finds a place, and the arrow to it leads down.
#[test]
fn what_comes_in_makes_room_for_itself() {
    let arrows = [(0, 1), (0, 2), (1, 3)];
    let first = placed(4, &arrows);
    let mut before = Before {
        boxes: first.places.iter().copied().map(Some).collect(),
        arrows: first.ways.clone(),
    };
    before.boxes.push(None);
    before.arrows.push(Vec::new());
    let sizes = [SIZE; 5];
    let second = place(&sizes, &[(0, 1), (0, 2), (1, 3), (2, 4)], &before);
    assert_eq!(second.places[4].layer, 2);
    for of in 0..4 {
        assert_eq!(second.places[of].layer, first.places[of].layer);
        assert!(
            (second.places[of].x - first.places[of].x).abs() < 1.0,
            "{of}"
        );
    }
    // Lemma 2 needs 1 now, so both have to go down.
    let mut arrows = arrows.to_vec();
    arrows.push((2, 1));
    before.boxes.pop();
    let third = place(&sizes[..4], &arrows, &before);
    let layers: Vec<usize> = third.places.iter().map(|place| place.layer).collect();
    assert_eq!(layers, [0, 2, 1, 3]);
    let found = faults(&sizes[..4], &arrows, &third);
    assert_eq!((found.overlaps, found.through), (0, 0));
}

/// A layer in which nothing is left leaves no hole, and what was elsewhere may be nonsense.
#[test]
fn odd_places_before_are_no_trouble() {
    let was = |layer, x| Some(Was { layer, x });
    let before = Before {
        boxes: vec![was(0, 50.0), was(3, 50.0), was(usize::MAX, f32::NAN), None],
        arrows: vec![vec![Was { layer: 9, x: 5.0 }]],
    };
    let arrows = [(0, 1), (1, 2), (0, 3)];
    let found = place(&[SIZE; 4], &arrows, &before);
    let layers: Vec<usize> = found.places.iter().map(|place| place.layer).collect();
    assert_eq!(layers, [0, 2, 3, 1]);
    assert!(found.width.is_finite() && found.width < 2000.0);
    let wrong = faults(&[SIZE; 4], &arrows, &found);
    assert_eq!((wrong.overlaps, wrong.through), (0, 0));
}

/// The same graph always gives the same picture, and none that is worse than it was: few arrows that
/// cross, short ones, and little space. If the layout is changed on purpose, look at pictures and
/// write down the new numbers.
#[test]
fn pictures_stay_as_good_as_they_are() {
    let mut chance = Chance(97);
    let (mut crossings, mut length, mut area) = (0, 0.0_f64, 0.0_f64);
    let mut places: u64 = 0;
    for _ in 0..150 {
        let (sizes, arrows) = random(&mut chance);
        let found = place(&sizes, &arrows, &Before::default());
        crossings += all_crossings(&found);
        for part in found.lines.iter().flat_map(|line| line.windows(2)) {
            length += f64::from((part[0].x - part[1].x).hypot(part[0].y - part[1].y));
        }
        area += f64::from(found.width) * f64::from(found.height);
        for corner in &found.boxes {
            let at = (corner.x.round() as u64) << 20 | corner.y.round() as u64;
            places = places.wrapping_mul(1_000_003).wrapping_add(at);
        }
    }
    let found = (crossings, length.round(), area.round(), places);
    let known = (2880, 1_016_950.0, 48_295_103.0, 2_492_320_994_986_608_976);
    assert_eq!(found, known);
}

/// Boxes of all sizes: what counts is where their middles are.
#[test]
fn a_key_leads_along_an_arrow_or_to_the_next_layer() {
    let sizes = [
        (40.0, 20.0),
        (200.0, 60.0),
        (20.0, 20.0),
        (60.0, 20.0),
        (20.0, 20.0),
    ];
    let at = [
        (100.0, 0.0),
        (0.0, 50.0),
        (210.0, 70.0),
        (90.0, 200.0),
        (0.0, 200.0),
    ];
    let found = Layers {
        boxes: at.map(|(x, y)| Spot { x, y }).into(),
        ..Layers::default()
    };
    let arrows = [(0, 2), (0, 3), (4, 0)];
    let to = |from, way| found.next(&sizes, &arrows, from, way);
    // To the nearest one that it needs, not to the one that is only near, nor against an arrow.
    assert_eq!(to(0, Way::Down), Some(2));
    assert_eq!(to(3, Way::Up), Some(0));
    assert_eq!(to(4, Way::Up), Some(0));
    // Without an arrow to the next layer, and there to the nearest one.
    assert_eq!(to(1, Way::Up), Some(0));
    assert_eq!(to(1, Way::Down), Some(3));
    assert_eq!(to(2, Way::Down), Some(3));
    assert_eq!((to(1, Way::Right), to(2, Way::Left)), (Some(2), Some(1)));
    assert_eq!((to(3, Way::Left), to(4, Way::Right)), (Some(4), Some(3)));
    assert_eq!((to(0, Way::Up), to(0, Way::Left)), (None, None));
    assert_eq!((to(1, Way::Left), to(2, Way::Right)), (None, None));
    assert_eq!(to(9, Way::Up), None);
}
