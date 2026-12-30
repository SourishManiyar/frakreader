//! Finds what may be a reference in a text: "Lemmas 2.1 and 2.3", "(2.1)–(2.4)",
//! "[12, Theorem 5]", "Durrett (2019)". What each points to is decided once the whole paper
//! has been read (`resolve`).

use std::ops::Range;

use super::flow::{Letter, places, string};
use super::names::{Class, Name, is_formula_name, is_label, is_numeral, name};
use super::web;
use crate::passage::rows::Style;
use frakreader_model::Place;

/// A bracket with more letters than this is no citation.
const LONGEST_BRACKET: usize = 260;
/// How far after "Theorem 5 of" a citation may come, in letters.
const LONGEST_OF: usize = 90;
/// How much of the sentence is kept on each side, in letters.
const AROUND: usize = 130;

/// How a reference is written.
#[derive(Clone, Debug, PartialEq)]
pub enum Form {
    /// "Theorem 3.2", and whether the number is in brackets: "Theorem (3.2)".
    Named(Name, bool),
    /// "(3.2)"
    Number(Before, Word),
    /// "by 3.2", without a name or brackets.
    Bare,
    /// "\[12\]", a part of a bracket. Whether all of them are entries is known later.
    Cited {
        /// The number of the bracket on this page: its parts belong together.
        bracket: usize,
        /// "5" in "\[3, 5–7\]" is the first of a range.
        range: bool,
    },
    /// "(2; 5)", or raised as in "Durrett²,⁵". Whether this paper cites that way is known
    /// later.
    Listed {
        bracket: usize,
        raised: bool,
    },
    /// "Durrett (2019)"
    Year {
        names: Vec<String>,
        others: bool,
    },
    Address(web::What),
}

/// The word before "(3.2)".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// "equation", "by", "in", "and"
    Leads,
    /// "part", "case", "condition"
    Part,
    /// It begins a sentence or a line.
    Start,
    Other,
}

/// What the word before "(3)" names, where a paper cites in round brackets as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// "the system (3)"
    Formula,
    /// "by Durrett (3)"
    Person,
    Other,
}

/// Whether it is about another paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outside {
    No,
    /// Perhaps, and then the one cited at this letter.
    Perhaps(usize),
    /// The one cited at this letter.
    Cited(usize),
    /// One that is not cited there: "Theorem 5 of loc. cit."
    Unknown,
}

/// What may be a reference.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub form: Form,
    /// As it is written, with the name.
    pub text: String,
    /// "3.2", "12", "2019a"
    pub label: String,
    /// "(ii)", or "Theorem 5" in "\[12, Theorem 5\]"
    pub part: String,
    pub letters: Range<usize>,
    pub outside: Outside,
}

/// A candidate that no longer needs the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub form: Form,
    pub text: String,
    pub label: String,
    pub part: String,
    pub places: Vec<Place>,
    /// The candidate with the citation it belongs to, and whether that is sure.
    pub outside: Option<(Option<usize>, bool)>,
    pub sentence: String,
    /// Where it is in the sentence, in bytes.
    pub at: Range<usize>,
}

fn inks(text: &[Letter], at: usize) -> Option<char> {
    text.get(at).map(|letter| letter.c)
}

fn text_is(text: &[Letter], at: usize, c: char) -> bool {
    inks(text, at) == Some(c)
}

/// The next place that is not a space. A break counts as one if `breaks`.
fn skip(text: &[Letter], mut at: usize, breaks: bool) -> usize {
    let mut most = 3;
    while most > 0 && matches!(inks(text, at), Some(' ')) || breaks && inks(text, at) == Some('\n')
    {
        at += 1;
        most -= 1;
        if most == 0 {
            break;
        }
    }
    at
}

fn word_end(text: &[Letter], from: usize) -> usize {
    let letters = text[from..].iter().take(30);
    from + letters
        .take_while(|l| l.c.is_alphabetic() && l.style != Style::Math)
        .count()
}

fn begins(text: &[Letter], at: usize, word: &str) -> bool {
    let mut letters = text[at.min(text.len())..].iter();
    word.chars().all(|c| {
        letters
            .next()
            .is_some_and(|l| l.c.to_ascii_lowercase() == c)
    })
}

/// A number of a result or a formula that starts here, without the point of a sentence.
fn label_at(text: &[Letter], from: usize) -> Option<Range<usize>> {
    let fits = |l: &Letter| {
        !l.small && (l.c.is_ascii_alphanumeric() && l.style != Style::Math || l.c == '.')
    };
    let row = text.get(from)?.row;
    let c = |at: usize| inks(text, at).unwrap_or(' ');
    // "Table A-1"
    let joined = c(from).is_ascii_uppercase() && c(from + 1) == '-' && c(from + 2).is_ascii_digit();
    let start = if joined { from + 2 } else { from };
    let mut end = start
        + text[start..]
            .iter()
            .take(12)
            .take_while(|l| fits(l))
            .count();
    // "3." at the end of a line, and "2" at the start of the next one.
    let same_row = |i: usize| text[i].row == row;
    while end > from && (text[end - 1].c == '.' || !same_row(end - 1)) {
        end -= 1;
    }
    // "2.1′", "2.1*"
    if end > from
        && text
            .get(end)
            .is_some_and(|l| matches!(l.c, '′' | '\'' | '’'))
    {
        let ends = !text.get(end + 1).is_some_and(|l| l.c.is_alphabetic());
        end += usize::from(ends);
    }
    if text
        .get(end)
        .is_some_and(|l| l.c.is_alphanumeric() && !l.small)
    {
        return None;
    }
    let label: String = text[from..end].iter().map(|l| l.c).collect();
    is_label(&label).then_some(from..end)
}

/// "(ii)", "(a)" after a number, with at most one space before it.
fn part_at(text: &[Letter], from: usize) -> Option<Range<usize>> {
    let mut start = from;
    if inks(text, start) == Some('.') && inks(text, start + 1) == Some('(') {
        start += 1;
    }
    start = if inks(text, start) == Some(' ') {
        start + 1
    } else {
        start
    };
    if inks(text, start) != Some('(') {
        return None;
    }
    let inner = text[start + 1..].iter().take(6).position(|l| l.c == ')')?;
    let word: String = text[start + 1..start + 1 + inner]
        .iter()
        .map(|l| l.c)
        .collect();
    let one = word.chars().count() == 1 && word.chars().all(|c| c.is_ascii_alphanumeric());
    // "(b2)", but not "(or)".
    let lettered = word.len() == 2
        && word.starts_with(|c: char| c.is_ascii_alphabetic())
        && word.ends_with(|c: char| c.is_ascii_digit());
    (one || is_numeral(&word) || lettered).then_some(start..start + inner + 2)
}

/// What somebody may have written.
const PAPERS: [&str; 8] = [
    "paper",
    "book",
    "article",
    "work",
    "thesis",
    "survey",
    "monograph",
    "textbook",
];

/// Whether a part of a citation says where to look in the paper: "Theorem 5", "p. 7", "§2".
fn is_locator(part: &str) -> bool {
    let end = part
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(part.len());
    let page = ["p", "pp", "page", "pages", "vol", "no", "chapitre", "seite"];
    let word = &part[..end];
    part.starts_with('§')
        || end > 1
            && end < part.len()
            && name(word).class != Class::Other
            && part[end..].starts_with([' ', '.'])
        || end < part.len()
            && page.contains(&word.to_lowercase().as_str())
            && part[end..].starts_with([' ', '.'])
}

/// What joins two numbers of a list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Joint {
    Comma,
    And,
    Range,
}

