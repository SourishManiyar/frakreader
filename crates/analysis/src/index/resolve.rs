//! Decides, once the whole paper has been read, which of the drafts are what they seem, and
//! what each reference points to. **A wrong target is worse than none.**

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use frakreader_model::{Aim, Entry, Index, Mention, Note, Place, Source, Thing, ThingKind};

use super::bibliography::{authors, has_letters, years};
use super::mentions::{Before, Candidate, Form, Word};
use super::names::{Class, Name, is_formula_name, plain, same_label};
use super::things::{Contents, Draft, Strength};

/// How sure a target is, in percent. The levels were set by comparing
/// what is inferred with the links that papers bring.
mod sure {
    /// Name and number agree, and there is no other.
    pub const CERTAIN: u8 = 95;
    /// The number is there once, but is written without a name.
    pub const NUMBER: u8 = 90;
    /// One of several with this number, the one that fits best.
    pub const CHOSEN: u8 = 75;
    /// The number is there once, but the author calls it something else.
    pub const RENAMED: u8 = 60;
    /// Something speaks against it.
    pub const DOUBTFUL: u8 = 40;
}

/// Below this nothing is definite, and nothing should be shown: of what is less sure too
/// much is wrong.
pub const SHOWN: u8 = 70;

/// What was read of a paper.
pub struct Read {
    pub drafts: Vec<Draft>,
    /// Where each of the drafts ends, if it is a statement.
    pub ends: Vec<Option<Place>>,
    /// The parts of lists that begin with "(ii)" or "(b)".
    pub items: Vec<Item>,
    pub contents: Vec<Contents>,
    pub entries: Vec<Entry>,
    pub candidates: Vec<Candidate>,
    pub notes: Vec<Note>,
}

/// The label of a part of a list, and the line it begins with.
pub type Item = (String, Place);

/// The first part of a number: "3" of "3.2".
fn chapter(label: &str) -> Option<&str> {
    label.split_once('.').map(|(first, _)| first)
}

/// Keeps the drafts that are what they seem, one for each thing.
///
/// `together` says that formulas and results are counted together. Then what has the number
/// of a result is no formula: that number was noted beside one, as a reason for it.
fn things(drafts: Vec<Draft>, ends: Vec<Option<Place>>, together: bool) -> Vec<Thing> {
    let drafts: Vec<(Draft, Option<Place>)> = drafts.into_iter().zip(ends).collect();
    // Where the sections begin, to tell which of two results belongs there.
    let mut sections: HashMap<String, Place> = HashMap::new();
    let sections_kept = section_chain(&drafts);
    for (index, (draft, _)) in drafts.iter().enumerate() {
        let kept = sections_kept
            .as_ref()
            .and_then(|kept| kept.get(&index).copied());
        let kept = kept.filter(|_| draft.strength < Strength::Outlined);
        if draft.kind == ThingKind::Section && !draft.label.is_empty() && kept.unwrap_or(true) {
            // The last one, as the table of contents comes first.
            sections.insert(draft.label.clone(), draft.start);
        }
    }
    let first_section = sections
        .values()
        .copied()
        .reduce(|a, b| if b.is_before(&a) { b } else { a });
    let numbers = weak_numbers(&drafts);
    let results = drafts.iter().map(|(draft, _)| draft);
    let results = results.filter(|d| d.kind == ThingKind::Result && d.label.contains('.'));
    let results: HashSet<String> = results.map(|d| same_label(&d.label)).collect();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut known: HashMap<(ThingKind, String, String), usize> = HashMap::new();
    for (index, (draft, _)) in drafts.iter().enumerate() {
        if sections_kept
            .as_ref()
            .is_some_and(|kept| kept.get(&index) == Some(&false))
            && draft.strength < Strength::Outlined
        {
            continue;
        }
        // "A. Nobody" wrote the paper. Appendices come after a section with a number, and
        // where sections have letters, there is more than one.
        let letter = draft.kind == ThingKind::Section
            && draft.label.len() == 1
            && draft.label.starts_with(|c: char| c.is_ascii_uppercase());
        if letter && first_section.is_some_and(|first| draft.start.is_before(&first)) {
            continue;
        }
        if together
            && draft.kind == ThingKind::Equation
            && results.contains(&same_label(&draft.label))
        {
            continue;
        }
        // Formulas, items and things without a number may occur more than once.
        let many = matches!(draft.kind, ThingKind::Equation | ThingKind::Item);
        // As may the sections of a paper with a supplement.
        let outlined = draft.strength == Strength::Outlined;
        let single = draft.label.is_empty() || many || outlined;
        if single {
            groups.push(vec![index]);
            continue;
        }
        let means = draft.name.as_ref().map(|name| name.means.clone());
        let means = means.filter(|_| draft.kind != ThingKind::Section);
        let mut key = (
            draft.kind,
            means.unwrap_or_default(),
            same_label(&draft.label),
        );
        // Numbers may begin again in each section, so that "Lemma 1" is another one there.
        let restarts = |group: &usize| {
            let first: &Draft = &drafts[groups[*group][0]].0;
            draft.kind == ThingKind::Result
                && !draft.label.contains('.')
                && first.strength == Strength::Clear
                && draft.strength == Strength::Clear
                && first.opening != draft.opening
        };
        while key.2.len() < 60 && known.get(&key).is_some_and(restarts) {
            key.2.push('+');
        }
        match known.get(&key) {
            Some(group) => groups[*group].push(index),
            None => {
                known.insert(key, groups.len());
                groups.push(vec![index]);
            }
        }
    }
    let mut things: Vec<Thing> = Vec::new();
    let mut before = HashMap::new();
    // Whether the introduction states results that belong further back.
    let announces = groups.iter().any(|group| {
        let first = &drafts[group[0]].0;
        let own = chapter(&first.label).and_then(|chapter| sections.get(chapter));
        let later = |start: &Place| {
            let after = group
                .iter()
                .any(|index| start.is_before(&drafts[*index].0.start));
            first.start.is_before(start) && after
        };
        group.len() > 1
            && first.kind == ThingKind::Result
            && first.strength == Strength::Clear
            && own.is_some_and(later)
    });
    for group in groups {
        let strongest = group.iter().map(|i| drafts[*i].0.strength).max();
        let mut group: Vec<usize> = group
            .into_iter()
            .filter(|i| Some(drafts[*i].0.strength) == strongest)
            .collect();
        if strongest < Some(Strength::Likely) && !group.iter().all(|i| numbers.contains(i)) {
            continue;
        }
        let of = |index: usize| &drafts[index].0;
        let main = main_of(&group, &of, &sections, announces, &mut before);
        group.retain(|index| *index != main);
        let (draft, end) = &drafts[main];
        things.push(Thing {
            kind: draft.kind,
            name: draft.written.clone(),
            label: draft.label.clone(),
            title: draft.title.clone(),
            start: draft.start,
            free: draft.free,
            end: end.unwrap_or(draft.start),
            also: group
                .into_iter()
                .map(|index| Place {
                    area: drafts[index].0.heading,
                    ..drafts[index].0.start
                })
                .collect(),
            inside: None,
        });
    }
    things.sort_by(|a, b| order(&a.start, &b.start));
    things
}

