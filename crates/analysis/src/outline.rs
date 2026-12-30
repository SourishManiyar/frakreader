//! Changes to an outline: what the user can do to its entries, one step at a time.
//!
//! The entries are one list in reading order, each with its level, and never more than one level deeper
//! than the entry before. An entry and all deeper ones that follow it directly are one piece, "with
//! what is below it". Every change is an [`Edit`]: one stretch of the list that is exchanged for
//! another. So it can be taken back without a copy of the whole, and what is shown can follow it.
//!
//! What becomes of the entries below:
//! - One that is moved, indented or outdented takes them along.
//! - One that is outdented comes to stand over those that followed it on its old level. Nothing
//!   changes its place, so the order stays that of the paper.
//! - One that is deleted alone leaves them where they are, one level higher.

use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};

use frakreader_model::{OutlineItem, Target};

/// One stretch of the list is exchanged for another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    at: usize,
    old: Vec<OutlineItem>,
    new: Vec<OutlineItem>,
    /// Which of the new ones each of the old ones is, if it is still there.
    to: Vec<Option<usize>>,
    /// The entry that it is about, before and after. Where there is none, one beside it.
    about: (usize, usize),
}

impl Edit {
    /// Nothing if nothing would be different.
    fn of(
        items: &[OutlineItem],
        range: Range<usize>,
        new: Vec<(Option<usize>, OutlineItem)>,
        about: (usize, usize),
    ) -> Option<Self> {
        let at = range.start;
        let old = items[range].to_vec();
        let (from, new): (Vec<Option<usize>>, Vec<_>) = new.into_iter().unzip();
        let from = from.into_iter().map(|own| own.map(|own| own - at));
        let to = backwards(from, old.len());
        (old != new).then_some(Self {
            at,
            old,
            new,
            to,
            about,
        })
    }

    /// From one outline to another one. Entries with the same words and place are the same.
    pub fn between(old: &[OutlineItem], new: &[OutlineItem]) -> Option<Self> {
        let same = |pairs: &mut dyn Iterator<Item = (&OutlineItem, &OutlineItem)>| {
            pairs.take_while(|(old, new)| old == new).count()
        };
        let start = same(&mut old.iter().zip(new));
        let end = same(&mut old[start..].iter().rev().zip(new[start..].iter().rev()));
        let (range, new) = (start..old.len() - end, &new[start..new.len() - end]);
        let place = |item: &OutlineItem| match &item.target {
            Some(Target::Page(to)) => Some((to.page, to.point.map(|p| p.y.to_bits()))),
            _ => None,
        };
        // The first one is on top.
        let mut known: HashMap<_, Vec<usize>> = HashMap::new();
        for item in range.clone().rev() {
            let own = &old[item];
            known
                .entry((own.title.as_str(), place(own)))
                .or_default()
                .push(item);
        }
        let new = new.iter().map(|item| {
            let from = known.get_mut(&(item.title.as_str(), place(item)));
            (from.and_then(Vec::pop), item.clone())
        });
        Self::of(old, range, new.collect(), (start, start))
    }

    /// Several steps as one. `old` is what the first one began with, and `new` what the last one made.
    pub fn of_steps(old: &[OutlineItem], new: &[OutlineItem], steps: &[Self]) -> Option<Self> {
        let went = |item: usize| steps.iter().try_fold(item, |at, step| step.moved(at));
        let to: Vec<Option<usize>> = (0..old.len()).map(went).collect();
        let from = backwards(to.iter().copied(), new.len());
        // What is the same at both ends is not part of it.
        let stays = |item: usize, now: usize| to[item] == Some(now) && old[item] == new[now];
        let least = old.len().min(new.len());
        let start = (0..least).take_while(|at| stays(*at, *at)).count();
        let ends = (1..=least - start).take_while(|at| stays(old.len() - at, new.len() - at));
        let end = ends.count();
        let new = (start..new.len() - end).map(|now| (from[now], new[now].clone()));
        Self::of(old, start..old.len() - end, new.collect(), (start, start))
    }

    pub fn apply(&self, items: &mut Vec<OutlineItem>) {
        let end = (self.at + self.old.len()).min(items.len());
        items.splice(self.at.min(end)..end, self.new.iter().cloned());
    }

    /// Takes this one back.
    pub fn inverse(&self) -> Self {
        Self {
            at: self.at,
            old: self.new.clone(),
            new: self.old.clone(),
            to: backwards(self.to.iter().copied(), self.new.len()),
            about: (self.about.1, self.about.0),
        }
    }

