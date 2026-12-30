use std::ops::Range;

use frakreader_model::{PixelSize, Point, Rect, Size};

use crate::{Arrangement, Share, Spread, Tile, Turn};

/// Between pages, below and beside each other, and above the first and below the last, in physical pixels.
const GAP: f64 = 8.0;
/// How far the scale may go, in physical pixels per point.
const SCALE: std::ops::RangeInclusive<f64> = 0.05..=40.0;
/// The largest side of any page at any scale, in pixels. PDFium accepts twice this.
const MAX_SIDE: f64 = 200_000.0;
/// Page sizes are taken to lie in this range, in points, whatever the file says.
const PAGE_SIDE: (f32, f32) = (1.0, 100_000.0);
/// The part of the cache that low-resolution pages may fill ahead of time.
const OVERVIEW_SHARE: usize = 2;
/// With more sharp tiles than this missing in view, a low-resolution page comes first.
const MANY_TILES: usize = 6;

/// How the scale follows the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The page fills the window's width.
    Width,
    /// The whole page is visible.
    Page,
    /// The scale stays as the user set it.
    None,
}

/// A point of the document that does not move when the scale or page sizes change.
#[derive(Clone, Copy, Debug)]
struct Anchor {
    page: usize,
    /// From the top-left corner of the page as it is seen, in points.
    x: f64,
    y: f64,
    /// How far above or below the page the point is, in pixels. Gaps do not scale.
    outside: f64,
}

/// A place in a document, with the zoom. It is exact enough to return to, and plain enough
/// to be saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub page: usize,
    /// The point of the page in the window's top-left corner, in points. If the page is
    /// turned, this is measured on the turned page.
    pub x: f64,
    pub y: f64,
    /// How far the window's top is below that point, in physical pixels. It is negative in
    /// the gap above a page, and after going to a point, which gets some space above it.
    pub below: f64,
    /// Physical pixels per point. If the page is not fitted, this is what the user has chosen. It may be
    /// more than what is seen, see [`View::set_window`].
    pub scale: f64,
    pub fit: Fit,
    /// The window for which the scale was chosen.
    pub window: PixelSize,
    /// How the pages were laid out then.
    pub arrangement: Arrangement,
}

impl Spot {
    /// The same place on a screen with `ratio` times as many pixels.
    pub fn at_density(self, ratio: f64) -> Self {
        let mut window = self.window;
        if self.fit == Fit::None {
            window.width = (f64::from(window.width) * ratio).round() as u32;
            window.height = (f64::from(window.height) * ratio).round() as u32;
        }
        Self {
            scale: self.scale * ratio,
            window,
            ..self
        }
    }
}

/// Where the view is meant to be until the user moves it. Without this, the place would
/// be lost bit by bit while page sizes arrive or the window is being resized.
#[derive(Clone, Copy, Debug)]
struct Aim {
    spot: Spot,
    /// The page that is meant to be seen. At the end of the document another one may fill more of the
    /// window.
    page: usize,
    /// The page that is fitted to the window.
    fitted: usize,
    /// The scale was right for the window it was made for, whatever is known about the
    /// pages now.
    exact: bool,
}

/// A continuous column of pages, or of pairs of them, seen through a window. All lengths are physical pixels
/// unless they say otherwise. 64-bit numbers stay exact in very long documents.
#[derive(Clone, Debug)]
pub struct View {
    /// The size of each page, once known.
    sizes: Vec<Option<Size>>,
    /// Stands in for the sizes that are not known.
    guess: Size,
    arrangement: Arrangement,
    /// The height of all rows of pages above each row, in points, and of all rows.
    above: Vec<f64>,
    /// The width of the widest row without the gaps, and the longest side of any page.
    widest: f64,
    longest: f32,
    window: PixelSize,
    scale: f64,
    fit: Fit,
    /// The page that is fitted: the one that was current when the user asked for it.
    fitted: usize,
    /// The scale that the user has chosen, and the window in which that was. Only used if nothing is
    /// fitted.
    chosen: (f64, PixelSize),
    x: f64,
    y: f64,
    aim: Option<Aim>,
    /// Whether it was moved since it was made, other than by the window or page sizes.
    moved: bool,
    /// Pixels of the screen for each of those that windows are measured in.
    density: f64,
}

/// Where a tile goes in the window, in pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Place {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        (self.left..self.left + self.width).contains(&x)
            && (self.top..self.top + self.height).contains(&y)
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.left < other.left + other.width
            && other.left < self.left + self.width
            && self.top < other.top + other.height
            && other.top < self.top + self.height
    }

    /// The area that both cover.
    pub fn shared(&self, other: &Self) -> f64 {
        let side = |start: f64, length: f64, other: f64, other_length: f64| {
            ((start + length).min(other + other_length) - start.max(other)).max(0.0)
        };
        side(self.left, self.width, other.left, other.width)
            * side(self.top, self.height, other.top, other.height)
    }
}

/// What to draw and what to render for one position of the view.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Empty pages, to be drawn first.
    pub paper: Vec<Place>,
    /// Tiles in the cache, from back to front.
    pub draw: Vec<(Tile, Place)>,
    /// Tiles in the cache that should stay there, besides those drawn.
    pub soon: Vec<Tile>,
    /// Tiles not in the cache, most urgent first.
    pub wanted: Vec<Tile>,
    /// How many of the wanted tiles, from the first, are for what is in view.
    pub urgent: usize,
    /// The same with those that are shown elsewhere.
    pub beside: usize,
    /// Sharp tiles missing in view.
    pub missing: usize,
    /// Sharp tiles in view.
    pub sharp: usize,
    /// Whether part of a page in view has nothing to show, not even at another zoom.
    pub blank: bool,
}

fn sane(size: Size) -> Size {
    let side = |length: f32| {
        if length.is_finite() {
            length.clamp(PAGE_SIDE.0, PAGE_SIDE.1)
        } else {
            PAGE_SIDE.0
        }
    };
    Size {
        width: side(size.width),
        height: side(size.height),
    }
}

fn allowed(scale: f64) -> f64 {
    let scale = if scale.is_finite() { scale } else { 1.0 };
    scale.clamp(*SCALE.start(), *SCALE.end())
}

impl View {
    /// `first` is the size of the first page. The others are assumed to be the same until
    /// [`View::set_sizes`] says otherwise.
    pub fn new(pages: usize, first: Size, window: PixelSize) -> Self {
        let guess = sane(first);
        let mut view = Self {
            sizes: vec![None; pages],
            guess,
            arrangement: Arrangement::default(),
            above: Vec::new(),
            widest: 0.0,
            longest: 0.0,
            window,
            scale: 1.0,
            fit: Fit::Width,
            fitted: 0,
            chosen: (1.0, window),
            x: 0.0,
            y: 0.0,
            aim: None,
            moved: false,
            density: 1.0,
        };
        if let Some(size) = view.sizes.first_mut() {
            *size = Some(guess);
        }
        view.measure();
        view.set_fit(Fit::Width);
        view.y = 0.0;
        view.moved = false;
        view
    }

    /// Whether anything has moved the view or set its zoom, apart from the window.
    pub fn has_moved(&self) -> bool {
        self.moved
    }

    fn measure(&mut self) {
        self.above.clear();
        self.above.push(0.0);
        (self.widest, self.longest) = (0.0, 0.0);
        let mut total = 0.0;
        for row in 0..self.rows() {
            let (mut width, mut height) = (0.0, 0.0_f32);
            for page in self.pages_of(row) {
                let size = self.size(page);
                width += f64::from(size.width);
                height = height.max(size.height);
                self.longest = self.longest.max(size.width).max(size.height);
            }
            total += f64::from(height);
            self.above.push(total);
            self.widest = self.widest.max(width);
        }
    }

    pub fn arrangement(&self) -> Arrangement {
        self.arrangement
    }

    /// Lays the pages out anew. The middle of what is seen of the current page stays where
    /// it is, as far as the edges of the document allow it. A page seen from its top is seen
    /// from its top again, unless it is turned.
    pub fn arrange(&mut self, arrangement: Arrangement) {
        if arrangement == self.arrangement {
            return;
        }
        // At the end of the document the page that was gone to may not be the current one.
        let page = self.aim.map_or(self.current_page(), |aim| aim.page);
        let old = self.arrangement.turn;
        let middle = |start: f64, length: u32, window: u32| {
            (start.max(0.0) + (start + f64::from(length)).min(window.into())) / 2.0
        };
        let (left, top) = (self.left(page) - self.x, self.top(page) - self.y);
        let full = self.pixels(page);
        let at = (
            middle(left, full.width, self.window.width),
            middle(top, full.height, self.window.height),
        );
        let seen = ((at.0 - left) / self.scale, (at.1 - top) / self.scale);
        self.arrangement = arrangement;
        self.measure();
        self.aim = None;
        self.moved = true;
        let scale = self.wanted_scale_for(self.fit, page);
        if top >= 0.0 && arrangement.turn == old {
            let start = Anchor {
                page,
                x: 0.0,
                y: 0.0,
                outside: -self.gap(),
            };
            return self.settle_at(page, scale, start, (0.0, 0.0));
        }
        let size = self.raw_size(page);
        let size = (f64::from(size.width), f64::from(size.height));
        let (x, y) = arrangement.turn.point(old.back(seen, size), size);
        let anchor = Anchor {
            page,
            x,
            y,
            outside: 0.0,
        };
        self.settle_at(page, scale, anchor, at);
    }

    /// Brings a point to a place in the window, and remembers that it is meant to be there.
    fn settle_at(&mut self, page: usize, scale: f64, anchor: Anchor, at: (f64, f64)) {
        self.rescale(scale, anchor, at);
        let (scale, window) = self.zoom();
        self.fitted = page;
        let x = if self.fit == Fit::None {
            anchor.x - at.0 / self.scale
        } else {
            (self.x - self.left(anchor.page)) / self.scale
        };
        self.aim = Some(Aim {
            spot: Spot {
                page: anchor.page,
                x,
                y: anchor.y,
                below: anchor.outside - at.1,
                scale,
                fit: self.fit,
                window,
                arrangement: self.arrangement,
            },
            page,
            fitted: page,
            exact: true,
        });
    }

    fn turn(&self) -> Turn {
        self.arrangement.turn
    }

    fn spread(&self) -> Spread {
        self.arrangement.spread
    }

    fn rows(&self) -> usize {
        self.spread().rows(self.pages())
    }

    fn pages_of(&self, row: usize) -> Range<usize> {
        self.spread().pages_of(row, self.pages())
    }

    pub fn pages(&self) -> usize {
        self.sizes.len()
    }

    /// The size of a page as it is seen.
    pub fn size(&self, page: usize) -> Size {
        self.turn().size(self.raw_size(page))
    }

    /// The size of a page before it is turned, if it is known.
    pub fn known_size(&self, page: usize) -> Option<Size> {
        self.sizes.get(page).copied().flatten()
    }

    /// The size of a page before it is turned.
    fn raw_size(&self, page: usize) -> Size {
        self.sizes
            .get(page)
            .copied()
            .flatten()
            .unwrap_or(self.guess)
    }

