//! The links of a document, and what the index says about them.
//!
//! They come first: what the document says is not inferred. But the links of old papers that
//! arXiv has converted lead about 200 points too high on the right page, so that something
//! else is shown. The index knows the right height.
//!
//! In many others they lead one line too high: onto the last line of the entry before the one that
//! is meant, or of the text before a theorem. How far that is says little, as there may be much
//! space above an entry. So the index notes where the line above each thing is
//! ([`Thing::free`]), and a link is wrong if it leads further up than that.
//!
//! In some of them several targets share one name, such as `lemma.4` for Lemma 1.4 and 2.4. All
//! links to them lead to one of these, often on another page.

use std::collections::HashMap;

use frakreader_model::{
    Aim, Destination, Index, Link, Mention, Place, Point, Rect, Source, Target, Thing, ThingKind,
};

use crate::index::SHOWN;
use crate::index::proofs::named;

/// A link leads to something if it is no further above it than this, in points, or further
/// below it than [`BELOW`].
const ABOVE: f32 = 30.0;
const BELOW: f32 = 25.0;
/// Links that are further above what they name are too high, in points. Of formulas over
/// several lines it is seldom more, and what is known of high links begins at 74.
const HIGH: f32 = 60.0;
/// So many links must be too high to say that they are in general.
const ENOUGH: usize = 3;

/// No page is higher than this, in points. Some programs write a height far beyond it where they know
/// none.
const HIGHEST: f32 = 14_400.0;

/// The height to which a link leads, if it gives one.
fn height(to: &Destination) -> Option<f32> {
    let height = to.point.map(|point| point.y);
    height.filter(|height| height.abs() < HIGHEST)
}

/// How much of the smaller one of two areas is shared.
fn shared(a: &Rect, b: &Rect) -> f32 {
    let wide = a.right.min(b.right) - a.left.max(b.left);
    let high = a.bottom.min(b.bottom) - a.top.max(b.top);
    let area = |r: &Rect| (r.right - r.left) * (r.bottom - r.top);
    wide.max(0.0) * high.max(0.0) / area(a).min(area(b)).max(0.1)
}

/// The mentions that a link shows, by their number.
fn shown_by<'a>(index: &'a Index, page: usize, bounds: &'a Rect) -> impl Iterator<Item = usize> {
    // They are in the order of reading, and one can begin on the page before.
    let page_of = |mention: &Mention| mention.places.first().map_or(0, |place| place.page);
    let from = index.mentions.partition_point(|m| page_of(m) + 1 < page);
    let near = index.mentions[from..].iter().enumerate();
    let near = near.take_while(move |(_, m)| page_of(m) <= page);
    let here = near.filter(move |(_, mention)| {
        let mut places = mention.places.iter().filter(|place| place.page == page);
        places.any(|place| shared(&place.area, bounds) > 0.5)
    });
    here.map(move |(number, _)| from + number)
}

/// What the number means that a link shows, as far as that is definite.
pub fn shows(index: &Index, page: usize, bounds: &Rect) -> Option<Aim> {
    aimed_at(index, page, bounds).map(|(aim, _)| aim.clone())
}

/// Where the number leads that a link shows. Nothing if it shows several that lead to
/// different places, or if that is not definite.
pub fn meant(index: &Index, page: usize, bounds: &Rect) -> Option<Place> {
    aimed_at(index, page, bounds).map(|(_, place)| place)
}

/// The same with what it is.
fn aimed_at<'a>(index: &'a Index, page: usize, bounds: &Rect) -> Option<(&'a Aim, Place)> {
    let mut found: Option<(&Aim, Place)> = None;
    for number in shown_by(index, page, bounds) {
        let mention = &index.mentions[number];
        let target = index
            .target(mention)
            .filter(|_| mention.confidence >= SHOWN)?;
        if found.is_some_and(|(_, other)| other != target) {
            return None;
        }
        found = Some((mention.aim.as_ref()?, target));
    }
    found
}

/// How far above the place that is meant a link leads, in points. Nothing if it leads to
/// another page, or if it is not known what is meant.
fn above(index: &Index, page: usize, link: &Link) -> Option<(Place, f32)> {
    let Target::Page(to) = link.target else {
        return None;
    };
    let height = height(&to)?;
    let target = meant(index, page, &link.bounds)?;
    (target.page == to.page).then_some((target, target.area.top - height))
}

