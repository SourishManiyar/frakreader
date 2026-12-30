//! What a result depends on, as a list that opens step by step: the fourth list in the panel
//! on the right. Only the rows in view become widgets.
//!
//! What a click or a key does here is plain code that knows nothing of windows.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

pub use frakreader_analysis::depends::On;
use frakreader_analysis::depends::{Dependencies, Need, Needs};
use frakreader_analysis::graph::Graph;
use frakreader_analysis::usages;
use frakreader_model::{Aim, Index, Mention, Place, Source, ThingKind};
use iced::widget::{button, column, container, mouse_area, row, scrollable, space, text};
use iced::{Center, Element, Fill, Length, Padding};

use crate::graph::Drawn;
use crate::graph_view;
use crate::inferred::CORRECTED;
use crate::menu::{Act, InMenu, Of};
use crate::preview::rules::WholeLink;
use crate::style::{Icon, Style};
use crate::usages::{Excerpt, Topic};
use crate::viewer::Message;

pub const ID: &str = "needs";
const SIDE: f32 = 12.0;
/// The heights of a row, of a sentence, of a line above the list, of the one that says how
/// many are doubtful, and of the title.
const LINE: f32 = 26.0;
/// How much further right each step begins, and the most steps that are seen.
const STEP: f32 = 15.0;
const STEPS: usize = 8;
/// The size of the letters of a sentence, and the space at both sides of it.
const WORDS: f32 = 12.5;
const BEFORE: f32 = 26.0;
const AFTER: f32 = 6.0;

/// A row that is open: what is needed, and by which result.
type Key = (usize, On);

/// What is open in the list.
#[derive(Clone, Debug, Default)]
struct Opened {
    rows: HashSet<Key>,
    /// The results of which the doubtful needs are listed as well.
    doubtful: HashSet<usize>,
}

/// What was asked for in a tab.
#[derive(Clone, Debug)]
pub struct Asked {
    /// Where it was asked from. That leads to the result also before the index is there.
    pub link: WholeLink,
    /// Nothing until it is known what this is.
    pub found: Option<Found>,
    /// How far the list is scrolled, in logical pixels.
    pub offset: f32,
    /// The row that the keyboard is at, if it is in the list. In the graph it only says that the
    /// keyboard is there.
    pub cursor: Option<usize>,
    /// The graph, as long as it is shown.
    pub drawn: Option<Box<Drawn>>,
    /// The graph covers the pages.
    pub large: bool,
}

/// A result with what it depends on, as far as that was opened.
#[derive(Clone, Debug)]
pub struct Found {
    /// One of the things of the index.
    pub top: usize,
    /// Those that were at the top before, with what was open there.
    before: Vec<(usize, Opened)>,
    depends: Dependencies,
    /// Of the results that are in the list.
    needs: HashMap<usize, Needs>,
    open: Opened,
    pub rows: Vec<Row>,
}

/// What can be done with a row that names something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Closed,
    Open,
    /// There is nothing to open.
    Empty,
    /// It is further up already, as something that this result needs.
    Above(usize),
}

/// A row of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// What a result needs, by its place in [`Needs::all`], or in [`Needs::doubtful`].
    Need {
        of: usize,
        at: usize,
        depth: usize,
        state: State,
        doubtful: bool,
    },
    /// The words around a reference, by its number in the index.
    Sentence { mention: usize, depth: usize },
    /// So many more are doubtful. They are listed below it, or not.
    Doubtful {
        of: usize,
        count: usize,
        depth: usize,
        shown: bool,
    },
    /// Adds something that the result at the top needs. Always the last one.
    Add,
}

/// The result that this belongs to: a formula or a part of a result counts as that.
pub fn result_of(index: &Index, topic: Topic) -> Option<usize> {
    let Topic::Thing(number) = topic else {
        return None;
    };
    let thing = index.things.get(number)?;
    if thing.kind == ThingKind::Result {
        Some(number)
    } else {
        thing.inside
    }
}

impl Found {
    pub fn new(index: &Index, top: usize) -> Self {
        let mut found = Self {
            top,
            before: Vec::new(),
            depends: Dependencies::new(index),
            needs: HashMap::new(),
            open: Opened::default(),
            rows: Vec::new(),
        };
        found.list(index);
        found
    }

    /// The user has put something right in this index. The numbers of its results are the same, so
    /// everything that is open stays open.
    fn renew(&mut self, index: &Index) {
        self.depends = Dependencies::new(index);
        self.needs.clear();
        self.list(index);
    }

