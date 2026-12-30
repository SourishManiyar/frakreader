//! The parts the interface is made of: colours, sizes, icons, buttons and cards. Nothing
//! else in the app names a colour or a radius for the window.

use iced::font::{Family, Weight};
use iced::widget::{
    button, checkbox, container, row, scrollable, slider, text, text_input, toggler, tooltip,
};
use iced::{Border, Center, Color, Element, Font, Shadow, Theme, Vector, border, theme};

use frakreader_model::{Rgb, WebAddress};

use crate::hint::Hinted;
use crate::look::Reading;
use crate::name::Name;
use crate::page::Origin;
use crate::prefs::{AppTheme, Prefs, UiFont};
use crate::reach::Reach;

/// See `fonts/LICENSES`.
pub const FONTS: [&[u8]; 8] = [
    include_bytes!("../fonts/Inter-Regular.otf"),
    include_bytes!("../fonts/Inter-Medium.otf"),
    include_bytes!("../fonts/OpenSans-Regular.ttf"),
    include_bytes!("../fonts/OpenSans-Semibold.ttf"),
    include_bytes!("../fonts/NotoSerif-Regular.ttf"),
    include_bytes!("../fonts/NotoSerif-Bold.ttf"),
    include_bytes!("../fonts/icons.ttf"),
    include_bytes!("../fonts/logo.ttf"),
];
const ICONS: Font = Font {
    family: Family::Name("frakreader Icons"),
    ..Font::DEFAULT
};

/// The characters of `fonts/icons.ttf`, in the order of `fonts/icons.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Icon {
    Sidebar = 0xE000,
    Back,
    Forward,
    Minus,
    Plus,
    Close,
    Maximize,
    Restore,
    Sun,
    Moon,
    Book,
    Sliders,
    Down,
    Right,
    Check,
    Search,
    Up,
    More,
    List,
    Grid,
    Rotate,
    Pages,
    Split,
    Print,
    Pin,
    Panel,
    Trash,
    Save,
    Marker,
    Uses,
    Needs,
    Graph,
    /// See all of something.
    Whole,
    Enlarge,
    /// What the signs mean.
    Key,
    /// What the user has put right.
    Pencil,
    /// The first page alone, the others in pairs.
    Cover,
    /// Another tab comes beside this one.
    Join,
    /// One above the other.
    Below,
    Folder,
    Left,
    Undo,
    Redo,
    /// What can be dragged is taken hold of there.
    Handle,
}

/// The colours of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub background: Color,
    pub panel: Color,
    pub raised: Color,
    pub ink: Color,
    pub soft: Color,
    /// Between two parts, and around cards. Nothing depends on seeing it.
    pub line: Color,
    /// Around what is chosen, what is typed into, and other things whose frame says something. It
    /// stands out by 3 to 1 from everything that it can be on.
    pub edge: Color,
    pub hover: Color,
    pub accent: Color,
    pub accent_soft: Color,
    /// What is drawn on the accent, such as a tick.
    pub on_accent: Color,
    pub shadow: Color,
}

const fn hex(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

const LIGHT: Colours = Colours {
    background: hex(0xF3F4F7),
    panel: hex(0xFAFBFC),
    raised: hex(0xFFFFFF),
    ink: hex(0x1F232B),
    soft: hex(0x616876),
    line: hex(0xDFE2E8),
    edge: hex(0x7E8490),
    hover: hex(0xE6E8EE),
    accent: hex(0x3E5ED4),
    accent_soft: hex(0xE4E9FB),
    on_accent: hex(0xFFFFFF),
    shadow: Color::from_rgba(0.1, 0.12, 0.18, 0.18),
};
const DARK: Colours = Colours {
    background: hex(0x1B1D22),
    panel: hex(0x202329),
    raised: hex(0x2A2D35),
    ink: hex(0xE3E5EA),
    soft: hex(0x9AA1AF),
    line: hex(0x32363F),
    edge: hex(0x7B818D),
    hover: hex(0x31353E),
    accent: hex(0x93A9FF),
    accent_soft: hex(0x2D3552),
    on_accent: hex(0x1B1D22),
    shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
};

/// For what shows a piece of paper, such as a preview: the colours go with the page then.
const ON_WHITE: Colours = Colours {
    background: hex(0xFFFFFF),
    panel: hex(0xFFFFFF),
    ..LIGHT
};
const ON_SEPIA: Colours = Colours {
    background: hex(0xF6ECD6),
    panel: hex(0xF6ECD6),
    raised: hex(0xF6ECD6),
    ink: hex(0x3A2F20),
    soft: hex(0x6E5D43),
    line: hex(0xD8C8A5),
    edge: hex(0x88785C),
    hover: hex(0xE9DBBC),
    accent: hex(0x82551A),
    accent_soft: hex(0xEAD9B2),
    on_accent: hex(0xFFFFFF),
    shadow: Color::from_rgba(0.24, 0.18, 0.08, 0.28),
};
const ON_DARK: Colours = Colours {
    background: hex(0x1B1B1B),
    panel: hex(0x1B1B1B),
    raised: hex(0x1B1B1B),
    line: hex(0x4A4E58),
    shadow: Color::from_rgba(0.0, 0.0, 0.0, 0.75),
    ..DARK
};

/// Behind white text, dark enough for it in both themes.
const STRONG_ACCENT: Color = hex(0x3F5FD6);

/// Around the pages, and what stands out from it. This goes with the page, not with the
/// window, so that no bright strip is left beside a dark page.
pub fn desk(reading: Reading) -> (Color, Color) {
    match reading {
        Reading::Light => (hex(0xE4E6EB), hex(0x626977)),
        Reading::Sepia => (hex(0xE3D7BC), hex(0x6E5D43)),
        Reading::Dark => (hex(0x15171B), hex(0x9AA1AF)),
    }
}

/// What is laid over a page, like a highlighter pen: it colours the paper, not the ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marks {
    pub link: Color,
    pub link_hovered: Color,
    /// The same for what the app has worked out itself.
    pub inferred: Color,
    pub inferred_hovered: Color,
    /// Where a jump has led to.
    pub target: Color,
    pub selection: Color,
    /// What a search has found.
    pub found: Color,
    /// The one among them that was gone to last.
    pub current: Color,
}

