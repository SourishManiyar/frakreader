//! A row of the outline while that is changed: it can be clicked, dragged and asked for its menu. Iced's
//! button only hears a whole click.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, layout, overlay, renderer};
use iced::mouse;
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector};

use crate::style::{CORNER, Colours, chosen_frame};

/// What the mouse does to it.
#[derive(Clone, Debug)]
pub struct Presses<Message> {
    /// The button went down on it.
    pub hold: Message,
    pub right: Message,
}

pub struct Entry<'a, Message> {
    row: Element<'a, Message>,
    /// Nothing while another one is dragged.
    presses: Option<Presses<Message>>,
    /// It is the chosen one, or the one that is dragged.
    on: bool,
    colours: Colours,
}

impl<'a, Message> Entry<'a, Message> {
    pub fn new(
        row: impl Into<Element<'a, Message>>,
        presses: Option<Presses<Message>>,
        on: bool,
        colours: Colours,
    ) -> Self {
        Self {
            row: row.into(),
            presses,
            on,
            colours,
        }
    }
}

#[derive(Default)]
struct State {
    hovered: bool,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Entry<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.row)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.row));
    }

    fn size(&self) -> Size<Length> {
        self.row.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let row = self.row.as_widget_mut();
        let row = row.layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(row.size(), vec![row])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(own) = layout.children().next() {
            let row = self.row.as_widget_mut();
            row.operate(&mut tree.children[0], own, renderer, operation);
        }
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
        let is_over = cursor.is_over(layout.bounds());
        let state: &mut State = tree.state.downcast_mut();
        if std::mem::replace(&mut state.hovered, is_over) != is_over {
            shell.request_redraw();
        }
        if let Some(own) = layout.children().next() {
            let (row, tree) = (self.row.as_widget_mut(), &mut tree.children[0]);
            row.update(
                tree, event, own, cursor, renderer, clipboard, shell, viewport,
            );
        }
        let Some(presses) = self.presses.as_ref().filter(|_| is_over) else {
            return;
        };
        let message = match event {
            _ if shell.is_event_captured() => return,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => &presses.hold,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => &presses.right,
            _ => return,
        };
        shell.publish(message.clone());
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !cursor.is_over(layout.bounds()) {
            return mouse::Interaction::None;
        }
        let own = layout.children().next().map(|own| {
            let row = self.row.as_widget();
            row.mouse_interaction(&tree.children[0], own, cursor, viewport, renderer)
        });
        match own.unwrap_or_default() {
            mouse::Interaction::None if self.presses.is_some() => mouse::Interaction::Pointer,
            other => other,
        }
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
        let bounds = layout.bounds();
        let is_over = cursor.is_over(bounds) && self.presses.is_some();
        let hovered = is_over.then_some(self.colours.hover);
        if let Some(colour) = self.on.then_some(self.colours.accent_soft).or(hovered) {
            let quad = renderer::Quad {
                bounds,
                border: chosen_frame(self.on, CORNER, self.colours),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, colour);
        }
        if let Some(own) = layout.children().next() {
            let (row, tree) = (self.row.as_widget(), &tree.children[0]);
            row.draw(tree, renderer, theme, style, own, cursor, viewport);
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
        let own = layout.children().next()?;
        let row = self.row.as_widget_mut();
        row.overlay(&mut tree.children[0], own, renderer, viewport, translation)
    }
}

impl<'a, Message: Clone + 'a> From<Entry<'a, Message>> for Element<'a, Message> {
    fn from(entry: Entry<'a, Message>) -> Self {
        Self::new(entry)
    }
}
