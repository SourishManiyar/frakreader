//! The pages as an Iced shader widget. It uploads each tile once and colours it on the
//! graphics card, so changing the look costs no PDF work. It also draws the highlights of
//! links and what is selected, and turns clicks, dragging, the mouse wheel and zoom keys
//! into messages, because it knows where the cursor is.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use frakreader_model::{Area, Image, PixelFormat, PixelSize};
use frakreader_render::{DocumentId, Place, Tile, Turn};
use iced::advanced::mouse::click;
use iced::time::Instant;
use iced::wgpu;
use iced::widget::shader::{self, Action, Viewport};
use iced::{Color, Event, Point, Rectangle, keyboard, mouse, window};

use crate::choosing::InChoice;
use crate::look::{Look, Reading};
use crate::style;
use crate::viewer::Message;

/// How far one notch of a mouse wheel scrolls at speed 1, in logical pixels.
pub const WHEEL_LINE: f32 = 100.0;
/// How much one notch of a mouse wheel, or one key press, zooms.
pub const ZOOM_STEP: f64 = 1.15;
/// How far a touchpad moves to zoom as much as a notch, in physical pixels.
const ZOOM_PIXELS: f64 = 60.0;

/// A click may move this far, in logical pixels. Further is dragging.
const CLICK_SLACK: f32 = 4.0;

/// Where a link comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Document,
    /// The app has worked it out (`inferred.rs`).
    Index,
    /// The user has said so. In the same list as those of the index, but it works like a link
    /// of the document, whatever the settings for inferred ones say.
    ByHand,
    /// Not a link, but what one could lead to: a result, a formula or an entry of the
    /// bibliography. A right click on it shows it in the box.
    Own,
}

/// Names a link by its document, where it comes from, its page and its position in the list
/// that the page has of those.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkId {
    pub document: DocumentId,
    pub origin: Origin,
    pub page: usize,
    pub index: usize,
}

/// The pixels of a tile: in memory until they are first drawn, then only on the graphics
/// card. Dropping the picture frees both.
#[derive(Debug)]
pub struct Picture {
    image: Mutex<Option<Image>>,
    uploaded: OnceLock<wgpu::BindGroup>,
    /// The size of the image, which has a border around the tile.
    size: PixelSize,
    /// The tile itself, inside the image.
    inside: Area,
    format: PixelFormat,
}

impl Picture {
    pub fn new(tile: &Tile, image: Image) -> Self {
        let outside = tile.with_border();
        Self {
            size: PixelSize {
                width: image.width,
                height: image.height,
            },
            inside: Area {
                left: tile.area.left - outside.left,
                top: tile.area.top - outside.top,
                ..tile.area
            },
            format: image.format,
            image: Mutex::new(Some(image)),
            uploaded: OnceLock::new(),
        }
    }
}

/// A tile and where it goes, or empty paper.
#[derive(Clone, Debug)]
pub struct Piece {
    pub picture: Option<Arc<Picture>>,
    pub place: Place,
    /// Only what is inside of this is to be seen, as in a preview.
    pub clip: Option<Place>,
    /// How the page is turned.
    pub turn: Turn,
}

impl Piece {
    /// By a number of physical pixels.
    pub fn move_down(&mut self, by: f64) {
        self.place.top += by;
        if let Some(clip) = &mut self.clip {
            clip.top += by;
        }
    }
}

/// What a click on the pages chooses, while something is put right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choose {
    /// A line, whatever is in it.
    Line,
    /// A result, a formula or an entry. Links work as they always do.
    Thing,
}

/// Where the cursor was last moved to over some pages, in physical pixels.
pub type Pointed = Rc<Cell<Option<(f64, f64)>>>;

pub struct Pages {
    /// Kept up to date without a message, as nothing that is seen depends on it.
    pub cursor: Option<Pointed>,
    pub chooses: Option<Choose>,
    /// From back to front.
    pub pieces: Vec<Piece>,
    /// The links in view. The last one is on top.
    pub links: Vec<(LinkId, Place)>,
    /// What only a right click does something with, where there is no link.
    pub own: Vec<(LinkId, Place)>,
    /// Those that are inferred can be clicked. Else they only have previews.
    pub inferred_links: bool,
    /// Counts up when inferred ones appear. They do not work before the cursor has moved.
    pub appeared: u64,
    /// Colour the links. They can be clicked either way.
    pub highlight_links: bool,
    /// What the user has highlighted, and in which colour.
    pub inked: Vec<(Place, Color)>,
    /// Where a jump has led to, and how strongly to mark it, from 0 to 1.
    pub mark: Option<(Place, f32)>,
    /// Where there is text in view. It can be selected.
    pub text: Vec<Place>,
    /// What is selected of it.
    pub selected: Vec<Place>,
    /// What a search has found, and whether it is the current match.
    pub found: Vec<(Place, bool)>,
    pub look: Look,
    /// Physical pixels per logical pixel.
    pub scale_factor: f32,
    /// How far a notch of the mouse wheel scrolls, where 1 is the usual distance. Touchpads
    /// have their own speed, set in the system.
    pub wheel_speed: f32,
    /// The size the pieces were laid out for, in physical pixels.
    pub window: PixelSize,
    /// Keep drawing, and send [`Message::Frame`] at the start of each frame.
    pub animate: bool,
    /// Keys are meant for this one, if there are two.
    pub has_keyboard: bool,
}

#[derive(Default)]
pub struct State {
    modifiers: keyboard::Modifiers,
    last_frame: Option<Instant>,
    /// The link that was last reported to be under the cursor.
    hovered: Option<LinkId>,
    /// The link on which the button went down, and where, until it is no longer a click.
    pressed: Option<(LinkId, Point)>,
    /// The last click beside a link, to tell a double one.
    click: Option<click::Click>,
    /// Text is being selected, and the cursor was last reported to be here.
    selecting: Option<Point>,
    /// See [`Pages::appeared`], when the cursor moved last.
    known: u64,
}

