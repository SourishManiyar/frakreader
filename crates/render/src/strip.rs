use frakreader_model::{PixelSize, Rect, Size};

use crate::view::Place;
use crate::{Tile, Turn};

/// Between two parts that do not follow each other on the page, in points.
const GAP: f64 = 7.0;

/// Parts of pages below each other, as a preview shows them. All lengths are physical pixels
/// unless they say otherwise. At the zoom of the pages it uses the same tiles as they do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Strip {
    cuts: Vec<Cut>,
    /// Physical pixels per point.
    scale: f64,
    turn: Turn,
    width: f64,
    height: f64,
    /// What is added is made smaller if it is wider than this.
    widest: Option<f64>,
}

/// One part of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cut {
    page: usize,
    /// The size of the page in points.
    size: Size,
    /// The same in pixels.
    full: PixelSize,
    /// Its place on the page as it is turned, in whole pixels.
    on_page: Place,
    /// Its place in the strip.
    top: f64,
}

/// A tile, where it goes, and the part of that which is to be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slice {
    pub tile: Tile,
    pub place: Place,
    pub clip: Place,
}

fn seen(turn: Turn, rect: [f64; 4], full: PixelSize) -> Place {
    let page = (f64::from(full.width), f64::from(full.height));
    let a = turn.point((rect[0], rect[1]), page);
    let b = turn.point((rect[2], rect[3]), page);
    Place {
        left: a.0.min(b.0),
        top: a.1.min(b.1),
        width: (a.0 - b.0).abs(),
        height: (a.1 - b.1).abs(),
    }
}

impl Strip {
    pub fn new(scale: f64, turn: Turn) -> Self {
        Self {
            scale: if scale.is_finite() {
                scale.max(0.01)
            } else {
                1.0
            },
            turn,
            ..Self::default()
        }
    }

    /// The scale at which parts of pages that are this wide fill a number of pixels, unless
    /// they are narrower than that at `most`.
    pub fn scale_for(width: f32, pixels: f64, most: f64) -> f64 {
        most.min(pixels / f64::from(width.max(1.0)))
    }

    /// From now on the width stays as it is: wider parts are made smaller to fit into it.
    pub fn keep_width(&mut self) {
        self.widest = (self.width > 0.0).then_some(self.width);
    }

