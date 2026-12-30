//! What the viewer does with previews: it finds what a link leads to, asks for the text and
//! the tiles that this needs, and decides with [`crate::preview::rules`] when to show it.
//!
//! Nothing here waits for an answer to one question. Text, links and tiles are kept by
//! document and page, and each time something changes it is looked at again what there is.
//! So an answer that comes late can only be of use, and is never shown in the wrong place.

use std::sync::Arc;
use std::time::Duration;

use frakreader_model::Target;
use frakreader_render::{Place, Slice, Strip, Tile, View};
use iced::time::Instant;
use iced::{Element, Fill, Point, Rectangle, Size, Task, Vector, mouse};

use super::{GLIDE, Message, Overlay, Viewer, after};
use crate::page::{LinkId, Origin, Piece, WHEEL_LINE};
use crate::prefs::Prefs;
use crate::preview::cards::{self, Card, Grip, InBox};
use crate::preview::excerpt::Paper;
use crate::preview::pins::Pinned;
use crate::preview::place::{around, before, inside, place};
use crate::preview::rules::{SLOW, WholeLink};
use crate::preview::{Excerpt, Frame, Known, NARROWEST, Next, Popup};
use crate::reach::{self, Part};
use crate::split::{LINE, Pane, Side};
use crate::tab::Tab;
use crate::{motion, preview, scroll_bar, splitter};

/// How high a card is while nothing is known of its content.
const EMPTY: f32 = 130.0;

/// What the previews of one side need, most urgent first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Needed {
    pub texts: Vec<usize>,
    pub links: Vec<usize>,
    /// Pages whose highlights are needed.
    pub marks: Vec<usize>,
    /// For what is shown, or will be in a moment.
    pub tiles: Vec<Tile>,
    /// For what comes next in a box.
    pub soon: Vec<Tile>,
}

/// Part of a box is held with the mouse.
#[derive(Clone, Copy, Debug)]
pub struct Held {
    grip: Grip,
    last: Option<Point>,
}

/// The page as it was, to notice that it moved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    x: f64,
    y: f64,
    scale: f64,
    quarters: u8,
}

fn seen(view: &View) -> Seen {
    Seen {
        x: view.x(),
        y: view.y(),
        scale: view.scale(),
        quarters: view.arrangement().turn.quarters(),
    }
}

/// Finds what an excerpt shows. Lays pages out for this whose text is there, and returns
/// the page whose text is not.
fn find(tab: &mut Tab, excerpt: &mut Excerpt) -> Option<usize> {
    loop {
        let missing = excerpt.find(&tab.known()?)?;
        if !tab.lay_out(missing) {
            return Some(missing);
        }
    }
}

fn read_on(tab: &mut Tab, excerpt: &mut Excerpt, scale: f64, until: f64) -> Option<usize> {
    loop {
        let missing = excerpt.read_on(&tab.known()?, scale, until)?;
        if !tab.lay_out(missing) {
            return Some(missing);
        }
    }
}

impl Tab {
    /// Finds out what a pinned result is called. Returns the page whose text is needed.
    pub(super) fn name_pin(&mut self, pin: &mut Pinned) -> Option<usize> {
        loop {
            let missing = pin.find_title(&self.known()?)?;
            if !self.lay_out(missing) {
                return Some(missing);
            }
        }
    }

    /// What the box shows, to be pinned.
    pub(super) fn pin_of_box(&self) -> Option<Pinned> {
        let popup = self.popup.as_ref()?;
        Pinned::new(&popup.excerpt, self.about(&popup.link).inferred)
    }

    fn known(&self) -> Option<Known<'_>> {
        Some(Known {
            view: self.view.as_ref()?,
            layouts: &self.layouts,
            stops: &self.stops,
        })
    }
}

impl Viewer {
    /// The frame of a card that shows where this leads. It does not change while that is
    /// open, whatever is found out meanwhile.
    fn frame_for(&self, link: &WholeLink) -> Frame {
        Frame::new(&self.style(), self.scale_factor, link.topic.is_some())
    }

