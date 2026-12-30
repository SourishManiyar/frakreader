//! An outline for papers that bring none: which lines are headings, and on which level.
//!
//! Three witnesses count. The numbers have to go on: after 3.2 comes 3.3, 3.2.1 or 4. Headings of
//! one level are set the same way. And what the printed table of contents lists is one. None of them
//! is enough alone, as lists have numbers, too, and statements and names of authors can be bold.
//!
//! **A wrong outline is worse than none:** see [`is_usable`].

mod lines;

use std::collections::HashMap;

use frakreader_model::{Destination, OutlineItem, Place, Target};

use super::names::{is_numeral, plain};
use crate::passage::rows::Style;
pub use lines::Page;
use lines::{Known, Line, Look};

/// More lines than this are not compared with each other.
const MOST: usize = 1500;

/// Collects the lines of a paper that may be headings.
#[derive(Default)]
pub struct Headings {
    lines: Vec<Line>,
    /// Lines with a number that are not set like headings, see [`Headings::look_again`].
    faint: Vec<Line>,
}

/// What a part of a number counts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Count {
    Number(u32),
    Roman(u32),
    Letter(u32),
    /// "a)", which counts anew below each section.
    Small(u32),
}

impl Count {
    /// How many steps after the first one: 0 for "1", "I" and "A", and also for "0".
    fn steps(self) -> u32 {
        match self {
            Self::Number(n) | Self::Roman(n) | Self::Letter(n) | Self::Small(n) => {
                n.saturating_sub(1)
            }
        }
    }

    /// How many steps after another one, if it counts in the same way.
    fn after(self, other: Self) -> Option<i64> {
        let step = |a: u32, b: u32| Some(i64::from(a) - i64::from(b));
        match (self, other) {
            (Self::Number(a), Self::Number(b))
            | (Self::Roman(a), Self::Roman(b))
            | (Self::Letter(a), Self::Letter(b))
            | (Self::Small(a), Self::Small(b)) => step(a, b),
            _ => None,
        }
    }
}

fn roman(text: &str) -> Option<u32> {
    let value = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        'C' => Some(100),
        _ => None,
    };
    let values: Vec<u32> = text.chars().map(value).collect::<Option<_>>()?;
    // "IV" is 6 less twice 1.
    let less = values.windows(2).filter(|pair| pair[1] > pair[0]);
    let less: u32 = less.map(|pair| 2 * pair[0]).sum();
    values
        .iter()
        .sum::<u32>()
        .checked_sub(less)
        .filter(|sum| *sum > 0)
}

/// The ways to read a number: "C" is a letter or 100, "V" a letter or 5.
fn readings(label: &str) -> Vec<Vec<Count>> {
    let mut all: Vec<Vec<Count>> = vec![Vec::new()];
    for part in label.split('.') {
        let letters = part.len()
            - part
                .trim_start_matches(|c: char| c.is_ascii_uppercase())
                .len();
        let mut counts = Vec::new();
        if let Ok(number) = part[letters..].parse() {
            // "SM2" and "A2" count like "2" among themselves.
            if letters == 1 {
                let letter = part.as_bytes()[0] - b'A';
                let own = [Count::Letter(u32::from(letter) + 1), Count::Number(number)];
                all.iter_mut().for_each(|reading| reading.extend(own));
                continue;
            }
            counts.push(Count::Number(number));
        } else {
            match part.as_bytes() {
                [letter @ b'a'..=b'z'] => counts.push(Count::Small(u32::from(letter - b'a') + 1)),
                [letter @ b'A'..=b'Z'] => counts.push(Count::Letter(u32::from(letter - b'A') + 1)),
                _ => {}
            }
            if is_numeral(part) {
                counts.extend(roman(part).map(Count::Roman));
            }
        }
        let with = |reading: &Vec<Count>, count: &Count| {
            let mut reading = reading.clone();
            reading.push(*count);
            reading
        };
        all = all
            .iter()
            .flat_map(|reading| counts.iter().map(move |count| with(reading, count)))
            .collect();
    }
    all.retain(|reading| !reading.is_empty());
    all
}

