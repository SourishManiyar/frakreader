use iced::advanced::layout::{Limits, Node};
use iced::advanced::renderer::Headless;
use iced::advanced::widget::operation::Outcome;
use iced::widget::{button, column, scrollable, slider, space, text_input};

use super::*;
use crate::prefs::Prefs;
use crate::style::Style;

/// What a window would show, laid out and used without one.
pub(crate) struct Screen {
    tree: Tree,
    renderer: iced::Renderer,
    size: Size,
}

/// What has the keyboard in a part of it, by its number there, and how many things can have it.
type Seen = (Option<usize>, usize);

impl Screen {
    pub(crate) fn new(size: Size) -> Self {
        let renderer =
            iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0), Some("tiny-skia"));
        let renderer = iced::futures::executor::block_on(renderer);
        Self {
            tree: Tree::empty(),
            renderer: renderer.expect("it needs no screen"),
            size,
        }
    }

    fn lay_out<M>(&mut self, view: &mut Element<'_, M>) -> Node {
        self.tree.diff(&*view);
        let limits = Limits::new(Size::ZERO, self.size);
        let widget = view.as_widget_mut();
        widget.layout(&mut self.tree, &self.renderer, &limits)
    }

    pub(crate) fn step<M>(&mut self, view: &mut Element<'_, M>, part: Part, to: To) {
        let node = self.lay_out(view);
        let mut operation: Box<dyn Operation<()>> = Box::new(Look::new(part, to));
        loop {
            let layout = Layout::new(&node);
            let widget = view.as_widget_mut();
            widget.operate(&mut self.tree, layout, &self.renderer, &mut operation);
            match operation.finish() {
                Outcome::Chain(next) => operation = next,
                _ => return,
            }
        }
    }

    pub(crate) fn seen<M>(&mut self, view: &mut Element<'_, M>, part: Part) -> Seen {
        let node = self.lay_out(view);
        let mut look = Look::new(part, To::First);
        let layout = Layout::new(&node);
        let operation: &mut dyn Operation<()> = &mut look;
        // Iced hands it on without the type of its result.
        let mut operation = iced::advanced::widget::operation::black_box(operation);
        let widget = view.as_widget_mut();
        widget.operate(&mut self.tree, layout, &self.renderer, &mut operation);
        drop(operation);
        (look.now, look.all.len())
    }

    /// The messages of a key, and whether something took it.
    pub(crate) fn press<M>(&mut self, view: &mut Element<'_, M>, key: Named) -> (Vec<M>, bool) {
        let key = keyboard::Key::Named(key);
        self.hear(
            view,
            &Event::Keyboard(keyboard::Event::KeyPressed {
                key: key.clone(),
                modified_key: key,
                physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Home),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::default(),
                text: None,
                repeat: false,
            }),
        )
    }

    fn hear<M>(&mut self, view: &mut Element<'_, M>, event: &Event) -> (Vec<M>, bool) {
        self.hear_at(view, event, mouse::Cursor::Unavailable)
    }

    /// Whether anything is shown over it, once the cursor has been at a place for so long.
    pub(crate) fn shows_after<M>(
        &mut self,
        view: &mut Element<'_, M>,
        at: iced::Point,
        wait: std::time::Duration,
    ) -> bool {
        let cursor = mouse::Cursor::Available(at);
        let moved = mouse::Event::CursorMoved { position: at };
        let _ = self.hear_at(view, &Event::Mouse(moved), cursor);
        std::thread::sleep(wait);
        let frame = iced::window::Event::RedrawRequested(iced::time::Instant::now());
        let _ = self.hear_at(view, &Event::Window(frame), cursor);
        self.shows(view)
    }

    pub(crate) fn shows<M>(&mut self, view: &mut Element<'_, M>) -> bool {
        let node = self.lay_out(view);
        let window = Rectangle::with_size(self.size);
        let layout = Layout::new(&node);
        let widget = view.as_widget_mut();
        let over = widget.overlay(
            &mut self.tree,
            layout,
            &self.renderer,
            &window,
            Vector::ZERO,
        );
        over.is_some()
    }

    pub(crate) fn hear_at<M>(
        &mut self,
        view: &mut Element<'_, M>,
        event: &Event,
        cursor: mouse::Cursor,
    ) -> (Vec<M>, bool) {
        let node = self.lay_out(view);
        let mut messages = Vec::new();
        let mut shell = Shell::new(&mut messages);
        view.as_widget_mut().update(
            &mut self.tree,
            event,
            Layout::new(&node),
            cursor,
            &self.renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &Rectangle::with_size(self.size),
        );
        let taken = shell.is_event_captured();
        (messages, taken)
    }
}