    fn frame_of(&self, card: &Card) -> Frame {
        Frame::new(&self.style(), self.scale_factor, card.footer.is_some())
    }

    /// The space for the pages of all tabs in view, in logical pixels of the window.
    pub fn room(&self) -> Rectangle {
        let area = self.pages_area(self.window_height);
        let height = self.single.height as f32 / self.scale_factor;
        let width = self.single.width as f32 / self.scale_factor;
        Rectangle {
            width: width.min(area.width).max(1.0),
            height: height.min(area.height).max(1.0),
            ..area
        }
    }

    /// The upper left corner of the pages of a tab in view, in logical pixels of the window.
    pub(super) fn corner_of(&self, index: usize) -> Point {
        let room = self.room().position();
        let Some((first, split)) = self.split() else {
            return room;
        };
        let start = room + Vector::new(0.0, LINE);
        if index == first {
            return start;
        }
        let [one, _] = split.sides(self.single, self.scale_factor);
        let (width, height) = (
            one.width as f32 / self.scale_factor,
            one.height as f32 / self.scale_factor,
        );
        if split.below {
            start + Vector::new(0.0, height + splitter::WITH_DOTS + LINE)
        } else {
            start + Vector::new(width + scroll_bar::WIDTH + splitter::WITH_DOTS, 0.0)
        }
    }

    /// Where the parts of a link are in the window. Nothing if it is out of view.
    fn link_in_window(&self, index: usize, link: &WholeLink) -> Vec<Rectangle> {
        let tab = &self.tabs[index];
        let Some(view) = &tab.view else {
            return Vec::new();
        };
        let corner = self.corner_of(index);
        let logical = |pixels: f64| pixels as f32 / self.scale_factor;
        let places = link.parts().filter_map(|part| {
            let place = view.place_of(part.page, &tab.link(part)?.bounds)?;
            Some(Rectangle::new(
                corner + Vector::new(logical(place.left), logical(place.top)),
                Size::new(logical(place.width), logical(place.height)),
            ))
        });
        places.collect()
    }

    /// The widest a card may be.
    fn card_width(&self) -> f32 {
        let room = self.room().width - 16.0;
        self.prefs.preview_width.min(room.max(1.0))
    }

    // What they need.

    /// Finds what the previews of the active side show, as far as it can be found, and
    /// notes what is missing for it.
    pub(super) fn prepare_previews(&mut self) {
        let now = Instant::now();
        let index = self.active;
        let mut needed = Needed::default();
        let busy = self.overlay != Overlay::None
            || self.held.is_some_and(|held| held.moving)
            || self.held_box.is_some()
            || self.pane.drag.is_some();
        if busy {
            self.pane.hover.dismiss();
        }
        let at = self.tabs[index].view.as_ref().map(seen);
        if std::mem::replace(&mut self.pane.seen, at) != at {
            self.pane.hover.restart(now);
        }
        self.prepare_hover(&mut needed, now);
        self.prepare_popup(&mut needed, now);
        let known = |tile: &Tile| self.cache.get(self.tabs[index].id, tile).is_some();
        needed.soon.retain(|tile| !needed.tiles.contains(tile));
        needed.soon.sort_by_key(known);
        self.pane.needed = needed;
    }

    fn prepare_hover(&mut self, needed: &mut Needed, now: Instant) {
        let index = self.active;
        let Some(link) = self.pane.hover.link().copied() else {
            self.pane.excerpt = None;
            return;
        };
        let mut excerpt = match self.pane.excerpt.take() {
            Some(excerpt) if excerpt.is_of(&link) => excerpt,
            _ => Excerpt::new(&link, false),
        };
        needed
            .texts
            .extend(find(&mut self.tabs[index], &mut excerpt));
        self.pane.excerpt = Some(excerpt);
        let mut ready = false;
        if let Some((bounds, strip)) = self.hover_strip(index, &self.pane) {
            let (_, height) = self.frame_for(&link).inside(bounds.size());
            let slices = strip.slices(0.0, height);
            ready = self.has(index, &slices);
            needed.tiles.extend(slices.iter().map(|slice| slice.tile));
            needed.marks.extend(strip.pages(0.0, height));
        }
        self.pane.hover.open(now, ready);
    }