/// The order of reading. Within a line it is that of the sides.
fn order(a: &Place, b: &Place) -> std::cmp::Ordering {
    // In whole steps, or places could be before each other in a circle.
    let line = |place: &Place| (place.area.top / 2.0).round();
    let page = (a.page, a.column).cmp(&(b.page, b.column));
    page.then_with(|| line(a).total_cmp(&line(b)))
        .then_with(|| a.area.left.total_cmp(&b.area.left))
}

/// Which of the titles with a number are titles of sections: the numbers of those grow
/// through the paper, while parts of a list begin with 1 again and again. Says for each draft
/// of a section with such a number whether it is one, or nothing if the numbers of this
/// paper do not grow.
fn section_chain(drafts: &[(Draft, Option<Place>)]) -> Option<HashMap<usize, bool>> {
    /// A paper with more titles than this is not looked at.
    const MOST: usize = 2000;
    let number = |label: &str| -> Option<Vec<u32>> {
        let parts = label.split('.').map(|part| part.parse().ok());
        parts.collect()
    };
    let all: Vec<(usize, Vec<u32>, u32)> = drafts
        .iter()
        .enumerate()
        .filter(|(_, (draft, _))| draft.kind == ThingKind::Section)
        .filter_map(|(index, (draft, _))| {
            // What stands alone in its line counts more than what begins a paragraph, or than
            // a sentence that goes on: "3. If they are blue, then".
            let title = draft.title.trim_end();
            let goes_on = title.ends_with([',', ';']) || title.ends_with(" then");
            let weight = if draft.strength >= Strength::Clear && !goes_on {
                3
            } else {
                2
            };
            Some((index, number(&draft.label)?, weight))
        })
        .collect();
    if all.is_empty() || all.len() > MOST {
        return None;
    }
    // The heaviest chain of growing numbers. Of two that are equal the later one, because a
    // table of contents comes first.
    let mut best: Vec<(u32, Option<usize>)> = Vec::with_capacity(all.len());
    for (at, (_, own, weight)) in all.iter().enumerate() {
        let before = (0..at).filter(|before| all[*before].1 < *own);
        let before = before.max_by_key(|before| (best[*before].0, *before));
        best.push((before.map_or(0, |before| best[before].0) + weight, before));
    }
    let mut at = (0..all.len()).max_by_key(|at| (best[*at].0, *at));
    let mut kept: HashMap<usize, bool> = all.iter().map(|(index, ..)| (*index, false)).collect();
    let mut count = 0;
    while let Some(index) = at {
        kept.insert(all[index].0, true);
        count += 1;
        at = best[index].1;
    }
    let mut labels: Vec<&Vec<u32>> = all.iter().map(|(_, label, _)| label).collect();
    labels.sort();
    labels.dedup();
    (count * 5 >= labels.len() * 3).then_some(kept)
}

/// The numbers with little space beside them that are those of formulas: they go on where
/// others end, and are there once. The numbers of a list begin again with each list.
fn weak_numbers(drafts: &[(Draft, Option<Place>)]) -> HashSet<usize> {
    let mut count: HashMap<String, usize> = HashMap::new();
    let formulas = drafts
        .iter()
        .enumerate()
        .filter(|(_, (d, _))| d.kind == ThingKind::Equation);
    let formulas: Vec<(usize, &Draft)> = formulas.map(|(i, (draft, _))| (i, draft)).collect();
    // What only begins a sentence counts if nothing else has this number.
    let mut faint: HashMap<String, usize> = HashMap::new();
    for (_, draft) in &formulas {
        let into = if draft.strength == Strength::Faint {
            &mut faint
        } else {
            &mut count
        };
        *into.entry(same_label(&draft.label)).or_default() += 1;
    }
    let clear: HashSet<String> = count.keys().cloned().collect();
    for (label, times) in faint {
        count.entry(label).or_insert(times);
    }
    let mut found = HashSet::new();
    for (index, draft) in formulas {
        let label = same_label(&draft.label);
        let faint = draft.strength == Strength::Faint;
        if draft.strength > Strength::Weak || count[&label] > 1 || faint && clear.contains(&label) {
            continue;
        }
        // "(5.5), two of them": the formulas are (5.5a) and (5.5b).
        if faint && clear.contains(&format!("{label}a")) {
            continue;
        }
        let digits = draft.label.trim_end_matches(|c: char| !c.is_ascii_digit());
        let start = digits.trim_end_matches(|c: char| c.is_ascii_digit());
        let Ok(number) = digits[start.len()..].parse::<usize>() else {
            continue;
        };
        let is_there = |number: usize| count.contains_key(&format!("{start}{number}"));
        let after_another = number.checked_sub(1).is_some_and(|n| n > 0 && is_there(n));
        let fits = if draft.strength == Strength::Faint {
            after_another && is_there(number + 1)
        } else {
            start.contains('.') || after_another || is_there(number + 1)
        };
        if fits {
            found.insert(index);
        }
    }
    found
}

/// Of a result that is stated more than once, the place that references mean: in the section
/// whose number it has, else after the one with the number before it. An introduction may
/// state "Theorem 2" long before Theorem 1 is proved.
fn main_of<'a>(
    group: &[usize],
    of: &impl Fn(usize) -> &'a Draft,
    sections: &HashMap<String, Place>,
    announces: bool,
    before: &mut HashMap<(String, usize), Place>,
) -> usize {
    let first = group[0];
    let draft = of(first);
    let number = draft.label.parse::<usize>().ok();
    let name = draft
        .name
        .as_ref()
        .map_or("", |name| name.means.as_str())
        .to_owned();
    let chosen = if group.len() == 1 {
        first
    } else if draft.kind == ThingKind::Section {
        // The table of contents comes first.
        group[group.len() - 1]
    } else if let Some(start) = chapter(&draft.label).and_then(|chapter| sections.get(chapter)) {
        let after = group
            .iter()
            .find(|index| start.is_before(&of(**index).start));
        after.copied().unwrap_or(first)
    } else if announces && draft.kind == ThingKind::Result {
        group[group.len() - 1]
    } else if let Some(last) = number.and_then(|n| before.get(&(name.clone(), n.checked_sub(1)?))) {
        let after = group
            .iter()
            .find(|index| last.is_before(&of(**index).start));
        after.copied().unwrap_or(first)
    } else {
        first
    };
    if let Some(number) = number {
        before.insert((name, number), of(chosen).start);
    }
    chosen
}

