//! Choosing a line, or a result, a formula or an entry, to put something right. A card at the lower
//! edge of the pages says what to click. What a click or a key does is plain code.

use frakreader_analysis::choose::{self, Choice, Wanted};
use frakreader_analysis::usages;
use frakreader_model::{Aim, Index, Place, Quote, Was};
use frakreader_render::{DocumentId, Spot};
use iced::widget::{button, column, container, opaque, row, space, text, text_input};
use iced::{Center, Element, Fill, Rectangle, Size};

use crate::style::{Icon, Style};
use crate::viewer::Message;

/// The field for typing.
pub const FIELD: &str = "choice";
/// So many are offered at a time.
const MOST: usize = 6;
const WIDTH: f32 = 470.0;

/// What is asked for, and what it is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// The last line of a proof of the index, by its number.
    ProofEnd(usize),
    /// That of a statement.
    StatementEnd(usize),
    /// The first line of a proof of this result.
    ProofStart(usize),
    /// Its last line, once that is known.
    ProofLast { of: usize, at: Place },
    /// What a proof proves instead of this result.
    Owner { proof: usize, not: usize },
    /// What else this result needs.
    Need(usize),
    /// Where a reference leads.
    Target {
        places: Vec<Place>,
        was: Was,
        quote: Option<Quote>,
        /// As it is written, and the part that is meant now.
        words: String,
        part: String,
        /// It leads to a paper now, so that part is one of that.
        is_paper: bool,
    },
}

impl Asked {
    /// What may be chosen. Nothing if it is a line.
    pub fn wanted(&self) -> Option<Wanted> {
        match self {
            Self::ProofEnd(_)
            | Self::StatementEnd(_)
            | Self::ProofStart(_)
            | Self::ProofLast { .. } => None,
            Self::Owner { .. } => Some(Wanted::Result),
            Self::Need(_) => Some(Wanted::Need),
            Self::Target { .. } => Some(Wanted::Any),
        }
    }

    /// What to do, for the user.
    fn prompt(&self, index: &Index) -> String {
        let name = |thing: &usize| usages::name(index, &Aim::Thing(*thing));
        match self {
            Self::ProofEnd(_) => "Click the last line of the proof".into(),
            Self::StatementEnd(of) => format!("Click the last line of {}", name(of)),
            Self::ProofStart(of) => format!("Click the first line of the proof of {}", name(of)),
            Self::ProofLast { of, .. } => {
                format!("Click the last line of the proof of {}", name(of))
            }
            Self::Owner { .. } => "Click what this proof proves".into(),
            Self::Need(of) => format!("Click what {} needs", name(of)),
            Self::Target { words, .. } if words.is_empty() => {
                "Click what this reference leads to".into()
            }
            Self::Target { words, .. } => format!("Click what “{}” leads to", short(words)),
        }
    }
}

fn short(words: &str) -> String {
    const LONGEST: usize = 36;
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= LONGEST {
        return words;
    }
    let first: String = words.chars().take(LONGEST).collect();
    format!("{}…", first.trim_end())
}

#[derive(Clone, Debug)]
pub struct Choosing {
    pub document: DocumentId,
    pub asked: Asked,
    /// Where the reader was. The view goes back there.
    pub back: Option<Spot>,
    /// The correction that this one is to replace.
    pub instead: Option<i64>,
    /// Where the cursor is on the pages, in physical pixels.
    pub over: Option<(f64, f64)>,
    /// The line that is right already, or that may be. Enter takes it.
    pub suggested: Option<Place>,
    /// The line that the keyboard is at. Enter takes it rather than that.
    pub marked: Option<Place>,
    pub typed: String,
    /// What fits, the best first, and the one that Enter takes.
    pub found: Vec<Choice>,
    pub cursor: usize,
    /// Why the last click was not taken.
    pub refused: Option<String>,
}

/// What is done meanwhile.
#[derive(Clone, Debug)]
pub enum InChoice {
    /// The cursor is here on the pages now, in physical pixels.
    Over((f64, f64)),
    Click((f64, f64)),
    Typed(String),
    /// One of those that fit.
    Pick(usize),
    Enter,
    Cancel,
    /// Where the proof seems to end that begins at the first line that was clicked.
    Suggested(DocumentId, Place, Option<Place>),
}

