//! The links of a document with the names of their targets, such as `theorem.2.1`. Only for
//! measuring how well references are inferred: the app does not need the names, and they are
//! not part of [`crate::Document`].

use std::fs::File;
use std::path::Path;

use frakreader_model::{Point, Rect};
use pdfium_render::prelude as p;
use pdfium_render::prelude::PdfPageAnnotationCommon;

use crate::navigation::RawTarget;
use crate::pdfium::PageTransform;
use crate::{Error, Pdfium, Result};

/// A link to a page of the same document.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedLink {
    /// The page it is on.
    pub on: usize,
    pub bounds: Rect,
    pub page: usize,
    pub point: Option<Point>,
    /// Empty if the document has none for this place.
    pub name: String,
}

impl Pdfium {
    /// All links to pages, in the order of the file.
    pub fn named_links(&self, path: &Path) -> Result<Vec<NamedLink>> {
        let document = self.open_document(path, None)?;
        let file = File::open(path).map_err(|e| Error::Document(e.to_string()))?;
        let places = self.open_raw(file, None)?.named_places();
        let mut links = Vec::new();
        let transforms: Vec<Option<PageTransform>> = (0..document.pages())
            .map(|page| document.transform_of(page))
            .collect();
        for on in 0..document.pages() {
            let page = document.open_apart(on)?;
            let Some(to_top_left) = transforms[on] else {
                continue;
            };
            for annotation in page.annotations().iter() {
                let p::PdfPageAnnotation::Link(link) = &annotation else {
                    continue;
                };
                let (Ok(link), Ok(bounds)) = (link.link(), annotation.bounds()) else {
                    continue;
                };
                let target = document.raw_target(link.action(), || link.destination());
                let Some(RawTarget::Page { page, point, .. }) = target else {
                    continue;
                };
                let given = annotation.creator().filter(|name| !name.is_empty());
                let name = given.or_else(|| {
                    let (x, y) = point.map_or((None, None), |(x, y)| (x, Some(y)));
                    let near = |a: Option<f32>, b: Option<f32>| match (a, b) {
                        (Some(a), Some(b)) => (a - b).abs() < 0.01,
                        (a, b) => a.is_none() && b.is_none(),
                    };
                    let mut here = places
                        .iter()
                        .filter(|place| place.1 == page && near(place.2, x) && near(place.3, y));
                    here.next().map(|place| place.0.clone())
                });
                let point = point.zip(transforms[page]).map(|((x, y), to_top_left)| {
                    let (x, y) = to_top_left.point(x.unwrap_or(0.0), y);
                    Point { x, y }
                });
                links.push(NamedLink {
                    on,
                    bounds: to_top_left.rect(&bounds),
                    page,
                    point,
                    name: name.unwrap_or_default(),
                });
            }
        }
        Ok(links)
    }
}