    /// Whether all of these tiles are there. One that could not be read never will be.
    fn has(&self, index: usize, slices: &[Slice]) -> bool {
        let tab = &self.tabs[index];
        let there =
            |tile: &Tile| self.cache.get(tab.id, tile).is_some() || tab.broken.contains(&tile.page);
        !slices.is_empty() && slices.iter().all(|slice| there(&slice.tile))
    }

    fn prepare_popup(&mut self, needed: &mut Needed, now: Instant) {
        let index = self.active;
        let Some(mut popup) = self.tabs[index].popup.take() else {
            return;
        };
        let width = self.card_width();
        if let Some(mut next) = popup.next.take() {
            let frame = self.frame_for(&next.link);
            needed
                .texts
                .extend(find(&mut self.tabs[index], &mut next.excerpt));
            let late = now.saturating_duration_since(next.since) >= SLOW;
            if self.is_ready(index, &next, &frame, width, needed) || late {
                self.show_next(index, &mut popup, next, &frame, width);
            } else {
                popup.next = Some(next);
            }
        }
        let frame = self.frame_for(&popup.link);
        // It may have been shown before anything was known.
        needed
            .texts
            .extend(find(&mut self.tabs[index], &mut popup.excerpt));
        if popup.at.is_some() && popup.excerpt.passage().is_some() {
            if popup.tall == 0.0 {
                popup.tall = Popup::tallest(self.room(), &frame);
            }
            let tab = &mut self.tabs[index];
            if let Some(view) = &tab.view {
                let scale = popup.strip(view, &frame, width).scale();
                let size = popup.size(view, &frame, width);
                let (_, height) = frame.inside(size);
                let until = popup.from.max(popup.glide.unwrap_or(0.0)) + 3.0 * height;
                needed
                    .texts
                    .extend(read_on(tab, &mut popup.excerpt, scale, until));
            }
            if let Some(view) = &self.tabs[index].view {
                let strip = popup.strip(view, &frame, width);
                let (_, height) = frame.inside(popup.size(view, &frame, width));
                let end = (strip.height() - height).max(0.0);
                popup.from = popup.from.clamp(0.0, end);
                let (from, to) = (popup.from, popup.from + height);
                let tiles = |from, to| strip.slices(from, to).into_iter().map(|s| s.tile);
                needed.tiles.extend(tiles(from, to));
                needed.soon.extend(tiles(to, to + height));
                needed.links.extend(strip.pages(from, to));
                needed.marks.extend(strip.pages(from, to));
            }
        }
        needed
            .links
            .retain(|page| !self.tabs[index].has_links(*page));
        self.tabs[index].popup = Some(popup);
    }

    /// Whether the first part of what a box is to show next can be drawn.
    fn is_ready(
        &self,
        index: usize,
        next: &Next,
        frame: &Frame,
        width: f32,
        needed: &mut Needed,
    ) -> bool {
        let Some(view) = &self.tabs[index].view else {
            return false;
        };
        if next.excerpt.passage().is_none() || !next.excerpt.has_sizes(view) {
            return false;
        }
        let (room, _) = frame.inside(Size::new(width, 0.0));
        let strip = next.excerpt.strip(view, room, next.scale);
        let tall = f64::from(Popup::tallest(self.room(), frame) * frame.density);
        let slices = strip.slices(0.0, strip.height().min(tall));
        needed.tiles.extend(slices.iter().map(|slice| slice.tile));
        self.has(index, &slices)
    }

