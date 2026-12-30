//! Applies what the user has put right to the index of a paper.
//!
//! The index stays as the rules made it. What comes out is another one, and everything else
//! in the app sees only that.
//!
//! **What is applied to the wrong thing is worse than what is not applied.** So a correction
//! has to find its place again by page and position, and by the kind and number of what stood
//! there. In doubt nothing happens, and the reason is given.
//!
//! What counts if there are several:
//!
//! - The order in which they come makes no difference. Each looks for its place in the index as the rules made
//!   it, so none depends on another one, except that a proof may be one that the user has shown.
//! - Of two about the same thing the later one wins. What a proof proves and where it ends are two
//!   things.
//! - If the rules say the same by now, nothing changes but who says it.
//! - What a proof proves is given as a whole: all its results, or nothing.

use std::sync::Arc;

use frakreader_model::{
    Aim, Anchor, ByHand, Change, Correction, Identity, Index, Mention, NeedByHand, Place, Proof,
    Quote, Rect, Source, ThingKind, Was,
};

use crate::depends::{Dependencies, Need, On};
use crate::index::SHOWN;
use crate::index::proofs::named;

/// How far something may have moved, in points, if its kind and number are the same.
const MOVED: f32 = 24.0;
/// The same if there are several with this number on the page: then the nearest one, and the others
/// must be further away than this.
const NEAR: f32 = 8.0;
/// If nothing but the place is known: it has to be this one, and nothing else may be so near.
const SAME: f32 = 1.0;
const ALONE: f32 = 6.0;
/// How much of the smaller of two references has to be shared to be about the same words, and
/// how much of the larger to be the same ones.
const TOUCHES: f32 = 0.5;
const EQUAL: f32 = 0.7;
/// So many letters tell an entry without a label.
const LETTERS: usize = 40;

/// Why a correction was not applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// What it is about does not stand there any more.
    NotThere,
    /// It cannot be told which of several things it is about.
    Unsure,
    /// The end is before the beginning.
    EndsBefore,
    /// A result does not need itself.
    Itself,
    /// The paper has a password, and what it is about was not saved.
    NotSaved,
}

/// What came of it.
#[derive(Clone, Debug)]
pub struct Corrected {
    /// The same one in memory if nothing was applied.
    pub index: Arc<Index>,
    /// Those that were not applied, by when they were made.
    pub failed: Vec<(i64, Why)>,
    /// Those that make no difference, because later ones are about the same thing.
    pub replaced: Vec<i64>,
}

/// How far two places are from each other in height. Nothing on another page, or in the other
/// column.
fn distance(a: &Place, b: &Place) -> Option<f32> {
    let beside = a.area.left < b.area.right + 1.0 && b.area.left < a.area.right + 1.0;
    (a.page == b.page && beside).then(|| (a.area.top - b.area.top).abs())
}

/// Whether the line `end` is above the one with `start`.
pub fn ends_before(start: &Place, end: &Place) -> bool {
    let at = |place: &Place| (place.page, place.column);
    at(end) < at(start) || at(end) == at(start) && end.area.bottom <= start.area.top
}

fn letters(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).take(LETTERS).collect()
}

/// What something is, to find it again. Nothing for an address.
pub fn anchor(index: &Index, aim: &Aim) -> Option<Anchor> {
    let (place, what) = match aim {
        Aim::Thing(number) => {
            let thing = index.things.get(*number)?;
            let what = Identity {
                kind: Some(thing.kind),
                name: thing.name.clone(),
                label: thing.label.clone(),
            };
            (thing.start, what)
        }
        Aim::Entry(number) => {
            let entry = index.entries.get(*number)?;
            let what = Identity {
                kind: None,
                name: letters(&entry.text),
                label: entry.label.clone(),
            };
            (entry.start, what)
        }
        Aim::Web(_) => return None,
    };
    let what = Some(what);
    Some(Anchor { place, what })
}

/// The only one that is near enough, by its distance.
fn only<T: Clone>(found: &[(f32, T)]) -> Result<T, Why> {
    match found {
        [] => Err(Why::NotThere),
        [(_, one)] => Ok(one.clone()),
        _ => {
            let mut all: Vec<&(f32, T)> = found.iter().collect();
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            let clear = all[0].0 <= SAME && all[1].0 > NEAR;
            clear.then(|| all[0].1.clone()).ok_or(Why::Unsure)
        }
    }
}