/// How far a number is from the one that should come after `before`: 0 if it is that one, else about
/// how many headings are missing between them. Nothing if it cannot come after it. Gives the whole
/// number as well, as "B" may be the second part of section IV.
fn step(before: &[Count], own: &[Count]) -> Option<(f32, Vec<Count>)> {
    let missing = |path: &[Count], from: usize| -> f32 {
        // Every level that begins anew should begin with 1.
        let steps = path[from..].iter().map(|count| count.steps() as f32);
        steps.sum::<f32>() + path.len().saturating_sub(from + 1) as f32
    };
    let is_small = |count: &Count| matches!(count, Count::Small(_));
    if own.first().is_some_and(is_small) && !before.first().is_some_and(is_small) {
        let at = before.iter().position(is_small).unwrap_or(before.len());
        let (above, small) = before.split_at(at);
        let (missing, path) = if small.is_empty() {
            (missing(own, 0), own.to_vec())
        } else {
            step(small, own)?
        };
        return Some((missing, [above, &path].concat()));
    }
    if own.len() == 1
        && let Some(first) = before.first()
        && std::mem::discriminant(first) != std::mem::discriminant(&own[0])
    {
        // An appendix, or a level below that counts in another way.
        let below = before[1..]
            .iter()
            .position(|count| own[0].after(*count).is_some());
        if let Some(at) = below {
            let by = own[0].after(before[at + 1])?;
            let path = [&before[..=at], own].concat();
            return (by > 0).then(|| ((by - 1) as f32, path));
        }
        return match (first, own[0]) {
            (Count::Roman(_), Count::Letter(_) | Count::Number(_)) => {
                let path = [before, own].concat();
                Some((missing(own, 0), path))
            }
            (Count::Number(_), Count::Letter(_)) => Some((missing(own, 0), own.to_vec())),
            _ => None,
        };
    }
    let same = before.iter().zip(own).take_while(|(a, b)| a == b).count();
    if same == own.len() {
        return None;
    }
    let rest = missing(own, same + 1);
    if same == before.len() {
        // The first one below.
        return Some((missing(own, same), own.to_vec()));
    }
    let deeper = if own.len() > same + 1 {
        1.0 + rest
    } else {
        0.0
    };
    match own[same].after(before[same]) {
        Some(by) => (by > 0).then(|| ((by - 1) as f32 + deeper, own.to_vec())),
        // "A.1" after "4.2".
        None => matches!(
            (before[same], own[same]),
            (Count::Number(_) | Count::Roman(_), Count::Letter(_))
        )
        .then(|| (own[same].steps() as f32 + deeper, own.to_vec())),
    }
}

/// How much speaks for a line, by how it is set.
fn weight(line: &Line) -> f32 {
    let look = &line.look;
    if line.listed {
        return 4.0;
    }
    if let Some(weight) = line.faint {
        return weight;
    }
    if line.title.is_empty() || line.is_result {
        return 0.1;
    }
    let mut weight = match look.style {
        Style::Bold | Style::Caps => 2.0,
        // "3. If x is" in a theorem.
        Style::Italic if !line.label.contains('.') => -0.8,
        Style::Italic => 0.9,
        _ => 0.2,
    };
    if look.capitals && look.style != Style::Bold {
        weight += 1.0;
    }
    if look.size > 1 {
        weight += 1.0;
    }
    if look.centred && !look.runs_in {
        weight += 0.5;
    }
    if look.runs_in {
        weight -= 0.4;
    }
    if line.space < 0.25 {
        // In the middle of the text, and set like it.
        let plain = look.style == Style::Roman && !look.capitals && look.size < 1 && !look.centred;
        weight -= if plain { 3.0 } else { 0.5 };
    }
    if line.known.is_some() || line.is_appendix || line.is_part {
        weight += 1.0;
    }
    // A sentence.
    if line.title.chars().count() > 120 || line.title.ends_with([',', ';']) {
        weight -= 1.0;
    }
    if !line
        .title
        .starts_with(|c: char| c.is_uppercase() || !c.is_alphabetic())
    {
        weight -= 0.5;
    }
    weight
}

/// Which looks the headings of each level have, and how often.
#[derive(Default)]
struct Looks {
    of: Vec<HashMap<Look, f32>>,
}

/// Whether two headings can be on the same level. A short title may be centred or not.
fn is_alike(a: &Look, b: &Look) -> bool {
    a.style == b.style
        && a.size.abs_diff(b.size) < 2
        && (a.capitals == b.capitals || a.style == Style::Caps)
}

impl Looks {
    fn add(&mut self, level: usize, look: Look, weight: f32) {
        if self.of.len() <= level {
            self.of.resize_with(level + 1, HashMap::new);
        }
        *self.of[level].entry(look).or_default() += weight.max(0.1);
    }