    /// Puts something new into a box. The box goes to the link, unless that is in the box or
    /// out of view, or the user has moved the box.
    fn show_next(&self, index: usize, popup: &mut Popup, next: Next, frame: &Frame, width: f32) {
        let link = self.link_in_window(index, &next.link);
        let stays = next.inner || popup.moved || link.is_empty();
        (popup.link, popup.excerpt, popup.scale) = (next.link, next.excerpt, next.scale);
        (popup.from, popup.glide) = (0.0, None);
        if let Some(at) = popup.at.filter(|_| stays) {
            popup.tall = Popup::tallest_at(self.room(), frame, at.y);
            return;
        }
        popup.tall = Popup::tallest(self.room(), frame);
        let size = match self.tabs[index].view.as_ref() {
            Some(view) if popup.excerpt.passage().is_some() => popup.size(view, frame, width),
            _ => Size::new(width, EMPTY),
        };
        // What was opened from the large graph stands near its box there.
        let bounds = match self.box_in_large_graph(index, popup.link.topic) {
            Some(own) => around(self.room(), own, &self.neighbours(index), size),
            None => place(self.room(), &link, size),
        };
        let bounds = bounds
            .unwrap_or_else(|| inside(self.room(), Rectangle::new(self.room().position(), size)));
        popup.at = Some(bounds.position());
        if popup.excerpt.passage().is_some() {
            popup.tall = popup.tall.min(bounds.height - frame.header - frame.bottom);
        }
    }

    /// Asks to be woken when a preview may be due.
    pub(super) fn wait_for_previews(&mut self) -> Task<Message> {
        let now = Instant::now();
        let (one, other) = self.on_both(|viewer| {
            let popup = viewer.tab().popup.as_ref();
            let next = popup.and_then(|popup| popup.next.as_ref());
            let popup = next.map(|next| {
                let waited = now.saturating_duration_since(next.since);
                SLOW.saturating_sub(waited).max(Duration::from_millis(1))
            });
            viewer.pane.hover.wait(now).into_iter().chain(popup).min()
        });
        let Some(wait) = one.into_iter().chain(other.flatten()).min() else {
            return Task::none();
        };
        // One is enough, unless it comes too late. The cursor may pass many links a second.
        let due = now + wait;
        if self.preview_due.is_some_and(|before| before <= due) {
            return Task::none();
        }
        self.preview_due = Some(due);
        after(wait, Message::PreviewDue)
    }

    // What the user does.

    /// The cursor is on this link now, or on none.
    pub(super) fn point(&mut self, link: Option<LinkId>) {
        self.pane.hovered = link;
        // The cursor may have gone from the page to a box of the graph.
        if link.is_none() && self.pane.beside.is_some() {
            return;
        }
        self.pane.beside = None;
        let wanted = self.prefs.hover_previews && !self.pressed;
        let link = link.filter(|link| wanted && self.has_preview(*link));
        let link = link.and_then(|link| self.tab().whole_link(link));
        self.pane.hover.point(link, Instant::now());
    }

    /// Whether the user wants to see what this link leads to.
    fn has_preview(&self, link: LinkId) -> bool {
        link.origin != Origin::Index || self.prefs.inferred.previews
    }

    /// The link of the active side with all its parts, if a box can show what it leads to.
    fn shown_by(&self, link: LinkId) -> Option<WholeLink> {
        let link = Some(link).filter(|link| self.has_preview(*link))?;
        self.tab().whole_link(link)
    }

    /// The setting for previews of inferred references has changed: those that are open go
    /// with it.
    pub(super) fn drop_inferred_previews(&mut self) {
        if self.prefs.inferred.previews {
            return;
        }
        let inferred = |link: &WholeLink| link.origin == Origin::Index;
        for tab in &mut self.tabs {
            if let Some(popup) = &mut tab.popup {
                popup.next.take_if(|next| inferred(&next.link));
                if inferred(&popup.link) {
                    tab.popup = None;
                }
            }
        }
        for hover in [&mut self.pane.hover, &mut self.other.hover] {
            if hover.link().is_some_and(inferred) {
                hover.dismiss();
            }
        }
    }