/// Finds something again. With `stated` only where it is stated, and not where it is stated
/// once more, as in the introduction.
pub fn find(index: &Index, anchor: &Anchor, stated: bool) -> Result<Aim, Why> {
    let place = &anchor.place;
    let things = index.things.iter().enumerate();
    let entries = index.entries.iter().enumerate();
    let Some(what) = &anchor.what else {
        // Everything that begins near it.
        let things = things.map(|(number, thing)| (&thing.start, Aim::Thing(number)));
        let entries = entries.map(|(number, entry)| (&entry.start, Aim::Entry(number)));
        let near = things.chain(entries);
        let near = near.filter_map(|(at, aim)| Some((distance(at, place)?, aim)));
        let near: Vec<_> = near.filter(|(far, _)| *far <= ALONE).collect();
        return match near.as_slice() {
            [(far, aim)] if *far <= SAME => Ok(aim.clone()),
            [] => Err(Why::NotThere),
            _ => Err(Why::Unsure),
        };
    };
    let found: Vec<(f32, Aim)> = match what.kind {
        Some(kind) => things
            .filter(|(_, thing)| {
                thing.kind == kind
                    && thing.label == what.label
                    && thing.name.eq_ignore_ascii_case(&what.name)
            })
            .filter_map(|(number, thing)| {
                let also = thing.also.iter().filter(|_| !stated);
                let far = std::iter::once(&thing.start).chain(also);
                let far = far.filter_map(|at| distance(at, place));
                // Titles without a number all look alike here.
                let same = !what.label.is_empty() || kind != ThingKind::Section;
                let most = if same { MOVED } else { NEAR };
                let far = far.filter(|far| *far <= most).min_by(f32::total_cmp)?;
                Some((far, Aim::Thing(number)))
            })
            .collect(),
        None => entries
            .filter(|(_, entry)| {
                entry.label == what.label
                    && (!what.label.is_empty() || letters(&entry.text) == what.name)
            })
            .filter_map(|(number, entry)| {
                let far = distance(&entry.start, place).filter(|far| *far <= MOVED)?;
                Some((far, Aim::Entry(number)))
            })
            .collect(),
    };
    only(&found)
}

fn find_result(index: &Index, anchor: &Anchor, stated: bool) -> Result<usize, Why> {
    match find(index, anchor, stated)? {
        Aim::Thing(number) if index.things[number].kind == ThingKind::Result => Ok(number),
        _ => Err(Why::NotThere),
    }
}

