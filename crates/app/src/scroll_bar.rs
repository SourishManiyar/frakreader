//! A vertical scroll bar for a view that does its own scrolling.
//!
//! Iced's own scroll bar belongs to a widget that keeps the position in 32-bit numbers
//! and cannot keep the page still when sizes above it change.

use crate::style::SCROLLER;
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{Border, Color, Element, Event, Fill, Length, Rectangle, Size, Theme, border};

/// In logical pixels.
pub const WIDTH: f32 = 14.0;
const SHORTEST_HANDLE: f32 = 32.0;

pub struct ScrollBar<Message> {
    /// How far the view can scroll, and how far it has.
    range: f64,
    position: f64,
    /// The share of the document that is visible.
    visible: f64,
    /// It must stand out from the pages, which need not have the colours of the window.
    ink: Color,
    on_scroll: fn(f64) -> Message,
}

impl<Message> ScrollBar<Message> {
    pub fn new(
        position: f64,
        range: f64,
        height: f64,
        ink: Color,
        on_scroll: fn(f64) -> Message,
    ) -> Self {
        Self {
            range,
            position,
            visible: if height > 0.0 {
                1.0 - range / height
            } else {
                1.0
            },
            ink,
            on_scroll,
        }
    }

    /// The top of the handle and its length, inside a track of this length.
    fn handle(&self, track: f32) -> (f32, f32) {
        let length = (f64::from(track) * self.visible) as f32;
        let length = length.max(SHORTEST_HANDLE).min(track);
        let progress = if self.range > 0.0 {
            (self.position / self.range).clamp(0.0, 1.0)
        } else {
            0.0
        };
        ((f64::from(track - length) * progress) as f32, length)
    }

    /// The position at which the handle's top is here.
    fn position_at(&self, handle_top: f32, track: f32) -> f64 {
        let (_, length) = self.handle(track);
        let free = f64::from(track - length);
        if free <= 0.0 {
            return 0.0;
        }
        (f64::from(handle_top) / free).clamp(0.0, 1.0) * self.range
    }
}

/// How far below the handle's top it was taken hold of, while it is being dragged.
#[derive(Default)]
struct Held(Option<f32>);

impl<Message, Renderer: renderer::Renderer> Widget<Message, Theme, Renderer>
    for ScrollBar<Message>
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(WIDTH), Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, WIDTH, Fill)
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
        let bounds = layout.bounds();
        let held: &mut Held = tree.state.downcast_mut();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_in(bounds) else {
                    return;
                };
                let (top, length) = self.handle(bounds.height);
                if (top..top + length).contains(&at.y) {
                    held.0 = Some(at.y - top);
                } else {
                    // Beside the handle: bring its middle here, ready to be dragged.
                    held.0 = Some(length / 2.0);
                    let position = self.position_at(at.y - length / 2.0, bounds.height);
                    shell.publish((self.on_scroll)(position));
                }
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => held.0 = None,
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(grip) = held.0 {
                    let top = position.y - bounds.y - grip;
                    shell.publish((self.on_scroll)(self.position_at(top, bounds.height)));
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
    ) {
        if self.range <= 0.0 {
            return;
        }
        let bounds = layout.bounds();
        let (top, length) = self.handle(bounds.height);
        let held: &Held = tree.state.downcast_ref();
        let active = held.0.is_some() || cursor.is_over(bounds);
        let ink = self.ink;
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + 3.0,
                    y: bounds.y + top,
                    width: bounds.width - 6.0,
                    height: length,
                },
                border: Border {
                    radius: border::radius(4.0),
                    ..Border::default()
                },
                ..renderer::Quad::default()
            },
            ink.scale_alpha(if active { 1.0 } else { SCROLLER }),
        );
    }
}

impl<'a, Message: 'a, Renderer: renderer::Renderer + 'a> From<ScrollBar<Message>>
    for Element<'a, Message, Theme, Renderer>
{
    fn from(bar: ScrollBar<Message>) -> Self {
        Self::new(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(position: f64, range: f64, height: f64) -> ScrollBar<f64> {
        ScrollBar::new(position, range, height, Color::BLACK, |position| position)
    }

    #[test]
    fn the_handle_shows_the_position_and_leads_back_to_it() {
        for (position, height) in [
            (0.0, 5000.0),
            (1234.5, 5000.0),
            (4000.0, 5000.0),
            (9e6, 1e7),
        ] {
            let bar = bar(position, height - 1000.0, height);
            let (top, length) = bar.handle(1000.0);
            assert!(top >= 0.0 && top + length <= 1000.01);
            let back = bar.position_at(top, 1000.0);
            assert!((back - position).abs() < height * 1e-6, "{back} {position}");
        }
    }

    #[test]
    fn dragging_past_the_ends_stops_there() {
        let bar = bar(0.0, 4000.0, 5000.0);
        assert_eq!(bar.position_at(-50.0, 1000.0), 0.0);
        assert_eq!(bar.position_at(5000.0, 1000.0), 4000.0);
        assert_eq!(
            super::ScrollBar::position_at(&self::bar(0.0, 0.0, 10.0), 5.0, 1000.0),
            0.0
        );
    }
}