    /// A right click on a link opens the box, puts something else into it, or closes it. If
    /// the link has nothing to show, it is like a click beside it.
    pub(super) fn open_box(&mut self, link: LinkId) {
        self.pane.hover.dismiss();
        let Some(link) = self.shown_by(link) else {
            self.close_boxes();
            return;
        };
        self.show_in_box(link);
    }

    /// Opens the box with this, puts it into the one that is open, or closes that if it shows
    /// this already.
    pub(super) fn show_in_box(&mut self, link: WholeLink) {
        self.pane.hover.dismiss();
        let tab = &mut self.tabs[self.active];
        let Some(scale) = tab.view.as_ref().map(View::scale) else {
            return;
        };
        let now = Instant::now();
        match &mut tab.popup {
            Some(popup) if popup.is_for(&link) => tab.popup = None,
            Some(popup) => popup.replace(link, scale, now, false),
            None => tab.popup = Some(Popup::new(link, scale, now)),
        }
    }

    pub(super) fn in_box(&mut self, action: InBox) {
        let tab = &mut self.tabs[self.active];
        let Some(popup) = &mut tab.popup else { return };
        match action {
            InBox::Close => tab.popup = None,
            // See `Viewer::handle`.
            InBox::Pin | InBox::Usages | InBox::Needs => {}
            InBox::Open(way) => self.open_cited(way, false),
            InBox::Go => {
                let target = popup.link.target;
                self.go_to_target(Target::Page(target));
            }
            InBox::Show(link) => {
                let scale = popup.scale;
                match self.shown_by(link) {
                    Some(link) => {
                        if let Some(popup) = &mut self.tabs[self.active].popup {
                            popup.replace(link, scale, Instant::now(), true);
                        }
                    }
                    None => drop(self.close_boxes()),
                }
            }
            InBox::Scroll(delta) => self.scroll_box(delta),
            InBox::Hold(grip) => self.held_box = Some(Held { grip, last: None }),
        }
    }

    pub(super) fn scroll_box(&mut self, delta: mouse::ScrollDelta) {
        let width = self.card_width();
        let speed = self.prefs.wheel_speed * self.scale_factor;
        let (by, smooth) = match delta {
            mouse::ScrollDelta::Lines { y, .. } => (f64::from(-y * WHEEL_LINE * speed), true),
            mouse::ScrollDelta::Pixels { y, .. } => (f64::from(-y), false),
        };
        let style = self.style();
        let tab = &mut self.tabs[self.active];
        if let (Some(view), Some(popup)) = (&tab.view, &mut tab.popup) {
            let frame = Frame::new(&style, self.scale_factor, popup.link.topic.is_some());
            let height = popup.strip(view, &frame, width).height();
            let (_, window) = frame.inside(popup.size(view, &frame, width));
            popup.scroll(by, smooth, height, window);
        }
    }

    /// The box is held, and the cursor is here now.
    pub(super) fn drag_box(&mut self, at: Point) {
        let Some(held) = &mut self.held_box else {
            return;
        };
        let grip = held.grip;
        let Some(last) = held.last.replace(at) else {
            return;
        };
        let by = at - last;
        let Some(shown) = self.popup_bounds(self.active) else {
            return;
        };
        let mut corner = shown.position();
        match grip {
            Grip::Top => corner += by,
            Grip::Left | Grip::Right => {
                let wider = if grip == Grip::Right { by.x } else { -by.x };
                let range = Prefs::PREVIEW_RANGE;
                let width = (shown.width + wider).clamp(*range.start(), *range.end());
                self.prefs.preview_width = width;
                if grip == Grip::Left {
                    // The right side stays where it is.
                    let now = self.popup_bounds(self.active);
                    corner.x += shown.width - now.map_or(shown.width, |now| now.width);
                }
            }
        }
        if let Some(popup) = &mut self.tabs[self.active].popup {
            popup.at = Some(corner);
            popup.moved = true;
        }
    }