    /// Records the sizes of pages from `first` on. What is in view stays where it is.
    pub fn set_sizes(&mut self, first: usize, sizes: &[Size]) {
        let aim = self.aim.unwrap_or(Aim {
            exact: false,
            ..self.here()
        });
        for (known, size) in self.sizes.iter_mut().skip(first).zip(sizes) {
            *known = Some(sane(*size));
        }
        self.measure();
        self.apply(aim);
    }

    /// The scale and the window that it was made for.
    fn zoom(&self) -> (f64, PixelSize) {
        if self.fit == Fit::None {
            self.chosen
        } else {
            (self.scale, self.window)
        }
    }

    fn here(&self) -> Aim {
        let anchor = self.anchor(0.0, 0.0);
        let (scale, window) = self.zoom();
        Aim {
            spot: Spot {
                page: anchor.page,
                x: anchor.x,
                y: anchor.y,
                below: anchor.outside,
                scale,
                fit: self.fit,
                window,
                arrangement: self.arrangement,
            },
            page: self.current_page(),
            fitted: self.fitted,
            exact: true,
        }
    }

    fn apply(&mut self, aim: Aim) {
        let Spot {
            page,
            x,
            mut y,
            below,
            scale,
            fit,
            window,
            arrangement,
        } = aim.spot;
        let same = window == self.window && arrangement == self.arrangement;
        let known = fit != Fit::None && aim.exact && same;
        self.fit = fit;
        self.fitted = if aim.exact {
            self.fitted_in(&aim.spot, aim.fitted)
        } else {
            aim.fitted
        };
        if fit == Fit::None {
            self.chosen = (allowed(scale), window);
        }
        if !aim.exact {
            // It may lie off the page. A page may be up to half a pixel longer than its size.
            y = y.min(f64::from(self.size(page).height) + 1.0 / self.scale);
        }
        let scale = if known {
            scale
        } else {
            self.wanted_scale_for(fit, self.fitted)
        };
        let anchor = Anchor {
            page,
            x,
            y,
            outside: below,
        };
        self.rescale(scale, anchor, (0.0, 0.0));
    }

    /// The page that was fitted when this was the place. It is not a part of that, but the scale says it.
    fn fitted_in(&self, spot: &Spot, likely: usize) -> usize {
        let is_it = |page: &usize| {
            let wanted = self.allowed(self.wanted_scale_in(spot.window, spot.fit, *page));
            (wanted - spot.scale).abs() < 1e-5 * spot.scale
        };
        let all = [likely, spot.page].into_iter().chain(0..self.pages());
        let mut all = all.filter(|_| spot.fit != Fit::None);
        all.find(is_it).unwrap_or(likely)
    }

    /// The place to come back to. It does not change while the window is being resized.
    pub fn spot(&self) -> Spot {
        self.aim.unwrap_or_else(|| self.here()).spot
    }

    /// Returns to a place, with the zoom and the layout it had.
    pub fn restore(&mut self, spot: Spot) {
        self.arrangement = spot.arrangement;
        self.measure();
        self.go_to_spot(spot);
    }

    /// Returns to a place, with the zoom it had. Pages that have been turned since stay so.
    pub fn go_to_spot(&mut self, mut spot: Spot) {
        let (old, new) = (spot.arrangement.turn, self.turn());
        if old != new {
            let page = self.raw_size(spot.page);
            let page = (f64::from(page.width), f64::from(page.height));
            let seen = old.size(self.raw_size(spot.page));
            // The part of the page that filled the upper left of the window.
            let middle = (
                spot.x.max(0.0) + f64::from(seen.width) / 4.0,
                spot.y.max(0.0) + f64::from(seen.height) / 4.0,
            );
            let (_, y) = new.point(old.back(middle, page), page);
            let height = f64::from(self.size(spot.page).height);
            (spot.x, spot.y) = (0.0, (y - height / 4.0).clamp(0.0, height));
        }
        spot.arrangement.turn = new;
        let sane = |x: f64| if x.is_finite() { x } else { 0.0 };
        let spot = Spot {
            page: spot.page.min(self.pages().saturating_sub(1)),
            x: sane(spot.x),
            y: sane(spot.y),
            below: sane(spot.below),
            ..spot
        };
        let aim = Aim {
            spot,
            page: spot.page,
            fitted: spot.page,
            exact: true,
        };
        self.apply(aim);
        self.aim = Some(aim);
        self.moved = true;
    }

    /// Goes to a page, or to a point on it, which will be `space` pixels below the top of
    /// the window. The zoom stays as it is.
    pub fn go_to_point(&mut self, page: usize, point: Option<Point>, space: f64) {
        let page = page.min(self.pages().saturating_sub(1));
        let sane = |x: f32| if x.is_finite() { f64::from(x) } else { 0.0 };
        let mut left = if self.fit == Fit::None {
            self.x
        } else {
            self.middle()
        };
        let (mut y, mut below) = (0.0, -self.gap());
        if let Some(point) = point {
            let size = self.raw_size(page);
            let size = (f64::from(size.width), f64::from(size.height));
            let (across, down) = self.turn().point((sane(point.x), sane(point.y)), size);
            (y, below) = (down.max(0.0), -space);
            // Only if the page is wider than the window. Two columns often are.
            let x = self.left(page) + across * self.scale;
            let half = f64::from(self.window.width) / 2.0;
            if !(left..left + half).contains(&x) {
                left = (x - space).clamp(0.0, self.content_width() - 2.0 * half);
            }
        }
        let (scale, window) = self.zoom();
        let aim = Aim {
            spot: Spot {
                page,
                x: (left - self.left(page)) / self.scale,
                y,
                below,
                scale,
                fit: self.fit,
                window,
                arrangement: self.arrangement,
            },
            page,
            fitted: self.fitted,
            exact: false,
        };
        let anchor = Anchor {
            page,
            x: aim.spot.x,
            y: y.min(f64::from(self.size(page).height)),
            outside: below,
        };
        self.rescale(self.scale, anchor, (0.0, 0.0));
        self.aim = Some(aim);
        self.moved = true;
    }

    /// Like [`View::go_to_point`], to a part of a page.
    pub fn go_to_area(&mut self, page: usize, area: &Rect, space: f64) {
        let seen = self.as_seen(page, area);
        let (x, y) = (seen.left.into(), seen.top.into());
        let corner = self.turn().page_point(x, y, self.raw_size(page));
        self.go_to_point(page, Some(corner), space);
    }

    /// Where a part of a page is on the page as it is turned now.
    pub fn as_seen(&self, page: usize, part: &Rect) -> Rect {
        self.turn().rect(part, self.raw_size(page))
    }

    /// The page at the top of the window, and how far down on it, as it is turned, the
    /// window begins, in points.
    pub fn at_the_top(&self) -> (usize, f32) {
        let anchor = self.anchor(0.0, 0.0);
        (anchor.page, anchor.y as f32)
    }

    /// The page and the height on it, in points, at which reading starts: the target of a
    /// jump, or what is `space` pixels below the top of the window. At the end of the
    /// document a target may be further down than that. On a page that is turned on its side
    /// no height is known, so it is the top.
    pub fn reading_point(&self, space: f64) -> (usize, f64) {
        let (page, x, y) = match self.aim {
            Some(aim) if !aim.exact => (aim.spot.page, aim.spot.x, aim.spot.y),
            _ => {
                let anchor = self.anchor(0.0, space);
                (anchor.page, anchor.x, anchor.y)
            }
        };
        match self.turn().quarters() {
            0 => (page, y),
            2 => (
                page,
                self.turn().page_point(x, y, self.raw_size(page)).y.into(),
            ),
            _ => (page, 0.0),
        }
    }

    /// Between two pages, on whole pixels, as wide on a screen with small ones.
    fn gap(&self) -> f64 {
        (GAP * self.density).round().max(1.0)
    }

    /// Of a new view: how many pixels of the screen are one of those that windows are measured in.
    pub fn set_density(&mut self, density: f64) {
        self.density = density;
        // The page may have less room now.
        self.set_fit(self.fit);
        (self.y, self.moved) = (0.0, false);
    }

    /// The screen now has `ratio` times as many pixels.
    pub fn change_density(&mut self, ratio: f64) {
        self.density *= ratio;
        let mut aim = self.aim.unwrap_or_else(|| self.here());
        aim.spot = aim.spot.at_density(ratio);
        self.apply(aim);
        self.aim = Some(aim);
    }

    pub fn window(&self) -> PixelSize {
        self.window
    }

    /// Also when a side of the app opens or closes. A page that is fitted stays so. With a zoom chosen
    /// by hand, what was seen across the page then stays in view: if there is too little room for it, the
    /// page gets smaller, and as large as before once there is.
    pub fn set_window(&mut self, window: PixelSize) {
        let aim = self.aim.unwrap_or_else(|| self.here());
        self.window = window;
        self.apply(aim);
        self.aim = Some(aim);
    }

    /// Physical pixels per point.
    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// Fits the current page to the window, now and whenever the window changes. What the user sees later
    /// has no part in it: the zoom stays until the user asks again.
    pub fn set_fit(&mut self, fit: Fit) {
        let page = self.current_page();
        let mut anchor = self.anchor(0.0, 0.0);
        if fit == Fit::Page {
            // The page is to be seen whole, so show it from its top.
            anchor = Anchor {
                page,
                x: 0.0,
                y: 0.0,
                outside: -self.gap(),
            };
        }
        self.aim = None;
        self.moved = true;
        if fit == Fit::None {
            // It stays as it is.
            self.chosen = self.zoom();
        }
        (self.fit, self.fitted) = (fit, page);
        self.rescale(self.wanted_scale_for(fit, page), anchor, (0.0, 0.0));
        if fit != Fit::None {
            // Also if a wider page is in view above it.
            self.x = self.middle();
            self.clamp();
        }
    }

    fn wanted_scale_for(&self, fit: Fit, page: usize) -> f64 {
        self.wanted_scale_in(self.window, fit, page)
    }

    fn wanted_scale_in(&self, own: PixelSize, fit: Fit, page: usize) -> f64 {
        let mut size = self.size(page);
        let mut gap = 0.0;
        if self.spread().has_pairs() {
            // One that stands alone gets the size it would have in a pair.
            let row = self.pages_of(self.spread().row_of(page));
            let mut pair = row.map(|page| self.size(page));
            let (first, second) = (pair.next().unwrap_or(size), pair.next());
            let second = second.unwrap_or(first);
            size.width = first.width + second.width;
            size.height = first.height.max(second.height);
            gap = self.gap();
        }
        let across = |window: PixelSize| (f64::from(window.width) - gap).max(1.0);
        let width = across(own) / f64::from(size.width);
        let height = (f64::from(own.height) - 2.0 * self.gap()) / f64::from(size.height);
        match fit {
            Fit::Width => width,
            Fit::Page => width.min(height),
            Fit::None => {
                let (scale, window) = self.chosen;
                // On another screen a window may be a pixel narrower, for nothing but rounding.
                if own.width + 1 >= window.width {
                    return scale;
                }
                let seen = (f64::from(size.width) * scale).min(across(window));
                scale * (across(own) / seen).min(1.0)
            }
        }
    }

