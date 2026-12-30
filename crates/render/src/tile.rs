use frakreader_model::{Area, PixelSize, Size};

/// The largest tile: 1024 by 224 pixels with its border. A wide, low strip puts readable
/// text on the screen soonest. The Intel driver takes a little more than the pixels need
/// and rounds that up to a power of two, so 256 rows would take twice the memory of 224.
const MAX_WIDTH: u32 = 1024 - 2 * BORDER;
const MAX_HEIGHT: u32 = 224 - 2 * BORDER;

/// The largest low-resolution page.
const OVERVIEW: PixelSize = PixelSize {
    width: 384,
    height: 768,
};

/// Pixels drawn around a tile's own area. Sharpening reads one pixel to each side, and
/// stretching a tile reads up to one more.
pub const BORDER: u32 = 2;

/// Part of a page at one zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tile {
    pub page: usize,
    /// The size of the whole page at this zoom.
    pub full: PixelSize,
    /// The part shown by this tile. Its image also has a [`BORDER`].
    pub area: Area,
}

impl Tile {
    /// The area of the tile's image.
    pub fn with_border(&self) -> Area {
        self.area.with_border(BORDER, self.full)
    }

    /// The size of a whole page at a scale, in pixels per point.
    pub fn whole(size: Size, scale: f64) -> PixelSize {
        let side = |points: f32| (f64::from(points) * scale).round().max(1.0) as u32;
        PixelSize {
            width: side(size.width),
            height: side(size.height),
        }
    }

    /// The whole page at a low resolution.
    pub fn overview(page: usize, size: Size) -> Self {
        let scale = (OVERVIEW.width as f32 / size.width).min(OVERVIEW.height as f32 / size.height);
        let full = PixelSize {
            width: (size.width * scale).round().max(1.0) as u32,
            height: (size.height * scale).round().max(1.0) as u32,
        };
        Self {
            page,
            full,
            area: full.all(),
        }
    }

    /// The tiles of a page that touch the given columns and rows of pixels, from top to
    /// bottom. Tiles of one page are about equally large, so none is a sliver.
    pub fn covering(
        page: usize,
        full: PixelSize,
        columns: std::ops::Range<u32>,
        rows: std::ops::Range<u32>,
    ) -> impl Iterator<Item = Self> {
        let width = full.width.div_ceil(full.width.div_ceil(MAX_WIDTH));
        let height = full.height.div_ceil(full.height.div_ceil(MAX_HEIGHT));
        let steps = |range: std::ops::Range<u32>, step: u32, end: u32| {
            let first = range.start / step;
            let last = if range.is_empty() {
                first
            } else {
                range.end.min(end).div_ceil(step)
            };
            (first..last).map(move |i| (i * step, step.min(end - i * step)))
        };
        steps(rows, height, full.height).flat_map(move |(top, height)| {
            steps(columns.clone(), width, full.width).map(move |(left, width)| Self {
                page,
                full,
                area: Area {
                    left,
                    top,
                    width,
                    height,
                },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: PixelSize = PixelSize {
        width: 1100,
        height: 1423,
    };

    #[test]
    fn tiles_cover_every_pixel_once_and_none_is_too_large_or_a_sliver() {
        let tiles: Vec<Tile> = Tile::covering(0, PAGE, 0..1100, 0..1423).collect();
        let pixels: u32 = tiles.iter().map(|t| t.area.width * t.area.height).sum();
        assert_eq!(pixels, 1100 * 1423);
        for (i, a) in tiles.iter().enumerate() {
            assert!((MAX_WIDTH / 2..=MAX_WIDTH).contains(&a.area.width), "{a:?}");
            assert!(
                (MAX_HEIGHT / 2..=MAX_HEIGHT).contains(&a.area.height),
                "{a:?}"
            );
            for b in &tiles[i + 1..] {
                let apart = |a: u32, al: u32, b: u32, bl: u32| a + al <= b || b + bl <= a;
                assert!(
                    apart(a.area.left, a.area.width, b.area.left, b.area.width)
                        || apart(a.area.top, a.area.height, b.area.top, b.area.height)
                );
            }
        }
    }

    #[test]
    fn only_tiles_in_the_region_are_listed() {
        let tops = |rows| {
            let tiles = Tile::covering(0, PAGE, 0..10, rows);
            tiles.map(|t| t.area.top).collect::<Vec<_>>()
        };
        assert_eq!(tops(0..1), [0]);
        assert_eq!(tops(203..205), [0, 204]);
        assert_eq!(tops(1400..9999), [1224]);
        assert!(tops(50..50).is_empty());
        assert!(tops(2000..2100).is_empty());
    }

    #[test]
    fn an_overview_is_small_whatever_the_shape_of_the_page() {
        for (width, height) in [(612.0, 792.0), (14_400.0, 10.0), (3.0, 14_400.0)] {
            let overview = Tile::overview(0, Size { width, height });
            assert_eq!(overview.with_border(), overview.full.all());
            assert!(overview.full.width <= 384 && overview.full.height <= 768);
            assert!(overview.full.width > 0 && overview.full.height > 0);
        }
    }
}