    /// It was let go. It may have been held outside of the window.
    pub(super) fn let_go_of_box(&mut self) -> bool {
        let held = self.held_box.take().is_some();
        if held {
            let bounds = self.popup_bounds(self.active);
            if let Some((popup, bounds)) = self.tabs[self.active].popup.as_mut().zip(bounds) {
                popup.at = Some(bounds.position());
            }
        }
        held
    }

    /// Closes the hover preview. Returns whether there was one.
    pub(super) fn close_hover(&mut self) -> bool {
        for hover in [&mut self.pane.hover, &mut self.other.hover] {
            if hover.is_open() {
                hover.dismiss();
                return true;
            }
        }
        false
    }

    /// Whether there is more in the box than is seen at once.
    pub(super) fn box_scrolls(&self) -> bool {
        let tab = self.tab();
        let (Some(popup), Some(view)) = (&tab.popup, &tab.view) else {
            return false;
        };
        let (frame, width) = (self.frame_for(&popup.link), self.card_width());
        let (_, window) = frame.inside(popup.size(view, &frame, width));
        popup.strip(view, &frame, width).height() > window + 2.0
    }

    /// Closes the boxes on both sides.
    /// Returns whether there were any.
    pub(super) fn close_boxes(&mut self) -> bool {
        let sides = std::iter::once(self.active).chain(self.partner());
        let closed = sides.map(|tab| self.tabs[tab].popup.take().is_some());
        closed.filter(|was_open| *was_open).count() > 0
    }

    /// Moves the content of the box on the active side.
    pub(super) fn advance_box(&mut self, elapsed: Duration) {
        let Some(popup) = &mut self.tabs[self.active].popup else {
            return;
        };
        if let Some(target) = popup.glide {
            let part = 1.0 - (-elapsed.as_secs_f64() / GLIDE.as_secs_f64()).exp();
            let left = target - popup.from;
            if left.abs() < 1.0 {
                (popup.from, popup.glide) = (target, None);
            } else {
                popup.from += left * part;
            }
        }
    }

    // What is drawn.

    /// Where the hover preview of a tab goes, and what it shows. Nothing if that is not known
    /// yet, or if there is no room for it.
    fn hover_strip(&self, index: usize, pane: &Pane) -> Option<(Rectangle, Strip)> {
        let link = pane.hover.link()?;
        let excerpt = pane.excerpt.as_ref()?;
        let view = self.tabs[index].view.as_ref()?;
        if excerpt.passage().is_none() || !excerpt.has_sizes(view) {
            return None;
        }
        let frame = self.frame_for(link);
        let strip_in = |width: f32| {
            let (room, _) = frame.inside(Size::new(width, 0.0));
            excerpt.strip(view, room, view.scale())
        };
        let width = self.card_width();
        let strip = strip_in(width);
        // The same as the box would have, which opens in the same place.
        let tall = Popup::tallest(self.room(), &frame);
        let size = excerpt.card(view, &frame, width, tall, view.scale());
        let bounds = self.place_hover(index, pane, size)?;
        if bounds.width < size.width - 1.0 {
            // Beside the link there may be less room.
            return Some((bounds, strip_in(bounds.width)));
        }
        Some((bounds, strip))
    }

    /// Where a hover preview of this size goes: near its link, or near the box of the graph.
    fn place_hover(&self, index: usize, pane: &Pane, size: Size) -> Option<Rectangle> {
        let room = self.room();
        match pane.beside {
            None => place(room, &self.link_in_window(index, pane.hover.link()?), size),
            Some(own) if own.x >= room.x + room.width => Some(before(room, own, size)),
            Some(own) => around(room, own, &self.neighbours(index), size),
        }
    }

