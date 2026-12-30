//! Results that the user has pinned. They belong to a paper and are saved with its hash:
//! where they are, never what is written there.

use frakreader_analysis::{Needs, Part, passage};
use frakreader_model::{Destination, Rect, Target};
use frakreader_render::{Strip, View};
use frakreader_store::Pin;

use crate::inferred::Sure;
use crate::preview::{Excerpt, Known, title};

/// Two areas that differ by less than this are the same, in points.
const SAME: f32 = 1.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Pinned {
    target: Destination,
    parts: Vec<Part>,
    /// How sure it is that this was meant, unless the document says so.
    inferred: Option<Sure>,
    /// Read from the page when it is first shown.
    title: Option<String>,
}

fn is_same_area(a: &Rect, b: &Rect) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < SAME;
    near(a.left, b.left) && near(a.top, b.top) && near(a.right, b.right) && near(a.bottom, b.bottom)
}

impl Pinned {
    /// Nothing while it is not known what the excerpt shows.
    pub fn new(excerpt: &Excerpt, inferred: Option<Sure>) -> Option<Self> {
        let found = excerpt.passage()?;
        Some(Self {
            target: excerpt.target(),
            parts: found.parts.clone(),
            inferred,
            title: Some(title(found, excerpt.target().page)),
        })
    }

    pub fn from_saved(pin: &Pin) -> Self {
        let parts = pin.parts.iter();
        Self {
            target: Destination {
                page: pin.page,
                point: pin.point,
                zoom: None,
            },
            parts: parts.map(|&(page, area)| Part { page, area }).collect(),
            inferred: pin.inferred.map(Sure::of),
            title: None,
        }
    }

    pub fn to_saved(&self) -> Pin {
        Pin {
            page: self.target.page,
            point: self.target.point,
            parts: self.parts.iter().map(|p| (p.page, p.area)).collect(),
            inferred: self.inferred.map(Sure::confidence),
        }
    }

    /// Whether both show the same, whichever links led to them.
    pub fn is_same(&self, other: &Self) -> bool {
        let mut parts = self.parts.iter().zip(&other.parts);
        self.parts.len() == other.parts.len()
            && parts.all(|(a, b)| a.page == b.page && is_same_area(&a.area, &b.area))
    }

    pub fn page(&self) -> usize {
        self.target.page
    }

    pub fn target(&self) -> Target {
        Target::Page(self.target)
    }

    pub fn label(&self) -> Option<&'static str> {
        self.inferred.map(Sure::label)
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// Finds out what it is called, unless that is known. Returns the page whose text is
    /// needed.
    pub fn find_title(&mut self, known: &Known<'_>) -> Option<usize> {
        if self.title.is_some() || self.target.page >= known.view.pages() {
            return None;
        }
        match passage(known, self.target.page, self.target.point) {
            Err(Needs(page)) => Some(page),
            Ok(found) => {
                self.title = Some(title(&found, self.target.page));
                None
            }
        }
    }

    /// As it is drawn in a space of so many pixels, at most at the scale `most`. Nothing
    /// until the sizes of its pages are known.
    pub fn strip(&self, view: &View, width: f64, most: f64) -> Option<Strip> {
        let widths = self.parts.iter().map(|part| {
            let seen = view.as_seen(part.page, &part.area);
            seen.right - seen.left
        });
        let scale = Strip::scale_for(widths.fold(1.0, f32::max), width, most);
        let mut strip = Strip::new(scale, view.arrangement().turn);
        for part in &self.parts {
            strip.push(part.page, view.known_size(part.page)?, &part.area);
        }
        Some(strip)
    }
}