    fn needs_of(&mut self, index: &Index, of: usize) -> &Needs {
        let depends = &self.depends;
        self.needs
            .entry(of)
            .or_insert_with(|| depends.needs(index, of))
    }

    /// What the result at the top needs at once.
    pub fn direct(&self) -> Option<&Needs> {
        self.needs.get(&self.top)
    }

    pub fn depends(&self) -> &Dependencies {
        &self.depends
    }

    /// The graph shows more results than the list may have open.
    pub fn learn(&mut self, graph: &Graph) {
        for (on, needs) in graph.boxes.iter().zip(&graph.needs) {
            if let On::Result(result) = on {
                self.needs.entry(*result).or_insert_with(|| needs.clone());
            }
        }
    }

    /// What a result needs, if that was looked at.
    pub fn needs(&self, of: usize) -> Option<&Needs> {
        self.needs.get(&of)
    }

    pub fn need(&self, row: usize) -> Option<&Need> {
        self.need_in(self.rows.get(row)?)
    }

    /// What a row is about, which need not be in the list.
    pub fn need_in(&self, row: &Row) -> Option<&Need> {
        match row {
            Row::Need {
                of, at, doubtful, ..
            } => {
                let needs = self.needs.get(of)?;
                let list = if *doubtful {
                    &needs.doubtful
                } else {
                    &needs.all
                };
                list.get(*at)
            }
            _ => None,
        }
    }

    /// Whether something was at the top before.
    pub fn can_go_back(&self) -> bool {
        !self.before.is_empty()
    }

    /// Makes the rows anew. Something that is in the list twice can be opened only where it
    /// comes first, so the list ends however results refer to each other.
    fn list(&mut self, index: &Index) {
        let mut rows = Vec::new();
        // Under which result each was seen first.
        let mut seen = HashMap::from([(self.top, self.top)]);
        self.list_needs(index, self.top, 0, &mut seen, &mut rows);
        rows.push(Row::Add);
        self.rows = rows;
    }

    fn list_needs(
        &mut self,
        index: &Index,
        of: usize,
        depth: usize,
        seen: &mut HashMap<usize, usize>,
        rows: &mut Vec<Row>,
    ) {
        let needs = self.needs_of(index, of).clone();
        for (at, need) in needs.all.iter().enumerate() {
            let mut inner = None;
            let state = match need.on {
                On::Result(result) if seen.contains_key(&result) => State::Above(seen[&result]),
                _ => {
                    if let On::Result(result) = need.on {
                        seen.insert(result, of);
                        let own = self.needs_of(index, result);
                        let has_needs = !own.all.is_empty() || !own.doubtful.is_empty();
                        inner = has_needs.then_some(result);
                    }
                    match self.open.rows.contains(&(of, need.on.clone())) {
                        _ if inner.is_none() && need.mentions.is_empty() => State::Empty,
                        true => State::Open,
                        false => State::Closed,
                    }
                }
            };
            rows.push(Row::Need {
                of,
                at,
                depth,
                state,
                doubtful: false,
            });
            if state != State::Open {
                continue;
            }
            let depth = depth + 1;
            let mentions = need.mentions.iter();
            rows.extend(mentions.map(|mention| Row::Sentence {
                mention: *mention,
                depth,
            }));
            if let Some(result) = inner {
                self.list_needs(index, result, depth, seen, rows);
            }
        }
        if needs.doubtful.is_empty() {
            return;
        }
        let shown = self.open.doubtful.contains(&of);
        rows.push(Row::Doubtful {
            of,
            count: needs.doubtful.len(),
            depth,
            shown,
        });
        let listed = needs.doubtful.iter().enumerate().filter(|_| shown);
        for (at, need) in listed {
            // They open only to their sentences: what a guess needs is not followed.
            let open = self.open.rows.contains(&(of, need.on.clone()));
            rows.push(Row::Need {
                of,
                at,
                depth,
                state: if open { State::Open } else { State::Closed },
                doubtful: true,
            });
            let mentions = need.mentions.iter().filter(|_| open);
            rows.extend(mentions.map(|mention| Row::Sentence {
                mention: *mention,
                depth: depth + 1,
            }));
        }
    }

    /// Opens a row, or closes it. Returns whether that is possible.
    pub fn toggle(&mut self, index: &Index, row: usize) -> bool {
        let (of, state) = match self.rows.get(row).copied() {
            Some(Row::Need { of, state, .. }) => (of, state),
            Some(Row::Doubtful { of, shown, .. }) => {
                if shown {
                    self.open.doubtful.remove(&of);
                } else {
                    self.open.doubtful.insert(of);
                }
                self.list(index);
                return true;
            }
            _ => return false,
        };
        let Some(need) = self.need(row) else {
            return false;
        };
        let key = (of, need.on.clone());
        match state {
            State::Closed => self.open.rows.insert(key),
            State::Open => self.open.rows.remove(&key),
            State::Empty | State::Above(_) => return false,
        };
        self.list(index);
        true
    }