fn find_results(index: &Index, of: &[Anchor]) -> Result<Vec<usize>, Why> {
    let mut found = Vec::new();
    for anchor in of {
        let one = find_result(index, anchor, false)?;
        if !found.contains(&one) {
            found.push(one);
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The number that a reference shows: "3.2" of "Theorem 3.2(ii)", "12" of "[12, Theorem 5]".
fn number_in(text: &str) -> String {
    let mut parts = text.split(|c: char| c.is_whitespace() || "()[]{},;:".contains(c));
    let number = parts.find(|part| part.contains(|c: char| c.is_ascii_digit()));
    let number = number.map(|part| part.trim_matches(|c: char| !c.is_alphanumeric()));
    number.map_or_else(|| letters(text), str::to_lowercase)
}

/// How much of the smaller and of the larger one of two references is shared.
fn shared(a: &[Place], b: &[Place]) -> (f32, f32) {
    let area = |r: &Rect| (r.right - r.left).max(0.0) * (r.bottom - r.top).max(0.0);
    let all = |places: &[Place]| places.iter().map(|p| area(&p.area)).sum::<f32>().max(0.01);
    let both = a.iter().flat_map(|a| b.iter().map(move |b| (a, b)));
    let both = both.filter(|(a, b)| a.page == b.page).map(|(a, b)| {
        area(&Rect {
            left: a.area.left.max(b.area.left),
            top: a.area.top.max(b.area.top),
            right: a.area.right.min(b.area.right),
            bottom: a.area.bottom.min(b.area.bottom),
        })
    });
    let both: f32 = both.sum();
    let (a, b) = (all(a), all(b));
    (both / a.min(b), both / a.max(b))
}

/// The reference that a correction is about. Nothing if there is none at these words, so that one has to
/// be made.
fn find_mention(index: &Index, places: &[Place], was: &Was) -> Result<Option<usize>, Why> {
    let Some(first) = places.first() else {
        return Err(Why::NotThere);
    };
    let page = |mention: &Mention| mention.places.first().map_or(0, |place| place.page);
    // They are in the order of reading, and one can begin on the page before.
    let from = index.mentions.partition_point(|m| page(m) + 1 < first.page);
    let last = places.iter().map(|place| place.page).max();
    let near = index.mentions[from..].iter().enumerate();
    let near = near.take_while(|(_, mention)| Some(page(mention)) <= last);
    let near: Vec<(usize, f32)> = near
        .filter_map(|(number, mention)| {
            let (smaller, larger) = shared(places, &mention.places);
            (smaller > TOUCHES).then_some((from + number, larger))
        })
        .collect();
    let equal = |all: &[(usize, f32)]| {
        let mut equal = all.iter().filter(|(_, share)| *share > EQUAL);
        match (equal.next(), equal.next()) {
            (Some((one, _)), None) => Ok(Some(*one)),
            (None, _) => Ok(None),
            _ => Err(Why::Unsure),
        }
    };
    match was {
        // They may be a part of something longer.
        Was::Words => equal(&near),
        Was::Reference(text) if !text.is_empty() => {
            let same = |(number, _): &&(usize, f32)| {
                number_in(&index.mentions[*number].text) == number_in(text)
            };
            let same: Vec<_> = near.iter().filter(same).copied().collect();
            match same.as_slice() {
                [(one, _)] => Ok(Some(*one)),
                [] if near.is_empty() => Ok(None),
                [] => Err(Why::NotThere),
                _ => equal(&same)?.map(Some).ok_or(Why::Unsure),
            }
        }
        _ if near.is_empty() => Ok(None),
        _ => equal(&near)?.map(Some).ok_or(Why::Unsure),
    }
}

/// A proof that corrections are about.
struct Slot {
    /// Those that say something about it, by when they were made.
    by: Vec<i64>,
    /// Its number in the index as the rules made it. Nothing for one that only the user knows.
    known: Option<usize>,
    at: Place,
    of: Option<Vec<usize>>,
    end: Option<Place>,
}

struct Work<'a> {
    base: &'a Index,
    index: Index,
    /// The latest first.
    all: Vec<&'a Correction>,
    failed: Vec<(i64, Why)>,
    replaced: Vec<i64>,
    applied: bool,
}

/// The corrected index of a paper. `index` is the one that the rules made.
pub fn correct(index: &Arc<Index>, corrections: &[Correction]) -> Corrected {
    if corrections.is_empty() {
        return Corrected {
            index: Arc::clone(index),
            failed: Vec::new(),
            replaced: Vec::new(),
        };
    }
    let mut all: Vec<&Correction> = corrections.iter().collect();
    all.sort_by_key(|own| std::cmp::Reverse(own.made));
    let mut work = Work {
        base: index,
        index: Index {
            by_hand: ByHand::default(),
            ..Index::clone(index)
        },
        all,
        failed: Vec::new(),
        replaced: Vec::new(),
        applied: false,
    };
    // Whether a formula counts as a result depends on where that ends, and what a heading
    // names on its references.
    work.ends();
    let new = work.references();
    work.proofs();
    work.needs();
    work.insert(new);
    let mut corrected = Corrected {
        index: if work.applied {
            Arc::new(work.index)
        } else {
            Arc::clone(index)
        },
        failed: work.failed,
        replaced: work.replaced,
    };
    corrected.failed.sort_by_key(|(made, _)| *made);
    corrected.replaced.sort_unstable();
    corrected
}

impl Work<'_> {
    fn ends(&mut self) {
        let mut done: Vec<usize> = Vec::new();
        for own in self.all.clone() {
            let Change::StatementEnd { of, end } = &own.change else {
                continue;
            };
            let thing = match find_result(self.base, of, true) {
                Ok(thing) => thing,
                Err(why) => {
                    self.failed.push((own.made, why));
                    continue;
                }
            };
            let start = self.base.things[thing].start;
            if ends_before(&start, end) {
                self.failed.push((own.made, Why::EndsBefore));
                continue;
            }
            if done.contains(&thing) {
                self.replaced.push(own.made);
                continue;
            }
            done.push(thing);
            self.index.things[thing].end = *end;
        }
        self.applied |= !done.is_empty();
        done.sort_unstable();
        for thing in &done {
            let (start, end) = (
                self.base.things[*thing].start,
                self.index.things[*thing].end,
            );
            let holds = |place: &Place| {
                !ends_before(&start, place) && !place.is_before(&start) && !ends_before(place, &end)
            };
            for part in &mut self.index.things {
                if !matches!(part.kind, ThingKind::Equation | ThingKind::Item) {
                    continue;
                }
                let is_in = holds(&part.start);
                if part.inside == Some(*thing) && !is_in {
                    part.inside = None;
                } else if part.inside.is_none() && is_in {
                    part.inside = Some(*thing);
                }
            }
        }
        self.index.by_hand.ends = done;
    }

    /// Returns the references that the index did not have.
    fn references(&mut self) -> Vec<Mention> {
        let mut done: Vec<usize> = Vec::new();
        let mut new: Vec<Mention> = Vec::new();
        for own in self.all.clone() {
            let Change::Reference {
                places,
                was,
                to,
                part,
                quote,
            } = &own.change
            else {
                continue;
            };
            let aim = to.as_ref().map(|to| find(self.base, to, false));
            let found = find_mention(self.base, places, was);
            let (aim, known) = match (aim.transpose(), found) {
                (Ok(aim), Ok(known)) => (aim, known),
                (Err(why), _) | (_, Err(why)) => {
                    self.failed.push((own.made, why));
                    continue;
                }
            };
            let is_known = known.is_some_and(|known| done.contains(&known));
            let is_new = |other: &Mention| shared(&other.places, places).1 > EQUAL;
            if is_known || known.is_none() && new.iter().any(is_new) {
                self.replaced.push(own.made);
                continue;
            }
            self.applied = true;
            let part = if aim.is_some() { part.as_str() } else { "" };
            if let Some(known) = known {
                done.push(known);
                let mention = &mut self.index.mentions[known];
                (mention.aim, mention.part) = (aim, part.to_owned());
                (mention.confidence, mention.source) = (100, Source::ByHand);
                continue;
            }
            new.push(made_mention(places, was, aim, part, quote.as_ref()));
        }
        new
    }

    /// The proof that begins at this place.
    fn slot(&self, slots: &mut Vec<Slot>, at: &Place) -> Result<usize, Why> {
        let made = slots.iter().position(|slot| {
            slot.known.is_none() && distance(&slot.at, at).is_some_and(|far| far <= NEAR)
        });
        let known = self.base.proofs.iter().enumerate();
        let known = known.filter_map(|(number, proof)| {
            let far = distance(&proof.start, at).filter(|far| *far <= NEAR)?;
            Some((far, number))
        });
        let known: Vec<_> = known.collect();
        let known = match (known.as_slice(), made) {
            ([], Some(made)) => return Ok(made),
            _ => only(&known)?,
        };
        let slot = slots.iter().position(|slot| slot.known == Some(known));
        Ok(slot.unwrap_or_else(|| {
            slots.push(Slot {
                by: Vec::new(),
                known: Some(known),
                at: self.base.proofs[known].start,
                of: None,
                end: None,
            });
            slots.len() - 1
        }))
    }

    fn proofs(&mut self) {
        let mut slots: Vec<Slot> = Vec::new();
        // Those that the user has shown first, as others may be about them.
        for own in &self.all {
            if let Change::NewProof { at, of, end } = &own.change
                && !ends_before(at, end)
                && find_results(self.base, of).is_ok()
                && self.slot(&mut slots, at) == Err(Why::NotThere)
            {
                slots.push(Slot {
                    by: Vec::new(),
                    known: None,
                    at: *at,
                    of: None,
                    end: None,
                });
            }
        }
        for own in self.all.clone() {
            let (at, of, end) = match &own.change {
                Change::Proof { at, of } => (at, Some(of), None),
                Change::ProofEnd { at, end } => (at, None, Some(end)),
                Change::NewProof { at, of, end } => (at, Some(of), Some(end)),
                _ => continue,
            };
            let slot = match self.slot(&mut slots, at) {
                Ok(slot) => slot,
                // It is none any more, which is what the user says.
                Err(Why::NotThere) if of.is_some_and(Vec::is_empty) => continue,
                Err(why) => {
                    self.failed.push((own.made, why));
                    continue;
                }
            };
            let slot = &mut slots[slot];
            let of = match of.map(|of| find_results(self.base, of)).transpose() {
                Ok(of) => of,
                Err(why) => {
                    self.failed.push((own.made, why));
                    continue;
                }
            };
            if end.is_some_and(|end| ends_before(&slot.at, end)) {
                self.failed.push((own.made, Why::EndsBefore));
                continue;
            }
            slot.by.push(own.made);
            let mut counts = false;
            if let Some(of) = of.filter(|_| slot.of.is_none()) {
                slot.of = Some(of);
                counts = true;
            }
            if let Some(end) = end.filter(|_| slot.end.is_none()) {
                slot.end = Some(*end);
                counts = true;
            }
            if counts {
                self.applied = true;
            } else {
                self.replaced.push(own.made);
            }
        }
        // What the user has shown and then called none is as good as never shown.
        for slot in slots.iter().filter(|slot| slot.known.is_none()) {
            if slot.of.as_ref().is_some_and(Vec::is_empty) {
                let is_known = |made: &&i64| !self.replaced.contains(made);
                let more: Vec<i64> = slot.by.iter().filter(is_known).copied().collect();
                self.replaced.extend(more);
            }
        }
        self.name_owners(&slots);
        // Each with whether the user has put it right.
        let proofs = std::mem::take(&mut self.index.proofs).into_iter();
        let mut proofs: Vec<(Proof, bool)> = proofs.map(|proof| (proof, false)).collect();
        let mut new = Vec::new();
        for Slot {
            known, at, of, end, ..
        } in slots
        {
            if let Some(known) = known {
                let (proof, by_hand) = &mut proofs[known];
                *by_hand |= of.is_some() || end.is_some();
                if let Some(of) = of {
                    proof.confidence = if of.is_empty() { 0 } else { 100 };
                    proof.of = of;
                }
                proof.end = end.unwrap_or(proof.end);
            } else if let (Some(of), Some(end)) = (of.filter(|of| !of.is_empty()), end) {
                let proof = Proof {
                    of,
                    confidence: 100,
                    start: at,
                    end,
                    named: false,
                };
                new.push((proof, true));
            }
        }
        // By their place, so that it makes no difference which was made first.
        new.sort_by(|(a, _), (b, _)| in_order(&a.start, &b.start));
        for (proof, by_hand) in new {
            let at = proofs.partition_point(|(other, _)| !proof.start.is_before(&other.start));
            proofs.insert(at, (proof, by_hand));
        }
        let by_hand = proofs.iter().enumerate();
        let by_hand = by_hand.filter(|(_, (_, by_hand))| *by_hand);
        self.index.by_hand.proofs = by_hand.map(|(number, _)| number).collect();
        self.index.proofs = proofs.into_iter().map(|(proof, _)| proof).collect();
    }

    /// If the reference in a heading, "Proof of Theorem 1.1", was put right, the proof is one of
    /// what that leads to now. What the user says about the proof itself comes first.
    fn name_owners(&mut self, slots: &[Slot]) {
        for number in 0..self.index.proofs.len() {
            let heading = self.index.proofs[number].start;
            let mut mine = slots.iter().filter(|slot| slot.known == Some(number));
            if !self.index.proofs[number].named || mine.any(|slot| slot.of.is_some()) {
                continue;
            }
            let from = |m: &Mention| m.places.first().map_or(0, |place| place.page);
            let first = self
                .index
                .mentions
                .partition_point(|m| from(m) < heading.page);
            let here = self.index.mentions[first..].iter();
            let mut here = here.take_while(|mention| from(mention) == heading.page);
            let changed = here.any(|mention| {
                let own = std::slice::from_ref(&heading);
                mention.source == Source::ByHand
                    && mention.aim.is_some()
                    && shared(own, &mention.places).0 > TOUCHES
            });
            if changed {
                let (of, confidence) = named(&self.index, &heading);
                let proof = &mut self.index.proofs[number];
                (proof.of, proof.confidence) = (of, confidence);
            }
        }
    }

    fn needs(&mut self) {
        let mut done: Vec<NeedByHand> = Vec::new();
        for own in self.all.clone() {
            let Change::Need {
                of,
                on,
                part,
                needed,
            } = &own.change
            else {
                continue;
            };
            match self.need(of, on, part.as_deref(), *needed) {
                Err(why) => self.failed.push((own.made, why)),
                Ok(need) => {
                    let same = |other: &NeedByHand| {
                        (other.of, &other.on, &other.part) == (need.of, &need.on, &need.part)
                    };
                    if done.iter().any(same) {
                        self.replaced.push(own.made);
                    } else {
                        done.push(need);
                    }
                }
            }
        }
        self.applied |= !done.is_empty();
        // In the order in which they were made, as rows are added in it.
        done.reverse();
        self.index.by_hand.needs = done;
    }

    fn need(
        &self,
        of: &Anchor,
        on: &Anchor,
        part: Option<&str>,
        needed: bool,
    ) -> Result<NeedByHand, Why> {
        let of = find_result(self.base, of, false)?;
        let mut on = find(self.base, on, false)?;
        if let Aim::Thing(number) = on {
            let thing = &self.index.things[number];
            on = match (thing.kind, thing.inside) {
                (ThingKind::Result | ThingKind::Algorithm, _) => on,
                // It counts as that result, which may be needed for other reasons.
                (ThingKind::Equation | ThingKind::Item, Some(_)) if !needed => {
                    return Err(Why::Unsure);
                }
                (ThingKind::Equation | ThingKind::Item, Some(result)) => Aim::Thing(result),
                (ThingKind::Equation, None) => on,
                _ => return Err(Why::NotThere),
            };
        }
        if on == Aim::Thing(of) {
            return Err(Why::Itself);
        }
        let is_paper = matches!(on, Aim::Entry(_));
        let part = match part {
            None if !needed && is_paper => return Err(Why::NotSaved),
            part => part.unwrap_or_default().trim(),
        };
        Ok(NeedByHand {
            of,
            on,
            part: if is_paper {
                part.to_owned()
            } else {
                String::new()
            },
            needed,
        })
    }

    fn insert(&mut self, mut new: Vec<Mention>) {
        let first = |mention: &Mention| mention.places.first().copied();
        new.sort_by(|a, b| match (first(a), first(b)) {
            (Some(a), Some(b)) => in_order(&a, &b),
            _ => std::cmp::Ordering::Equal,
        });
        let all = &mut self.index.mentions;
        for mention in new {
            let Some(place) = first(&mention) else {
                continue;
            };
            let is_after =
                |other: &Mention| first(other).is_none_or(|other| !place.is_before(&other));
            let at = all.partition_point(is_after);
            all.insert(at, mention);
        }
    }
}

fn in_order(a: &Place, b: &Place) -> std::cmp::Ordering {
    let at = |place: &Place| (place.page, place.column);
    let height = a.area.top.total_cmp(&b.area.top);
    at(a)
        .cmp(&at(b))
        .then(height)
        .then(a.area.left.total_cmp(&b.area.left))
}

fn made_mention(
    places: &[Place],
    was: &Was,
    aim: Option<Aim>,
    part: &str,
    quote: Option<&Quote>,
) -> Mention {
    let words = match (quote, was) {
        (Some(quote), _) => quote.words.clone(),
        (None, Was::Reference(text)) => text.clone(),
        _ => String::new(),
    };
    // Without a sentence it would not be counted as a usage. The words of a paper with a
    // password are not known after a restart.
    let (sentence, at) = match quote {
        _ if aim.is_none() => (String::new(), 0..0),
        Some(quote) => {
            let from = quote.before.len();
            let sentence = format!("{}{}{}", quote.before, quote.words, quote.after);
            (sentence, from..from + quote.words.len())
        }
        None if words.is_empty() => ("…".to_owned(), 0.."…".len()),
        None => (words.clone(), 0..words.len()),
    };
    Mention {
        places: places.to_vec(),
        text: words,
        part: part.to_owned(),
        aim,
        confidence: 100,
        source: Source::ByHand,
        sentence,
        at,
    }
}

/// The reference that stands at these places, if there is one.
pub fn reference_at<'a>(index: &'a Index, places: &[Place]) -> Option<&'a Mention> {
    let near = index.mentions.iter().map(|mention| {
        let (smaller, larger) = shared(places, &mention.places);
        (smaller, larger, mention)
    });
    let near = near.filter(|(smaller, ..)| *smaller > TOUCHES);
    near.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(.., own)| own)
}

