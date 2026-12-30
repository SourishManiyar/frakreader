//! The mouse in the graph, with the events that a window sends.

use iced::advanced::clipboard;
use iced::advanced::renderer::Headless;
use iced::keyboard::Modifiers;
use iced::time::Instant;

use super::*;
use crate::graph::tests::{NOTHING, drawn};
use crate::prefs::Prefs;

/// Where the graph is in the window.
const CORNER: Point = Point::new(100.0, 50.0);
const VIEW: Size = Size::new(600.0, 500.0);

struct Used {
    drawn: Drawn,
    tree: Tree,
    renderer: iced::Renderer,
}

impl Used {
    fn new() -> Self {
        let mut drawn = drawn(NOTHING, VIEW);
        drawn.corner = CORNER;
        let renderer =
            iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0), Some("tiny-skia"));
        let renderer = iced::futures::executor::block_on(renderer).expect("it needs no screen");
        Self {
            drawn,
            tree: Tree {
                tag: tree::Tag::of::<Mouse>(),
                state: tree::State::new(Mouse::default()),
                children: Vec::new(),
            },
            renderer,
        }
    }

    /// What the graph makes of an event with the cursor at a point of it, and whether it keeps the
    /// event for itself.
    fn gets(&mut self, event: Event, at: Point) -> (Vec<InGraph>, bool) {
        let node = layout::Node::new(VIEW).move_to(CORNER);
        let layout = Layout::new(&node);
        let cursor = mouse::Cursor::Available(at + Vector::new(CORNER.x, CORNER.y));
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        let mut boxes = Boxes {
            drawn: &self.drawn,
            style: Style::new(&Prefs::default(), None),
            options: Options {
                shown: NOTHING,
                key: false,
                keyboard: false,
                wheel_speed: 1.0,
            },
        };
        boxes.update(
            &mut self.tree,
            &event,
            layout,
            cursor,
            &self.renderer,
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::new(CORNER, VIEW),
        );
        let captured = shell.is_event_captured();
        let own = messages.into_iter().map(|message| match message {
            Message::InGraph(action) => action,
            other => panic!("{other:?}"),
        });
        (own.collect(), captured)
    }

    fn moves(&mut self, at: Point) -> Vec<InGraph> {
        let position = at + Vector::new(CORNER.x, CORNER.y);
        let event = mouse::Event::CursorMoved { position };
        self.gets(Event::Mouse(event), at).0
    }

    fn button(&mut self, button: mouse::Button, down: bool, at: Point) -> (Vec<InGraph>, bool) {
        let event = if down {
            mouse::Event::ButtonPressed(button)
        } else {
            mouse::Event::ButtonReleased(button)
        };
        self.gets(Event::Mouse(event), at)
    }

    fn click(&mut self, at: Point) -> Vec<InGraph> {
        let mut all = self.button(mouse::Button::Left, true, at).0;
        all.extend(self.button(mouse::Button::Left, false, at).0);
        all
    }

    fn middle(&self, at: usize) -> Point {
        self.drawn.bounds(at).unwrap().center()
    }
}

const EMPTY: Point = Point::new(5.0, 490.0);

#[test]
fn a_click_is_on_what_is_under_the_cursor() {
    let mut used = Used::new();
    let one = used.middle(1);
    assert_eq!(used.click(one), [InGraph::Click(Hit::Box(1))]);
    assert_eq!(used.click(EMPTY), [InGraph::CloseArrow]);
    let line = &used.drawn.layers.lines[0];
    let on = used.drawn.sight.to_view(line[line.len() / 2]);
    assert_eq!(used.click(on), [InGraph::Click(Hit::Arrow(0))]);
}

#[test]
fn the_right_button_opens_boxes_and_leaves_the_rest_to_the_window() {
    let mut used = Used::new();
    let one = used.middle(1);
    let right = mouse::Button::Right;
    let shows = vec![InGraph::Show(Hit::Box(1))];
    assert_eq!(used.button(right, true, one), (shows, true));
    assert_eq!(used.button(right, true, EMPTY), (Vec::new(), false));
}