    /// Puts another result at the top.
    pub fn go_to(&mut self, index: &Index, top: usize) {
        if top == self.top {
            return;
        }
        let open = std::mem::take(&mut self.open);
        self.before.push((self.top, open));
        self.top = top;
        self.list(index);
    }

    /// Puts the one at the top again that was there before.
    pub fn go_back(&mut self, index: &Index) -> bool {
        let Some((top, open)) = self.before.pop() else {
            return false;
        };
        (self.top, self.open) = (top, open);
        self.list(index);
        true
    }

    /// The row in which something is that is further up.
    pub fn first_row_of(&self, on: &On) -> Option<usize> {
        (0..self.rows.len()).find(|row| {
            let elsewhere = matches!(
                self.rows[*row],
                Row::Need {
                    state: State::Above(_),
                    ..
                } | Row::Need { doubtful: true, .. }
            );
            !elsewhere && self.need(*row).is_some_and(|need| need.on == *on)
        })
    }

    /// The row that a row stands under.
    fn parent(&self, row: usize) -> Option<usize> {
        if matches!(self.rows.get(row)?, Row::Need { doubtful: true, .. }) {
            let mut above = (0..row).rev();
            return above.find(|above| matches!(self.rows[*above], Row::Doubtful { .. }));
        }
        let depth = self.rows.get(row)?.depth().checked_sub(1)?;
        (0..row)
            .rev()
            .find(|above| matches!(self.rows[*above], Row::Need { depth: own, .. } if own == depth))
    }
}

impl Row {
    fn depth(&self) -> usize {
        match self {
            Self::Need { depth, .. }
            | Self::Sentence { depth, .. }
            | Self::Doubtful { depth, .. } => *depth,
            Self::Add => 0,
        }
    }

    fn height(&self, style: &Style, index: &Index, width: f32) -> f32 {
        match self {
            Self::Need { .. } => style.two_lines(),
            Self::Sentence { mention, .. } => {
                let own = index.mentions.get(*mention);
                let own = own.map(|own| self.excerpt(style, own, width));
                let words = own.map_or(0.0, |own| own.height());
                (words + 12.0).max(style.small_side() + 4.0)
            }
            Self::Doubtful { .. } | Self::Add => style.row(),
        }
    }

    /// The words around a reference, in a list of this width.
    fn excerpt(&self, style: &Style, mention: &Mention, width: f32) -> Excerpt {
        let room = width - 2.0 * SIDE - self.inset(width) - style.small_side();
        Excerpt::new(style, mention, WORDS, room - BEFORE - AFTER)
    }

    /// How much further right it begins than the first ones.
    fn inset(&self, width: f32) -> f32 {
        self.depth().min(STEPS) as f32 * STEP.min(width * 0.05)
    }
}

/// A key while the keyboard is in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
    /// Opens a row, or goes into it if it is open.
    In,
    /// Closes a row, or goes to the one that it stands under.
    Out,
}

impl Asked {
    /// See [`Found::renew`]. The keyboard stays where it was, or goes to what is there now.
    pub fn renew(&mut self, index: &Index) {
        let Some(found) = &mut self.found else { return };
        let key = |found: &Found, row: usize| match found.rows.get(row)? {
            Row::Need { of, .. } => Some((*of, Some(found.need(row)?.on.clone()))),
            Row::Doubtful { of, .. } => Some((*of, None)),
            Row::Sentence { .. } | Row::Add => None,
        };
        let before = self.cursor.and_then(|cursor| key(found, cursor));
        found.renew(index);
        let last = found.rows.len().saturating_sub(1);
        self.cursor = self.cursor.map(|cursor| {
            let mut rows = 0..found.rows.len();
            let same = rows.find(|row| before.is_some() && key(found, *row) == before);
            same.unwrap_or(cursor.min(last))
        });
    }