/// Finds what references point to.
struct Resolver<'a> {
    things: &'a [Thing],
    /// References to results may give only their numbers: "by (2.2)".
    bare: u8,
    lists: &'a Lists,
    /// Things by their number.
    by_label: HashMap<String, Vec<usize>>,
    entry_by_label: HashMap<String, Vec<usize>>,
    entries: &'a [Entry],
    /// The bibliographies, one after the other.
    lists_of_entries: Vec<Range<usize>>,
    /// The authors and years of the entries, only if they have no numbers.
    by_author: Vec<(String, Vec<String>)>,
    round: bool,
    raised: bool,
}

fn class_of(kind: ThingKind) -> Class {
    match kind {
        ThingKind::Result => Class::Result,
        ThingKind::Equation => Class::Equation,
        ThingKind::Section => Class::Section,
        ThingKind::Figure => Class::Figure,
        ThingKind::Table => Class::Table,
        ThingKind::Algorithm => Class::Algorithm,
        ThingKind::Item => Class::Part,
    }
}

fn means(thing: &Thing) -> String {
    super::names::name(thing.name.split(' ').next_back().unwrap_or_default()).means
}

/// Labels of entries are the same with other hyphens and without spaces.
fn entry_key(label: &str) -> String {
    let same = |c: char| match c {
        '–' | '−' | '‐' | '—' => '-',
        '′' | '’' | '\u{2B9}' => '\'',
        c => c,
    };
    label
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(same)
        .collect()
}