    /// The share of a level that looks like this.
    fn share(&self, level: usize, look: &Look) -> Option<f32> {
        let of = self.of.get(level)?;
        let all: f32 = of.values().sum();
        let same = of.iter().filter(|(other, _)| is_alike(other, look));
        let same: f32 = same.map(|(_, weight)| weight).sum();
        (all > 0.0).then(|| same / all)
    }

    /// The first level on which most headings look like this, and run in as this does.
    fn level(&self, look: &Look) -> Option<usize> {
        let fits = |level: &usize| {
            let of = &self.of[*level];
            let all: f32 = of.values().sum();
            let same = of
                .iter()
                .filter(|(other, _)| is_alike(other, look) && other.runs_in == look.runs_in);
            let same: f32 = same.map(|(_, weight)| weight).sum();
            same * 2.0 >= all.max(0.1)
        };
        (0..self.of.len()).find(fits)
    }
}

/// A heading with a number that is part of the numbering of the paper.
struct Numbered {
    line: usize,
    path: Vec<Count>,
}

/// The numbers that go on through the paper, and are set like headings: the heaviest chain of them.
fn chain(lines: &[Line], looks: Option<&Looks>) -> Vec<Numbered> {
    /// For a number that is the next one.
    const NEXT: f32 = 1.5;
    /// The numbers begin anew, as in a supplement.
    const ANEW: f32 = 7.0;
    struct Node {
        line: usize,
        path: Vec<Count>,
        worth: f32,
        before: Option<usize>,
    }
    let mut nodes: Vec<Node> = Vec::new();
    for (number, line) in lines.iter().enumerate() {
        if line.label.is_empty() || line.is_part {
            continue;
        }
        // The numbers may begin anew in each part.
        let part = lines[..number].iter().rposition(|line| line.is_part);
        for reading in readings(&line.label) {
            let own = |depth: usize| {
                let usual = looks.and_then(|looks| looks.share(depth, &line.look));
                let fits = usual.map_or(
                    0.0,
                    |share| if share > 0.3 { 1.0 } else { share * 5.0 - 2.5 },
                );
                weight(line)
                    + if line.listed || line.title.is_empty() || line.is_result {
                        0.0
                    } else if line.faint.is_some() {
                        fits.max(0.0) * 0.5
                    } else {
                        fits
                    }
            };
            let first = missing_before(&reading);
            let mut best = (
                own(reading.len() - 1) - first.min(3.0),
                None,
                reading.clone(),
            );
            for (index, node) in nodes.iter().enumerate() {
                if node.line == number {
                    continue;
                }
                let (cost, path) = match step(&node.path, &reading) {
                    Some((missing, path)) => {
                        let deep = path.len() > 1;
                        let each = if deep { 0.25 } else { 0.6 };
                        let cost = if missing == 0.0 {
                            -NEXT
                        } else {
                            (each * missing).min(3.0)
                        };
                        (cost, path)
                    }
                    None if first == 0.0 && !line.title.is_empty() => {
                        let is_part = part.is_some_and(|part| node.line < part);
                        (if is_part { 0.0 } else { ANEW }, reading.clone())
                    }
                    None => continue,
                };
                let worth = node.worth + own(path.len() - 1) - cost;
                if worth > best.0 {
                    best = (worth, Some(index), path);
                }
            }
            nodes.push(Node {
                line: number,
                path: best.2,
                worth: best.0,
                before: best.1,
            });
        }
    }
    let last = (0..nodes.len()).max_by(|a, b| nodes[*a].worth.total_cmp(&nodes[*b].worth));
    let mut at = last.filter(|last| nodes[*last].worth > 0.0);
    let mut found = Vec::new();
    while let Some(index) = at {
        found.push(Numbered {
            line: nodes[index].line,
            path: nodes[index].path.clone(),
        });
        at = nodes[index].before;
    }
    found.reverse();
    // One number alone does not go on.
    let titles = found.iter().filter(|own| !lines[own.line].title.is_empty());
    if titles.count() < 2 {
        Vec::new()
    } else {
        found
    }
}

/// How many headings are missing before the first one.
fn missing_before(path: &[Count]) -> f32 {
    let steps: u32 = path.iter().map(|count| count.steps()).sum();
    steps as f32 + (path.len() - 1) as f32
}

/// A heading with a number, for what refers to it.
pub struct Section {
    pub label: String,
    pub title: String,
    pub place: Place,
    pub is_appendix: bool,
}

