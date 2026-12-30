use super::*;
use crate::needs::tests::index;

/// Every letter is half as wide as it is high.
fn letters(text: &str, size: f32, _: bool) -> f32 {
    0.5 * size * text.chars().count() as f32
}

pub const NOTHING: Shown = Shown {
    papers: false,
    formulas: false,
};
const ALL: Shown = Shown {
    papers: true,
    formulas: true,
};

fn made(top: usize, shown: Shown, index: u64) -> Made {
    Made {
        top,
        shown,
        index,
        scale: 1.0,
        font: iced::Font::DEFAULT,
    }
}

fn drawn_of(paper: &Index, made: Made, old: Option<&Drawn>) -> Drawn {
    let found = Found::new(paper, made.top);
    Drawn::new(paper, &found, made, &letters, old)
}

/// The graph of Lemma 1 in a view of this size.
pub fn drawn(shown: Shown, view: Size) -> Drawn {
    let mut drawn = drawn_of(&index(), made(0, shown, 1), None);
    drawn.resize(view);
    drawn
}

const ROOMY: Size = Size::new(900.0, 900.0);

fn names(drawn: &Drawn) -> Vec<&str> {
    drawn
        .labels
        .iter()
        .map(|label| label.name.as_str())
        .collect()
}

fn box_of(drawn: &Drawn, name: &str) -> usize {
    names(drawn).iter().position(|own| *own == name).unwrap()
}

fn arrow_of(drawn: &Drawn, from: &str, to: &str) -> usize {
    let pair = (box_of(drawn, from), box_of(drawn, to));
    drawn.pairs.iter().position(|own| *own == pair).unwrap()
}

fn middle(drawn: &Drawn, name: &str) -> Point {
    drawn.bounds(box_of(drawn, name)).unwrap().center()
}

#[test]
fn a_box_says_what_it_is_and_what_is_not_drawn() {
    let drawn = drawn(NOTHING, ROOMY);
    assert_eq!(names(&drawn), ["Lemma 1", "Lemma 2", "Lemma 3", "Lemma 4"]);
    let hidden = |name: &str| drawn.labels[box_of(&drawn, name)].hidden.clone();
    assert_eq!(hidden("Lemma 1"), ["+ 1 paper"]);
    assert!(hidden("Lemma 2").is_empty());
    assert_eq!(hidden("Lemma 3"), ["+ 1 formula"]);
}

#[test]
fn papers_and_formulas_are_drawn_when_asked_for() {
    let drawn = drawn(ALL, ROOMY);
    assert_eq!(names(&drawn)[4..], ["[12, Theorem 5]", "Equation (4.1)"]);
    let title = |name: &str| drawn.labels[box_of(&drawn, name)].title.as_str();
    assert_eq!(title("[12, Theorem 5]"), "A. Adler");
    assert_eq!(title("Equation (4.1)"), "in the proof of Lemma 2");
    assert!(drawn.labels.iter().all(|label| label.hidden.is_empty()));
}

#[test]
fn hidden_things_stand_in_as_few_lines_as_they_fit_into() {
    let label = |papers, formulas, doubtful| {
        let hidden = Hidden {
            papers,
            formulas,
            doubtful,
        };
        let own = Words {
            measure: &letters,
            scale: 1.0,
        };
        let label = Label::new(&index(), &On::Result(0), None, hidden, &own);
        let (width, height) = label.size(&own);
        assert!(width <= LONGEST + 2.0 * BESIDE);
        assert_eq!(
            height,
            (12.0 + 18.9 + 16.2 * label.hidden.len() as f32).ceil()
        );
        label.hidden
    };
    assert_eq!(label(0, 0, 1), ["+ 1 doubtful"]);
    assert_eq!(label(2, 1, 0), ["+ 2 papers · 1 formula"]);
    assert_eq!(
        label(10, 12, 3),
        ["+ 10 papers · 12 formulas", "3 doubtful"]
    );
}

