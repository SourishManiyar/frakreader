//! Where a result, a formula or a paper is used: the third list in the panel on the right.
//! Only the rows in view become widgets.

use frakreader_analysis::usages::{self, Usages};
use frakreader_model::{Aim, Index, Mention, Source};
use iced::widget::{button, column, container, rich_text, row, scrollable, space, span};
use iced::{Center, Element, Fill, Padding};

use crate::inferred::{CORRECTED, Sure};
use crate::lines;
use crate::needs::in_view;
use crate::preview::rules::WholeLink;
use crate::style::{LEAST, Style};
use crate::viewer::Message;

pub const ID: &str = "usages";
const SIDE: f32 = 12.0;
/// The height of a line of a sentence, in sizes of the font.
const LINE: f32 = 1.3;
/// The most lines of a sentence that are shown.
const MOST: usize = 8;
/// Around the words in a row, and between two rows.
const BESIDE: f32 = 8.0;
const ABOVE: f32 = 6.0;
const BETWEEN: f32 = 4.0;

/// What a link leads to, as the index has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Thing(usize),
    Entry(usize),
}

impl Topic {
    pub fn of(aim: &Aim) -> Option<Self> {
        match aim {
            Aim::Thing(number) => Some(Self::Thing(*number)),
            Aim::Entry(number) => Some(Self::Entry(*number)),
            Aim::Web(_) => None,
        }
    }

    pub fn aim(self) -> Aim {
        match self {
            Self::Thing(number) => Aim::Thing(number),
            Self::Entry(number) => Aim::Entry(number),
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Thing(_) => "used",
            Self::Entry(_) => "cited",
        }
    }
}

/// "used 7 times", "cited twice", "used once", "not used, but 2 are doubtful"
pub fn count(topic: Topic, found: &Usages) -> String {
    let verb = topic.verb();
    match (found.sure.len(), found.doubtful.len()) {
        (0, 0) => format!("not {verb}"),
        (0, 1) => format!("not {verb}, but 1 is doubtful"),
        (0, doubtful) => format!("not {verb}, but {doubtful} are doubtful"),
        (1, _) => format!("{verb} once"),
        (2, _) => format!("{verb} twice"),
        (sure, _) => format!("{verb} {sure} times"),
    }
}

/// The same as the beginning of a sentence.
pub fn label(topic: Topic, found: &Usages) -> String {
    let count = count(topic, found);
    let mut letters = count.chars();
    let first = letters.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

/// What was asked for in a tab.
#[derive(Clone, Debug)]
pub struct Asked {
    /// Where it was asked from. That leads to the thing also before the index is there.
    pub link: WholeLink,
    /// Nothing until it is known what this is.
    pub found: Option<Found>,
    /// The doubtful ones are listed as well.
    pub with_doubtful: bool,
    /// How far the list is scrolled, in logical pixels.
    pub offset: f32,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub topic: Topic,
    pub usages: Usages,
}

impl Found {
    pub fn new(index: &Index, topic: Topic) -> Self {
        Self {
            topic,
            usages: usages::usages(index, &topic.aim()),
        }
    }
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A mention, by its number in the index.
    Mention { number: usize, doubtful: bool },
    /// "3 more are doubtful"
    More(usize),
}

impl Asked {
    pub fn count(&self) -> usize {
        let Some(found) = &self.found else { return 0 };
        let doubtful = found.usages.doubtful.len();
        let shown = if self.with_doubtful { doubtful } else { 0 };
        found.usages.sure.len() + usize::from(doubtful > 0) + shown
    }

    pub fn row(&self, at: usize) -> Option<Row> {
        let Usages { sure, doubtful } = &self.found.as_ref()?.usages;
        if let Some(number) = sure.get(at) {
            return Some(Row::Mention {
                number: *number,
                doubtful: false,
            });
        }
        match (at - sure.len()).checked_sub(1) {
            None => (!doubtful.is_empty()).then_some(Row::More(doubtful.len())),
            Some(at) if self.with_doubtful => doubtful.get(at).map(|number| Row::Mention {
                number: *number,
                doubtful: true,
            }),
            Some(_) => None,
        }
    }
}

/// What is done in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InUsages {
    /// Goes to a mention, by its number in the index.
    Go(usize),
    /// Lists the doubtful ones as well, or not any more.
    Doubtful,
}

/// What is known about what was asked for.
pub enum State<'a> {
    /// Nothing was asked for yet.
    Nothing,
    /// The paper has not been read yet.
    NotReady,
    /// It is a scan.
    NoText,
    /// The index has nothing at that place.
    Unknown,
    Found(&'a Index, &'a Asked, &'a Found),
}