/// What comes between two numbers, and where the next one starts.
fn joint(text: &[Letter], from: usize) -> Option<(Joint, usize)> {
    let mut at = skip(text, from, false);
    let mut joint = None;
    if matches!(inks(text, at), Some(',' | ';')) {
        joint = Some(Joint::Comma);
        at = skip(text, at + 1, false);
    }
    if joint.is_none() && matches!(inks(text, at), Some('–' | '-' | '—' | '−')) {
        let mut next = at + 1;
        while matches!(inks(text, next), Some('–' | '-')) {
            next += 1;
        }
        return Some((Joint::Range, skip(text, next, false)));
    }
    if inks(text, at) == Some('&') {
        return Some((Joint::And, skip(text, at + 1, false)));
    }
    let end = word_end(text, at);
    let word: String = text[at..end].iter().map(|l| l.c).collect();
    match word.as_str() {
        "and" | "or" | "et" | "und" | "ou" | "y" | "oder" | "resp" => {
            let mut next = end;
            if inks(text, next) == Some('.') {
                next += 1;
            }
            Some((Joint::And, skip(text, next, false)))
        }
        "to" | "through" | "bis" => Some((Joint::Range, skip(text, end, false))),
        "" => joint.map(|joint| (joint, at)),
        _ => None,
    }
}

pub struct Scanner<'a> {
    text: &'a [Letter],
    found: Vec<Found>,
    brackets: usize,
}

/// Everything in a text that may be a reference.
pub fn scan(text: &[Letter]) -> Vec<Found> {
    let mut scanner = Scanner {
        text,
        found: Vec::new(),
        brackets: 0,
    };
    let addresses = web::find(text);
    let mut addresses = addresses.into_iter().peekable();
    let mut at = 0;
    while at < text.len() {
        if let Some(address) = addresses.next_if(|address| address.letters.start <= at) {
            let shown = string(&text[address.letters.clone()]);
            at = address.letters.end.max(at);
            scanner.found.push(Found {
                label: String::new(),
                part: String::new(),
                text: shown.replace(' ', ""),
                form: Form::Address(address.what),
                letters: address.letters,
                outside: Outside::No,
            });
            continue;
        }
        at = scanner.step(at).max(at + 1);
    }
    scanner.join_groups();
    scanner.found
}