impl Pages {
    fn link_at(&self, state: &State, cursor: mouse::Cursor, bounds: Rectangle) -> Option<LinkId> {
        let (x, y) = self.at(cursor.position_in(bounds)?);
        // One that has just appeared under the cursor must not do anything by itself.
        let known = |id: &LinkId| id.origin != Origin::Index || state.known == self.appeared;
        let mut links = self.links.iter().rev();
        links
            .find(|(id, place)| known(id) && place.contains(x, y))
            .map(|(id, _)| *id)
    }

    /// The result, formula or entry at this place.
    fn own_at(&self, cursor: mouse::Cursor, bounds: Rectangle) -> Option<LinkId> {
        let (x, y) = self.at(cursor.position_in(bounds)?);
        let mut own = self.own.iter();
        own.find(|(_, place)| place.contains(x, y))
            .map(|(id, _)| *id)
    }

    /// The same, if a click on it leads anywhere.
    fn click_at(&self, state: &State, cursor: mouse::Cursor, bounds: Rectangle) -> Option<LinkId> {
        self.link_at(state, cursor, bounds)
            .filter(|id| self.can_click(*id))
    }

    fn can_click(&self, link: LinkId) -> bool {
        link.origin != Origin::Index || self.inferred_links
    }

    /// What is highlighted, found and selected, links and the mark, from back to front.
    fn highlights(&self, hovered: Option<LinkId>) -> Vec<(Place, Color)> {
        let colours = style::marks(self.look.reading);
        let found = self.found.iter().map(|(place, current)| {
            let colour = if *current {
                colours.current
            } else {
                colours.found
            };
            (*place, colour)
        });
        let selected = self
            .selected
            .iter()
            .map(|place| (*place, colours.selection));
        let links = self.links.iter();
        let links = links.filter(|(id, _)| self.highlight_links && self.can_click(*id));
        let links = links.map(|(id, place)| (*place, colours.of(id.origin, hovered == Some(*id))));
        let mark = self.mark;
        let mark = mark.map(|(place, strength)| (place, colours.target.scale_alpha(strength)));
        let inked = self.inked.iter().copied();
        let marks = inked.chain(found).chain(selected);
        marks.chain(links).chain(mark).collect()
    }

    /// Where a point of the window is in the space for pages, also if it is outside.
    fn place_in_pages(&self, point: Point, bounds: Rectangle) -> (f64, f64) {
        self.at(Point::new(point.x - bounds.x, point.y - bounds.y))
    }

    /// Follows the cursor while a button is held.
    fn drag(
        &self,
        state: &mut State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let at = cursor.position()?;
        if let Some((_, from)) = state.pressed
            && from.distance(at) > CLICK_SLACK
        {
            // Not a click on the link any more, but the start of a selection.
            state.pressed = None;
            state.selecting = Some(from);
            let start = Message::SelectFrom {
                at: self.place_in_pages(from, bounds),
                clicks: 1,
                extend: false,
            };
            return Some(Action::publish(start));
        }
        let before = state.selecting.as_mut()?;
        if std::mem::replace(before, at) == at {
            return None;
        }
        let at = self.place_in_pages(at, bounds);
        Some(Action::publish(Message::SelectTo(at)).and_capture())
    }

    /// What the mouse does while something is being chosen. Nothing if it does what it always does.
    fn choose(
        &self,
        state: &State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let at = cursor.position_in(bounds).map(|at| self.at(at))?;
        let send = |action| Some(Action::publish(Message::Choosing(action)));
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. })
                if self.chooses == Some(Choose::Line) =>
            {
                send(InChoice::Over(at))
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if self.click_at(state, cursor, bounds).is_none() =>
            {
                send(InChoice::Click(at)).map(Action::and_capture)
            }
            _ => None,
        }
    }

    fn press(
        &self,
        state: &mut State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let at = cursor.position_over(bounds)?;
        let extend = state.modifiers.shift();
        let link = self.click_at(state, cursor, bounds).filter(|_| !extend);
        if let Some(link) = link {
            state.pressed = Some((link, at));
            return None;
        }
        let click = click::Click::new(at, mouse::Button::Left, state.click);
        state.click = Some(click);
        state.selecting = Some(at);
        let clicks = match click.kind() {
            click::Kind::Single => 1,
            click::Kind::Double => 2,
            click::Kind::Triple => 3,
        };
        let start = Message::SelectFrom {
            at: self.place_in_pages(at, bounds),
            clicks,
            extend,
        };
        Some(Action::publish(start).and_capture())
    }

    fn at(&self, point: Point) -> (f64, f64) {
        let scale = f64::from(self.scale_factor);
        (f64::from(point.x) * scale, f64::from(point.y) * scale)
    }

    fn wheel(
        &self,
        delta: mouse::ScrollDelta,
        modifiers: keyboard::Modifiers,
        at: Point,
    ) -> Message {
        let (x, y, notched) = match delta {
            mouse::ScrollDelta::Lines { x, y } => {
                let line = WHEEL_LINE * self.wheel_speed * self.scale_factor;
                (f64::from(x * line), f64::from(y * line), true)
            }
            // Already in physical pixels.
            mouse::ScrollDelta::Pixels { x, y } => (f64::from(x), f64::from(y), false),
        };
        if modifiers.control() {
            let line = if notched {
                f64::from(WHEEL_LINE * self.wheel_speed * self.scale_factor)
            } else {
                ZOOM_PIXELS
            };
            return Message::ZoomBy(ZOOM_STEP.powf(y / line), self.at(at));
        }
        // Shift turns a plain wheel sideways.
        let (x, y) = if modifiers.shift() && x == 0.0 {
            (y, 0.0)
        } else {
            (x, y)
        };
        Message::Scroll {
            x: -x,
            y: -y,
            smooth: notched,
        }
    }

    fn zoom_key(&self, event: &keyboard::Event, at: Point) -> Option<Message> {
        let keyboard::Event::KeyPressed {
            key,
            modified_key,
            modifiers,
            ..
        } = event
        else {
            return None;
        };
        if !modifiers.control() {
            return None;
        }
        // `+` needs Shift on some keyboards but not on others.
        let is = |wanted: &str| {
            [key, modified_key].iter().any(
                |key| matches!(key.as_ref(), keyboard::Key::Character(typed) if typed == wanted),
            )
        };
        let at = self.at(at);
        if is("+") || is("=") {
            Some(Message::ZoomBy(ZOOM_STEP, at))
        } else if is("-") {
            Some(Message::ZoomBy(1.0 / ZOOM_STEP, at))
        } else if is("0") {
            Some(Message::ZoomActual(at))
        } else {
            None
        }
    }
}