/// The space for the rows, in a panel of this height.
pub fn rows_height(style: &Style, height: f32) -> f32 {
    (height - style.head()).max(1.0)
}

/// The words around a reference, cut so that it is in the first lines: before it, itself, and
/// after it.
pub fn parts(mention: &Mention, before: usize) -> (String, &str, &str) {
    let sentence = &mention.sentence;
    let at = mention.at.clone();
    let (Some(start), Some(own), Some(end)) = (
        sentence.get(..at.start),
        sentence.get(at.clone()),
        sentence.get(at.end..),
    ) else {
        return (sentence.clone(), "", "");
    };
    let letters = start.chars().count();
    if letters <= before {
        return (start.to_owned(), own, end);
    }
    let from = start.char_indices().nth(letters - before);
    let rest = from.map_or("", |(at, _)| &start[at..]);
    // Whole words.
    let rest = rest.split_once(' ').map_or(rest, |(_, rest)| rest);
    (format!("… {rest}"), own, end)
}

/// The words around a reference, which is marked in them, on as many lines as they need: the whole
/// sentence, or a part of a very long one.
pub struct Excerpt {
    parts: [String; 3],
    /// In logical pixels.
    size: f32,
    lines: usize,
}

impl Excerpt {
    /// In letters of this size, given for the usual one, and a space of this width.
    pub fn new(style: &Style, mention: &Mention, size: f32, room: f32) -> Self {
        let size = style.letters(size);
        let room = room.max(size * 4.0);
        let of = |(before, own, after): (String, &str, &str)| {
            let words = format!("{before}{own}{after}");
            let lines = lines::count(style.font, &words, size, room);
            (before, own.to_owned(), after.to_owned(), words, lines)
        };
        let (mut before, mut own, mut after, mut words, mut lines) = of(parts(mention, usize::MAX));
        if lines > MOST {
            // It begins about a line and a half before the reference.
            let letters = (room / (size * 0.54) * 1.4) as usize;
            (before, own, after, words, lines) = of(parts(mention, letters));
        }
        if lines > MOST {
            let kept = lines::first(style.font, &words, size, room, MOST);
            let mut rest = kept.as_str();
            // Each part has as much of it as there is.
            let mut take = |most: usize| {
                let mut end = most.min(rest.len());
                while !rest.is_char_boundary(end) {
                    end -= 1;
                }
                let (part, others) = rest.split_at(end);
                rest = others;
                part.to_owned()
            };
            (before, own, after) = (take(before.len()), take(own.len()), take(usize::MAX));
            lines = MOST;
        }
        Self {
            parts: [before, own, after],
            size,
            lines,
        }
    }

    pub fn height(&self) -> f32 {
        (self.lines as f32 * self.size * LINE).ceil()
    }

    pub fn view<'a>(self, style: &Style) -> Element<'a, Message> {
        let height = self.height();
        let [before, own, after] = self.parts;
        let words = rich_text![
            span::<(), _>(before),
            span(own).background(style.colours.accent_soft),
            span(after),
        ];
        let words = words.font(style.font).size(self.size).line_height(LINE);
        container(words).max_height(height).clip(true).into()
    }
}

/// How a mention is labelled, and how high the line with that is.
fn label_of(mention: &Mention, doubtful: bool) -> Option<&'static str> {
    match (doubtful, mention.source) {
        (true, _) => Some("Doubtful"),
        (false, Source::Inferred) => Some(Sure::of(mention.confidence).label()),
        (false, Source::ByHand) => Some(CORRECTED),
        (false, Source::Link) => None,
    }
}

/// The height of the line with the page above a sentence.
fn head_of_row(style: &Style, label: Option<&str>) -> f32 {
    match label {
        // It can be clicked.
        Some(CORRECTED) => LEAST,
        _ => (style.letters(13.0) * LINE + 2.0).ceil(),
    }
}

fn excerpt_in(style: &Style, mention: &Mention, width: f32) -> Excerpt {
    Excerpt::new(
        style,
        mention,
        13.0,
        width - 2.0 * SIDE + 6.0 - 2.0 * BESIDE,
    )
}

/// Where the rows are in a list of this width: the top of each, and the end.
pub fn tops(style: &Style, index: &Index, asked: &Asked, width: f32) -> Vec<f32> {
    let mut top = 0.0;
    let mut tops = vec![top];
    for at in 0..asked.count() {
        let own = match asked.row(at) {
            Some(Row::Mention { number, doubtful }) => {
                index.mentions.get(number).map(|own| (own, doubtful))
            }
            _ => None,
        };
        top += own.map_or(style.row() + BETWEEN, |(own, doubtful)| {
            let head = head_of_row(style, label_of(own, doubtful));
            head + excerpt_in(style, own, width).height() + 2.0 * ABOVE + BETWEEN
        });
        tops.push(top);
    }
    tops
}