    /// Moves the keyboard. What is at the end stays there.
    pub fn step(&mut self, index: &Index, step: Step) {
        let (Some(cursor), Some(found)) = (self.cursor, &mut self.found) else {
            return;
        };
        let last = found.rows.len().saturating_sub(1);
        let cursor = cursor.min(last);
        let state = match found.rows.get(cursor) {
            Some(Row::Need { state, .. }) => Some(*state),
            Some(Row::Doubtful { shown: true, .. }) => Some(State::Open),
            Some(Row::Doubtful { shown: false, .. }) => Some(State::Closed),
            _ => None,
        };
        let to = match (step, state) {
            (Step::Up, _) => cursor.saturating_sub(1),
            (Step::Down, _) => (cursor + 1).min(last),
            (Step::In, Some(State::Closed)) | (Step::Out, Some(State::Open)) => {
                found.toggle(index, cursor);
                cursor
            }
            (Step::In, Some(State::Open)) => (cursor + 1).min(last),
            // To where it can be opened.
            (Step::In, Some(State::Above(_))) => {
                let on = found.need(cursor).map(|need| need.on.clone());
                on.and_then(|on| found.first_row_of(&on)).unwrap_or(cursor)
            }
            (Step::In, _) => cursor,
            (Step::Out, _) => found.parent(cursor).unwrap_or(cursor),
        };
        self.cursor = Some(to);
    }
}

/// What is done in the list, with rows by their number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InNeeds {
    /// Goes to what a row names, or to the reference that it shows.
    Go(usize),
    Toggle(usize),
    /// Shows it in the box.
    Show(usize),
    /// Puts it at the top.
    Top(usize),
    /// Back to what was at the top before.
    Back,
    /// Goes to the result at the top, or to its proof with this number in the index.
    GoToTop,
    Proof(usize),
}

/// What is known about what was asked for.
pub enum Known<'a> {
    /// Nothing was asked for yet.
    Nothing,
    /// The paper has not been read yet.
    NotReady,
    /// It is a scan.
    NoText,
    /// That is no result, or the index does not know it.
    Unknown,
    Found(&'a Index, &'a Asked, &'a Found),
}

/// Where the rows are in the list, in logical pixels: the top of each, and the end.
pub fn tops(style: &Style, index: &Index, rows: &[Row], width: f32) -> Vec<f32> {
    let mut top = 0.0;
    let mut tops = vec![top];
    for row in rows {
        top += row.height(style, index, width);
        tops.push(top);
    }
    tops
}

/// The rows seen in a list of this height that is scrolled this far.
pub fn in_view(tops: &[f32], offset: f32, height: f32) -> Range<usize> {
    let count = tops.len() - 1;
    let offset = offset.clamp(0.0, (tops[count] - height).max(0.0));
    let first = tops.partition_point(|top| *top <= offset).saturating_sub(1);
    let end = tops.partition_point(|top| *top < offset + height);
    first.min(count)..end.clamp(first.min(count), count)
}

/// Where to scroll so that this row is seen whole, if it is not.
pub fn scroll_to_show(tops: &[f32], row: usize, offset: f32, height: f32) -> Option<f32> {
    let (top, end) = (*tops.get(row)?, *tops.get(row + 1)?);
    if top < offset {
        Some(top)
    } else if end > offset + height {
        Some((end - height).max(0.0))
    } else {
        None
    }
}

/// How high everything above the list is.
pub fn head_height(style: &Style, index: &Index, found: &Found) -> f32 {
    // Without a proof one line says so, and one is the way to show it.
    let lines = match proofs_of(index, found).len() {
        0 => 2,
        proofs => proofs,
    };
    proof_line_end(style, lines - 1) + 6.0
}

/// How high the name of the result is.
pub fn title_height(style: &Style) -> f32 {
    style.head()
}

/// Where the line of one of its proofs ends, from the top.
pub fn proof_line_end(style: &Style, line: usize) -> f32 {
    style.head() + (line + 1) as f32 * style.height(LINE)
}

pub fn proofs_of(index: &Index, found: &Found) -> Vec<usize> {
    proofs_of_result(index, found, found.top)
}

pub fn proofs_of_result(index: &Index, found: &Found, of: usize) -> Vec<usize> {
    let proofs = found.needs(of).map_or(&[][..], |needs| &needs.proofs);
    let is_there = |proof: &&usize| **proof < index.proofs.len();
    proofs.iter().filter(is_there).copied().collect()
}

/// What a row is called: "Lemma 3.2", or "\[12, Theorem 5\]".
pub fn name(index: &Index, on: &On) -> String {
    match on {
        On::Result(thing) | On::Other(thing) => usages::name(index, &Aim::Thing(*thing)),
        On::Paper(entry, part) => {
            let own = index.entries.get(*entry);
            let label = own.map_or("", |entry| entry.label.as_str());
            match (label.is_empty(), part.is_empty()) {
                (false, true) => format!("[{label}]"),
                (false, false) => format!("[{label}, {part}]"),
                // Entries without numbers are known by their authors.
                (true, true) => usages::name(index, &Aim::Entry(*entry)),
                (true, false) => format!("{}, {part}", usages::name(index, &Aim::Entry(*entry))),
            }
        }
    }
}