impl shader::Program<Message> for Pages {
    type State = State;
    type Primitive = Primitive;

    fn update(
        &self,
        state: &mut State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        if let (Some(pointed), Event::Mouse(mouse::Event::CursorMoved { .. })) =
            (&self.cursor, event)
        {
            pointed.set(cursor.position_in(bounds).map(|at| self.at(at)));
        }
        // The page may also move under a cursor that stays where it is, so ask at each frame.
        if let Event::Window(window::Event::RedrawRequested(_))
        | Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) = event
        {
            if !matches!(event, Event::Window(_)) {
                state.known = self.appeared;
            }
            if let Some(action) = self.drag(state, bounds, cursor) {
                return Some(action);
            }
            let hovered = self.link_at(state, cursor, bounds);
            let hovered = hovered.filter(|_| state.selecting.is_none());
            if state.hovered != hovered {
                state.hovered = hovered;
                return Some(Action::publish(Message::Hover(hovered)));
            }
        }
        if self.chooses.is_some()
            && let Some(action) = self.choose(state, event, bounds, cursor)
        {
            return Some(action);
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.press(state, bounds, cursor)
            }
            // Only the release counts, so that a link can also be the start of a selection.
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.selecting.take().is_some() {
                    return Some(Action::publish(Message::SelectEnd));
                }
                let (link, _) = state.pressed.take()?;
                (self.click_at(state, cursor, bounds) == Some(link))
                    .then(|| Action::publish(Message::Follow(link)).and_capture())
            }
            // Beside links, results, formulas and entries it only closes a box, see
            // `Message::RightBeside`.
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let link = self.link_at(state, cursor, bounds);
                let link = link.or_else(|| self.own_at(cursor, bounds))?;
                Some(Action::publish(Message::OpenBox(link)).and_capture())
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let side = |length: f32| (length * self.scale_factor).round().max(0.0) as u32;
                let window = PixelSize {
                    width: side(bounds.width),
                    height: side(bounds.height),
                };
                if window != self.window {
                    return Some(Action::publish(Message::Bounds(window)));
                }
                if !self.animate {
                    return None;
                }
                // Iced sends the event again after a message, with the same time.
                if state.last_frame.replace(*now) == Some(*now) {
                    return Some(Action::request_redraw());
                }
                Some(Action::publish(Message::Frame(*now)))
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
                None
            }
            Event::Keyboard(event) if self.has_keyboard => {
                let at = cursor.position_in(bounds);
                let centre = Point::new(bounds.width / 2.0, bounds.height / 2.0);
                let message = self.zoom_key(event, at.unwrap_or(centre))?;
                Some(Action::publish(message).and_capture())
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let at = cursor.position_in(bounds)?;
                let message = self.wheel(*delta, state.modifiers, at);
                Some(Action::publish(message).and_capture())
            }
            _ => None,
        }
    }

    fn mouse_interaction(
        &self,
        state: &State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.selecting.is_some() {
            return mouse::Interaction::Text;
        }
        if self.chooses.is_some() && cursor.is_over(bounds) {
            return mouse::Interaction::Pointer;
        }
        if self.click_at(state, cursor, bounds).is_some() {
            return mouse::Interaction::Pointer;
        }
        let at = cursor.position_in(bounds).map(|at| self.at(at));
        let on_text = at.is_some_and(|(x, y)| self.text.iter().any(|place| place.contains(x, y)));
        if on_text {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(&self, state: &State, cursor: mouse::Cursor, bounds: Rectangle) -> Primitive {
        let hovered = self.link_at(state, cursor, bounds);
        let hovered = hovered.filter(|_| state.selecting.is_none());
        Primitive::new(self.pieces.clone(), self.highlights(hovered), self.look)
    }
}

/// One small page. It neither moves nor listens.
pub struct Thumbnail {
    pub piece: Option<Piece>,
    pub inked: Vec<(Place, Color)>,
    pub look: Look,
}

impl shader::Program<Message> for Thumbnail {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, (): &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        let pieces = self.piece.iter().cloned().collect();
        Primitive::new(pieces, self.inked.clone(), self.look)
    }
}

impl Primitive {
    /// Pieces of pages, with the links on them coloured if that is wanted.
    pub fn new(pieces: Vec<Piece>, highlights: Vec<(Place, Color)>, look: Look) -> Self {
        Self {
            pieces,
            highlights,
            look,
            opacity: 1.0,
            prepared: OnceLock::new(),
        }
    }

    /// For a card that fades in.
    pub fn with_opacity(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }
}

