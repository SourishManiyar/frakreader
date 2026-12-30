//! The sidebar while the outline is changed: all entries as a list, with a button for everything that
//! can be done, and below it where the chosen entry leads. Only the rows in view become widgets.

use frakreader_model::Target;
use iced::widget::{
    button, column, container, pin, row, scrollable, space, stack, text, text_input,
};
use iced::{Center, Element, Fill};

use crate::draft::{Draft, Field};
use crate::entry::{Entry, Presses};
use crate::menu::{Act, InMenu, Of};
use crate::sidebar::{self, INDENT, Kind};
use crate::style::{Icon, Style};
use crate::viewer::{InOutline, Message};

/// The field that is being typed into. There is one at a time.
pub const FIELD: &str = "entry";
/// An entry that is dragged goes one level deeper for each of these. A hand that moves it down is not
/// steady.
pub const SIDEWAYS: f32 = 24.0;
/// All buttons have room beside each other in this width.
const WIDTH: f32 = 300.0;
/// At both sides of the rows, and of everything else.
const BESIDE: f32 = 7.0;
const MARGIN: f32 = 14.0;
/// However deep an entry is, its title has some room.
const DEEPEST: f32 = 98.0;
const HANDLE: f32 = 22.0;
/// The last line has a large button.
const LAST: f32 = 10.0;

/// The least width of the sidebar while the outline is changed.
pub fn width(style: &Style) -> f32 {
    style.size(WIDTH).max(style.letters(WIDTH))
}

/// Two lines that say what is being done.
fn note_height(style: &Style) -> f32 {
    (2.0 * style.letters(13.0) * 1.3).ceil() + 4.0
}

fn tools_height(style: &Style) -> f32 {
    style.small_side() + 8.0
}

/// How far the entries are below the upper edge of the sidebar.
pub fn above(style: &Style) -> f32 {
    sidebar::head_height(style) + note_height(style) + tools_height(style)
}

/// Where the entry leads, what can be done about that, and the buttons for all changes together.
fn below(style: &Style) -> f32 {
    3.0 * style.head() + LAST + 1.0
}

/// The space for the entries, in a sidebar this high.
pub fn list_height(style: &Style, height: f32) -> f32 {
    (height - above(style) - below(style)).max(0.0)
}

fn indent(level: u16) -> f32 {
    (f32::from(level) * INDENT).min(DEEPEST)
}

/// Where an entry goes that is dragged: before the one that is at `to` now, or behind all, and on which
/// level. A line shows that above the row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drop {
    pub item: usize,
    pub to: usize,
    pub level: u16,
}

/// What is being done to the outline.
#[derive(Clone, Copy)]
pub struct Shown<'a> {
    pub draft: &'a Draft,
    /// The number of pages.
    pub pages: usize,
    /// The row with the keyboard.
    pub keyboard: Option<usize>,
    /// What is being typed about the chosen entry.
    pub typed: Option<(Field, &'a str)>,
    pub drop: Option<Drop>,
    /// The height of the whole sidebar.
    pub height: f32,
}

/// `keys` is the style of what the keyboard reaches with Tab, and `style` that of the rest.
pub fn view<'a>(style: &Style, keys: &Style, width: f32, shown: Shown<'a>) -> Element<'a, Message> {
    let draft = shown.draft;
    let open = Message::InMenu(InMenu::Open(Of::Outline));
    let head = row![
        container(style.strong("Edit the outline")).width(Fill),
        keys.small_button(Icon::More, "The outline (C)", Some(open), false),
    ];
    let head = container(head.align_y(Center))
        .padding(iced::Padding::from([0.0, 8.0]).left(MARGIN))
        .center_y(sidebar::head_height(style));
    let words = if draft.is_inferred && draft.is_changed() {
        "Made from the headings. It takes the place of the outline when you apply it."
    } else {
        "Nothing changes in the paper before you apply it. All changes are one step."
    };
    let note = container(style.note(words))
        .padding([0.0, MARGIN])
        .height(note_height(style))
        .clip(true);
    let line = container(space()).width(Fill).height(1);
    let line = line.style(style.filled(style.colours.line));
    let content = column![
        head,
        note,
        tools(keys, draft),
        entries(style, shown),
        line,
        foot(style, keys, shown),
    ];
    container(content)
        .width(width)
        .height(Fill)
        .clip(true)
        .style(style.filled(style.colours.panel))
        .into()
}

