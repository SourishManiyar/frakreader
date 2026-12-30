//! The app's name, and where its logo goes.

use iced::widget::{stack, text};
use iced::{Color, Element, Font};

/// In small letters everywhere, also at the beginning of a sentence.
pub const NAME: &str = "frakreader";
pub const WEBSITE: &str = "https://sourishmaniyar.github.io/frakreader/";
/// The page for reporting errors.
pub const REPORT: &str = "https://github.com/SourishManiyar/frakreader/issues";

/// The version as people see it. Cargo wants three numbers, but the last one only counts versions that
/// mend errors: 0.9, and then 0.9.1.
pub fn version() -> &'static str {
    let version = env!("CARGO_PKG_VERSION");
    version.strip_suffix(".0").unwrap_or(version)
}

/// How the desktop tells our windows from those of other programs.
pub const APPLICATION_ID: &str = "frakreader";

/// The colours of the logo, from back to front: the cover, the edges of the pages, the pages and
/// the letter. `fonts/logo.ttf` has a character for each.
const LOGO: [Color; 4] = [
    Color::from_rgb8(28, 75, 67),
    Color::from_rgb8(141, 169, 154),
    Color::from_rgb8(240, 240, 231),
    Color::from_rgb8(28, 75, 67),
];

pub fn logo<'a, Message: 'a>(side: f32) -> Element<'a, Message> {
    let layers = ('\u{E000}'..).zip(LOGO).map(|(layer, colour)| {
        let layer = text(layer)
            .font(Font::with_name("frakreader Logo"))
            .size(side);
        layer.line_height(1.0).color(colour).into()
    });
    stack(layers).width(side).height(side).into()
}