/// These go with the page as well.
impl Marks {
    /// The colour of a link, where links are coloured.
    pub fn of(&self, origin: Origin, hovered: bool) -> Color {
        match (origin, hovered) {
            (Origin::Own, _) => Color::TRANSPARENT,
            (Origin::Document | Origin::ByHand, false) => self.link,
            (Origin::Document | Origin::ByHand, true) => self.link_hovered,
            (Origin::Index, false) => self.inferred,
            (Origin::Index, true) => self.inferred_hovered,
        }
    }
}

pub fn marks(reading: Reading) -> Marks {
    let ink = Color::from_rgba;
    match reading {
        Reading::Light | Reading::Sepia => {
            // Yellow alone would hardly show on yellow paper.
            let sepia = reading == Reading::Sepia;
            Marks {
                link: ink(0.05, 0.35, 0.85, 0.10),
                link_hovered: ink(0.05, 0.35, 0.85, 0.28),
                inferred: ink(0.0, 0.55, 0.45, 0.13),
                inferred_hovered: ink(0.0, 0.55, 0.45, 0.30),
                target: ink(1.0, 0.72, 0.0, 0.45),
                selection: ink(0.16, 0.36, 0.95, 0.27),
                found: if sepia {
                    ink(0.93, 0.62, 0.05, 0.42)
                } else {
                    ink(1.0, 0.80, 0.25, 0.50)
                },
                current: ink(1.0, 0.45, 0.05, 0.60),
            }
        }
        Reading::Dark => Marks {
            link: ink(0.45, 0.70, 1.0, 0.16),
            link_hovered: ink(0.45, 0.70, 1.0, 0.38),
            inferred: ink(0.30, 0.90, 0.70, 0.15),
            inferred_hovered: ink(0.30, 0.90, 0.70, 0.36),
            target: ink(1.0, 0.75, 0.2, 0.40),
            selection: ink(0.38, 0.55, 1.0, 0.42),
            found: ink(0.90, 0.66, 0.12, 0.42),
            current: ink(1.0, 0.48, 0.05, 0.62),
        },
    }
}

/// A colour for highlights. In a PDF it has the first one, for white paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    pub name: &'static str,
    pub on_white: Rgb,
    sepia: Color,
    dark: Color,
}

const fn rgb(rgb: u32) -> Rgb {
    Rgb([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8])
}

/// They were chosen by how far apart they are from each other and from the marks above, as
/// seen on the paper. A test looks after that.
pub const INKS: [Ink; 5] = [
    Ink {
        name: "Yellow",
        on_white: rgb(0xFFF433),
        sepia: hex(0xFAFF33),
        dark: hex(0x466400),
    },
    Ink {
        name: "Green",
        on_white: rgb(0x98DC7C),
        sepia: hex(0x8CD97A),
        dark: hex(0x084E14),
    },
    Ink {
        name: "Turquoise",
        on_white: rgb(0x5CEDEB),
        sepia: hex(0x4CF2FA),
        dark: hex(0x005A66),
    },
    Ink {
        name: "Pink",
        on_white: rgb(0xFF9ED4),
        sepia: hex(0xFF94CF),
        dark: hex(0x7E1853),
    },
    Ink {
        name: "Violet",
        on_white: rgb(0xB8A2FF),
        sepia: hex(0xB49EFF),
        dark: hex(0x5414A0),
    },
];

/// How a highlight is laid over a page, also in a colour that is none of ours.
pub fn highlight(Rgb(colour): Rgb, reading: Reading) -> Color {
    let ours = INKS.iter().find(|ink| ink.on_white.0 == colour);
    let [red, green, blue] = colour.map(|part| f32::from(part) / 255.0);
    let own = Color::from_rgb(red, green, blue);
    match (reading, ours) {
        (Reading::Light, _) => own,
        (Reading::Sepia, Some(ink)) => ink.sepia,
        (Reading::Sepia, None) => own,
        (Reading::Dark, Some(ink)) => ink.dark,
        (Reading::Dark, None) => {
            // On dark paper it shines instead of covering: its hue, as strong as ours.
            let least = red.min(green).min(blue);
            let range = red.max(green).max(blue) - least;
            if range < 0.05 {
                let grey = 0.1 + 0.3 * (1.0 - least);
                return Color::from_rgb(grey, grey, grey);
            }
            let strength = 0.25 + 0.2 * range;
            let part = |part: f32| (part - least) / range * strength;
            Color::from_rgb(part(red), part(green), part(blue))
        }
    }
}

/// What a mark makes of empty paper, as `page.wgsl` draws it.
fn laid_over_paper(mark: Color, reading: Reading) -> Color {
    let paper = paper(reading);
    let mix = |paper: f32, mark: f32| {
        if reading == Reading::Dark {
            paper + mark - paper * mark
        } else {
            paper * mark
        }
    };
    Color::from_rgb(
        mix(paper.r, mark.r),
        mix(paper.g, mark.g),
        mix(paper.b, mark.b),
    )
}

/// A highlight as it is seen on empty paper, for a sample of its colour.
pub fn on_paper(colour: Rgb, reading: Reading) -> Color {
    laid_over_paper(highlight(colour, reading), reading)
}

/// The paper of each reading mode, for its sample in the menu.
pub fn paper(reading: Reading) -> Color {
    match reading {
        Reading::Light => hex(0xFFFFFF),
        Reading::Sepia => hex(0xF6ECD6),
        Reading::Dark => hex(0x1B1B1B),
    }
}

/// A colour between two others: so large a part of the second one.
pub fn mix(from: Color, to: Color, part: f32) -> Color {
    let mix = |from: f32, to: f32| from + (to - from) * part;
    Color {
        r: mix(from.r, to.r),
        g: mix(from.g, to.g),
        b: mix(from.b, to.b),
        a: mix(from.a, to.a),
    }
}

/// Whether what is made with a style can be reached with the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Keys {
    /// Never, such as the buttons in the rows of a list. The row has keys for them.
    #[default]
    None,
    /// It can, but the keyboard is in another part of the window now.
    Elsewhere,
    Here,
}