/// A button for everything that can be done with the chosen entry.
fn tools<'a>(keys: &Style, draft: &Draft) -> Element<'a, Message> {
    use frakreader_analysis::outline::{down, indent, outdent, up};
    let (at, items) = (draft.at(), draft.items());
    let choose = |act| Message::InMenu(InMenu::Choose(act));
    let when = |can: fn(&[_], usize) -> Option<_>, act: fn(usize) -> Act| {
        let at = at.filter(|at| can(items, *at).is_some());
        at.map(|at| choose(act(at)))
    };
    let step = |again| {
        let can = draft.can_step(again);
        can.then_some(Message::InOutline(InOutline::Step(again)))
    };
    let tool = |icon, hint, message| keys.small_button(icon, hint, message, false);
    let tools = row![
        tool(
            Icon::Plus,
            "Add an entry: for the selected words, or for what is seen (B)",
            Some(Message::InOutline(InOutline::Add)),
        ),
        tool(
            Icon::Trash,
            "Delete it with what is below it (Delete)",
            at.map(|at| choose(Act::DeleteAll(at))),
        ),
        tool(
            Icon::Left,
            "One level higher (Shift+Tab)",
            when(outdent, Act::Outdent),
        ),
        tool(
            Icon::Right,
            "One level deeper (Tab)",
            when(indent, Act::Indent),
        ),
        tool(Icon::Up, "Move up (Shift+Up)", when(up, Act::Up)),
        tool(Icon::Down, "Move down (Shift+Down)", when(down, Act::Down)),
        space().width(Fill),
        tool(Icon::Undo, "Undo (Ctrl+Z)", step(false)),
        tool(Icon::Redo, "Redo (Ctrl+Shift+Z)", step(true)),
    ];
    container(tools)
        .padding([0.0, BESIDE])
        .center_y(tools_height(keys))
        .into()
}

fn entries<'a>(style: &Style, shown: Shown<'a>) -> Element<'a, Message> {
    let draft = shown.draft;
    let count = draft.items().len();
    let each = sidebar::row_height(style);
    let seen = list_height(style, shown.height);
    if count == 0 {
        let note = style.note("There is no entry. The plus adds one.");
        return container(note).padding([4.0, MARGIN]).height(Fill).into();
    }
    let made = sidebar::rows_in_view(count, draft.offset, seen, each);
    let above = made.start as f32 * each;
    let below = (count - made.end) as f32 * each;
    let list = column![space().height(above)]
        .extend(made.map(|item| {
            let entry = entry(style, item, shown);
            style.list_row(entry, shown.keyboard == Some(item))
        }))
        .push(space().height(below))
        .padding([0.0, BESIDE]);
    let list = scrollable(list)
        .id(sidebar::ID)
        .width(Fill)
        .height(Fill)
        .on_scroll(|viewport| Message::SidebarScrolled(Kind::Outline, viewport.absolute_offset().y))
        .style(style.scroll());
    let drop: Element<'_, Message> = match shown.drop {
        Some(drop) => {
            let y = drop.to as f32 * each - draft.offset;
            let y = y.min(seen - 2.0).max(1.0);
            let x = BESIDE + HANDLE + indent(drop.level);
            let line = container(space()).width(Fill).height(3);
            let line = line.style(style.filled(style.colours.accent));
            let line = row![space().width(x), line, space().width(BESIDE)];
            pin(line).y(y - 1.0).into()
        }
        None => space().into(),
    };
    stack![list, drop].width(Fill).height(Fill).into()
}

/// The field that is being typed into, in its frame.
fn field<'a>(style: &Style, typed: &str) -> Element<'a, Message> {
    let field = text_input("", typed)
        .id(FIELD)
        .on_input(|typed| Message::InOutline(InOutline::Typed(typed)))
        .on_submit(Message::InOutline(InOutline::Enter))
        .font(style.font)
        .size(style.letters(14.0))
        .padding(0)
        .style(style.bare_input());
    container(field)
        .padding([0, 7])
        .height(Fill)
        .align_y(Center)
        .style(style.active_pill())
        .into()
}

/// A short field, such as for a number: with what is typed, or as a button that begins that.
fn number<'a>(
    style: &Style,
    (item, own): (usize, Field),
    words: String,
    width: f32,
    shown: &Shown<'a>,
) -> Element<'a, Message> {
    let is_chosen = shown.draft.at() == Some(item);
    let typed = shown.typed.filter(|(of, _)| is_chosen && *of == own);
    if let Some((_, typed)) = typed {
        return container(field(style, typed)).width(width).into();
    }
    let ink = if is_chosen {
        style.colours.ink
    } else {
        style.colours.soft
    };
    let words = text(words).font(style.font).size(style.letters(14.0));
    let words = words.color(ink).center().width(Fill).height(Fill);
    let number = button(words)
        .on_press(Message::InOutline(InOutline::Type(item, own)))
        .padding(0)
        .height(Fill)
        .width(width)
        .style(style.plain(false));
    if is_chosen {
        container(number).style(style.pill()).into()
    } else {
        number.into()
    }
}