/// Whether two references are the same words.
pub fn is_same_place(a: &[Place], b: &[Place]) -> bool {
    shared(a, b).1 > EQUAL
}

/// Whether an index says already what a correction does, so that there is no need for it.
pub fn is_needless(index: &Index, change: &Change) -> bool {
    let proof = |at: &Place| {
        let near = index.proofs.iter();
        let near = near.filter_map(|proof| Some((distance(&proof.start, at)?, proof)));
        let near = near.filter(|(far, _)| *far <= NEAR);
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, own)| own)
    };
    match change {
        Change::Proof { at, of } => match (proof(at), find_results(index, of)) {
            (None, Ok(of)) => of.is_empty(),
            // One that is doubtful is only right once the user has said so.
            (Some(proof), Ok(of)) => {
                let mut known = proof.of.clone();
                known.sort_unstable();
                known == of && (of.is_empty() || proof.confidence >= SHOWN)
            }
            (_, Err(_)) => false,
        },
        Change::ProofEnd { at, end } => proof(at).is_some_and(|proof| proof.end == *end),
        Change::NewProof { .. } => false,
        Change::StatementEnd { of, end } => {
            find_result(index, of, true).is_ok_and(|of| index.things[of].end == *end)
        }
        Change::Need {
            of,
            on,
            part,
            needed,
        } => {
            let (Ok(of), Ok(on)) = (find_result(index, of, false), find(index, on, false)) else {
                return false;
            };
            let depends = Dependencies::new(index);
            let needs = depends.needs(index, of);
            let is_it = |need: &Need| match (&need.on, &on) {
                (On::Paper(entry, own), Aim::Entry(on)) => {
                    entry == on && part.as_deref().map(str::trim) == Some(own.as_str())
                }
                (On::Result(own) | On::Other(own), Aim::Thing(on)) => {
                    own == on || index.things[*on].inside == Some(*own)
                }
                _ => false,
            };
            let (sure, doubtful) = (
                needs.all.iter().any(is_it),
                needs.doubtful.iter().any(is_it),
            );
            if *needed { sure } else { !sure && !doubtful }
        }
        Change::Reference { .. } => false,
    }
}

/// Why a line cannot be the end of something that begins at `start`, if it cannot. `own` is the
/// number of the proof that is meant, if it is one that is known.
pub fn check_end(index: &Index, start: &Place, end: &Place, own: Option<usize>) -> Option<Refused> {
    if ends_before(start, end) {
        return Some(Refused::Before);
    }
    let holds = |proof: &Proof, place: &Place| {
        !ends_before(&proof.start, place) && !ends_before(place, &proof.end)
    };
    let mut proofs = index.proofs.iter().enumerate();
    let inside = proofs.find(|(number, proof)| {
        Some(*number) != own
            && !proof.of.is_empty()
            && holds(proof, end)
            && !holds(proof, start)
            // Both may end with the same line.
            && ends_before(&proof.end, end)
    });
    inside.map(|(number, _)| Refused::InProof(number))
}

/// See [`check_end`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is above the beginning.
    Before,
    /// It is in this proof, which begins later.
    InProof(usize),
}

#[cfg(test)]
mod tests;