/// A heading that was chosen, with its level.
struct Chosen {
    line: usize,
    level: usize,
    numbered: bool,
}

impl Headings {
    /// Finds the lines of a page that may be headings.
    pub fn read(&mut self, page: &Page<'_>) {
        if self.lines.len() < MOST {
            let (lines, faint) = page.find();
            self.lines.extend(lines);
            self.faint.extend(faint);
        }
    }

    /// Drops what turned out to be at the edge of a page.
    pub fn retain(&mut self, keep: impl Fn(&Place) -> bool) {
        self.lines.retain(|line| keep(&line.place));
        self.faint.retain(|line| keep(&line.place));
    }

    /// "3.1 Kites that fly" stands apart in a line of its own, but nothing in its font says that it is
    /// a title. If its number goes on, it is one, unless the other titles of its level are set apart.
    fn give_titles(&self, lines: &mut [Line], numbered: &[Numbered]) {
        /// Space above and below, a short line and a capital say so together.
        const APART: f32 = -1.05;
        let strong = numbered.iter().filter(|own| {
            let line = &lines[own.line];
            let look = &line.look;
            !line.title.is_empty()
                && (matches!(look.style, Style::Bold | Style::Caps) || look.size > 1)
        });
        let strong: Vec<usize> = strong.map(|own| own.path.len()).collect();
        for own in numbered
            .iter()
            .filter(|own| !strong.contains(&own.path.len()))
        {
            let line = &mut lines[own.line];
            let same = |faint: &&Line| faint.at == line.at && !faint.is_result;
            let faint = self
                .faint
                .iter()
                .find(same)
                .filter(|_| line.title.is_empty());
            if let Some(faint) = faint.filter(|own| own.faint > Some(APART)) {
                *line = Line {
                    faint: None,
                    ..faint.clone()
                };
            }
        }
    }

    /// The outline, in the order of reading, and the headings in it that have a number. Nothing
    /// if it is not clear enough.
    pub fn finish(mut self) -> Option<(Vec<OutlineItem>, Vec<Section>)> {
        let mut lines = std::mem::take(&mut self.lines);
        // A table of contents that was not known as one lists what comes again.
        drop_first_of_two(&mut lines);
        drop_authors(&mut lines);
        let mut numbered = chain(&lines, None);
        self.give_titles(&mut lines, &numbered);
        for _ in 0..2 {
            let mut looks = Looks::default();
            for own in &numbered {
                let line = &lines[own.line];
                if !line.title.is_empty() && !line.is_result {
                    looks.add(own.path.len() - 1, line.look, weight(line));
                }
            }
            numbered = chain(&lines, Some(&looks));
            // What was not set like a heading, and has a number that is missing.
            let wanted = wanted(&lines, &numbered, std::mem::take(&mut self.faint));
            if !wanted.is_empty() {
                lines.extend(wanted);
                lines.sort_by_key(|line| line.at);
                numbered = chain(&lines, Some(&looks));
            }
        }
        let chosen = choose(&lines, &numbered);
        if !is_usable(&lines, &chosen, &numbered) {
            return None;
        }
        let sections = chosen.iter().filter(|own| own.numbered);
        let sections = sections
            .map(|own| &lines[own.line])
            .filter(|line| !line.is_part);
        let sections = sections.map(|line| Section {
            label: line.label.clone(),
            title: line.title.clone(),
            place: line.place,
            is_appendix: line.is_appendix,
        });
        Some((items(&lines, &chosen), sections.collect()))
    }
}

/// Those of some lines that have a number which is missing between two of the chain, or would come
/// next. What the table of contents lists is wanted as well.
fn wanted(lines: &[Line], numbered: &[Numbered], faint: Vec<Line>) -> Vec<Line> {
    let fits = |line: &Line| {
        let after = numbered.partition_point(|own| lines[own.line].at < line.at);
        let (before, next) = (
            after.checked_sub(1).map(|at| &numbered[at]),
            numbered.get(after),
        );
        readings(&line.label).iter().any(|own| {
            let path = match before {
                Some(before) => match step(&before.path, own) {
                    Some((0.0, path)) => path,
                    // One of several that are missing.
                    Some((_, path)) if next.is_some() => path,
                    _ => return false,
                },
                None if next.is_some() => own.clone(),
                None => return false,
            };
            next.is_none_or(|next| next.path != path && step(&path, &next.path).is_some())
        })
    };
    let wanted = faint.into_iter();
    wanted
        .filter(|line| !line.is_part && !line.is_result && (line.listed || fits(line)))
        .collect()
}

