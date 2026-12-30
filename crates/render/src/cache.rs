use std::collections::{HashMap, HashSet};

use frakreader_model::PixelFormat;

use crate::{DocumentId, Tile};

/// Keeps rendered tiles of all documents in view, up to a number of bytes.
///
/// `V` is whatever holds a tile's pixels, on the graphics card or before they get there.
/// Dropping it must free them. Which tiles count as used is up to the caller, through
/// [`TileCache::keep`].
pub struct TileCache<V> {
    limit: usize,
    bytes: usize,
    entries: HashMap<(DocumentId, Tile), Entry<V>>,
    /// Pages on which a coloured tile was seen, even if it is gone.
    coloured: HashSet<(DocumentId, usize)>,
    /// Counts the calls of [`TileCache::keep`].
    now: u64,
}

struct Entry<V> {
    value: V,
    bytes: usize,
    last_used: u64,
    visible: bool,
}

/// What a [`TileCache`] has of one document. See [`TileCache::share`].
pub struct Share<'a, V> {
    cache: &'a TileCache<V>,
    document: DocumentId,
    limit: usize,
}

impl<'a, V> Share<'a, V> {
    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn has(&self, tile: &Tile) -> bool {
        self.cache.get(self.document, tile).is_some()
    }

    /// The bytes a tile takes. If it is not here this is a guess, which is too high unless
    /// the page has shown only grey so far.
    pub fn cost(&self, tile: &Tile) -> usize {
        if let Some(entry) = self.cache.entries.get(&(self.document, *tile)) {
            return entry.bytes;
        }
        let coloured = self.cache.coloured.contains(&(self.document, tile.page));
        let grey = !coloured && self.of_page(tile.page).next().is_some();
        bytes(
            tile,
            if grey {
                PixelFormat::Grey
            } else {
                PixelFormat::Rgba
            },
        )
    }

    /// The tiles of one page, at any zoom, in no particular order.
    pub fn of_page(&self, page: usize) -> impl Iterator<Item = &'a Tile> {
        let document = self.document;
        let tiles = self.cache.entries.keys();
        tiles
            .filter(move |(owner, tile)| *owner == document && tile.page == page)
            .map(|(_, tile)| tile)
    }
}

impl<V> TileCache<V> {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            bytes: 0,
            entries: HashMap::new(),
            coloured: HashSet::new(),
            now: 0,
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn limit(&self) -> usize {
        self.limit
    }

    pub fn get(&self, document: DocumentId, tile: &Tile) -> Option<&V> {
        let entry = self.entries.get(&(document, *tile));
        entry.map(|entry| &entry.value)
    }

    /// The tiles of one document, which may take up so many bytes.
    pub fn share(&self, document: DocumentId, limit: usize) -> Share<'_, V> {
        Share {
            cache: self,
            document,
            limit,
        }
    }

    /// Drops the tiles of all other documents.
    pub fn keep_documents(&mut self, documents: &[DocumentId]) {
        self.entries.retain(|(owner, _), entry| {
            let stays = documents.contains(owner);
            if !stays {
                self.bytes -= entry.bytes;
            }
            stays
        });
        self.coloured.retain(|(owner, _)| documents.contains(owner));
    }

    /// Adds a tile. Room for it is made by the next call of
    /// [`TileCache::keep`], because only that says whether the tile is visible.
    pub fn insert(&mut self, document: DocumentId, tile: Tile, value: V, format: PixelFormat) {
        let bytes = bytes(&tile, format);
        if format != PixelFormat::Grey {
            self.coloured.insert((document, tile.page));
        }
        let entry = Entry {
            value,
            bytes,
            last_used: self.now,
            visible: false,
        };
        self.bytes += bytes;
        if let Some(old) = self.entries.insert((document, tile), entry) {
            self.bytes -= old.bytes;
        }
    }

    /// Says which tiles are visible now, and which others are expected to be needed soon,
    /// and brings the cache back under its limit.
    /// Tiles in neither list become the first to go, the longest unused first. Visible
    /// tiles are never dropped, even if they alone exceed the limit.
    pub fn keep<'a>(
        &mut self,
        visible: impl IntoIterator<Item = (DocumentId, &'a Tile)>,
        soon: impl IntoIterator<Item = (DocumentId, &'a Tile)>,
    ) {
        self.now += 1;
        for entry in self.entries.values_mut() {
            entry.visible = false;
        }
        for (document, tile) in soon {
            if let Some(entry) = self.entries.get_mut(&(document, *tile)) {
                entry.last_used = self.now;
            }
        }
        for (document, tile) in visible {
            if let Some(entry) = self.entries.get_mut(&(document, *tile)) {
                entry.last_used = self.now;
                entry.visible = true;
            }
        }
        self.evict();
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.coloured.clear();
        self.bytes = 0;
    }

    fn evict(&mut self) {
        while self.bytes > self.limit {
            let candidates = self.entries.iter().filter(|(_, entry)| !entry.visible);
            let oldest = candidates.min_by_key(|(_, entry)| entry.last_used);
            let Some(tile) = oldest.map(|(tile, _)| *tile) else {
                return;
            };
            if let Some(entry) = self.entries.remove(&tile) {
                self.bytes -= entry.bytes;
            }
        }
    }
}

