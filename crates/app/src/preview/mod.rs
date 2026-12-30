//! Previews of what a link leads to: the one that shows while the cursor rests on a link,
//! and the box that stays. This is what they contain. When they open is in `rules.rs`, where
//! they go in `place.rs`, what they look like in `cards.rs`, and what the viewer does with
//! them in `viewer/previews.rs`.

pub mod cards;
pub mod excerpt;
pub mod pins;
pub mod place;
pub mod rules;

use std::collections::HashMap;

use frakreader_analysis::{
    Kind, Layout, Needs, Pages, Part, Passage, after, in_column, passage, passage_until,
};
use frakreader_model::{Destination, Place, Point};
use frakreader_render::{Strip, View};
use iced::time::Instant;
use iced::{Point as WindowPoint, Rectangle, Size};

use rules::WholeLink;

/// How much of the space for pages a box may take in height when it opens.
const TALL: f32 = 0.6;
/// The narrowest a card gets, for its title, in logical pixels.
pub const NARROWEST: f32 = 220.0;
/// The smallest height for the content of a box, in logical pixels.
const LEAST: f32 = 40.0;

/// What is known of a document, for finding where a statement ends.
pub struct Known<'a> {
    pub view: &'a View,
    pub layouts: &'a HashMap<usize, Layout>,
    pub stops: &'a HashMap<usize, Vec<Point>>,
}

impl Pages for Known<'_> {
    fn count(&self) -> usize {
        self.view.pages()
    }
    fn layout(&self, page: usize) -> Option<&Layout> {
        self.layouts.get(&page)
    }
    fn stops(&self, page: usize) -> &[Point] {
        self.stops.get(&page).map_or(&[], Vec::as_slice)
    }
}

/// What a target leads to, as far as it is known.
#[derive(Clone, Debug, PartialEq)]
pub struct Excerpt {
    target: Destination,
    /// Where it ends, if the user has said so.
    end: Option<Place>,
    passage: Option<Passage>,
    /// The parts to show, as wide as their columns. In a box more follow.
    pub parts: Vec<Part>,
    /// It can be read beyond its end.
    goes_on: bool,
}

impl Excerpt {
    /// `goes_on` is for a box, in which the paper can be read on.
    pub fn new(link: &WholeLink, goes_on: bool) -> Self {
        Self {
            target: link.target,
            end: link.end,
            passage: None,
            parts: Vec::new(),
            goes_on,
        }
    }

    pub fn passage(&self) -> Option<&Passage> {
        self.passage.as_ref()
    }

    /// Finds what to show, unless that has been done. Returns the page whose text is needed.
    pub fn find(&mut self, known: &Known<'_>) -> Option<usize> {
        if self.passage.is_some() {
            return None;
        }
        let Destination { page, point, .. } = self.target;
        let found = match &self.end {
            Some(end) => passage_until(known, page, point, end),
            None => passage(known, page, point),
        };
        match found {
            Err(Needs(page)) => Some(page),
            Ok(found) => {
                self.parts = found.parts.iter().map(|p| in_column(known, p)).collect();
                self.passage = Some(found);
                None
            }
        }
    }

    /// How many of the parts are what was found, and not what follows it.
    fn found(&self) -> usize {
        self.passage.as_ref().map_or(0, |found| found.parts.len())
    }

    /// The widest part of what was found, in points as the page is seen.
    fn width(&self, view: &View) -> f32 {
        let widths = self.parts.iter().take(self.found()).map(|part| {
            let seen = view.as_seen(part.page, &part.area);
            seen.right - seen.left
        });
        widths.fold(1.0, f32::max)
    }

    /// The parts as they are drawn in a space of so many pixels, at most at the scale
    /// `most`. What follows does not change the size of what was found.
    pub fn strip(&self, view: &View, width: f64, most: f64) -> Strip {
        let scale = Strip::scale_for(self.width(view), width, most);
        self.strip_at(view, scale, self.parts.len())
    }

    fn strip_at(&self, view: &View, scale: f64, parts: usize) -> Strip {
        let mut strip = Strip::new(scale, view.arrangement().turn);
        for (index, part) in self.parts.iter().take(parts).enumerate() {
            if index == self.found() {
                strip.keep_width();
            }
            if let Some(size) = view.known_size(part.page) {
                strip.push(part.page, size, &part.area);
            }
        }
        strip
    }

    /// The size of a card that shows what was found, both for hovering and for a box. It is
    /// at most this wide, and its content at most this high.
    pub fn card(&self, view: &View, frame: &Frame, width: f32, tall: f32, most: f64) -> Size {
        let (room, _) = frame.inside(Size::new(width, 0.0));
        let scale = Strip::scale_for(self.width(view), room, most);
        let strip = self.strip_at(view, scale, self.found());
        let tall = f64::from(tall * frame.density);
        let mut size = frame.around(strip.width(), strip.height().min(tall));
        size.width = size.width.max(NARROWEST.min(width));
        size
    }

    /// The size of every page that is shown is known.
    pub fn has_sizes(&self, view: &View) -> bool {
        self.parts
            .iter()
            .all(|part| view.known_size(part.page).is_some())
    }

    /// Adds what follows in the paper until there is this much of it. Returns the page whose
    /// text is needed.
    pub fn read_on(&mut self, known: &Known<'_>, scale: f64, until: f64) -> Option<usize> {
        if self.passage.is_none() || !self.goes_on {
            return None;
        }
        // Each step adds a column or a page. Columns may be very short.
        for _ in 0..12 {
            let last = *self.parts.last()?;
            let strip = self.strip_at(known.view, scale, self.parts.len());
            if strip.height() >= until {
                return None;
            }
            match after(known, &last) {
                Some(part) => self.parts.push(part),
                None => {
                    let next = last.page + 1;
                    let missing = next < known.count() && known.layout(next).is_none();
                    return missing.then_some(next);
                }
            }
        }
        None
    }