/// The list. It fills a panel of this width and height.
pub fn view<'a>(
    style: &Style,
    state: &State<'_>,
    (width, height): (f32, f32),
    keyboard: Option<usize>,
) -> Element<'a, Message> {
    let note = |words: String| -> Element<'a, Message> {
        container(style.note(words))
            .padding([4.0, SIDE + 2.0])
            .into()
    };
    let (index, asked, found) = match state {
        State::Nothing => {
            return note(
                "Right-click a result, the number of a formula, an entry of the bibliography, \
                 or a reference to one of these. Then press U, or the button in the box."
                    .into(),
            );
        }
        State::NotReady => {
            return note(
                "The paper is still being read. The list comes as soon as that is done.".into(),
            );
        }
        State::NoText => {
            return note(
                "This paper has no text, so references cannot be found in it. It may be a scan."
                    .into(),
            );
        }
        State::Unknown => {
            return note(
                "The box shows nothing that has a number in this paper, so it is not known where \
                 it is used."
                    .into(),
            );
        }
        State::Found(index, asked, found) => (*index, *asked, *found),
    };
    let name = usages::name(index, &found.topic.aim());
    let head = |words: String| {
        let words = style.name(words).font(style.strong_font());
        container(style.whole(words))
            .padding([0.0, SIDE + 2.0])
            .height(style.head())
            .align_y(Center)
            .width(Fill)
    };
    let count = asked.count();
    if count == 0 {
        let none = format!("No reference to {name} was found in this paper.");
        return column![head(name), note(none)].into();
    }
    let title = head(format!(
        "{name}: {}",
        self::count(found.topic, &found.usages)
    ));
    let height = rows_height(style, height);
    let tops = tops(style, index, asked, width);
    let shown = in_view(&tops, asked.offset, height);
    let (above, below) = (tops[shown.start], tops[count] - tops[shown.end]);
    let rows = shown.filter_map(|at| {
        let high = tops[at + 1] - tops[at];
        let element = match asked.row(at)? {
            Row::Mention { number, doubtful } => {
                let mention = index.mentions.get(number)?;
                row_of(style, number, mention, doubtful, (width, high))
            }
            Row::More(more) => more_row(style, more, asked.with_doubtful, high),
        };
        Some(style.list_row(element, keyboard == Some(at)))
    });
    let list = column![space().height(above)]
        .extend(rows)
        .push(space().height(below));
    let list = scrollable(list.width(Fill))
        .id(ID)
        .width(Fill)
        .height(Fill)
        .on_scroll(|viewport| Message::PanelScrolled(viewport.absolute_offset().y))
        .style(style.scroll());
    column![title, list].into()
}

fn padded<'a>(content: Element<'a, Message>, height: f32) -> Element<'a, Message> {
    container(content)
        .height(height)
        .padding(Padding {
            left: SIDE - 6.0,
            right: SIDE,
            ..Padding::ZERO
        })
        .into()
}

fn row_of<'a>(
    style: &Style,
    number: usize,
    mention: &Mention,
    doubtful: bool,
    (width, height): (f32, f32),
) -> Element<'a, Message> {
    let page = mention.places.first().map_or(0, |place| place.page);
    let page = style.note(format!("p. {}", page + 1));
    let label = label_of(mention, doubtful);
    let tag = label.map(|label| match label {
        CORRECTED => style.corrected(),
        label => style.tag(label),
    });
    let head = row![page].push(tag).spacing(8).align_y(Center);
    let head = head.height(head_of_row(style, label));
    let words = excerpt_in(style, mention, width).view(style);
    let go = button(column![head, words])
        .on_press(Message::InUsages(InUsages::Go(number)))
        .padding([ABOVE, BESIDE])
        .width(Fill)
        .height(height - BETWEEN)
        .clip(true)
        .style(style.plain(false));
    padded(go.into(), height)
}

