//! A small menu beside a button, with what can be put right or changed there. It goes over everything else, and a
//! click beside it closes it.

use iced::widget::{button, column, container, mouse_area, opaque, pin, space, stack};
use iced::{Center, Element, Fill, Point, Size, mouse};

use crate::needs::Row;
use crate::style::Style;
use crate::viewer::Message;

const WIDTH: f32 = 252.0;
const AROUND: f32 = 6.0;

/// What a menu belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    /// The result at the top of the list of what it depends on.
    Result,
    /// One of its proofs, by its number in the index.
    Proof(usize),
    /// A row of that list.
    Row(usize),
    /// Everything that a key opens: that of a row, and what belongs to the result.
    All(usize),
    /// A box of the graph, by its number: the same for the result that it stands for.
    Box(usize),
    /// An arrow of the graph.
    Arrow(usize),
    /// The box.
    Reference,
    /// An entry of the outline, by its number.
    Entry(usize),
    /// Everything that a key opens there.
    AllOfEntry(usize),
    /// The outline as a whole.
    Outline,
}

/// Something that can be put right or changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Of a proof, by its number in the index.
    ProofEnds(usize),
    Proves(usize),
    NoProof(usize),
    /// Of the result that the menu is about, or else of the one at the top.
    StatementEnds,
    ProofIs,
    /// The same if it has one already, such as for the other bound.
    AnotherProof,
    Add,
    /// Of a row of the list.
    NotNeeded(Row),
    IsRight(Row),
    /// Of the reference in a row that shows its sentence, or of the only one of a need.
    RowLeadsElsewhere(Row),
    RowNoReference(Row),
    /// Of the reference that the box was opened from.
    LeadsElsewhere,
    NoReference,
    /// Of an entry of the outline, by its number.
    Rename(usize),
    AddAfter(usize),
    Up(usize),
    Down(usize),
    Indent(usize),
    Outdent(usize),
    Delete(usize),
    /// Of one with others below it: with them, or without.
    DeleteAll(usize),
    DeleteAlone(usize),
    /// Of the outline as a whole. It is changed in a view of its own, at an entry or at the section that
    /// is read.
    EditOutline(Option<usize>),
    /// Makes one from the headings.
    CreateOutline,
    ExpandAll,
    CollapseAll,
    SaveOutline,
    BackToPdf,
}

impl Act {
    /// It changes the outline, and not what was found in the paper.
    pub fn is_of_outline(self) -> bool {
        match self {
            Self::Rename(_)
            | Self::AddAfter(_)
            | Self::Up(_)
            | Self::Down(_)
            | Self::Indent(_)
            | Self::Outdent(_)
            | Self::Delete(_)
            | Self::DeleteAll(_)
            | Self::DeleteAlone(_)
            | Self::EditOutline(_)
            | Self::CreateOutline
            | Self::ExpandAll
            | Self::CollapseAll
            | Self::SaveOutline
            | Self::BackToPdf => true,
            Self::ProofEnds(_)
            | Self::Proves(_)
            | Self::NoProof(_)
            | Self::StatementEnds
            | Self::ProofIs
            | Self::AnotherProof
            | Self::Add
            | Self::NotNeeded(_)
            | Self::IsRight(_)
            | Self::RowLeadsElsewhere(_)
            | Self::RowNoReference(_)
            | Self::LeadsElsewhere
            | Self::NoReference => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ProofEnds(_) => "The proof ends elsewhere…",
            Self::Proves(_) => "It proves something else…",
            Self::NoProof(_) => "This is no proof",
            Self::StatementEnds => "The statement ends elsewhere…",
            Self::ProofIs => "Show where the proof is…",
            Self::AnotherProof => "It has another proof…",
            Self::Add => "Add what it needs…",
            Self::NotNeeded(_) => "Not needed here",
            Self::IsRight(_) => "This is right",
            Self::RowLeadsElsewhere(_) => "The reference leads elsewhere…",
            Self::RowNoReference(_) | Self::NoReference => "This is no reference",
            Self::LeadsElsewhere => "Leads elsewhere…",
            Self::Rename(_) => "Rename…",
            Self::AddAfter(_) => "Add an entry after this one",
            Self::Up(_) => "Move up",
            Self::Down(_) => "Move down",
            Self::Indent(_) => "One level deeper",
            Self::Outdent(_) => "One level higher",
            Self::Delete(_) => "Delete",
            Self::DeleteAll(_) => "Delete with what is below it",
            Self::DeleteAlone(_) => "Delete, keep what is below it",
            Self::EditOutline(_) => "Edit",
            Self::CreateOutline => "Create from headings",
            Self::ExpandAll => "Expand all",
            Self::CollapseAll => "Collapse all",
            Self::SaveOutline => "Apply, and save into the PDF…",
            Self::BackToPdf => "Take the outline of the PDF",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Its upper right corner in the window.
    pub at: Point,
    pub items: Vec<Act>,
    /// Those that would do nothing now. They are there, but greyed out.
    pub greyed: Vec<Act>,
    /// The result that they are about, if that is not the one at the top.
    pub about: Option<usize>,
    /// The one that the keyboard is at.
    pub cursor: Option<usize>,
}

/// What is done with a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InMenu {
    Open(Of),
    Choose(Act),
    Close,
}

impl Menu {
    /// To the next one that does something, if there is any.
    pub fn step(&mut self, down: bool) {
        let works = |at: &usize| !self.greyed.contains(&self.items[*at]);
        let next = if down {
            let from = self.cursor.map_or(0, |at| at + 1);
            (from..self.items.len()).find(works)
        } else {
            let to = self.cursor.unwrap_or(self.items.len());
            (0..to).rev().find(works)
        };
        self.cursor = next.or(self.cursor);
    }

