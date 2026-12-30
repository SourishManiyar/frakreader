//! What a result depends on, as a graph: what stands in its boxes, which part of it is seen, what is
//! under the cursor, and the strokes that its arrows are made of. Plain code that knows nothing of
//! windows; `graph_view.rs` draws it.
//!
//! Lengths are in points of the graph, which are logical pixels at a zoom of 1.

use std::collections::HashMap;

use frakreader_analysis::depends::Need;
use frakreader_analysis::graph::{Graph, Hidden, Shown};
use frakreader_analysis::layers::{Before, Layers, Spot, Way, place};
use frakreader_model::{Index, Source};
use iced::{Color, Point, Rectangle, Size, Vector};

use crate::needs::{self, Found, On, Row, State};
use crate::strokes::Stroke;

/// The sizes of the texts in a box, how high a line is as a part of that, and what is left free
/// around them. The sizes go with the text of the window.
pub const NAME: f32 = 14.0;
pub const SMALL: f32 = 12.0;
pub const LINE: f32 = 1.35;
pub const BESIDE: f32 = 11.0;
const ABOVE: f32 = 6.0;
/// The widest text in a box, and the narrowest box, for text of the usual size.
const LONGEST: f32 = 180.0;
const NARROWEST: f32 = 58.0;
/// The smallest names that are read without effort, in logical pixels.
const READABLE: f32 = 9.8;
/// How far the graph can be zoomed.
const ZOOMS: (f32, f32) = (0.12, 4.0);
/// What is left free around the graph in the window, and around a box that is brought into view.
const MARGIN: f32 = 14.0;
/// So much of the graph always stays in view.
const STAYS: f32 = 48.0;
/// How far from an arrow the cursor may be to be on it, in logical pixels.
pub const REACH: f32 = 7.0;
/// The head of an arrow, and how thick the arrow is, at a zoom of 1.
const HEAD: f32 = 7.5;
const THICK: f32 = 1.4;
/// How long the parts of a broken arrow are, and what is between them.
const DASH: (f32, f32) = (5.0, 4.5);

/// How wide a text of this size is. The names are in the stronger font.
pub type Measure<'a> = &'a dyn Fn(&str, f32, bool) -> f32;

/// What stands in a box.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    /// Its title, or whose proof a formula is in. Empty if there is nothing to say.
    pub title: String,
    /// What is not drawn: "+ 3 papers".
    pub hidden: Vec<String>,
}

/// Shortens a text to this width: at a space if that does not lose much, and never inside of a
/// letter.
pub fn cut(text: &str, longest: f32, width: &dyn Fn(&str) -> f32) -> String {
    shorten(text, longest, width, true)
}

/// The same with as many letters as there is room for, but for one or two at the end.
pub fn cut_late(text: &str, longest: f32, width: &dyn Fn(&str) -> f32) -> String {
    shorten(text, longest, width, false)
}

fn shorten(text: &str, longest: f32, width: &dyn Fn(&str) -> f32, at_words: bool) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if width(&text) <= longest {
        return text;
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let short = |end: usize| {
        let kept = text[..end].trim_end_matches(|c: char| c.is_whitespace() || ",.;:(".contains(c));
        format!("{kept}…")
    };
    let fits = ends.partition_point(|end| width(&short(*end)) <= longest);
    let end = ends[fits.saturating_sub(1)];
    let space = text[..end].rfind(' ').filter(|space| {
        let lost = end - space;
        at_words && *space * 3 > end * 2 || lost <= 3
    });
    short(space.unwrap_or(end))
}

/// "3 papers", with a word for one and one for more.
fn count(number: usize, one: &str, more: &str) -> Option<String> {
    match number {
        0 => None,
        1 => Some(format!("1 {one}")),
        number => Some(format!("{number} {more}")),
    }
}

/// What a box does not show, in words.
pub fn hidden_words(hidden: Hidden) -> Vec<String> {
    [
        count(hidden.papers, "paper", "papers"),
        count(hidden.formulas, "formula", "formulas"),
        count(hidden.doubtful, "doubtful", "doubtful"),
    ]
    .into_iter()
    .flatten()
    .collect()
}

