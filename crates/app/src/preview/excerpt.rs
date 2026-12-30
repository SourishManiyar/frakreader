//! The part of a card that shows the paper. It draws like the pages do, and turns clicks on
//! links into messages.

use frakreader_render::Place;
use iced::widget::shader::{self, Action};
use iced::{Color, Event, Rectangle, mouse};

use crate::look::Look;
use crate::page::{LinkId, Origin, Piece, Primitive};
use crate::preview::cards::InBox;
use crate::style;
use crate::viewer::Message;

pub struct Paper {
    /// From back to front, each cut to what is to be seen.
    pub pieces: Vec<Piece>,
    /// What is highlighted in it.
    pub inked: Vec<(Place, Color)>,
    /// The links in view. In a hover preview there are none.
    pub links: Vec<(LinkId, Place)>,
    /// See [`crate::page::Pages`].
    pub inferred_links: bool,
    pub appeared: u64,
    pub highlight_links: bool,
    pub look: Look,
    pub scale_factor: f32,
    /// Less than 1 while the card fades in.
    pub opacity: f32,
}

impl Paper {
    fn link_at(&self, state: &State, cursor: mouse::Cursor, bounds: Rectangle) -> Option<LinkId> {
        let at = cursor.position_in(bounds)?;
        let scale = f64::from(self.scale_factor);
        let (x, y) = (f64::from(at.x) * scale, f64::from(at.y) * scale);
        let known = |id: &LinkId| id.origin != Origin::Index || state.known == self.appeared;
        let mut links = self.links.iter().rev();
        let link = links.find(|(id, place)| known(id) && place.contains(x, y));
        link.map(|(id, _)| *id)
    }

    fn can_click(&self, link: LinkId) -> bool {
        link.origin != Origin::Index || self.inferred_links
    }
}

#[derive(Default)]
pub struct State {
    /// The link on which the button went down.
    pressed: Option<LinkId>,
    /// See [`crate::page::Pages::appeared`].
    known: u64,
}

impl shader::Program<Message> for Paper {
    type State = State;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                state.known = self.appeared;
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let link = self.link_at(state, cursor, bounds);
                state.pressed = link.filter(|link| self.can_click(*link));
                None
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let link = state.pressed.take()?;
                let same = self.link_at(state, cursor, bounds) == Some(link);
                same.then(|| Action::publish(Message::Follow(link)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                // Anywhere else the box closes.
                let link = self.link_at(state, cursor, bounds)?;
                Some(Action::publish(Message::InBox(InBox::Show(link))).and_capture())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        let link = self.link_at(state, cursor, bounds);
        if link.is_some_and(|link| self.can_click(link)) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(&self, state: &Self::State, cursor: mouse::Cursor, bounds: Rectangle) -> Primitive {
        let hovered = self.link_at(state, cursor, bounds);
        let colours = style::marks(self.look.reading);
        let links = self.links.iter();
        let links = links.filter(|(id, _)| self.highlight_links && self.can_click(*id));
        let links = links.map(|(id, place)| (*place, colours.of(id.origin, hovered == Some(*id))));
        let marks = self.inked.iter().copied().chain(links);
        Primitive::new(self.pieces.clone(), marks.collect(), self.look).with_opacity(self.opacity)
    }
}