impl<'a> Resolver<'a> {
    fn new(
        things: &'a [Thing],
        entries: &'a [Entry],
        candidates: &[Candidate],
        bare: u8,
        lists: &'a Lists,
    ) -> Self {
        let (round, raised) = ways_to_cite(entries, candidates);
        let mut by_label: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, thing) in things.iter().enumerate() {
            if !thing.label.is_empty() {
                by_label
                    .entry(same_label(&thing.label))
                    .or_default()
                    .push(index);
            }
        }
        let mut entry_by_label: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, entry) in entries.iter().enumerate() {
            if !entry.label.is_empty() {
                entry_by_label
                    .entry(entry_key(&entry.label))
                    .or_default()
                    .push(index);
            }
        }
        let by_author = entries.iter().map(|entry| {
            let years = years(&entry.text).map(str::to_owned);
            (authors(&entry.text), years.collect())
        });
        Self {
            by_author: by_author.collect(),
            bare,
            lists,
            things,
            by_label,
            entry_by_label,
            entries,
            lists_of_entries: bibliographies(entries),
            round,
            raised,
        }
    }

    /// The things with this number that a reference may mean.
    fn fitting(&self, label: &str, fits: impl Fn(&Thing) -> bool) -> Vec<usize> {
        let all = self.by_label.get(&same_label(label)).into_iter().flatten();
        all.copied()
            .filter(|index| fits(&self.things[*index]))
            .collect()
    }

    /// One of several, where numbers begin again: the last one before the reference.
    fn choose(&self, all: &[usize], at: &Place, sure: u8) -> Option<(usize, u8)> {
        match all {
            [] => None,
            [only] => Some((*only, sure)),
            several => {
                let before = several
                    .iter()
                    .rev()
                    .find(|i| self.things[**i].start.is_before(at));
                let chosen = before.or(several.first())?;
                Some((*chosen, sure.min(sure::CHOSEN)))
            }
        }
    }

    fn named(&self, name: &Name, bracket: bool, candidate: &Candidate) -> Option<(usize, u8)> {
        let at = candidate.places.first()?;
        let label = candidate.label.as_str();
        let same = |thing: &Thing| match name.class {
            Class::Other => thing.kind == ThingKind::Result && means(thing) == name.means,
            Class::Section => thing.kind == ThingKind::Section,
            // "Assumption A1" may be called only "A1" where it is stated.
            Class::Result => {
                thing.kind == ThingKind::Result
                    && (thing.name.is_empty() || means(thing) == name.means)
            }
            class => class_of(thing.kind) == class,
        };
        let sure = match name.class {
            Class::Equation => sure::NUMBER,
            // Every result may have a part (i).
            Class::Part => sure::DOUBTFUL,
            _ => sure::CERTAIN,
        };
        let found = self.fitting(label, same);
        // "Problem (3)" of a paper that writes "(3)" for "[3]".
        let cited = self.entry_by_label.contains_key(label) && name.means != "condition";
        if self.round && bracket && name.class == Class::Result && found.is_empty() && cited {
            return None;
        }
        // Where a result without the number of a section is stated twice, either may be meant.
        let twice = |index: &usize| {
            let thing = &self.things[*index];
            !thing.also.is_empty() && thing.kind == ThingKind::Result && !label.contains('.')
        };
        let sure = if found.iter().any(twice) {
            sure.min(sure::CHOSEN)
        } else {
            sure
        };
        if !found.is_empty() {
            return self.choose(&found, at, sure);
        }
        // "Figure 2a" is part of Figure 2.
        if matches!(name.class, Class::Figure | Class::Table | Class::Equation)
            && let Some(whole) = label.strip_suffix(|c: char| c.is_ascii_lowercase())
        {
            let found = self.fitting(whole, same);
            return self.choose(&found, at, sure::NUMBER);
        }
        // "Condition (2.1)" may be a formula, and "Theorem 3.2" the author's Lemma 3.2.
        if name.class == Class::Result {
            let formula = |thing: &Thing| thing.kind == ThingKind::Equation;
            let found = self.fitting(label, formula);
            if bracket && !found.is_empty() {
                return self.choose(&found, at, sure::NUMBER);
            }
            let result = |thing: &Thing| thing.kind == ThingKind::Result;
            let found = self.fitting(label, result);
            let once = found.len() == 1 && label.contains('.');
            let sure = if once { sure::RENAMED } else { sure::DOUBTFUL };
            return self.choose(&found, at, sure);
        }
        None
    }

    fn number(&self, before: Before, candidate: &Candidate) -> Option<(usize, u8)> {
        let at = candidate.places.first()?;
        let label = candidate.label.as_str();
        let formula = |thing: &Thing| thing.kind == ThingKind::Equation;
        let mut found = self.fitting(label, formula);
        let mut sure = sure::CERTAIN;
        if found.is_empty()
            && label.contains('.')
            && let Some(whole) = label.strip_suffix(|c: char| c.is_ascii_lowercase())
        {
            // "(2.1a)", a line of the formula (2.1).
            found = self.fitting(whole, formula);
            sure = sure::NUMBER;
        }
        if found.is_empty() {
            // "(2.1)" is all of (2.1a) and (2.1b).
            found = self.fitting(&format!("{label}a"), formula);
            sure = sure::NUMBER;
        }
        if found.is_empty() {
            // "(A1)", an assumption without a name.
            let nameless = |thing: &Thing| thing.kind == ThingKind::Result && thing.name.is_empty();
            let found = self.fitting(label, nameless);
            if !found.is_empty() {
                return self.choose(&found, at, sure::NUMBER);
            }
        }
        if found.is_empty() && label.contains('.') {
            // Results may be called by their numbers alone.
            found = self.fitting(label, |thing| thing.kind == ThingKind::Result);
            return self
                .choose(&found, at, self.bare)
                .filter(|_| found.len() == 1);
        }
        // "(5)" may be a part of a list as well, "(SDE)" can't.
        if is_formula_name(label) {
            sure = sure::NUMBER;
        } else if !label.contains('.') {
            sure = match before {
                Before::Leads => sure::NUMBER,
                Before::Part => sure::DOUBTFUL,
                Before::Start => sure::DOUBTFUL,
                Before::Other => sure::CHOSEN,
            };
        }
        let (chosen, sure) = self.choose(&found, at, sure)?;
        let formula = &self.things[chosen].start;
        if self.lists.may_mean(label, formula, at) {
            return Some((chosen, sure::DOUBTFUL));
        }
        Some((chosen, sure))
    }

    /// The result, or else the section, with this number. Not if a formula has it as well.
    fn bare_number(&self, candidate: &Candidate) -> Option<(usize, u8)> {
        let of = |kind| self.fitting(&candidate.label, |thing: &Thing| thing.kind == kind);
        let results = of(ThingKind::Result);
        let found = if results.is_empty() {
            of(ThingKind::Section)
        } else {
            results
        };
        match found.as_slice() {
            [only] if of(ThingKind::Equation).is_empty() => Some((*only, sure::CHOSEN)),
            [first, ..] => Some((*first, sure::DOUBTFUL)),
            [] => None,
        }
    }

    fn cited(&self, label: &str, at: Option<&Place>) -> Option<(usize, u8)> {
        let all = self.entry_by_label.get(&entry_key(label))?.as_slice();
        // An appendix may have a bibliography of its own: the next one is meant.
        if let Some(at) = at.filter(|_| self.lists_of_entries.len() > 1) {
            let ends = |list: &&Range<usize>| at.is_before(&self.entries[list.end - 1].start);
            let list = self.lists_of_entries.iter().find(ends);
            let list = list.or(self.lists_of_entries.last())?;
            let found = all.iter().find(|entry| list.contains(entry));
            return match found {
                Some(entry) if all.len() == 1 => Some((*entry, sure::CERTAIN)),
                Some(entry) => Some((*entry, sure::CHOSEN)),
                None => Some((*all.first()?, sure::DOUBTFUL)),
            };
        }
        match all {
            [only] => Some((*only, sure::CERTAIN)),
            [first, ..] => Some((*first, sure::DOUBTFUL)),
            [] => None,
        }
    }

    /// The entry of these authors and this year.
    fn by_year(&self, names: &[String], others: bool, year: &str) -> Option<(usize, u8)> {
        let names: Vec<String> = names.iter().map(|name| plain(name)).collect();
        let first = names.first()?;
        let digits = year.trim_end_matches(|c: char| c.is_ascii_lowercase());
        let position = |authors: &str, name: &str| {
            let at = authors.find(name)?;
            let word = |c: Option<char>| c.is_some_and(char::is_alphabetic);
            let whole = !word(authors[..at].chars().next_back())
                && !word(authors[at + name.len()..].chars().next());
            whole.then_some(at)
        };
        let mut best: Vec<(usize, bool, usize)> = Vec::new();
        for (index, (authors, years)) in self.by_author.iter().enumerate() {
            let exact = years.iter().any(|own| own == year);
            let same = exact || years.iter().any(|own| own == digits);
            let Some(at) = position(authors, first).filter(|at| *at < 40 && same) else {
                continue;
            };
            if !names.iter().all(|name| position(authors, name).is_some()) {
                continue;
            }
            // Another author before this one, or more than are named.
            let count = authors.matches(" and ").count() + authors.matches(',').count();
            let more = if others {
                0
            } else {
                count.abs_diff(names.len())
            };
            let _ = at;
            best.push((index, exact, more));
        }
        let exact = best.iter().any(|(_, exact, _)| *exact);
        best.retain(|(_, own, _)| *own == exact);
        match best.as_slice() {
            [] => self.by_letters(&names, year),
            [only] => Some((only.0, sure::CERTAIN)),
            _ => {
                let least = best.iter().map(|(.., more)| *more).min()?;
                let mut closest = best.iter().filter(|(.., more)| *more == least);
                let first = closest.next()?;
                let sure = if closest.next().is_some() {
                    sure::DOUBTFUL
                } else {
                    sure::CHOSEN
                };
                Some((first.0, sure))
            }
        }
    }

    /// "BGT (1987)"
    fn by_letters(&self, names: &[String], year: &str) -> Option<(usize, u8)> {
        let [letters] = names else {
            return None;
        };
        let letters = letters.to_uppercase();
        let is_it = |index: &usize| {
            let entry = &self.entries[*index];
            years(&entry.text).any(|own| own == year) && has_letters(&entry.text, &letters)
        };
        let mut found = (0..self.entries.len()).filter(is_it);
        let first = found.next().filter(|_| (2..6).contains(&letters.len()))?;
        let sure = if found.next().is_some() {
            sure::DOUBTFUL
        } else {
            sure::CHOSEN
        };
        Some((first, sure))
    }

    /// "(3)" of a paper that cites in round brackets: an entry, a formula, or either.
    fn round(&self, word: Word, candidate: &Candidate) -> Option<(Aim, u8)> {
        let at = candidate.places.first()?;
        let entry = self.cited(&candidate.label, Some(at));
        let entry = entry.filter(|(_, sure)| *sure >= SHOWN);
        let Form::Number(before, _) = candidate.form else {
            return None;
        };
        let formula = self.number(before, candidate);
        let (Some((entry, _)), Some((formula, sure))) = (entry, formula) else {
            let entry = entry.map(|(entry, _)| (Aim::Entry(entry), sure::NUMBER));
            return entry.or(formula.map(|(thing, sure)| (Aim::Thing(thing), sure)));
        };
        // Hardly anyone refers to a formula that comes many pages later.
        let later = self.things[formula].start.page > at.page + 4;
        Some(match word {
            Word::Formula => (Aim::Thing(formula), sure.min(sure::CHOSEN)),
            Word::Person => (Aim::Entry(entry), sure::CHOSEN),
            Word::Other if later => (Aim::Entry(entry), sure::CHOSEN),
            Word::Other => (Aim::Thing(formula), sure::DOUBTFUL),
        })
    }

    /// Where a candidate points to if it is about this paper, or cites another one.
    fn own(&self, candidate: &Candidate) -> Option<(Aim, u8)> {
        let thing = |(index, sure): (usize, u8)| (Aim::Thing(index), sure);
        let entry = |(index, sure): (usize, u8)| (Aim::Entry(index), sure);
        match &candidate.form {
            Form::Named(name, bracket) => self.named(name, *bracket, candidate).map(thing),
            Form::Number(_, word) if self.round => self.round(*word, candidate),
            Form::Number(before, _) => self.number(*before, candidate).map(thing),
            Form::Listed { raised, .. } => {
                let known = if *raised { self.raised } else { self.round };
                let at = candidate.places.first();
                let found = self.cited(&candidate.label, at).filter(|_| known);
                found.map(|(index, sure)| entry((index, sure.min(sure::NUMBER))))
            }
            Form::Bare => self.bare_number(candidate).map(thing),
            Form::Cited { .. } => {
                let at = candidate.places.first();
                self.cited(&candidate.label, at).map(entry)
            }
            Form::Year { names, others } => {
                self.by_year(names, *others, &candidate.label).map(entry)
            }
            Form::Address(what) => Some((Aim::Web(what.address()?), sure::CERTAIN)),
        }
    }
}