impl Label {
    fn new(index: &Index, on: &On, need: Option<&Need>, hidden: Hidden, own: &Words<'_>) -> Self {
        let longest = own.scale * LONGEST;
        let small = |text: &str| (own.measure)(text, own.scale * SMALL, false);
        let title = match (on, need.and_then(|need| need.proof_of)) {
            (On::Other(_), Some(of)) => {
                format!("in the proof of {}", needs::name(index, &On::Result(of)))
            }
            _ => needs::title(index, on),
        };
        let name = |text: &str| (own.measure)(text, own.scale * NAME, true);
        // In as few lines as they fit into.
        let mut lines: Vec<String> = Vec::new();
        for words in hidden_words(hidden) {
            match lines.last_mut() {
                Some(line) if small(&format!("{line} · {words}")) <= longest => {
                    *line = format!("{line} · {words}");
                }
                Some(_) => lines.push(words),
                None => lines.push(format!("+ {words}")),
            }
        }
        Self {
            name: cut(&needs::name(index, on), longest, &name),
            title: cut(&title, longest, &small),
            hidden: lines,
        }
    }

    /// The lines of small text below the name.
    pub fn small(&self) -> impl Iterator<Item = &str> {
        let title = Some(self.title.as_str()).filter(|title| !title.is_empty());
        title
            .into_iter()
            .chain(self.hidden.iter().map(String::as_str))
    }

    fn size(&self, own: &Words<'_>) -> (f32, f32) {
        let name = (own.measure)(&self.name, own.scale * NAME, true);
        let small = self
            .small()
            .map(|line| (own.measure)(line, own.scale * SMALL, false));
        let width = small.fold(name, f32::max) + 2.0 * own.scale * BESIDE;
        let lines = NAME + self.small().count() as f32 * SMALL;
        let height = own.scale * (lines * LINE + 2.0 * ABOVE);
        // On whole pixels, so that nothing depends on the last digits of a width.
        (width.max(own.scale * NARROWEST).ceil(), height.ceil())
    }
}

/// What texts are measured with.
pub struct Words<'a> {
    pub measure: Measure<'a>,
    /// How large text is, as a part of the usual size.
    pub scale: f32,
}

/// The part of the graph that is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    /// What is in the upper left corner of the view.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Sight {
    pub fn to_view(self, spot: Spot) -> Point {
        Point::new((spot.x - self.x) * self.zoom, (spot.y - self.y) * self.zoom)
    }

    pub fn to_graph(self, at: Point) -> Spot {
        Spot {
            x: self.x + at.x / self.zoom,
            y: self.y + at.y / self.zoom,
        }
    }

    /// An area of the graph seen as large as possible, but not larger than this.
    fn of(corner: Spot, size: (f32, f32), view: Size, most: f32) -> Self {
        let room = |length: f32| (length - 2.0 * MARGIN).max(1.0);
        let zoom = (room(view.width) / size.0.max(1.0)).min(room(view.height) / size.1.max(1.0));
        let zoom = zoom.min(most).clamp(ZOOMS.0, ZOOMS.1);
        // In the middle from left to right, but near the upper edge, where one begins to read.
        let free = view.height - size.1 * zoom;
        Self {
            x: corner.x - (view.width / zoom - size.0) / 2.0,
            y: corner.y - (free / 2.0).clamp(0.0, 3.0 * MARGIN) / zoom,
            zoom,
        }
    }
}

/// What the cursor can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Box(usize),
    Arrow(usize),
}

/// Who says that something is needed. Each has a mark of its own at the arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// A link of the document, or the place where it stands.
    Paper,
    Inferred,
    Corrected,
    /// The user alone.
    Added,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signs {
    /// Only the statement refers to it.
    pub broken: bool,
    pub said: Said,
}

impl Signs {
    pub fn new(index: &Index, need: &Need) -> Self {
        let added = needs::is_added(need);
        let said = match needs::said_by(index, need) {
            _ if added => Said::Added,
            Some(Source::ByHand) => Said::Corrected,
            Some(Source::Inferred) if !need.stated => Said::Inferred,
            _ => Said::Paper,
        };
        Self {
            broken: !need.in_proof && !added,
            said,
        }
    }
}

