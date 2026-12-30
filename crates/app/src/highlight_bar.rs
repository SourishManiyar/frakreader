//! The small bar with the colours for highlights. It shows beside text that has been
//! selected, and beside a highlight that was clicked.

use frakreader_model::Rgb;
use iced::widget::{button, container, opaque, pin, row};
use iced::{Center, Element, Point, Size, border, mouse, widget};

use crate::look::Reading;
use crate::style::{self, INKS, Icon, Style};
use crate::viewer::Message;

/// What was pressed in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InBar {
    Colour(Rgb),
    Remove,
    /// The selected words refer to something.
    Refer,
}

/// The space between two buttons, and that around all of them.
const GAP: f32 = 2.0;
const AROUND: f32 = 5.0;

/// How large it is: the colours, and the button that removes a highlight or makes a reference of a
/// selection.
pub fn size(style: &Style) -> Size {
    let buttons = (INKS.len() + 1) as f32;
    let side = style.small_side();
    Size::new(
        buttons * (side + GAP) - GAP + 2.0 * AROUND,
        side + 2.0 * AROUND,
    )
}

/// `chosen` has a ring: the colour of the highlight, or the one that the key H takes.
pub fn view<'a>(
    style: &Style,
    reading: Reading,
    at: Point,
    chosen: Rgb,
    can_remove: bool,
) -> Element<'a, Message> {
    let side = style.small_side();
    let colours = style.colours;
    let inks = INKS.map(|ink| {
        let colour = style::on_paper(ink.on_white, reading);
        let is_chosen = ink.on_white == chosen;
        let round = side - 10.0;
        let sample = container(widget::space().width(round).height(round));
        let sample = sample.style(move |_| container::Style {
            border: border::rounded(round / 2.0).width(1).color(colours.soft),
            ..container::background(colour)
        });
        let ring = container(sample).center(side - 4.0);
        let ring = ring.style(move |_| container::Style {
            border: border::rounded(side / 2.0)
                .width(if is_chosen { 2 } else { 0 })
                .color(colours.ink),
            ..container::Style::default()
        });
        let button = button(container(ring).center(side))
            .on_press(Message::InBar(InBar::Colour(ink.on_white)))
            .padding(0)
            .style(style.round(side));
        style.hinted_above(style.reached(button, true), ink.name)
    });
    let (icon, hint, action) = if can_remove {
        (Icon::Trash, "Remove the highlight", InBar::Remove)
    } else {
        (Icon::Uses, "Make it a reference… (R)", InBar::Refer)
    };
    let last = style.small_button(icon, hint, Some(Message::InBar(action)), false);
    let bar = row(inks).push(last).spacing(GAP).align_y(Center);
    let bar = container(bar).padding(AROUND).style(style.card());
    let bar = widget::mouse_area(bar).interaction(mouse::Interaction::Pointer);
    pin(opaque(bar)).position(at).into()
}
