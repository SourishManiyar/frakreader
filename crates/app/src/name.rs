//! A name on one line that ends in "…" where there is too little room for it, never in the middle of a
//! letter. `hint.rs` shows it whole.

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::text::{self as advanced, Paragraph as _};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Layout, Text, Widget, layout, renderer};
use iced::{Color, Element, Font, Length, Rectangle, Size, Theme, mouse};

use crate::graph::cut_late;

/// The height of a line, in sizes of the font.
const LINE: f32 = 1.3;

pub struct Name {
    whole: String,
    font: Font,
    size: f32,
    /// That of what is around it, if there is none.
    colour: Option<Color>,
    width: Length,
    /// What stands beside it and needs this much room.
    leaving: f32,
}

impl Name {
    pub fn new(whole: String, font: Font, size: f32) -> Self {
        Self {
            whole,
            font,
            size,
            colour: None,
            width: Length::Shrink,
            leaving: 0.0,
        }
    }

    pub fn font(self, font: Font) -> Self {
        Self { font, ..self }
    }

    pub fn size(self, size: f32) -> Self {
        Self { size, ..self }
    }

    pub fn color(self, colour: Color) -> Self {
        Self {
            colour: Some(colour),
            ..self
        }
    }

    pub fn width(self, width: impl Into<Length>) -> Self {
        Self {
            width: width.into(),
            ..self
        }
    }

    pub fn leaving(self, leaving: f32) -> Self {
        Self { leaving, ..self }
    }

    pub fn whole(&self) -> &str {
        &self.whole
    }

    fn letters<'a>(&self, content: &'a str) -> Text<&'a str, Font> {
        Text {
            content,
            bounds: Size::INFINITE,
            size: self.size.into(),
            line_height: advanced::LineHeight::Relative(LINE),
            font: self.font,
            align_x: advanced::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: advanced::Shaping::Auto,
            wrapping: advanced::Wrapping::None,
        }
    }
}

/// What was made of it, which stays while nothing changes.
#[derive(Default)]
pub struct State {
    made_of: Option<(String, Font, f32)>,
    /// The width of the whole name.
    needed: f32,
    /// The room that there was, and what is shown in it.
    room: f32,
    shown: Paragraph,
    is_cut: bool,
}

impl State {
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    fn fit(&mut self, name: &Name, room: f32) {
        let is_same = self.made_of.as_ref().is_some_and(|(whole, font, size)| {
            *whole == name.whole && *font == name.font && *size == name.size
        });
        let fits = |needed: f32| needed <= room + 0.5;
        if is_same && (self.room == room || !self.is_cut && fits(self.needed)) {
            return;
        }
        let of = |words: &str| Paragraph::with_text(name.letters(words));
        self.shown = of(&name.whole);
        self.needed = self.shown.min_width();
        self.is_cut = !fits(self.needed);
        if self.is_cut {
            let short = cut_late(&name.whole, room.max(0.0), &|words| of(words).min_width());
            self.shown = of(&short);
        }
        self.room = room;
        self.made_of = Some((name.whole.clone(), name.font, name.size));
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Name {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let state: &mut State = tree.state.downcast_mut();
        let limits = limits.width(self.width);
        state.fit(self, limits.max().width - self.leaving);
        let own = Size::new(state.shown.min_width().ceil(), self.size * LINE);
        layout::Node::new(limits.resolve(self.width, Length::Shrink, own))
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state: &State = tree.state.downcast_ref();
        advanced::Renderer::fill_paragraph(
            renderer,
            &state.shown,
            layout.bounds().position(),
            self.colour.unwrap_or(style.text_color),
            *viewport,
        );
    }
}

impl<'a, Message: 'a> From<Name> for Element<'a, Message> {
    fn from(name: Name) -> Self {
        Self::new(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_ends_in_dots_only_where_it_has_no_room() {
        let name = Name::new("The general case, once more".into(), Font::DEFAULT, 14.0);
        let mut state = State::default();
        state.fit(&name, 1000.0);
        let whole = state.needed;
        assert!(!state.is_cut() && whole > 100.0);
        for room in [whole + 1.0, whole * 0.7, 60.0, 5.0, -3.0, whole + 1.0] {
            state.fit(&name, room);
            assert_eq!(state.is_cut(), room < whole, "{room}");
            assert_eq!(state.needed, whole);
            // The dots alone may need more.
            let shown = state.shown.min_width();
            assert!(shown <= room.max(20.0), "{room}: {shown}");
        }
        state.fit(&Name::new("Other".into(), Font::DEFAULT, 14.0), whole + 1.0);
        assert!(state.needed < whole && !state.is_cut());
    }
}