#[derive(Debug)]
pub struct Primitive {
    pieces: Vec<Piece>,
    /// Drawn over the pieces, and numbered after them.
    highlights: Vec<(Place, Color)>,
    look: Look,
    /// Less than 1 while a card fades in.
    opacity: f32,
    /// The slot with the uniforms of the first piece, and the size of the screen.
    prepared: OnceLock<(u32, PixelSize)>,
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        viewport: &Viewport,
    ) {
        let first = pipeline.slots.len() / SLOT;
        let screen = PixelSize {
            width: viewport.physical_width(),
            height: viewport.physical_height(),
        };
        let _ = self.prepared.set((first as u32, screen));
        pipeline.upload(device, queue, &self.pieces);
        let frame = Frame {
            screen,
            bounds: *bounds,
            scale: viewport.scale_factor(),
            linear_target: pipeline.linear_target,
            opacity: self.opacity,
        };
        let pieces = self
            .pieces
            .iter()
            .map(|piece| tile_uniforms(piece, &frame, self.look));
        let highlights = self.highlights.iter();
        let highlights =
            highlights.map(|(place, colour)| highlight_uniforms(place, *colour, &frame));
        for uniforms in pieces.chain(highlights) {
            pipeline.slots.extend(uniforms);
            let end = pipeline.slots.len().next_multiple_of(SLOT);
            pipeline.slots.resize(end, 0);
        }
        pipeline.write_slots(device, queue, first);
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some((first, screen)) = self.prepared.get() else {
            return true;
        };
        // Iced has set the viewport to this widget, which may start between two pixels.
        // OpenGL would cut that down to whole pixels and move the page. The clipping that
        // Iced has set stays.
        pass.set_viewport(
            0.0,
            0.0,
            screen.width as f32,
            screen.height as f32,
            0.0,
            1.0,
        );
        pass.set_pipeline(&pipeline.pipeline);
        for (slot, piece) in (*first..).zip(&self.pieces) {
            let texture = match &piece.picture {
                Some(picture) => picture.uploaded.get(),
                None => pipeline
                    .paper
                    .picture
                    .as_ref()
                    .and_then(|p| p.uploaded.get()),
            };
            let Some(texture) = texture else { continue };
            pass.set_bind_group(0, &pipeline.uniforms.1, &[slot * SLOT as u32]);
            pass.set_bind_group(1, texture, &[]);
            pass.draw(0..4, 0..1);
        }
        if !self.highlights.is_empty() {
            let dark = usize::from(self.look.reading == Reading::Dark);
            pass.set_pipeline(&pipeline.highlight[dark]);
            let first = *first as usize + self.pieces.len();
            for slot in first..first + self.highlights.len() {
                pass.set_bind_group(0, &pipeline.uniforms.1, &[(slot * SLOT) as u32]);
                pass.draw(0..4, 0..1);
            }
        }
        true
    }
}

/// The staging memory taken at a time: one tile in colour, or four in grey.
const STAGING: u64 = 1 << 20;
const UNIFORM_WORDS: usize = 20;
/// The distance between the uniforms of two pieces, in bytes. Every graphics card
/// accepts multiples of this.
const SLOT: usize = 256;

/// What is the same for everything drawn in a frame.
struct Frame {
    screen: PixelSize,
    /// The space for pages, in logical pixels.
    bounds: Rectangle,
    scale: f32,
    linear_target: bool,
    opacity: f32,
}

/// The bytes of `Uniforms` in `page.wgsl`. The pages start on a whole physical pixel,
/// because text sampled between pixels is blurred.
fn tile_uniforms(piece: &Piece, frame: &Frame, look: Look) -> [u8; UNIFORM_WORDS * 4] {
    let (format, inside, size) = match &piece.picture {
        Some(picture) => (picture.format, picture.inside, picture.size),
        None => {
            let one = PixelSize {
                width: 1,
                height: 1,
            };
            (PixelFormat::Grey, one.all(), one)
        }
    };
    let colours = match look.reading {
        Reading::Light => 0,
        Reading::Dark => 1,
        Reading::Sepia => 8,
    };
    let turn = u32::from(piece.turn.quarters());
    let flags = colours | u32::from(format == PixelFormat::Grey) << 1 | turn << 4;
    let (place, source) = clipped(piece, inside);
    uniforms(place, source, size, look, flags, frame)
}

/// Where a tile goes and which part of its image, once it is cut down to what is to be seen.
fn clipped(piece: &Piece, inside: Area) -> (Place, [f32; 4]) {
    let source = [inside.left, inside.top, inside.width, inside.height].map(f64::from);
    let place = piece.place;
    let Some(clip) = piece.clip else {
        return (place, source.map(|side| side as f32));
    };
    let left = place.left.max(clip.left);
    let top = place.top.max(clip.top);
    let seen = Place {
        left,
        top,
        width: ((place.left + place.width).min(clip.left + clip.width) - left).max(0.0),
        height: ((place.top + place.height).min(clip.top + clip.height) - top).max(0.0),
    };
    // As parts of the tile, before it is turned.
    let part = |x: f64, y: f64| {
        let x = (x - place.left) / place.width.max(1.0);
        let y = (y - place.top) / place.height.max(1.0);
        piece.turn.back((x, y), (1.0, 1.0))
    };
    let a = part(seen.left, seen.top);
    let b = part(seen.left + seen.width, seen.top + seen.height);
    let [x, y, width, height] = source;
    let source = [
        x + a.0.min(b.0) * width,
        y + a.1.min(b.1) * height,
        (a.0 - b.0).abs() * width,
        (a.1 - b.1).abs() * height,
    ];
    (seen, source.map(|side| side as f32))
}

fn highlight_uniforms(place: &Place, colour: Color, frame: &Frame) -> [u8; UNIFORM_WORDS * 4] {
    // On whole pixels as well, for a clean edge.
    let (left, top) = (place.left.round(), place.top.round());
    let place = Place {
        left,
        top,
        width: (place.left + place.width).round() - left,
        height: (place.top + place.height).round() - top,
    };
    let none = PixelSize {
        width: 0,
        height: 0,
    };
    let colour = [colour.r, colour.g, colour.b, colour.a * frame.opacity];
    uniforms(place, colour, none, Look::default(), 0, frame)
}

fn uniforms(
    place: Place,
    source: [f32; 4],
    size: PixelSize,
    look: Look,
    flags: u32,
    frame: &Frame,
) -> [u8; UNIFORM_WORDS * 4] {
    let left = f64::from((frame.bounds.x * frame.scale).round());
    let top = f64::from((frame.bounds.y * frame.scale).round());
    let flags = flags | u32::from(frame.linear_target) << 2;
    let words = [
        ((left + place.left) as f32).to_bits(),
        ((top + place.top) as f32).to_bits(),
        (place.width as f32).to_bits(),
        (place.height as f32).to_bits(),
        0,
        0,
        (frame.screen.width as f32).to_bits(),
        (frame.screen.height as f32).to_bits(),
        source[0].to_bits(),
        source[1].to_bits(),
        source[2].to_bits(),
        source[3].to_bits(),
        (size.width as f32).to_bits(),
        (size.height as f32).to_bits(),
        look.background.to_bits(),
        look.foreground.to_bits(),
        look.gamma.to_bits(),
        look.sharpness.to_bits(),
        flags,
        frame.opacity.to_bits(),
    ];
    let mut bytes = [0; UNIFORM_WORDS * 4];
    for (to, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *to = word.to_ne_bytes();
    }
    bytes
}