/// What can be clicked is at least so high and wide.
pub const LEAST: f32 = 24.0;

/// The sides of the two sizes of buttons with an icon: in the toolbar, and everywhere else.
const LARGE_BUTTON: f32 = 35.0;
const SMALL_BUTTON: f32 = 26.0;
/// The height of a row with one line of text in a menu or a list.
const ROW: f32 = 32.0;
/// The height of a line with a title and buttons above a list.
const HEAD: f32 = 36.0;

/// The corners of buttons, fields and rows.
pub const CORNER: f32 = 8.0;
/// Those of menus, hints and other small cards.
const CARD: f32 = 12.0;
/// Those of the box and of what covers the window.
pub const LARGE_CARD: f32 = 16.0;

/// One of several names beside each other, and the icon that stands for it where there is no room.
pub struct Named<T> {
    pub icon: Icon,
    pub name: String,
    pub value: T,
    /// It is always an icon.
    pub is_small: bool,
}

/// The size of such an icon.
const ICON: f32 = 17.0;

/// Everything a widget needs to know to look right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub colours: Colours,
    pub font: Font,
    strong: Font,
    factor: f32,
    /// The size of ordinary text.
    text: f32,
    keys: Keys,
    /// Less than 1 while what is made with it fades in.
    opacity: f32,
}

impl Style {
    /// `system_font` is the name of the font the desktop uses, if it is known.
    pub fn new(prefs: &Prefs, system_font: Option<&'static str>) -> Self {
        let (font, weight) = match prefs.font {
            UiFont::Inter => (Font::with_name("Inter"), Weight::Medium),
            UiFont::OpenSans => (Font::with_name("Open Sans"), Weight::Semibold),
            UiFont::NotoSerif => (Font::with_name("Noto Serif"), Weight::Bold),
            UiFont::System => (
                system_font.map_or(Font::DEFAULT, Font::with_name),
                Weight::Semibold,
            ),
        };
        Self {
            font,
            strong: Font { weight, ..font },
            text: prefs.text_size,
            colours: match prefs.theme {
                AppTheme::Light => LIGHT,
                AppTheme::Dark => DARK,
            },
            factor: prefs.size.factor(),
            keys: Keys::default(),
            opacity: 1.0,
        }
    }

    /// For something that is only partly there yet, from 0 to 1.
    pub fn faded(self, opacity: f32) -> Self {
        if opacity >= 1.0 {
            return self;
        }
        let of = |colour: Color| colour.scale_alpha(opacity);
        let colours = self.colours;
        Self {
            opacity,
            colours: Colours {
                background: of(colours.background),
                panel: of(colours.panel),
                raised: of(colours.raised),
                ink: of(colours.ink),
                soft: of(colours.soft),
                line: of(colours.line),
                edge: of(colours.edge),
                hover: of(colours.hover),
                accent: of(colours.accent),
                accent_soft: of(colours.accent_soft),
                on_accent: of(colours.on_accent),
                shadow: of(colours.shadow),
            },
            ..self
        }
    }

    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// A colour that is none of the window, such as that of paper.
    pub fn fade(&self, colour: Color) -> Color {
        colour.scale_alpha(self.opacity)
    }

    /// For a part of the window that the keyboard can be in, and whether it is there.
    pub fn with_keys(self, here: bool) -> Self {
        let keys = if here { Keys::Here } else { Keys::Elsewhere };
        Self { keys, ..self }
    }

    /// Whether the keyboard is in this part of the window now.
    pub fn has_keyboard(&self) -> bool {
        self.keys == Keys::Here
    }

    /// For the rows of a list.
    pub fn without_keys(self) -> Self {
        Self {
            keys: Keys::None,
            ..self
        }
    }