    /// Where an entry is afterwards, if it is still there.
    pub fn moved(&self, item: usize) -> Option<usize> {
        let Some(inside) = item.checked_sub(self.at) else {
            return Some(item);
        };
        if inside >= self.old.len() {
            return Some(item - self.old.len() + self.new.len());
        }
        self.to[inside].map(|new| self.at + new)
    }

    /// The entries that may be others afterwards, as they are numbered before.
    pub fn range(&self) -> Range<usize> {
        self.at..self.at + self.old.len()
    }

    /// The entry that it is about, or one beside it if that is gone, as they are numbered
    /// afterwards.
    pub fn about(&self) -> usize {
        self.about.1
    }

    /// The words of the entry that it is about: what it is called now, or was called if it is gone.
    pub fn title(&self) -> &str {
        let new = self.about.1.checked_sub(self.at);
        let new = new.and_then(|at| self.new.get(at));
        let old = self.about.0.checked_sub(self.at);
        let old = old.and_then(|at| self.old.get(at));
        let is_new = self.new.len() >= self.old.len();
        let item = if is_new { new.or(old) } else { old.or(new) };
        item.map_or("", |item| item.title.as_str())
    }
}

/// Says for each of `count` places who leads there.
fn backwards(to: impl Iterator<Item = Option<usize>>, count: usize) -> Vec<Option<usize>> {
    let mut from = vec![None; count];
    for (own, to) in to.enumerate() {
        if let Some(to) = to {
            from[to] = Some(own);
        }
    }
    from
}

/// Whether these can be an outline: no entry is more than one level deeper than the one before, and
/// there is no more than a PDF is asked for.
pub fn is_sound(items: &[OutlineItem]) -> bool {
    let mut most = 0;
    let fits = items.iter().all(|item| {
        let fits = item.level <= most && !item.title.is_empty();
        most = (item.level + 1).min(OutlineItem::DEEPEST);
        fits
    });
    fits && items.len() <= OutlineItem::MOST
}

/// The first entry after this one that is not below it.
pub fn end(items: &[OutlineItem], item: usize) -> usize {
    let Some(own) = items.get(item) else {
        return items.len();
    };
    let below = items[item + 1..]
        .iter()
        .take_while(|below| below.level > own.level);
    item + 1 + below.count()
}

/// How many entries are below this one.
pub fn below(items: &[OutlineItem], item: usize) -> usize {
    end(items, item).saturating_sub(item + 1)
}

/// Gives an entry another title. It becomes one line. An empty one changes nothing.
pub fn rename(items: &[OutlineItem], item: usize, title: &str) -> Option<Edit> {
    let title = OutlineItem::one_line(title);
    let own = items.get(item).filter(|_| !title.is_empty())?;
    let new = OutlineItem {
        title,
        ..own.clone()
    };
    Edit::of(items, item..item + 1, vec![(Some(item), new)], (item, item))
}

/// Lets an entry lead elsewhere.
pub fn lead(items: &[OutlineItem], item: usize, target: Target) -> Option<Edit> {
    let new = OutlineItem {
        target: Some(target),
        ..items.get(item)?.clone()
    };
    Edit::of(items, item..item + 1, vec![(Some(item), new)], (item, item))
}

/// Removes an entry, and what is below it as well, or else that goes one level up.
pub fn remove(items: &[OutlineItem], item: usize, with_below: bool) -> Option<Edit> {
    items.get(item)?;
    let end = end(items, item);
    let below = if with_below { end..end } else { item + 1..end };
    let new = below.map(|below| (Some(below), raised(&items[below], -1)));
    let new: Vec<_> = new.collect();
    let left = items.len() - (end - item) + new.len();
    let beside = item.min(left.saturating_sub(1));
    Edit::of(items, item..end, new, (item, beside))
}

fn raised(item: &OutlineItem, by: i32) -> OutlineItem {
    let level = i32::from(item.level) + by;
    OutlineItem {
        level: u16::try_from(level).unwrap_or(0),
        ..item.clone()
    }
}

/// Where an entry that leads there belongs, and on which level: after the last one that begins at or
/// before it, beside that one, or beside the first one below it.
pub fn place_for(items: &[OutlineItem], page: usize, y: f32) -> (usize, u16) {
    let Some(before) = last_begun(items, page, f64::from(y)) else {
        return (0, 0);
    };
    let own = items[before].level;
    let next = items.get(before + 1).map_or(0, |next| next.level);
    (before + 1, own.max(next))
}