pub struct Pipeline {
    pipeline: wgpu::RenderPipeline,
    /// For light and for dark pages.
    highlight: [wgpu::RenderPipeline; 2],
    slot_layout: wgpu::BindGroupLayout,
    texel_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Holds the slots on the graphics card.
    uniforms: (wgpu::Buffer, wgpu::BindGroup),
    /// The uniforms of everything drawn in this frame, each in its slot.
    slots: Vec<u8>,
    /// A white pixel.
    paper: Piece,
    /// Memory through which images reach the graphics card. It is used again and again,
    /// because the driver holds on to discarded buffers for a while.
    belt: wgpu::util::StagingBelt,
    linear_target: bool,
}

impl Pipeline {
    /// Moves the pictures to the graphics card that are not there yet.
    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, pieces: &[Piece]) {
        let pictures = pieces.iter().filter_map(|piece| piece.picture.as_ref());
        let mut new = pictures.filter(|p| p.uploaded.get().is_none()).peekable();
        if new.peek().is_none() {
            return;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("tiles"),
        });
        for picture in new {
            let image = picture.image.lock();
            let Some(image) = image.unwrap_or_else(PoisonError::into_inner).take() else {
                continue; // twice in one frame
            };
            let texture = self.texture(device, &mut encoder, &image);
            let _ = picture.uploaded.set(texture);
        }
        self.belt.finish();
        queue.submit([encoder.finish()]);
        self.belt.recall();
    }

    /// Copies an image into a new texture.
    fn texture(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        image: &Image,
    ) -> wgpu::BindGroup {
        let size = wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tile"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Not the sRGB formats: the shader wants the encoded values.
            format: match image.format {
                PixelFormat::Grey => wgpu::TextureFormat::R8Unorm,
                PixelFormat::Rgba => wgpu::TextureFormat::Rgba8Unorm,
            },
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let row = image.width as usize * image.format.bytes_per_pixel();
        let stride = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
        const ALIGNMENT: wgpu::BufferSize =
            wgpu::BufferSize::new(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64).unwrap();
        if let Some(bytes) = wgpu::BufferSize::new((stride * image.height as usize) as u64) {
            let staged = self.belt.allocate(bytes, ALIGNMENT, device);
            let mut mapped = staged.get_mapped_range_mut();
            for (to, from) in mapped
                .chunks_exact_mut(stride)
                .zip(image.pixels.chunks_exact(row))
            {
                to[..row].copy_from_slice(from);
            }
            drop(mapped);
            encoder.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: staged.buffer(),
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: staged.offset(),
                        bytes_per_row: Some(stride as u32),
                        rows_per_image: None,
                    },
                },
                texture.as_image_copy(),
                size,
            );
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tile"),
            layout: &self.texel_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Copies the slots from `first` on to the graphics card.
    fn write_slots(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, first: usize) {
        let mut start = first * SLOT;
        if self.slots.len() as u64 > self.uniforms.0.size() {
            let size = self.slots.len().next_power_of_two() as u64;
            self.uniforms = slot_buffer(device, &self.slot_layout, size);
            start = 0;
        }
        queue.write_buffer(&self.uniforms.0, start as u64, &self.slots[start..]);
    }
}