#[test]
fn a_double_click_beside_the_boxes_shows_all() {
    let mut used = Used::new();
    used.click(EMPTY);
    assert!(used.click(EMPTY).contains(&InGraph::All));
    let one = used.middle(1);
    used.click(one);
    assert_eq!(used.click(one), [InGraph::Click(Hit::Box(1))]);
}

#[test]
fn a_drag_moves_it_and_is_no_click() {
    let mut used = Used::new();
    let start = used.middle(1);
    let left = mouse::Button::Left;
    used.button(left, true, start);
    // The hand is never quite still.
    let near = start + Vector::new(2.0, 1.0);
    let moves = |messages: &[InGraph]| messages.iter().any(|m| matches!(m, InGraph::Move(_)));
    assert!(!moves(&used.moves(near)));
    let there = start + Vector::new(30.0, -10.0);
    assert!(
        used.moves(there)
            .contains(&InGraph::Move(Vector::new(30.0, -10.0)))
    );
    // Also outside of it.
    let outside = Point::new(-60.0, 40.0);
    assert!(moves(&used.moves(outside)));
    assert_eq!(used.button(left, false, outside).0, []);
    assert!(!moves(&used.moves(there)), "it was let go");
    // A little moved is still a click, on what was pressed.
    used.button(left, true, start);
    used.moves(near);
    let clicked = used.button(left, false, near).0;
    assert_eq!(clicked, [InGraph::Click(Hit::Box(1))]);
}

#[test]
fn the_wheel_moves_and_with_control_zooms_about_the_cursor() {
    let mut used = Used::new();
    let at = Point::new(70.0, 80.0);
    let wheel = |x: f32, y: f32| {
        let delta = mouse::ScrollDelta::Lines { x, y };
        Event::Mouse(mouse::Event::WheelScrolled { delta })
    };
    let hold = |modifiers| Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));
    let (messages, captured) = used.gets(wheel(0.0, -1.0), at);
    assert!(captured);
    assert_eq!(messages, [InGraph::Move(Vector::new(0.0, -WHEEL_LINE))]);
    used.gets(hold(Modifiers::SHIFT), at);
    let sideways = InGraph::Move(Vector::new(-WHEEL_LINE, 0.0));
    assert_eq!(used.gets(wheel(0.0, -1.0), at).0, [sideways]);
    used.gets(hold(Modifiers::CTRL), at);
    let zoom = |messages: Vec<InGraph>| match messages[..] {
        [InGraph::Zoom(factor, about)] => {
            assert_eq!(about, at);
            factor
        }
        _ => panic!("{messages:?}"),
    };
    assert!((zoom(used.gets(wheel(0.0, 1.0), at).0) - 1.15).abs() < 1e-3);
    assert!((zoom(used.gets(wheel(0.0, -1.0), at).0) - 1.0 / 1.15).abs() < 1e-3);
    used.gets(hold(Modifiers::empty()), at);
    // Beside it the wheel is for something else.
    let beside = Point::new(-10.0, 80.0);
    assert_eq!(used.gets(wheel(0.0, 1.0), beside), (Vec::new(), false));
}

#[test]
fn it_says_where_it_is_and_what_the_cursor_is_on() {
    let mut used = Used::new();
    let one = used.middle(1);
    let frame = || Event::Window(window::Event::RedrawRequested(Instant::now()));
    let point = InGraph::Point(Some(Hit::Box(1)));
    assert_eq!(used.gets(frame(), one).0, [point]);
    used.drawn.hovered = Some(Hit::Box(1));
    assert_eq!(used.gets(frame(), one).0, [], "only once");
    assert_eq!(used.moves(EMPTY), [InGraph::Point(None)]);
    used.drawn.corner = Point::ORIGIN;
    let space = InGraph::Space(Rectangle::new(CORNER, VIEW));
    assert_eq!(used.gets(frame(), one).0, [space]);
}

/// Texts are measured with the font that they are drawn with.
#[test]
fn a_longer_or_larger_text_is_wider() {
    let measure = measure(Style::new(&Prefs::default(), None));
    let short = measure("Lemma 1", 14.0, true);
    assert!(short > 20.0 && short < 120.0, "{short}");
    assert!(measure("Lemma 1.23", 14.0, true) > short);
    let large = measure("Lemma 1", 28.0, true);
    assert!((large / short - 2.0).abs() < 0.05);
}