    /// Lets the keyboard reach something that can be clicked, if it does something now.
    fn reach<'a, Message: 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        works: bool,
    ) -> Reach<'a, Message> {
        Reach::new(content.into(), self.colours.accent)
            .works(works && self.keys != Keys::None)
            .active(self.keys == Keys::Here)
    }

    /// The same for a button that is made elsewhere.
    pub fn reached<'a, Message: Clone + 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        works: bool,
    ) -> Element<'a, Message> {
        self.reach(content, works).into()
    }

    /// The same where Enter does this, and not what a click does.
    pub fn reached_for<'a, Message: Clone + 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        message: Message,
    ) -> Element<'a, Message> {
        self.reach(content, true).sends(message).into()
    }

    /// The same for a slider, with what is sent after each step.
    pub fn slides<'a, Message: Clone + 'a>(
        &self,
        slider: impl Into<Element<'a, Message>>,
        after: Option<Message>,
    ) -> Element<'a, Message> {
        let slider = container(slider).center_y(LEAST);
        self.reach(slider, true).slides(after).into()
    }

    /// The row of a list that the keyboard is at, or not.
    pub fn list_row<'a, Message: Clone + 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        is_there: bool,
    ) -> Element<'a, Message> {
        Reach::new(content.into(), self.colours.accent)
            .works(false)
            .framed(is_there)
            .into()
    }

    pub fn strong_font(&self) -> Font {
        self.strong
    }

    /// The same style in the colours of a page.
    pub fn on_paper(self, reading: Reading) -> Self {
        let colours = match reading {
            Reading::Light => ON_WHITE,
            Reading::Sepia => ON_SEPIA,
            Reading::Dark => ON_DARK,
        };
        Self { colours, ..self }
    }

    /// The side of a small button. However small the controls are, it can be hit.
    pub fn small_side(&self) -> f32 {
        self.size(SMALL_BUTTON).max(LEAST)
    }

    pub fn large_side(&self) -> f32 {
        self.size(LARGE_BUTTON)
    }

    /// The height of a row with one line of text, in every menu and list.
    pub fn row(&self) -> f32 {
        self.height(ROW)
    }

    /// The same with a second line in small letters. Two small buttons have room above each other.
    pub fn two_lines(&self) -> f32 {
        let text = (self.letters(14.0) + self.letters(13.0)) * 1.3 + 4.0;
        text.ceil().max(2.0 * self.small_side())
    }

    /// The height of a line above a list.
    pub fn head(&self) -> f32 {
        self.height(HEAD)
    }

    /// Around a word that can be clicked, in letters of this size, with so much at both sides.
    pub fn around_word(&self, size: f32, beside: f32) -> [f32; 2] {
        let line = self.letters(size) * 1.3;
        [((LEAST - line) / 2.0).ceil().max(4.0), beside]
    }

    /// A length in the size of controls the user has chosen, on whole pixels.
    pub fn size(&self, length: f32) -> f32 {
        (length * self.factor).round()
    }

    /// The height of something with a line of text in it, which must fit.
    pub fn height(&self, length: f32) -> f32 {
        let text = (self.text * 1.6).round() + 2.0;
        self.size(length).max(text).max(LEAST)
    }

    /// A size of text, given for the usual size of 14.
    pub fn letters(&self, size: f32) -> f32 {
        size * self.text / 14.0
    }

    pub fn theme(&self) -> Theme {
        let colours = self.colours;
        Theme::custom(
            crate::brand::NAME,
            theme::Palette {
                background: colours.background,
                text: colours.ink,
                primary: colours.accent,
                success: colours.accent,
                warning: colours.accent,
                danger: colours.accent,
            },
        )
    }

    pub fn text<'a>(&self, content: impl text::IntoFragment<'a>) -> text::Text<'a> {
        let text = text(content).font(self.font).size(self.letters(14.0));
        text.color(self.colours.ink)
    }

    pub fn strong<'a>(&self, content: impl text::IntoFragment<'a>) -> text::Text<'a> {
        self.text(content).font(self.strong)
    }

    pub fn note<'a>(&self, content: impl text::IntoFragment<'a>) -> text::Text<'a> {
        let note = text(content).font(self.font).size(self.letters(13.0));
        note.color(self.colours.soft)
    }

    /// An address of the internet. It has no spaces, so its lines end anywhere.
    pub fn address<'a>(&self, address: &WebAddress, length: usize) -> text::Text<'a> {
        let address = self.note(address.display(length));
        address.wrapping(text::Wrapping::Glyph)
    }

    /// A word beside a title, such as "Inferred", in a frame.
    pub fn tag<'a, M: 'a>(&self, content: &'a str) -> Element<'a, M> {
        let colours = self.colours;
        let word = text(content).font(self.font).size(self.letters(11.5));
        let word = word
            .color(colours.soft)
            .wrapping(iced::widget::text::Wrapping::None);
        container(word)
            .padding([1, 7])
            .style(move |_| container::Style {
                border: border::rounded(9).width(1).color(colours.edge),
                ..container::Style::default()
            })
            .into()
    }

    /// The same for what the user has put right. A click leads to the list of all that.
    pub fn corrected<'a>(&self) -> Element<'a, crate::viewer::Message> {
        let tag = container(self.tag(crate::inferred::CORRECTED)).center_y(LEAST);
        iced::widget::mouse_area(tag)
            .on_press(crate::viewer::Message::ShowCorrections)
            .interaction(iced::mouse::Interaction::Pointer)
            .into()
    }

    /// It takes the colour of the text around it.
    pub fn icon<'a>(&self, icon: Icon, size: f32) -> text::Text<'a> {
        let character = char::from_u32(icon as u32).unwrap_or(' ');
        text(character)
            .font(ICONS)
            .size(self.size(size))
            .line_height(1.0)
    }

    /// A square button. Without a message it is greyed out. The hint is shown while the cursor rests on
    /// it, and says what it does, with the key for that.
    pub fn icon_button<'a, Message: Clone + 'a>(
        &self,
        icon: Icon,
        hint: impl text::IntoFragment<'a>,
        message: Option<Message>,
        on: bool,
    ) -> Element<'a, Message> {
        let button = self.square_button(icon, message, on, (self.large_side(), 18.0));
        self.hinted(button, hint)
    }

    /// The same in the other size, for everything but the toolbar.
    pub fn small_button<'a, Message: Clone + 'a>(
        &self,
        icon: Icon,
        hint: impl text::IntoFragment<'a>,
        message: Option<Message>,
        on: bool,
    ) -> Element<'a, Message> {
        let button = self.square_button(icon, message, on, (self.small_side(), 16.0));
        self.hinted(button, hint)
    }

    fn square_button<'a, Message: Clone + 'a>(
        &self,
        icon: Icon,
        message: Option<Message>,
        on: bool,
        (side, size): (f32, f32),
    ) -> Element<'a, Message> {
        let works = message.is_some();
        let button = button(self.icon(icon, size).width(side).height(side).center())
            .padding(0)
            .width(side)
            .height(side)
            .on_press_maybe(message)
            .style(self.plain(on));
        self.reached(button, works)
    }

    /// The one thing to do next.
    pub fn main_button<'a, Message: Clone + 'a>(
        &self,
        label: &'a str,
        message: Message,
    ) -> Element<'a, Message> {
        let accent = self.fade(STRONG_ACCENT);
        let button = button(self.strong(label).color(self.fade(Color::WHITE)))
            .on_press(message)
            .padding([9, 18])
            .style(move |_, _| button::Style {
                background: Some(accent.into()),
                text_color: Color::WHITE,
                border: border::rounded(CORNER),
                ..button::Style::default()
            });
        self.reached(button, true)
    }

    /// Something else that can be done, in words.
    pub fn other_button<'a, Message: Clone + 'a>(
        &self,
        label: &'a str,
        message: Message,
    ) -> Element<'a, Message> {
        let colours = self.colours;
        let button = button(self.text(label))
            .on_press(message)
            .padding(self.around_word(14.0, 12.0))
            .style(move |_, status| {
                let hovered = status == button::Status::Hovered;
                button::Style {
                    background: Some(
                        if hovered {
                            colours.accent_soft
                        } else {
                            colours.hover
                        }
                        .into(),
                    ),
                    border: border::rounded(CORNER),
                    ..button::Style::default()
                }
            });
        self.reached(button, true)
    }

    /// A button without a frame, which is tinted while it is on.
    pub fn plain(
        &self,
        on: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static + use<> {
        self.cornered(on, CORNER)
    }

    /// The same as a circle with this diameter.
    pub fn round(
        &self,
        diameter: f32,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static + use<> {
        self.cornered(false, diameter / 2.0)
    }

    fn cornered(
        &self,
        on: bool,
        radius: f32,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static + use<> {
        let colours = self.colours;
        move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let background = match () {
                () if on => Some(colours.accent_soft.into()),
                () if hovered => Some(colours.hover.into()),
                () => None,
            };
            let ink = match status {
                button::Status::Disabled => colours.ink.scale_alpha(0.35),
                _ if on => colours.accent,
                _ => colours.ink,
            };
            button::Style {
                background,
                text_color: ink,
                border: chosen_frame(on, radius, colours),
                ..button::Style::default()
            }
        }
    }

    /// The space at each side of a choice.
    pub const BESIDE: f32 = 10.0;

    /// Choices beside each other, of which one is on.
    pub fn choice<'a, T: Copy + PartialEq + 'a, Message: Clone + 'a>(
        &self,
        choices: impl IntoIterator<Item = (impl text::IntoFragment<'a>, T)>,
        chosen: Option<T>,
        message: impl Fn(T) -> Message,
    ) -> Element<'a, Message> {
        let named = choices.into_iter().map(|(name, value)| {
            let name = text(name).font(self.font).size(self.letters(14.0));
            (name, None, value)
        });
        // Where there is no room beside each other, some go below.
        self.frame_of_choices(self.choices(named, chosen, message).wrap())
    }

    /// The same with other labels, such as icons, each with words that are shown beside it
    /// while the cursor rests there.
    pub fn choice_of<'a, T: Copy + PartialEq + 'a, Message: Clone + 'a>(
        &self,
        choices: impl IntoIterator<Item = (text::Text<'a>, Option<String>, T)>,
        chosen: Option<T>,
        message: impl Fn(T) -> Message,
    ) -> Element<'a, Message> {
        self.frame_of_choices(self.choices(choices, chosen, message))
    }

    /// The same with names, of which those that have no room in this width are icons, with the name
    /// beside them while the cursor rests there. The chosen one is the last to become one.
    pub fn names<'a, T: Copy + PartialEq + 'a, Message: Clone + 'a>(
        &self,
        names: Vec<Named<T>>,
        chosen: T,
        width: f32,
        message: impl Fn(T) -> Message,
    ) -> Element<'a, Message> {
        let written = self.written(&names, chosen, width);
        let labels = names.into_iter().zip(written).map(|(own, written)| {
            if written {
                let label = text(own.name).font(self.font).size(self.letters(14.0));
                (label.wrapping(text::Wrapping::None), None, own.value)
            } else {
                (self.icon(own.icon, ICON), Some(own.name), own.value)
            }
        });
        self.choice_of(labels, Some(chosen), message)
    }

    /// Which names are written out.
    fn written<T: Copy + PartialEq>(&self, names: &[Named<T>], chosen: T, width: f32) -> Vec<bool> {
        // Without the frame around all.
        let room = width - 6.0;
        let needed = |written: &[bool]| -> f32 {
            let each = names.iter().zip(written).map(|(own, written)| {
                let own = if *written {
                    self.width_of(&own.name, 14.0) + 1.0
                } else {
                    self.size(ICON)
                };
                own + 2.0 * self.size(Self::BESIDE)
            });
            each.sum()
        };
        let all: Vec<bool> = names.iter().map(|own| !own.is_small).collect();
        let is_chosen = |own: &Named<T>| own.value == chosen && !own.is_small;
        let one: Vec<bool> = names.iter().map(is_chosen).collect();
        let fits = [all, one].into_iter().find(|own| needed(own) <= room);
        fits.unwrap_or_else(|| vec![false; names.len()])
    }

    fn choices<'a, T: Copy + PartialEq + 'a, Message: Clone + 'a>(
        &self,
        choices: impl IntoIterator<Item = (text::Text<'a>, Option<String>, T)>,
        chosen: Option<T>,
        message: impl Fn(T) -> Message,
    ) -> row::Row<'a, Message> {
        row(choices.into_iter().map(|(label, hint, value)| {
            let on = chosen == Some(value);
            let button = button(label.center().height(self.height(29.0)))
                .padding([0.0, self.size(Self::BESIDE)])
                .on_press(message(value))
                .style(self.one_of(on));
            let button = self.reached(button, true);
            match hint {
                Some(hint) => self.hinted(button, hint),
                None => button,
            }
        }))
    }

    fn frame_of_choices<'a, Message: 'a>(
        &self,
        choices: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let colours = self.colours;
        container(choices)
            .padding(3)
            .style(move |_| container::Style {
                border: border::rounded(CORNER),
                ..container::background(colours.hover)
            })
            .into()
    }

    /// One of several choices beside each other.
    fn one_of(
        &self,
        on: bool,
    ) -> impl Fn(&Theme, button::Status) -> button::Style + 'static + use<> {
        let colours = self.colours;
        move |_, status| {
            let hovered = status == button::Status::Hovered;
            button::Style {
                background: on.then(|| colours.raised.into()),
                text_color: if on || hovered {
                    colours.ink
                } else {
                    colours.soft
                },
                border: chosen_frame(on, CORNER, colours),
                ..button::Style::default()
            }
        }
    }

    /// Something with words that are shown below it while the cursor rests there.
    pub fn hinted<'a, Message: Clone + 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        hint: impl text::IntoFragment<'a>,
    ) -> Element<'a, Message> {
        Hinted::new(content, self.hint(hint), tooltip::Position::Bottom).into()
    }

    /// The same above it, where something else is below.
    pub fn hinted_above<'a, Message: Clone + 'a>(
        &self,
        content: impl Into<Element<'a, Message>>,
        hint: impl text::IntoFragment<'a>,
    ) -> Element<'a, Message> {
        Hinted::new(content, self.hint(hint), tooltip::Position::Top).into()
    }

    /// The words of a hint, on as many lines as they need.
    fn hint<'a, Message: 'a>(&self, words: impl text::IntoFragment<'a>) -> Element<'a, Message> {
        let words = self.text(words).wrapping(text::Wrapping::WordOrGlyph);
        container(words)
            .padding([5, 11])
            .max_width(self.letters(420.0))
            .style(self.card())
            .into()
    }

    /// A name that ends in "…" where there is too little room for it. It takes the colour of what is
    /// around it.
    pub fn name(&self, name: impl Into<String>) -> Name {
        Name::new(name.into(), self.font, self.letters(14.0))
    }

    /// The same in smaller letters, like [`Style::note`].
    pub fn small_name(&self, name: impl Into<String>) -> Name {
        Name::new(name.into(), self.font, self.letters(13.0)).color(self.colours.soft)
    }

    /// A name that is shown whole while the cursor rests on it, if it did not fit.
    pub fn whole<'a, Message: Clone + 'a>(&self, name: Name) -> Element<'a, Message> {
        let hint = self.hint(name.whole().to_owned());
        Hinted::of_name(name, hint).into()
    }

    /// How wide some words are on one line.
    pub fn width_of(&self, words: &str, size: f32) -> f32 {
        crate::lines::width(self.font, words) * self.letters(size)
    }

    /// How wide a [`Style::tag`] is.
    pub fn tag_width(&self, word: &str) -> f32 {
        self.width_of(word, 11.5) + 16.0
    }

    /// A frame around something small in a toolbar.
    pub fn pill(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let colours = self.colours;
        move |_| container::Style {
            border: border::rounded(CORNER).width(1).color(colours.edge),
            ..container::background(colours.raised)
        }
    }

    /// The same around a field that is being typed into.
    pub fn active_pill(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let colours = self.colours;
        move |_| container::Style {
            border: border::rounded(CORNER).width(1).color(colours.accent),
            shadow: Shadow {
                color: colours.accent_soft,
                offset: Vector::ZERO,
                blur_radius: 5.0,
            },
            ..container::background(colours.raised)
        }
    }

    /// Something small that floats above the rest, such as a menu.
    pub fn card(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        self.floating(CARD)
    }

    /// The box, and what covers the window.
    pub fn large_card(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        self.floating(LARGE_CARD)
    }

    /// Something small that lies among the rest.
    pub fn sheet(&self, colour: Color) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let line = self.colours.line;
        move |_| container::Style {
            border: border::rounded(CARD).width(1).color(line),
            ..container::background(colour)
        }
    }

    fn floating(&self, radius: f32) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let colours = self.colours;
        move |_| container::Style {
            text_color: Some(colours.ink),
            border: border::rounded(radius).width(1).color(colours.line),
            shadow: Shadow {
                color: colours.shadow,
                offset: Vector::new(0.0, 6.0),
                blur_radius: 24.0,
            },
            ..container::background(colours.raised)
        }
    }

    /// Around the match of a search that one is at.
    pub fn match_frame(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let colours = self.colours;
        move |_| container::Style {
            border: border::rounded(2).width(1).color(colours.ink),
            ..container::Style::default()
        }
    }

    /// Around what has the keyboard.
    pub fn keyboard_frame(&self) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        let colours = self.colours;
        move |_| container::Style {
            border: border::rounded(4).width(2).color(colours.accent),
            ..container::Style::default()
        }
    }

    pub fn filled(&self, colour: Color) -> impl Fn(&Theme) -> container::Style + 'static + use<> {
        move |_| container::background(colour)
    }

    /// A text field whose frame is drawn by what it is in.
    pub fn bare_input(
        &self,
    ) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static + use<> {
        let colours = self.colours;
        move |_, _| text_input::Style {
            background: Color::TRANSPARENT.into(),
            border: Border::default(),
            icon: colours.soft,
            placeholder: colours.soft,
            value: colours.ink,
            selection: colours.accent.scale_alpha(0.3),
        }
    }

    pub fn slider(&self) -> impl Fn(&Theme, slider::Status) -> slider::Style + 'static + use<> {
        let colours = self.colours;
        let white = self.fade(Color::WHITE);
        move |_, _| slider::Style {
            rail: slider::Rail {
                backgrounds: (colours.accent.into(), colours.edge.into()),
                width: 5.0,
                border: border::rounded(3),
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 8.0 },
                background: white.into(),
                border_width: 2.0,
                border_color: colours.accent,
            },
        }
    }

    /// A box to tick, for choices of which any number can be on.
    pub fn check<'a, Message: Clone + 'a>(
        &self,
        name: &'a str,
        on: bool,
        message: impl Fn(bool) -> Message + 'a,
    ) -> Element<'a, Message> {
        let ticked = checkbox(on)
            .label(name)
            .on_toggle(message)
            .font(self.font)
            .size(self.size(18.0))
            .text_size(self.letters(14.0))
            .spacing(self.size(8.0))
            .style(self.tick(on));
        self.reached(container(ticked).center_y(LEAST), true)
    }

    fn tick(
        &self,
        on: bool,
    ) -> impl Fn(&Theme, checkbox::Status) -> checkbox::Style + 'static + use<> {
        let colours = self.colours;
        move |_, status| {
            let hovered = matches!(status, checkbox::Status::Hovered { .. });
            let edge = match (on, hovered) {
                (true, _) => colours.accent,
                (false, true) => colours.ink,
                (false, false) => colours.soft,
            };
            checkbox::Style {
                background: if on { colours.accent } else { colours.raised }.into(),
                icon_color: colours.on_accent,
                border: border::rounded(5).color(edge).width(1),
                text_color: Some(colours.ink),
            }
        }
    }

    pub fn toggle(&self) -> impl Fn(&Theme, toggler::Status) -> toggler::Style + 'static + use<> {
        let colours = self.colours;
        let white = self.fade(Color::WHITE);
        move |_, status| {
            let on = matches!(
                status,
                toggler::Status::Active { is_toggled: true }
                    | toggler::Status::Hovered { is_toggled: true }
            );
            toggler::Style {
                background: if on { colours.accent } else { colours.edge }.into(),
                background_border_width: 0.0,
                background_border_color: Color::TRANSPARENT,
                foreground: if on { colours.on_accent } else { white }.into(),
                foreground_border_width: 0.0,
                foreground_border_color: Color::TRANSPARENT,
                text_color: None,
                border_radius: None,
                padding_ratio: 0.13,
            }
        }
    }

    pub fn scroll(
        &self,
    ) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style + 'static + use<> {
        let colours = self.colours;
        move |theme, status| {
            let mut style = scrollable::default(theme, status);
            for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
                rail.background = None;
                rail.scroller.background = colours.soft.scale_alpha(SCROLLER).into();
                rail.scroller.border = border::rounded(4);
            }
            style
        }
    }

    /// A thin line between two groups of buttons.
    pub fn separator<'a, Message: 'a>(&self) -> Element<'a, Message> {
        let line = container("").width(1).height(self.size(20.0));
        container(line.style(self.filled(self.colours.line)))
            .padding([0, 5])
            .align_y(Center)
            .into()
    }
}