/// Everything that a picture was made from but the index. If one of these changes, it is made anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Made {
    pub top: usize,
    pub shown: Shown,
    /// Counts the times that an index was put to use.
    pub index: u64,
    /// The size and the font of the texts.
    pub scale: f32,
    pub font: iced::Font,
}

/// What stands out in the graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub boxes: Vec<bool>,
    pub arrows: Vec<bool>,
    /// Not if only the keyboard is there, or most of the graph would always be pale.
    pub rest_steps_back: bool,
}

/// The graph as it is shown.
#[derive(Clone, Debug)]
pub struct Drawn {
    made: Made,
    pub graph: Graph,
    pairs: Vec<(usize, usize)>,
    pub labels: Vec<Label>,
    pub sizes: Vec<(f32, f32)>,
    pub layers: Layers,
    pub signs: Vec<Signs>,
    pub sight: Sight,
    /// The space for it, in logical pixels, and where that is in the window. Nothing is seen until the
    /// window has said so.
    pub view: Size,
    pub corner: Point,
    /// The user has moved it or zoomed, so it does not follow the size of the window any more.
    moved: bool,
    /// What the cursor is on.
    pub hovered: Option<Hit>,
    /// The box that was gone to last, or that the keyboard is at.
    pub chosen: Option<usize>,
    /// The arrow whose sentences are shown, and whether they stand above it.
    pub open: Option<usize>,
    pub card_above: bool,
}

impl Drawn {
    /// `old` is the picture before, if there was one.
    pub fn new(
        index: &Index,
        found: &Found,
        made: Made,
        measure: Measure<'_>,
        old: Option<&Self>,
    ) -> Self {
        let graph = Graph::new(found.depends(), index, made.top, made.shown);
        let own = Words {
            measure,
            scale: made.scale,
        };
        let mut need_of: Vec<Option<&Need>> = vec![None; graph.boxes.len()];
        for (number, arrow) in graph.arrows.iter().enumerate() {
            need_of[arrow.to] = need_of[arrow.to].or(graph.need(number));
        }
        let labels: Vec<Label> = graph
            .boxes
            .iter()
            .enumerate()
            .map(|(at, on)| {
                let hidden = graph.hidden.get(at).copied().unwrap_or_default();
                Label::new(index, on, need_of[at], hidden, &own)
            })
            .collect();
        let sizes: Vec<(f32, f32)> = labels.iter().map(|label| label.size(&own)).collect();
        let (view, corner) = old.map_or((Size::ZERO, Point::ORIGIN), |old| (old.view, old.corner));
        let old = old.filter(|old| old.made.top == made.top);
        let pairs = graph.pairs();
        // After a correction what is still there keeps its place.
        let is_corrected = old.is_some_and(|old| old.made.index != made.index);
        let before = match old.filter(|_| is_corrected) {
            Some(old) => {
                let known = old.numbers();
                let boxes = graph.boxes.iter().map(|on| known.get(on).copied());
                let boxes: Vec<Option<usize>> = boxes.collect();
                let way = |(from, to): &(usize, usize)| {
                    let pair = (boxes[*from]?, boxes[*to]?);
                    let arrow = old.pairs.iter().position(|own| *own == pair)?;
                    Some(old.layers.ways[arrow].clone())
                };
                Before {
                    arrows: pairs
                        .iter()
                        .map(|pair| way(pair).unwrap_or_default())
                        .collect(),
                    boxes: boxes
                        .iter()
                        .map(|at| at.map(|at| old.layers.places[at]))
                        .collect(),
                }
            }
            None => Before::default(),
        };
        let layers = place(&sizes, &pairs, &before);
        let signs = (0..graph.arrows.len())
            .filter_map(|arrow| Some(Signs::new(index, graph.need(arrow)?)))
            .collect();
        let mut new = Self {
            made,
            graph,
            pairs,
            labels,
            sizes,
            layers,
            signs,
            sight: Sight {
                x: 0.0,
                y: 0.0,
                zoom: 1.0,
            },
            view,
            corner,
            moved: false,
            hovered: None,
            chosen: None,
            open: None,
            card_above: false,
        };
        new.sight = new.first_sight();
        if let Some(old) = old {
            new.follow(old, is_corrected);
        }
        new
    }