/// The same in so many letters, if short words are enough for that: the number is what
/// matters.
fn fitting(name: String, letters: usize) -> String {
    const SHORT: [(&str, &str); 9] = [
        ("Theorem ", "Thm. "),
        ("Proposition ", "Prop. "),
        ("Corollary ", "Cor. "),
        ("Definition ", "Def. "),
        ("Lemma ", "Lem. "),
        ("Conjecture ", "Conj. "),
        ("Remark ", "Rem. "),
        ("Example ", "Ex. "),
        ("Equation ", ""),
    ];
    if name.chars().count() <= letters {
        return name;
    }
    let short = SHORT.iter().find(|(long, _)| name.starts_with(long));
    short.map_or(name.clone(), |(long, short)| name.replacen(long, short, 1))
}

/// Its title, or who wrote it. Empty if that is not known.
pub fn title(index: &Index, on: &On) -> String {
    match on {
        On::Result(thing) | On::Other(thing) => {
            let own = index.things.get(*thing);
            own.map_or_else(String::new, |own| own.title.clone())
        }
        On::Paper(entry, _) => {
            let own = index.entries.get(*entry);
            // Without a number it is called by its authors already.
            own.map_or_else(String::new, |own| {
                if own.label.is_empty() || own.authors.is_empty() {
                    own.title.clone()
                } else {
                    own.authors.clone()
                }
            })
        }
    }
}

/// What else there is to say about it, the most important first.
pub fn remarks(index: &Index, found: &Found, need: &Need, state: State) -> String {
    let mut words = Vec::new();
    let name = |thing: usize| usages::name(index, &Aim::Thing(thing));
    if is_added(need) {
        words.push("Added by you".into());
    }
    if let State::Above(under) = state {
        let place = match need.on {
            On::Result(result) if result == found.top => "at the top".into(),
            _ if under == found.top => "further up".into(),
            _ => format!("further up, in {}", name(under)),
        };
        words.push(place);
    }
    let place = match need.on {
        On::Result(thing) | On::Other(thing) => index.things.get(thing).map(|own| own.start),
        On::Paper(..) => None,
    };
    words.extend(place.map(|place| format!("p. {}", place.page + 1)));
    if !need.in_proof && !is_added(need) {
        words.push("only in the statement".into());
    }
    if need.stated && need.mentions.is_empty() {
        words.push("stated in the proof".into());
    }
    words.extend(
        need.proof_of
            .map(|of| format!("in the proof of {}", name(of))),
    );
    match need.on {
        On::Result(thing) | On::Other(thing) => {
            let title = index.things.get(thing).map(|own| own.title.clone());
            words.extend(title.filter(|title| !title.is_empty()));
        }
        On::Paper(entry, _) => {
            let own = index.entries.get(entry);
            let authors = own.map(|own| own.authors.clone());
            let numbered = own.is_some_and(|own| !own.label.is_empty());
            words.extend(authors.filter(|names| numbered && !names.is_empty()));
            let title = own.map(|own| own.title.clone());
            words.extend(title.filter(|title| !title.is_empty()));
        }
    }
    words.join(" · ")
}

/// Whether nothing in the paper says so but the user.
pub fn is_added(need: &Need) -> bool {
    need.by_hand && need.mentions.is_empty()
}

/// Who says that it is needed, if not a link of the document.
pub fn said_by(index: &Index, need: &Need) -> Option<Source> {
    let mentions = need.mentions.iter().filter_map(|m| index.mentions.get(*m));
    let sources: Vec<Source> = mentions.map(|mention| mention.source).collect();
    match () {
        () if need.by_hand => (!is_added(need)).then_some(Source::ByHand),
        () if sources.contains(&Source::Link) => None,
        () if sources.contains(&Source::ByHand) => Some(Source::ByHand),
        () => Some(Source::Inferred),
    }
}

/// Where a row leads to.
pub fn place_of(index: &Index, found: &Found, row: usize) -> Option<Place> {
    if let Some(Row::Sentence { mention, .. }) = found.rows.get(row) {
        return index.mentions.get(*mention)?.places.first().copied();
    }
    start_of(index, &found.need(row)?.on)
}

/// Where something begins.
pub fn start_of(index: &Index, on: &On) -> Option<Place> {
    match on {
        On::Result(thing) | On::Other(thing) => index.things.get(*thing).map(|own| own.start),
        On::Paper(entry, _) => index.entries.get(*entry).map(|own| own.start),
    }
}