    pub fn target(&self) -> Destination {
        self.target
    }

    /// Whether it shows what this leads to.
    pub fn is_of(&self, link: &WholeLink) -> bool {
        (self.target, self.end) == (link.target, link.end)
    }
}

/// What a card is called. A text of its own if nothing says so. It begins on this page.
pub fn title(found: &Passage, page: usize) -> String {
    let title = found.title.as_deref();
    match (found.kind, title) {
        (Kind::Equation, Some(number)) => format!("Equation {number}"),
        (Kind::Equation, None) => "Equation".into(),
        (Kind::Reference, Some(label)) => format!("Reference {label}"),
        (Kind::Reference, None) => "Reference".into(),
        (Kind::Footnote, _) => "Footnote".into(),
        (Kind::Page, _) => format!("Page {}", page + 1),
        (_, Some(title)) => title.to_owned(),
        (_, None) => String::new(),
    }
}

/// The lengths around the content of a card, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub header: f32,
    pub side: f32,
    pub bottom: f32,
    /// Physical pixels per logical one.
    pub density: f32,
}

impl Frame {
    /// The size of a card with this content, given in physical pixels.
    pub fn around(&self, width: f64, height: f64) -> Size {
        Size::new(
            width as f32 / self.density + 2.0 * self.side,
            height as f32 / self.density + self.header + self.bottom,
        )
    }

    /// The space for the content of a card, in physical pixels.
    pub fn inside(&self, card: Size) -> (f64, f64) {
        let pixels = |length: f32| f64::from((length.max(0.0) * self.density).round());
        (
            pixels(card.width - 2.0 * self.side),
            pixels(card.height - self.header - self.bottom),
        )
    }
}

/// The box that stays open.
#[derive(Debug)]
pub struct Popup {
    /// Where it was opened from.
    pub link: WholeLink,
    pub excerpt: Excerpt,
    /// The scale of the pages when it was opened.
    pub scale: f64,
    /// How far it is scrolled, in physical pixels, and where that is heading.
    pub from: f64,
    pub glide: Option<f64>,
    /// Its upper left corner in the window. Nothing until it is first shown.
    pub at: Option<WindowPoint>,
    /// The user has put it there.
    pub moved: bool,
    /// The most height its content gets, in logical pixels.
    pub tall: f32,
    /// What will be shown instead, once it is ready.
    pub next: Option<Next>,
}

#[derive(Debug)]
pub struct Next {
    pub link: WholeLink,
    pub excerpt: Excerpt,
    pub scale: f64,
    pub since: Instant,
    /// The link is in the box itself, which then stays where it is.
    pub inner: bool,
}

impl Popup {
    pub fn new(link: WholeLink, scale: f64, now: Instant) -> Self {
        let excerpt = Excerpt::new(&link, true);
        Self {
            link,
            excerpt: excerpt.clone(),
            scale,
            from: 0.0,
            glide: None,
            at: None,
            moved: false,
            tall: 0.0,
            next: Some(Next {
                link,
                excerpt,
                scale,
                since: now,
                inner: false,
            }),
        }
    }

    /// Shows another target instead, as soon as it can be shown. `inner` says that the link
    /// to it is in this box.
    pub fn replace(&mut self, link: WholeLink, scale: f64, now: Instant, inner: bool) {
        self.next = Some(Next {
            link,
            excerpt: Excerpt::new(&link, true),
            scale,
            since: now,
            inner,
        });
    }

    /// Whether it shows this link, or is about to.
    pub fn is_for(&self, link: &WholeLink) -> bool {
        let shown = self.next.as_ref().map_or(self.link, |next| next.link);
        shown.is_same(link)
    }

    /// The parts of it that are to be drawn, for a card of at most this width.
    pub fn strip(&self, view: &View, frame: &Frame, width: f32) -> Strip {
        let (room, _) = frame.inside(Size::new(width, 0.0));
        self.excerpt.strip(view, room, self.scale)
    }

    /// Its size, for a card of at most this width.
    pub fn size(&self, view: &View, frame: &Frame, width: f32) -> Size {
        self.excerpt.card(view, frame, width, self.tall, self.scale)
    }

    /// The most height for the content of a card in this room.
    pub fn tallest(room: Rectangle, frame: &Frame) -> f32 {
        (room.height * TALL - frame.header - frame.bottom).max(LEAST)
    }

    /// The same for a box that is to stay at this height. It gets less there, but not so
    /// little that it could not be read, and then it has to move.
    pub fn tallest_at(room: Rectangle, frame: &Frame, y: f32) -> f32 {
        let tallest = Self::tallest(room, frame);
        let space = place::below(room, y) - frame.header - frame.bottom;
        space.clamp(tallest / 2.0, tallest)
    }

    /// Scrolls by a distance in physical pixels. It cannot go further than there is
    /// something, which may become more. `window` is the height of the content that is seen.
    pub fn scroll(&mut self, by: f64, smooth: bool, height: f64, window: f64) {
        let end = (height - window).max(0.0);
        if smooth {
            self.glide = Some((self.glide.unwrap_or(self.from) + by).clamp(0.0, end));
        } else {
            self.glide = None;
            self.from = (self.from + by).clamp(0.0, end);
        }
    }
}