/// The bytes of a tile's image, with its border.
fn bytes(tile: &Tile, format: PixelFormat) -> usize {
    let area = tile.with_border();
    area.width as usize * area.height as usize * format.bytes_per_pixel()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use frakreader_model::PixelSize;

    use super::*;
    use PixelFormat::{Grey, Rgba};

    const A: DocumentId = DocumentId(1);
    const B: DocumentId = DocumentId(2);

    fn keep<V>(cache: &mut TileCache<V>, visible: &[Tile], soon: &[Tile]) {
        let mine = |tile| (A, tile);
        cache.keep(visible.iter().map(mine), soon.iter().map(mine));
    }

    /// A tile of ten pixels.
    fn tile(page: usize) -> Tile {
        let full = PixelSize {
            width: 10,
            height: 1,
        };
        Tile {
            page,
            full,
            area: full.all(),
        }
    }

    /// Holds these pages in grey, so ten bytes each.
    fn cache(limit: usize, tiles: &[usize]) -> TileCache<()> {
        let mut cache = TileCache::new(limit);
        for page in tiles {
            cache.insert(A, tile(*page), (), Grey);
        }
        cache
    }

    fn pages(cache: &TileCache<()>) -> Vec<usize> {
        let mut pages: Vec<usize> = cache.entries.keys().map(|(_, t)| t.page).collect();
        pages.sort_unstable();
        pages
    }

    #[test]
    fn the_longest_unused_tile_goes_first() {
        let mut cache = cache(30, &[1, 2, 3]);
        keep(&mut cache, &[], &[tile(2), tile(3)]);
        keep(&mut cache, &[], &[tile(1), tile(3)]);
        cache.insert(A, tile(4), (), Grey);
        keep(&mut cache, &[], &[tile(4)]);
        assert_eq!(pages(&cache), [1, 3, 4]);
        assert_eq!(cache.bytes(), 30);
    }

    #[test]
    fn a_colour_tile_counts_four_times() {
        let mut cache = cache(40, &[1, 2, 3]);
        cache.insert(A, tile(4), (), Rgba);
        keep(&mut cache, &[], &[tile(4)]);
        assert_eq!((pages(&cache), cache.bytes()), (vec![4], 40));
    }

    #[test]
    fn a_tile_that_is_not_here_costs_most_unless_its_page_is_known_to_be_grey() {
        let mut cache = cache(100, &[1]);
        let other = |page| Tile {
            full: PixelSize {
                width: 20,
                height: 2,
            },
            ..tile(page)
        };
        assert_eq!(
            cache.share(A, 100).cost(&other(2)),
            4 * 12 * 2,
            "with its border"
        );
        assert_eq!(cache.share(A, 100).cost(&other(1)), 12 * 2);
        cache.insert(A, tile(1), (), Rgba);
        assert_eq!(cache.share(A, 100).cost(&other(1)), 4 * 12 * 2);
        assert_eq!(cache.share(A, 100).cost(&tile(1)), 40);
    }

    #[test]
    fn visible_tiles_stay_even_beyond_the_limit() {
        let mut cache = cache(15, &[1, 2, 3]);
        keep(&mut cache, &[tile(1), tile(2)], &[tile(3)]);
        assert_eq!(pages(&cache), [1, 2]);
        // One that has just arrived must not be dropped either, or it would be asked for
        // again for ever.
        cache.insert(A, tile(4), (), Grey);
        keep(&mut cache, &[tile(1), tile(2), tile(4)], &[]);
        assert_eq!(pages(&cache), [1, 2, 4]);
        keep(&mut cache, &[tile(4)], &[]);
        assert_eq!(pages(&cache), [4], "the others are no longer visible");
    }

    #[test]
    fn replacing_a_tile_does_not_count_it_twice_and_eviction_frees_it() {
        let pixels = Rc::new(());
        let mut cache = TileCache::new(15);
        cache.insert(A, tile(1), Rc::clone(&pixels), Rgba);
        cache.insert(A, tile(1), Rc::clone(&pixels), Grey);
        assert_eq!((cache.bytes(), Rc::strong_count(&pixels)), (10, 2));
        cache.insert(A, tile(2), Rc::new(()), Grey);
        keep(&mut cache, &[tile(2)], &[]);
        assert_eq!((cache.bytes(), Rc::strong_count(&pixels)), (10, 1));
        cache.clear();
        assert_eq!(cache.bytes(), 0);
    }

    #[test]
    fn documents_do_not_mix_and_share_one_limit() {
        let mut cache = cache(30, &[1, 2]);
        assert!(cache.get(B, &tile(1)).is_none());
        assert_eq!(cache.share(B, 15).of_page(1).count(), 0);
        cache.insert(B, tile(1), (), Rgba);
        cache.keep([(B, &tile(1))], [(A, &tile(2))]);
        assert_eq!(cache.bytes(), 40, "only what is visible");
        cache.insert(A, tile(3), (), Grey);
        cache.keep_documents(&[A]);
        assert_eq!((pages(&cache), cache.bytes()), (vec![3], 10));
    }
}