/// What a row names, for the box.
pub fn topic_of(found: &Found, row: usize) -> Option<Topic> {
    Some(topic(&found.need(row)?.on))
}

pub fn topic(on: &On) -> Topic {
    match on {
        On::Result(thing) | On::Other(thing) => Topic::Thing(*thing),
        On::Paper(entry, _) => Topic::Entry(*entry),
    }
}

/// The list, or the graph. It fills a panel of this width and height.
pub fn view<'a>(
    style: &Style,
    known: &Known<'a>,
    (width, height): (f32, f32),
    graph: Option<graph_view::Options>,
) -> Element<'a, Message> {
    let note = |words: &'static str| -> Element<'a, Message> {
        container(style.note(words))
            .padding([4.0, SIDE + 2.0])
            .into()
    };
    let (index, asked, found) = match known {
        Known::Nothing => {
            return note(
                "Right-click a theorem or a lemma, or a reference to one. Then press T, or \
                 “Needs” in the box, to see which results, formulas and papers its \
                 statement and its proof refer to.",
            );
        }
        Known::NotReady => {
            return note("The paper is still being read. The list comes as soon as that is done.");
        }
        Known::NoText => {
            return note(
                "This paper has no text, so proofs and references cannot be found in it. It may \
                 be a scan.",
            );
        }
        Known::Unknown => {
            return note(
                "The box shows no theorem, lemma or other result of this paper, so there is \
                 nothing that it needs.",
            );
        }
        Known::Found(index, asked, found) => (*index, *asked, *found),
    };
    let head = head(style, index, found, width, graph.is_some());
    if let Some((options, drawn)) = graph.zip(asked.drawn.as_deref()) {
        return column![
            head,
            graph_view::in_panel(style, index, found, drawn, width, options)
        ]
        .into();
    }
    let narrow = width < style.letters(260.0);
    if found.rows == [Row::Add] {
        let words = if proofs_of(index, found).is_empty() {
            "Its statement refers to nothing in this paper and to no other one."
        } else {
            "Neither its statement nor its proof refers to anything."
        };
        let add = style.list_row(
            add_row(&style.without_keys()),
            style.has_keyboard() && asked.cursor == Some(0),
        );
        let add = container(add).padding([4.0, SIDE - 6.0]);
        return column![head, note(words), add].into();
    }
    // The keyboard may be in the large graph, or in a menu.
    let cursor = asked.cursor.filter(|_| style.has_keyboard());
    let style = &style.without_keys();
    let height = (height - head_height(style, index, found)).max(1.0);
    let tops = tops(style, index, &found.rows, width);
    let shown = in_view(&tops, asked.offset, height);
    let (above, below) = (tops[shown.start], tops[found.rows.len()] - tops[shown.end]);
    let rows = shown.map(|at| {
        let high = tops[at + 1] - tops[at];
        let on = cursor == Some(at);
        let inset = found.rows[at].inset(width);
        let content = match found.rows[at] {
            Row::Need {
                state, doubtful, ..
            } => match found.need(at) {
                Some(need) => {
                    // Without the buttons at both sides.
                    let buttons = if narrow { 2.0 } else { 3.0 } * style.small_side();
                    let room = width - 2.0 * SIDE - inset - buttons - 16.0;
                    let row = (at, state, doubtful);
                    need_row(style, index, found, need, row, (room, narrow))
                }
                None => space().into(),
            },
            Row::Sentence { mention, .. } => {
                let own = index.mentions.get(mention);
                let own = own.map(|own| found.rows[at].excerpt(style, own, width));
                sentence_row(style, own, at, high)
            }
            Row::Doubtful { count, shown, .. } => doubtful_row(style, count, shown, at, high),
            Row::Add => add_row(style),
        };
        container(style.list_row(content, on))
            .height(high)
            .width(Fill)
            .align_y(Center)
            .clip(true)
            .padding(Padding {
                left: SIDE - 6.0 + inset,
                right: SIDE,
                ..Padding::ZERO
            })
            .into()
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
    column![head, list].into()
}

/// The name of the result at the top, with its title.
pub fn name_of_top(index: &Index, found: &Found) -> String {
    let name = usages::name(index, &Aim::Thing(found.top));
    match index.things.get(found.top).map(|own| own.title.as_str()) {
        None | Some("") => name,
        Some(title) => format!("{name} ({title})"),
    }
}

/// As much of that as there is room for, rather with a short word than without the number.
pub fn short_name_of_top(style: &Style, index: &Index, found: &Found, room: f32) -> String {
    let whole = name_of_top(index, found);
    let name = usages::name(index, &Aim::Thing(found.top));
    let short = fitting(name.clone(), 0);
    let number = index.things.get(found.top).map(|own| own.label.clone());
    let number = number.filter(|number| !number.is_empty());
    let all = [Some(whole.clone()), Some(name), Some(short), number];
    let fits = |name: &String| graph_view::shortened(style, name, room) == *name;
    // A long title may lose its end.
    let cut = graph_view::shortened(style, &whole, room);
    let has_title = |name: &str| cut.len() > name.len() + 6 && cut.starts_with(name);
    match all {
        [Some(whole), ..] if fits(&whole) => whole,
        [_, Some(name), ..] if has_title(&name) => cut,
        all => all.into_iter().flatten().find(fits).unwrap_or(cut),
    }
}

/// The result, the way back, the choice between list and graph, and its proof.
fn head<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    width: f32,
    graph: bool,
) -> Element<'a, Message> {
    let narrow = width < style.letters(260.0);
    let act = |action| Message::InNeeds(action);
    let side = style.small_side();
    let back = found.can_go_back().then(|| {
        style.small_button(
            Icon::Back,
            "Back (Backspace)",
            Some(act(InNeeds::Back)),
            false,
        )
    });
    let line = |content: Element<'a, Message>, action, height: Length| {
        let line = button(content)
            .on_press(action)
            .padding([0, 6])
            .height(height)
            .clip(true)
            .style(style.plain(false));
        style.reached(line, true)
    };
    let used = graph_view::choice_width(style, width)
        + style.small_side()
        + if back.is_some() { side } else { 0.0 };
    let room = width - used - 2.0 * SIDE - 14.0;
    let name = style
        .strong(short_name_of_top(style, index, found, room))
        .wrapping(text::Wrapping::None);
    let name = container(name).center_y(Fill);
    let name = line(name.into(), act(InNeeds::GoToTop), Fill);
    let title = row![]
        .push(back)
        .push(container(name).width(Fill).clip(true))
        .push(graph_view::choice(style, graph, width))
        .push(more(style, Of::Result));
    let title = title.spacing(2).align_y(Center).height(style.head());
    let proofs = proofs_of(index, found);
    let mut all = column![title];
    for number in &proofs {
        let page = index.proofs[*number].start.page + 1;
        // The tag says as much as the word.
        let word = if narrow { "" } else { "Proof: " };
        let words = style.text(format!("{word}p. {page}"));
        let words = words
            .size(style.letters(13.0))
            .color(style.colours.accent)
            .wrapping(text::Wrapping::None);
        // Where a proof is, no document says.
        let said_by = if index.by_hand.proofs.contains(number) {
            style.corrected()
        } else {
            style.tag("Inferred")
        };
        let words = row![words, said_by].spacing(8).align_y(Center);
        let go = line(
            container(words).center_y(Fill).into(),
            act(InNeeds::Proof(*number)),
            style.height(LINE).into(),
        );
        let line = row![container(go).width(Fill)];
        let line = line.push(more(style, Of::Proof(*number)));
        all = all.push(line.align_y(Center));
    }
    if proofs.is_empty() {
        // The rows say that the statement refers to them.
        let words = container(style.note("No proof was found.")).padding([0, 6]);
        all = all.push(words.center_y(style.height(LINE)).clip(true));
        let act = Message::InMenu(InMenu::Choose(Act::ProofIs));
        let word = word(style, Act::ProofIs.label(), act).height(style.height(LINE));
        all = all.push(style.reached(word, true));
    }
    container(all)
        .padding(Padding {
            left: SIDE - 4.0,
            right: SIDE,
            bottom: 6.0,
            top: 0.0,
        })
        .height(head_height(style, index, found))
        .width(Fill)
        .clip(true)
        .into()
}