    pub fn made(&self) -> &Made {
        &self.made
    }

    fn numbers(&self) -> HashMap<&On, usize> {
        let boxes = self.graph.boxes.iter().enumerate();
        boxes.map(|(at, on)| (on, at)).collect()
    }

    /// Everything in view, if it can be read then. Else the top with what it needs at once, or as much
    /// of that as can be read.
    fn first_sight(&self) -> Sight {
        let least = (READABLE / (self.made.scale * NAME)).min(1.0);
        let all = self.whole();
        if all.zoom >= least || self.graph.boxes.is_empty() {
            return all;
        }
        let near = self.pairs.iter().filter(|(from, _)| *from == 0);
        let near = near.map(|(_, to)| *to).chain([0]);
        let (mut left, mut top) = (f32::INFINITY, f32::INFINITY);
        let (mut right, mut bottom) = (0.0_f32, 0.0_f32);
        for at in near {
            let (corner, (width, height)) = (self.layers.boxes[at], self.sizes[at]);
            (left, top) = (left.min(corner.x), top.min(corner.y));
            right = right.max(corner.x + width);
            bottom = bottom.max(corner.y + height);
        }
        let near = Sight::of(
            Spot { x: left, y: top },
            (right - left, bottom - top),
            self.view,
            1.0,
        );
        if near.zoom >= least {
            return near;
        }
        // The top in the middle, but no empty space beside the graph.
        let seen = (self.view.width / least, MARGIN / least);
        let middle = self.layers.boxes[0].x + self.sizes[0].0 / 2.0;
        let last = (self.layers.width + seen.1 - seen.0).max(-seen.1);
        Sight {
            x: (middle - seen.0 / 2.0).clamp(-seen.1, last),
            y: self.layers.boxes[0].y - seen.1,
            zoom: least,
        }
    }

    fn whole(&self) -> Sight {
        let size = (self.layers.width, self.layers.height);
        Sight::of(Spot::default(), size, self.view, 1.0)
    }

    /// Keeps what was in view and what was chosen, as far as it is still there.
    fn follow(&mut self, old: &Self, is_corrected: bool) {
        let known = self.numbers();
        let new = |at: usize| known.get(&old.graph.boxes[at]).copied();
        let chosen = old.chosen.and_then(new);
        let open = old.open.and_then(|arrow| {
            let (from, to) = old.pairs.get(arrow)?;
            let pair = (new(*from)?, new(*to)?);
            self.pairs.iter().position(|own| *own == pair)
        });
        let middle = Point::new(old.view.width / 2.0, old.view.height / 2.0);
        let middle = old.sight.to_graph(middle);
        let away = |at: usize| {
            let (corner, size) = (old.layers.boxes[at], old.sizes[at]);
            let (x, y) = (corner.x + size.0 / 2.0, corner.y + size.1 / 2.0);
            (x - middle.x).hypot(y - middle.y)
        };
        let is_there = |at: &usize| new(*at).is_some();
        let nearest = (0..old.graph.boxes.len())
            .filter(is_there)
            .min_by(|a, b| away(*a).total_cmp(&away(*b)));
        // What the user is at does not move.
        let hovered = match old.hovered {
            Some(Hit::Box(at)) => Some(at),
            Some(Hit::Arrow(arrow)) => old.pairs.get(arrow).map(|pair| pair.0),
            None => None,
        };
        let opened = old.open.and_then(|arrow| Some(old.pairs.get(arrow)?.0));
        let anchor = [opened, hovered, old.chosen]
            .into_iter()
            .flatten()
            .find(is_there)
            .or(nearest);
        let anchor = anchor.and_then(|at| Some((at, new(at)?)));
        (self.chosen, self.open) = (chosen, open);
        self.card_above = old.card_above;
        if !old.moved && !is_corrected {
            return;
        }
        let Some((before, now)) = anchor else { return };
        let was_whole = old.is_whole();
        let (a, b) = (old.layers.boxes[before], self.layers.boxes[now]);
        self.moved = old.moved;
        self.sight = Sight {
            x: old.sight.x + b.x - a.x,
            y: old.sight.y + b.y - a.y,
            zoom: old.sight.zoom,
        };
        if was_whole && !old.moved && !self.is_whole() {
            self.sight = self.first_sight();
        }
    }

