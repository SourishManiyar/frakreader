//! Going from one reference to the next with the keyboard: which one comes next is plain code. What
//! the viewer does with the one that is chosen is in `viewer/chosen.rs`.

use std::cmp::Ordering;

use frakreader_model::{Point, Rect};
use frakreader_render::Place;

use crate::inferred::Allowed;
use crate::page::{LinkId, Origin};
use crate::tab::Tab;

/// What the keyboard goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Among {
    /// Links and references.
    References,
    /// Results, the numbers of formulas and entries, where they are themselves.
    Things,
}

/// The one that has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chosen {
    pub id: LinkId,
    pub among: Among,
    /// Where it is, to find it again when the paper has been read, or was corrected.
    bounds: Rect,
    index_number: u64,
}

/// The way that the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    pub among: Among,
    pub forward: bool,
}

/// Where that leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next<T> {
    At(T),
    /// It is not known yet what is on this page.
    Unknown(usize),
    /// There is no other one.
    None,
}

/// The one after or before the chosen one, or, if none is in view, the first or the last that is.
///
/// `on` gives those on a page in the order of reading, or nothing if they are not known yet. `side`
/// says of each whether it is above the window, in view, or below. `from` is the page in view with
/// which the search begins if there is none that is chosen, and `pages` how many there are.
pub fn next<T: Copy + PartialEq>(
    chosen: Option<(usize, T)>,
    from: usize,
    pages: usize,
    forward: bool,
    on: impl Fn(usize) -> Option<Vec<T>>,
    side: impl Fn(&T) -> Ordering,
) -> Next<T> {
    let chosen = chosen.filter(|(_, own)| side(own) == Ordering::Equal);
    let mut page = chosen.map_or(from, |(page, _)| page);
    let mut left = chosen;
    loop {
        let Some(mut here) = on(page) else {
            return Next::Unknown(page);
        };
        if !forward {
            here.reverse();
        }
        let found = match left.take() {
            Some((_, own)) => {
                let at = here.iter().position(|other| *other == own);
                here.get(at.map_or(0, |at| at + 1)).copied()
            }
            None => {
                let behind = if forward {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
                let seen = here.iter().find(|own| side(own) == Ordering::Equal);
                let further = here.iter().find(|own| side(own) != behind);
                seen.or(further).copied()
            }
        };
        if let Some(found) = found {
            return Next::At(found);
        }
        let beside = if forward {
            Some(page + 1).filter(|page| *page < pages)
        } else {
            page.checked_sub(1)
        };
        match beside {
            Some(beside) => page = beside,
            None => return Next::None,
        }
    }
}

impl Tab {
    /// The references or the things on a page in the order of reading, one for all its parts.
    /// Nothing until they are known.
    fn stops_on(&self, page: usize, among: Among, allowed: Allowed) -> Option<Vec<LinkId>> {
        if !self.has_links(page) {
            return None;
        }
        let layer = self.text(page);
        let order = |bounds: &Rect| {
            let start = Point {
                x: bounds.left + 1.0,
                y: (bounds.top + bounds.bottom) / 2.0,
            };
            // The text knows the columns. Without one the lines have to do.
            let char = layer.and_then(|layer| layer.char_at(start, None));
            (char.unwrap_or(0), start.y, start.x)
        };
        let mut all: Vec<((usize, f32, f32), LinkId)> = match among {
            Among::References => self
                .links_of(page, allowed)
                .filter(|(id, _)| self.first_part(*id) == *id)
                .map(|(id, link)| (order(&link.bounds), id))
                .collect(),
            Among::Things => {
                let own = self.things_on(page);
                own.map(|(id, link)| (order(&link.bounds), id)).collect()
            }
        };
        all.sort_by(|((a, y, x), _), ((b, other_y, other_x), _)| {
            let line = y.total_cmp(other_y).then_with(|| x.total_cmp(other_x));
            a.cmp(b).then(line)
        });
        Some(all.into_iter().map(|(_, id)| id).collect())
    }

    /// The first part of a link that goes on in the next line.
    fn first_part(&self, id: LinkId) -> LinkId {
        let whole = self.whole_link(id);
        whole.map_or(id, |whole| LinkId {
            index: whole.first,
            ..id
        })
    }

    /// Where a link is, in the window, with all its parts.
    fn parts_in_window(&self, id: LinkId) -> Vec<Place> {
        let Some(view) = &self.view else {
            return Vec::new();
        };
        let whole = self.whole_link(id);
        let parts: Vec<LinkId> = whole.map_or(vec![id], |whole| whole.parts().collect());
        let parts = parts.into_iter().filter_map(|id| self.link(id));
        parts
            .map(|link| view.place_from_window(id.page, &link.bounds))
            .collect()
    }

    /// Whether something is above the window, in view, or below it.
    fn side_of(&self, id: &LinkId) -> Ordering {
        let height = self
            .view
            .as_ref()
            .map_or(0.0, |v| f64::from(v.window().height));
        match self.parts_in_window(*id).first() {
            Some(first) if first.top + first.height <= 0.0 => Ordering::Less,
            Some(first) if first.top >= height => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }

    /// Goes on from the one that is chosen. If the next page is not known yet, that is where to
    /// go, and to ask again.
    pub fn choose_next(&mut self, way: Way, allowed: Allowed) -> Next<LinkId> {
        let Some(view) = &self.view else {
            return Next::None;
        };
        let seen = view.pages_in_view();
        let from = if way.forward {
            seen.start
        } else {
            seen.end.saturating_sub(1)
        };
        let pages = view.pages();
        let chosen = self.chosen().filter(|own| own.among == way.among);
        let next = next(
            chosen.map(|own| (own.id.page, own.id)),
            from,
            pages,
            way.forward,
            |page| self.stops_on(page, way.among, allowed),
            |id| self.side_of(id),
        );
        if let Next::At(id) = next {
            self.choose(id, way.among);
        }
        next
    }

    pub fn choose(&mut self, id: LinkId, among: Among) {
        let bounds = self.link(id).map(|link| link.bounds);
        self.chosen = bounds.map(|bounds| Chosen {
            id,
            among,
            bounds,
            index_number: self.index_number,
        });
    }

    /// The one that has the keyboard, if it is still there.
    pub fn chosen(&self) -> Option<Chosen> {
        let chosen = self.chosen?;
        if chosen.index_number == self.index_number || chosen.id.origin == Origin::Document {
            return self.link(chosen.id).is_some().then_some(chosen);
        }
        // The numbers of what was inferred have changed.
        let page = self.stops_on(chosen.id.page, chosen.among, Allowed::ALL)?;
        let same = |id: &LinkId| {
            self.link(*id)
                .is_some_and(|link| link.bounds == chosen.bounds)
        };
        let id = page.into_iter().find(same)?;
        Some(Chosen { id, ..chosen })
    }

    /// Where the chosen one is in view, each part on its own.
    pub fn chosen_in_view(&self) -> Vec<Place> {
        let Some(chosen) = self.chosen() else {
            return Vec::new();
        };
        if self.side_of(&chosen.id) != Ordering::Equal {
            return Vec::new();
        }
        self.parts_in_window(chosen.id)
    }

    /// How far to scroll so that the chosen one is seen, with this space above and below it.
    pub fn scroll_to_chosen(&self, space: f64) -> Option<f64> {
        let window = f64::from(self.view.as_ref()?.window().height);
        let parts = self.parts_in_window(self.chosen()?.id);
        let top = parts.first()?.top;
        let bottom = parts.last().map_or(top, |last| last.top + last.height);
        let space = space.min(window / 4.0);
        if top < 0.0 {
            Some(top - space)
        } else if bottom > window {
            Some(bottom + space - window)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three pages with numbers for references: those from 20 on are below the window, those
    /// below 10 above it.
    fn step(chosen: Option<(usize, u32)>, from: usize, forward: bool) -> Next<u32> {
        let on = |page: usize| match page {
            0 => Some(vec![1, 2]),
            1 => Some(vec![9, 10, 11, 20]),
            2 => Some(Vec::new()),
            3 => Some(vec![40]),
            _ => None,
        };
        let side = |own: &u32| match own {
            0..10 => Ordering::Less,
            10..20 => Ordering::Equal,
            _ => Ordering::Greater,
        };
        next(chosen, from, 6, forward, on, side)
    }

    #[test]
    fn it_begins_with_the_first_or_the_last_one_in_view() {
        assert_eq!(step(None, 1, true), Next::At(10));
        assert_eq!(step(None, 1, false), Next::At(11));
    }

    #[test]
    fn it_goes_on_in_the_order_of_reading_and_over_pages() {
        assert_eq!(step(Some((1, 10)), 1, true), Next::At(11));
        assert_eq!(step(Some((1, 11)), 1, true), Next::At(20));
        assert_eq!(step(Some((1, 11)), 1, false), Next::At(10));
        assert_eq!(step(Some((1, 10)), 1, false), Next::At(9));
    }

    #[test]
    fn if_the_chosen_one_is_out_of_view_it_begins_anew() {
        assert_eq!(step(Some((0, 2)), 1, true), Next::At(10));
        assert_eq!(step(Some((3, 40)), 1, false), Next::At(11));
    }

    #[test]
    fn a_page_without_any_is_passed_over_and_an_unknown_one_is_named() {
        let all = |_: &u32| Ordering::Equal;
        let on =
            |page: usize| (page != 2).then(|| if page == 1 { vec![] } else { vec![page as u32] });
        assert_eq!(next(Some((0, 0)), 0, 2, true, on, all), Next::None);
        assert_eq!(next(Some((0, 0)), 0, 9, true, on, all), Next::Unknown(2));
        assert_eq!(next(Some((3, 3)), 3, 9, false, on, all), Next::Unknown(2));
        assert_eq!(next(Some((0, 0)), 0, 9, false, on, all), Next::None);
    }

    /// Nothing is in view, but something is further on.
    #[test]
    fn if_none_is_in_view_it_is_the_nearest_in_this_direction() {
        let side = |own: &u32| own.cmp(&5);
        let on = |page: usize| Some(if page == 0 { vec![1, 2, 8, 9] } else { vec![] });
        assert_eq!(next(None, 0, 2, true, on, side), Next::At(8));
        assert_eq!(next(None, 0, 2, false, on, side), Next::At(2));
    }
}