fn need_row<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    need: &Need,
    (at, state, doubtful): (usize, State, bool),
    (room, narrow): (f32, bool),
) -> Element<'a, Message> {
    let act = |action| Message::InNeeds(action);
    let side = style.small_side();
    let opens: Element<'a, Message> = match state {
        State::Closed | State::Open => {
            let (icon, hint) = if state == State::Open {
                (Icon::Down, "Fold it (Left)")
            } else {
                (Icon::Right, "Open it (Right)")
            };
            style.small_button(icon, hint, Some(act(InNeeds::Toggle(at))), false)
        }
        State::Empty | State::Above(_) => space().width(side).into(),
    };
    let said_by = said_by(index, need).filter(|_| !need.stated);
    let word = match (doubtful, said_by) {
        (true, _) => Some("Doubtful"),
        (false, Some(Source::Inferred)) => Some("Inferred"),
        (false, Some(Source::ByHand)) => Some(CORRECTED),
        (false, _) => None,
    };
    let mut remarks = remarks(index, found, need, state);
    let mut tag = None;
    let mut beside = 0.0;
    if let Some(word) = word {
        if narrow {
            // It has no room beside the name.
            remarks = format!("{word} · {remarks}");
        } else {
            beside = style.tag_width(word) + 8.0;
            tag = Some(match word {
                CORRECTED => style.corrected(),
                word => style.tag(word),
            });
        }
    }
    let own = name(index, &need.on);
    let own = if style.width_of(&own, 14.0) <= room - beside {
        own
    } else {
        // The number is what matters.
        fitting(own, 0)
    };
    let colour = if matches!(state, State::Above(_)) {
        style.colours.soft
    } else {
        style.colours.ink
    };
    let own = style.whole(style.name(own).color(colour).leaving(beside));
    let name = row![own].push(tag).spacing(8).align_y(Center);
    let remarks = style.small_name(remarks).size(style.letters(12.0));
    let words = column![name, style.whole(remarks)].spacing(1);
    let go = button(container(words).center_y(Fill).clip(true))
        .on_press(act(InNeeds::Go(at)))
        .padding([0, 6])
        .width(Fill)
        .height(Fill)
        .clip(true)
        .style(style.plain(false));
    // Only a result needs something.
    let is_result = matches!(need.on, On::Result(result) if result != found.top);
    let top = is_result.then(|| {
        let top = Some(act(InNeeds::Top(at)));
        style.small_button(Icon::Needs, "What it needs (T)", top, false)
    });
    let more = more(style, Of::Row(at));
    let buttons: Element<'a, Message> = if narrow {
        column![].push(top).push(more).into()
    } else {
        row![].push(top).push(more).spacing(2).into()
    };
    let row = row![opens, go, buttons];
    let row = row.spacing(2).align_y(Center);
    mouse_area(row)
        .on_right_press(act(InNeeds::Show(at)))
        .into()
}