#[test]
fn long_words_end_between_letters_and_rather_between_words() {
    let width = |text: &str| text.chars().count() as f32;
    let cut = |text, longest| cut(text, longest, &width);
    assert_eq!(cut("Kites and  darts", 15.0), "Kites and darts");
    assert_eq!(cut("Kites and darts", 14.0), "Kites and…");
    assert_eq!(cut("Kites, darts", 8.0), "Kites…");
    assert_eq!(cut("Unvergleichlich gut", 9.0), "Unvergle…");
    assert_eq!(cut("Łojasiewicz", 5.0), "Łoja…");
    assert_eq!(cut("abc", 0.0), "…");
    assert_eq!(cut("", 5.0), "");
}

#[test]
fn a_small_graph_is_seen_whole_and_never_larger_than_it_is() {
    let drawn = drawn(ALL, ROOMY);
    assert_eq!(drawn.sight.zoom, 1.0);
    assert!(drawn.is_whole());
    // In the middle, and near the upper edge.
    let first = drawn.sight.to_view(Spot::default());
    let last = drawn.sight.to_view(Spot {
        x: drawn.layers.width,
        y: drawn.layers.height,
    });
    assert!((first.x - (ROOMY.width - last.x)).abs() < 0.01);
    assert_eq!(first.y, 3.0 * MARGIN);
}

#[test]
fn in_a_narrow_view_it_is_smaller_but_can_be_read() {
    let least = READABLE / NAME;
    let whole = drawn(ALL, ROOMY).layers.width;
    let fits = 0.8 * whole + 2.0 * MARGIN;
    let seen = drawn(ALL, Size::new(fits, 900.0));
    assert!((seen.sight.zoom - 0.8).abs() < 0.01 && seen.is_whole());
    // Too narrow for all of it: the top is in view and can be read.
    let seen = drawn(ALL, Size::new(150.0, 900.0));
    assert_eq!(seen.sight.zoom, least);
    let top = seen.bounds(0).unwrap();
    assert_eq!(top.y, MARGIN);
    assert!(top.x > 0.0 && top.x + top.width < 150.0);
    assert!(!seen.is_whole());
}

/// A chain is too high for the view, so only the top and the next one are shown.
#[test]
fn at_first_the_top_is_seen_with_what_it_needs_at_once() {
    let mut paper = index();
    paper.mentions.truncate(6);
    // 0 needs 1, 1 needs 3, 3 needs 4.
    paper.mentions.remove(4);
    paper.mentions.remove(2);
    paper.mentions.remove(1);
    let mut drawn = drawn_of(&paper, made(0, NOTHING, 1), None);
    assert_eq!(drawn.pairs, [(0, 1), (1, 2), (2, 3)]);
    drawn.resize(Size::new(300.0, 120.0));
    let inside = |at: usize| {
        let bounds = drawn.bounds(at).unwrap();
        bounds.y >= 0.0 && bounds.y + bounds.height <= 120.0
    };
    assert!(inside(0) && inside(1) && !inside(3));
    assert!(drawn.sight.zoom > READABLE / NAME);
}

#[test]
fn it_follows_the_window_until_it_is_moved() {
    let mut drawn = drawn(ALL, ROOMY);
    drawn.resize(Size::new(600.0, 900.0));
    let narrow = drawn.sight;
    assert!(
        (drawn.sight.to_view(Spot::default()).x - narrow.to_view(Spot::default()).x).abs() < 0.1
    );
    drawn.move_by(Vector::new(30.0, 10.0));
    let moved = drawn.sight;
    assert_eq!((moved.x, moved.y), (narrow.x - 30.0, narrow.y - 10.0));
    drawn.resize(ROOMY);
    assert_eq!(drawn.sight, moved, "the user has the last word");
    drawn.show_all();
    assert!(drawn.is_whole());
    drawn.resize(Size::new(600.0, 900.0));
    assert_eq!(drawn.sight, narrow, "it follows again");
}