    /// Adds a part of a page, in points, at the end.
    pub fn push(&mut self, page: usize, size: Size, area: &Rect) {
        let points = if self.turn.quarters().is_multiple_of(2) {
            area.right - area.left
        } else {
            area.bottom - area.top
        };
        // As wide but for the rounding is not wider.
        let fits = |widest: &f64| f64::from(points) * self.scale <= widest + 1.0;
        let scale = match self.widest.filter(|widest| !fits(widest)) {
            Some(widest) => (widest / f64::from(points)).max(0.01),
            None => self.scale,
        };
        let full = Tile::whole(size, scale);
        let pixel = |at: f32, points: f32, pixels: u32| {
            let at = f64::from(at) * f64::from(pixels) / f64::from(points.max(0.001));
            at.round().clamp(0.0, f64::from(pixels))
        };
        let rect = [
            pixel(area.left, size.width, full.width),
            pixel(area.top, size.height, full.height),
            pixel(area.right, size.width, full.width),
            pixel(area.bottom, size.height, full.height),
        ];
        let on_page = seen(self.turn, rect, full);
        let goes_on = self.cuts.last().is_some_and(|last| {
            last.page == page
                && last.full == full
                && last.on_page.top + last.on_page.height == on_page.top
        });
        let gap = if self.cuts.is_empty() || goes_on {
            0.0
        } else {
            (GAP * self.scale).round()
        };
        let top = self.height + gap;
        self.cuts.push(Cut {
            page,
            size,
            full,
            on_page,
            top,
        });
        self.height = top + on_page.height;
        self.width = self.width.max(on_page.width);
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    pub fn scale(&self) -> f64 {
        self.scale
    }

    pub fn turn(&self) -> Turn {
        self.turn
    }

    /// The parts that show between two heights of the strip, and where they are if `from` is
    /// at the top.
    fn cuts_between(&self, from: f64, to: f64) -> impl Iterator<Item = (&Cut, Place)> {
        self.cuts.iter().filter_map(move |cut| {
            let top = cut.top.max(from);
            let bottom = (cut.top + cut.on_page.height).min(to);
            (bottom > top).then_some((
                cut,
                Place {
                    left: 0.0,
                    top: top - from,
                    width: cut.on_page.width,
                    height: bottom - top,
                },
            ))
        })
    }

    /// Empty paper for each part in view.
    pub fn paper(&self, from: f64, to: f64) -> Vec<Place> {
        self.cuts_between(from, to).map(|(_, seen)| seen).collect()
    }

    /// The pages of which a part is in view.
    pub fn pages(&self, from: f64, to: f64) -> Vec<usize> {
        let mut pages: Vec<usize> = self
            .cuts_between(from, to)
            .map(|(cut, _)| cut.page)
            .collect();
        pages.dedup();
        pages
    }

    /// The sharp tiles for what shows between two heights, and where they go if `from` is at
    /// the top.
    pub fn slices(&self, from: f64, to: f64) -> Vec<Slice> {
        let from = from.round();
        let slices = self.cuts_between(from, to).flat_map(|(cut, clip)| {
            // What is in view, on the page before it is turned.
            let top = cut.on_page.top + (from + clip.top - cut.top);
            let page = (f64::from(cut.full.width), f64::from(cut.full.height));
            let a = self.turn.back((cut.on_page.left, top), page);
            let corner = (cut.on_page.left + clip.width, top + clip.height);
            let b = self.turn.back(corner, page);
            let range = |a: f64, b: f64| a.min(b) as u32..a.max(b).ceil() as u32;
            let tiles = Tile::covering(cut.page, cut.full, range(a.0, b.0), range(a.1, b.1));
            tiles.map(move |tile| Slice {
                tile,
                place: self.place(cut, &tile, from),
                clip,
            })
        });
        slices.collect()
    }

    /// Where a tile of any size goes if `from` is at the top.
    fn place(&self, cut: &Cut, tile: &Tile, from: f64) -> Place {
        let edge = |at: u32, side: u32, side_now: u32| {
            (f64::from(at) * f64::from(side_now) / f64::from(side)).round()
        };
        let x = |at| edge(at, tile.full.width, cut.full.width);
        let y = |at| edge(at, tile.full.height, cut.full.height);
        let area = tile.area;
        let rect = [
            x(area.left),
            y(area.top),
            x(area.left + area.width),
            y(area.top + area.height),
        ];
        let on_page = seen(self.turn, rect, cut.full);
        Place {
            left: on_page.left - cut.on_page.left,
            top: on_page.top - cut.on_page.top + cut.top - from,
            ..on_page
        }
    }

    /// The low-resolution pages, stretched, to be shown until the sharp tiles are there.
    pub fn overviews(&self, from: f64, to: f64) -> Vec<Slice> {
        let from = from.round();
        let slices = self.cuts_between(from, to).map(|(cut, clip)| {
            let tile = Tile::overview(cut.page, cut.size);
            Slice {
                tile,
                place: self.place(cut, &tile, from),
                clip,
            }
        });
        slices.collect()
    }

    /// Where a part of a page is, such as a link, if `from` is at the top. Only what is in
    /// view between the two heights.
    pub fn places_of(&self, page: usize, part: &Rect, from: f64, to: f64) -> Vec<Place> {
        let places = self.cuts_between(from, to).filter_map(|(cut, clip)| {
            if cut.page != page {
                return None;
            }
            let across = f64::from(cut.full.width) / f64::from(cut.size.width);
            let down = f64::from(cut.full.height) / f64::from(cut.size.height);
            let rect = [
                f64::from(part.left) * across,
                f64::from(part.top) * down,
                f64::from(part.right) * across,
                f64::from(part.bottom) * down,
            ];
            let seen = seen(self.turn, rect, cut.full);
            let left = (seen.left - cut.on_page.left).max(clip.left);
            let top = (seen.top - cut.on_page.top + cut.top - from).max(clip.top);
            let right = (seen.left + seen.width - cut.on_page.left).min(clip.left + clip.width);
            let bottom = (seen.top + seen.height - cut.on_page.top + cut.top - from)
                .min(clip.top + clip.height);
            (right > left && bottom > top).then_some(Place {
                left,
                top,
                width: right - left,
                height: bottom - top,
            })
        });
        places.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::View;

    const A4: Size = Size {
        width: 595.0,
        height: 842.0,
    };

    fn area(left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The pixels of the window that are covered, each by exactly one tile.
    fn covered(slices: &[Slice]) -> f64 {
        let mut all = 0.0;
        for (i, slice) in slices.iter().enumerate() {
            let (place, clip) = (slice.place, slice.clip);
            all += place.shared(&clip);
            for other in &slices[i + 1..] {
                let overlap = Place {
                    left: place.left.max(clip.left),
                    top: place.top.max(clip.top),
                    width: (place.left + place.width).min(clip.left + clip.width)
                        - place.left.max(clip.left),
                    height: (place.top + place.height).min(clip.top + clip.height)
                        - place.top.max(clip.top),
                };
                let same = other.clip == clip;
                assert!(!same || overlap.shared(&other.place) == 0.0);
            }
        }
        all
    }

    #[test]
    fn the_tiles_of_the_page_are_used_again_at_its_zoom() {
        let window = PixelSize {
            width: 1300,
            height: 900,
        };
        let mut view = View::new(9, A4, window);
        view.set_sizes(0, &[A4; 9]);
        view.go_to(3);
        let cache = crate::TileCache::<()>::new(16_000_000);
        let plan = view.plan(
            &cache.share(crate::DocumentId(1), 16_000_000),
            |_| false,
            &[],
        );
        let mut strip = Strip::new(view.scale(), Turn::default());
        strip.push(3, A4, &area(85.0, 100.0, 510.0, 220.0));
        let slices = strip.slices(0.0, strip.height());
        assert!(!slices.is_empty());
        for slice in slices {
            assert!(plan.wanted.contains(&slice.tile), "{slice:?}");
        }
    }

    #[test]
    fn a_strip_is_covered_whole_however_it_is_scrolled_and_turned() {
        for quarters in 0..4 {
            for scale in [0.7, 1.7, 2.9] {
                let mut strip = Strip::new(scale, Turn::new(quarters));
                strip.push(2, A4, &area(80.0, 700.0, 500.0, 800.0));
                strip.push(3, A4, &area(80.0, 60.0, 500.0, 110.0));
                for from in [0.0, 13.4, 100.0] {
                    let to = from + 90.0;
                    let paper = strip.paper(from, to);
                    let all: f64 = paper.iter().map(|p| p.width * p.height).sum();
                    let slices = strip.slices(from, to);
                    let part = (covered(&slices) - all).abs() / all;
                    assert!(part < 0.02, "{quarters} {scale} {from}: {part}");
                }
            }
        }
    }

    #[test]
    fn what_follows_on_the_page_follows_without_a_gap() {
        let mut strip = Strip::new(2.0, Turn::default());
        strip.push(1, A4, &area(80.0, 100.0, 500.0, 150.3));
        let end = strip.height();
        strip.push(1, A4, &area(80.0, 150.3, 500.0, 300.0));
        assert_eq!(strip.paper(0.0, 1e9)[1].top, end);
        let end = strip.height();
        strip.push(2, A4, &area(80.0, 60.0, 500.0, 90.0));
        assert_eq!(strip.paper(0.0, 1e9)[2].top, end + 14.0);
        assert_eq!(strip.pages(0.0, 1e9), [1, 2]);
        assert_eq!(strip.pages(0.0, 50.0), [1]);
    }

    #[test]
    fn what_follows_is_made_smaller_rather_than_the_strip_wider() {
        for (quarters, area) in [
            (
                0,
                [
                    area(80.0, 100.0, 280.0, 150.0),
                    area(80.0, 60.0, 480.0, 260.0),
                ],
            ),
            (
                1,
                [
                    area(80.0, 100.0, 130.0, 300.0),
                    area(80.0, 60.0, 280.0, 460.0),
                ],
            ),
        ] {
            let mut strip = Strip::new(2.0, Turn::new(quarters));
            strip.push(1, A4, &area[0]);
            let (width, height) = (strip.width(), strip.height());
            assert_eq!((width, height), (400.0, 100.0));
            strip.keep_width();
            strip.push(2, A4, &area[1]);
            assert!((strip.width() - width).abs() <= 1.0, "{}", strip.width());
            assert!((strip.height() - height - 14.0 - 200.0).abs() <= 1.0);
            // The first part is as before, and links are found on both.
            assert_eq!(strip.paper(0.0, height)[0].width, width);
            let link = strip.places_of(2, &area[1], 0.0, 1e9)[0];
            assert!((link.width - width).abs() <= 1.0, "{link:?}");
        }
    }

    #[test]
    fn links_are_where_their_words_are() {
        let mut strip = Strip::new(2.0, Turn::default());
        strip.push(1, A4, &area(80.0, 100.0, 500.0, 150.0));
        let link = area(100.0, 120.0, 150.0, 130.0);
        let [place] = strip.places_of(1, &link, 10.0, 90.0)[..] else {
            panic!("it is in view once");
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        assert!(near(place.left, 40.0) && near(place.top, 30.0), "{place:?}");
        assert!(near(place.width, 100.0) && near(place.height, 20.0));
        assert!(
            strip.places_of(2, &link, 0.0, 90.0).is_empty(),
            "another page"
        );
        assert!(
            strip.places_of(1, &link, 70.0, 90.0).is_empty(),
            "scrolled out"
        );
        let outside = area(20.0, 120.0, 70.0, 130.0);
        assert!(strip.places_of(1, &outside, 0.0, 90.0).is_empty());
    }

    #[test]
    fn text_is_made_smaller_only_if_it_does_not_fit() {
        assert_eq!(Strip::scale_for(400.0, 1000.0, 2.0), 2.0);
        assert_eq!(Strip::scale_for(400.0, 600.0, 2.0), 1.5);
        assert!(Strip::scale_for(0.0, 600.0, 2.0).is_finite());
        // Nonsense in a file does no harm.
        let mut strip = Strip::new(f64::NAN, Turn::default());
        strip.push(0, A4, &area(700.0, 900.0, 100.0, -5.0));
        assert!(strip.height() >= 0.0 && strip.slices(0.0, 100.0).len() < 100);
    }
}
