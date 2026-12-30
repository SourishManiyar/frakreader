//! What previews look like.

use iced::widget::{
    Row, button, column, container, mouse_area, opaque, pin, row, shader, space, stack, text,
    tooltip,
};
use iced::{Center, Color, Element, Fill, Radians, Rectangle, gradient, mouse};

use frakreader_analysis::online::Leads;
use frakreader_model::WebAddress;

use crate::inferred::CORRECTED;
use crate::menu::{InMenu, Of};
use crate::page::LinkId;
use crate::preview::Frame;
use crate::preview::excerpt::Paper;
use crate::style::{self, Icon, Style};
use crate::viewer::Message;

/// What is done with a box that stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InBox {
    Close,
    /// Moves it to the panel of pinned results.
    Pin,
    /// Goes to what it shows.
    Go,
    /// Shows the target of a link in it instead.
    Show(LinkId),
    Scroll(mouse::ScrollDelta),
    /// Part of it was taken hold of.
    Hold(Grip),
    /// Lists where that is used what it shows.
    Usages,
    /// Lists what the result depends on that it shows.
    Needs,
    /// Opens the paper of the entry that it shows in the browser, in this way.
    Open(usize),
}

/// What stands below the content: how often it is used, and how a cited paper can be opened.
#[derive(Clone, Debug, PartialEq)]
pub struct Footer {
    pub used: String,
    /// It is a result, which may depend on others.
    pub needs: bool,
    pub ways: Vec<(Leads, WebAddress)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// Moves it.
    Top,
    /// These make it wider or narrower.
    Left,
    Right,
}

/// A card, ready to be drawn.
pub struct Card {
    /// In the window, in logical pixels.
    pub bounds: Rectangle,
    /// What it shows, as it is written there, and on which page.
    pub title: String,
    /// How sure it is that this is meant, unless the document says so.
    pub label: Option<&'static str>,
    pub page: Option<usize>,
    /// Nothing while it is still being looked for.
    pub paper: Option<Paper>,
    /// There is more than fits.
    pub is_cut: bool,
    /// It was opened from a reference, which can be put right.
    pub is_reference: bool,
    pub footer: Option<Footer>,
}

/// The width of the strips at the sides by which a box is made wider.
const GRIP: f32 = 7.0;
/// The height of what stands below the content.
const FOOTER: f32 = 34.0;
/// The longest address that a preview shows, in characters.
const ADDRESS: usize = 70;
/// And the button of a box.
const WHOLE: usize = 400;
/// At each side of the words of a button below the content.
const PADDING: f32 = 8.0;
/// The usual width of a letter there, rather too large than too small, and of the padding of
/// a button in such letters.
const LETTER: f32 = 7.6;
const SIDES: f32 = 2.0 * PADDING / LETTER;
/// The widest that an address gets above its button.
const WIDEST: f32 = 520.0;
/// The height of the part that fades out.
const FADE: f32 = 46.0;

impl Frame {
    pub fn new(style: &Style, density: f32, has_footer: bool) -> Self {
        Self {
            header: style.height(38.0) + 2.0,
            side: 13.0,
            bottom: if has_footer {
                style.height(FOOTER) + 6.0
            } else {
                13.0
            },
            density,
        }
    }
}

fn title<'a>(style: &Style, card: &Card) -> Element<'a, Message> {
    let page = card.page.map(|page| format!("p. {}", page + 1));
    // The name gives way to what stands beside it.
    let word = card
        .label
        .map_or(0.0, |label| style.tag_width(label) + 10.0);
    let number = page
        .as_ref()
        .map_or(0.0, |page| style.width_of(page, 13.0) + 11.0);
    let title = style.name(card.title.clone()).font(style.strong_font());
    let title = style.whole(title.leaving(word + number));
    let label = card.label.map(|label| match label {
        CORRECTED => style.corrected(),
        label => style.tag(label),
    });
    row![title]
        .push(label)
        .push(page.map(|page| style.note(page).wrapping(text::Wrapping::None)))
        .spacing(10)
        .align_y(Center)
        .width(Fill)
        .clip(true)
        .into()
}

/// The content, on the colour of its paper.
fn paper<'a>(style: &Style, card: Card, frame: &Frame) -> Element<'a, Message> {
    let bounds = card.bounds;
    let height = (bounds.height - frame.header - frame.bottom).max(1.0);
    let Some(paper) = card.paper else {
        let note = container(style.note("Loading…")).center(Fill);
        return note.height(height).into();
    };
    let reading = paper.look.reading;
    let ground = style.fade(style::paper(reading));
    let paper = Paper {
        opacity: style.opacity(),
        ..paper
    };
    shader(paper)
        .width(Fill)
        .height(height)
        .pipe(|paper| container(paper).style(style.filled(ground)).into())
}