/// Around what is chosen: a colour alone would not be seen by everybody. What has the keyboard has
/// another one, which is thick and coloured.
pub fn chosen_frame(on: bool, radius: f32, colours: Colours) -> Border {
    let width = if on { 1.0 } else { 0.0 };
    border::rounded(radius).width(width).color(colours.edge)
}

/// How much of its colour the part of a scroll bar has that is moved.
pub const SCROLLER: f32 = 0.8;

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the panel have no room beside each other in a narrow one, or with large letters.
    #[test]
    fn names_that_do_not_fit_are_icons() {
        let names = [
            ("Pinned 12", false),
            ("Highlights 12", false),
            ("Needs 12", false),
            ("Corrections 12", true),
        ];
        let names = names.map(|(name, is_small)| Named {
            icon: Icon::Pin,
            name: name.into(),
            value: name,
            is_small,
        });
        let at = |text_size: f32, width: f32, chosen| {
            let prefs = Prefs {
                text_size,
                ..Prefs::default()
            };
            Style::new(&prefs, None).written(&names, chosen, width)
        };
        let needs = "Needs 12";
        assert_eq!(at(14.0, 480.0, needs), [true, true, true, false]);
        assert_eq!(at(20.0, 300.0, needs), [false, false, true, false]);
        assert_eq!(at(14.0, 240.0, needs), [false, false, true, false]);
        assert_eq!(at(14.0, 170.0, needs), [false; 4]);
        assert_eq!(at(14.0, 240.0, "Corrections 12"), [false; 4]);
    }

    /// How different two colours look, in OKLab. About 2 can just be told apart beside each
    /// other.
    fn difference(a: Color, b: Color) -> f32 {
        let lab = |c: Color| {
            let light = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            let [r, g, b] = [light(c.r), light(c.g), light(c.b)];
            let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
            let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
            let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
            [
                0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
                1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
                0.025904037 * l + 0.78277177 * m - 0.80867577 * s,
            ]
        };
        let (a, b) = (lab(a), lab(b));
        let squares = a.iter().zip(b).map(|(a, b)| (a - b).powi(2));
        100.0 * squares.sum::<f32>().sqrt()
    }

    #[test]
    fn highlights_can_be_told_from_each_other_and_from_all_other_marks() {
        for reading in Reading::ALL {
            let clear = if reading == Reading::Dark { 0.0 } else { 1.0 };
            let marks = marks(reading);
            let others = [
                marks.selection,
                marks.found,
                marks.current,
                marks.target,
                marks.link,
                marks.inferred,
            ];
            // As in `highlight_colour` of the shader.
            let others = others.map(|c| {
                let part = |part: f32| clear * (1.0 - c.a) + part * c.a;
                Color::from_rgb(part(c.r), part(c.g), part(c.b))
            });
            let inks = INKS.map(|ink| highlight(ink.on_white, reading));
            for (index, ink) in inks.iter().enumerate() {
                let rest = inks[index + 1..].iter().chain(&others);
                for other in rest.chain(&[Color::from_rgb(clear, clear, clear)]) {
                    let far = difference(
                        laid_over_paper(*ink, reading),
                        laid_over_paper(*other, reading),
                    );
                    let name = INKS[index].name;
                    assert!(far > 7.0, "{reading:?} {name}: {far:.1} from {other:?}");
                }
            }
        }
    }

    #[test]
    fn colours_of_other_programs_keep_their_hue_on_dark_paper() {
        let red = highlight(Rgb([255, 120, 120]), Reading::Dark);
        assert!(red.r > 0.3 && red.g < 0.01 && red.b < 0.01, "{red:?}");
        let grey = highlight(Rgb([200; 3]), Reading::Dark);
        assert!(grey.r == grey.b && grey.r > 0.1, "{grey:?}");
        let own = highlight(Rgb([255, 120, 120]), Reading::Light);
        assert_eq!(own.r, 1.0);
    }

    /// The light of a colour as WCAG 2 counts it.
    fn light(colour: Color) -> f32 {
        let part = |v: f32| {
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(colour.r) + 0.7152 * part(colour.g) + 0.0722 * part(colour.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `over` as it is seen on something else.
    fn laid(over: Color, under: Color) -> Color {
        let whole = Color { a: 1.0, ..over };
        mix(under, whole, over.a)
    }

    fn colour(background: iced::Background) -> Color {
        match background {
            iced::Background::Color(colour) => colour,
            iced::Background::Gradient(_) => unreachable!("nothing has one"),
        }
    }

    const TEXT: f32 = 4.5;
    const SIGN: f32 = 3.0;

    struct Contrasts(String, Vec<String>);

    impl Contrasts {
        fn need(&mut self, least: f32, what: &str, own: Color, on: Color) {
            let found = contrast(laid(own, on), on);
            if found < least {
                let Self(place, failed) = self;
                failed.push(format!("{place}, {what}: {found:.2} instead of {least}"));
            }
        }
    }

    /// All windows, and the cards on each kind of paper.
    fn all_styles() -> Vec<(String, Style)> {
        let of = |theme| {
            let prefs = Prefs {
                theme,
                ..Prefs::default()
            };
            Style::new(&prefs, None)
        };
        let windows = [AppTheme::Light, AppTheme::Dark].map(|own| (format!("{own:?}"), of(own)));
        let papers = Reading::ALL.map(|reading| {
            let style = of(AppTheme::Light).on_paper(reading);
            (format!("on {reading:?} paper"), style)
        });
        windows.into_iter().chain(papers).collect()
    }

    /// Text by 4.5 to 1; icons, frames and what says that something is chosen by 3 to 1. What cannot
    /// be used now is pale on purpose, and lines between two parts say nothing.
    #[test]
    fn everything_stands_out_from_what_it_is_on() {
        use button::Status::{Active, Hovered};
        let mut failed = Vec::new();
        for (name, style) in all_styles() {
            let colours = style.colours;
            let theme = style.theme();
            let grounds = [colours.background, colours.panel, colours.raised];
            for (number, ground) in grounds.into_iter().enumerate() {
                let mut on = Contrasts(format!("{name}, ground {number}"), Vec::new());
                for (what, own) in [
                    ("text", colours.ink),
                    ("notes", colours.soft),
                    ("links", colours.accent),
                ] {
                    on.need(TEXT, what, own, ground);
                }
                let tag = colours.edge;
                on.need(SIGN, "the frame of a tag", tag, ground);
                let keyboard = style.keyboard_frame()(&theme).border.color;
                on.need(SIGN, "the frame of the keyboard", keyboard, ground);
                for is_on in [false, true] {
                    for status in [Active, Hovered] {
                        let button = style.plain(is_on)(&theme, status);
                        let own = button.background.map_or(ground, colour);
                        // Notes and links are in such buttons as well.
                        for (what, ink) in [
                            ("text of a button", button.text_color),
                            ("notes in a button", colours.soft),
                            ("links in a button", colours.accent),
                        ] {
                            on.need(TEXT, what, ink, own);
                        }
                        if is_on {
                            assert!(button.border.width > 0.0);
                            on.need(SIGN, "a chosen button", button.border.color, ground);
                            on.need(SIGN, "a chosen button inside", button.border.color, own);
                        }
                        on.need(SIGN, "the keyboard on a button", keyboard, own);
                        let choice = style.one_of(is_on)(&theme, status);
                        let own = choice.background.map_or(colours.hover, colour);
                        on.need(TEXT, "a choice", choice.text_color, own);
                        on.need(SIGN, "the keyboard on a choice", keyboard, colours.hover);
                        if is_on {
                            let frame = choice.border.color;
                            on.need(SIGN, "what is chosen", frame, colours.hover);
                        }
                    }
                    let is_checked = is_on;
                    for status in [
                        checkbox::Status::Active { is_checked },
                        checkbox::Status::Hovered { is_checked },
                    ] {
                        let own = style.tick(is_on)(&theme, status);
                        on.need(SIGN, "the frame of a box to tick", own.border.color, ground);
                        if is_on {
                            on.need(SIGN, "a tick", own.icon_color, colour(own.background));
                        }
                    }
                    let is_toggled = is_on;
                    let own = style.toggle()(&theme, toggler::Status::Active { is_toggled });
                    let track = colour(own.background);
                    on.need(SIGN, "a switch", track, ground);
                    on.need(SIGN, "the knob of a switch", colour(own.foreground), track);
                }
                let own = style.slider()(&theme, slider::Status::Active);
                for rail in [own.rail.backgrounds.0, own.rail.backgrounds.1] {
                    on.need(SIGN, "a slider", colour(rail), ground);
                }
                on.need(
                    SIGN,
                    "the knob of a slider",
                    own.handle.border_color,
                    ground,
                );
                for (what, frame) in [
                    ("the frame of a field", style.pill()(&theme).border.color),
                    (
                        "a field with the keyboard",
                        style.active_pill()(&theme).border.color,
                    ),
                ] {
                    on.need(SIGN, what, frame, ground);
                }
                let input = style.bare_input()(&theme, text_input::Status::Active);
                on.need(TEXT, "what is typed", input.value, ground);
                on.need(
                    TEXT,
                    "the words in an empty field",
                    input.placeholder,
                    ground,
                );
                let roller = colours.soft.scale_alpha(SCROLLER);
                on.need(SIGN, "a scroll bar", roller, ground);
                failed.extend(on.1);
            }
            let mut on = Contrasts(name, Vec::new());
            on.need(TEXT, "a message", colours.ink, colours.accent_soft);
            on.need(
                TEXT,
                "a reference in its sentence",
                colours.ink,
                colours.accent_soft,
            );
            on.need(TEXT, "the main button", Color::WHITE, STRONG_ACCENT);
            let step_back = mix(colours.panel, colours.raised, 0.4);
            on.need(TEXT, "a box that steps back", colours.soft, step_back);
            on.need(
                SIGN,
                "an arrow",
                mix(colours.panel, colours.soft, 0.8),
                colours.panel,
            );
            failed.extend(on.1);
        }
        for reading in Reading::ALL {
            let mut on = Contrasts(format!("{reading:?} pages"), Vec::new());
            let (desk, ink) = desk(reading);
            on.need(SIGN, "the scroll bar", ink.scale_alpha(SCROLLER), desk);
            for theme in [LIGHT, DARK] {
                // The line above the side with the keyboard, if both go together.
                if (theme == DARK) == (reading == Reading::Dark) {
                    on.need(SIGN, "the side with the keyboard", theme.accent, desk);
                }
            }
            // The letters of a paper keep their contrast under every mark.
            let letters = if reading == Reading::Dark {
                Color::WHITE
            } else {
                Color::BLACK
            };
            let clear = if reading == Reading::Dark { 0.0 } else { 1.0 };
            let marks = marks(reading);
            let marks = [
                marks.link_hovered,
                marks.inferred_hovered,
                marks.target,
                marks.selection,
                marks.found,
                marks.current,
            ];
            let marks = marks.map(|c| laid(c, Color::from_rgb(clear, clear, clear)));
            let inks = INKS.map(|ink| highlight(ink.on_white, reading));
            for mark in marks.into_iter().chain(inks) {
                on.need(
                    TEXT,
                    "letters under a mark",
                    letters,
                    laid_over_paper(mark, reading),
                );
            }
            failed.extend(on.1);
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// A card and the piece of paper in it must not be told apart.
    #[test]
    fn a_preview_has_the_colour_of_the_paper_in_it() {
        for reading in Reading::ALL {
            let style = Style::new(&Prefs::default(), None).on_paper(reading);
            assert_eq!(style.colours.raised, paper(reading));
        }
    }
}