const WINDOW: Size = Size::new(300.0, 200.0);

/// Three buttons in the toolbar, of which the second one does nothing, and one in the panel.
fn two_parts<'a>(at: Part) -> Element<'a, u32> {
    let one = |of: Part, number: u32| {
        let works = number != 2;
        let style = Style::new(&Prefs::default(), None).with_keys(of == at);
        let own = button("").on_press_maybe(works.then_some(number));
        style.reached(own.width(20).height(20), works)
    };
    let bar = iced::widget::column([1, 2, 3].map(|n| one(Part::Toolbar, n)));
    column![
        part(Part::Toolbar, bar),
        part(Part::Panel, one(Part::Panel, 9))
    ]
    .into()
}

#[test]
fn tab_goes_around_in_one_part_and_enter_clicks() {
    let mut screen = Screen::new(WINDOW);
    let mut view = two_parts(Part::Toolbar);
    assert_eq!(screen.seen(&mut view, Part::Toolbar), (None, 2));
    assert_eq!(screen.press(&mut view, Named::Enter), (vec![], false));
    for (to, now, message) in [
        (To::Next, 0, 1),
        (To::Next, 1, 3),
        (To::Next, 0, 1),
        (To::Previous, 1, 3),
        (To::First, 0, 1),
    ] {
        screen.step(&mut view, Part::Toolbar, to);
        assert_eq!(screen.seen(&mut view, Part::Toolbar), (Some(now), 2));
        assert_eq!(screen.press(&mut view, Named::Enter), (vec![message], true));
        assert_eq!(screen.press(&mut view, Named::Space), (vec![message], true));
    }
    assert_eq!(screen.seen(&mut view, Part::Panel), (None, 1));
}

/// When a menu closes, the keyboard is where it was.
#[test]
fn a_part_without_the_keyboard_keeps_its_place_and_hears_nothing() {
    let mut screen = Screen::new(WINDOW);
    screen.step(&mut two_parts(Part::Toolbar), Part::Toolbar, To::Previous);
    let mut other = two_parts(Part::Panel);
    screen.step(&mut other, Part::Panel, To::First);
    assert_eq!(screen.press(&mut other, Named::Enter), (vec![9], true));
    let mut back = two_parts(Part::Toolbar);
    assert_eq!(screen.press(&mut back, Named::Enter), (vec![3], true));
}

#[test]
fn a_click_takes_the_keyboard_away() {
    let mut screen = Screen::new(WINDOW);
    let mut view = two_parts(Part::Toolbar);
    screen.step(&mut view, Part::Toolbar, To::First);
    let click = mouse::Event::ButtonPressed(mouse::Button::Left);
    let _ = screen.hear(&mut view, &Event::Mouse(click));
    assert_eq!(screen.seen(&mut view, Part::Toolbar).0, None);
}

#[test]
fn left_and_right_move_a_slider_and_then_it_is_let_go() {
    let mut screen = Screen::new(WINDOW);
    let style = Style::new(&Prefs::default(), None).with_keys(true);
    let own = slider(0..=10, 5, |value| value).step(1);
    let mut view = part(Part::Over, style.slides(own, Some(100)));
    screen.step(&mut view, Part::Over, To::First);
    let right = screen.press(&mut view, Named::ArrowRight);
    assert_eq!(right, (vec![6, 100], true));
    let left = screen.press(&mut view, Named::ArrowLeft);
    assert_eq!(left.0.last(), Some(&100));
    assert!(left.0[0] < 6 && left.1);
    // Up and down go to the next setting.
    assert_eq!(screen.press(&mut view, Named::ArrowUp), (vec![], false));
}

#[test]
fn a_text_field_is_one_of_them() {
    let mut screen = Screen::new(WINDOW);
    let style = Style::new(&Prefs::default(), None).with_keys(true);
    let field = text_input("", "").on_input(|_| 0);
    let own = style.reached(button("").on_press(1), true);
    let mut view = part(Part::Toolbar, column![own, field]);
    screen.step(&mut view, Part::Toolbar, To::Previous);
    assert_eq!(screen.seen(&mut view, Part::Toolbar), (Some(1), 2));
    assert_eq!(screen.press(&mut view, Named::Tab), (vec![], false));
}

