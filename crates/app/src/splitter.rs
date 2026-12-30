//! A bar between two parts of the window, which can be dragged: the edge of the sidebar, and
//! what is between the two sides of a split view.

use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{Element, Event, Fill, Length, Point, Rectangle, Size, Theme};

/// In logical pixels.
pub const WIDTH: f32 = 5.0;
/// The same with dots.
pub const WITH_DOTS: f32 = 9.0;
/// The size of a dot, and how far they are apart from middle to middle.
const DOT: f32 = 4.0;
const DOTS_APART: f32 = 9.0;

pub struct Splitter<'a, Message> {
    /// Given how far the bar is to move from where it is now, to the right or down.
    on_drag: Box<dyn Fn(f32) -> Message + 'a>,
    on_double_click: Option<Message>,
    shown: bool,
    /// Three dots in the middle, to show that it can be moved.
    dots: bool,
    /// It lies between two parts that are above each other.
    lying: bool,
}

impl<'a, Message> Splitter<'a, Message> {
    pub fn new(shown: bool, on_drag: impl Fn(f32) -> Message + 'a) -> Self {
        Self {
            on_drag: Box::new(on_drag),
            on_double_click: None,
            shown,
            dots: false,
            lying: false,
        }
    }

    pub fn lying(self, lying: bool) -> Self {
        Self { lying, ..self }
    }

    pub fn with_dots(self) -> Self {
        Self { dots: true, ..self }
    }

    pub fn on_double_click(self, message: Message) -> Self {
        Self {
            on_double_click: Some(message),
            ..self
        }
    }

    fn along(&self, point: Point) -> f32 {
        if self.lying { point.y } else { point.x }
    }

    fn lengths(&self) -> (Length, Length) {
        let width = Length::Fixed(match (self.shown, self.dots) {
            (false, _) => 0.0,
            (true, false) => WIDTH,
            (true, true) => WITH_DOTS,
        });
        if self.lying {
            (Fill, width)
        } else {
            (width, Fill)
        }
    }
}

#[derive(Default)]
struct State {
    /// How far from its left or upper side it was taken hold of, while it is dragged.
    held: Option<f32>,
    click: Option<mouse::Click>,
}

impl<Message: Clone, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer>
    for Splitter<'_, Message>
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        let (width, height) = self.lengths();
        Size::new(width, height)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (width, height) = self.lengths();
        layout::atomic(limits, width, height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state: &mut State = tree.state.downcast_mut();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = cursor.position_over(layout.bounds()) {
                    let click = mouse::Click::new(at, mouse::Button::Left, state.click);
                    state.click = Some(click);
                    if click.kind() == mouse::click::Kind::Double
                        && let Some(message) = &self.on_double_click
                    {
                        shell.publish(message.clone());
                    } else {
                        let start = self.along(layout.bounds().position());
                        state.held = Some(self.along(at) - start);
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.held = None;
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(grip) = state.held {
                    let start = self.along(layout.bounds().position());
                    shell.publish((self.on_drag)(self.along(*position) - grip - start));
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let state: &State = tree.state.downcast_ref();
        if state.held.is_some() || cursor.is_over(layout.bounds()) {
            if self.lying {
                mouse::Interaction::ResizingVertically
            } else {
                mouse::Interaction::ResizingHorizontally
            }
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        let active = state.held.is_some() || cursor.is_over(layout.bounds());
        if self.shown {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: layout.bounds(),
                    ..renderer::Quad::default()
                },
                theme
                    .palette()
                    .text
                    .scale_alpha(if active { 0.35 } else { 0.08 }),
            );
        }
        if self.shown && self.dots {
            let middle = layout.bounds().center();
            for step in [-1.0, 0.0, 1.0] {
                let away = step * DOTS_APART;
                let (x, y) = if self.lying { (away, 0.0) } else { (0.0, away) };
                let corner = Point::new(middle.x + x - DOT / 2.0, middle.y + y - DOT / 2.0);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle::new(corner, Size::new(DOT, DOT)),
                        border: iced::border::rounded(DOT / 2.0),
                        ..renderer::Quad::default()
                    },
                    theme.palette().text.scale_alpha(0.75),
                );
            }
        }
    }
}

impl<'a, Message: Clone + 'a, Renderer: renderer::Renderer + 'a> From<Splitter<'a, Message>>
    for Element<'a, Message, Theme, Renderer>
{
    fn from(splitter: Splitter<'a, Message>) -> Self {
        Self::new(splitter)
    }
}