    /// Sets the scale. The point of the document at `x`, `y` in the window stays there.
    pub fn zoom_to(&mut self, scale: f64, x: f64, y: f64) {
        self.aim = None;
        self.moved = true;
        self.fit = Fit::None;
        self.rescale(scale, self.anchor(x, y), (x, y));
        self.chosen = (self.scale, self.window);
    }

    fn rescale(&mut self, scale: f64, anchor: Anchor, at: (f64, f64)) {
        self.scale = self.allowed(scale);
        self.x = self.left(anchor.page) + anchor.x * self.scale - at.0;
        if self.fit != Fit::None {
            // What was free beside it is none of its own.
            let row = self.pages_of(self.spread().row_of(anchor.page));
            let (left, right) = self.ends_of(row);
            let window = f64::from(self.window.width);
            self.x = if right - left <= window + 1.0 {
                self.middle()
            } else {
                self.x.clamp(left, right - window)
            };
        }
        self.y = self.top(anchor.page) + anchor.y * self.scale + anchor.outside - at.1;
        self.clamp();
    }

    /// The same scale, but none at which a page is too large to be drawn.
    fn allowed(&self, scale: f64) -> f64 {
        allowed(scale).min(MAX_SIDE / f64::from(self.longest.max(1.0)))
    }

    /// Where the middle of all rows is in the middle of the window.
    fn middle(&self) -> f64 {
        ((self.content_width() - f64::from(self.window.width)) / 2.0).round()
    }

    fn clamp(&mut self) {
        self.y = self.y.clamp(0.0, self.max_y());
        let (least, most) = self.sideways();
        self.x = self.x.clamp(least, most);
    }

    /// Where the leftmost of these pages begins, and the rightmost one ends.
    fn ends_of(&self, pages: Range<usize>) -> (f64, f64) {
        let left = pages.clone().map(|page| self.left(page));
        let right = pages.map(|page| self.left(page) + f64::from(self.pixels(page).width));
        (left.fold(f64::MAX, f64::min), right.fold(0.0, f64::max))
    }

    /// How far the window can be moved to the side. If pages are fitted, only as far as those in view
    /// reach. Another page may be wider, and beside the narrower ones is nothing to see.
    fn sideways(&self) -> (f64, f64) {
        let window = f64::from(self.window.width);
        let all = (0.0, self.content_width() - window);
        if self.fit == Fit::None {
            return all;
        }
        let seen = self.pages_between(self.y, self.y + f64::from(self.window.height));
        let (left, right) = self.ends_of(seen);
        if right - left <= window + 1.0 {
            return (self.middle(), self.middle());
        }
        (left.max(0.0), (right - window).min(all.1))
    }

    fn anchor(&self, x: f64, y: f64) -> Anchor {
        let (x, y) = (self.x + x, self.y + y);
        let mut row = self.row_at(y);
        if row + 1 < self.rows() && y >= self.end_of(row) {
            row += 1; // in the gap above it
        }
        let page = self.page_beside(row, x);
        let on_page = y.clamp(self.top(page), self.bottom(page));
        Anchor {
            page,
            x: (x - self.left(page)) / self.scale,
            y: (on_page - self.top(page)) / self.scale,
            outside: y - on_page,
        }
    }

    /// The page of a row that is closest to this distance from the left of the document.
    fn page_beside(&self, row: usize, x: f64) -> usize {
        let pages = self.pages_of(row);
        let second = pages.start + 1;
        if pages.contains(&second) && x >= self.left(second) - self.gap() / 2.0 {
            second
        } else {
            pages.start
        }
    }

    /// The bottom edge of the longest page of a row.
    fn end_of(&self, row: usize) -> f64 {
        let ends = self.pages_of(row).map(|page| self.bottom(page));
        ends.fold(0.0, f64::max)
    }

    /// The bottom edge of a page, from the top of the document.
    fn bottom(&self, page: usize) -> f64 {
        self.top(page) + f64::from(self.pixels(page).height)
    }

    /// The size of a page as it is seen, in whole pixels.
    fn pixels(&self, page: usize) -> PixelSize {
        self.turn().pixels(self.raw_pixels(page))
    }

    /// The same before it is turned, which is how it is rendered.
    fn raw_pixels(&self, page: usize) -> PixelSize {
        Tile::whole(self.raw_size(page), self.scale)
    }

    /// The top edge of a page, from the top of the document. A whole number.
    fn top(&self, page: usize) -> f64 {
        self.top_of(self.spread().row_of(page))
    }

    fn top_of(&self, row: usize) -> f64 {
        let above = self.above.get(row).or(self.above.last());
        (above.copied().unwrap_or(0.0) * self.scale).round() + self.gap() * (row as f64 + 1.0)
    }

    /// The left edge of a page. Rows are centred. A whole number.
    fn left(&self, page: usize) -> f64 {
        let row = self.pages_of(self.spread().row_of(page));
        let gaps = self.gap() * row.len().saturating_sub(1) as f64;
        let wide = |page| f64::from(self.pixels(page).width);
        let width = row.clone().map(wide).sum::<f64>() + gaps;
        let before = if page > row.start {
            wide(row.start) + self.gap()
        } else {
            0.0
        };
        ((self.content_width() - width) / 2.0).round() + before
    }

    fn content_width(&self) -> f64 {
        let window = f64::from(self.window.width);
        let widest = (self.widest * self.scale).round();
        if !self.spread().has_pairs() {
            return widest.max(window);
        }
        // Each page of a fitted pair may be rounded up, which is no reason to scroll.
        let widest = widest + self.gap();
        if widest <= window + 1.0 {
            window
        } else {
            widest
        }
    }

    /// The height of the document.
    pub fn height(&self) -> f64 {
        self.top_of(self.rows())
    }

    pub fn y(&self) -> f64 {
        self.y
    }

    pub fn x(&self) -> f64 {
        self.x
    }

    /// How far to the left and to the right one can scroll now.
    pub fn min_x(&self) -> f64 {
        self.sideways().0
    }

    pub fn max_x(&self) -> f64 {
        self.sideways().1
    }

    pub fn max_y(&self) -> f64 {
        (self.height() - f64::from(self.window.height)).max(0.0)
    }