fn more_row<'a>(style: &Style, more: usize, shown: bool, height: f32) -> Element<'a, Message> {
    let verb = if more == 1 { "is" } else { "are" };
    let words = format!("{more} more {verb} doubtful");
    let act = if shown { "Hide" } else { "Show" };
    let content = row![style.note(words).width(Fill), style.note(act)].align_y(Center);
    let go = button(container(content).center_y(Fill))
        .on_press(Message::InUsages(InUsages::Doubtful))
        .padding([0.0, BESIDE])
        .width(Fill)
        .height(height - BETWEEN)
        .style(style.plain(shown));
    padded(go.into(), height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inferred::tests::{mention, place};
    use crate::prefs::Prefs;

    fn found(sure: usize, doubtful: usize) -> Usages {
        Usages {
            sure: (0..sure).collect(),
            doubtful: (100..100 + doubtful).collect(),
        }
    }

    #[test]
    fn the_button_says_how_often_something_is_used() {
        let says = |topic, sure, doubtful| label(topic, &found(sure, doubtful));
        assert_eq!(says(Topic::Thing(0), 7, 0), "Used 7 times");
        assert_eq!(says(Topic::Thing(0), 1, 3), "Used once");
        assert_eq!(says(Topic::Thing(0), 0, 0), "Not used");
        assert_eq!(says(Topic::Entry(0), 2, 0), "Cited twice");
        assert_eq!(says(Topic::Entry(0), 0, 1), "Not cited, but 1 is doubtful");
    }

    fn asked(sure: usize, doubtful: usize) -> Asked {
        let target = crate::preview::rules::tests::target(1);
        Asked {
            link: WholeLink {
                document: frakreader_render::DocumentId(1),
                origin: crate::page::Origin::Own,
                page: 0,
                first: 0,
                last: 0,
                target,
                topic: None,
                end: None,
            },
            found: Some(Found {
                topic: Topic::Thing(0),
                usages: found(sure, doubtful),
            }),
            with_doubtful: false,
            offset: 0.0,
        }
    }

    #[test]
    fn doubtful_ones_are_one_line_until_they_are_asked_for() {
        let mut asked = asked(2, 3);
        let mention = |number, doubtful| Some(Row::Mention { number, doubtful });
        assert_eq!(asked.count(), 3);
        assert_eq!(asked.row(1), mention(1, false));
        assert_eq!(asked.row(2), Some(Row::More(3)));
        assert_eq!(asked.row(3), None);
        asked.with_doubtful = true;
        assert_eq!(asked.count(), 6);
        assert_eq!(asked.row(3), mention(100, true));
        assert_eq!(asked.row(5), mention(102, true));
        assert_eq!(asked.row(6), None);
        let none = super::tests::asked(2, 0);
        assert_eq!((none.count(), none.row(2)), (2, None));
    }

    #[test]
    fn the_reference_is_seen_whatever_stands_before_it() {
        let place = vec![place(0, 0.0, 0.0, 10.0)];
        let mut mention = mention(place, "Lemma 2", Aim::Thing(0), 95);
        assert_eq!(
            parts(&mention, 40),
            ("This follows from ".into(), "Lemma 2", " at once.")
        );
        assert_eq!(parts(&mention, 10).0, "… from ");
        mention.sentence = format!("{}Lemma 2 é", "é ".repeat(100));
        mention.at = 300..307;
        let (before, own, after) = parts(&mention, 30);
        assert_eq!((own, after), ("Lemma 2", " é"));
        assert!(before.chars().count() < 34, "{before}");
        // Never a cut inside of a letter, whatever was read from the disk.
        mention.at = 1..2;
        assert_eq!(parts(&mention, 30).1, "");
    }

    /// No holes, and nothing is left out but of a very long one.
    #[test]
    fn a_row_is_as_high_as_its_sentence() {
        let style = Style::new(&Prefs::default(), None);
        let own = |sentence: String| {
            let mut own = mention(vec![place(0, 0.0, 0.0, 10.0)], "Lemma 2", Aim::Thing(0), 95);
            let at = sentence.find("Lemma 2").unwrap();
            own.at = at..at + 7;
            own.sentence = sentence;
            own
        };
        let long = |before: usize, after: usize| {
            let words = |count: usize| "walkers and lanterns ".repeat(count);
            own(format!("{}Lemma 2 {}end.", words(before), words(after)))
        };
        let of = |mention: &Mention, width: f32| Excerpt::new(&style, mention, 13.0, width);
        let one = of(&own("By Lemma 2.".into()), 360.0);
        assert_eq!(one.lines, 1);
        for width in [150.0, 360.0, 700.0] {
            let four = of(&long(3, 3), width);
            assert_eq!(four.parts.concat(), long(3, 3).sentence, "{width}");
            assert!(four.lines > 1 && four.height() > one.height());
            let much = of(&long(60, 60), width);
            let [before, own, after] = &much.parts;
            assert_eq!((much.lines, own.as_str()), (MOST, "Lemma 2"), "{width}");
            assert!(before.starts_with("… ") && after.ends_with('…'), "{width}");
            // The reference is in the first lines.
            let above = lines::count(style.font, before, 13.0, width);
            assert!(above <= 3, "{width}: {above}");
        }
    }
}
