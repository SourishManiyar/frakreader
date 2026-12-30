//! Words beside something while the cursor rests on it: what a button does, or a name of which there is
//! only a part. Iced's tooltip does the work. This lets it wait, go away with a click, and stay away
//! from a name that is seen whole.

use std::time::Duration;

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::widget::tooltip;
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector, mouse};

use crate::name::{self, Name};

/// How long the cursor must rest.
const WAIT: Duration = Duration::from_millis(500);
/// Between it and the words.
const GAP: f32 = 4.0;

pub struct Hinted<'a, Message> {
    /// Iced's, around the content.
    content: Element<'a, Message>,
    of_name: bool,
}

#[derive(Default)]
struct State {
    /// It was clicked since the cursor came.
    is_known: bool,
}

impl<'a, Message: 'a> Hinted<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        hint: Element<'a, Message>,
        at: tooltip::Position,
    ) -> Self {
        let content = tooltip(content, hint, at).delay(WAIT).gap(GAP);
        Self {
            content: content.into(),
            of_name: false,
        }
    }

    /// Only shown if the name did not fit.
    pub fn of_name(name: Name, hint: Element<'a, Message>) -> Self {
        let at = tooltip::Position::Bottom;
        Self {
            of_name: true,
            ..Self::new(name, hint, at)
        }
    }

    fn is_wanted(&self, tree: &Tree) -> bool {
        let state: &State = tree.state.downcast_ref();
        // Within Iced's.
        let name = || -> &name::State { tree.children[0].children[0].state.downcast_ref() };
        !state.is_known && (!self.of_name || name().is_cut())
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Hinted<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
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
        if let Event::Mouse(event) = event {
            let state: &mut State = tree.state.downcast_mut();
            let is_over = cursor.is_over(layout.bounds());
            let clicks = matches!(event, mouse::Event::ButtonPressed(_));
            let is_known = is_over && (state.is_known || clicks);
            if std::mem::replace(&mut state.is_known, is_known) != is_known {
                shell.invalidate_layout();
                shell.request_redraw();
            }
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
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
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        if !self.is_wanted(tree) {
            return None;
        }
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Hinted<'a, Message>> for Element<'a, Message> {
    fn from(hinted: Hinted<'a, Message>) -> Self {
        Self::new(hinted)
    }
}

#[cfg(test)]
mod tests {
    use iced::Point;
    use iced::widget::{column, container};

    use super::*;
    use crate::prefs::Prefs;
    use crate::reach::tests::Screen;
    use crate::style::{Icon, Style};

    #[test]
    fn a_hint_comes_after_a_while_and_goes_with_a_click() {
        let mut screen = Screen::new(Size::new(300.0, 200.0));
        let style = Style::new(&Prefs::default(), None);
        let mut view = container(style.small_button(Icon::Close, "Close", Some(1), false)).into();
        let on_it = Point::new(10.0, 10.0);
        assert!(!screen.shows_after(&mut view, on_it, WAIT / 5));
        assert!(screen.shows_after(&mut view, on_it, WAIT));
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let cursor = mouse::Cursor::Available(on_it);
        let _ = screen.hear_at(&mut view, &click, cursor);
        assert!(!screen.shows(&mut view), "it has done its work");
        // Another time it is there again.
        assert!(!screen.shows_after(&mut view, Point::new(200.0, 100.0), Duration::ZERO));
        assert!(!screen.shows_after(&mut view, on_it, Duration::ZERO));
        assert!(screen.shows_after(&mut view, on_it, WAIT));
    }

    #[test]
    fn only_a_name_that_was_cut_is_shown_whole() {
        let style = Style::new(&Prefs::default(), None);
        for (width, is_cut) in [(60.0, true), (290.0, false)] {
            let mut screen = Screen::new(Size::new(300.0, 200.0));
            let name = style.whole::<()>(style.name("The general case").width(Length::Fill));
            let mut view = column![name].width(width).into();
            let shown = screen.shows_after(&mut view, Point::new(10.0, 8.0), WAIT / 5);
            assert!(!shown);
            let shown = screen.shows_after(&mut view, Point::new(10.0, 8.0), WAIT);
            assert_eq!(shown, is_cut, "{width}");
        }
    }
}