#[test]
fn what_gets_the_keyboard_comes_into_view() {
    let frame = Rectangle::new(iced::Point::new(0.0, 100.0), Size::new(100.0, 200.0));
    let at = |y: f32| Rectangle::new(iced::Point::new(0.0, y), Size::new(50.0, 30.0));
    assert_eq!(scroll_to_show(at(150.0), frame, 0.0), None);
    assert_eq!(scroll_to_show(at(600.0), frame, 0.0), Some(344.0));
    assert_eq!(scroll_to_show(at(600.0), frame, 400.0), None);
    assert_eq!(scroll_to_show(at(105.0), frame, 300.0), Some(0.0));

    let mut screen = Screen::new(WINDOW);
    let style = Style::new(&Prefs::default(), None).with_keys(true);
    let own = |number| style.reached(button("").on_press(number).height(30), true);
    let list = column![own(1), space().height(900), own(2)];
    let mut view = part(Part::Over, scrollable(list).height(200));
    screen.step(&mut view, Part::Over, To::Previous);
    assert_eq!(screen.press(&mut view, Named::Enter), (vec![2], true));
}

#[test]
fn f6_goes_to_the_parts_that_are_there_and_comes_back() {
    let there = [Part::Pages, Part::Sidebar, Part::Toolbar, Part::Tabs];
    let next = |part: Part, forward| part.next(forward, |part| there.contains(&part));
    let mut at = Part::Pages;
    for expected in [Part::Sidebar, Part::Toolbar, Part::Tabs, Part::Pages] {
        at = next(at, true);
        assert_eq!(at, expected);
    }
    assert_eq!(next(Part::Pages, false), Part::Tabs);
    // From one that has just gone.
    assert_eq!(next(Part::Box, true), Part::Sidebar);
}

/// Stands for something that can be clicked, whether the keyboard reaches it or not.
pub(crate) struct Clicked;

impl Screen {
    /// All that is written there, but for names, which may be cut.
    pub(crate) fn words<M>(&mut self, view: &mut Element<'_, M>) -> Vec<String> {
        struct All(Vec<String>);
        impl Operation for All {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn text(&mut self, _: Option<&Id>, _: Rectangle, text: &str) {
                self.0.push(text.into());
            }
        }
        let node = self.lay_out(view);
        let mut all = All(Vec::new());
        let widget = view.as_widget_mut();
        widget.operate(&mut self.tree, Layout::new(&node), &self.renderer, &mut all);
        all.0
    }

    /// Where everything is that can be clicked.
    pub(crate) fn clicked<M>(&mut self, view: &mut Element<'_, M>) -> Vec<Rectangle> {
        struct All(Vec<Rectangle>);
        impl Operation for All {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn custom(&mut self, _: Option<&Id>, at: Rectangle, state: &mut dyn std::any::Any) {
                if state.is::<Clicked>() {
                    self.0.push(at);
                }
            }
        }
        let node = self.lay_out(view);
        let mut all = All(Vec::new());
        let widget = view.as_widget_mut();
        widget.operate(&mut self.tree, Layout::new(&node), &self.renderer, &mut all);
        all.0
    }
}

/// A key that a text field does not hear must not move its caret, wherever that is.
#[test]
fn a_field_that_has_the_keyboard_keeps_its_caret() {
    let field = |typed: &'static str| -> Element<'_, String> {
        column![
            text_input("", typed).id("own").on_input(|typed| typed),
            text_input("", "other").id("other").on_input(|typed| typed),
        ]
        .into()
    };
    let mut screen = Screen::new(WINDOW);
    let mut view = field("title");
    let run = |screen: &mut Screen, view: &mut Element<'_, String>, id: &'static str| {
        let node = screen.lay_out(view);
        let mut keep = Keep(id.into());
        let keep: &mut dyn Operation<()> = &mut keep;
        let mut keep = iced::advanced::widget::operation::black_box(keep);
        let widget = view.as_widget_mut();
        widget.operate(
            &mut screen.tree,
            Layout::new(&node),
            &screen.renderer,
            &mut keep,
        );
    };
    let write = |screen: &mut Screen, view: &mut Element<'_, String>| {
        let key = keyboard::Key::Character("x".into());
        let event = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyX),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: Some("x".into()),
            repeat: false,
        };
        screen.hear(view, &Event::Keyboard(event)).0
    };
    assert!(write(&mut screen, &mut view).is_empty(), "nobody has it");
    // One that had not the keyboard gets it, behind its last letter.
    run(&mut screen, &mut view, "own");
    assert_eq!(write(&mut screen, &mut view), ["titlex"]);
    let mut view = field("title");
    screen.press(&mut view, Named::Home);
    screen.press(&mut view, Named::ArrowRight);
    run(&mut screen, &mut view, "own");
    assert_eq!(write(&mut screen, &mut view), ["txitle"]);
    // The other one takes it.
    run(&mut screen, &mut view, "other");
    assert_eq!(write(&mut screen, &mut view), ["otherx"]);
}