/// "A. Nobody" above the abstract or the introduction wrote the paper.
fn drop_authors(lines: &mut Vec<Line>) {
    let begins = lines.iter().rposition(|line| {
        line.known == Some(Known::LeftOut) && line.place.page < 2
            || line.known == Some(Known::Introduction)
    });
    let mut at = 0;
    lines.retain(|line| {
        at += 1;
        let letter = line.label.starts_with(|c: char| c.is_ascii_uppercase())
            && !line.is_part
            && !line.is_appendix
            && !is_numeral(&line.label);
        !letter || begins.is_none_or(|begins| at > begins)
    });
}

/// Of two lines with the same number and title the first one is in a table of contents.
fn drop_first_of_two(lines: &mut Vec<Line>) {
    let mut last: HashMap<(String, String), usize> = HashMap::new();
    for (at, line) in lines.iter().enumerate() {
        if !line.label.is_empty() && !line.title.is_empty() {
            last.insert((line.label.clone(), plain(&line.title)), at);
        }
    }
    let mut at = 0;
    lines.retain(|line| {
        let own = last.get(&(line.label.clone(), plain(&line.title)));
        at += 1;
        own.is_none_or(|last| *last == at - 1)
    });
}

/// Whether "4.2 Notation. Let" stands between the headings 4.1 and 4.3, and is set as these are.
fn is_among_titles(lines: &[Line], numbered: &[Numbered], own: &Numbered) -> bool {
    let depth = own.path.len();
    let beside = numbered.iter().filter(|other| {
        let last = own.path[depth - 1];
        other.path.len() == depth
            && other.path[..depth - 1] == own.path[..depth - 1]
            && matches!(other.path[depth - 1].after(last), Some(-1 | 1))
    });
    let mut beside = beside.peekable();
    beside.peek().is_some()
        && beside.all(|other| {
            let line = &lines[other.line];
            !line.title.is_empty() && !line.is_result && is_alike(&line.look, &lines[own.line].look)
        })
}