impl Choosing {
    pub fn new(document: DocumentId, asked: Asked, back: Option<Spot>) -> Self {
        Self {
            document,
            asked,
            back,
            instead: None,
            marked: None,
            over: None,
            suggested: None,
            typed: String::new(),
            found: Vec::new(),
            cursor: 0,
            refused: None,
        }
    }

    pub fn is_line(&self) -> bool {
        self.asked.wanted().is_none()
    }

    /// Looks again for what fits.
    pub fn look(&mut self, index: &Index) {
        let Some(wanted) = self.asked.wanted() else {
            return;
        };
        // What stands near is meant more often. A reference to "Lemma 3.2" that leads to the wrong place
        // is most often one to something else with this number.
        let (near, not, number) = match &self.asked {
            Asked::Owner { proof, not } => {
                let proof = index.proofs.get(*proof).map(|proof| proof.start);
                (proof, Some(*not), None)
            }
            Asked::Need(of) => {
                let thing = index.things.get(*of).map(|own| own.start);
                (thing, Some(*of), None)
            }
            Asked::Target { places, words, .. } => {
                (places.first().copied(), None, Some(words.as_str()))
            }
            _ => (None, None, None),
        };
        let Some(near) = near else { return };
        let mut found = Vec::new();
        if let Some(number) = number.filter(|_| self.typed.trim().is_empty()) {
            let label: String = number
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_alphanumeric() || *c == '.')
                .collect();
            let label = label.trim_end_matches('.');
            if !label.is_empty() {
                found = choose::choices(index, label, wanted, &near);
                found.retain(|choice| match choice.aim {
                    Aim::Thing(thing) => index.things[thing].label == label,
                    Aim::Entry(entry) => index.entries[entry].label == label,
                    Aim::Web(_) => false,
                });
            }
        }
        for choice in choose::choices(index, &self.typed, wanted, &near) {
            if found.len() >= MOST {
                break;
            }
            let is_new = !found.contains(&choice);
            if is_new && not.is_none_or(|not| choice.aim != Aim::Thing(not)) {
                found.push(choice);
            }
        }
        self.found = found;
        self.cursor = 0;
    }

    pub fn step(&mut self, down: bool) {
        self.cursor = if down {
            (self.cursor + 1).min(self.found.len().saturating_sub(1))
        } else {
            self.cursor.saturating_sub(1)
        };
    }
}

/// How wide the card is in this space.
fn width(style: &Style, room: Rectangle) -> f32 {
    style.letters(WIDTH).min(room.width - 16.0).max(1.0)
}

/// Something at the lower edge of the pages, in the middle.
fn at_the_edge<'a>(
    content: Element<'a, Message>,
    width: f32,
    room: Rectangle,
    window: Size,
) -> Element<'a, Message> {
    container(container(opaque(content)).width(width))
        .padding(iced::Padding {
            left: room.x + ((room.width - width) / 2.0).max(0.0),
            bottom: (window.height - room.y - room.height).max(0.0) + 12.0,
            ..iced::Padding::ZERO
        })
        .width(Fill)
        .height(Fill)
        .align_bottom(Fill)
        .into()
}