    /// Whether all of it is in view.
    fn is_whole(&self) -> bool {
        let from = self.sight.to_view(Spot::default());
        let to = self.sight.to_view(Spot {
            x: self.layers.width,
            y: self.layers.height,
        });
        from.x > -1.0
            && from.y > -1.0
            && to.x < self.view.width + 1.0
            && to.y < self.view.height + 1.0
    }

    /// The space for it has another size.
    pub fn resize(&mut self, view: Size) {
        if view == self.view {
            return;
        }
        self.view = view;
        if self.moved {
            self.keep_in_view();
        } else {
            self.sight = self.first_sight();
        }
    }

    /// Shows all of it.
    pub fn show_all(&mut self) {
        self.sight = self.whole();
        // It follows the window again, unless it is too small to be read.
        self.moved = self.sight != self.first_sight();
    }

    /// Some of it is always in view.
    fn keep_in_view(&mut self) {
        let sight = &mut self.sight;
        let keep = |from: f32, length: f32, room: f32| {
            let stays = STAYS.min(room / 2.0) / sight.zoom;
            let stays = stays.min(length);
            from.clamp(stays - room / sight.zoom, length - stays)
        };
        let x = keep(sight.x, self.layers.width, self.view.width);
        let y = keep(sight.y, self.layers.height, self.view.height);
        (sight.x, sight.y) = (x, y);
    }

    /// Moves it by so many logical pixels.
    pub fn move_by(&mut self, by: Vector) {
        self.sight.x -= by.x / self.sight.zoom;
        self.sight.y -= by.y / self.sight.zoom;
        self.moved = true;
        self.keep_in_view();
    }