    fn size(&self, style: &Style) -> Size {
        let height = self.items.len() as f32 * style.row() + 2.0 * AROUND;
        Size::new(style.size(WIDTH).max(style.letters(WIDTH)), height)
    }

    /// Where it goes in a window of this size.
    fn corner(&self, style: &Style, window: Size) -> Point {
        let size = self.size(style);
        let inside = |at: f32, length: f32, room: f32| at.min(room - length - 8.0).max(8.0);
        Point::new(
            inside(self.at.x - size.width, size.width, window.width),
            inside(self.at.y, size.height, window.height),
        )
    }
}

pub fn view<'a>(style: &Style, menu: &Menu, window: Size) -> Element<'a, Message> {
    let act = |action| Message::InMenu(action);
    let items = menu.items.iter().enumerate().map(|(number, item)| {
        let label = style.name(item.label());
        let works = !menu.greyed.contains(item);
        let item = button(container(label).center_y(Fill))
            .on_press_maybe(works.then_some(act(InMenu::Choose(*item))))
            .padding([0, 10])
            .width(Fill)
            .height(style.row())
            .clip(true)
            .style(style.plain(false));
        style.list_row(item, menu.cursor == Some(number))
    });
    let size = menu.size(style);
    let card = container(column(items).align_x(Center))
        .padding(AROUND)
        .width(size.width)
        .style(style.card());
    let behind = mouse_area(container(space()).width(Fill).height(Fill))
        .on_press(act(InMenu::Close))
        .on_right_press(act(InMenu::Close))
        .interaction(mouse::Interaction::Idle);
    stack![
        opaque(behind),
        pin(opaque(card)).position(menu.corner(style, window))
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::Prefs;

    #[test]
    fn it_stays_in_the_window_and_the_keyboard_stays_in_it() {
        let mut menu = Menu {
            at: Point::new(900.0, 100.0),
            items: vec![Act::Add, Act::ProofIs, Act::StatementEnds],
            greyed: Vec::new(),
            about: None,
            cursor: None,
        };
        let style = Style::new(&Prefs::default(), None);
        let size = menu.size(&style);
        let window = Size::new(1000.0, 700.0);
        let corner = menu.corner(&style, window);
        assert_eq!((corner.x + size.width, corner.y), (900.0, 100.0));
        menu.at = Point::new(100.0, 690.0);
        let corner = menu.corner(&style, window);
        assert!(corner.x == 8.0 && corner.y + size.height <= 692.0);
        for (down, at) in [(true, 0), (true, 1), (true, 2), (true, 2), (false, 1)] {
            menu.step(down);
            assert_eq!(menu.cursor, Some(at));
        }
        menu.cursor = None;
        menu.step(false);
        assert_eq!(menu.cursor, Some(2));
        // What does nothing now is passed over.
        menu.greyed = vec![Act::ProofIs, Act::StatementEnds];
        menu.cursor = None;
        for down in [false, true, false] {
            menu.step(down);
            assert_eq!(menu.cursor, Some(0));
        }
    }

    #[test]
    fn each_line_has_room_and_words() {
        let style = Style::new(&Prefs::default(), None);
        let of = |items: &[Act]| Menu {
            at: Point::ORIGIN,
            items: items.to_vec(),
            greyed: Vec::new(),
            about: None,
            cursor: None,
        };
        let height = |items: &[Act]| of(items).size(&style).height;
        let row = height(&[Act::Add, Act::ProofIs]) - height(&[Act::Add]);
        assert_eq!(row, style.row());
        assert_eq!(height(&[Act::Add]), row + 2.0 * AROUND);
        assert_eq!(Act::NoProof(0).label(), "This is no proof");
        assert_eq!(Act::NotNeeded(Row::Add).label(), "Not needed here");
    }
}