fn slot_buffer(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    size: u64,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("tile places"),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tile places"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &buffer,
                offset: 0,
                size: wgpu::BufferSize::new((UNIFORM_WORDS * 4) as u64),
            }),
        }],
    });
    (buffer, bindings)
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("page.wgsl"));
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let slot_layout = layout(
            "tile places",
            &[entry(
                0,
                wgpu::ShaderStages::VERTEX_FRAGMENT,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
            )],
        );
        let texel_layout = layout(
            "tile",
            &[
                entry(
                    0,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        );
        let pipeline = |entry_point, layouts: &[&wgpu::BindGroupLayout], blend| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry_point),
                bind_group_layouts: layouts,
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry_point),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry_point),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        blend,
                        ..format.into()
                    })],
                }),
                multiview: None,
                cache: None,
            })
        };
        let fading = Some(wgpu::BlendState::ALPHA_BLENDING);
        let tiles = pipeline("fragment", &[&slot_layout, &texel_layout], fading);
        let blend = |src_factor, dst_factor| {
            let colour = wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            };
            Some(wgpu::BlendState {
                color: colour,
                alpha: wgpu::BlendComponent::OVER,
            })
        };
        let multiplied = blend(wgpu::BlendFactor::Dst, wgpu::BlendFactor::Zero);
        let screened = blend(wgpu::BlendFactor::One, wgpu::BlendFactor::OneMinusSrc);
        let highlight = [
            pipeline("highlight_light", &[&slot_layout], multiplied),
            pipeline("highlight_dark", &[&slot_layout], screened),
        ];
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tile"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let one = PixelSize {
            width: 1,
            height: 1,
        };
        let white = Image {
            width: 1,
            height: 1,
            format: PixelFormat::Grey,
            pixels: vec![255],
        };
        let tile = Tile {
            page: 0,
            full: one,
            area: one.all(),
        };
        let paper = Piece {
            clip: None,
            picture: Some(Arc::new(Picture::new(&tile, white))),
            place: Place {
                left: 0.0,
                top: 0.0,
                width: 1.0,
                height: 1.0,
            },
            turn: Turn::default(),
        };
        let mut new = Self {
            pipeline: tiles,
            highlight,
            uniforms: slot_buffer(device, &slot_layout, (32 * SLOT) as u64),
            paper: paper.clone(),
            belt: wgpu::util::StagingBelt::new(STAGING),
            slot_layout,
            texel_layout,
            sampler,
            slots: Vec::new(),
            linear_target: format.is_srgb(),
        };
        new.upload(device, queue, &[paper]);
        new
    }

    /// Called after each frame.
    fn trim(&mut self) {
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages() -> Pages {
        Pages {
            cursor: None,
            chooses: None,
            pieces: Vec::new(),
            links: Vec::new(),
            own: Vec::new(),
            inferred_links: true,
            appeared: 0,
            highlight_links: false,
            inked: Vec::new(),
            mark: None,
            text: Vec::new(),
            selected: Vec::new(),
            found: Vec::new(),
            look: Look::default(),
            scale_factor: 2.0,
            wheel_speed: 1.5,
            window: PixelSize {
                width: 0,
                height: 0,
            },
            animate: false,
            has_keyboard: true,
        }
    }

    #[test]
    fn pages_are_placed_on_whole_physical_pixels_and_borders_are_left_out() {
        let full = PixelSize {
            width: 1000,
            height: 1400,
        };
        let tile = Tile {
            page: 0,
            full,
            area: Area {
                left: 0,
                top: 200,
                width: 1000,
                height: 200,
            },
        };
        let image = Image {
            width: 1000,
            height: 204,
            format: PixelFormat::Grey,
            pixels: Vec::new(),
        };
        let piece = Piece {
            picture: Some(Arc::new(Picture::new(&tile, image))),
            place: Place {
                left: 5.0,
                top: -40.0,
                width: 1000.0,
                height: 200.0,
            },
            clip: None,
            turn: Turn::default(),
        };
        let bounds = Rectangle {
            x: 0.0,
            y: 38.3,
            width: 800.0,
            height: 900.0,
        };
        let screen = PixelSize {
            width: 1250,
            height: 1300,
        };
        let frame = Frame {
            screen,
            bounds,
            scale: 1.25,
            linear_target: false,
            opacity: 1.0,
        };
        let bytes = tile_uniforms(&piece, &frame, Look::default());
        let words = bytes.as_chunks::<4>().0;
        let floats: Vec<f32> = words.iter().map(|w| f32::from_ne_bytes(*w)).collect();
        assert_eq!(floats[..4], [5.0, 8.0, 1000.0, 200.0]);
        // OpenGL cuts a fractional viewport down to whole pixels, and the page moves.
        assert_eq!(floats[4..8], [0.0, 0.0, 1250.0, 1300.0]);
        assert_eq!(floats[8..12], [0.0, 2.0, 1000.0, 200.0]);
        assert_eq!(floats[12..14], [1000.0, 204.0]);
        assert_eq!(u32::from_ne_bytes(words[18]), 2, "grey, on light paper");
        for (reading, flags) in [(Reading::Dark, 3), (Reading::Sepia, 10)] {
            let look = Look {
                reading,
                ..Look::default()
            };
            let bytes = tile_uniforms(&piece, &frame, look);
            let words = bytes.as_chunks::<4>().0;
            assert_eq!(u32::from_ne_bytes(words[18]), flags);
        }
        let turned = Piece {
            clip: None,
            turn: Turn::new(3),
            ..piece
        };
        let bytes = tile_uniforms(&turned, &frame, Look::default());
        assert_eq!(u32::from_ne_bytes(bytes.as_chunks::<4>().0[18]), 2 + 48);
    }

    #[test]
    fn the_wheel_scrolls_and_with_control_zooms_about_the_cursor() {
        let at = Point::new(10.0, 20.0);
        let notch = mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 };
        let touch = mouse::ScrollDelta::Pixels { x: 3.0, y: 4.0 };
        let (none, shift, control) = (
            keyboard::Modifiers::empty(),
            keyboard::Modifiers::SHIFT,
            keyboard::Modifiers::CTRL,
        );
        let scroll = |delta, modifiers| match pages().wheel(delta, modifiers, at) {
            Message::Scroll { x, y, smooth } => (x, y, smooth),
            other => panic!("{other:?}"),
        };
        assert_eq!(scroll(notch, none), (0.0, 300.0, true));
        assert_eq!(scroll(notch, shift), (300.0, 0.0, true));
        assert_eq!(scroll(touch, none), (-3.0, -4.0, false));
        match pages().wheel(notch, control, at) {
            Message::ZoomBy(factor, at) => {
                assert!((factor - 1.0 / ZOOM_STEP).abs() < 1e-9, "at any speed");
                assert_eq!(at, (20.0, 40.0), "in physical pixels");
            }
            other => panic!("{other:?}"),
        }
    }

    const BOUNDS: Rectangle = Rectangle {
        x: 0.0,
        y: 40.0,
        width: 500.0,
        height: 500.0,
    };

    /// Two links, in logical pixels: at 10 to 60 across and 20 to 30 down, and one below.
    fn with_links() -> Pages {
        let place = |top| Place {
            left: 20.0,
            top,
            width: 100.0,
            height: 20.0,
        };
        let id = |index| LinkId {
            document: DocumentId(1),
            origin: crate::page::Origin::Document,
            page: 3,
            index,
        };
        Pages {
            links: vec![(id(0), place(40.0)), (id(1), place(60.0))],
            window: PixelSize {
                width: 1000,
                height: 1000,
            },
            ..pages()
        }
    }

    enum Do {
        Move(f32, f32),
        Down,
        Right,
        Up,
        Wheel,
        Shift(bool),
        /// The next frame is drawn.
        Frame,
    }

    /// Plays these events and returns what came of them.
    fn messages(events: &[Do]) -> Vec<Message> {
        messages_of(&with_links(), events)
    }

    fn messages_of(pages: &Pages, events: &[Do]) -> Vec<Message> {
        use shader::Program;

        let mut state = State::default();
        let mut at = Point::ORIGIN;
        let mut messages = Vec::new();
        for event in events {
            let event = match event {
                Do::Move(x, y) => {
                    at = Point::new(*x, *y + BOUNDS.y);
                    Event::Mouse(mouse::Event::CursorMoved { position: at })
                }
                Do::Down => Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Do::Right => Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
                Do::Up => Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                Do::Wheel => Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
                }),
                Do::Shift(held) => {
                    let mut modifiers = keyboard::Modifiers::empty();
                    modifiers.set(keyboard::Modifiers::SHIFT, *held);
                    Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers))
                }
                Do::Frame => Event::Window(window::Event::RedrawRequested(Instant::now())),
            };
            let cursor = mouse::Cursor::Available(at);
            let action = pages.update(&mut state, &event, BOUNDS, cursor);
            messages.extend(action.and_then(|action| action.into_inner().0));
        }
        messages
    }

    fn cursor(x: f32, y: f32) -> mouse::Cursor {
        mouse::Cursor::Available(Point::new(x, y + BOUNDS.y))
    }

    /// The same two links, but inferred.
    fn with_inferred(links: bool, appeared: u64) -> Pages {
        let mut pages = with_links();
        for (id, _) in &mut pages.links {
            id.origin = Origin::Index;
        }
        pages.inferred_links = links;
        pages.appeared = appeared;
        pages
    }

    /// References are everywhere in a paper, so selecting text must not become harder.
    #[test]
    fn a_drag_that_begins_on_an_inferred_reference_selects() {
        let pages = with_inferred(true, 0);
        let drag = [Do::Move(20.0, 25.0), Do::Down, Do::Move(90.0, 25.0), Do::Up];
        let sent = messages_of(&pages, &drag);
        assert!(
            matches!(sent[1], Message::SelectFrom { clicks: 1, .. }),
            "{sent:?}"
        );
        assert!(matches!(sent.last(), Some(Message::SelectEnd)), "{sent:?}");
        assert!(!sent.iter().any(|m| matches!(m, Message::Follow(_))));
        // A hand that shakes a little still clicks.
        let click = [Do::Move(20.0, 25.0), Do::Down, Do::Move(22.0, 26.0), Do::Up];
        let sent = messages_of(&pages, &click);
        assert!(matches!(sent.last(), Some(Message::Follow(_))), "{sent:?}");
    }

    /// The heading of a result is text, but for a right click.
    #[test]
    fn a_right_click_on_a_heading_opens_it_and_the_left_button_selects() {
        let mut pages = with_links();
        let whole = Place {
            left: 0.0,
            top: 0.0,
            width: 900.0,
            height: 900.0,
        };
        let id = LinkId {
            origin: Origin::Own,
            ..pages.links[0].0
        };
        pages.own = vec![(id, whole)];
        // Beside the links.
        let click = [Do::Move(300.0, 300.0), Do::Down, Do::Up];
        let sent = messages_of(&pages, &click);
        assert!(matches!(sent[0], Message::SelectFrom { .. }), "{sent:?}");
        let sent = messages_of(&pages, &[Do::Move(300.0, 300.0), Do::Right]);
        assert!(
            matches!(
                sent[..],
                [Message::OpenBox(LinkId {
                    origin: Origin::Own,
                    ..
                })]
            ),
            "{sent:?}"
        );
        // A link in the heading comes first.
        let sent = messages_of(&pages, &[Do::Move(20.0, 25.0), Do::Right]);
        assert!(
            matches!(
                sent.last(),
                Some(Message::OpenBox(LinkId {
                    origin: Origin::Document,
                    ..
                }))
            ),
            "{sent:?}"
        );
        // And where there is nothing, nothing happens.
        pages.own.clear();
        assert!(messages_of(&pages, &[Do::Move(300.0, 300.0), Do::Right]).is_empty());
    }

    /// Without inferred links the page is text there, whatever the previews do.
    #[test]
    fn a_reference_that_cannot_be_clicked_is_text() {
        let pages = with_inferred(false, 0);
        let click = [Do::Move(20.0, 25.0), Do::Down, Do::Up];
        let sent = messages_of(&pages, &click);
        assert!(
            matches!(sent[0], Message::Hover(Some(_))),
            "for its preview"
        );
        assert!(matches!(sent[1], Message::SelectFrom { .. }), "{sent:?}");
        assert!(!sent.iter().any(|m| matches!(m, Message::Follow(_))));
        let (state, at) = (State::default(), cursor(20.0, 25.0));
        use shader::Program;
        let hand = |pages: &Pages| pages.mouse_interaction(&state, BOUNDS, at);
        assert_eq!(hand(&pages), mouse::Interaction::None);
        assert_eq!(hand(&with_inferred(true, 0)), mouse::Interaction::Pointer);
        let mut coloured = with_inferred(false, 0);
        coloured.highlight_links = true;
        assert!(coloured.highlights(None).is_empty());
    }

    /// The index has arrived while the cursor rested: nothing happens until it moves.
    #[test]
    fn a_reference_that_appears_under_the_cursor_waits_for_the_next_movement() {
        let mut state = State::default();
        let at = cursor(20.0, 25.0);
        let mut act = |pages: &Pages, event: Event| {
            use shader::Program;
            let action = pages.update(&mut state, &event, BOUNDS, at);
            let hand = pages.mouse_interaction(&state, BOUNDS, at) == mouse::Interaction::Pointer;
            (action.is_some(), hand)
        };
        let redraw = || Event::Window(window::Event::RedrawRequested(Instant::now()));
        let position = at.position().unwrap();
        let moved = || Event::Mouse(mouse::Event::CursorMoved { position });
        let mut empty = with_inferred(true, 0);
        empty.links.clear();
        act(&empty, moved());
        let pages = with_inferred(true, 1);
        assert_eq!(act(&pages, redraw()), (false, false));
        assert_eq!(act(&pages, moved()), (true, true));
    }

    #[test]
    fn inferred_links_have_a_colour_of_their_own_in_every_reading_mode() {
        for reading in Reading::ALL {
            let coloured = |mut pages: Pages| {
                pages.highlight_links = true;
                pages.look.reading = reading;
                pages.highlights(None)[0].1
            };
            assert_ne!(coloured(with_links()), coloured(with_inferred(true, 0)));
        }
    }

    /// The links that were followed.
    fn followed(events: &[Do]) -> Vec<usize> {
        let messages = messages(events).into_iter();
        let followed = messages.filter_map(|message| match message {
            Message::Follow(id) => Some(id.index),
            _ => None,
        });
        followed.collect()
    }

    /// How text was selected: where it started, with how many clicks and Shift, where the
    /// cursor went, and "end". In physical pixels, of which a logical one has two.
    fn selected(events: &[Do]) -> Vec<String> {
        let messages = messages(events).into_iter();
        let selected = messages.filter_map(|message| match message {
            Message::SelectFrom { at, clicks, extend } => Some(format!(
                "{at:?} {clicks}{}",
                if extend { " more" } else { "" }
            )),
            Message::SelectTo(at) => Some(format!("{at:?}")),
            Message::SelectEnd => Some("end".into()),
            _ => None,
        });
        selected.collect()
    }

    #[test]
    fn dragging_selects_also_from_a_link_and_a_click_on_one_does_not() {
        use Do::{Down, Frame, Move, Shift, Up};

        let beside = [
            Move(200.0, 100.0),
            Down,
            Frame,
            Move(230.0, 90.0),
            Frame,
            Up,
            Move(9.0, 9.0),
        ];
        assert_eq!(
            selected(&beside),
            ["(400.0, 200.0) 1", "(460.0, 180.0)", "end"]
        );
        let from_link = [Move(20.0, 25.0), Down, Move(30.0, 25.0), Frame, Up];
        assert_eq!(
            selected(&from_link),
            ["(40.0, 50.0) 1", "(60.0, 50.0)", "end"]
        );
        assert_eq!(followed(&from_link), []);
        assert_eq!(selected(&[Move(20.0, 25.0), Down, Frame, Up]), [""; 0]);
        // Out of the space for pages and even of the window.
        let outside = [Move(200.0, 100.0), Down, Move(-20.0, -50.0), Up];
        assert_eq!(selected(&outside)[1], "(-40.0, -100.0)");
        let again = [Move(200.0, 100.0), Down, Up, Down, Up, Down, Up];
        let clicks: Vec<String> = selected(&again).into_iter().step_by(2).collect();
        assert_eq!(
            clicks,
            ["(400.0, 200.0) 1", "(400.0, 200.0) 2", "(400.0, 200.0) 3"]
        );
        let shift = [Move(20.0, 25.0), Shift(true), Down, Up];
        assert_eq!(
            selected(&shift),
            ["(40.0, 50.0) 1 more", "end"],
            "also on a link"
        );
    }

    #[test]
    fn a_click_counts_on_release_unless_the_cursor_has_moved_away() {
        use Do::{Down, Move, Up, Wheel};

        assert_eq!(followed(&[Move(20.0, 25.0), Down]), []);
        assert_eq!(followed(&[Move(20.0, 25.0), Down, Up]), [0]);
        assert_eq!(
            followed(&[Move(20.0, 25.0), Down, Move(22.0, 26.0), Up]),
            [0]
        );
        // Dragging, even if it comes back.
        let there_and_back = [
            Move(20.0, 25.0),
            Down,
            Move(40.0, 25.0),
            Move(20.0, 25.0),
            Up,
        ];
        assert_eq!(followed(&there_and_back), []);
        // Onto the next link, and off any link.
        assert_eq!(
            followed(&[Move(20.0, 29.0), Down, Move(20.0, 31.0), Up]),
            []
        );
        assert_eq!(followed(&[Move(11.0, 25.0), Down, Move(9.0, 25.0), Up]), []);
        // Started elsewhere.
        assert_eq!(followed(&[Move(9.0, 25.0), Down, Move(11.0, 25.0), Up]), []);
        // One press is one click, and turning the wheel in between does not matter here:
        // the page moves, so another link or none is under the cursor.
        assert_eq!(followed(&[Move(20.0, 25.0), Down, Wheel, Up, Up]), [0]);
    }

    #[test]
    fn links_are_coloured_only_if_asked_for_and_reported_once_under_the_cursor() {
        use shader::Program;

        let mut pages = with_links();
        let cursor = mouse::Cursor::Available(Point::new(20.0, 65.0));
        assert!(
            pages
                .highlights(pages.link_at(&State::default(), cursor, BOUNDS))
                .is_empty()
        );
        pages.mark = Some((pages.links[0].1, 1.0));
        assert_eq!(pages.highlights(None).len(), 1, "a jump is still marked");
        pages.mark = None;
        pages.highlight_links = true;
        let opacity: Vec<f32> = pages
            .highlights(pages.link_at(&State::default(), cursor, BOUNDS))
            .iter()
            .map(|(_, colour)| colour.a)
            .collect();
        assert!(opacity[0] > 2.0 * opacity[1], "{opacity:?}");
        assert_eq!(
            pages.mouse_interaction(&State::default(), BOUNDS, cursor),
            mouse::Interaction::Pointer
        );

        // Text shows another cursor, but a link comes first.
        pages.text = vec![Place {
            left: 0.0,
            top: 0.0,
            width: 1000.0,
            height: 200.0,
        }];
        let shape = |y| {
            let cursor = mouse::Cursor::Available(Point::new(20.0, y));
            pages.mouse_interaction(&State::default(), BOUNDS, cursor)
        };
        assert_eq!(shape(65.0), mouse::Interaction::Pointer);
        assert_eq!(shape(120.0), mouse::Interaction::Text);
        assert_eq!(shape(300.0), mouse::Interaction::None);

        // The page has moved under a cursor that did not.
        let mut state = State::default();
        let frame = Event::Window(window::Event::RedrawRequested(Instant::now()));
        let mut hover = |cursor| {
            let action = pages.update(&mut state, &frame, BOUNDS, cursor);
            match action.map(Action::into_inner) {
                Some((Some(Message::Hover(link)), ..)) => Some(link.map(|id| id.index)),
                _ => None,
            }
        };
        assert_eq!(hover(cursor), Some(Some(0)));
        assert_eq!(hover(cursor), None);
        assert_eq!(hover(mouse::Cursor::Unavailable), Some(None));
    }

    #[test]
    fn the_shader_is_valid() {
        let mut frontend = wgpu::naga::front::wgsl::Frontend::new();
        let module = frontend
            .parse(include_str!("page.wgsl"))
            .expect("the shader parses");
        let mut validator = wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::empty(),
        );
        validator.validate(&module).expect("the shader validates");
    }
}