/// Whether a paper cites as "(3; 5)", and whether with raised numbers. Only where nothing is
/// cited in square brackets, and nearly all of such lists name entries.
fn ways_to_cite(entries: &[Entry], candidates: &[Candidate]) -> (bool, bool) {
    let known: HashSet<&str> = entries.iter().map(|entry| entry.label.as_str()).collect();
    let is_entry = |label: &str| !label.is_empty() && known.contains(label);
    let square = candidates.iter().any(|candidate| {
        matches!(candidate.form, Form::Cited { .. }) && is_entry(&candidate.label)
    });
    if square || known.len() < 2 {
        return (false, false);
    }
    let fits = |wanted: bool| {
        let mut lists: Vec<(usize, usize, Vec<&str>)> = Vec::new();
        for candidate in candidates {
            let Form::Listed { bracket, raised } = candidate.form else {
                continue;
            };
            if raised != wanted {
                continue;
            }
            let page = candidate.places.first().map_or(0, |place| place.page);
            let label = candidate.label.as_str();
            match lists.last_mut() {
                Some((own, on, all)) if (*own, *on) == (bracket, page) => all.push(label),
                _ => lists.push((bracket, page, vec![label])),
            }
        }
        // "(0, 0)" is a point.
        lists.retain(|(.., labels)| {
            let twice = |at: usize| labels[..at].contains(&labels[at]);
            !labels.contains(&"0") && !(1..labels.len()).any(twice)
        });
        let fitting = lists
            .iter()
            .filter(|(.., all)| all.iter().all(|label| is_entry(label)));
        let good = fitting.count();
        good > 1 && good * 10 >= lists.len() * 9
    };
    (fits(false), fits(true))
}

/// Where each bibliography begins and ends among the entries. Another one begins where the
/// label of the first entry is there again.
fn bibliographies(entries: &[Entry]) -> Vec<Range<usize>> {
    let first = entries.first().map_or("", |entry| entry.label.as_str());
    let mut starts: Vec<usize> = (0..entries.len())
        .filter(|at| *at == 0 || !first.is_empty() && entries[*at].label == first)
        .collect();
    starts.push(entries.len());
    let lists: Vec<Range<usize>> = starts.windows(2).map(|two| two[0]..two[1]).collect();
    // One that is short is a list of something else, or was not read as it is.
    if lists.iter().all(|list| list.len() > 2) {
        lists
    } else {
        Vec::new()
    }
}

/// Numbers without names are references only if this is how the author refers to results: in
/// a paper full of measures many of them are the number of nothing.
fn doubt_measures(candidates: &[Candidate], aims: &mut [Option<(Aim, u8)>]) {
    let bare = || {
        let all = candidates.iter().enumerate();
        all.filter(|(_, candidate)| candidate.form == Form::Bare && candidate.outside.is_none())
    };
    let known = bare().filter(|(at, _)| aims[*at].is_some()).count();
    if (bare().count() - known) * 4 > known {
        for (at, _) in bare() {
            if let Some((_, sure)) = &mut aims[at] {
                *sure = sure::DOUBTFUL;
            }
        }
    }
}

/// Whether the numbers of the entries are not 1, 2, 3 and so on. Then a label was misread.
fn has_gaps(entries: &[Entry]) -> bool {
    // "12", and also "12a"
    let number = |entry: &Entry| -> Option<(usize, bool)> {
        let digits = entry
            .label
            .trim_end_matches(|c: char| c.is_ascii_lowercase());
        Some((digits.parse().ok()?, digits.len() < entry.label.len()))
    };
    let mut lists = bibliographies(entries);
    if lists.is_empty() {
        lists.push(0..entries.len());
    }
    lists.into_iter().any(|list| {
        let all = &entries[list];
        let numbers: Vec<(usize, bool)> = all.iter().filter_map(number).collect();
        if numbers.len() < 2 || numbers.len() * 2 < all.len() {
            return false;
        }
        let follows = |pair: &[(usize, bool)]| {
            let ((a, _), (b, lettered)) = (pair[0], pair[1]);
            b == a + 1 || b == a && lettered
        };
        numbers[0].0 > 1 || !numbers.windows(2).all(follows)
    })
}