    /// The last row that starts at or above this height of the document.
    fn row_at(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, self.rows());
        while low < high {
            let middle = low + (high - low) / 2;
            if self.top_of(middle) <= y {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low.saturating_sub(1)
    }

    fn pages_between(&self, top: f64, bottom: f64) -> Range<usize> {
        if self.pages() == 0 || bottom <= top {
            return 0..0;
        }
        self.pages_of(self.row_at(top)).start..self.pages_of(self.row_at(bottom)).end
    }

    /// The first page that is seen whole or fills the window, or the one closest to that.
    pub fn current_page(&self) -> usize {
        let window = f64::from(self.window.height);
        let bottom = self.y + window;
        let mut best = (0.0, self.pages_of(self.row_at(self.y)).start);
        for page in self.pages_between(self.y, bottom) {
            let (top, end) = (self.top(page), self.bottom(page));
            let seen = end.min(bottom) - top.max(self.y);
            let share = seen / (end - top).min(window);
            // A pixel more is only rounding.
            if share > best.0 + 0.002 {
                best = (share, page);
            }
        }
        best.1
    }

    pub fn scroll_by(&mut self, x: f64, y: f64) {
        self.x += x;
        self.scroll_to(self.y + y);
    }

    pub fn scroll_to(&mut self, y: f64) {
        self.aim = None;
        self.moved = true;
        self.y = y;
        self.clamp();
    }

    /// This page and the one to the right of it, if there is one.
    pub fn row_from(&self, page: usize) -> Range<usize> {
        page..self.pages_of(self.spread().row_of(page)).end
    }

    /// The first page of the row after the one with the current page, or before it.
    pub fn next_row(&self, forward: bool) -> usize {
        let row = self.spread().row_of(self.current_page());
        let row = if forward {
            (row + 1).min(self.rows().saturating_sub(1))
        } else {
            row.saturating_sub(1)
        };
        self.pages_of(row).start
    }

    pub fn go_to(&mut self, page: usize) {
        self.go_to_point(page, None, 0.0);
    }

    /// The pages of which a part is in view.
    pub fn pages_in_view(&self) -> Range<usize> {
        let top = self.y.round();
        let pages = self.pages_between(top, top + f64::from(self.window.height));
        let gone = |page: &usize| self.end_of(self.spread().row_of(*page)) <= top;
        pages.start + pages.clone().take_while(gone).count()..pages.end
    }

    /// Where a part of a page is in the window, if any of it is in view.
    pub fn place_of(&self, page: usize, part: &Rect) -> Option<Place> {
        let place = self.place_from_window(page, part);
        let window = Place {
            left: 0.0,
            top: 0.0,
            width: f64::from(self.window.width),
            height: f64::from(self.window.height),
        };
        place.overlaps(&window).then_some(place)
    }

    /// The same for something that may be out of view.
    pub fn place_from_window(&self, page: usize, part: &Rect) -> Place {
        let part = &self.as_seen(page, part);
        let (size, full) = (self.size(page), self.pixels(page));
        let across = f64::from(full.width) / f64::from(size.width);
        let down = f64::from(full.height) / f64::from(size.height);
        let left = self.left(page) - self.x.round();
        let top = self.top(page) - self.y.round();
        Place {
            left: left + f64::from(part.left) * across,
            top: top + f64::from(part.top) * down,
            width: f64::from(part.right - part.left) * across,
            height: f64::from(part.bottom - part.top) * down,
        }
    }

    /// Where a whole page is in the window, if any of it is in view.
    pub fn place_of_page(&self, page: usize) -> Option<Place> {
        self.place_of(page, &self.whole(page))
    }

    /// The same for a page that may be out of view. Nothing if there is no such page.
    pub fn whole_page_from_window(&self, page: usize) -> Option<Place> {
        (page < self.pages()).then(|| self.place_from_window(page, &self.whole(page)))
    }

    fn whole(&self, page: usize) -> Rect {
        let size = self.raw_size(page);
        Rect {
            right: size.width,
            bottom: size.height,
            ..Rect::default()
        }
    }

    /// The page at a point of the window, or the closest one, and the point on it. That may
    /// lie off the page.
    pub fn point_at(&self, x: f64, y: f64) -> Option<(usize, Point)> {
        let (x, y) = (self.x.round() + x, self.y.round() + y);
        let mut row = self.row_at(y);
        if row + 1 < self.rows() && self.top_of(row + 1) - y < y - self.end_of(row) {
            row += 1;
        }
        let page = self.page_beside(row, x);
        self.sizes.get(page)?;
        let (size, full) = (self.size(page), self.pixels(page));
        let across = f64::from(size.width) / f64::from(full.width);
        let down = f64::from(size.height) / f64::from(full.height);
        let (x, y) = ((x - self.left(page)) * across, (y - self.top(page)) * down);
        Some((page, self.turn().page_point(x, y, self.raw_size(page))))
    }

    /// The tiles of a page that show between two heights of the document.
    fn tiles(&self, page: usize, top: f64, bottom: f64) -> impl Iterator<Item = Tile> + use<> {
        let seen = self.pixels(page);
        let part = |from: f64, to: f64, side: u32| {
            let cut = |at: f64| at.clamp(0.0, f64::from(side));
            cut(from.floor()) as u32..cut(to.ceil()) as u32
        };
        let (page_left, page_top) = (self.left(page), self.top(page));
        let x = self.x.round() - page_left;
        let columns = part(x, x + f64::from(self.window.width), seen.width);
        let rows = part(top - page_top, bottom - page_top, seen.height);
        // The same part of the page before it is turned.
        let full = self.raw_pixels(page);
        let mirrored = |range: Range<u32>, side: u32| side - range.end..side - range.start;
        let (columns, rows) = match self.turn().quarters() {
            0 => (columns, rows),
            1 => (rows, mirrored(columns, full.height)),
            2 => (mirrored(columns, full.width), mirrored(rows, full.height)),
            _ => (mirrored(rows, full.width), columns),
        };
        Tile::covering(page, full, columns, rows)
    }

    /// Where a tile goes in the window. One made for another scale is stretched. Edges are
    /// on whole pixels, so that text is not blurred and neighbours leave no seam.
    fn place(&self, tile: &Tile) -> Place {
        let full = self.raw_pixels(tile.page);
        let left = self.left(tile.page) - self.x.round();
        let top = self.top(tile.page) - self.y.round();
        let page = (f64::from(full.width), f64::from(full.height));
        let edge = |at: u32, side: u32, side_now: u32| {
            (f64::from(at) * f64::from(side_now) / f64::from(side)).round()
        };
        let x = |at| edge(at, tile.full.width, full.width);
        let y = |at| edge(at, tile.full.height, full.height);
        let area = tile.area;
        let corner = |across, down| self.turn().point((x(across), y(down)), page);
        let a = corner(area.left, area.top);
        let b = corner(area.left + area.width, area.top + area.height);
        Place {
            left: left + a.0.min(b.0),
            top: top + a.1.min(b.1),
            width: (a.0 - b.0).abs(),
            height: (a.1 - b.1).abs(),
        }
    }

    /// The low-resolution picture of a page.
    pub fn overview(&self, page: usize) -> Tile {
        Tile::overview(page, self.raw_size(page))
    }

    /// Decides what to draw from the cache and what to render next. Pages for which
    /// `broken` holds are left empty.
    ///
    /// `beside` are tiles that are shown elsewhere, such as small pages. They come after what
    /// is in view, and take their share of the cache.
    ///
    /// Tiles are only asked for in advance while they fit into the cache. Otherwise they
    /// would push each other out and be rendered for ever.
    pub fn plan<V>(
        &self,
        cache: &Share<V>,
        broken: impl Fn(usize) -> bool,
        beside: &[Tile],
    ) -> Plan {
        let mut plan = Plan::default();
        if self.window.width == 0 || self.window.height == 0 {
            return plan;
        }
        let height = f64::from(self.window.height);
        let (top, bottom) = (self.y.round(), self.y.round() + height);
        let ready = |page: &usize| self.sizes[*page].is_some() && !broken(*page);
        let mut bytes = 0;

        for page in self.pages_between(top, bottom) {
            let mut sharp = Vec::new();
            let mut missing = Vec::new();
            for tile in self.tiles(page, top, bottom) {
                if cache.has(&tile) {
                    sharp.push((tile, self.place(&tile)));
                } else {
                    missing.push((tile, self.place(&tile)));
                }
                bytes += cache.cost(&tile);
            }
            // From top to bottom also on a turned page.
            missing.sort_by(|(_, a), (_, b)| a.top.total_cmp(&b.top));
            if !missing.is_empty() {
                plan.paper.push(self.place(&Tile {
                    page,
                    full: self.raw_pixels(page),
                    area: self.raw_pixels(page).all(),
                }));
                let stand_ins = self.stand_ins(cache, page, &missing);
                plan.blank |= missing
                    .iter()
                    .any(|(_, gap)| !stand_ins.iter().any(|(_, place)| place.overlaps(gap)));
                plan.draw.extend(stand_ins);
            }
            plan.sharp += sharp.len();
            plan.missing += missing.len();
            plan.draw.extend(sharp);
            if ready(&page) {
                plan.wanted.extend(missing.iter().map(|(tile, _)| *tile));
            }
        }

        // With much to draw, show the whole page soon, right after the first sharp tile.
        if plan.wanted.len() > MANY_TILES {
            let pages = self.pages_between(top, bottom).filter(ready);
            let overviews = pages.map(|page| Tile::overview(page, self.raw_size(page)));
            let overviews: Vec<Tile> = overviews.filter(|t| !cache.has(t)).collect();
            plan.wanted.splice(1..1, overviews);
        }
        plan.urgent = plan.wanted.len();
        for tile in beside.iter().filter(|tile| ready(&tile.page)) {
            bytes += cache.cost(tile);
            if !cache.has(tile) && !plan.wanted.contains(tile) {
                plan.wanted.push(*tile);
            }
        }
        plan.beside = plan.wanted.len();

        let mut soon = |tile: Tile, budget: usize, bytes: &mut usize| {
            let after = *bytes + cache.cost(&tile);
            if after > budget {
                return false;
            }
            *bytes = after;
            if cache.has(&tile) {
                plan.soon.push(tile);
            } else if !plan.wanted.contains(&tile) {
                plan.wanted.push(tile);
            }
            true
        };

        // The next screen, then the previous one.
        let overviews = cache.limit() / OVERVIEW_SHARE;
        let tiles_budget = cache.limit() - overviews;
        'screens: for (top, bottom) in [(bottom, bottom + height), (top - height, top)] {
            for page in self.pages_between(top, bottom).filter(ready) {
                for tile in self.tiles(page, top, bottom) {
                    if !soon(tile, tiles_budget, &mut bytes) {
                        break 'screens;
                    }
                }
            }
        }

        // Low-resolution pages, nearest first, so that any jump shows something at once.
        // Tiles in view may have taken more than their share already.
        let here = self.current_page();
        let left = cache.limit().saturating_sub(bytes).min(overviews);
        let mut used = 0;
        for distance in 0..self.pages() {
            let after = here.checked_add(distance).filter(|p| *p < self.pages());
            let before = here.checked_sub(distance).filter(|_| distance > 0);
            for page in after.into_iter().chain(before).filter(ready) {
                if !soon(Tile::overview(page, self.raw_size(page)), left, &mut used) {
                    return plan;
                }
            }
        }
        plan
    }

    /// Tiles to show in place of the `missing` ones: those of the same page at another
    /// scale. Each gap is filled from the closest scale that covers all of it. If there is
    /// none, everything that overlaps it is shown.
    fn stand_ins<V>(
        &self,
        cache: &Share<V>,
        page: usize,
        missing: &[(Tile, Place)],
    ) -> Vec<(Tile, Place)> {
        let full = self.raw_pixels(page);
        let distance = |tile: &Tile| {
            let ratio = f64::from(tile.full.width) / f64::from(full.width);
            ratio.ln().abs()
        };
        // From the closest scale to the furthest, tiles of one scale together.
        let mut others: Vec<(Tile, Place)> = cache
            .of_page(page)
            .filter(|tile| tile.full != full)
            .map(|tile| (*tile, self.place(tile)))
            .collect();
        others.sort_by(|(a, _), (b, _)| {
            let size = |tile: &Tile| (tile.full.width, tile.full.height);
            let by_distance = distance(a).total_cmp(&distance(b));
            by_distance.then_with(|| size(a).cmp(&size(b)))
        });

        let mut used = vec![false; others.len()];
        for (_, gap) in missing {
            let mut start = 0;
            let mut covered = false;
            for scale in others.chunk_by(|(a, _), (b, _)| a.full == b.full) {
                // Tiles of one scale do not overlap, so their shares add up.
                let filled: f64 = scale.iter().map(|(_, place)| place.shared(gap)).sum();
                if filled >= gap.width * gap.height {
                    let used = used[start..].iter_mut();
                    for (used, (_, place)) in used.zip(scale) {
                        *used |= place.overlaps(gap);
                    }
                    covered = true;
                    break;
                }
                start += scale.len();
            }
            if !covered {
                for (used, (_, place)) in used.iter_mut().zip(&others) {
                    *used |= place.overlaps(gap);
                }
            }
        }
        let shown = others.into_iter().zip(used).filter(|(_, used)| *used);
        let mut shown: Vec<_> = shown.map(|(tile, _)| tile).collect();
        shown.reverse(); // the closest scale in front
        shown
    }
}

#[cfg(test)]
mod tests {
    use frakreader_model::PixelFormat;

    use super::*;
    use crate::{DocumentId, TileCache};

    const A4: Size = Size {
        width: 595.0,
        height: 842.0,
    };
    const WINDOW: PixelSize = PixelSize {
        width: 986,
        height: 1000,
    };
    const MB: usize = 1_000_000;

    const PAPER: DocumentId = DocumentId(1);