/// Passes something to a function, to keep the order of reading.
trait Pipe: Sized {
    fn pipe<R>(self, then: impl FnOnce(Self) -> R) -> R {
        then(self)
    }
}
impl<T> Pipe for T {}

/// The one that shows while the cursor rests on a link. It does not listen to anything.
pub fn hover<'a>(style: &Style, card: Card, frame: &Frame) -> Element<'a, Message> {
    let bounds = card.bounds;
    let reading = card.paper.as_ref().map(|paper| paper.look.reading);
    let header = container(title(style, &card))
        .padding([0.0, frame.side])
        .height(frame.header)
        .align_y(Center);
    let is_cut = card.is_cut;
    let footer = card.footer.as_ref().map(|footer| {
        let used = style.note(footer.used.clone());
        // It cannot be clicked, as it is gone when the cursor leaves the link.
        let way = footer.ways.first().map(|(leads, address)| {
            let address = address.display(ADDRESS);
            style.small_name(format!("O: {} · {address}", lower(leads.label())))
        });
        row![used.wrapping(text::Wrapping::None)]
            .push(way)
            .spacing(18)
    });
    let content = paper(style, card, frame);
    let content: Element<'_, Message> = match reading.filter(|_| is_cut) {
        Some(reading) => {
            let colour = style::paper(reading);
            let fade = gradient::Linear::new(Radians(std::f32::consts::PI))
                .add_stop(0.0, colour.scale_alpha(0.0))
                .add_stop(0.75, colour);
            let hint = text("Right-click the link to read on")
                .font(style.font)
                .size(style.letters(13.0))
                .color(style.colours.soft);
            let fade = container(hint)
                .width(Fill)
                .height(style.letters(FADE))
                .center_x(Fill)
                .align_bottom(style.letters(FADE))
                .style(move |_| container::Style {
                    background: Some(fade.into()),
                    ..container::Style::default()
                });
            stack![content, container(fade).align_bottom(Fill)].into()
        }
        None => content,
    };
    let content = container(content).padding([0.0, frame.side]);
    let footer = footer.map(|footer| below(footer, frame, frame.side));
    let card = container(column![header, content].push(footer))
        .width(bounds.width)
        .height(bounds.height)
        .clip(true)
        .style(style.large_card());
    pin(card).position(bounds.position()).into()
}

/// The one that stays.
pub fn popup<'a>(
    style: &Style,
    card: Card,
    frame: &Frame,
    is_pinned: bool,
) -> Element<'a, Message> {
    let bounds = card.bounds;
    let icon_button = |icon, hint: &'static str, action, on| {
        style.small_button(icon, hint, Some(Message::InBox(action)), on)
    };
    let grip = container(title(style, &card))
        .height(frame.header)
        .align_y(Center);
    let grip = mouse_area(grip)
        .on_press(Message::InBox(InBox::Hold(Grip::Top)))
        .interaction(mouse::Interaction::Grab);
    let open = Message::InMenu(InMenu::Open(Of::Reference));
    let more = card
        .is_reference
        .then(|| style.small_button(Icon::More, "Put something right (C)", Some(open), false));
    let header = row![grip].push(more).extend([
        icon_button(Icon::Forward, "Go there", InBox::Go, false),
        icon_button(Icon::Pin, "Pin it in the panel", InBox::Pin, is_pinned),
        icon_button(Icon::Close, "Close (Esc)", InBox::Close, false),
    ]);
    let header = container(header.spacing(2).align_y(Center)).padding(iced::Padding {
        left: frame.side,
        right: 6.0,
        ..iced::Padding::ZERO
    });
    let side = frame.side - PADDING;
    let room = bounds.width - 2.0 * side;
    let footer = card.footer.as_ref();
    let footer = footer.map(|footer| buttons(style, footer, room));
    let footer = footer.map(|footer| below(footer, frame, side));
    let content = container(paper(style, card, frame)).padding([0.0, frame.side]);
    let card = container(column![header, content].push(footer))
        .width(bounds.width)
        .height(bounds.height)
        .clip(true)
        .style(style.large_card());
    let side = |grip| {
        mouse_area(space().width(GRIP).height(Fill))
            .on_press(Message::InBox(InBox::Hold(grip)))
            .interaction(mouse::Interaction::ResizingHorizontally)
    };
    let sides = row![side(Grip::Left), space().width(Fill), side(Grip::Right)];
    let all = stack![card, sides]
        .width(bounds.width)
        .height(bounds.height);
    let all = mouse_area(all)
        .on_right_press(Message::InBox(InBox::Close))
        .on_scroll(|delta| Message::InBox(InBox::Scroll(delta)));
    pin(opaque(all)).position(bounds.position()).into()
}