/// The card, over the pages in `room`.
pub fn view<'a>(
    style: &Style,
    index: &Index,
    choosing: &'a Choosing,
    room: Rectangle,
    window: Size,
) -> Element<'a, Message> {
    let act = |action| Message::Choosing(action);
    let cancel = Some(act(InChoice::Cancel));
    let close = style.small_button(Icon::Close, "Leave it as it is (Esc)", cancel, false);
    let head = row![
        container(style.strong(choosing.asked.prompt(index))).width(Fill),
        close
    ];
    let mut card = column![head.spacing(8).align_y(Center)].spacing(8);
    if let Some(why) = &choosing.refused {
        card = card.push(style.text(why.as_str()).color(style.colours.accent));
    }
    if choosing.is_line() {
        let keys = match (&choosing.asked, &choosing.suggested) {
            (Asked::ProofLast { .. } | Asked::ProofStart(_), Some(_)) => {
                "Enter takes the marked line, Up and Down mark another one. Esc leaves everything as \
                 it was."
            }
            (Asked::ProofEnd(_) | Asked::StatementEnd(_), Some(_)) => {
                "The present one is marked. Up and Down mark another one, Enter takes it. Esc \
                 leaves everything as it was."
            }
            _ => "Or Up and Down mark a line, and Enter takes it. Esc leaves everything as it was.",
        };
        card = card.push(style.note(keys));
    } else {
        let rows = choosing.found.iter().enumerate().map(|(number, choice)| {
            choice_row(style, index, choice, number, choosing.cursor == number)
        });
        if choosing.found.is_empty() {
            card = card.push(style.note("Nothing in this paper fits."));
        }
        card = card.push(column(rows));
        let hint = match &choosing.asked {
            Asked::Owner { .. } => "or type, such as: thm 3",
            _ => "or type, such as: lem 3, (2.1), [12, Theorem 5]",
        };
        let field = text_input(hint, &choosing.typed)
            .id(FIELD)
            .on_input(|typed| Message::Choosing(InChoice::Typed(typed)))
            .on_submit(act(InChoice::Enter))
            .font(style.font)
            .size(style.letters(14.0))
            .padding(0)
            .style(style.bare_input());
        let field = container(field)
            .padding([0.0, 11.0])
            .height(style.height(35.0))
            .align_y(Center)
            .style(style.active_pill());
        card = card.push(field.width(Fill));
    }
    let card = container(card)
        .padding([10, 14])
        .width(Fill)
        .style(style.card());
    at_the_edge(card.into(), width(style, room), room, window)
}

fn choice_row<'a>(
    style: &Style,
    index: &Index,
    choice: &Choice,
    number: usize,
    on: bool,
) -> Element<'a, Message> {
    let (page, title) = match choice.aim {
        Aim::Thing(thing) => {
            let own = index.things.get(thing);
            (
                own.map(|own| own.start.page),
                own.map(|own| own.title.clone()),
            )
        }
        Aim::Entry(entry) => {
            let own = index.entries.get(entry);
            let title = own.map(|own| match (own.authors.is_empty(), own.title.is_empty()) {
                (true, true) => own.text.clone(),
                (false, true) => own.authors.clone(),
                (true, false) => own.title.clone(),
                (false, false) => format!("{}, {}", own.authors, own.title),
            });
            (None, title)
        }
        Aim::Web(_) => (None, None),
    };
    let mut name = usages::name(index, &choice.aim);
    if !choice.part.is_empty() {
        name = format!("{name}, {}", choice.part);
    }
    let page = page.map(|page| format!("p. {}", page + 1));
    let title = title.filter(|title| !title.is_empty());
    let more = page
        .into_iter()
        .chain(title)
        .collect::<Vec<_>>()
        .join(" · ");
    let name = style.text(name).wrapping(text::Wrapping::None);
    let more = style.whole(style.small_name(more).width(Fill));
    let content = row![name, more];
    let row = button(container(content.spacing(12).align_y(Center)).center_y(Fill))
        .on_press(Message::Choosing(InChoice::Pick(number)))
        .padding([0, 8])
        .width(Fill)
        .height(style.row())
        .clip(true)
        .style(style.plain(false));
    style.list_row(row, on)
}

/// A few words that go away by themselves, at the same place.
pub fn said<'a>(
    style: &Style,
    words: &'a str,
    room: Rectangle,
    window: Size,
) -> Element<'a, Message> {
    let card = container(style.text(words))
        .padding([8, 14])
        .style(style.card());
    let card = container(card).center_x(Fill);
    // Clicks go through beside it.
    container(card)
        .padding(iced::Padding {
            left: room.x + 8.0,
            right: (window.width - room.x - room.width).max(0.0) + 8.0,
            bottom: (window.height - room.y - room.height).max(0.0) + 12.0,
            top: 0.0,
        })
        .width(Fill)
        .height(Fill)
        .align_bottom(Fill)
        .into()
}