/// The section at this height of a page: the last one that starts at or before it. Entries need
/// not be in the order of the pages.
pub fn last_begun(items: &[OutlineItem], page: usize, y: f64) -> Option<usize> {
    let mut best: Option<((usize, f64), usize)> = None;
    for (index, item) in items.iter().enumerate() {
        let Some(Target::Page(target)) = &item.target else {
            continue;
        };
        let start = (target.page, target.point.map_or(0.0, |p| f64::from(p.y)));
        // A point more is only rounding.
        let begun = start.0 < page || (start.0 == page && start.1 <= y + 1.0);
        if begun && best.is_none_or(|(latest, _)| start >= latest) {
            best = Some((start, index));
        }
    }
    best.map(|(_, item)| item)
}

/// Adds an entry before the one that is at `at` now.
pub fn add(items: &[OutlineItem], at: usize, item: OutlineItem) -> Option<Edit> {
    let title = OutlineItem::one_line(&item.title);
    let fits = levels(items, at..at, at)?.contains(&item.level);
    if !fits || title.is_empty() || items.len() >= OutlineItem::MOST {
        return None;
    }
    let new = vec![(None, OutlineItem { title, ..item })];
    Edit::of(items, at..at, new, (at.saturating_sub(1), at))
}

/// The levels on which the entries `piece` could go before `to`, so that no other one gets another
/// parent. Nothing if it does not fit there at all.
fn levels(items: &[OutlineItem], piece: Range<usize>, to: usize) -> Option<RangeInclusive<u16>> {
    if to > items.len() || piece.start < to && to < piece.end {
        return None;
    }
    let before = if to == piece.end { piece.start } else { to };
    let before = before.checked_sub(1).map(|before| items[before].level);
    let after = if to == piece.start { piece.end } else { to };
    let after = items.get(after).map_or(0, |after| after.level);
    let own = &items[piece];
    let deepest = own.iter().map(|item| item.level).max().unwrap_or(0);
    let depth = own.first().map_or(0, |first| deepest - first.level);
    let most = OutlineItem::DEEPEST.checked_sub(depth)?;
    let most = before.map_or(0, |before| before + 1).min(most);
    (after <= most).then_some(after..=most)
}

/// The levels on which an entry could go before `to`, with what is below it.
pub fn levels_at(items: &[OutlineItem], item: usize, to: usize) -> Option<RangeInclusive<u16>> {
    items.get(item)?;
    levels(items, item..end(items, item), to)
}

/// Moves an entry before the one that is at `to` now, with what is below it, and to this level.
pub fn put(items: &[OutlineItem], item: usize, to: usize, level: u16) -> Option<Edit> {
    if !levels_at(items, item, to)?.contains(&level) {
        return None;
    }
    let piece = item..end(items, item);
    let by = i32::from(level) - i32::from(items[item].level);
    let own = piece
        .clone()
        .map(|own| (Some(own), raised(&items[own], by)));
    let others = |range: Range<usize>| range.map(|own| (Some(own), items[own].clone()));
    if to < item {
        let new = own.chain(others(to..item)).collect();
        Edit::of(items, to..piece.end, new, (item, to))
    } else {
        let to = to.max(piece.end);
        let new = others(piece.end..to).chain(own).collect();
        Edit::of(items, item..to, new, (item, item + to - piece.end))
    }
}

/// Moves an entry before the one above it on its level. The first one of its parent goes to the end
/// of what is below the entry before the parent.
pub fn up(items: &[OutlineItem], item: usize) -> Option<Edit> {
    let level = items.get(item)?.level;
    let to = items[..item].iter().rposition(|own| own.level <= level)?;
    put(items, item, to, level)
}

/// Moves an entry behind the next one on its level. The last one of its parent becomes the first one
/// below the entry after the parent.
pub fn down(items: &[OutlineItem], item: usize) -> Option<Edit> {
    let level = items.get(item)?.level;
    let next = end(items, item);
    let is_beside = items.get(next)?.level == level;
    let to = if is_beside {
        end(items, next)
    } else {
        next + 1
    };
    put(items, item, to, level)
}

/// Puts an entry below the one before it on its level.
pub fn indent(items: &[OutlineItem], item: usize) -> Option<Edit> {
    put(items, item, item, items.get(item)?.level + 1)
}

/// Puts an entry beside its parent. Those that followed it on its level are below it then.
pub fn outdent(items: &[OutlineItem], item: usize) -> Option<Edit> {
    items.get(item).filter(|own| own.level > 0)?;
    let piece = item..end(items, item);
    let new = piece
        .clone()
        .map(|own| (Some(own), raised(&items[own], -1)));
    Edit::of(items, piece, new.collect(), (item, item))
}

#[cfg(test)]
mod tests;