impl Scanner<'_> {
    /// Looks at what starts here, and gives where to go on.
    fn step(&mut self, at: usize) -> usize {
        let letter = &self.text[at];
        if letter.small && !letter.taken && letter.c.is_ascii_digit() {
            return self.raised(at);
        }
        if letter.taken || letter.small {
            return at + 1;
        }
        match letter.c {
            '[' => self.bracket(at),
            '(' => self.number(at),
            '§' => self.named(at, at + 1),
            c if c.is_alphabetic() && letter.style != Style::Math => {
                let end = word_end(self.text, at).max(at + 1);
                self.named(at, end)
            }
            c if c.is_ascii_digit() => match self.bare(at) {
                Some(end) => end,
                None => self.year(at),
            },
            _ => at + 1,
        }
    }

    fn string(&self, letters: Range<usize>) -> String {
        string(&self.text[letters])
    }

    /// "Theorem 3.2", "Lemmas 2.1 and 2.3", "Sect. 4", "§4"
    fn named(&mut self, start: usize, end: usize) -> usize {
        let text = self.text;
        let word = self.string(start..end);
        let sign = word == "§";
        let mut at = end;
        let mut known = if sign {
            let mut known = name("section");
            if inks(text, at) == Some('§') {
                at += 1;
                known.plural = true;
            }
            known
        } else {
            if end - start < 2 {
                return end;
            }
            name(&word)
        };
        let capital = word.starts_with(char::is_uppercase);
        if known.class == Class::Other && (!capital || end - start < 4) {
            return end;
        }
        // Short forms are only known with a point or a capital letter.
        let point = inks(text, at) == Some('.');
        if end - start < 5 && !sign && !capital && !point && known.means.len() > word.len() {
            return end;
        }
        if point {
            if known.class == Class::Other {
                return end;
            }
            at += 1;
        }
        // "Theorem 3.2" may be divided over two lines, or two pages.
        let gap = at;
        at = skip(text, at, true);
        let digit = inks(text, at).is_some_and(|c| c.is_ascii_digit());
        // "Lemma2.2", where a space is missing.
        let close = known.class != Class::Other && digit && end - start > 4;
        if at == gap && !sign && !point && !close && inks(text, at) != Some('(') {
            return end;
        }
        // "Theorem (2.2)"
        let bracket = inks(text, at) == Some('(');
        if bracket && known.class == Class::Other {
            // "Using (2.1)"
            return end;
        }
        let Some(label) = label_at(text, at + usize::from(bracket)) else {
            return end;
        };
        if text[label.start].taken || bracket && inks(text, label.end) != Some(')') {
            return end;
        }
        // "In A", "Then I": a single letter needs a name that is known.
        let shown = self.string(label.clone());
        let digit = |label: &str| label.contains(|c: char| c.is_ascii_digit());
        if known.class == Class::Other && !digit(&shown) {
            return end;
        }
        if known.class == Class::Part {
            if !shown.contains('.') {
                return at.max(end);
            }
            // "Statement 2.11" is one of the author's results.
            known.class = Class::Other;
        }
        // "Theorem A" is a name, "theorem a" and "theorem I" are not.
        if !digit(&shown) && !capital && !sign && known.class != Class::Section {
            return end;
        }
        let single = if known.plural && !sign && known.class != Class::Other {
            let shorter = word.strip_suffix(['s', 'S']).unwrap_or(&word);
            match shorter.strip_suffix("ie") {
                Some(stem) => format!("{stem}y"),
                None => shorter.to_owned(),
            }
        } else {
            word.clone()
        };
        let single = if point { format!("{single}.") } else { single };
        let first = self.found.len();
        let mut from = start;
        let mut label = label;
        let mut inside = bracket;
        let mut done;
        let depth = |label: &str| label.matches('.').count();
        let pattern = depth(&shown);
        known.plural |= sign;
        loop {
            let shown = self.string(label.clone());
            let part = (!inside).then(|| part_at(text, label.end)).flatten();
            done = label.end + usize::from(inside);
            let mut part_text = String::new();
            if let Some(part) = part {
                part_text = self
                    .string(part.clone())
                    .trim_start_matches(['.', ' '])
                    .into();
                done = part.end;
            }
            self.found.push(Found {
                form: Form::Named(known.clone(), inside),
                text: if sign {
                    format!("§{shown}{part_text}")
                } else {
                    format!("{single} {shown}{part_text}")
                },
                label: shown,
                part: part_text,
                letters: from..done,
                outside: Outside::No,
            });
            // More parts of the same: "(i) and (ii)"
            let has_parts = done > label.end + usize::from(inside);
            while has_parts
                && let Some((_, next)) = joint(text, done)
                && let Some(part) = part_at(text, next).filter(|part| part.start == next)
            {
                done = part.end;
            }
            let Some((joint, next)) = joint(text, done) else {
                break;
            };
            let bracket = inks(text, next) == Some('(');
            let Some(another) = label_at(text, next + usize::from(bracket)) else {
                break;
            };
            if bracket && inks(text, another.end) != Some(')') || text[another.start].taken {
                break;
            }
            // "Theorem 3.1, (4.1)": the second is a formula.
            if bracket != inside {
                break;
            }
            let shown = self.string(another.clone());
            // "Lemma 2.1 and 2.3" is a list, "Lemma 3 and 4 others" is none.
            let alike = depth(&shown) == pattern && pattern > 0;
            let listed = known.plural && (alike || pattern == 0 || digit(&shown));
            if !(listed || alike || joint == Joint::Range && depth(&shown) == pattern) {
                break;
            }
            // "Theorems 5, 1998"
            if shown.len() == 4 && pattern == 0 && digit(&shown) {
                break;
            }
            // "Lemma 2.1, 3.4 cm"
            if joint == Joint::Comma && !known.plural && !alike {
                break;
            }
            from = next;
            label = another;
            inside = bracket;
        }
        let outside = self.outside(start, done);
        for found in &mut self.found[first..] {
            found.outside = outside;
        }
        done
    }

    /// Whether what stands before or after a reference says that it is about another paper.
    fn outside(&self, start: usize, end: usize) -> Outside {
        let text = self.text;
        let after = skip(text, end, true);
        if inks(text, after) == Some('[') && self.looks_cited(after) {
            // "Theorem 5 [12]": this paper's, with its source, or that of the other paper.
            return Outside::Perhaps(after);
        }
        if inks(text, after) == Some('(') {
            let inner = after + 1;
            let see = ["see ", "cf. ", "cf.", "in ", "of ", "from "];
            let skipped = see.iter().find(|see| begins(text, inner, see));
            let inner = inner + skipped.map_or(0, |see| see.len());
            if inks(text, inner) == Some('[') && self.looks_cited(inner) {
                return Outside::Perhaps(inner);
            }
        }
        let word_ends = word_end(text, after);
        let word = self.string(after..word_ends);
        if matches!(
            word.as_str(),
            "of" | "in" | "from" | "de" | "dans" | "von" | "aus" | "by" | "du" | "due" | "des"
        ) {
            let strong = !matches!(word.as_str(), "by" | "due");
            match self.belongs(skip(text, word_ends, true)) {
                // One result is not in two papers: "the proof of Theorem 5 in [3, 4]".
                Outside::Cited(at) if !strong || self.cites_several(at) => {
                    return Outside::Perhaps(at);
                }
                Outside::No => {}
                outside => return outside,
            }
        }
        self.outside_before(start)
    }

    /// "[12] Theorem 5", "[12], Theorem 5", "Durrett (2019, Theorem 5)"
    fn outside_before(&self, start: usize) -> Outside {
        let text = self.text;
        let mut at = start;
        let mut comma = false;
        let mut steps = 0;
        while at > 0 && steps < 4 {
            match text[at - 1].c {
                ' ' | '\n' => {}
                ',' | ':' if !comma => comma = true,
                _ => break,
            }
            at -= 1;
            steps += 1;
        }
        let before = at.checked_sub(1).map(|i| text[i].c);
        let close = |open: char| {
            let from = at.saturating_sub(LONGEST_BRACKET);
            let inner = text[from..at - 1].iter().rposition(|l| l.c == open);
            inner.map(|i| from + i)
        };
        match before {
            // "Reed [2009], Theorem 5"
            Some(']') if self.year_before(at - 1).is_some() => {
                let year = self.year_before(at - 1).unwrap_or_default();
                if comma {
                    Outside::Perhaps(year)
                } else {
                    Outside::Cited(year)
                }
            }
            Some(']') => match close('[').filter(|open| self.looks_cited(*open)) {
                // "[12, Lemma 7], Theorem 5"
                Some(open) if comma && self.cites_a_result(open) => Outside::No,
                Some(open) if comma => Outside::Perhaps(open),
                Some(open) => Outside::Cited(open),
                None => Outside::No,
            },
            // "(Durrett, 2019, Theorem 5)", "Durrett (2019), Theorem 5"
            Some(c) if (c.is_ascii_digit() || c.is_ascii_lowercase()) && comma => {
                match self.year_before(at) {
                    Some(year) => Outside::Cited(year),
                    None => Outside::No,
                }
            }
            // "[12] (Theorem 5)", "Durrett (2019) (Theorem 5)"
            Some('(') if !comma => {
                let mut open = at - 1;
                while open > 0 && matches!(text[open - 1].c, ' ' | '\n') {
                    open -= 1;
                }
                let last = open.checked_sub(1).map(|i| text[i].c);
                if !matches!(last, Some(']' | ')')) {
                    return Outside::No;
                }
                let from = open.saturating_sub(LONGEST_BRACKET);
                let inner = text[from..open - 1].iter().rposition(|l| l.c == '[');
                let cited = inner.map(|i| from + i).filter(|i| self.looks_cited(*i));
                let year = self.year_before(open - 1);
                match cited.filter(|_| last == Some(']')).or(year) {
                    Some(cited) => Outside::Cited(cited),
                    None => Outside::No,
                }
            }
            Some(')') => match self.year_before(at - 1) {
                Some(year) if comma => Outside::Perhaps(year),
                Some(year) => Outside::Cited(year),
                None => Outside::No,
            },
            _ => Outside::No,
        }
    }

    /// The start of a year that ends here.
    fn year_before(&self, end: usize) -> Option<usize> {
        let text = self.text;
        let mut at = end;
        if at > 0 && text[at - 1].c.is_ascii_lowercase() {
            at -= 1;
        }
        let start = at.checked_sub(4)?;
        let year: String = text[start..at].iter().map(|l| l.c).collect();
        // "in 1919, Section 2" cites nobody.
        let near = self.found.iter().rev().take(4);
        let mut near = near.filter(|found| matches!(found.form, Form::Year { .. }));
        let cited = near.any(|found| found.letters.contains(&start));
        (cited && is_year(&year)).then_some(start)
    }

    /// What follows "Theorem 5 of": another paper, or something of this one.
    fn belongs(&self, from: usize) -> Outside {
        let text = self.text;
        let end = (from + LONGEST_OF).min(text.len());
        let rest = self.string(from..end).to_lowercase();
        for other in [
            "loc",
            "op.",
            "op ",
            "ibid",
            "his paper",
            "her paper",
            "their paper",
            "that paper",
            "that article",
            "the same paper",
            "the previous paper",
            "the original",
        ] {
            if rest.starts_with(other) {
                return Outside::Unknown;
            }
        }
        let mut at = from;
        let mut names = 0;
        // "the famous paper of Smith"
        let mut paper = false;
        while at < end {
            let letter = &text[at];
            match letter.c {
                '[' if self.looks_cited(at) => return Outside::Cited(at),
                '[' | ';' | ':' => break,
                '(' | ' ' | '\n' | ',' | '\'' | '’' | '-' | '&' => at += 1,
                '.' => {
                    // The point of "J. Smith" or "et al.", not that of a sentence.
                    let before = text[..at].iter().rev().take_while(|l| l.c.is_alphabetic());
                    let length = before.count();
                    if length > 1 && !self.string(at.saturating_sub(2)..at).eq("al") {
                        break;
                    }
                    at += 1;
                }
                c if c.is_ascii_digit() => {
                    let year = self.string(at..(at + 4).min(text.len()));
                    if is_year(&year) && names > 0 {
                        return Outside::Cited(at);
                    }
                    break;
                }
                c if c.is_alphabetic() => {
                    let stop = word_end(text, at);
                    if stop == at {
                        break;
                    }
                    let word = self.string(at..stop);
                    let known = name(&word);
                    // "Theorem 5 of Section 2 of [12]": the next reference decides.
                    if known.class != Class::Other
                        && label_at(
                            text,
                            skip(
                                text,
                                stop + usize::from(inks(text, stop) == Some('.')),
                                true,
                            ),
                        )
                        .is_some()
                    {
                        break;
                    }
                    let small = [
                        "the",
                        "paper",
                        "papers",
                        "book",
                        "by",
                        "and",
                        "et",
                        "al",
                        "article",
                        "work",
                        "s",
                        "of",
                        "his",
                        "her",
                        "their",
                        "recent",
                        "survey",
                        "monograph",
                        "thesis",
                        "our",
                        "previous",
                        "earlier",
                        "in",
                        "reference",
                        "ref",
                        "refs",
                        "van",
                        "der",
                        "den",
                        "de",
                        "von",
                        "la",
                        "le",
                        "text",
                        "textbook",
                        "famous",
                        "classical",
                        "original",
                        "notes",
                        "lecture",
                        "same",
                        "authors",
                        "author",
                        "a",
                        "see",
                        "l",
                        "du",
                        "part",
                        "joint",
                        "with",
                    ];
                    paper |= PAPERS.contains(&word.as_str());
                    if word.starts_with(char::is_uppercase) {
                        names += 1;
                    } else if !small.contains(&word.as_str()) {
                        break;
                    }
                    at = stop;
                }
                _ => break,
            }
        }
        let first = text.get(from).map(|l| l.c);
        // "Theorem 5 of Smith", without a citation. Not "of Theorem 6".
        let word = self.string(from..word_end(text, from));
        let long = word.chars().count() > 2;
        // "J. Smith"
        let initial = inks(text, from + word.chars().count()) == Some('.') && names > 1;
        let capital = first.is_some_and(char::is_uppercase) && (long || initial);
        if (capital || paper) && name(&word).class == Class::Other && names > 0 {
            return Outside::Unknown;
        }
        Outside::No
    }

    /// The parts of a bracket, or nothing if it cannot be a citation.
    fn bracket_parts(&self, open: usize) -> Option<(Vec<Range<usize>>, usize)> {
        let text = self.text;
        let limit = (open + LONGEST_BRACKET).min(text.len());
        let mut depth = 0;
        let mut parts = Vec::new();
        let mut from = open + 1;
        for (at, letter) in text.iter().enumerate().take(limit).skip(open + 1) {
            match letter.c {
                '[' => return None,
                '(' => depth += 1,
                ')' => depth -= 1,
                ']' => {
                    parts.push(from..at);
                    let trimmed = parts.into_iter().map(|part| self.trimmed(part));
                    return Some((trimmed.collect(), at + 1));
                }
                // "[12: Theorem 5]"
                ':' if depth <= 0 && text.get(at + 1).is_some_and(|l| matches!(l.c, ' ' | '§')) => {
                    parts.push(from..at);
                    from = at + 1;
                }
                ',' | ';' if depth <= 0 => {
                    parts.push(from..at);
                    from = at + 1;
                }
                _ => {}
            }
        }
        None
    }

    /// Whether a bracket names more than one entry.
    fn cites_several(&self, open: usize) -> bool {
        let entry = |part: &Range<usize>| {
            self.is_entry_label(part) && !is_locator(&self.string(part.clone()))
        };
        self.bracket_parts(open)
            .is_some_and(|(parts, _)| parts.iter().filter(|part| entry(part)).count() > 1)
    }

    /// Whether a bracket says which result of the other paper is meant.
    fn cites_a_result(&self, open: usize) -> bool {
        let result = |part: &Range<usize>| {
            let word = part.start..word_end(self.text, part.start).min(part.end);
            name(&self.string(word)).class == Class::Result
        };
        self.bracket_parts(open)
            .is_some_and(|(parts, _)| parts.iter().skip(1).any(result))
    }

    fn trimmed(&self, mut part: Range<usize>) -> Range<usize> {
        let empty = |at: usize| self.text[at].c.is_whitespace();
        while part.start < part.end && empty(part.start) {
            part.start += 1;
        }
        while part.start < part.end && empty(part.end - 1) {
            part.end -= 1;
        }
        part
    }

    /// Whether this may be the label of an entry: "12", "Ath1", "BK72a", "H-P", "A–B".
    fn is_entry_label(&self, part: &Range<usize>) -> bool {
        let letters = &self.text[part.clone()];
        let length = letters.len();
        if length == 0 || length > 14 {
            return false;
        }
        // "[0, 1]", "[1, n]" and "[a, b]" are intervals.
        let maths = letters
            .iter()
            .any(|l| l.style == Style::Math && l.c.is_alphabetic());
        let known =
            |l: &Letter| l.c.is_alphanumeric() || " +-–−.'′’*&/:".contains(l.c) || l.c == '\u{2B9}';
        let spaces = letters.iter().filter(|l| l.c.is_whitespace()).count();
        let starts = letters[0].c.is_alphanumeric();
        starts && !maths && spaces < 3 && letters.iter().all(known)
    }

    fn looks_cited(&self, open: usize) -> bool {
        // "f[12]", or the end of a formula.
        let adjacent = open.checked_sub(1).map(|before| &self.text[before]);
        if adjacent.is_some_and(|l| {
            l.is_ink() && (l.style == Style::Math || l.c.is_ascii_digit() || l.small || l.c == ')')
        }) {
            return false;
        }
        // "for x in [1, 2]" is an interval.
        let mut before = open;
        while before > 0 && text_is(self.text, before - 1, ' ') {
            before -= 1;
        }
        if before > 3
            && self.string(before - 3..before) == " in"
            && self.text[before - 4].style == Style::Math
        {
            return false;
        }
        // "X → [1, ∞]", "A = [10]"
        if before > 0 && "→∈∉=×⊂⊆⊃⊇∪∩↦<>≤≥+".contains(self.text[before - 1].c)
        {
            return false;
        }
        self.bracket_parts(open).is_some_and(|(parts, _)| {
            // "[1, P/2]"
            let maths = |part: &Range<usize>| {
                let first = self.text[part.clone()].first();
                first.is_some_and(|l| l.c == '∞' || l.style == Style::Math && l.c.is_alphabetic())
            };
            if parts.iter().skip(1).any(maths) {
                return false;
            }
            // "[2009]" and "[Durrett, 2019]" are found by their years.
            let year = |part: &Range<usize>| {
                let digits = part.start..(part.start + 4).min(part.end);
                part.len() < 6 && is_year(&self.string(digits))
            };
            let first = self.after_see(&parts[0]);
            self.is_entry_label(&first) && !parts.iter().any(year)
        })
    }

    /// Without "see" or "cf." in front.
    fn after_see(&self, part: &Range<usize>) -> Range<usize> {
        let skipped = [
            "see also ",
            "see e.g. ",
            "see ",
            "cf. ",
            "cf.",
            "cf ",
            "e.g. ",
            "in ",
        ]
        .iter()
        .find(|word| begins(self.text, part.start, word));
        let start = part.start + skipped.map_or(0, |word| word.len());
        start.min(part.end)..part.end
    }

    /// "[12]", "[3, 5–7]", "[12, Theorem 5]"
    fn bracket(&mut self, open: usize) -> usize {
        if !self.looks_cited(open) {
            return open + 1;
        }
        let Some((parts, end)) = self.bracket_parts(open) else {
            return open + 1;
        };
        let bracket = self.brackets;
        self.brackets += 1;
        for (number, part) in parts.iter().enumerate() {
            let part = if number == 0 {
                self.after_see(part)
            } else {
                part.clone()
            };
            let shown = self.string(part.clone());
            // "5–7"
            let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            let range = shown.split_once(['–', '-', '−', '—']);
            let range = range.map(|(a, b)| (a.trim(), b.trim_matches([' ', '-', '–'])));
            if let Some((a, b)) = range.filter(|(a, b)| digits(a) && digits(b)) {
                for (label, first) in [(a, true), (b, false)] {
                    let letters = if first {
                        part.start..part.start + label.len()
                    } else {
                        part.end - label.len()..part.end
                    };
                    self.cite(label.to_owned(), letters, bracket, true);
                }
                continue;
            }
            if self.is_entry_label(&part) && (number == 0 || !is_locator(&shown)) {
                self.cite(shown.clone(), part.clone(), bracket, false);
                continue;
            }
            // What follows an entry says which part of it is meant.
            let last = self.found.last_mut();
            if let Some(last) = last
                && matches!(last.form, Form::Cited { bracket: same, .. } if same == bracket)
            {
                let space = if last.part.is_empty() { "" } else { ", " };
                last.part = format!("{}{space}{shown}", last.part);
                // All of it is the reference that a reader points at.
                last.letters.end = part.end.max(last.letters.end);
            } else if number == 0 {
                return open + 1;
            }
        }
        end
    }

    fn cite(&mut self, label: String, letters: Range<usize>, bracket: usize, range: bool) {
        self.found.push(Found {
            form: Form::Cited { bracket, range },
            text: format!("[{label}]"),
            label,
            part: String::new(),
            letters,
            outside: Outside::No,
        });
    }

    /// "(3.2)", "(2.1, 2.2)", "(∗)"
    fn number(&mut self, open: usize) -> usize {
        let text = self.text;
        let before = open.checked_sub(1).map(|before| &text[before]);
        // "f(5)" is no reference. "by(5)" may be one, where a space is missing.
        let adjacent = before.filter(|l| l.is_ink());
        if adjacent.is_some_and(|l| {
            l.style == Style::Math || l.small || !l.c.is_alphabetic() && !"–-—,;:.([/".contains(l.c)
        }) {
            return open + 1;
        }
        let mut context = self.before(open);
        let mut at = open + 1;
        let mut numbers = Vec::new();
        loop {
            let Some(letters) = self.formula_label(at) else {
                return open + 1;
            };
            at = letters.end;
            numbers.push(letters);
            if inks(text, at) == Some(')') {
                break;
            }
            match joint(text, at) {
                Some((_, next)) if numbers.len() < 8 => at = next,
                _ => return open + 1,
            }
        }
        // "(a, b)" and "(1, 2)" are pairs, or citations.
        let sure = |letters: &Range<usize>| self.string(letters.clone()).contains('.');
        if numbers.len() > 1 && !numbers.iter().all(sure) {
            let digits = |letters: &Range<usize>| self.digits(letters.clone());
            if numbers.iter().all(digits) {
                self.list(numbers, false);
                return at + 1;
            }
            return open + 1;
        }
        let several = numbers.len() > 1;
        let word = self.word(open);
        if context == Before::Start && self.has_verb_after(at + 1) {
            context = Before::Leads;
        }
        for letters in numbers {
            let label = self.string(letters.clone());
            let whole = if several { letters } else { open..at + 1 };
            let outside = self.outside_of_number(open, at + 1);
            self.found.push(Found {
                form: Form::Number(context, word),
                text: format!("({label})"),
                label,
                part: String::new(),
                letters: whole,
                outside,
            });
        }
        at + 1
    }

    fn digits(&self, letters: Range<usize>) -> bool {
        self.text[letters].iter().all(|l| l.c.is_ascii_digit())
    }

    /// "(2; 5; 7)"
    fn list(&mut self, numbers: Vec<Range<usize>>, raised: bool) {
        let bracket = self.brackets;
        self.brackets += 1;
        for letters in numbers {
            let label = self.string(letters.clone());
            self.found.push(Found {
                form: Form::Listed { bracket, raised },
                text: format!("[{label}]"),
                label,
                part: String::new(),
                letters,
                outside: Outside::No,
            });
        }
    }

    /// "Durrett²", "others.³,⁵–⁷": raised numbers after a word. Powers stand after a sign of a
    /// formula.
    fn raised(&mut self, start: usize) -> usize {
        let text = self.text;
        let end = start
            + text[start..]
                .iter()
                .take(40)
                .take_while(|l| l.small)
                .count();
        // A thin space may stand before it.
        let space = start > 0 && text[start - 1].c == ' ';
        let Some(last) = start.checked_sub(1 + usize::from(space)) else {
            return end;
        };
        let before = &text[last];
        let word = before.c.is_alphabetic() && last > 0 && text[last - 1].c.is_alphabetic();
        let after_word = before.is_ink()
            && before.style != Style::Math
            && !before.small
            && before.row == text[start].row
            && (word || ".,;:)”’".contains(before.c));
        let height = before.area.bottom - before.area.top;
        let is_raised = text[start].area.bottom < before.area.bottom - 0.15 * height;
        let mut numbers = Vec::new();
        let mut at = start;
        while at < end {
            let digits = text[at..end]
                .iter()
                .take_while(|l| l.c.is_ascii_digit())
                .count();
            if !(1..=3).contains(&digits) {
                return end;
            }
            numbers.push(at..at + digits);
            at += digits;
            let joints = |l: &&Letter| matches!(l.c, ',' | ';' | '-' | '–' | ' ');
            at += text[at..end].iter().take_while(joints).count();
        }
        if after_word && is_raised {
            self.list(numbers, true);
        }
        end
    }

    /// "(5) implies" begins a sentence, and "(5) the map" a part of a list.
    fn has_verb_after(&self, at: usize) -> bool {
        const VERBS: [&str; 34] = [
            "implies",
            "follows",
            "holds",
            "is",
            "gives",
            "shows",
            "yields",
            "and",
            "with",
            "to",
            "are",
            "has",
            "can",
            "becomes",
            "says",
            "means",
            "states",
            "reduces",
            "will",
            "may",
            "was",
            "now",
            "then",
            "we",
            "in",
            "into",
            "hold",
            "imply",
            "reads",
            "simplifies",
            "tells",
            "takes",
            "also",
            "together",
        ];
        let start = skip(self.text, at, true);
        let word = self.string(start..word_end(self.text, start));
        VERBS.contains(&word.as_str())
    }

    /// "(5) of [12]", "[12, (5)]"
    fn outside_of_number(&self, start: usize, end: usize) -> Outside {
        let after = skip(self.text, end, true);
        let stop = word_end(self.text, after);
        let word = self.string(after..stop);
        if matches!(word.as_str(), "of" | "in" | "from") {
            match self.belongs(skip(self.text, stop, true)) {
                Outside::No | Outside::Unknown => {}
                // "We derived (5) in [12]" may be about the formula of this paper.
                Outside::Cited(at) if word == "in" || self.cites_several(at) => {
                    return Outside::Perhaps(at);
                }
                outside => return outside,
            }
        }
        // "models of integers [13] (MOI)" says how something is called.
        if is_formula_name(&self.string(start + 1..end - 1)) {
            return Outside::No;
        }
        match self.outside_before(start) {
            // "in [12], (5) is shown"
            Outside::Perhaps(_) | Outside::Unknown => Outside::No,
            outside => outside,
        }
    }

    fn formula_label(&self, from: usize) -> Option<Range<usize>> {
        let text = self.text;
        if let Some(label) = label_at(text, from) {
            return Some(label);
        }
        // "(∗)", "(∗∗)", "(†)", "(E)", "(H1)", "(2.1)′"
        let signs = text[from.min(text.len())..].iter().take(4);
        let signs =
            signs.take_while(|l| matches!(l.c, '*' | '∗' | '†' | '‡' | '♯' | '⋆' | '★' | '#'));
        let count = signs.count();
        if count > 0 {
            return Some(from..from + count);
        }
        // "(SDE)", the name of a formula.
        let rest = text.get(from..)?.iter().take(9);
        let end = from + rest.take_while(|l| l.c != ')' && !l.small).count();
        let ends = inks(text, end) == Some(')');
        (ends && is_formula_name(&self.string(from..end))).then_some(from..end)
    }

    /// What the word right before a number in brackets names.
    fn word(&self, open: usize) -> Word {
        const FORMULAS: [&str; 26] = [
            "system",
            "systems",
            "equality",
            "estimate",
            "estimates",
            "bound",
            "bounds",
            "form",
            "equations",
            "inequalities",
            "formulas",
            "sum",
            "integral",
            "series",
            "conditions",
            "condition",
            "type",
            "solution",
            "solutions",
            "satisfy",
            "satisfies",
            "satisfying",
            "solve",
            "solves",
            "solving",
            "write",
        ];
        // What a paper has, and a formula has not: "the proof of (3)".
        const PAPERS: [&str; 20] = [
            "that",
            "those",
            "result",
            "results",
            "proof",
            "proofs",
            "algorithm",
            "algorithms",
            "theorem",
            "theorems",
            "method",
            "methods",
            "paper",
            "work",
            "book",
            "ideas",
            "idea",
            "arguments",
            "notation",
            "language",
        ];
        let Some((small, start)) = self.word_before(open) else {
            return Word::Other;
        };
        // "The systems (1) and (2)"
        if matches!(small.as_str(), "and" | "or")
            && let Some(last) = self
                .found
                .last()
                .filter(|last| start - last.letters.end < 6)
            && let Form::Number(_, word) = last.form
        {
            return word;
        }
        if small == "of"
            && let Some((before, _)) = self.word_before(start)
            && !PAPERS.contains(&before.as_str())
        {
            return Word::Formula;
        }
        let word = self.string(start..word_end(self.text, start));
        let class = name(&word).class;
        if class == Class::Equation || FORMULAS.contains(&small.as_str()) {
            return Word::Formula;
        }
        // "By (3)" begins a sentence.
        let begins = self.word_before(start).is_none();
        let person = word.starts_with(char::is_uppercase)
            && class == Class::Other
            && word.chars().count() > 2
            && !is_common(&word)
            && !begins;
        if person { Word::Person } else { Word::Other }
    }

    /// The word before a number in brackets.
    fn before(&self, open: usize) -> Before {
        let text = self.text;
        let mut at = open;
        while at > 0 && text[at - 1].c == ' ' {
            at -= 1;
        }
        let Some(last) = at.checked_sub(1) else {
            return Before::Start;
        };
        let starts_row = text[last].row != text[open].row || text[last].page != text[open].page;
        match text[last].c {
            '\n' => return Before::Start,
            '.' | ';' | ':' => {
                let eq = self.string(last.saturating_sub(3)..last).to_lowercase();
                if eq.ends_with("eq")
                    || eq.ends_with("eqn")
                    || eq.ends_with("eqs")
                    || eq.ends_with("cf")
                {
                    return Before::Leads;
                }
                return Before::Start;
            }
            // "(2.1), (2.2)", "(2.1)–(2.3)"
            ')' | ',' | '–' | '-' | '—' | '&' => {
                let is_number = |found: &Found| {
                    matches!(found.form, Form::Number(Before::Leads, _))
                        && open - found.letters.end < 8
                };
                return match self.found.last() {
                    Some(found) if is_number(found) => Before::Leads,
                    _ if starts_row => Before::Start,
                    _ => Before::Other,
                };
            }
            _ => {}
        }
        let mut start = at;
        while start > 0 && text[start - 1].c.is_alphabetic() && text[start - 1].style != Style::Math
        {
            start -= 1;
        }
        if start == at {
            return Before::Other;
        }
        let word = self.string(start..at).to_lowercase();
        match name(&word).class {
            Class::Equation => return Before::Leads,
            Class::Part => return Before::Part,
            _ => {}
        }
        if [
            "condition",
            "conditions",
            "property",
            "properties",
            "parts",
            "items",
            "assumption",
            "assumptions",
        ]
        .contains(&word.as_str())
        {
            return Before::Part;
        }
        // "and (2)" goes on with what was before.
        if matches!(word.as_str(), "and" | "or" | "to" | "et" | "und" | "ou") {
            let near = self
                .found
                .last()
                .filter(|found| open - found.letters.end < 14);
            return match near.map(|found| &found.form) {
                Some(Form::Number(before, _)) => *before,
                Some(_) => Before::Leads,
                None => Before::Other,
            };
        }
        let leads = [
            "by",
            "in",
            "from",
            "see",
            "of",
            "with",
            "using",
            "use",
            "that",
            "satisfies",
            "satisfy",
            "satisfying",
            "into",
            "to",
            "apply",
            "applying",
            "combining",
            "estimate",
            "estimates",
            "bound",
            "bounds",
            "system",
            "sum",
            "problem",
            "both",
            "thus",
            "hence",
            "therefore",
            "then",
            "since",
            "because",
            "if",
            "when",
            "where",
            "as",
            "implies",
            "gives",
            "yields",
            "equality",
            "equalities",
            "equations",
            "inequalities",
            "formulas",
            "via",
            "under",
            "prove",
            "proves",
            "proving",
            "proof",
            "shows",
            "show",
            "integral",
            "series",
            "above",
            "below",
            "eqs",
            "eqns",
            "dans",
            "par",
            "de",
            "for",
            "on",
            "than",
            "are",
            "is",
            "so",
            "consider",
            "obtain",
            "get",
            "have",
            "side",
            "hold",
            "holds",
            "solution",
            "solutions",
            "solve",
            "solves",
            "solving",
            "establish",
            "verify",
            "verifies",
            "definition",
            "between",
            "through",
            "against",
            "after",
            "before",
            "recall",
            "let",
            "call",
            "note",
            "also",
            "thanks",
            "but",
            "while",
            "now",
            "analogue",
            "version",
            "the",
            "recurrence",
            "representation",
            "expansion",
            "substituting",
            "inserting",
            "replacing",
            "comparing",
            "like",
            "about",
            "without",
            "follows",
        ];
        if leads.contains(&word.as_str()) {
            Before::Leads
        } else {
            Before::Other
        }
    }

    /// "By 3.2 and 3.4", as authors write who number everything alike. Gives where to go on.
    /// Whether these are results or measures is asked once the whole paper is known.
    fn bare(&mut self, start: usize) -> Option<usize> {
        let text = self.text;
        let dotted = |label: &Range<usize>| {
            let own = &text[label.clone()];
            own.iter().any(|l| l.c == '.') && !own[0].taken
        };
        let mut label = label_at(text, start).filter(dotted)?;
        if !self.leads_to_number(start) {
            return None;
        }
        let first = self.found.len();
        let depth = |label: &Range<usize>| self.string(label.clone()).matches('.').count();
        let pattern = depth(&label);
        let mut labels = Vec::new();
        let done = loop {
            let part = part_at(text, label.end);
            let end = part.as_ref().map_or(label.end, |part| part.end);
            if self.is_measured(end) {
                return None;
            }
            labels.push((label, part));
            let next = joint(text, end).and_then(|(_, next)| label_at(text, next));
            match next.filter(|next| dotted(next) && depth(next) == pattern) {
                Some(next) if labels.len() < 8 => label = next,
                _ => break end,
            }
        };
        for (label, part) in labels {
            let part_text = part.clone().map(|part| self.string(part));
            let part_text = part_text.unwrap_or_default();
            let shown = self.string(label.clone());
            self.found.push(Found {
                form: Form::Bare,
                text: format!("{shown}{}", part_text.trim_start()),
                label: shown,
                part: part_text.trim_start_matches(['.', ' ']).into(),
                letters: label.start..part.map_or(label.end, |part| part.end),
                outside: Outside::No,
            });
        }
        let outside = self.outside(start, done);
        for found in &mut self.found[first..] {
            found.outside = outside;
        }
        Some(done)
    }

    /// Whether the words before a number say that it is that of a result: "by", "proof of".
    fn leads_to_number(&self, start: usize) -> bool {
        const WORDS: [&str; 23] = [
            "by",
            "from",
            "see",
            "cf",
            "in",
            "apply",
            "applying",
            "applies",
            "use",
            "uses",
            "using",
            "prove",
            "proves",
            "proving",
            "combining",
            "recall",
            "nach",
            "aus",
            "par",
            "dans",
            "voir",
            "via",
            "combine",
        ];
        const OF: [&str; 14] = [
            "proof",
            "proofs",
            "consequence",
            "consequences",
            "statement",
            "hypotheses",
            "hypothesis",
            "conclusion",
            "assumptions",
            "conditions",
            "notation",
            "corollary",
            "generalization",
            "analogue",
        ];
        let Some((word, at)) = self.word_before(start) else {
            return false;
        };
        match word.as_str() {
            "of" => self
                .word_before(at)
                .is_some_and(|(word, _)| OF.contains(&word.as_str())),
            word => WORDS.contains(&word),
        }
    }

    /// The word before a letter, in small letters, and where it starts.
    fn word_before(&self, start: usize) -> Option<(String, usize)> {
        let text = self.text;
        let mut at = start;
        while at > 0 && start - at < 3 && text[at - 1].c == ' ' {
            at -= 1;
        }
        let point = at > 0 && at < start && text[at - 1].c == '.';
        at -= usize::from(point);
        let end = at;
        while at > 0 && end - at < 20 && text[at - 1].c.is_alphabetic() {
            if text[at - 1].style == Style::Math {
                return None;
            }
            at -= 1;
        }
        let word = self.string(at..end).to_lowercase();
        // "It ends. 3.2 begins" is no reference, "cf. 3.2" is one.
        let short = matches!(word.as_str(), "cf" | "see" | "vgl");
        (at < end && end < start && (!point || short)).then_some((word, at))
    }

    /// Whether a number is one that was measured or counted: "3.2 cm", "3.2%", "3.2 < x".
    fn is_measured(&self, end: usize) -> bool {
        const UNITS: [&str; 34] = [
            "percent", "per", "times", "million", "millions", "billion", "thousand", "cm", "mm",
            "m", "km", "g", "kg", "s", "ms", "sec", "seconds", "minutes", "min", "hours", "days",
            "years", "bits", "bytes", "kb", "mb", "gb", "ghz", "mhz", "hz", "ev", "gev", "degrees",
            "units",
        ];
        let at = skip(self.text, end, true);
        let word = self.string(at..word_end(self.text, at)).to_lowercase();
        let sign = self.text.get(at).is_some_and(|l| {
            l.style == Style::Math || "%°×·=<>≤≥+±−∼≈/^".contains(l.c) || l.c.is_ascii_digit()
        });
        sign || UNITS.contains(&word.as_str())
    }

    /// "Durrett (2019)", "\[Durrett, 2019\]", "Chen and Stein (1995a, 1997)"
    fn year(&mut self, at: usize) -> usize {
        let text = self.text;
        let digits = text[at..]
            .iter()
            .take(12)
            .take_while(|l| l.c.is_ascii_digit())
            .count();
        let before = at.checked_sub(1).map(|i| text[i].c);
        if digits != 4 || before.is_some_and(|c| c.is_alphanumeric() || c == '.' || c == '/') {
            return at + digits.max(1);
        }
        let mut end = at + 4;
        let year = self.string(at..end);
        if !is_year(&year) {
            return end;
        }
        let after = |i: usize| inks(text, i).unwrap_or(' ');
        if after(end).is_ascii_lowercase() && !after(end + 1).is_alphanumeric() {
            end += 1;
        }
        if after(end).is_alphanumeric() {
            return end;
        }
        let label = self.string(at..end);
        // "(1995, 1997)": the names are those of the year before.
        if let Some(last) = self.found.last()
            && let Form::Year { names, others } = &last.form
            && at - last.letters.end < 4
        {
            let found = Found {
                form: Form::Year {
                    names: names.clone(),
                    others: *others,
                },
                text: format!("{} {label}", names.join(" ")),
                label,
                part: String::new(),
                letters: at..end,
                outside: Outside::No,
            };
            self.found.push(found);
            return end;
        }
        let Some((names, others, start)) = self.names_before(at) else {
            return end;
        };
        self.found.push(Found {
            text: format!("{} {label}", names.join(" ")),
            form: Form::Year { names, others },
            label,
            part: String::new(),
            letters: start..end,
            outside: Outside::No,
        });
        end
    }

    /// The names of people before a year, whether there are others ("et al."), and where they
    /// begin.
    fn names_before(&self, year: usize) -> Option<(Vec<String>, bool, usize)> {
        let text = self.text;
        let mut at = year;
        // The bracket, or a comma.
        while at > 0 && matches!(text[at - 1].c, ' ' | '(' | '[' | ',') && year - at < 4 {
            at -= 1;
        }
        let mut names: Vec<String> = Vec::new();
        let mut others = false;
        let mut start = at;
        // The last name that was read, and whether something joins it to the one before.
        let mut joined = true;
        while at > 0 && names.len() < 16 && year - at < 240 {
            let c = text[at - 1].c;
            if c == ' ' {
                at -= 1;
                continue;
            }
            if c == ',' || c == '&' {
                joined = true;
                at -= 1;
                continue;
            }
            if c == '.' || c.is_alphabetic() || matches!(c, '-' | '\'' | '’') {
                let mut from = at;
                while from > 0
                    && (text[from - 1].c.is_alphabetic()
                        || matches!(text[from - 1].c, '-' | '\'' | '’')
                        || from == at && text[from - 1].c == '.')
                    && text[from - 1].style != Style::Math
                {
                    from -= 1;
                }
                if from == at {
                    break;
                }
                let word = self.string(from..at);
                let bare = word.trim_end_matches(['.', '\'', '’']);
                let bare = bare
                    .strip_suffix("’s")
                    .or_else(|| bare.strip_suffix("'s"))
                    .unwrap_or(bare);
                if word == "al." || word == "al" {
                    others = true;
                } else if matches!(word.as_str(), "et" | "and" | "und" | "y") {
                    joined = true;
                } else if matches!(
                    word.as_str(),
                    "van"
                        | "der"
                        | "den"
                        | "de"
                        | "von"
                        | "la"
                        | "le"
                        | "di"
                        | "del"
                        | "dos"
                        | "ter"
                        | "du"
                ) {
                    // Part of the name that follows it.
                    if names.is_empty() {
                        break;
                    }
                    start = from;
                } else if bare.starts_with(char::is_uppercase) && bare.chars().count() > 1 {
                    if !joined && !names.is_empty() {
                        // "By Durrett (2019)", "Van Durrett"
                        let known = matches!(bare, "Van" | "Der" | "De" | "Von" | "La" | "Le");
                        if !known {
                            break;
                        }
                    } else {
                        if name(bare).class != Class::Other || is_common(bare) {
                            break;
                        }
                        names.push(bare.to_owned());
                        joined = false;
                    }
                    start = from;
                } else if bare.chars().count() == 1 && bare.starts_with(char::is_uppercase) {
                    // An initial.
                    if names.is_empty() {
                        break;
                    }
                    start = from;
                } else {
                    break;
                }
                at = from;
                continue;
            }
            break;
        }
        names.reverse();
        (!names.is_empty()).then_some((names, others, start))
    }

    /// "Theorem 5 and Lemma 6 of [12]", "Theorem 5 in Section 2 of [12]": what the last one
    /// belongs to holds for those before it.
    fn join_groups(&mut self) {
        let named =
            |found: &Found| matches!(found.form, Form::Named(..) | Form::Number(..) | Form::Bare);
        // "[12], Chapter V, Section 2" is all in that paper.
        for index in 1..self.found.len() {
            let (before, rest) = self.found.split_at_mut(index);
            let (Some(one), next) = (before.last(), &mut rest[0]) else {
                continue;
            };
            let near = (one.letters.end..one.letters.end + 8).contains(&next.letters.start);
            if !near || !named(one) || !named(next) || next.outside != Outside::No {
                continue;
            }
            // Only if the citation is before them.
            let cited_before = match one.outside {
                Outside::Cited(at) | Outside::Perhaps(at) => at < one.letters.start,
                _ => false,
            };
            let between = string(&self.text[one.letters.end..next.letters.start]);
            let cited = match one.outside {
                Outside::Cited(at) | Outside::Perhaps(at) if cited_before => at,
                _ => continue,
            };
            match between.trim() {
                "," | "" => next.outside = one.outside,
                // "[12], Theorem 5 and Lemma 6"
                "and" | ", and" | "or" => next.outside = Outside::Perhaps(cited),
                _ => {}
            }
        }
        // The one after this has its paper from the one after it.
        let mut joined = false;
        for index in (1..self.found.len()).rev() {
            let (before, rest) = self.found.split_at_mut(index);
            let (Some(one), next) = (before.last_mut(), &rest[0]) else {
                continue;
            };
            let is_joined = std::mem::take(&mut joined);
            if !named(one) || !named(next) || one.outside != Outside::No {
                continue;
            }
            if next.letters.start < one.letters.end || next.letters.start - one.letters.end > 12 {
                continue;
            }
            let between = string(&self.text[one.letters.end..next.letters.start]);
            let between = between.trim();
            one.outside = match (between, next.outside) {
                ("of" | "in" | "from", Outside::Cited(at)) => Outside::Cited(at),
                ("of" | "in" | "from" | "," | "and" | ", and" | "or", Outside::Unknown) => {
                    Outside::Unknown
                }
                ("," | "and" | ", and" | "or" | "&", Outside::Cited(at)) => Outside::Perhaps(at),
                // "Theorem 5, Lemma 6 and Lemma 7 of [12]"
                (",", Outside::Perhaps(at)) if is_joined => Outside::Perhaps(at),
                (_, _) => Outside::No,
            };
            joined = one.outside != Outside::No;
        }
    }
}