/// A paper whose references do not fit together was misread, and what seems to fit is likely
/// to be wrong as well: where many citations have no entry, or entries are missing. The same
/// goes for results and formulas, each on their own.
fn doubt_misread(candidates: &[Candidate], entries: &[Entry], aims: &mut [Option<(Aim, u8)>]) {
    /// What fits together, or does not.
    #[derive(Clone, Copy, PartialEq)]
    enum Group {
        Labels,
        Years,
        Results,
        Formulas,
    }
    let group = |candidate: &Candidate| {
        Some(match &candidate.form {
            Form::Cited { .. } | Form::Listed { .. } => Group::Labels,
            Form::Year { .. } => Group::Years,
            Form::Named(name, _) if name.class == Class::Result => Group::Results,
            Form::Number(Before::Leads, _) if candidate.label.contains('.') => Group::Formulas,
            _ => return None,
        })
    };
    let digits = |label: &str| label.bytes().all(|b| b.is_ascii_digit());
    let numbered = entries.iter().filter(|entry| digits(&entry.label)).count() * 2 > entries.len();
    // Whether a label without an entry can be nothing but a citation. "[0]" and "[see it]" are
    // something else, and so is "[Ath1]" where entries have numbers.
    let is_label = |label: &str| {
        if numbered {
            return digits(label) && label != "0" && label.len() < 4;
        }
        (2..9).contains(&label.len())
            && label.starts_with(|c: char| c.is_ascii_uppercase())
            && label
                .chars()
                .all(|c| c.is_alphanumeric() || "-+".contains(c))
    };
    // "[0, 7]"
    let interval = |at: usize| {
        let bracket = |candidate: &Candidate| match candidate.form {
            Form::Cited { bracket, .. } => Some(bracket),
            _ => None,
        };
        let near = &candidates[at.saturating_sub(1)..(at + 2).min(candidates.len())];
        let own = bracket(&candidates[at]);
        near.iter()
            .any(|other| own.is_some() && bracket(other) == own && other.label == "0")
    };
    for of in [Group::Labels, Group::Years, Group::Results, Group::Formulas] {
        let (mut known, mut unknown) = (0, 0);
        for (at, (candidate, aim)) in candidates.iter().zip(aims.iter()).enumerate() {
            // One in a running title has no place, and leads nowhere for that reason.
            let left_out = candidate.outside.is_some() || candidate.places.is_empty();
            if group(candidate) != Some(of) || left_out {
                continue;
            }
            // Raised numbers and pairs that cite nothing were left out before.
            let cites = match candidate.form {
                Form::Cited { .. } => is_label(&candidate.label) && !interval(at),
                Form::Listed { .. } => false,
                _ => true,
            };
            known += usize::from(aim.is_some());
            unknown += usize::from(aim.is_none() && cites);
        }
        let many = match of {
            Group::Labels => unknown > 1 && unknown * 4 > known,
            Group::Years => unknown > 2 && unknown * 2 > known,
            // Those of other papers are not always known as such.
            Group::Results | Group::Formulas => unknown > 2 && unknown * 5 > known * 3,
        };
        if !many && !(of == Group::Labels && has_gaps(entries)) {
            continue;
        }
        let all = candidates.iter().zip(aims.iter_mut());
        for (_, aim) in all.filter(|(candidate, _)| group(candidate) == Some(of)) {
            if let Some((_, sure)) = aim {
                *sure = (*sure).min(sure::DOUBTFUL);
            }
        }
    }
}

/// Citations of which a part is no entry are no citations: "\[0, 1\]", "\[1, 2\]" of a paper
/// with one entry.
fn drop_intervals(candidates: &[Candidate], aims: &mut [Option<(Aim, u8)>]) {
    let mut from = 0;
    while from < candidates.len() {
        let Form::Cited { bracket, .. } = candidates[from].form else {
            from += 1;
            continue;
        };
        let same = |candidate: &&Candidate| matches!(candidate.form, Form::Cited { bracket: own, .. } if own == bracket);
        let count = candidates[from..].iter().take_while(same).count();
        let all = from..from + count;
        let labels = &candidates[all.clone()];
        let digits = |c: &Candidate| c.label.bytes().all(|b| b.is_ascii_digit());
        let unknown = aims[all.clone()].iter().filter(|aim| aim.is_none()).count();
        if unknown > 0 && labels.iter().all(digits) {
            aims[all].fill(None);
        }
        from += count;
    }
}

/// How sure "(2.2)" is as a reference to a result, if there is no formula with this number.
/// Many papers number everything alike, and write the numbers of their results in brackets
/// or in front of the name.
///
/// Says also whether formulas and results are counted together.
fn bare_numbers(drafts: &[Draft]) -> (u8, bool) {
    let results = drafts
        .iter()
        .filter(|d| d.kind == ThingKind::Result && d.label.contains('.'));
    let (mut all, mut first) = (0, 0);
    for draft in results {
        all += 1;
        first += usize::from(draft.number_first);
    }
    let formulas = drafts.iter().filter(|d| d.kind == ThingKind::Equation);
    let dotted = formulas.filter(|d| d.strength > Strength::Faint && d.label.contains('.'));
    let formulas: HashSet<&str> = dotted.map(|d| d.label.as_str()).collect();
    let results = drafts
        .iter()
        .filter(|d| d.kind == ThingKind::Result && d.label.contains('.'));
    let results = results.filter(|d| d.strength > Strength::Weak);
    let results: HashSet<&str> = results.map(|d| d.label.as_str()).collect();
    let shared = results.intersection(&formulas).count();
    let fewer = formulas.len().min(results.len());
    let together = fewer > 4 && shared * 5 < fewer;
    let sure = if first * 2 > all || together && shared * 20 < results.len() {
        // Formulas and results are counted together, so that no number is there twice.
        sure::NUMBER
    } else if formulas.is_empty() {
        sure::CHOSEN
    } else {
        sure::DOUBTFUL
    };
    (sure, together)
}

/// Where a label may stand in a list: "(iv)" is the fourth, or the letter after "(iu)". Each
/// style of labels counts on its own.
fn positions(label: &str) -> Vec<(u8, usize)> {
    let label = label.trim_end_matches(['\'', '′']);
    if let Ok(number) = label.parse() {
        return vec![(0, number)];
    }
    const ROMAN: [&str; 13] = [
        "", "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii",
    ];
    let mut found = Vec::new();
    if let [letter @ b'a'..=b'z'] = label.as_bytes() {
        found.push((1, usize::from(*letter)));
    }
    let number = ROMAN.iter().position(|roman| *roman == label);
    found.extend(number.filter(|n| *n > 0).map(|number| (2, number)));
    found
}