    /// What a cache has of the paper, which may take up all of it.
    fn all<V>(cache: &TileCache<V>) -> Share<'_, V> {
        cache.share(PAPER, cache.limit())
    }

    fn keep<'a>(
        cache: &mut TileCache<()>,
        visible: impl Iterator<Item = &'a Tile>,
        soon: &'a [Tile],
    ) {
        let mine = |tile| (PAPER, tile);
        cache.keep(visible.map(mine), soon.iter().map(mine));
    }

    fn view(pages: usize) -> View {
        let mut view = View::new(pages, A4, WINDOW);
        view.set_sizes(0, &vec![A4; pages]);
        view
    }

    /// Pretends to render everything that is wanted, as the app does, until nothing is.
    /// Returns how many tiles that took.
    fn settle(view: &View, cache: &mut TileCache<()>, format: PixelFormat) -> usize {
        for rendered in 0..5000 {
            let plan = view.plan(&all(cache), |_| false, &[]);
            keep(cache, plan.draw.iter().map(|(tile, _)| tile), &plan.soon);
            let Some(tile) = plan.wanted.first() else {
                return rendered;
            };
            cache.insert(PAPER, *tile, (), format);
        }
        panic!("rendering never ends");
    }

    #[test]
    fn a_new_document_fits_the_width_and_starts_at_the_top() {
        let view = view(3);
        assert_eq!(view.pixels(0).width, 986);
        assert_eq!((view.y(), view.current_page()), (0.0, 0));
        assert_eq!(view.max_x(), 0.0);
    }

    #[test]
    fn the_point_under_the_cursor_stays_put() {
        let mut view = view(20);
        view.go_to(7);
        view.scroll_by(0.0, 300.0);
        let (x, y) = (700.0, 420.0);
        let before = view.anchor(x, y);
        for scale in [3.0, 9.5, 1.2, 0.4, 2.0] {
            view.zoom_to(scale, x, y);
            // At a small scale the page is centred, which only moves it sideways.
            let after = view.anchor(x, y);
            assert_eq!(before.page, after.page);
            assert!((before.y - after.y).abs() < 1.0, "{before:?} {after:?}");
            if scale > 2.0 {
                assert!((before.x - after.x).abs() < 1.0, "{before:?} {after:?}");
            }
        }
    }

    #[test]
    fn late_page_sizes_do_not_move_what_is_in_view() {
        let mut view = View::new(100, A4, WINDOW);
        view.go_to(50);
        view.scroll_by(0.0, 123.0);
        let before = view.anchor(0.0, 0.0);
        let wide = Size {
            width: 842.0,
            height: 595.0,
        };
        view.set_sizes(1, &[wide; 40]);
        let after = view.anchor(0.0, 0.0);
        assert_eq!((before.page, 50), (after.page, 50));
        assert!((before.y - after.y).abs() < 1.0, "{before:?} {after:?}");
    }

    /// After a jump the top of the window is in the gap above the page. That page must
    /// stay, not the end of the one before it.
    #[test]
    fn a_page_just_jumped_to_stays_when_sizes_or_the_window_change() {
        let mut view = View::new(100, A4, WINDOW);
        view.go_to(50);
        let distance = |view: &View| view.top(50) - view.y();
        assert_eq!(distance(&view), GAP);
        let wide = Size {
            width: 842.0,
            height: 595.0,
        };
        view.set_sizes(1, &[wide; 60]);
        assert_eq!(distance(&view), GAP);
        view.set_window(PixelSize {
            width: 700,
            height: 500,
        });
        assert_eq!(distance(&view), GAP);
        view.go_to(0);
        assert_eq!(view.y(), 0.0);
    }

    const LANDSCAPE: Size = Size {
        width: 842.0,
        height: 595.0,
    };

    fn exactly(view: &View) -> (f64, f64, f64) {
        (view.x, view.y, view.scale)
    }

    #[test]
    fn going_back_returns_to_the_exact_place() {
        let mut view = view(40);
        view.set_sizes(3, &[LANDSCAPE; 5]);
        let mut places = Vec::new();
        for (page, scale, x, y) in [
            (3, None, 0.0, 100.3),
            (7, Some(3.7), 212.5, 57.25),
            (39, None, 0.0, 1e9),
            (0, Some(0.2), 0.0, 0.0),
            (20, Some(9.0), 900.0, -300.0),
        ] {
            match scale {
                Some(scale) => view.zoom_to(scale, 10.0, 20.0),
                None => view.set_fit(Fit::Width),
            }
            view.go_to(page);
            view.scroll_by(x, y);
            places.push((view.spot(), exactly(&view), view.fit()));
        }
        for (spot, (x, y, scale), fit) in places.iter().rev() {
            view.go_to_spot(*spot);
            let now = exactly(&view);
            assert!(
                (now.0 - x).abs() < 1e-6 && (now.1 - y).abs() < 1e-6,
                "{spot:?}"
            );
            assert_eq!((now.2, view.fit()), (*scale, *fit));
        }
    }

    /// The sidebar is dragged wider and back, one pixel at a time. At the end of the
    /// document a smaller scale leaves nothing to scroll to, and the place must survive.
    #[test]
    fn resizing_and_back_loses_nothing() {
        for (page, fit) in [
            (5, Fit::Width),
            (9, Fit::Width),
            (9, Fit::Page),
            (9, Fit::None),
        ] {
            let mut view = view(10);
            view.go_to(page);
            view.set_fit(fit);
            view.scroll_by(0.0, 333.3);
            let before = exactly(&view);
            let widths = (300..986).rev().chain(300..=986);
            for width in widths {
                view.set_window(PixelSize { width, ..WINDOW });
            }
            let after = exactly(&view);
            assert!((before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");
            assert!((before.2 - after.2).abs() < 1e-9, "{before:?} {after:?}");
        }
    }

    /// An article with a cover that is wider than its pages, as JSTOR makes them.
    fn with_a_wide_cover() -> View {
        let size = |width, height| Size { width, height };
        let mut view = View::new(44, size(612.0, 800.0), WINDOW);
        view.set_sizes(1, &[size(444.6, 675.7); 43]);
        view
    }

    /// How much is free at the left of a page. It is as much at the right.
    fn assert_centred(view: &View, page: usize, what: &str) -> f64 {
        let (window, width) = (view.window().width, view.pixels(page).width);
        let left = view.left(page) - view.x();
        let right = f64::from(window) - left - f64::from(width);
        assert!((left - right).abs() <= 2.0, "{what}: {left} {right}");
        left
    }

    /// Whether a page fills the width of the window, or can be seen whole in it.
    fn assert_fits(view: &View, page: usize, what: &str) {
        let left = assert_centred(view, page, what);
        match view.fit() {
            Fit::Width => assert!(left.abs() <= 1.0, "{what}: {left}"),
            _ => assert!(left >= -1.0, "{what}: {left}"),
        }
    }

    /// The page that is current when the user asks for it is fitted, and no other one: neither scrolling
    /// nor a jump changes the zoom.
    #[test]
    fn a_page_is_fitted_only_when_the_user_asks() {
        for fit in [Fit::Width, Fit::Page] {
            let mut view = with_a_wide_cover();
            view.set_fit(fit);
            let of_cover = view.scale();
            for y in [500.0, 3000.0, 30000.0] {
                view.scroll_to(y);
                assert_eq!(view.scale(), of_cover);
            }
            for page in [20, 0, 39] {
                view.go_to(page);
                assert_eq!(view.scale(), of_cover, "{fit:?}, to {page}");
                assert_centred(&view, page, "gone to");
            }
            view.set_fit(fit);
            assert!(view.scale() > of_cover);
            assert_fits(&view, 39, "asked for");
            let of_page = view.scale();
            view.go_to_point(30, Some(Point { x: 400.0, y: 300.0 }), 50.0);
            assert_eq!(view.scale(), of_page);
            assert_fits(&view, 30, "as wide");
            // Nothing is beside it that one could scroll to.
            view.scroll_by(200.0, 0.0);
            assert_fits(&view, 30, "scrolled");
            assert!(view.max_x() - view.min_x() <= 1.0);
            // The cover is too wide then, and can be seen whole.
            view.go_to(0);
            assert_eq!(view.scale(), of_page);
            let wide = f64::from(view.pixels(0).width) > f64::from(view.window().width) + 1.0;
            assert_eq!(view.max_x() > view.min_x() + 1.0, wide, "{fit:?}");
            view.set_fit(fit);
            assert_eq!(view.scale(), of_cover);
            assert_fits(&view, 0, "asked for again");
        }
    }

    /// The end of the cover is still in view above the page that is asked for.
    #[test]
    fn the_current_page_is_fitted_though_a_wider_one_is_in_view() {
        let mut view = with_a_wide_cover();
        view.scroll_to(view.top(1) - 150.0);
        assert_eq!(view.current_page(), 1);
        view.set_fit(Fit::Width);
        assert_fits(&view, 1, "with the cover");
    }

    /// A side of the app opens, gets wider and closes. What was fitted before is fitted again, whatever
    /// page is seen by now, and none is shifted.
    #[test]
    fn what_was_fitted_follows_the_window() {
        let full = WINDOW.width;
        let widths = [full - 300, full - 301, full - 420, full, full + 90, full];
        for fit in [Fit::Width, Fit::Page] {
            let mut view = with_a_wide_cover();
            view.set_fit(fit);
            view.scroll_to(view.top(39) + 100.0);
            let mut on_cover = with_a_wide_cover();
            on_cover.set_fit(fit);
            for width in widths {
                let scale = across(&mut view, width);
                assert!(
                    (scale - across(&mut on_cover, width)).abs() < 1e-9,
                    "{fit:?}, {width}"
                );
                assert_centred(&view, 39, &format!("{fit:?}, {width}"));
            }
            view.set_fit(fit);
            for width in widths {
                across(&mut view, width);
                assert_fits(&view, 39, &format!("{fit:?}, {width}"));
            }
            // Also where it is taken up again: later, or in another window.
            view.scroll_to(300.0);
            let spot = view.spot();
            let mut later = with_a_wide_cover();
            later.restore(spot);
            for width in widths {
                let scale = across(&mut view, width);
                assert!(
                    (across(&mut later, width) - scale).abs() < 1e-9,
                    "{fit:?}, {width}"
                );
            }
        }
    }

    fn across(view: &mut View, width: u32) -> f64 {
        view.set_window(PixelSize { width, ..WINDOW });
        view.scale()
    }

    /// How much of a page that is seen in the middle of the window, in points: from where to where.
    fn seen_across(view: &View) -> (f64, f64) {
        let left = view.left(3) - view.x();
        let right = f64::from(view.window().width);
        let end = f64::from(view.size(3).width);
        let point = |x: f64| ((x - left) / view.scale()).clamp(0.0, end);
        (point(0.0), point(right))
    }

    /// A panel opens beside the pages, and closes.
    #[test]
    fn what_was_seen_across_with_a_zoom_chosen_by_hand_stays_in_view() {
        let full = f64::from(WINDOW.width) / f64::from(A4.width);
        for part in [0.95, 1.05, 2.0] {
            let mut view = view(10);
            view.go_to(3);
            view.zoom_to(full * part, 300.0, 200.0);
            view.scroll_by(40.0, 0.0);
            let (scale, before, seen) = (view.scale(), exactly(&view), seen_across(&view));
            let narrow = across(&mut view, WINDOW.width - 400);
            assert!(narrow < scale, "{part}");
            let now = seen_across(&view);
            assert!((now.0 - seen.0).abs() < 1.0, "{part}: {seen:?} {now:?}");
            assert!((now.1 - seen.1).abs() < 1.0, "{part}: {seen:?} {now:?}");
            // Not more than needed.
            let page = f64::from(A4.width) * narrow;
            assert!(page > f64::from(WINDOW.width - 400) - 1.0, "{part}");
            assert_eq!(view.fit(), Fit::None);
            assert_eq!(across(&mut view, WINDOW.width), scale);
            let after = exactly(&view);
            assert!((before.0 - after.0).abs() < 1.0 && (before.1 - after.1).abs() < 1.0);
            // A window that is larger still changes nothing.
            assert_eq!(across(&mut view, WINDOW.width + 500), scale);
        }
    }

    #[test]
    fn a_zoom_chosen_by_hand_stays_while_there_is_room() {
        let full = f64::from(WINDOW.width) / f64::from(A4.width);
        let mut view = view(10);
        view.zoom_to(full * 0.5, 0.0, 0.0);
        assert_eq!(across(&mut view, WINDOW.width * 6 / 10), full * 0.5);
        assert!(across(&mut view, WINDOW.width * 4 / 10) < full * 0.5);
        // One that was chosen in the narrow window is meant for that.
        view.zoom_to(full, 0.0, 0.0);
        for width in [WINDOW.width, WINDOW.width * 4 / 10] {
            assert_eq!(across(&mut view, width), full);
        }
    }

    /// Scrolling, a jump, turning, saving and going back happen in between.
    #[test]
    fn the_zoom_chosen_by_hand_comes_back_whatever_happened_meanwhile() {
        let full = f64::from(WINDOW.width) / f64::from(A4.width);
        let turned = |turn| Arrangement {
            turn: Turn::new(turn),
            ..Arrangement::default()
        };
        let mut view = view(10);
        view.zoom_to(full * 0.9, 0.0, 0.0);
        let narrow = across(&mut view, WINDOW.width / 2);
        view.scroll_by(0.0, 700.0);
        assert_eq!(view.scale(), narrow);
        view.go_to(6);
        assert_eq!(view.scale(), narrow);
        let spot = view.spot();
        assert_eq!((spot.scale, spot.window.width), (full * 0.9, WINDOW.width));
        view.arrange(turned(1));
        view.arrange(turned(0));
        assert!((view.scale() - narrow).abs() < 1e-9);
        assert_eq!(across(&mut view, WINDOW.width), full * 0.9);
        // The same place, opened anew in a narrow window and then in a wide one.
        let mut other = super::tests::view(10);
        across(&mut other, WINDOW.width / 2);
        other.go_to_spot(spot);
        assert!((other.scale() - narrow).abs() < 1e-9);
        assert_eq!(across(&mut other, WINDOW.width), full * 0.9);
    }

    #[test]
    fn of_a_pair_zoomed_by_hand_both_stay_in_view() {
        let mut view = view(10);
        view.arrange(Arrangement {
            spread: Spread::Pairs,
            ..Arrangement::default()
        });
        let scale = view.scale() * 0.95;
        view.zoom_to(scale, 0.0, 0.0);
        assert!(across(&mut view, WINDOW.width / 2) < scale);
        assert!(view.max_x() <= 1.0, "{}", view.max_x());
        assert_eq!(across(&mut view, WINDOW.width), scale);
    }

    /// The window has the same size there in the units of windows.
    #[test]
    fn a_zoom_chosen_by_hand_is_the_same_on_a_screen_of_another_density() {
        for ratio in [0.5, 0.8, 1.25, 2.0] {
            let mut view = view(10);
            view.zoom_to(1.5, 0.0, 0.0);
            view.change_density(ratio);
            let width = (f64::from(WINDOW.width) * ratio).floor() as u32;
            assert!(
                (across(&mut view, width) - 1.5 * ratio).abs() < 1e-9,
                "{ratio}"
            );
        }
    }

    #[test]
    fn a_target_gets_a_little_space_above_and_the_zoom_stays() {
        let mut view = view(20);
        let point = Some(Point { x: 100.0, y: 400.0 });
        for scale in [None, Some(1.0), Some(4.0)] {
            if let Some(scale) = scale {
                view.zoom_to(scale, 0.0, 0.0);
            }
            let scale = view.scale();
            view.go_to_point(7, point, 50.0);
            assert_eq!(view.scale(), scale);
            let part = Rect {
                left: 100.0,
                top: 400.0,
                right: 110.0,
                bottom: 410.0,
            };
            let place = view.place_of(7, &part).expect("it is in view");
            assert!((place.top - 50.0).abs() <= 1.0, "{place:?}");
            assert!((0.0..493.0).contains(&place.left), "{place:?}");
        }
        // It stays there when the sizes of other pages arrive and the window changes.
        view.set_fit(Fit::Width);
        view.go_to_point(7, point, 50.0);
        view.set_sizes(1, &[LANDSCAPE; 4]);
        view.set_window(PixelSize {
            width: 500,
            height: 700,
        });
        let mut part = Rect::default();
        (part.top, part.right, part.bottom) = (400.0, 9.0, 410.0);
        let place = view.place_of(7, &part).unwrap();
        assert!((place.top - 50.0).abs() <= 1.0, "{place:?}");
    }

    /// Two columns, zoomed so that one fills the window.
    #[test]
    fn a_target_in_the_other_column_is_brought_into_view() {
        let mut view = view(3);
        view.zoom_to(3.6, 0.0, 0.0);
        let mut x_of = |x: f32| {
            view.go_to_point(1, Some(Point { x, y: 300.0 }), 40.0);
            view.x
        };
        let left = x_of(50.0);
        let right = x_of(310.0);
        assert!(right > left + 500.0, "{left} {right}");
        assert_eq!(x_of(320.0), right, "it is in view already");
        assert_eq!(x_of(-1e9), 0.0);
    }

    #[test]
    fn a_target_off_the_page_leads_to_its_edge() {
        let mut view = view(20);
        let at = |x, y| Some(Point { x, y });
        view.go_to_point(7, at(0.0, 0.0), 50.0);
        let top = view.y;
        for (x, y) in [(0.0, -1e30), (f32::NAN, f32::NAN), (1e30, -5.0)] {
            view.go_to_point(7, at(x, y), 50.0);
            assert_eq!(view.y, top);
        }
        for y in [842.0, 1e30] {
            view.go_to_point(7, at(0.0, y), 50.0);
            assert!((view.y - (view.bottom(7) - 50.0)).abs() <= 1.0);
            // Also once its size is known.
            view.set_sizes(7, &[A4]);
            assert!((view.y - (view.bottom(7) - 50.0)).abs() <= 2.0);
        }
        view.go_to_point(999, None, 50.0);
        assert_eq!(view.current_page(), 19);
    }

    /// A saved place is applied before anything is known about the window or the pages.
    #[test]
    fn a_saved_place_survives_a_window_and_page_sizes_that_come_late() {
        let sizes: Vec<Size> = (0..60)
            .map(|page| if page % 3 == 0 { LANDSCAPE } else { A4 })
            .collect();
        let mut before = View::new(60, sizes[0], WINDOW);
        before.set_sizes(0, &sizes);
        for (page, fit) in [(31, Fit::Width), (59, Fit::Width), (12, Fit::None)] {
            before.go_to(page);
            before.set_fit(fit);
            before.scroll_by(0.0, 400.0);
            let none = PixelSize {
                width: 0,
                height: 0,
            };
            let mut after = View::new(60, sizes[0], none);
            after.go_to_spot(before.spot());
            after.set_window(WINDOW);
            for (chunk, sizes) in sizes.chunks(25).enumerate() {
                after.set_sizes(chunk * 25, sizes);
            }
            let (a, b) = (exactly(&before), exactly(&after));
            assert!((a.1 - b.1).abs() < 1e-6 && a.2 == b.2, "{a:?} {b:?}");
        }
    }

    #[test]
    fn reading_starts_at_the_target_or_near_the_top() {
        let mut view = view(20);
        view.go_to_point(7, Some(Point { x: 0.0, y: 400.0 }), 50.0);
        assert_eq!(view.reading_point(50.0), (7, 400.0));
        view.scroll_by(0.0, view.scale() * 100.0);
        let (page, y) = view.reading_point(50.0);
        assert_eq!(page, 7);
        assert!((y - 500.0).abs() < 1.0, "{y}");
        // The end of the document cannot be brought to the top.
        view.go_to_point(19, Some(Point { x: 0.0, y: 800.0 }), 50.0);
        assert_eq!(view.reading_point(50.0), (19, 800.0));
        view.scroll_by(0.0, 1.0);
        assert!(view.reading_point(50.0).1 < 400.0);
    }

    /// Else it would look half as wide on a screen with twice as many pixels.
    #[test]
    fn the_space_between_pages_grows_with_the_pixels_of_the_screen() {
        let window = PixelSize {
            width: 1000,
            height: 1400,
        };
        for (density, gap) in [(1.0, 8.0), (1.25, 10.0), (1.5, 12.0), (2.0, 16.0)] {
            let mut view = View::new(9, A4, window);
            view.set_density(density);
            let between = |view: &View| {
                let (one, two) = (view.top(3), view.top(4));
                two - one - f64::from(view.pixels(3).height)
            };
            // Both ends of a page are rounded.
            assert!((between(&view) - gap).abs() <= 1.0, "{density}");
            assert!(!view.has_moved() && view.y() == 0.0);
            view.change_density(1.0 / density);
            assert!((between(&view) - 8.0).abs() <= 1.0, "{density}");
        }
    }

    #[test]
    fn only_the_user_moves_a_view() {
        let new = || {
            let mut view = View::new(9, A4, WINDOW);
            view.set_sizes(0, &[LANDSCAPE; 9]);
            view.set_window(PixelSize {
                width: 700,
                height: 500,
            });
            view.change_density(1.5);
            view
        };
        assert!(!new().has_moved());
        let moves: [fn(&mut View); 5] = [
            |view| view.scroll_by(0.0, 5.0),
            |view| view.zoom_to(3.0, 0.0, 0.0),
            |view| view.set_fit(Fit::Page),
            |view| view.go_to(4),
            |view| view.go_to_spot(view.spot()),
        ];
        for go in moves {
            let mut view = new();
            go(&mut view);
            assert!(view.has_moved());
        }
    }

    #[test]
    fn a_nonsense_place_does_no_harm() {
        let mut view = view(3);
        view.go_to_spot(Spot {
            page: usize::MAX,
            x: f64::NAN,
            y: f64::INFINITY,
            below: f64::NEG_INFINITY,
            scale: f64::NAN,
            fit: Fit::None,
            window: WINDOW,
            arrangement: Arrangement::default(),
        });
        assert!(view.x.is_finite() && view.y.is_finite() && view.scale() > 0.0);
        assert_eq!(view.current_page(), 2);
    }

    #[test]
    fn parts_of_pages_are_placed_like_the_pages_themselves() {
        let mut view = view(5);
        view.go_to(2);
        view.scroll_by(0.0, 200.4);
        let all = Rect {
            left: 0.0,
            top: 0.0,
            right: 595.0,
            bottom: 842.0,
        };
        let full = view.pixels(2);
        let page = view.place(&Tile {
            page: 2,
            full,
            area: full.all(),
        });
        let part = view.place_of(2, &all).unwrap();
        assert!((part.top - page.top).abs() < 0.01 && (part.height - page.height).abs() < 0.01);
        assert_eq!(view.pages_in_view(), 2..3);
        assert_eq!(view.place_of(4, &all), None);
        view.scroll_by(0.0, 600.0);
        assert_eq!(view.pages_in_view(), 2..4);
    }

    #[test]
    fn a_point_in_the_window_leads_to_the_page_and_back() {
        let mut view = view(5);
        view.set_sizes(2, &[LANDSCAPE]);
        for scale in [0.4, 1.7, 5.3] {
            view.zoom_to(scale, 0.0, 0.0);
            view.go_to(2);
            view.scroll_by(133.0, 77.7);
            for (x, y) in [(400.0, 30.0), (512.0, 200.0), (300.0, 999.0)] {
                let (page, point) = view.point_at(x, y).unwrap();
                let part = Rect {
                    left: point.x,
                    top: point.y,
                    right: point.x + 1.0,
                    bottom: point.y + 1.0,
                };
                let place = view.place_of(page, &part).expect("it is in view");
                assert!((place.left - x).abs() < 0.01 && (place.top - y).abs() < 0.01);
            }
        }
        // Between two pages the closer one counts, and beyond the ends the last one.
        view.zoom_to(0.4, 0.0, 0.0);
        view.scroll_to(0.0);
        let gap = view.bottom(0);
        assert_eq!(view.point_at(500.0, gap + 2.0).unwrap().0, 0);
        assert_eq!(view.point_at(500.0, gap + 6.0).unwrap().0, 1);
        assert_eq!(view.point_at(500.0, -900.0).unwrap().0, 0);
        assert_eq!(view.point_at(500.0, 1e9).unwrap().0, 4);
        assert_eq!(View::new(0, A4, WINDOW).point_at(1.0, 1.0), None);
    }

    #[test]
    fn scrolling_stops_at_both_ends() {
        let mut view = view(3);
        view.scroll_by(-50.0, -50.0);
        assert_eq!((view.x, view.y()), (0.0, 0.0));
        view.scroll_by(1e9, 1e9);
        assert_eq!((view.x, view.y()), (0.0, view.max_y()));
        assert_eq!(view.current_page(), 2);
    }

    #[test]
    fn going_to_a_page_makes_it_the_current_one() {
        let mut view = view(40);
        for fit in [Fit::Width, Fit::Page] {
            view.set_fit(fit);
            for page in [0, 7, 39, 12] {
                view.go_to(page);
                assert_eq!(view.current_page(), page, "{fit:?}");
            }
        }
        view.go_to(1000);
        assert_eq!(view.current_page(), 39);
    }

    #[test]
    fn of_two_pages_seen_whole_the_first_is_current_even_if_smaller() {
        let mut view = view(3);
        let wide = Size {
            width: 842.0,
            height: 595.0,
        };
        view.set_sizes(1, &[wide]);
        view.zoom_to(0.6, 0.0, 0.0);
        view.go_to(1);
        assert_eq!(view.current_page(), 1);
    }

    #[test]
    fn a_fitted_page_is_visible_whole_and_follows_the_window() {
        let mut view = view(5);
        view.go_to(3);
        view.set_fit(Fit::Page);
        let whole = |view: &View| {
            let all = view.pixels(3).all();
            let place = view.place(&Tile {
                page: 3,
                full: view.pixels(3),
                area: all,
            });
            place.top >= 0.0 && place.top + place.height <= f64::from(view.window().height)
        };
        assert!(whole(&view));
        view.set_window(PixelSize {
            width: 500,
            height: 400,
        });
        assert!(whole(&view), "{view:?}");
        assert_eq!(view.current_page(), 3);
    }

    /// The tiles in view must cover the page exactly, at any position.
    #[test]
    fn tiles_in_view_leave_no_gap_and_do_not_overlap() {
        let mut view = view(3);
        for (scale, y) in [(1.657, 0.0), (2.31, 777.4), (0.5, 100.0), (7.9, 5000.7)] {
            view.zoom_to(scale, 300.0, 0.0);
            view.scroll_to(y);
            let mut cache = TileCache::new(1000 * MB);
            settle(&view, &mut cache, PixelFormat::Grey);
            let plan = view.plan(&all(&cache), |_| false, &[]);
            assert_eq!((plan.missing, plan.blank), (0, false));
            let window = Place {
                left: 0.0,
                top: 0.0,
                width: 986.0,
                height: 1000.0,
            };
            let seen = |place: &Place| {
                let side = |start: f64, length: f64, end: f64| {
                    ((start + length).min(end) - start.max(0.0)).max(0.0)
                };
                side(place.left, place.width, window.width)
                    * side(place.top, place.height, window.height)
            };
            let covered: f64 = plan.draw.iter().map(|(_, place)| seen(place)).sum();
            let pages = view.pages_between(view.y().round(), view.y().round() + 1000.0);
            let expected: f64 = pages
                .map(|page| {
                    let full = view.pixels(page);
                    seen(&view.place(&Tile {
                        page,
                        full,
                        area: full.all(),
                    }))
                })
                .sum();
            assert_eq!(covered, expected, "scale {scale}");
        }
    }

    #[test]
    fn tiles_in_view_come_first_then_the_next_screen_then_other_pages() {
        let mut view = view(30);
        view.go_to(10);
        let plan = view.plan(&all(&TileCache::<()>::new(16 * MB)), |_| false, &[]);
        assert!(plan.blank && plan.draw.is_empty() && !plan.paper.is_empty());
        let in_view = &plan.wanted[..plan.missing];
        assert!(in_view.iter().all(|t| t.page == 10 && t.full.width == 986));
        assert!(in_view.is_sorted_by_key(|t| t.area.top));
        let next = plan.wanted[plan.missing];
        assert!(next.page == 10 && next.area.top > in_view.last().unwrap().area.top);
        let overviews = plan.wanted.iter().skip_while(|t| t.full.width == 986);
        let pages: Vec<usize> = overviews.map(|t| t.page).collect();
        assert_eq!(pages[..5], [10, 11, 9, 12, 8]);
    }

    #[test]
    fn old_tiles_are_stretched_until_sharp_ones_arrive() {
        let mut view = view(30);
        let mut cache = TileCache::new(16 * MB);
        settle(&view, &mut cache, PixelFormat::Grey);
        view.zoom_to(view.scale() * 1.3, 400.0, 500.0);
        let plan = view.plan(&all(&cache), |_| false, &[]);
        assert!(!plan.blank && plan.sharp == 0 && plan.missing > 0);
        // The tiles of the previous zoom are enough. No low-resolution page is needed.
        assert!(plan.draw.iter().all(|(tile, _)| tile.full.width == 986));
        settle(&view, &mut cache, PixelFormat::Grey);
        let plan = view.plan(&all(&cache), |_| false, &[]);
        assert!(plan.draw.iter().all(|(t, _)| t.full == view.pixels(0)));
        assert!(plan.paper.is_empty());
    }

    /// A zoom passes through many scales, and leaves a few tiles of each. Tiles that are
    /// drawn cannot be dropped, so drawing all of them would fill the memory.
    #[test]
    fn a_long_zoom_does_not_pile_up_tiles() {
        let mut view = view(30);
        let mut cache = TileCache::new(16 * MB);
        settle(&view, &mut cache, PixelFormat::Rgba);
        for _ in 0..60 {
            view.zoom_to(view.scale() * 1.02, 400.0, 500.0);
            for _ in 0..3 {
                let plan = view.plan(&all(&cache), |_| false, &[]);
                keep(
                    &mut cache,
                    plan.draw.iter().map(|(tile, _)| tile),
                    &plan.soon,
                );
                assert!(!plan.blank);
                assert!(cache.bytes() <= 16 * MB, "{} bytes", cache.bytes());
                if let Some(tile) = plan.wanted.first() {
                    cache.insert(PAPER, *tile, (), PixelFormat::Rgba);
                }
            }
        }
    }

    /// More small pages than half the cache holds. They must neither push out what is in
    /// view nor be rendered again and again.
    #[test]
    fn pages_shown_elsewhere_come_after_the_view_and_stay() {
        let view = view(200);
        let beside: Vec<Tile> = (100..120).map(|page| view.overview(page)).collect();
        for format in [PixelFormat::Grey, PixelFormat::Rgba] {
            let mut cache = TileCache::new(8 * MB);
            let plan = view.plan(&all(&cache), |_| false, &beside);
            assert_eq!(plan.beside - plan.urgent, 20);
            assert!(plan.wanted[..plan.urgent].iter().all(|tile| tile.page < 2));
            let mut rendered = 0;
            loop {
                let plan = view.plan(&all(&cache), |_| false, &beside);
                let shown = plan.draw.iter().map(|(tile, _)| tile).chain(&beside);
                keep(&mut cache, shown, &plan.soon);
                let Some(tile) = plan.wanted.first() else {
                    break;
                };
                cache.insert(PAPER, *tile, (), format);
                rendered += 1;
                assert!(rendered < 500, "it never ends");
            }
            assert!(beside.iter().all(|tile| cache.get(PAPER, tile).is_some()));
            assert_eq!(view.plan(&all(&cache), |_| false, &beside).missing, 0);
        }
        // Broken pages are not asked for.
        let plan = view.plan(&all(&TileCache::<()>::new(MB)), |page| page >= 100, &beside);
        assert!(plan.wanted.iter().all(|tile| tile.page < 100));
    }

    #[test]
    fn a_jump_shows_something_at_once() {
        let mut view = view(30);
        let mut cache = TileCache::new(16 * MB);
        settle(&view, &mut cache, PixelFormat::Grey);
        for page in [29, 15] {
            view.go_to(page);
            assert!(!view.plan(&all(&cache), |_| false, &[]).blank);
        }
    }

    /// Whatever the limit, colour and position, rendering must come to an end, or the app
    /// would never be idle.
    #[test]
    fn rendering_ends_and_the_cache_keeps_its_limit() {
        for limit in [0, MB, 3 * MB, 5 * MB, 8 * MB, 16 * MB, 32 * MB] {
            for format in [PixelFormat::Grey, PixelFormat::Rgba] {
                let mut view = view(200);
                let mut cache = TileCache::new(limit);
                for (page, scale) in [(0, 1.6), (100, 1.6), (101, 5.0), (199, 0.2), (0, 0.05)] {
                    view.go_to(page);
                    view.zoom_to(scale, 10.0, 10.0);
                    settle(&view, &mut cache, format);
                    let plan = view.plan(&all(&cache), |_| false, &[]);
                    assert_eq!(plan.missing, 0);
                    let in_view: usize = plan
                        .draw
                        .iter()
                        .map(|(tile, _)| all(&cache).cost(tile))
                        .sum();
                    assert!(cache.bytes() <= limit.max(in_view));
                }
            }
        }
    }

    #[test]
    fn broken_pages_are_not_asked_for_again() {
        let view = view(3);
        let cache = TileCache::<()>::new(16 * MB);
        let plan = view.plan(&all(&cache), |page| page == 0, &[]);
        assert!(plan.wanted.iter().all(|tile| tile.page != 0));
        assert!(!plan.paper.is_empty());
    }

    #[test]
    fn hostile_page_sizes_do_no_harm() {
        for (width, height) in [
            (0.0, 0.0),
            (-5.0, 1e30),
            (f32::NAN, f32::INFINITY),
            (1e-9, 1e9),
            (1e9, 1e-9),
        ] {
            let hostile = Size { width, height };
            let mut view = View::new(3, A4, WINDOW);
            view.set_sizes(1, &[hostile, hostile]);
            for scale in [f64::NAN, 1e30, -1.0, 1.0] {
                view.zoom_to(scale, 5.0, 5.0);
                view.go_to(1);
                let plan = view.plan(&all(&TileCache::<()>::new(16 * MB)), |_| false, &[]);
                for tile in plan.wanted {
                    let full = tile.full;
                    assert!(full.width > 0 && full.height > 0);
                    assert!(full.width <= 400_000 && full.height <= 400_000);
                    assert!(tile.area.width * tile.area.height <= 1024 * 800);
                }
                assert!(view.y().is_finite());
            }
        }
        let empty = View::new(0, A4, WINDOW);
        assert_eq!(empty.current_page(), 0);
        let plan = empty.plan(&all(&TileCache::<()>::new(MB)), |_| false, &[]);
        assert!(plan.wanted.is_empty() && plan.paper.is_empty());
    }

    // Turned pages and pairs of pages.

    fn all_arrangements() -> impl Iterator<Item = Arrangement> {
        let spreads = [Spread::Single, Spread::Pairs, Spread::PairsAfterFirst];
        spreads.into_iter().flat_map(|spread| {
            (0..4).map(move |quarters| Arrangement {
                turn: Turn::new(quarters),
                spread,
            })
        })
    }

    /// Pages of two sizes, laid out like this.
    fn arranged(pages: usize, arrangement: Arrangement) -> View {
        let mut view = view(pages);
        view.arrange(arrangement);
        view.set_sizes(3, &[LANDSCAPE; 2]);
        view
    }

    fn whole(page: Size) -> Rect {
        Rect {
            left: 0.0,
            top: 0.0,
            right: page.width,
            bottom: page.height,
        }
    }

    #[test]
    fn pages_of_a_pair_are_beside_each_other_and_fill_the_window() {
        for arrangement in all_arrangements().filter(|a| a.spread.has_pairs()) {
            let mut view = view(9);
            view.arrange(arrangement);
            view.go_to(6);
            assert_eq!(view.max_x(), 0.0, "nothing to scroll to, {arrangement:?}");
            let row = view.pages_of(arrangement.spread.row_of(6));
            assert_eq!(row.len(), 2);
            let [a, b] = [row.start, row.start + 1].map(|page| {
                view.place_of(page, &whole(view.raw_size(page)))
                    .expect("both are in view")
            });
            assert_eq!(a.top, b.top);
            assert!((b.left - (a.left + a.width) - GAP).abs() < 1e-6);
            assert!(
                a.left.abs() <= 1.0 && (b.left + b.width - 986.0).abs() <= 1.0,
                "{a:?} {b:?}"
            );
            assert!(!a.overlaps(&b));
        }
    }

    #[test]
    fn a_whole_pair_is_fitted_and_a_page_alone_is_as_large_as_in_a_pair() {
        let mut view = view(5);
        view.arrange(Arrangement {
            spread: Spread::PairsAfterFirst,
            ..Arrangement::default()
        });
        view.go_to(0);
        for fit in [Fit::Width, Fit::Page] {
            view.go_to(0);
            view.set_fit(fit);
            let alone = view.scale();
            view.go_to(1);
            view.set_fit(fit);
            assert_eq!(alone, view.scale(), "{fit:?}");
        }
        let place = view.place_of(2, &whole(A4)).unwrap();
        assert!(place.left + place.width <= 986.0 && place.top + place.height <= 1000.0);
    }

    #[test]
    fn places_on_a_page_are_found_in_every_arrangement() {
        for arrangement in all_arrangements() {
            let mut view = arranged(9, arrangement);
            for scale in [0.3, 1.1, 3.3] {
                view.zoom_to(scale, 0.0, 0.0);
                for page in [0, 3, 6, 8] {
                    let point = Point { x: 300.0, y: 410.0 };
                    view.go_to_point(page, Some(point), 50.0);
                    let part = Rect {
                        left: point.x - 1.0,
                        top: point.y - 1.0,
                        right: point.x + 1.0,
                        bottom: point.y + 1.0,
                    };
                    let place = view.place_of(page, &part).expect("it was gone to");
                    if view.max_y() > view.y() && view.y() > 0.0 {
                        let middle = place.top + place.height / 2.0;
                        assert!((middle - 50.0).abs() <= 1.0, "{arrangement:?} {place:?}");
                    }
                    let (x, y) = (
                        place.left + place.width / 2.0,
                        place.top + place.height / 2.0,
                    );
                    let (found, at) = view.point_at(x, y).unwrap();
                    assert_eq!(found, page, "{arrangement:?} at {scale}");
                    assert!((at.x - point.x).abs() < 0.1 && (at.y - point.y).abs() < 0.1);
                }
            }
        }
    }

    /// The tiles, wherever they go, must cover each page exactly once.
    #[test]
    fn tiles_cover_the_view_in_every_arrangement() {
        for arrangement in all_arrangements() {
            let mut view = arranged(9, arrangement);
            for (scale, x, y) in [
                (0.31, 0.0, 0.0),
                (1.657, 90.0, 1234.4),
                (5.2, 700.0, 9000.7),
            ] {
                view.zoom_to(scale, 0.0, 0.0);
                view.scroll_by(x, y);
                let mut cache = TileCache::new(1000 * MB);
                settle(&view, &mut cache, PixelFormat::Grey);
                let plan = view.plan(&all(&cache), |_| false, &[]);
                assert_eq!((plan.missing, plan.blank), (0, false));
                let window = Place {
                    left: 0.0,
                    top: 0.0,
                    width: 986.0,
                    height: 1000.0,
                };
                let places = || plan.draw.iter().map(|(_, place)| place);
                let covered: f64 = places().map(|place| place.shared(&window)).sum();
                let pages = view.pages_in_view().map(|page| {
                    let full = view.raw_pixels(page);
                    let place = view.place(&Tile {
                        page,
                        full,
                        area: full.all(),
                    });
                    place.shared(&window)
                });
                assert_eq!(covered, pages.sum::<f64>(), "{arrangement:?} at {scale}");
                for (i, a) in places().enumerate() {
                    assert!(places().skip(i + 1).all(|b| !a.overlaps(b)));
                }
                // A tile shows the part of the page that is placed there.
                for (tile, place) in &plan.draw {
                    let size = view.raw_size(tile.page);
                    let side =
                        |at: u32, pixels: u32, points: f32| at as f32 / pixels as f32 * points;
                    let part = Rect {
                        left: side(tile.area.left, tile.full.width, size.width),
                        top: side(tile.area.top, tile.full.height, size.height),
                        right: side(
                            tile.area.left + tile.area.width,
                            tile.full.width,
                            size.width,
                        ),
                        bottom: side(
                            tile.area.top + tile.area.height,
                            tile.full.height,
                            size.height,
                        ),
                    };
                    let expected = view.place_of(tile.page, &part).expect("it is in view");
                    let near = |a: f64, b: f64| (a - b).abs() < 0.1;
                    assert!(near(place.left, expected.left) && near(place.top, expected.top));
                    assert!(near(place.width, expected.width));
                }
            }
        }
    }

    #[test]
    fn a_place_is_restored_exactly_in_every_arrangement() {
        for arrangement in all_arrangements() {
            for fit in [Fit::Width, Fit::Page, Fit::None] {
                let sizes: Vec<Size> = (0..20)
                    .map(|p| if p % 3 == 0 { LANDSCAPE } else { A4 })
                    .collect();
                let mut before = View::new(20, sizes[0], WINDOW);
                before.set_sizes(0, &sizes);
                before.arrange(arrangement);
                before.go_to(11);
                before.set_fit(fit);
                before.scroll_by(3.0, 222.2);
                let none = PixelSize {
                    width: 0,
                    height: 0,
                };
                let mut after = View::new(20, sizes[0], none);
                after.restore(before.spot());
                after.set_window(WINDOW);
                after.set_sizes(0, &sizes);
                let (a, b) = (exactly(&before), exactly(&after));
                assert!(
                    (a.1 - b.1).abs() < 1e-6 && a.2 == b.2,
                    "{arrangement:?} {a:?} {b:?}"
                );
                assert_eq!(after.arrangement(), arrangement);
                // Back after a jump, and after the window was made smaller and larger again.
                let spot = after.spot();
                after.go_to(2);
                after.go_to_spot(spot);
                for width in [500, 986] {
                    after.set_window(PixelSize { width, ..WINDOW });
                }
                let b = exactly(&after);
                assert!(
                    (a.1 - b.1).abs() < 1e-6 && (a.2 - b.2).abs() < 1e-9,
                    "{a:?} {b:?}"
                );
            }
        }
    }

    #[test]
    fn the_middle_of_the_window_stays_when_pages_are_turned() {
        let mut view = view(9);
        view.zoom_to(2.5, 0.0, 0.0);
        view.go_to_point(4, Some(Point { x: 290.0, y: 400.0 }), 500.0);
        view.scroll_by(230.0, 0.0);
        let middle = |view: &View| view.point_at(493.0, 500.0).unwrap();
        let before = middle(&view);
        for _ in 0..4 {
            let now = view.arrangement();
            view.arrange(Arrangement {
                turn: now.turn.right(),
                ..now
            });
            let after = middle(&view);
            assert_eq!(after.0, before.0);
            let distance = (after.1.x - before.1.x).hypot(after.1.y - before.1.y);
            assert!(distance < 2.0, "{before:?} {after:?}");
        }
    }

    #[test]
    fn changing_the_layout_keeps_the_page() {
        for arrangement in all_arrangements() {
            for page in [0, 1, 6, 8] {
                let mut view = view(9);
                view.go_to(page);
                view.arrange(arrangement);
                let row = view.pages_of(arrangement.spread.row_of(page));
                assert!(
                    view.pages_in_view().contains(&page),
                    "{arrangement:?} {page}"
                );
                assert!(view.has_moved() || arrangement == Arrangement::default());
                view.arrange(Arrangement::default());
                assert!(row.contains(&view.current_page()), "{arrangement:?} {page}");
            }
        }
    }

    /// The history was made before the pages were turned.
    #[test]
    fn going_back_leads_to_the_page_also_if_it_was_turned_since() {
        for arrangement in all_arrangements() {
            let mut view = view(20);
            view.go_to(7);
            view.scroll_by(0.0, 300.0);
            let spot = view.spot();
            view.go_to(15);
            view.arrange(arrangement);
            view.go_to_spot(spot);
            assert_eq!(view.arrangement(), arrangement, "it stays turned");
            assert!(view.pages_in_view().contains(&7), "{arrangement:?}");
        }
    }

    #[test]
    fn stepping_goes_from_pair_to_pair_and_stops_at_the_ends() {
        let mut view = view(6);
        view.arrange(Arrangement {
            spread: Spread::PairsAfterFirst,
            ..Arrangement::default()
        });
        view.set_fit(Fit::Page);
        view.go_to(0);
        let mut seen = vec![view.current_page()];
        for forward in [true, true, true, true, false] {
            view.go_to(view.next_row(forward));
            seen.push(view.current_page());
        }
        assert_eq!(seen, [0, 1, 3, 5, 5, 3]);
    }

    #[test]
    fn reading_starts_at_the_target_in_every_arrangement() {
        for arrangement in all_arrangements() {
            let mut view = arranged(20, arrangement);
            view.go_to_point(7, Some(Point { x: 70.0, y: 400.0 }), 50.0);
            let (page, y) = view.reading_point(50.0);
            let expected = if arrangement.turn.quarters() % 2 == 0 {
                400.0
            } else {
                0.0
            };
            assert_eq!(page, 7);
            assert!((y - expected).abs() < 0.1, "{arrangement:?} {y}");
        }
    }

    #[test]
    fn rendering_ends_in_every_arrangement() {
        for arrangement in all_arrangements() {
            let mut view = arranged(60, arrangement);
            let mut cache = TileCache::new(5 * MB);
            for (page, scale) in [(0, 1.6), (31, 0.4), (59, 5.0)] {
                view.go_to(page);
                view.zoom_to(scale, 10.0, 10.0);
                settle(&view, &mut cache, PixelFormat::Rgba);
                assert_eq!(view.plan(&all(&cache), |_| false, &[]).missing, 0);
            }
        }
    }
}