/// Words that begin sentences and stand before a year: "In 1995", "May 1997".
fn is_common(word: &str) -> bool {
    const WORDS: [&str; 34] = [
        "In",
        "Since",
        "The",
        "By",
        "Until",
        "From",
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
        "Spring",
        "Summer",
        "Autumn",
        "Fall",
        "Winter",
        "Press",
        "Mathematics",
        "Subject",
        "Classification",
        "Date",
        "Preprint",
        "University",
        "Math",
        "On",
        "Of",
        "Before",
    ];
    WORDS.contains(&word)
}

pub fn is_year(text: &str) -> bool {
    text.len() == 4
        && text.bytes().all(|b| b.is_ascii_digit())
        && ["18", "19", "20"]
            .iter()
            .any(|century| text.starts_with(century))
}

/// The words around a reference, from where the sentence begins to where it ends.
/// Also where in these it is, in bytes.
fn sentence(text: &[Letter], letters: &Range<usize>) -> (String, Range<usize>) {
    let ends = |at: usize| {
        text[at].c == '\n'
            || text[at].c == '.'
                && text.get(at + 1).is_some_and(|l| l.c == ' ')
                && text.get(at + 2).is_none_or(|l| l.c.is_uppercase())
                // "J. Smith", "Thm. A"
                && at > 1
                && text[at - 1].c.is_alphanumeric()
                && text[at - 2].c.is_alphanumeric()
    };
    let from = letters.start.saturating_sub(AROUND);
    let start = (from..letters.start).rev().find(|at| ends(*at));
    let to = (letters.end + AROUND).min(text.len());
    let end = (letters.end..to).find(|at| ends(*at));
    // Whole words where it was cut.
    let start = start.map_or_else(
        || {
            let cut = from > 0;
            let word = text[from..letters.start].iter().position(|l| l.c == ' ');
            if cut { from + word.unwrap_or(0) } else { from }
        },
        |at| at + 1,
    );
    let end = end.map_or_else(
        || {
            let word = text[letters.end..to].iter().rposition(|l| l.c == ' ');
            if to < text.len() {
                letters.end + word.unwrap_or(0)
            } else {
                to
            }
        },
        |at| at + 1,
    );
    let mut words = String::new();
    let mut at = 0..0;
    for (index, letter) in text.iter().enumerate().take(end).skip(start) {
        let c = letter.c;
        if index == letters.end {
            at.end = words.trim_end().len();
        }
        if !c.is_whitespace() {
            if index >= letters.start && at.start == 0 && at.end == 0 {
                at.start = words.len();
                at.end = usize::MAX;
            }
            words.push(c);
        } else if !words.is_empty() && !words.ends_with(' ') {
            words.push(' ');
        }
    }
    words.truncate(words.trim_end().len());
    at.end = at.end.min(words.len());
    (words, at)
}