/// Whether nothing else in the paper has the name and number of this, it is stated only once,
/// and nothing of its kind on this page has its number.
fn is_only_one(index: &Index, aim: &Aim, page: usize) -> bool {
    match aim {
        Aim::Thing(thing) => {
            let thing = &index.things[*thing];
            let same = |other: &&Thing| other.kind == thing.kind && other.label == thing.label;
            // Theorem 1.1 and Remark 1.1 may be two things.
            let mut all = index.things.iter().filter(same);
            let others = all
                .clone()
                .filter(|other| other.name.eq_ignore_ascii_case(&thing.name));
            !thing.label.is_empty()
                && thing.also.is_empty()
                && others.count() == 1
                && all.all(|other| other.start.page != page)
        }
        Aim::Entry(entry) => {
            let label = &index.entries[*entry].label;
            let all = index.entries.iter().filter(|other| other.label == *label);
            !label.is_empty() && all.count() == 1
        }
        Aim::Web(_) => false,
    }
}

/// How far above what is meant a link may lead before it shows something else first. Nothing for
/// what may begin higher up than the index says, as a picture does.
fn free(index: &Index, aim: &Aim) -> Option<f32> {
    match aim {
        Aim::Entry(entry) => Some(index.entries[*entry].free),
        Aim::Thing(thing) => {
            let thing = &index.things[*thing];
            let known = [ThingKind::Result, ThingKind::Equation, ThingKind::Section];
            known.contains(&thing.kind).then_some(thing.free)
        }
        Aim::Web(_) => None,
    }
}

/// Where a link should lead, if the document gives a wrong height or none, or a page where the
/// number is not that the link shows.
pub fn corrected(index: &Index, page: usize, link: &Link) -> Option<Destination> {
    let Target::Page(to) = link.target else {
        return None;
    };
    let (aim, target) = aimed_at(index, page, &link.bounds)?;
    let wrong = match height(&to) {
        Some(height) if target.page == to.page => {
            let above = target.area.top - height;
            let shows_another = free(index, aim).is_some_and(|free| above > free);
            shows_another && above <= HIGH || index.high_links && above > ABOVE
        }
        Some(_) => index.high_links && is_only_one(index, aim, to.page),
        // Only the page is given.
        None => target.page == to.page && free(index, aim).is_some(),
    };
    wrong.then(|| Destination {
        page: target.page,
        point: Some(target.point()),
        ..to
    })
}

/// Corrects the links of a page. Gives the numbers of those that lead to another page now.
pub fn correct(index: &Index, page: usize, links: &mut [Link]) -> Vec<usize> {
    let mut moved = Vec::new();
    for (number, link) in links.iter_mut().enumerate() {
        if let Some(target) = corrected(index, page, link) {
            if !matches!(&link.target, Target::Page(before) if before.page == target.page) {
                moved.push(number);
            }
            link.target = Target::Page(target);
        }
    }
    moved
}

/// Notes where a link leads, by page, each place once: other previews end there.
pub fn add_stop(stops: &mut HashMap<usize, Vec<Point>>, link: &Link) {
    if let Target::Page(target) = &link.target
        && let Some(point) = target.point
    {
        let stops = stops.entry(target.page).or_default();
        if !stops.contains(&point) {
            stops.push(point);
        }
    }
}

/// Whether the links lead too high in general. One alone may lead to the upper end of a
/// large formula.
fn are_high(index: &Index, links: &[(usize, Link)]) -> bool {
    // A link may lead to a picture, whose name is below it.
    let floats = [ThingKind::Figure, ThingKind::Table, ThingKind::Algorithm];
    let floats = index.things.iter().filter(|t| floats.contains(&t.kind));
    let floats: Vec<Place> = floats.map(|thing| thing.start).collect();
    let known = links
        .iter()
        .filter_map(|(page, link)| above(index, *page, link))
        .filter(|(place, _)| !floats.contains(place));
    let (high, all) = known.fold((0, 0), |(high, all), (_, above)| {
        (high + usize::from(above > HIGH), all + 1)
    });
    high >= ENOUGH && high * 10 >= all * 9
}

/// How far above what they name the links of a paper usually lead, in points, as far as there are
/// enough of them to say it.
#[derive(Clone, Copy, Debug, Default)]
struct Usual {
    entries: Option<f32>,
    results: Option<f32>,
}

impl Usual {
    fn of(index: &Index, links: &[(usize, Link)]) -> Self {
        let (mut entries, mut results) = (Vec::new(), Vec::new());
        for (page, link) in links {
            let aim = aimed_at(index, *page, &link.bounds).map(|(aim, _)| aim);
            let above = above(index, *page, link).map(|(_, above)| above);
            let Some(above) = above.filter(|above| (-BELOW..=HIGH).contains(above)) else {
                continue;
            };
            match aim {
                Some(Aim::Entry(_)) => entries.push(above),
                Some(Aim::Thing(thing)) if index.things[*thing].kind == ThingKind::Result => {
                    results.push(above);
                }
                _ => {}
            }
        }
        let middle = |mut all: Vec<f32>| {
            all.sort_by(f32::total_cmp);
            (all.len() >= ENOUGH).then(|| all[all.len() / 2])
        };
        Self {
            entries: middle(entries),
            results: middle(results),
        }
    }
}