fn entry<'a>(style: &Style, item: usize, shown: Shown<'a>) -> Element<'a, Message> {
    let height = sidebar::row_height(style);
    let Some(own) = shown.draft.items().get(item) else {
        return space().height(height).into();
    };
    let is_chosen = shown.draft.at() == Some(item);
    let typed = shown.typed.filter(|_| is_chosen);
    let title: Element<'_, Message> = match typed {
        Some((Field::Title, typed)) => field(style, typed),
        _ => {
            let name = style.name(own.title.clone()).width(Fill);
            let name = container(style.whole(name))
                .padding([0, 7])
                .width(Fill)
                .height(Fill)
                .align_y(Center);
            if is_chosen {
                name.style(style.pill()).into()
            } else {
                name.into()
            }
        }
    };
    let page = match &own.target {
        Some(Target::Page(to)) => (to.page + 1).to_string(),
        _ => "–".to_owned(),
    };
    let page = number(
        style,
        (item, Field::Page),
        page,
        style.letters(46.0),
        &shown,
    );
    let handle = style.icon(Icon::Handle, 14.0).color(style.colours.soft);
    let content = row![
        handle.width(HANDLE).height(Fill).center(),
        space().width(indent(own.level)),
        title,
        space().width(5),
        page,
    ];
    let presses = Presses {
        hold: Message::InOutline(InOutline::Hold(item)),
        right: Message::InMenu(InMenu::Open(Of::Entry(item))),
    };
    // While one is dragged, the others have nothing to offer.
    let presses = shown.drop.is_none().then_some(presses);
    let is_held = shown.drop.is_some_and(|drop| drop.item == item);
    let content = container(content).padding([2, 3]).height(height);
    Entry::new(content, presses, is_chosen || is_held, style.colours).into()
}

/// Where the chosen entry leads, and the buttons for all changes together.
fn foot<'a>(style: &Style, keys: &Style, shown: Shown<'a>) -> Element<'a, Message> {
    let act = |action| Message::InOutline(action);
    let draft = shown.draft;
    let at = draft.at();
    let target = at.and_then(|at| draft.items()[at].target.as_ref());
    let small = |words| container(style.whole(style.small_name(words))).width(Fill);
    let place = match (at, target) {
        (Some(at), Some(Target::Page(to))) => {
            let words = format!(
                "Page {} of {}, from the top",
                to.page + 1,
                shown.pages.max(to.page + 1)
            );
            let height = to.point.map_or(0.0, |point| point.y);
            let height = format!("{height:.0}");
            let width = style.letters(52.0);
            let height = number(style, (at, Field::Height), height, width, &shown);
            row![
                small(words),
                container(height).height(style.small_side().max(sidebar::row_height(style) - 4.0)),
                style.note("pt")
            ]
        }
        (Some(_), Some(Target::Web(_))) => row![small("Leads to a page on the internet".into())],
        (Some(_), None) => row![small("Leads nowhere yet".into())],
        (None, _) => row![],
    };
    let button = |label, message: Option<Message>| {
        let works = message.is_some();
        // Greyed out by the button, if it does nothing now.
        let label = text(label).font(style.font).size(style.letters(14.0));
        let button = button(label)
            .on_press_maybe(message)
            .padding(style.around_word(14.0, 10.0))
            .style(style.plain(false));
        keys.reached(button, works)
    };
    let there = target.map(|_| act(InOutline::GoThere));
    let here = at.map(|_| act(InOutline::LeadHere));
    let there = keys.hinted_above(button("Go there", there), "Show where it leads (Space)");
    let here = keys.hinted_above(
        button("Use current view", here),
        "It leads to what is seen now (V)",
    );
    let apply = keys.main_button("Apply", act(InOutline::Apply));
    let cancel = button("Cancel", Some(act(InOutline::Cancel)));
    let reload = draft.is_changed().then_some(act(InOutline::Reload));
    let reload = button("Reload", reload);
    let line = |content: row::Row<'a, Message>, more| {
        container(content.align_y(Center))
            .padding([0.0, BESIDE])
            .center_y(style.head() + more)
    };
    column![
        line(place.spacing(6), 0.0).padding([0.0, MARGIN]),
        line(row![there, here], 0.0),
        line(
            row![
                keys.hinted_above(apply, "Take all changes, in one step (Ctrl+Enter)"),
                space().width(6),
                keys.hinted_above(cancel, "Drop all changes (Esc)"),
                keys.hinted_above(reload, "Begin again with the outline of the paper"),
            ],
            LAST
        )
        .padding(iced::Padding::ZERO.left(MARGIN)),
    ]
    .into()
}