    /// Zooms about a point of the view.
    pub fn zoom_by(&mut self, factor: f32, at: Point) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let fixed = self.sight.to_graph(at);
        let zoom = (self.sight.zoom * factor).clamp(ZOOMS.0, ZOOMS.1);
        self.sight = Sight {
            x: fixed.x - at.x / zoom,
            y: fixed.y - at.y / zoom,
            zoom,
        };
        self.moved = true;
        self.keep_in_view();
    }

    /// Where a box is in the view.
    pub fn bounds(&self, at: usize) -> Option<Rectangle> {
        let (corner, size) = (self.layers.boxes.get(at)?, self.sizes.get(at)?);
        let zoom = self.sight.zoom;
        Some(Rectangle::new(
            self.sight.to_view(*corner),
            Size::new(size.0 * zoom, size.1 * zoom),
        ))
    }

    /// Moves it as little as needed to see a box whole.
    pub fn bring(&mut self, at: usize) {
        let Some(bounds) = self.bounds(at) else {
            return;
        };
        let by = |from: f32, length: f32, room: f32| {
            let margin = MARGIN.min((room - length).max(0.0) / 2.0);
            if from < margin {
                margin - from
            } else if from + length > room - margin {
                (room - margin - from - length).max(margin - from)
            } else {
                0.0
            }
        };
        let by = Vector::new(
            by(bounds.x, bounds.width, self.view.width),
            by(bounds.y, bounds.height, self.view.height),
        );
        if by != Vector::ZERO {
            self.move_by(by);
        }
    }

    /// What is at a point of the view.
    pub fn hit(&self, at: Point) -> Option<Hit> {
        let spot = self.sight.to_graph(at);
        let arrow = || self.layers.arrow_at(spot, REACH / self.sight.zoom);
        let own = self.layers.box_at(&self.sizes, spot).map(Hit::Box);
        own.or_else(|| arrow().map(Hit::Arrow))
    }

    /// The box that a key leads to.
    pub fn step(&self, way: Way) -> usize {
        let Some(from) = self.chosen else { return 0 };
        let next = self.layers.next(&self.sizes, &self.pairs, from, way);
        next.unwrap_or(from)
    }

    /// Shows the sentences of an arrow, where they cover less of it.
    pub fn open_arrow(&mut self, arrow: usize) {
        let line = self.layers.lines.get(arrow).map_or(&[][..], Vec::as_slice);
        let heights = line.iter().map(|spot| self.sight.to_view(*spot).y);
        let seen: Vec<f32> = heights.map(|y| y.clamp(0.0, self.view.height)).collect();
        let sum: f32 = seen.iter().sum();
        self.card_above = sum / seen.len().max(1) as f32 > self.view.height / 2.0;
        self.open = Some(arrow);
    }

    pub fn on(&self, at: usize) -> Option<&On> {
        self.graph.boxes.get(at)
    }

    pub fn number(&self, on: &On) -> Option<usize> {
        self.graph.boxes.iter().position(|own| own == on)
    }

    /// The result that a box stands for.
    pub fn result(&self, at: usize) -> Option<usize> {
        match self.on(at)? {
            On::Result(result) => Some(*result),
            _ => None,
        }
    }

    /// An arrow as the row that it is in the list.
    pub fn row(&self, arrow: usize) -> Option<Row> {
        let own = self.graph.arrows.get(arrow)?;
        Some(Row::Need {
            of: self.result(own.from)?,
            at: own.need,
            depth: 0,
            state: State::Empty,
            doubtful: false,
        })
    }

    /// The only arrow to a box. With several it is not clear which one is meant.
    pub fn only_arrow_to(&self, at: usize) -> Option<usize> {
        let mut to = (0..self.pairs.len()).filter(|arrow| self.pairs[*arrow].1 == at);
        to.next().filter(|_| to.next().is_none())
    }

    pub fn ends(&self, arrow: usize) -> Option<(usize, usize)> {
        self.pairs.get(arrow).copied()
    }

    /// What stands out: a box with its arrows and what is at their ends, or an arrow with both. Nothing
    /// if all of it is the same. `keyboard` says that the chosen box counts if the cursor is on nothing.
    pub fn standing_out(&self, keyboard: bool) -> Option<Standing> {
        let chosen = self.chosen.filter(|_| keyboard).map(Hit::Box);
        let on = self.hovered.or(self.open.map(Hit::Arrow)).or(chosen)?;
        let mut boxes = vec![false; self.graph.boxes.len()];
        let mut arrows = vec![false; self.pairs.len()];
        for (number, (from, to)) in self.pairs.iter().enumerate() {
            let is_part = match on {
                Hit::Box(at) => *from == at || *to == at,
                Hit::Arrow(arrow) => arrow == number,
            };
            if is_part {
                (arrows[number], boxes[*from], boxes[*to]) = (true, true, true);
            }
        }
        if let Hit::Box(at) = on
            && let Some(own) = boxes.get_mut(at)
        {
            *own = true;
        }
        Some(Standing {
            boxes,
            arrows,
            rest_steps_back: self.hovered.is_some() || self.open.is_some(),
        })
    }

    /// The strokes of all arrows in view, those that stand out last. `colours` are those of an arrow, of
    /// one that stands out, and of one that steps back.
    pub fn strokes(&self, keyboard: bool, colours: [Color; 3]) -> Vec<Stroke> {
        let [ink, strong, faint] = colours;
        let out = self.standing_out(keyboard);
        let mut strokes = Vec::new();
        let stands = |arrow: usize| out.as_ref().is_some_and(|out| out.arrows[arrow]);
        let all = 0..self.pairs.len();
        let (front, back): (Vec<usize>, Vec<usize>) = all.partition(|arrow| stands(*arrow));
        for arrow in back.into_iter().chain(front) {
            let line = &self.layers.lines[arrow];
            let points: Vec<Point> = line.iter().map(|spot| self.sight.to_view(*spot)).collect();
            if !crosses_view(&points, self.view) {
                continue;
            }
            let colour = match &out {
                Some(out) if out.arrows[arrow] => strong,
                Some(out) if out.rest_steps_back => faint,
                _ => ink,
            };
            let thick = if stands(arrow) { 1.4 } else { 1.0 };
            draw_arrow(
                &points,
                self.signs[arrow],
                (self.sight.zoom, thick),
                colour,
                &mut strokes,
            );
        }
        strokes
    }
}