    /// The hover preview of a tab in view, if it is open.
    pub fn hover_card(&self, index: usize, pane: &Pane) -> Option<Card> {
        let link = pane.hover.link().filter(|_| pane.hover.is_open())?;
        let frame = self.frame_for(link);
        let Some((bounds, strip)) = self.hover_strip(index, pane) else {
            // It takes long, or there is no room.
            let known = pane.excerpt.as_ref()?.passage().is_some();
            let size = Size::new(NARROWEST.min(self.card_width()), EMPTY);
            let bounds = self.place_hover(index, pane, size)?;
            return (!known).then(|| Card {
                bounds,
                label: self.tabs[index].about(link).label(),
                title: String::new(),
                page: Some(link.target.page),
                paper: None,
                is_cut: false,
                is_reference: false,
                footer: self.footer(index, link),
            });
        };
        let (_, height) = frame.inside(bounds.size());
        let paper = self.paper(index, &strip, 0.0, height, false);
        let about = self.tabs[index].about(link);
        Some(Card {
            bounds,
            label: about.label(),
            title: about.title(&title(pane.excerpt.as_ref()?)),
            page: Some(link.target.page),
            paper: Some(paper),
            is_cut: strip.height() > height + 2.0,
            is_reference: false,
            footer: self.footer(index, link).map(|mut footer| {
                if let Some(words) = self.words_of_box(index, pane) {
                    footer.used = format!("{} · {words}", footer.used);
                }
                footer
            }),
        })
    }

    /// For measuring: whether the hover preview of the active tab is open and sharp.
    pub(super) fn is_hover_sharp(&self) -> bool {
        let strip = self.hover_strip(self.active, &self.pane);
        let link = self.pane.hover.link();
        self.pane.hover.is_open()
            && link.zip(strip).is_some_and(|(link, (bounds, strip))| {
                let (_, height) = self.frame_for(link).inside(bounds.size());
                self.has(self.active, &strip.slices(0.0, height))
            })
    }

    /// The same for the box.
    pub(super) fn is_box_sharp(&self) -> bool {
        let tab = self.tab();
        let (Some(popup), Some(view)) = (&tab.popup, &tab.view) else {
            return false;
        };
        let (frame, width) = (self.frame_for(&popup.link), self.card_width());
        let (_, height) = frame.inside(popup.size(view, &frame, width));
        let strip = popup.strip(view, &frame, width);
        popup.next.is_none()
            && popup.at.is_some()
            && self.has(self.active, &strip.slices(popup.from, popup.from + height))
    }

    fn popup_bounds(&self, index: usize) -> Option<Rectangle> {
        let tab = &self.tabs[index];
        let (popup, view) = (tab.popup.as_ref()?, tab.view.as_ref()?);
        let at = popup.at?;
        let (frame, width) = (self.frame_for(&popup.link), self.card_width());
        let size = if popup.excerpt.passage().is_some() {
            popup.size(view, &frame, width)
        } else {
            Size::new(width, EMPTY)
        };
        Some(inside(self.room(), Rectangle::new(at, size)))
    }

    /// The box of a tab in view, if it has one.
    pub fn popup_card(&self, index: usize) -> Option<Card> {
        let bounds = self.popup_bounds(index)?;
        let tab = &self.tabs[index];
        let (popup, view) = (tab.popup.as_ref()?, tab.view.as_ref()?);
        let frame = self.frame_for(&popup.link);
        let (_, height) = frame.inside(bounds.size());
        let paper = popup.excerpt.passage().map(|_| {
            let strip = popup.strip(view, &frame, self.card_width());
            self.paper(index, &strip, popup.from, height, true)
        });
        let about = tab.about(&popup.link);
        Some(Card {
            bounds,
            label: about.label(),
            title: about.title(&title(&popup.excerpt)),
            page: Some(popup.link.target.page),
            paper,
            is_cut: false,
            is_reference: popup.link.origin != Origin::Own && popup.link.topic.is_some()
                || popup.link.origin == Origin::Document,
            footer: self.footer(index, &popup.link),
        })
    }