/// Keeps what is part of a list: the one before or after it is near and begins as far left.
/// Else "(2)" is only a reference at the beginning of a line.
fn listed(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by(|a, b| order(&a.1, &b.1));
    /// So many others are looked at.
    const NEAR: usize = 6;
    let next = |(a, at): &Item, (b, other): &Item| {
        let (a, b) = (positions(a), positions(b));
        let follows = |(style, n): &(u8, usize)| b.contains(&(*style, n + 1));
        other.page - at.page <= 1
            && (at.area.left - other.area.left).abs() < 6.0
            && a.iter().any(follows)
    };
    let mut keep = vec![false; items.len()];
    for at in 0..items.len() {
        for other in at + 1..items.len().min(at + NEAR) {
            if next(&items[at], &items[other]) {
                (keep[at], keep[other]) = (true, true);
            }
        }
    }
    let mut kept = keep.into_iter();
    items.retain(|_| kept.next() == Some(true));
    items
}

/// The numbers that begin the parts of lists: "(2) The numbers are positive".
struct Lists {
    items: HashMap<String, Vec<Place>>,
    /// The numbers of formulas that look like parts of a list themselves.
    weak: HashSet<String>,
}

impl Lists {
    /// Takes the numbers that turned out not to be those of formulas out of all of them.
    fn new(numbers: Vec<(String, Place, Strength)>, things: &[Thing]) -> Self {
        let formulas = things.iter().filter(|t| t.kind == ThingKind::Equation);
        let key = |place: &Place| (place.page, place.area.top.to_bits());
        let formulas: HashSet<_> = formulas.map(|thing| key(&thing.start)).collect();
        let mut lists = Self {
            items: HashMap::new(),
            weak: HashSet::new(),
        };
        let mut others = Vec::new();
        for (label, place, strength) in numbers {
            if !formulas.contains(&key(&place)) {
                others.push((label, place));
            } else if strength <= Strength::Weak {
                lists.weak.insert(label);
            }
        }
        for (label, place) in listed(others) {
            lists.items.entry(label).or_default().push(place);
        }
        lists
    }

    /// Whether "(2)" may as well mean a part of a list as this formula.
    fn may_mean(&self, label: &str, formula: &Place, at: &Place) -> bool {
        let label = same_label(label);
        let items = self.items.get(&label).map_or(&[][..], Vec::as_slice);
        let weak = self.weak.contains(&label);
        let between =
            |item: &Place| item.is_before(at) && (formula.is_before(item) || at.is_before(formula));
        !label.contains('.') && !items.is_empty() && (weak || items.iter().any(between))
    }
}

/// Keeps the parts of lists that are in a result.
fn items(drafts: Vec<Item>, things: &mut Vec<Thing>) {
    let mut found: Vec<Thing> = drafts
        .into_iter()
        .map(|(label, start)| Thing {
            kind: ThingKind::Item,
            name: String::new(),
            label,
            title: String::new(),
            start,
            free: f32::INFINITY,
            end: start,
            also: Vec::new(),
            inside: None,
        })
        .collect();
    things.append(&mut found);
    things.sort_by(|a, b| order(&a.start, &b.start));
    inside(things);
    // Nothing points to one of these yet but by its place in the list.
    let mut kept = 0;
    let numbers: Vec<Option<usize>> = things
        .iter()
        .map(|thing| {
            let keep = thing.kind != ThingKind::Item || thing.inside.is_some();
            kept += usize::from(keep);
            keep.then(|| kept - 1)
        })
        .collect();
    things.retain(|thing| thing.kind != ThingKind::Item || thing.inside.is_some());
    for thing in things {
        thing.inside = thing.inside.and_then(|inside| numbers[inside]);
    }
}

/// "2 Examples", alone in its line, looks like a result that has its number in front, but is
/// the title of a section where results are written "Theorem 2.1".
fn titles_of_one_word(drafts: &mut [Draft]) {
    // What follows the number is the name, and nothing else.
    let alone = |d: &Draft| {
        let name = plain(&d.written).replace(' ', "");
        d.number_first && d.title.is_empty() && (d.opening.is_empty() || d.opening == name)
    };
    let sure = |d: &&Draft| {
        d.kind == ThingKind::Result && d.strength == Strength::Clear && !d.label.is_empty()
    };
    let (first, last): (Vec<&Draft>, Vec<&Draft>) = drafts
        .iter()
        .filter(sure)
        .filter(|d| !alone(d))
        .partition(|d| d.number_first);
    if !first.is_empty() && first.len() >= last.len() {
        return;
    }
    let of = drafts.iter_mut().filter(|d| d.kind == ThingKind::Result);
    for draft in of.filter(|d| alone(d)) {
        draft.kind = ThingKind::Section;
        draft.title = std::mem::replace(&mut draft.written, "Section".into());
        draft.name = Some(super::names::name("Section"));
    }
}