/// Takes what was found out of the text. `accept` says which letters are new, as part of the
/// text may have been looked at before. `known` is the number of candidates before these.
pub fn candidates(
    text: &[Letter],
    found: Vec<Found>,
    known: usize,
    accept: impl Fn(&Range<usize>) -> bool,
) -> Vec<Candidate> {
    let accepted: Vec<bool> = found.iter().map(|found| accept(&found.letters)).collect();
    // Where each will be in the list of candidates.
    let mut numbers = Vec::with_capacity(found.len());
    let mut next = known;
    for accepted in &accepted {
        numbers.push(accepted.then_some(next));
        next += usize::from(*accepted);
    }
    // The citation in the bracket, or with the year, that starts at this letter.
    let cited = |at: usize| {
        let from = found.partition_point(|found| found.letters.end <= at);
        let near = found[from..].iter().take(4);
        let first = near
            .enumerate()
            .find(|(_, found)| matches!(found.form, Form::Cited { .. } | Form::Year { .. }));
        first.and_then(|(index, _)| numbers[from + index])
    };
    let outside: Vec<Option<(Option<usize>, bool)>> = found
        .iter()
        .map(|found| match found.outside {
            Outside::No => None,
            Outside::Perhaps(at) => Some((cited(at), false)),
            Outside::Cited(at) => Some((cited(at), true)),
            Outside::Unknown => Some((None, true)),
        })
        .collect();
    let all = found.into_iter().zip(outside).zip(accepted);
    all.filter(|(_, accepted)| *accepted)
        .map(|((found, outside), _)| {
            let (sentence, at) = sentence(text, &found.letters);
            Candidate {
                places: places(&text[found.letters.clone()]),
                sentence,
                at,
                form: found.form,
                text: found.text,
                label: found.label,
                part: found.part,
                outside,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