/// What the buttons say that open a paper, in a space of so many letters. `used` stands
/// before them. If not all fit, they get short names.
fn names(used: &str, ways: &[(Leads, WebAddress)], room: f32) -> Vec<&'static str> {
    let long: Vec<_> = ways.iter().map(|(leads, _)| leads.label()).collect();
    let words = long.iter().copied().chain([used]);
    let needed: f32 = words.map(|word| word.chars().count() as f32 + SIDES).sum();
    if needed <= room {
        return long;
    }
    ways.iter().map(|(leads, _)| leads.short()).collect()
}

/// The buttons below the content of a box, in a space of this width.
fn buttons<'a>(style: &Style, footer: &Footer, room: f32) -> Row<'a, Message> {
    let names = names(&footer.used, &footer.ways, room / style.letters(LETTER));
    let word = |words: String, action| {
        let words = style.text(words).color(style.colours.accent);
        let word = button(words.wrapping(text::Wrapping::None))
            .on_press(Message::InBox(action))
            .padding(style.around_word(14.0, PADDING))
            .style(style.plain(false));
        style.reached(word, true)
    };
    // The address is seen before the click.
    let ways = footer
        .ways
        .iter()
        .zip(names)
        .enumerate()
        .map(|(way, ((_, address), name))| {
            let button = word(name.into(), InBox::Open(way));
            tooltip(button, whole(style, address), tooltip::Position::Top).into()
        });
    let needs = footer
        .needs
        .then(|| word("Needs".into(), InBox::Needs))
        .map(|needs| style.hinted_above(needs, "List what it needs (T)"));
    let used = word(footer.used.clone(), InBox::Usages);
    row![style.hinted_above(used, "List where (U)")]
        .push(needs)
        .extend(ways)
}

/// The address that a button opens, on as many lines as it needs.
fn whole<'a>(style: &Style, address: &WebAddress) -> Element<'a, Message> {
    container(style.address(address, WHOLE))
        .padding([5, 11])
        .max_width(WIDEST)
        .style(style.card())
        .into()
}

fn below<'a>(content: Row<'a, Message>, frame: &Frame, side: f32) -> Element<'a, Message> {
    container(content.align_y(Center))
        .padding([0.0, side])
        .height(frame.bottom)
        .width(Fill)
        .align_y(Center)
        .clip(true)
        .into()
}

/// "open on arXiv"
fn lower(label: &str) -> String {
    let mut letters = label.chars();
    let first = letters.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(letters).collect()
}

/// Nothing, where a card may be at another time.
pub fn none<'a>() -> Element<'a, Message> {
    container(space())
        .style(|_| iced::widget::container::background(Color::TRANSPARENT))
        .into()
}

#[cfg(test)]
mod tests {
    use frakreader_analysis::online::Site;

    use super::*;
    use crate::prefs::Prefs;

    /// An address has no spaces, so it must be broken anywhere.
    #[test]
    fn a_long_address_stays_in_its_frame() {
        use iced::advanced::renderer::Headless;
        use iced::advanced::{layout::Limits, widget::Tree};

        let renderer =
            iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0), Some("tiny-skia"));
        let renderer = iced::futures::executor::block_on(renderer).expect("it needs no screen");
        let style = Style::new(&Prefs::default(), None);
        let height = |letters: usize| {
            let address = format!("https://example.org/?q={}", "kites+".repeat(letters / 6));
            let mut card = whole(&style, &WebAddress::new(&address).unwrap());
            let mut tree = Tree::new(&card);
            let limits = Limits::new(iced::Size::ZERO, iced::Size::new(1000.0, 1000.0));
            let node = card.as_widget_mut().layout(&mut tree, &renderer, &limits);
            assert!(node.size().width <= WIDEST);
            node.size().height
        };
        let line = height(12);
        // No letter is so narrow that more than 130 of them fit on a line.
        assert!(height(360) >= line * 2.0, "{} {line}", height(360));
    }

    #[test]
    fn buttons_that_do_not_fit_get_short_names() {
        let address = WebAddress::new("https://example.org/").unwrap();
        let sites = Site::ALL.map(|site| (Leads::Search(site), address.clone()));
        let used = "Used 12 times";
        let long = [
            "Search on arXiv",
            "Search on Google Scholar",
            "Search on zbMATH Open",
        ];
        assert_eq!(names(used, &sites, 90.0), long);
        assert_eq!(names(used, &sites, 60.0), ["arXiv", "Scholar", "zbMATH"]);
        // One alone has room in most boxes.
        assert_eq!(names(used, &sites[..1], 40.0), long[..1]);
        assert!(names(used, &[], 5.0).is_empty());
    }
}