/// Whether the area around these points meets the view.
fn crosses_view(points: &[Point], view: Size) -> bool {
    let range = |of: fn(&Point) -> f32| {
        let least = points.iter().map(of).fold(f32::INFINITY, f32::min);
        let most = points.iter().map(of).fold(f32::NEG_INFINITY, f32::max);
        (least - HEAD, most + HEAD)
    };
    let (x, y) = (range(|point| point.x), range(|point| point.y));
    points.len() > 1 && x.0 < view.width && x.1 > 0.0 && y.0 < view.height && y.1 > 0.0
}

/// The point on a line that is so far from its beginning, and the number of the part it is on.
fn along(points: &[Point], mut far: f32) -> (Point, usize) {
    for (number, part) in points.windows(2).enumerate() {
        let length = part[0].distance(part[1]);
        if far <= length && length > 0.0 {
            return (part[0] + (part[1] - part[0]) * (far / length), number);
        }
        far -= length;
    }
    (
        points.last().copied().unwrap_or_default(),
        points.len().saturating_sub(2),
    )
}

/// The part of a line between two distances from its beginning.
fn part_of(points: &[Point], from: f32, to: f32) -> Vec<Point> {
    let ((start, first), (end, last)) = (along(points, from), along(points, to));
    let mut part = vec![start];
    part.extend(points.iter().take(last + 1).skip(first + 1));
    part.push(end);
    part
}

/// An arrow with its signs. `zoom` is how large the graph is seen, and how much thicker than usual
/// this arrow is.
pub fn draw_arrow(
    points: &[Point],
    signs: Signs,
    (zoom, thicker): (f32, f32),
    colour: Color,
    strokes: &mut Vec<Stroke>,
) {
    let length: f32 = points
        .windows(2)
        .map(|part| part[0].distance(part[1]))
        .sum();
    if length <= 0.0 {
        return;
    }
    // Neither vanishes nor becomes a beam.
    let size = zoom.clamp(0.45, 1.8);
    let thick = THICK * size * thicker;
    let head = (HEAD * size * thicker.sqrt()).min(length * 0.7);
    let mut stroke = |from: Point, to: Point, widths: (f32, f32)| {
        strokes.push(Stroke {
            from,
            to,
            widths,
            colour,
        });
    };
    let tip = points[points.len() - 1];
    let (base, _) = along(points, length - head);
    let way = tip - base;
    let way = way * (1.0 / way.x.hypot(way.y).max(1e-3));
    let aside = Vector::new(-way.y, way.x);
    // The body ends where the head is.
    let open = signs.said == Said::Inferred;
    let end = length - if open { thick / 2.0 } else { 0.7 * head };
    let mut from = 0.0;
    while from < end {
        let to = if signs.broken {
            (from + DASH.0 * size).min(end)
        } else {
            end
        };
        for part in part_of(points, from, to).windows(2) {
            stroke(part[0], part[1], (thick, thick));
        }
        from = to + DASH.1 * size + thick;
        if !signs.broken {
            break;
        }
    }
    let sharp = tip - way * (thick / 2.0);
    let sides = [1.0, -1.0].map(|side| base + aside * (side * 0.5 * head));
    for side in sides {
        stroke(sharp, side, (thick, thick));
    }
    if !open {
        // Filled: its third side, and what is inside.
        stroke(sides[0], sides[1], (thick, thick));
        let inner = base + way * (0.3 * head);
        stroke(inner, sharp, (0.62 * head, 0.0));
        let (low, half) = (base + way * (0.15 * head), aside * (0.27 * head));
        stroke(low + half, low - half, (0.3 * head, 0.3 * head));
    }
    match signs.said {
        Said::Corrected => {
            let (at, _) = along(points, (length - 1.75 * head).max(0.0));
            let half = aside * (0.62 * head);
            stroke(at + half, at - half, (1.25 * thick, 1.25 * thick));
        }
        Said::Added => {
            let (at, _) = along(points, (0.55 * head).min(length));
            stroke(at, at, (0.95 * head, 0.95 * head));
        }
        Said::Paper | Said::Inferred => {}
    }
}

#[cfg(test)]
pub mod tests;