#[test]
fn zooming_leaves_what_is_under_the_cursor_there() {
    let mut drawn = drawn(ALL, ROOMY);
    let at = middle(&drawn, "Lemma 3");
    let before = drawn.sight.to_graph(at);
    drawn.zoom_by(1.7, at);
    let after = drawn.sight.to_graph(at);
    assert!((before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01);
    assert!((drawn.sight.zoom - 1.7).abs() < 1e-4);
    for nonsense in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
        let before = drawn.sight;
        drawn.zoom_by(nonsense, at);
        assert_eq!(drawn.sight, before);
    }
    drawn.zoom_by(1e9, at);
    assert_eq!(drawn.sight.zoom, ZOOMS.1);
    drawn.zoom_by(1e-9, at);
    assert_eq!(drawn.sight.zoom, ZOOMS.0);
}

#[test]
fn it_cannot_be_lost() {
    let mut drawn = drawn(ALL, ROOMY);
    for by in [(9e6, 0.0), (-9e6, 0.0), (0.0, 9e6), (0.0, -9e6), (9e6, 9e6)] {
        drawn.move_by(Vector::new(by.0, by.1));
        let from = drawn.sight.to_view(Spot::default());
        let to = drawn.sight.to_view(Spot {
            x: drawn.layers.width,
            y: drawn.layers.height,
        });
        assert!(
            from.x <= ROOMY.width - STAYS + 0.5 && to.x >= STAYS - 0.5,
            "{by:?}"
        );
        assert!(
            from.y <= ROOMY.height - STAYS + 0.5 && to.y >= STAYS - 0.5,
            "{by:?}"
        );
    }
}

#[test]
fn boxes_are_hit_and_arrows_a_little_beside_them() {
    let mut drawn = drawn(ALL, ROOMY);
    for zoom in [1.0, 0.5, 3.0] {
        drawn.zoom_by(zoom, Point::ORIGIN);
        drawn.show_all();
        let at = box_of(&drawn, "Lemma 3");
        assert_eq!(drawn.hit(middle(&drawn, "Lemma 3")), Some(Hit::Box(at)));
        let arrow = arrow_of(&drawn, "Lemma 1", "Lemma 2");
        let line = &drawn.layers.lines[arrow];
        let on = drawn.sight.to_view(line[line.len() / 2]);
        assert_eq!(drawn.hit(on), Some(Hit::Arrow(arrow)));
        assert_eq!(drawn.hit(Point::new(-200.0, -200.0)), None);
    }
    // In pixels, however large it is.
    drawn.zoom_by(3.0, middle(&drawn, "Lemma 1"));
    let arrow = arrow_of(&drawn, "Lemma 1", "Lemma 2");
    let start = drawn.sight.to_view(drawn.layers.lines[arrow][0]);
    assert_eq!(
        drawn.hit(start + Vector::new(-REACH + 1.5, 4.0)),
        Some(Hit::Arrow(arrow))
    );
    assert_eq!(drawn.hit(start + Vector::new(-REACH - 4.0, 4.0)), None);
}

#[test]
fn the_box_under_the_cursor_stands_out_with_its_neighbours() {
    let mut drawn = drawn(NOTHING, ROOMY);
    assert_eq!(drawn.standing_out(true), None);
    let [one, two, three, four] =
        ["Lemma 1", "Lemma 2", "Lemma 3", "Lemma 4"].map(|name| box_of(&drawn, name));
    let marked = |drawn: &Drawn, keyboard| {
        let Standing { boxes, arrows, .. } = drawn.standing_out(keyboard).unwrap();
        let of = |all: Vec<bool>| (0..all.len()).filter(|at| all[*at]).collect::<Vec<_>>();
        (of(boxes), of(arrows))
    };
    drawn.hovered = Some(Hit::Box(two));
    let (boxes, arrows) = marked(&drawn, false);
    assert_eq!(boxes, [one, two, three, four]);
    let touches = |arrow: &usize| drawn.pairs[*arrow].0 == two || drawn.pairs[*arrow].1 == two;
    assert_eq!(
        arrows,
        (0..drawn.pairs.len()).filter(touches).collect::<Vec<_>>()
    );
    assert_eq!(arrows.len(), 3);
    let arrow = arrow_of(&drawn, "Lemma 3", "Lemma 4");
    drawn.hovered = Some(Hit::Arrow(arrow));
    assert_eq!(marked(&drawn, false), (vec![three, four], vec![arrow]));
    // Without the cursor: the open arrow, and then the box at the keyboard.
    drawn.hovered = None;
    drawn.chosen = Some(two);
    assert_eq!(drawn.standing_out(false), None);
    assert_eq!(marked(&drawn, true).1.len(), 3);
    assert!(!drawn.standing_out(true).unwrap().rest_steps_back);
    drawn.open = Some(arrow);
    assert_eq!(marked(&drawn, true).1, [arrow]);
    assert!(drawn.standing_out(true).unwrap().rest_steps_back);
}