/// What begins where a link leads.
fn at(index: &Index, to: &Destination, usual: Usual) -> Option<Aim> {
    let height = height(to)?;
    let left = to.point.map_or(0.0, |point| point.x);
    let far = |place: &Place, usual: Option<f32>| {
        let above = place.area.top - height;
        // In the right column, if there are two. The x of a link is often 0.
        let beside = place.column == 0 || left < 1.0 || left < place.area.right;
        // Further down in its first line, a link leads to what comes next.
        let passed = above < (place.area.top - place.area.bottom) / 2.0;
        let far = match usual {
            Some(usual) => (above - usual).abs(),
            None if passed => BELOW + above.abs(),
            None => above.abs(),
        };
        (place.page == to.page && beside && (-BELOW..=ABOVE).contains(&above)).then_some(far)
    };
    let things = index.things.iter().enumerate();
    let things = things.filter_map(|(number, thing)| {
        let usual = usual.results.filter(|_| thing.kind == ThingKind::Result);
        Some((far(&thing.start, usual)?, Aim::Thing(number)))
    });
    let entries = index.entries.iter().enumerate();
    let entries = entries.filter_map(|(number, entry)| {
        Some((far(&entry.start, usual.entries)?, Aim::Entry(number)))
    });
    let all = things.chain(entries);
    all.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, aim)| aim)
}

/// What a link leads to, as far as the index knows it: what it shows comes first, as several
/// things may begin at one place.
pub fn leads_to(index: &Index, page: usize, link: &Link) -> Option<Aim> {
    let Target::Page(to) = &link.target else {
        return None;
    };
    let mut shown = shown_by(index, page, &link.bounds).map(|number| &index.mentions[number]);
    if let (Some(mention), None) = (shown.next(), shown.next())
        && mention.confidence >= SHOWN
        && index.target(mention).is_some_and(|t| t.page == to.page)
    {
        return mention.aim.clone();
    }
    // Where links lead far too high, what is at that height has nothing to do with them.
    if index.high_links {
        return None;
    }
    at(index, to, Usual::default())
}

/// Compares the index with the links of the document, each with its page. A mention that has
/// a link gets its target from there.
pub fn compare(index: &mut Index, links: &[(usize, Link)]) {
    index.high_links = are_high(index, links);
    let usual = Usual::of(index, links);
    for (page, link) in links {
        let Target::Page(to) = &link.target else {
            continue;
        };
        let shown: Vec<usize> = shown_by(index, *page, &link.bounds).collect();
        let [number] = shown.as_slice() else {
            continue;
        };
        let mention = &index.mentions[*number];
        // "Theorem 1.16" may be below the title of a section, and the link above both.
        let nothing_closer = || {
            let label = |aim: &Aim| match aim {
                Aim::Thing(thing) => index.things[*thing].label.as_str(),
                Aim::Entry(entry) => index.entries[*entry].label.as_str(),
                Aim::Web(_) => "",
            };
            let shown = mention.aim.as_ref().map(label);
            shown.is_some_and(|shown| !shown.is_empty())
                && at(index, to, usual).as_ref().map(label) != shown
        };
        let confirmed = match (above(index, *page, link), height(to)) {
            (Some((_, above)), _) if index.high_links => above > -BELOW,
            (Some((_, above)), _) if above > ABOVE => above <= HIGH && nothing_closer(),
            (Some((_, above)), _) => above >= -BELOW,
            // Only the page is given.
            (None, None) => index.target(mention).is_some_and(|t| t.page == to.page),
            (None, Some(_)) => false,
        };
        let aim = if confirmed {
            mention.aim.clone()
        } else if index.high_links {
            None
        } else {
            at(index, to, usual)
        };
        if let Some(aim) = aim {
            let mention = &mut index.mentions[*number];
            (mention.aim, mention.confidence, mention.source) = (Some(aim), 100, Source::Link);
        }
    }
    // The heading "Proof of Theorem 1.1" may have a link as well.
    for number in 0..index.proofs.len() {
        let proof = &index.proofs[number];
        if proof.named {
            let (of, confidence) = named(index, &proof.start);
            let proof = &mut index.proofs[number];
            (proof.of, proof.confidence) = (of, confidence);
        }
    }
}

#[cfg(test)]
mod shown;
#[cfg(test)]
mod tests;