/// Nothing, where the card may be at another time.
pub fn none<'a>() -> Element<'a, Message> {
    space().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::tests::index;

    fn choosing(asked: Asked) -> Choosing {
        Choosing::new(DocumentId(1), asked, None)
    }

    fn names(choosing: &Choosing, index: &Index) -> Vec<String> {
        let all = choosing.found.iter();
        all.map(|choice| usages::name(index, &choice.aim)).collect()
    }

    #[test]
    fn what_is_wrong_now_is_not_offered_again() {
        let index = index();
        let mut owner = choosing(Asked::Owner { proof: 2, not: 3 });
        owner.look(&index);
        // The nearest one above the proof comes first.
        assert_eq!(names(&owner, &index), ["Lemma 2", "Lemma 1", "Lemma 4"]);
        let mut need = choosing(Asked::Need(0));
        need.typed = "lem 1".into();
        need.look(&index);
        assert!(need.found.is_empty());
        need.typed = "[12".into();
        need.look(&index);
        assert_eq!(names(&need, &index), ["Reference [12]"]);
    }

    #[test]
    fn what_has_the_number_of_a_reference_is_offered_first() {
        let mut index = index();
        index.things[3].name = "Theorem".into();
        index.things[3].label = "4".into();
        let place = index.mentions[0].places[0];
        let mut target = choosing(Asked::Target {
            places: vec![place],
            was: Was::Words,
            quote: None,
            words: "Lemma 4(ii)".into(),
            part: String::new(),
            is_paper: false,
        });
        target.look(&index);
        let found = names(&target, &index);
        assert_eq!(found[..2], ["Theorem 4", "Lemma 4"]);
        assert!(found.len() > 2 && found.len() <= MOST);
        let mut once = found.clone();
        once.dedup();
        assert_eq!(once, found, "each is there once");
        target.typed = "eq".into();
        target.look(&index);
        assert_eq!(names(&target, &index), ["Equation (4.1)"]);
    }

    #[test]
    fn the_keyboard_stays_among_what_fits() {
        let index = index();
        let mut need = choosing(Asked::Need(0));
        assert!(!need.is_line() && choosing(Asked::ProofEnd(0)).is_line());
        need.look(&index);
        let last = need.found.len() - 1;
        for _ in 0..20 {
            need.step(true);
        }
        assert_eq!(need.cursor, last);
        need.step(false);
        assert_eq!(need.cursor, last - 1);
        need.look(&index);
        assert_eq!(need.cursor, 0);
        need.found.clear();
        need.step(true);
        assert_eq!(need.cursor, 0);
    }

    #[test]
    fn long_words_are_cut() {
        assert_eq!(short(" Lemma \n 2 "), "Lemma 2");
        let long = short(&"kites ".repeat(20));
        assert!(long.ends_with("kites…") && long.chars().count() < 38);
    }

    #[test]
    fn the_card_says_what_to_click() {
        let index = index();
        let at = index.proofs[0].start;
        let target = |words: &str| Asked::Target {
            places: vec![at],
            was: Was::Words,
            quote: None,
            words: words.into(),
            part: String::new(),
            is_paper: false,
        };
        for (asked, words) in [
            (Asked::ProofEnd(0), "Click the last line of the proof"),
            (Asked::StatementEnd(0), "Click the last line of Lemma 1"),
            (
                Asked::ProofStart(1),
                "Click the first line of the proof of Lemma 2",
            ),
            (
                Asked::ProofLast { of: 1, at },
                "Click the last line of the proof of Lemma 2",
            ),
            (
                Asked::Owner { proof: 0, not: 0 },
                "Click what this proof proves",
            ),
            (Asked::Need(0), "Click what Lemma 1 needs"),
            (target(""), "Click what this reference leads to"),
            (target("Lemma 7"), "Click what “Lemma 7” leads to"),
        ] {
            assert_eq!(asked.prompt(&index), words);
        }
    }
}