/// The button that opens the menu of something.
pub fn more<'a>(style: &Style, of: Of) -> Element<'a, Message> {
    let open = Message::InMenu(InMenu::Open(of));
    style.small_button(Icon::More, "Put something right (C)", Some(open), false)
}

/// Something to do, in the colour of a link.
fn word<'a>(style: &Style, label: &'static str, message: Message) -> button::Button<'a, Message> {
    let label = style.text(label).size(style.letters(13.0));
    let label = label.color(style.colours.accent);
    button(container(label.wrapping(text::Wrapping::None)).center_y(Fill))
        .on_press(message)
        .padding([0, 6])
        .clip(true)
        .style(style.plain(false))
}

fn add_row<'a>(style: &Style) -> Element<'a, Message> {
    let add = Message::InMenu(InMenu::Choose(Act::Add));
    word(style, "Add…", add)
        .height(style.row() - 4.0)
        .padding([0, 10])
        .style(style.plain(false))
        .into()
}

/// "3 more are doubtful", with the way to see them.
fn doubtful_row<'a>(
    style: &Style,
    count: usize,
    shown: bool,
    at: usize,
    height: f32,
) -> Element<'a, Message> {
    let verb = if count == 1 { "is" } else { "are" };
    let words = style
        .note(format!("{count} more {verb} doubtful"))
        .wrapping(text::Wrapping::None);
    let act = style.note(if shown { "Hide" } else { "Show" });
    let content = row![container(words).width(Fill).clip(true), act]
        .spacing(8)
        .align_y(Center);
    button(container(content).center_y(Fill))
        .on_press(Message::InNeeds(InNeeds::Toggle(at)))
        .padding([0, 10])
        .width(Fill)
        .height(height - 2.0)
        .clip(true)
        .style(style.plain(false))
        .into()
}

fn sentence_row<'a>(
    style: &Style,
    words: Option<Excerpt>,
    at: usize,
    height: f32,
) -> Element<'a, Message> {
    let Some(words) = words else {
        return space().into();
    };
    let go = button(container(words.view(style)).center_y(Fill))
        .on_press(Message::InNeeds(InNeeds::Go(at)))
        .padding(Padding {
            left: BEFORE,
            right: AFTER,
            ..Padding::ZERO
        })
        .width(Fill)
        .height(height - 4.0)
        .clip(true)
        .style(style.plain(false));
    row![go, more(style, Of::Row(at))].align_y(Center).into()
}

#[cfg(test)]
pub mod tests;
