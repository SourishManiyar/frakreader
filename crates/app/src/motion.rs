//! Small movements: what opens slides, fades or grows into its place, in an eighth of a second. What
//! closes is gone at once, so that nobody ever waits.
//!
//! Everything has its place from the first moment, so a click counts at once, and no page is rendered
//! or laid out anew. Only the drawing is moved. When nothing moves, no frames are asked for.

use std::time::Duration;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::time::Instant;
use iced::{Element, Event, Length, Rectangle, Size, Theme, Transformation, Vector, mouse};

/// How long a movement takes.
const LASTS: Duration = Duration::from_millis(130);
/// How far a side of the window slides, in logical pixels, or its width if that is less.
const SLIDES: f32 = 120.0;

/// What can open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Sidebar,
    Panel,
    Box,
    /// A menu of the toolbar or the settings.
    Over,
    /// The small menu beside a button.
    Menu,
    Question,
    /// The graph over the pages.
    Graph,
}

impl Part {
    pub const ALL: [Self; 7] = [
        Self::Sidebar,
        Self::Panel,
        Self::Box,
        Self::Over,
        Self::Menu,
        Self::Question,
        Self::Graph,
    ];
}

/// What moves now.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    /// Since when. Nothing until its first frame.
    moving: Vec<(Part, Option<Instant>)>,
    now: Option<Instant>,
}

impl Motion {
    pub fn begin(&mut self, part: Part) {
        self.end(part);
        self.moving.push((part, None));
    }

    pub fn end(&mut self, part: Part) {
        self.moving.retain(|(own, _)| *own != part);
    }

    pub fn is_moving(&self) -> bool {
        !self.moving.is_empty()
    }

    /// Called for each frame.
    pub fn advance(&mut self, now: Instant) {
        self.now = Some(now);
        for (_, since) in &mut self.moving {
            since.get_or_insert(now);
        }
        let lasts = |since: Instant| now.saturating_duration_since(since) < LASTS;
        self.moving.retain(|(_, since)| since.is_some_and(lasts));
    }

    /// How much of its way something has gone, from 0 to 1, which is where it stays. It begins fast
    /// and ends slowly.
    pub fn part(&self, part: Part) -> f32 {
        let Some((_, since)) = self.moving.iter().find(|(own, _)| *own == part) else {
            return 1.0;
        };
        let since = since.zip(self.now);
        let age = since.map_or(Duration::ZERO, |(since, now)| {
            now.saturating_duration_since(since)
        });
        let left = 1.0 - (age.as_secs_f32() / LASTS.as_secs_f32()).min(1.0);
        1.0 - left.powi(3)
    }
}

/// Where something is drawn that is on its way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    /// It comes from this side: the left one if this is negative.
    Slides(f32),
    /// It grows out of its upper right corner, from this part of its size.
    Grows(f32),
}

/// Something that is drawn on its way to its place.
pub struct Moved<'a, Message> {
    content: Element<'a, Message>,
    way: Way,
    /// How much of the way it has gone.
    part: f32,
}

impl<'a, Message> Moved<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>, way: Way, part: f32) -> Self {
        Self {
            content: content.into(),
            way,
            part,
        }
    }

    fn transformation(&self, bounds: Rectangle) -> Option<Transformation> {
        if self.part >= 1.0 {
            return None;
        }
        Some(match self.way {
            Way::Slides(side) => {
                let far = bounds.width.min(SLIDES) * (1.0 - self.part);
                // On whole pixels, or the letters would tremble.
                Transformation::translate((far * side.signum()).round(), 0.0)
            }
            Way::Grows(from) => {
                let size = from + (1.0 - from) * self.part;
                let corner = Vector::new(bounds.x + bounds.width, bounds.y) * (1.0 - size);
                Transformation::translate(corner.x, corner.y) * Transformation::scale(size)
            }
        })
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Moved<'_, Message> {
    fn tag(&self) -> tree::Tag {
        self.content.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.content.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.content.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.content.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            tree, event, layout, cursor, renderer, clipboard, shell, viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget();
        let draw = |renderer: &mut iced::Renderer| {
            content.draw(tree, renderer, theme, style, layout, cursor, viewport);
        };
        match self.transformation(layout.bounds()) {
            Some(moved) => renderer::Renderer::with_transformation(renderer, moved, draw),
            None => draw(renderer),
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(tree, layout, renderer, viewport, translation)
    }
}

impl<'a, Message: 'a> From<Moved<'a, Message>> for Element<'a, Message> {
    fn from(moved: Moved<'a, Message>) -> Self {
        Self::new(moved)
    }
}

#[cfg(test)]
mod tests {
    use iced::Point;
    use iced::widget::space;

    use super::*;

    #[test]
    fn a_movement_begins_with_its_first_frame_and_ends_by_itself() {
        let mut motion = Motion::default();
        assert_eq!((motion.part(Part::Box), motion.is_moving()), (1.0, false));
        motion.begin(Part::Box);
        // However late that comes, nothing is left out.
        assert_eq!((motion.part(Part::Box), motion.is_moving()), (0.0, true));
        let start = Instant::now();
        let mut before = -1.0;
        for frame in 0..8 {
            motion.advance(start + Duration::from_millis(16 * frame));
            let part = motion.part(Part::Box);
            assert!(part > before && part < 1.0, "{frame}: {part}");
            assert_eq!(motion.part(Part::Panel), 1.0);
            before = part;
        }
        assert!(before > 0.99, "the end is slow");
        motion.advance(start + LASTS);
        assert_eq!((motion.part(Part::Box), motion.is_moving()), (1.0, false));
        assert!(LASTS <= Duration::from_millis(150));
    }

    #[test]
    fn what_closes_and_opens_again_begins_anew() {
        let mut motion = Motion::default();
        let start = Instant::now();
        motion.begin(Part::Over);
        motion.advance(start);
        motion.advance(start + LASTS / 2);
        assert!(motion.part(Part::Over) > 0.5);
        motion.begin(Part::Over);
        assert_eq!(motion.part(Part::Over), 0.0);
        motion.end(Part::Over);
        assert!(!motion.is_moving());
    }

    #[test]
    fn it_ends_exactly_at_its_place() {
        let bounds = Rectangle::new(Point::new(100.0, 50.0), Size::new(400.0, 300.0));
        let at = |way, part| Moved::<()>::new(space(), way, part).transformation(bounds);
        for way in [Way::Slides(1.0), Way::Slides(-1.0), Way::Grows(0.4)] {
            assert_eq!(at(way, 1.0), None);
        }
        let place = |way, part| bounds * at(way, part).unwrap();
        assert_eq!(place(Way::Slides(1.0), 0.0).x, 220.0);
        assert_eq!(place(Way::Slides(-1.0), 0.5).x, 40.0);
        for part in [0.0, 0.3, 0.9] {
            let own = place(Way::Grows(0.4), part);
            assert!((own.x + own.width - 500.0).abs() < 0.01 && (own.y - 50.0).abs() < 0.01);
            let size = 0.4 + 0.6 * part;
            assert!((own.width - 400.0 * size).abs() < 0.01);
        }
    }
}