pub fn resolve(mut read: Read) -> Index {
    titles_of_one_word(&mut read.drafts);
    let (bare, together) = bare_numbers(&read.drafts);
    let formulas = read.drafts.iter().filter(|d| d.kind == ThingKind::Equation);
    let numbers: Vec<_> = formulas
        .map(|d| (same_label(&d.label), d.start, d.strength))
        .collect();
    let mut things = things(read.drafts, read.ends, together);
    let lists = Lists::new(numbers, &things);
    let mut parts = listed(read.items);
    for (label, places) in &lists.items {
        parts.extend(places.iter().map(|place| (label.clone(), *place)));
    }
    parts.sort_by(|a, b| order(&a.1, &b.1));
    items(parts, &mut things);
    let resolver = Resolver::new(&things, &read.entries, &read.candidates, bare, &lists);
    let mut aims: Vec<Option<(Aim, u8)>> = read
        .candidates
        .iter()
        .map(|candidate| resolver.own(candidate))
        .collect();
    doubt_misread(&read.candidates, &read.entries, &mut aims);
    drop_intervals(&read.candidates, &mut aims);
    doubt_measures(&read.candidates, &mut aims);
    // "Theorem 5 of [12]" is in that paper, and never the Theorem 5 of this one.
    let other: Vec<Option<Option<(Aim, u8)>>> = read
        .candidates
        .iter()
        .map(|candidate| {
            let (cited, sure) = candidate.outside?;
            let aim = cited.and_then(|cited| aims.get(cited).cloned().flatten());
            let is_entry = |aim: &(Aim, u8)| matches!(aim.0, Aim::Entry(_));
            let aim = aim.filter(is_entry);
            // What stands there is no citation after all.
            if aim.is_none() && !sure {
                return None;
            }
            Some(aim.map(|(aim, own)| (aim, if sure { own } else { sure::DOUBTFUL })))
        })
        .collect();
    let mut mentions = Vec::new();
    // What turned out to be a heading refers to nothing.
    let mut headings: HashMap<usize, Vec<Place>> = HashMap::new();
    for thing in things
        .iter()
        .filter(|t| !matches!(t.kind, ThingKind::Equation | ThingKind::Item))
    {
        headings
            .entry(thing.start.page)
            .or_default()
            .push(thing.start);
    }
    let is_heading = |place: &Place| {
        let mut own = headings.get(&place.page).into_iter().flatten();
        own.any(|start| {
            (start.area.left - place.area.left).abs() < 2.0
                && place.area.top < start.area.bottom - 2.0
                && place.area.bottom > start.area.top + 2.0
        })
    };
    // The same result stated once more refers to the place that counts.
    for (index, thing) in things.iter().enumerate() {
        for place in &thing.also {
            if thing.kind == ThingKind::Section {
                continue;
            }
            mentions.push(Mention {
                places: vec![*place],
                text: format!("{} {}", thing.name, thing.label),
                part: String::new(),
                aim: Some(Aim::Thing(index)),
                confidence: sure::NUMBER,
                source: Source::Inferred,
                sentence: String::new(),
                at: 0..0,
            });
        }
    }
    let stated: Vec<Place> = mentions
        .iter()
        .map(|mention: &Mention| mention.places[0])
        .collect();
    for ((candidate, own), other) in read.candidates.into_iter().zip(aims).zip(other) {
        let (aim, part) = match other {
            Some(aim) => (aim, candidate.text.clone()),
            None => (own, candidate.part),
        };
        // What certainly is a reference is kept without a target as well.
        let (aim, sure) = match aim {
            Some((aim, sure)) => (Some(aim), sure),
            None if is_reference(&candidate.form, &candidate.label) => (None, 0),
            None => continue,
        };
        let Some(first) = candidate.places.first() else {
            continue;
        };
        // The number of a formula or of an item is no reference to it.
        let itself = matches!(candidate.form, Form::Number(..))
            && matches!(aim, Some(Aim::Thing(thing)) if {
                let start = &things[thing].start;
                let middle = (first.area.top + first.area.bottom) / 2.0;
                // It stands at an edge of the line, whose large signs may reach further down.
                let at_edge = (start.area.left - first.area.left).abs() < 3.0
                    || (start.area.right - first.area.right).abs() < 3.0;
                (start.page, start.column) == (first.page, first.column)
                    && (start.area.top..start.area.bottom).contains(&middle)
                    && at_edge
            });
        if itself {
            continue;
        }
        let named = matches!(candidate.form, Form::Named(..));
        let same = |place: &Place| {
            place.page == first.page
                && (place.area.left - first.area.left).abs() < 2.0
                && (place.area.top - first.area.top).abs() < 4.0
        };
        if named && (is_heading(first) || stated.iter().any(same)) {
            continue;
        }
        mentions.push(Mention {
            places: candidate.places,
            text: candidate.text,
            part,
            aim,
            confidence: sure,
            source: Source::Inferred,
            sentence: candidate.sentence,
            at: candidate.at,
        });
    }
    for line in read.contents {
        let same = |thing: &Thing| {
            thing.kind == ThingKind::Section
                && thing.label == line.label
                && begins_alike(&thing.title, &line.title)
        };
        if let Some(index) = things.iter().position(same) {
            // "2. Proof of Theorem 1.1" leads to Section 2, and not to the theorem. An entry
            // that is cited there is nowhere near.
            let area = line.place.area;
            mentions.retain(|mention: &Mention| {
                let Place {
                    page, area: own, ..
                } = mention.places[0];
                let middle = (own.top + own.bottom) / 2.0;
                page != line.place.page
                    || matches!(mention.aim, Some(Aim::Entry(_)))
                    || !(area.top..area.bottom).contains(&middle)
                    || own.left < area.left - 1.0
                    || own.right > area.right + 1.0
            });
            mentions.push(Mention {
                places: vec![line.place],
                text: format!("{} {}", line.label, line.title).trim().into(),
                part: String::new(),
                aim: Some(Aim::Thing(index)),
                confidence: sure::NUMBER,
                source: Source::Inferred,
                sentence: String::new(),
                at: 0..0,
            });
        }
    }
    mentions.sort_by(|a, b| order(&a.places[0], &b.places[0]));
    Index {
        outline: Vec::new(),
        things,
        proofs: Vec::new(),
        entries: read.entries,
        mentions,
        notes: read.notes,
        high_links: false,
        has_text: false,
        by_hand: Default::default(),
    }
}

/// Whether something can only be a reference, also if nothing is found that it points to.
fn is_reference(form: &Form, label: &str) -> bool {
    match form {
        Form::Named(name, _) => {
            name.class != Class::Other && label.contains(|c: char| c.is_ascii_digit())
        }
        Form::Number(before, _) => *before == Before::Leads && label.contains('.'),
        Form::Bare
        | Form::Cited { .. }
        | Form::Listed { .. }
        | Form::Year { .. }
        | Form::Address(_) => false,
    }
}

/// Whether two titles begin with the same letters, of which a formula may hide some.
fn begins_alike(a: &str, b: &str) -> bool {
    let letters = |text: &str| -> Vec<char> {
        plain(text)
            .chars()
            .filter(|c| c.is_alphabetic())
            .take(8)
            .collect()
    };
    let (a, b) = (letters(a), letters(b));
    !a.is_empty() && a == b
}

/// Which formulas are part of a result.
fn inside(things: &mut [Thing]) {
    let mut last: Option<usize> = None;
    for index in 0..things.len() {
        match things[index].kind {
            ThingKind::Result => last = Some(index),
            ThingKind::Equation | ThingKind::Item => {
                let start = things[index].start;
                things[index].inside = last.filter(|result| {
                    let end = things[*result].end;
                    start.is_before(&end)
                        || (start.page, start.column) == (end.page, end.column)
                            && start.area.top < end.area.bottom
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