#[test]
fn an_arrow_is_a_row_of_the_list() {
    let paper = index();
    let drawn = drawn(ALL, ROOMY);
    let mut found = Found::new(&paper, 0);
    found.learn(&drawn.graph);
    for arrow in 0..drawn.pairs.len() {
        let row = drawn.row(arrow).unwrap();
        let need = found.need_in(&row).unwrap();
        assert_eq!(Some(&need.on), drawn.on(drawn.pairs[arrow].1));
    }
    assert_eq!(drawn.row(99), None);
    let only = drawn.only_arrow_to(box_of(&drawn, "Lemma 2")).unwrap();
    assert_eq!(drawn.ends(only), Some((0, box_of(&drawn, "Lemma 2"))));
    assert_eq!(drawn.only_arrow_to(box_of(&drawn, "Lemma 3")), None, "two");
}

/// Lemma 2 is not needed any more: one arrow less, and one box less if nothing else needs it.
#[test]
fn after_a_correction_the_same_part_is_in_view() {
    let paper = index();
    let mut before = drawn(NOTHING, Size::new(320.0, 260.0));
    before.zoom_by(1.2, Point::new(100.0, 100.0));
    before.chosen = Some(box_of(&before, "Lemma 4"));
    before.bring(before.chosen.unwrap());
    before.open_arrow(arrow_of(&before, "Lemma 3", "Lemma 4"));
    let place = |drawn: &Drawn, name: &str| drawn.bounds(box_of(drawn, name)).unwrap();
    let mut without = paper.clone();
    without.mentions.remove(0);
    let after = drawn_of(&without, made(0, NOTHING, 2), Some(&before));
    assert_eq!(names(&after), ["Lemma 1", "Lemma 3", "Lemma 4"]);
    assert_eq!(after.chosen, Some(box_of(&after, "Lemma 4")));
    assert_eq!(after.open, Some(arrow_of(&after, "Lemma 3", "Lemma 4")));
    // The arrow that is open begins where it did.
    let (a, b) = (place(&before, "Lemma 3"), place(&after, "Lemma 3"));
    assert!((a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01);
    assert_eq!(after.sight.zoom, before.sight.zoom);
    assert_eq!(after.view, before.view);
    // Another result at the top is another picture.
    let other = drawn_of(&paper, made(1, NOTHING, 1), Some(&before));
    assert_eq!((other.chosen, other.open), (None, None));
    assert_eq!((other.view, other.moved), (before.view, false));
}

#[test]
fn what_was_seen_whole_stays_whole() {
    let paper = index();
    let mut without = paper.clone();
    without.mentions.remove(3);
    without.mentions.remove(0);
    let mut before = drawn_of(&without, made(0, NOTHING, 1), None);
    before.resize(Size::new(420.0, 400.0));
    assert!(before.is_whole());
    let after = drawn_of(&paper, made(0, NOTHING, 2), Some(&before));
    assert!(after.is_whole() && !after.moved);
}

#[test]
fn the_keys_lead_from_box_to_box() {
    let mut drawn = drawn(NOTHING, ROOMY);
    assert_eq!(drawn.step(Way::Down), 0, "it begins at the top");
    drawn.chosen = Some(0);
    drawn.chosen = Some(drawn.step(Way::Down));
    assert_eq!(drawn.chosen, Some(box_of(&drawn, "Lemma 2")));
    drawn.chosen = Some(drawn.step(Way::Down));
    assert_eq!(drawn.chosen, Some(box_of(&drawn, "Lemma 3")));
    assert_eq!(
        drawn.step(Way::Left),
        box_of(&drawn, "Lemma 3"),
        "none there"
    );
    assert_eq!(drawn.step(Way::Up), box_of(&drawn, "Lemma 2"));
}

#[test]
fn a_box_out_of_view_is_brought_there() {
    let mut drawn = drawn(NOTHING, Size::new(300.0, 200.0));
    drawn.zoom_by(1.5, Point::ORIGIN);
    for at in [3, 0, 2, 1] {
        drawn.bring(at);
        let bounds = drawn.bounds(at).unwrap();
        assert!(bounds.x >= MARGIN - 0.1 && bounds.x + bounds.width <= 300.0 - MARGIN + 0.1);
        assert!(bounds.y >= MARGIN - 0.1 && bounds.y + bounds.height <= 200.0 - MARGIN + 0.1);
        let sight = drawn.sight;
        drawn.bring(at);
        let moved = (drawn.sight.x - sight.x).hypot(drawn.sight.y - sight.y);
        assert!(moved < 0.01, "it is there already");
    }
    // One that is larger than the view shows its beginning.
    drawn.view = Size::new(40.0, 20.0);
    drawn.bring(1);
    let bounds = drawn.bounds(1).unwrap();
    assert!(bounds.x.abs() < 0.1 && bounds.y.abs() < 0.1);
}

#[test]
fn the_sentences_stand_where_the_arrow_is_not() {
    let mut drawn = drawn(NOTHING, Size::new(400.0, 300.0));
    let (upper, lower) = (
        arrow_of(&drawn, "Lemma 1", "Lemma 2"),
        arrow_of(&drawn, "Lemma 3", "Lemma 4"),
    );
    drawn.open_arrow(upper);
    assert_eq!((drawn.open, drawn.card_above), (Some(upper), false));
    drawn.open_arrow(lower);
    assert_eq!((drawn.open, drawn.card_above), (Some(lower), true));
}

/// What an arrow is drawn of, from left to right.
fn strokes(broken: bool, said: Said) -> Vec<Stroke> {
    let mut strokes = Vec::new();
    let points = [
        Point::ORIGIN,
        Point::new(0.0, 0.0),
        Point::new(60.0, 0.0),
        Point::new(100.0, 0.0),
    ];
    let signs = Signs { broken, said };
    draw_arrow(&points, signs, (1.0, 1.0), Color::BLACK, &mut strokes);
    strokes
}

fn covers(strokes: &[Stroke], at: Point) -> bool {
    strokes.iter().any(|stroke| {
        let way = stroke.to - stroke.from;
        let long = way.x * way.x + way.y * way.y;
        let from = at - stroke.from;
        let part = if long > 0.0 {
            ((from.x * way.x + from.y * way.y) / long).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = stroke.widths;
        at.distance(stroke.from + way * part) <= (a + (b - a) * part) / 2.0
    })
}

#[test]
fn an_arrow_ends_at_its_tip() {
    for said in [Said::Paper, Said::Inferred, Said::Corrected, Said::Added] {
        for broken in [false, true] {
            let strokes = strokes(broken, said);
            assert!(covers(&strokes, Point::new(99.0, 0.0)), "{said:?}");
            let beyond = Point::new(100.8, 0.0);
            assert!(!covers(&strokes, beyond), "{said:?}");
            assert!(covers(&strokes, Point::new(0.0, 0.0)));
            assert!(covers(&strokes, Point::new(100.0 - HEAD, 0.4 * HEAD)));
        }
    }
}

#[test]
fn each_sign_can_be_told_from_the_others() {
    let line = |strokes: &[Stroke]| {
        let on = |x: &usize| covers(strokes, Point::new(*x as f32, 0.0));
        (0..80).filter(on).count()
    };
    let whole = strokes(false, Said::Paper);
    assert_eq!(line(&whole), 80);
    let broken = line(&strokes(true, Said::Paper));
    assert!((35..60).contains(&broken), "{broken}");
    // Filled or not, beside the line.
    let inside = Point::new(100.0 - 0.75 * HEAD, 0.22 * HEAD);
    assert!(covers(&whole, inside));
    // Without a hole anywhere in it.
    for back in 1..10 {
        for aside in 0..10 {
            let (back, part) = (0.1 * back as f32 * HEAD, 0.05 * aside as f32);
            let at = Point::new(100.0 - back, 2.0 * part * 0.5 * back);
            assert!(covers(&whole, at), "{at:?}");
        }
    }
    assert!(!covers(&strokes(false, Said::Inferred), inside));
    // A bar near the head, or a dot at the beginning.
    let bar = Point::new(100.0 - 1.75 * HEAD, 0.6 * HEAD);
    let dot = Point::new(0.55 * HEAD, 0.45 * HEAD);
    for (said, expected) in [
        (Said::Paper, (false, false)),
        (Said::Inferred, (false, false)),
        (Said::Corrected, (true, false)),
        (Said::Added, (false, true)),
    ] {
        let strokes = strokes(false, said);
        assert_eq!((covers(&strokes, bar), covers(&strokes, dot)), expected);
    }
}

#[test]
fn an_arrow_without_length_is_nothing_and_a_short_one_has_a_small_head() {
    let mut strokes = Vec::new();
    let signs = Signs {
        broken: false,
        said: Said::Paper,
    };
    let here = Point::new(5.0, 5.0);
    draw_arrow(&[here, here], signs, (1.0, 1.0), Color::BLACK, &mut strokes);
    draw_arrow(&[], signs, (1.0, 1.0), Color::BLACK, &mut strokes);
    assert!(strokes.is_empty());
    let there = Point::new(8.0, 5.0);
    draw_arrow(
        &[here, there],
        signs,
        (1.0, 1.0),
        Color::BLACK,
        &mut strokes,
    );
    assert!(
        strokes
            .iter()
            .all(|stroke| stroke.from.x > 3.5 && stroke.to.x > 3.5)
    );
}

#[test]
fn only_arrows_in_view_are_drawn_and_those_that_stand_out_come_last() {
    let mut drawn = drawn(NOTHING, ROOMY);
    let colours = [Color::BLACK, Color::WHITE, Color::TRANSPARENT];
    let all = drawn.strokes(false, colours);
    assert!(all.iter().all(|stroke| stroke.colour == Color::BLACK));
    drawn.hovered = Some(Hit::Arrow(arrow_of(&drawn, "Lemma 1", "Lemma 2")));
    let marked = drawn.strokes(false, colours);
    let first = marked
        .iter()
        .position(|s| s.colour == Color::WHITE)
        .unwrap();
    assert!(
        first > 0
            && marked[..first]
                .iter()
                .all(|s| s.colour == Color::TRANSPARENT)
    );
    assert!(marked[first..].iter().all(|s| s.colour == Color::WHITE));
    // Near the top only the arrows that begin there are left.
    drawn.hovered = None;
    drawn.zoom_by(4.0, middle(&drawn, "Lemma 1"));
    drawn.view = Size::new(500.0, 100.0);
    assert!(drawn.strokes(false, colours).len() < all.len());
    drawn.view = Size::ZERO;
    assert!(drawn.strokes(false, colours).is_empty());
}

#[test]
fn who_says_so_is_seen_at_the_arrow() {
    let paper = index();
    let drawn = drawn(ALL, ROOMY);
    let need = drawn.graph.need(0).unwrap().clone();
    let signs = |need: &Need, paper: &Index| Signs::new(paper, need);
    assert_eq!(signs(&need, &paper).said, Said::Inferred);
    let mut linked = paper.clone();
    linked.mentions[need.mentions[0]].source = Source::Link;
    assert_eq!(signs(&need, &linked).said, Said::Paper);
    linked.mentions[need.mentions[0]].source = Source::ByHand;
    assert_eq!(signs(&need, &linked).said, Said::Corrected);
    assert!(!signs(&need, &paper).broken);
    let only = Need {
        in_proof: false,
        in_statement: true,
        ..need.clone()
    };
    assert!(signs(&only, &paper).broken);
    let added = Need {
        by_hand: true,
        mentions: Vec::new(),
        in_proof: false,
        ..need.clone()
    };
    let expected = Signs {
        broken: false,
        said: Said::Added,
    };
    assert_eq!(signs(&added, &paper), expected);
    let confirmed = Need {
        by_hand: true,
        ..need.clone()
    };
    assert_eq!(signs(&confirmed, &paper).said, Said::Corrected);
    let stated = Need {
        stated: true,
        mentions: Vec::new(),
        ..need
    };
    assert_eq!(signs(&stated, &paper).said, Said::Paper);
}

/// Where a box is in the view.
fn in_view(drawn: &Drawn, at: usize) -> Rectangle {
    drawn.bounds(at).unwrap()
}

#[test]
fn a_box_is_drawn_as_large_as_it_is_seen() {
    let mut drawn = drawn(NOTHING, ROOMY);
    drawn.sight = Sight {
        x: 10.0,
        y: 5.0,
        zoom: 2.0,
    };
    let (corner, size) = (drawn.layers.boxes[1], drawn.sizes[1]);
    let bounds = in_view(&drawn, 1);
    let expected = (2.0 * (corner.x - 10.0), 2.0 * (corner.y - 5.0));
    assert_eq!((bounds.x, bounds.y), expected);
    assert_eq!((bounds.width, bounds.height), (2.0 * size.0, 2.0 * size.1));
    // The name of 7 letters in a size of 14, and what is free at both sides.
    assert_eq!(drawn.sizes[1].0, 7.0 * 7.0 + 2.0 * BESIDE);
}

#[test]
fn as_much_is_seen_as_fits_into_the_view() {
    let of = |size, view| Sight::of(Spot { x: 100.0, y: 50.0 }, size, view, 1.0);
    // The height decides.
    let view = Size::new(800.0, 100.0 + 2.0 * MARGIN);
    let sight = of((300.0, 200.0), view);
    assert_eq!(sight.zoom, 0.5);
    let upper = sight.to_view(Spot { x: 100.0, y: 50.0 });
    let lower = sight.to_view(Spot { x: 400.0, y: 250.0 });
    assert!((upper.x + lower.x - 800.0).abs() < 0.01, "in the middle");
    assert!((upper.y - MARGIN).abs() < 0.01 && (lower.y - 100.0 - MARGIN).abs() < 0.01);
    // The width does.
    let sight = of((400.0, 20.0), Size::new(200.0 + 2.0 * MARGIN, 900.0));
    assert_eq!(sight.zoom, 0.5);
    let upper = sight.to_view(Spot { x: 100.0, y: 50.0 });
    assert!((upper.x - MARGIN).abs() < 0.01);
    assert!((upper.y - 3.0 * MARGIN).abs() < 0.01, "near the upper edge");
}

/// The top has more beside it than fits, so it is in the middle, but not beyond the graph.
#[test]
fn a_wide_graph_begins_with_the_top_in_the_middle() {
    let mut paper = index();
    let mut more = paper.things[4].clone();
    for number in 0..12 {
        more.label = format!("9.{number}");
        more.start.page = 3;
        paper.things.push(more.clone());
        let mut mention = paper.mentions[0].clone();
        mention.aim = Some(frakreader_model::Aim::Thing(4 + number + 1));
        paper.mentions.push(mention);
    }
    let mut drawn = drawn_of(&paper, made(0, NOTHING, 1), None);
    drawn.resize(Size::new(300.0, 500.0));
    assert_eq!(drawn.sight.zoom, READABLE / NAME);
    let top = in_view(&drawn, 0);
    assert!((top.center_x() - 150.0).abs() < 0.01, "{top:?}");
    assert!((top.y - MARGIN).abs() < 0.01);
    // At the left end there is nothing to see beside it.
    drawn.layers.boxes[0].x = 0.0;
    drawn.sight = drawn.first_sight();
    assert!((drawn.sight.to_view(Spot::default()).x - MARGIN).abs() < 0.01);
    drawn.layers.boxes[0].x = drawn.layers.width - drawn.sizes[0].0;
    drawn.sight = drawn.first_sight();
    let end = Spot {
        x: drawn.layers.width,
        y: 0.0,
    };
    assert!((drawn.sight.to_view(end).x - (300.0 - MARGIN)).abs() < 0.01);
}

/// Nothing is chosen, so what is in the middle of the view stays there.
#[test]
fn what_is_in_the_middle_stays_after_a_correction() {
    let paper = index();
    let mut without = paper.clone();
    without.mentions.remove(0);
    for name in ["Lemma 1", "Lemma 3", "Lemma 4"] {
        let mut before = drawn(NOTHING, Size::new(320.0, 260.0));
        before.zoom_by(1.5, Point::ORIGIN);
        let by = Point::new(160.0, 130.0) - middle(&before, name);
        before.move_by(by);
        assert!(middle(&before, name).distance(Point::new(160.0, 130.0)) < 0.1);
        let mut after = drawn_of(&without, made(0, NOTHING, 2), Some(&before));
        assert!(
            middle(&after, name).distance(Point::new(160.0, 130.0)) < 0.5,
            "{name}"
        );
        assert!(after.moved);
        // It does not follow the window now, as it did not before.
        let sight = after.sight;
        after.resize(Size::new(330.0, 260.0));
        assert_eq!(after.sight, sight);
    }
}

/// Papers come in, but the user has not moved anything: it is as when it was opened.
#[test]
fn what_is_shown_as_well_leaves_the_view_alone_if_that_was_moved() {
    let paper = index();
    let mut before = drawn(NOTHING, Size::new(320.0, 260.0));
    let fresh = drawn_of(&paper, made(0, ALL, 1), Some(&before));
    assert_eq!(fresh.sight, fresh.first_sight());
    before.zoom_by(1.5, Point::ORIGIN);
    before.hovered = Some(Hit::Box(1));
    let place = in_view(&before, 1);
    let after = drawn_of(&paper, made(0, ALL, 1), Some(&before));
    let now = in_view(&after, box_of(&after, "Lemma 2"));
    assert!((place.x - now.x).abs() < 0.01 && (place.y - now.y).abs() < 0.01);
}

/// Everything of an arrow with all signs, as it was looked at in pictures. If that is changed on
/// purpose, look at it again and write down the new numbers.
#[test]
fn an_arrow_looks_as_it_was_looked_at() {
    let sums = |broken, said, zoom, thicker| {
        let mut strokes = Vec::new();
        let points = [
            Point::ORIGIN,
            Point::new(0.0, 30.0),
            Point::new(40.0, 60.0),
            Point::new(40.0, 90.0),
        ];
        let signs = Signs { broken, said };
        draw_arrow(&points, signs, (zoom, thicker), Color::BLACK, &mut strokes);
        let sum = |of: &dyn Fn(&Stroke) -> f32| {
            let sum: f32 = strokes.iter().map(of).sum();
            (10.0 * sum).round() as i32
        };
        let long = sum(&|s| s.from.distance(s.to) * (s.widths.0 + s.widths.1));
        let first = sum(&|s| s.from.x + 2.0 * s.from.y);
        let last = sum(&|s| s.to.x + 3.0 * s.to.y);
        [strokes.len() as i32, long, first, last]
    };
    let found = [
        sums(false, Said::Paper, 1.0, 1.0),
        sums(true, Said::Inferred, 1.0, 1.0),
        sums(false, Said::Corrected, 1.5, 1.4),
        sums(true, Said::Added, 0.7, 1.0),
    ];
    let known = [
        [8, 3972, 12732, 20713],
        [14, 1843, 17962, 26259],
        [9, 10735, 14011, 22425],
        [20, 1469, 24617, 35952],
    ];
    assert_eq!(found, known);
}