    /// The pictures for a part of a strip, and the links on it.
    pub(super) fn paper(
        &self,
        index: usize,
        strip: &Strip,
        from: f64,
        height: f64,
        with_links: bool,
    ) -> Paper {
        let tab = &self.tabs[index];
        let (from, to) = (from.round(), from.round() + height);
        let turn = strip.turn();
        let mut pieces: Vec<Piece> = Vec::new();
        for place in strip.paper(from, to) {
            pieces.push(Piece {
                picture: None,
                place,
                clip: None,
                turn,
            });
        }
        let slices = strip.slices(from, to);
        let missing = |slice: &Slice| self.cache.get(tab.id, &slice.tile).is_none();
        // Until the sharp ones are there, as while it is scrolled fast.
        let rough = if slices.iter().any(missing) {
            strip.overviews(from, to)
        } else {
            Vec::new()
        };
        for slice in rough.iter().chain(&slices) {
            if let Some(picture) = self.cache.get(tab.id, &slice.tile) {
                pieces.push(Piece {
                    picture: Some(Arc::clone(picture)),
                    place: slice.place,
                    clip: Some(slice.clip),
                    turn,
                });
            }
        }
        let links = if with_links {
            self.links_on(tab, strip, from, to)
        } else {
            Vec::new()
        };
        Paper {
            pieces,
            inked: self.inked_on(tab, strip, from, to),
            links,
            inferred_links: self.prefs.inferred.links,
            appeared: self.appeared,
            highlight_links: self.prefs.highlight_links,
            look: self.prefs.look,
            scale_factor: self.scale_factor,
            opacity: 1.0,
        }
    }

    fn links_on(&self, tab: &Tab, strip: &Strip, from: f64, to: f64) -> Vec<(LinkId, Place)> {
        let pages = strip.pages(from, to).into_iter();
        let links = pages.flat_map(|page| tab.links_of(page, self.prefs.inferred));
        let places = links.flat_map(|(id, link)| {
            let places = strip.places_of(id.page, &link.bounds, from, to);
            places.into_iter().map(move |place| (id, place))
        });
        places.collect()
    }

    /// The previews of all sides, over everything but menus.
    pub(crate) fn previews(&self) -> Element<'_, Message> {
        let style = self.style().on_paper(self.prefs.look.reading);
        let first = self.split().map(|(first, _)| first);
        // Boxes below, hover previews on top. Each has a place of its own in the stack,
        // because Iced tells widgets apart by that.
        // They would cover what is to be chosen.
        let free = self.choosing_now.is_none();
        let popup = |index: Option<usize>| {
            let index = index.filter(|_| free);
            let card = index.and_then(|index| Some((index, self.popup_card(index)?)));
            let Some((index, card)) = card else {
                return cards::none();
            };
            let frame = self.frame_of(&card);
            let is_active = index == self.active;
            let style = if is_active {
                style.faded(self.motion.part(motion::Part::Box))
            } else {
                style
            };
            let own = if is_active {
                style.with_keys(self.keyboard_at() == Part::Box)
            } else {
                style
            };
            let mut element = cards::popup(&own, card, &frame, self.is_pinned(index));
            if is_active {
                element = reach::part(Part::Box, element);
            }
            match first {
                Some(first) => {
                    let side = if index == first {
                        Side::First
                    } else {
                        Side::Second
                    };
                    element.map(move |message| Message::On(side, Box::new(message)))
                }
                None => element,
            }
        };
        let hover = |index: Option<usize>, pane: &Pane| {
            let index = index.filter(|_| free);
            let card = index.and_then(|index| self.hover_card(index, pane));
            card.map_or_else(cards::none, |card| {
                let frame = self.frame_of(&card);
                cards::hover(&style, card, &frame)
            })
        };
        let (active, partner) = (Some(self.active), self.partner());
        // The one used last is on top.
        iced::widget::stack![
            popup(partner),
            popup(active),
            hover(active, &self.pane),
            hover(partner, &self.other),
            reach::part(Part::Colours, self.bar()),
        ]
        .width(Fill)
        .height(Fill)
        .into()
    }
}

/// What a card is called, as far as that is known.
fn title(excerpt: &Excerpt) -> String {
    let found = excerpt.passage();
    let title = found.map(|found| preview::title(found, excerpt.target().page));
    title.unwrap_or_default()
}

#[cfg(test)]
pub(super) mod tests;
