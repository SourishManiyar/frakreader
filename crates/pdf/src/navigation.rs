//! Links, the outline and their targets, as PDFium reports them.

use std::collections::HashSet;

use frakreader_model::{Destination, Link, OutlineItem, Point, Rect, Target, WebAddress};
use pdfium_render::prelude as p;

use crate::Result;
use crate::pdfium::{PageTransform, PdfiumDocument};

/// More links than this on one page are ignored.
const MAX_LINKS: usize = 5000;

/// The titles of an outline together. The other limits are those of [`OutlineItem`].
const MAX_ALL_TITLES: usize = 2_000_000;

/// The time for this call is up, see [`crate::Document::links`].
pub struct NotYet;

/// The entries, still without the targets they have in the file.
pub type RawOutline = Vec<(OutlineItem, Option<RawTarget>)>;

/// A target in the coordinates of the file.
#[derive(Clone)]
pub enum RawTarget {
    Page {
        page: usize,
        /// The horizontal position may be missing.
        point: Option<(Option<f32>, f32)>,
        zoom: Option<f32>,
    },
    Web(WebAddress),
}

/// Whether two positions are the same link. PDFium counts from any annotation to the next
/// link, so one that follows other annotations is reported several times.
fn same(a: &Link, b: &Link) -> bool {
    a.bounds == b.bounds && a.target == b.target
}

impl PdfiumDocument {
    pub fn read_links(
        &self,
        page: &p::PdfPage<'static>,
        to_top_left: &PageTransform,
    ) -> Result<Option<Vec<Link>>> {
        let budget = self.budget();
        let mut links: Vec<Link> = Vec::new();
        for link in page.links().iter().take(MAX_LINKS) {
            let Ok(bounds) = link.rect() else { continue };
            let bounds = to_top_left.rect(&bounds);
            if !is_visible(&bounds) {
                continue;
            }
            let target = self.raw_target(link.action(), || link.destination());
            let Some(target) = target else { continue };
            let Ok(target) = self.resolve(target, &budget) else {
                return Ok(None);
            };
            let link = Link { bounds, target };
            if !links.last().is_some_and(|last| same(last, &link)) {
                links.push(link);
            }
        }
        Ok(Some(links))
    }

    /// Copies the outline out of PDFium, all at once, as its entries cannot be kept.
    pub fn read_outline(&self, outline: &p::PdfBookmarks<'_>) -> RawOutline {
        let mut items = Vec::new();
        // Damaged outlines contain themselves.
        let mut seen = HashSet::new();
        let mut waiting: Vec<_> = outline.root().map(|item| (item, 0)).into_iter().collect();
        let mut length = 0;
        while let Some((item, level)) = waiting.pop() {
            if items.len() == OutlineItem::MOST
                || length > MAX_ALL_TITLES
                || !seen.insert(item.clone())
            {
                continue;
            }
            let title = item.title().unwrap_or_default();
            length += title.len();
            let target = self.raw_target(item.action(), || item.destination());
            items.push((
                OutlineItem {
                    title: one_line(&title),
                    level,
                    target: None,
                },
                target,
            ));
            // The children come first, so they go on top.
            waiting.extend(item.next_sibling().map(|next| (next, level)));
            let below = (level + 1).min(OutlineItem::DEEPEST);
            waiting.extend(item.first_child().map(|child| (child, below)));
        }
        items
    }

    /// The target of a link or an outline entry, if we go there. The action comes first:
    /// for a link into another file, PDFium also gives a destination, which would lead to a
    /// page of this document that has nothing to do with it.
    pub(crate) fn raw_target<'a>(
        &self,
        action: Option<p::PdfAction<'a>>,
        destination: impl FnOnce() -> Option<p::PdfDestination<'a>>,
    ) -> Option<RawTarget> {
        match action {
            Some(p::PdfAction::Uri(uri)) => WebAddress::new(&uri.uri().ok()?).map(RawTarget::Web),
            Some(p::PdfAction::LocalDestination(local)) => {
                self.raw_destination(&local.destination().ok()?)
            }
            Some(_) => None,
            None => self.raw_destination(&destination()?),
        }
    }

    fn raw_destination(&self, from: &p::PdfDestination<'_>) -> Option<RawTarget> {
        use p::PdfDestinationViewSettings as V;

        let page = usize::try_from(from.page_index().ok()?).ok()?;
        if page >= self.pages() {
            return None;
        }
        // A destination with a broken position still names a page.
        let (point, zoom) = match from.view_settings().unwrap_or(V::Unknown) {
            V::SpecificCoordinatesAndZoom(x, y, zoom) => {
                (y.map(|y| (x.map(|x| x.value), y.value)), zoom)
            }
            V::FitPageHorizontallyToWindow(y) | V::FitBoundsHorizontallyToWindow(y) => {
                (y.map(|y| (None, y.value)), None)
            }
            V::FitPageToRectangle(rect) => {
                (Some((Some(rect.left().value), rect.top().value)), None)
            }
            _ => (None, None),
        };
        let zoom = zoom.filter(|zoom| zoom.is_finite() && *zoom > 0.0);
        Some(RawTarget::Page { page, point, zoom })
    }

    /// Finds the point as seen on the page. That page may have to be opened for this.
    pub fn resolve(
        &self,
        target: RawTarget,
        budget: &Budget,
    ) -> std::result::Result<Target, NotYet> {
        let (page, point, zoom) = match target {
            RawTarget::Web(address) => return Ok(Target::Web(address)),
            RawTarget::Page { page, point, zoom } => (page, point, zoom),
        };
        let mut seen = None;
        if let Some((x, y)) = point
            && let Some(to_top_left) = self.transform(page, budget)?
        {
            let (x, y) = to_top_left.point(x.unwrap_or(0.0), y);
            seen = (x.is_finite() && y.is_finite()).then_some(Point { x, y });
        }
        Ok(Target::Page(Destination {
            page,
            point: seen,
            zoom,
        }))
    }
}

/// Every entry has words to click on.
fn one_line(title: &str) -> String {
    let line = OutlineItem::one_line(title);
    if line.is_empty() { "…".into() } else { line }
}

fn is_visible(rect: &Rect) -> bool {
    // False for NaN as well.
    rect.right - rect.left > 0.0 && rect.bottom - rect.top > 0.0
}

/// How long one call may go on opening pages. Every call may open at least one, so that
/// asking again gets further.
pub struct Budget {
    end: std::time::Instant,
    opened: std::cell::Cell<bool>,
}

impl Budget {
    pub fn new(time: std::time::Duration) -> Self {
        Self {
            end: std::time::Instant::now() + time,
            opened: std::cell::Cell::new(false),
        }
    }

    pub fn may_open_a_page(&self) -> bool {
        !self.opened.replace(true) || std::time::Instant::now() < self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_one_short_line() {
        assert_eq!(one_line(" 1\tThe\r\n path\0 "), "1 The path");
        assert_eq!(one_line("\n"), "…");
        assert_eq!(
            one_line(&"ä".repeat(9999)).chars().count(),
            OutlineItem::LONGEST
        );
    }
}