/// Adds the headings without a number to those with one.
fn choose(lines: &[Line], numbered: &[Numbered]) -> Vec<Chosen> {
    let mut looks = Looks::default();
    let is_part = |line: &&Line| line.is_part && !line.look.runs_in && !line.title.is_empty();
    let parts = lines.iter().filter(is_part).count() > 1;
    let mut chosen: Vec<Chosen> = Vec::new();
    for (at, _) in lines
        .iter()
        .enumerate()
        .filter(|(_, line)| parts && is_part(line))
    {
        chosen.push(Chosen {
            line: at,
            level: 0,
            numbered: true,
        });
    }
    // Sections are below parts. Those of a chapter have its number: "2.1".
    let below = parts && numbered.iter().any(|own| own.path.len() == 1);
    for own in numbered {
        let line = &lines[own.line];
        let level = own.path.len() - 1 + usize::from(below);
        if line.title.is_empty() || line.is_result && !is_among_titles(lines, numbered, own) {
            continue;
        }
        looks.add(level, line.look, weight(line));
        chosen.push(Chosen {
            line: own.line,
            level,
            numbered: true,
        });
    }
    let first = chosen.iter().map(|own| own.line).min();
    let introduction = lines
        .iter()
        .position(|line| line.known == Some(Known::Introduction));
    // The title of the paper and its authors come before all others.
    let begins = match (first, introduction) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b).unwrap_or(usize::MAX),
    };
    let abstracts = lines
        .iter()
        .rposition(|line| line.known == Some(Known::LeftOut) && line.place.page < 2);
    let begins = if begins == usize::MAX {
        abstracts.map_or(0, |at| at + 1)
    } else {
        begins
    };
    // How often each look is there among the lines without a number.
    let mut times: HashMap<Look, usize> = HashMap::new();
    // The addresses of the authors come after the references.
    let ends = lines
        .iter()
        .rposition(|line| line.known == Some(Known::Usual) && is_references(line));
    // Before the first and after the last one there are the title, the authors and their addresses. A
    // heading that stands there is set just like the others.
    let page = |at: usize| lines[at].place.page;
    let stands_out = |at: usize, line: &Line| {
        let later = abstracts.is_some_and(|abstracts| page(at) > page(abstracts));
        let after = ends.is_some_and(|ends| at > ends);
        !line.look.runs_in
            && !line.look.centred
            && line.space > 1.0
            && (after && looks.level(&line.look) == Some(0) && line.look.size > 1
                || at < begins && later && looks.level(&line.look).is_some())
    };
    let outside: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(at, line)| line.label.is_empty() && stands_out(*at, line))
        .map(|(at, _)| at)
        .collect();
    let is_free = |at: usize, line: &Line| {
        let inside = at >= begins && ends.is_none_or(|ends| at <= ends);
        line.label.is_empty()
            && line.known != Some(Known::LeftOut)
            && (inside
                || at >= begins && (line.known.is_some() || line.listed)
                || outside.contains(&at))
    };
    for (at, line) in lines.iter().enumerate() {
        if is_free(at, line) {
            let look = Look {
                centred: false,
                ..line.look
            };
            *times.entry(look).or_default() += 1;
        }
    }
    let has_numbers = chosen
        .iter()
        .filter(|own| own.level == usize::from(parts))
        .count()
        > 1;
    // Without numbers, the look of the introduction or of the references is that of a section.
    if !has_numbers {
        let sections = lines.iter().enumerate();
        let sections = sections.filter(|(at, line)| is_free(*at, line) && line.known.is_some());
        for (_, line) in sections {
            if line.look.style != Style::Roman || line.look.capitals || line.look.size > 1 {
                looks.add(0, line.look, weight(line));
            }
        }
    }
    for (at, line) in lines.iter().enumerate() {
        if !is_free(at, line) {
            continue;
        }
        let look = &line.look;
        let common = Look {
            centred: false,
            ..*look
        };
        let marked =
            matches!(look.style, Style::Bold | Style::Caps) || look.capitals || look.size > 1;
        // "8-storey houses, seen from above" is the caption of a table.
        let marked = marked && (look.size > 1 || !line.title.starts_with(|c: char| c.is_numeric()));
        let usual = looks.level(look);
        let often = times.get(&common).copied().unwrap_or(0);
        let level = if is_references(line) && line.known.is_some() {
            Some(0)
        } else if line.known.is_some() || line.listed {
            Some(usual.unwrap_or(0))
        } else if !marked || line.space < 0.3 {
            None
        } else if look.runs_in {
            // Beginnings of paragraphs, unless they are all there is below the sections.
            let below = usize::from(parts) + 1;
            (often > 2 && looks.of.len() <= below && line.space > 0.4).then_some(below)
        } else if usual.is_some() {
            usual
        } else {
            (often > 1).then_some(looks.of.len().max(1))
        };
        if let Some(level) = level {
            chosen.push(Chosen {
                line: at,
                level,
                numbered: false,
            });
        }
    }
    chosen.sort_by_key(|own| own.line);
    chosen
}

fn is_references(line: &Line) -> bool {
    let title = plain(&line.title);
    ["ref", "bib", "lit", "works", "selected"]
        .iter()
        .any(|name| title.starts_with(name))
}

/// Whether an outline is worth showing. It needs two headings beside the references and the like.
/// Where there are numbers, at most a third of the sections up to the last one may be missing.
fn is_usable(lines: &[Line], chosen: &[Chosen], numbered: &[Numbered]) -> bool {
    let real = chosen
        .iter()
        .filter(|own| lines[own.line].known != Some(Known::Usual));
    if real.count() < 2 {
        return false;
    }
    let mut top: Vec<u32> = numbered
        .iter()
        .filter(|own| matches!(own.path[0], Count::Number(_) | Count::Roman(_)))
        .map(|own| own.path[0].steps() + 1)
        .collect();
    top.dedup();
    let most = top.iter().max().copied().unwrap_or(0);
    let has_numbers = chosen.iter().filter(|own| own.numbered).count() * 2 > chosen.len();
    !has_numbers || top.len() * 3 >= most as usize * 2
}

fn items(lines: &[Line], chosen: &[Chosen]) -> Vec<OutlineItem> {
    let mut items: Vec<OutlineItem> = Vec::new();
    for own in chosen {
        let line = &lines[own.line];
        let before = items.last().map(|item| item.level + 1).unwrap_or(0);
        let title = [line.before.as_str(), line.title.as_str()].join(" ");
        items.push(OutlineItem {
            title: title.trim().to_owned(),
            level: before.min(own.level as u16),
            target: Some(Target::Page(Destination {
                page: line.place.page,
                point: Some(line.place.point()),
                zoom: None,
            })),
        });
    }
    items
}

#[cfg(test)]
mod tests;
