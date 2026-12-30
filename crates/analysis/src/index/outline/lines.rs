//! The lines of a page that may be headings, with their titles and how they are set. What they are
//! is decided once the whole paper has been read (`super`).

use frakreader_model::Place;

use super::super::flow::{Role, Rows};
use super::super::names::{Class, is_numeral, name, plain};
use super::super::things::Contents;
use crate::glyphs::ligature;
use crate::passage::headings;
use crate::passage::rows::{Column, Layout, OPERATORS, Row, Style};
use crate::text::TextLayer;

/// A title has no more lines than this.
const MOST_LINES: usize = 5;
/// Nor more letters. Longer ones are statements.
const LONGEST: usize = 300;

/// How a heading is set. Headings of one level look the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    pub style: Style,
    /// Written in capitals, in whatever style.
    pub capitals: bool,
    /// How much larger than the text, in halves of a point. 0 in a scan, whose sizes say little.
    pub size: i16,
    pub centred: bool,
    /// The text goes on in the same line.
    pub runs_in: bool,
}

/// What the words of a title say, for those that all papers use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    /// "References", "Acknowledgements", "Appendix": in the outline also without a number.
    Usual,
    Introduction,
    /// The abstract and the table of contents.
    LeftOut,
}

/// A line that may be a heading.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub place: Place,
    /// Its number, as "3.1" or "A". Empty if it has none.
    pub label: String,
    /// What stands before the title, as it is printed: "3.1", "Appendix A", "§3".
    pub before: String,
    /// Empty for a paragraph that has only a number.
    pub title: String,
    pub look: Look,
    /// It is called a part or a chapter.
    pub is_part: bool,
    /// It is called an appendix.
    pub is_appendix: bool,
    pub known: Option<Known>,
    /// The space above it, beyond that between lines, in sizes of the text. 2 at the top of a
    /// page.
    pub space: f32,
    /// The table of contents has this number with this title.
    pub listed: bool,
    /// "2.1 Theorem", or "2.1 Notation. Let", which may be either.
    pub is_result: bool,
    /// What follows in the line is in italics, as after the name of a theorem.
    pub is_statement: bool,
    /// Where it comes among all lines of the paper that may be headings.
    pub at: usize,
    /// It is not set like a heading. It is one only if its number is missing among the others, and
    /// how much else speaks for it, from about -2.8 to 0.
    pub faint: Option<f32>,
}

/// Words for a heading, before its number.
const PARTS: [&str; 8] = [
    "part", "chapter", "partie", "chapitre", "teil", "kapitel", "parte", "capitolo",
];
const APPENDICES: [&str; 7] = [
    "appendix",
    "appendice",
    "annexe",
    "anhang",
    "supplement",
    "apendice",
    "annex",
];
const SECTIONS: [&str; 4] = ["section", "abschnitt", "sect", "paragraphe"];

const USUAL: [&str; 34] = [
    "references",
    "reference",
    "bibliography",
    "bibliographie",
    "literature",
    "literature cited",
    "literatur",
    "literaturverzeichnis",
    "referencias",
    "bibliografia",
    "works cited",
    "references cited",
    "selected references",
    "references and notes",
    "acknowledgement",
    "acknowledgements",
    "acknowledgment",
    "acknowledgments",
    "aknowledgements",
    "aknowledgments",
    "remerciement",
    "remerciements",
    "danksagung",
    "danksagungen",
    "agradecimientos",
    "ringraziamenti",
    "appendix",
    "appendices",
    "appendice",
    "annexe",
    "anhang",
    "supplementary material",
    "note added in proof",
    "notes",
];
const INTRODUCTION: [&str; 5] = [
    "introduction",
    "einleitung",
    "einfuhrung",
    "introduccion",
    "introduzione",
];
const LEFT_OUT: [&str; 14] = [
    "abstract",
    "summary",
    "resume",
    "zusammenfassung",
    "contents",
    "table of contents",
    "table des matieres",
    "sommaire",
    "inhalt",
    "inhaltsverzeichnis",
    "indice",
    "resumen",
    "sommario",
    "keywords",
];
/// Beginnings of paragraphs that are set like headings, but name a part of an argument.
const STEPS: [&str; 26] = [
    "step",
    "case",
    "claim",
    "proof",
    "sketch",
    "idea",
    "fact",
    "subcase",
    "keywords",
    "key",
    "msc",
    "ams",
    "mathematics",
    "date",
    "email",
    "e-mail",
    "address",
    "preuve",
    "beweis",
    "demonstration",
    "etape",
    "cas",
    "fall",
    "schritt",
    "note",
    "received",
];

pub fn known(title: &str) -> Option<Known> {
    let title = plain(title);
    let title = title.trim_matches(|c: char| !c.is_alphanumeric());
    // "R e f e r e n c e s"
    // "Appendix. Proofs", without a letter.
    let end = title
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(title.len());
    if APPENDICES.contains(&&title[..end]) && title[end..].starts_with(['.', ':']) {
        return Some(Known::Usual);
    }
    let single = title.split(' ').all(|word| word.chars().count() == 1);
    let joined: String = title.chars().filter(|c| *c != ' ').collect();
    let title = if single { joined.as_str() } else { title };
    if USUAL.contains(&title) {
        Some(Known::Usual)
    } else if INTRODUCTION.contains(&title) {
        Some(Known::Introduction)
    } else if LEFT_OUT.contains(&title) {
        Some(Known::LeftOut)
    } else {
        None
    }
}

/// The number at the beginning of a line.
struct Number {
    label: String,
    /// How many signs of the line are before the title.
    signs: usize,
    is_part: bool,
    is_appendix: bool,
}

/// Whether this is a number of a section: "3", "3.1", "A", "A.2", "IV", "3.B", "S1.2".
fn is_number(label: &str) -> bool {
    let digits =
        |part: &str| (1..=3).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    let letter = |part: &str| part.len() == 1 && part.bytes().all(|b| b.is_ascii_uppercase());
    let roman =
        |part: &str| part.len() < 7 && is_numeral(part) && part.starts_with(char::is_uppercase);
    // "SM1" in a supplement, "A1" in an appendix.
    let mixed = |part: &str| {
        let number = part.trim_start_matches(|c: char| c.is_ascii_uppercase());
        (1..3).contains(&(part.len() - number.len())) && digits(number)
    };
    let mut parts = label.split('.');
    let first = parts.next().unwrap_or_default();
    let count = label.split('.').count();
    count < 6
        && (digits(first) || letter(first) || roman(first) || mixed(first))
        && parts.all(|part| digits(part) || letter(part) || roman(part))
}

fn number(row: &Row) -> Option<Number> {
    let signs: Vec<char> = row.text.iter().map(|(c, _)| *c).collect();
    let mut at = signs.iter().take_while(|c| "§ ".contains(**c)).count();
    let word = |from: usize| {
        let end = signs[from..].iter().position(|c| *c == ' ');
        end.map_or(signs.len(), |end| from + end)
    };
    let text = |from: usize, to: usize| signs[from..to].iter().collect::<String>();
    let (mut is_part, mut is_appendix) = (false, false);
    let end = word(at);
    let is_word = signs[at..end]
        .iter()
        .all(|c| c.is_alphabetic() || ".:".contains(*c));
    if end > at + 3
        && is_word
        && signs[at].is_uppercase()
        && signs[at..end - 1].iter().all(|c| c.is_alphabetic())
    {
        let name = plain(&text(at, end));
        is_part = PARTS.contains(&name.as_str());
        is_appendix = APPENDICES.contains(&name.as_str());
        if is_part || is_appendix || SECTIONS.contains(&name.trim_end_matches('.')) {
            at = (end + 1).min(signs.len());
        } else if !is_numeral(text(at, end).trim_end_matches('.')) {
            return None;
        }
    }
    let end = word(at);
    let written = text(at, end);
    let label = written.trim_end_matches(['.', ':', ')', ',', '-', '–', '—']);
    // "3.1.Kites", without a space.
    let glued = label
        .char_indices()
        .find(|(_, c)| c.is_alphabetic())
        .filter(|(at, _)| {
            *at > 1 && label[..*at].ends_with('.') && label[*at..].chars().count() > 1
        })
        .map(|(at, _)| label[..at].trim_end_matches('.').to_owned());
    let (label, end) = match glued {
        Some(label) if !is_number(written.trim_end_matches('.')) => {
            let length = label.chars().count();
            (label, at + length)
        }
        _ => (label.to_owned(), end),
    };
    let styles = &row.text[at..end.min(row.text.len())];
    let is_maths = styles.iter().any(|(_, style)| *style == Style::Math);
    let marked = written.ends_with([')', '.']);
    let strong = styles.iter().all(|(_, style)| is_strong(*style));
    let small = label.starts_with(|c: char| c.is_ascii_lowercase());
    // "a) Red kites" and "a.1) Silk", if they are strong.
    let is_small = small && strong && marked && {
        let rest = label[1..].strip_prefix('.');
        label.len() == 1 || rest.is_some_and(|rest| rest.len() < 3 && is_number(rest))
    };
    if !is_number(&label) && !is_small || is_maths {
        return None;
    }
    // "A2" in a formula or a table.
    let single = !label.contains('.')
        && label.len() > 1
        && label.starts_with(|c: char| c.is_ascii_uppercase());
    let mixed = single && label.contains(|c: char| c.is_ascii_digit());
    if mixed && !strong {
        return None;
    }
    let marked = is_part || is_appendix || written.len() > label.len() || at > 0;
    // "A new result" and "I am" have no number. "A Colours" may have one.
    let word_too = label == "A" || label == "I";
    let next = signs[end..].iter().find(|c| c.is_alphanumeric());
    if word_too && !marked && next.is_none_or(|c| !c.is_uppercase()) {
        return None;
    }
    let after = signs[end..].iter().take_while(|c| " .:-–—)".contains(**c));
    let signs_before = end + after.clone().count();
    // "P = 1", "1 − x"
    let begins = signs
        .get(signs_before)
        .is_none_or(|c| !"=+−<>≤≥∈⊂→,;/|".contains(*c));
    // An address: "53111 Bonn".
    let next: String = signs[signs_before..]
        .iter()
        .take_while(|c| **c != ' ')
        .collect();
    let begins = begins && !(next.len() > 1 && next.bytes().all(|b| b.is_ascii_digit()));
    if !begins || signs[end..signs_before].contains(&'−') {
        return None;
    }
    Some(Number {
        label,
        signs: signs_before,
        is_part,
        is_appendix,
    })
}

fn is_strong(style: Style) -> bool {
    matches!(style, Style::Bold | Style::Caps)
}

/// Whether a title is strong, whatever its first word is: that may be a formula.
fn begins_strong(text: &[(char, Style)], label: Style) -> bool {
    let words = text.split(|(c, _)| *c == ' ').take(5);
    let strong = words.filter(|word| {
        let letters = word.iter().filter(|(c, _)| c.is_alphabetic());
        letters.clone().count() > 1 && letters.clone().all(|(_, style)| is_strong(*style))
    });
    is_strong(label) || strong.count() > 1
}

/// The style that most letters of a word have: "Γ-kites" is as bold as the kites, although the first
/// letter comes from another font. Of two that are as common the later one counts.
fn style_of(word: &[(char, Style)]) -> Option<Style> {
    let count = |style: Style| word.iter().filter(|(_, own)| is_same(style, *own)).count();
    word.iter()
        .map(|(_, style)| *style)
        .max_by_key(|style| count(*style))
}

fn is_same(own: Style, other: Style) -> bool {
    own == other || is_strong(own) && is_strong(other)
}

/// "Kites are red. We" has a sentence, and "St. Petersburg" has none.
fn has_sentence(title: &str) -> bool {
    let mut parts = title.split(". ").peekable();
    while let Some(part) = parts.next() {
        let word = part.rsplit(' ').next().unwrap_or_default();
        let long = word.chars().count() > 2 && word.chars().all(char::is_lowercase);
        if long
            && parts
                .peek()
                .is_some_and(|next| next.starts_with(char::is_uppercase))
        {
            return true;
        }
    }
    false
}

/// The share of its signs that belong to words of two letters or more.
fn wordy(title: &str) -> f32 {
    let ink = title.chars().filter(|c| *c != ' ').count();
    let words = title.split(|c: char| !c.is_alphabetic());
    let words = words
        .map(|word| word.chars().count())
        .filter(|length| *length > 1);
    words.sum::<usize>() as f32 / ink.max(1) as f32
}

/// The title at the beginning of some signs.
struct Title {
    /// How many signs it has.
    signs: usize,
    style: Style,
    capitals: bool,
    /// Something else follows in the same line.
    runs_in: bool,
}

/// Whether most letters are capitals, and there are enough to say so.
fn in_capitals(text: &[(char, Style)], least: usize) -> bool {
    let letters = || {
        let letters = text.iter().filter(|(_, style)| *style != Style::Math);
        letters.filter(|(c, _)| c.is_alphabetic())
    };
    let all = letters().count();
    // The letters of a formula are no words.
    let long = |word: &[(char, Style)]| word.iter().filter(|(c, _)| c.is_alphabetic()).count() > 2;
    let has_words = text.split(|(c, _)| !c.is_alphabetic()).any(long);
    has_words && all >= least && letters().filter(|(c, _)| c.is_uppercase()).count() * 10 > all * 9
}

/// Words that something has to follow.
const OPEN: [&str; 16] = [
    "in", "of", "on", "for", "the", "a", "an", "and", "to", "with", "by", "over", "from", "at",
    "des", "von",
];

/// A title that is a formula: "O(p, q) × Sp(2n, R). This case". It ends with its first full stop, and
/// has no words.
fn formula(text: &[(char, Style)]) -> Option<Title> {
    let stop = (1..text.len().min(80))
        .find(|at| text[*at].0 == '.' && text.get(at + 1).is_none_or(|(c, _)| *c == ' '))?;
    let own = &text[..stop];
    let maths = own.iter().any(|(_, style)| *style == Style::Math);
    let mut words = own.split(|(c, style)| !c.is_alphabetic() || *style == Style::Math);
    let word = words.any(|word| {
        let word: String = word.iter().map(|(c, _)| *c).collect();
        word.chars().filter(|c| c.is_lowercase()).count() > 1 && !OPERATORS.contains(&word.as_str())
    });
    (maths && !word).then_some(Title {
        signs: stop,
        style: Style::Bold,
        capitals: false,
        runs_in: stop + 1 < text.len(),
    })
}

/// Finds where a title ends: at the first word in another style. Of the signs between, which may
/// belong to a formula at its end, those up to the first full stop are part of it.
fn title(text: &[(char, Style)], usual: Option<(Style, bool)>, strong: bool) -> Option<Title> {
    let letters = |word: &[(char, Style)]| -> Vec<(char, Style)> {
        let own = word.iter().filter(|(_, style)| *style != Style::Math);
        own.filter(|(c, _)| c.is_alphabetic()).copied().collect()
    };
    let mut words: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from = 0;
    for (at, (c, _)) in text.iter().enumerate() {
        if *c == ' ' {
            words.push(from..at);
            from = at + 1;
        }
    }
    words.push(from..text.len());
    // The style of the first real word: "p-adic" may begin with a formula.
    // "PU(2) monopoles" is in the style of its second word.
    let first = words.iter().find(|word| {
        let own = letters(&text[(*word).clone()]);
        own.len() > 1
            && (own.len() > 3 || usual.is_some() || own.iter().any(|(c, _)| c.is_lowercase()))
    });
    let first = first.or_else(|| {
        words
            .iter()
            .find(|word| letters(&text[(*word).clone()]).len() > 1)
    });
    let first = first.or_else(|| {
        words
            .iter()
            .find(|word| !letters(&text[(*word).clone()]).is_empty())
    });
    let Some(first) = first else {
        return strong.then(|| formula(text)).flatten();
    };
    let own = letters(&text[first.clone()]);
    let mut style = style_of(&own)?;
    // "3.1 SO(3) connections", of which the first word is a formula in the font of the text.
    if strong && !is_strong(style) {
        let mut near = words
            .iter()
            .take(5)
            .map(|word| letters(&text[word.clone()]));
        match near.find(|own| own.len() > 1 && own.iter().all(|(_, style)| is_strong(*style))) {
            Some(own) => style = own[0].1,
            None => {
                if let Some(found) = formula(text) {
                    return Some(found);
                }
            }
        }
    }
    let capital = usual.map_or_else(
        || {
            let two: Vec<(char, Style)> = words
                .iter()
                .flat_map(|word| letters(&text[word.clone()]))
                .take(12)
                .collect();
            style == Style::Roman && (in_capitals(&two, 5) || in_capitals(&own, 5))
        },
        |(_, capitals)| capitals && style == Style::Roman,
    );
    let mut last = None;
    let mut other = None;
    for (index, word) in words.iter().enumerate() {
        let own = letters(&text[word.clone()]);
        if own.is_empty() {
            continue;
        }
        let same = own.iter().filter(|(_, own)| is_same(style, *own)).count();
        let ended = last.is_some_and(|last: usize| text[words[last].end - 1].0 == '.');
        // In capitals "GLn" goes on, and "We" after a full stop or a colon does not.
        let colon = last.is_some_and(|last: usize| text[words[last].end - 1].0 == ':');
        let least = if ended || colon { 2 } else { 3 };
        let lower = own.iter().filter(|(c, _)| c.is_lowercase()).count();
        let small = capital && own.len() >= least && lower * 2 >= own.len();
        // Single letters are often formulas in another font.
        let goes_on = || {
            let mut next = words[index + 1..].iter().take(2);
            style != Style::Roman
                && !(ended && own[0].0.is_uppercase())
                && next.any(|word| {
                    let own = letters(&text[word.clone()]);
                    own.len() > 1 && own.iter().all(|(_, own)| is_same(style, *own))
                })
        };
        if same * 2 >= own.len() && !small {
            last = Some(index);
        } else if (own.len() > 1 || own[0].0 == 'A') && !goes_on() {
            other = Some(index);
            break;
        }
    }
    let last = last?;
    let mut end = words[last].end;
    // "Twists in R-Mod(X). Recall": a title does not end with such a word.
    let open = string(&text[words[last].clone()]);
    if let Some(at) = other.filter(|_| OPEN.contains(&open.as_str())) {
        let stop = words[at..]
            .iter()
            .take(3)
            .find(|word| word.end > 0 && text[word.end - 1].0 == '.');
        end = stop.map_or(end, |word| word.end);
    }
    // A formula at the end, up to the full stop or the end of the line: "the group Iso(U). Let".
    let ended = text[words[last].end - 1].0 == '.';
    let is_formula = |word: &[(char, Style)]| {
        let mut parts = word.split(|(c, style)| !c.is_alphabetic() || *style == Style::Math);
        parts.all(|part| {
            let part: String = part.iter().map(|(c, _)| *c).collect();
            part.chars().filter(|c| c.is_lowercase()).count() < 3
                || OPERATORS.contains(&part.as_str())
        })
    };
    let other = other.filter(|at| {
        if ended || style == Style::Roman {
            return true;
        }
        let mut rest = words[*at..].iter();
        let formula = rest
            .clone()
            .take_while(|word| is_formula(&text[(*word).clone()]));
        let stop = formula
            .take(5)
            .find(|word| !word.is_empty() && text[word.end - 1].0 == '.');
        end = stop.map_or(end, |word| end.max(word.end));
        !rest.all(|word| is_formula(&text[word.clone()]))
    });
    let Some(other) = other else {
        return Some(Title {
            signs: text.len(),
            style,
            capitals: in_capitals(text, 4),
            runs_in: false,
        });
    };
    if other < last {
        return None;
    }
    // "R(2, 1)." after the last word.
    let stop = words[last..other].iter().find(|word| {
        let ends = |at: usize| text.get(at).is_some_and(|(c, _)| ".:".contains(*c));
        !word.is_empty() && ends(word.end - 1)
    });
    let signs = stop.map_or(end, |word| word.end.max(end));
    Some(Title {
        signs,
        style,
        capitals: in_capitals(&text[..signs], 4),
        runs_in: true,
    })
}

fn string(text: &[(char, Style)]) -> String {
    let shown = text.iter().map(|(c, _)| *c);
    let shown = shown.filter(|c| !c.is_control() && *c != '\u{fffd}');
    shown.collect::<String>().trim().to_owned()
}

/// Joins two lines of a title. `divided` says that a word goes on, and its hyphen is not there.
fn join(title: &mut String, next: &str, divided: bool) {
    let small = next.starts_with(char::is_lowercase);
    if title.ends_with('-') && small {
        title.pop();
    } else if divided {
        // "Addario-Berry"
        title.push_str(if small { "" } else { "-" });
    } else if !title.is_empty() && !title.ends_with(['-', '–', '—']) {
        title.push(' ');
    }
    title.push_str(next);
}

/// A page, with what is known of the paper so far.
pub struct Page<'a> {
    pub rows: &'a Rows<'a>,
    pub layout: &'a Layout,
    pub layer: &'a TextLayer,
    pub number: usize,
    /// The size of the text in the whole paper. A bibliography may be set smaller.
    pub usual: Option<f32>,
    /// The lines of the printed table of contents, and those of them that are on this page.
    pub contents: &'a [Contents],
    pub listed: &'a [Contents],
}

impl Page<'_> {
    /// The lines that may be headings, and those that are only looked at if a number is missing.
    pub fn find(&self) -> (Vec<Line>, Vec<Line>) {
        let (mut lines, mut faint) = (Vec::new(), Vec::new());
        // What is between the first and the last line of the table of contents belongs to it.
        let is_listed = |place: &Place| {
            let own = self.listed.iter();
            let own = own.filter(|line| line.place.column == place.column);
            let (top, bottom) =
                own.fold((f32::INFINITY, f32::NEG_INFINITY), |(top, bottom), line| {
                    let area = line.place.area;
                    (top.min(area.top), bottom.max(area.bottom))
                });
            place.area.bottom > top - 1.0 && place.area.top < bottom + 1.0
        };
        let mut next = 0;
        for at in 0..self.rows.all.len() {
            let row = self.rows.all[at].2;
            if at < next
                || self.rows.roles[at] != Role::Text
                || !is_worth_a_look(row, self.layout)
                || !self.listed.is_empty() && is_listed(&self.rows.place(at, self.number))
                || self.is_running_head(at)
            {
                continue;
            }
            let found = self.line(at);
            if found.as_ref().is_none_or(|(line, _)| line.title.is_empty()) {
                faint.extend(self.faint(at));
            }
            let Some((mut line, count)) = found else {
                continue;
            };
            if headings::caption(row).is_some()
                || headings::is_proof(row)
                || line.label.is_empty() && is_other(&line, row, self.layout)
            {
                continue;
            }
            // "2.1 Theorem" has the number of a paragraph, and no title. "Examples" alone is one.
            line.is_result = !line.label.is_empty()
                && headings::result(row, self.layout, false).is_some()
                && !is_title(&line);
            next = at + count;
            lines.push(line);
        }
        (lines, faint)
    }

    /// "3 RED KITES 17" at the top of page 17, or of one near it.
    fn is_running_head(&self, number: usize) -> bool {
        let (_, index, row) = self.rows.all[number];
        let text = row.string();
        let last = text.rsplit(' ').next().and_then(|last| last.parse().ok());
        // "Chapter 3" is none.
        let long = text.split(' ').count() > 2;
        index == 0 && long && last.is_some_and(|last: usize| last.abs_diff(self.number + 1) < 4)
    }

    /// The number of a row among all of the paper.
    fn order(&self, number: usize) -> usize {
        self.number * 10_000 + number
    }

    /// A line that has a number and is not set like a heading, with its whole title. How it stands on
    /// the page says how likely it is one.
    pub(super) fn faint(&self, number: usize) -> Option<Line> {
        let row = self.rows.all[number].2;
        let own = self::number(row).filter(|own| own.signs < row.text.len())?;
        if row.number.is_some() || row.raised || headings::caption(row).is_some() {
            return None;
        }
        let em = self.layout.em;
        let is_below = |below: &Row, above: &Row| {
            let near = below.body.top - above.body.bottom < self.layout.space.max(0.0) + 0.9 * em;
            near && (below.size - above.size).abs() < 0.06 * above.size
        };
        // Where the first word after the number begins.
        let chars = &self.layer.page().chars;
        let begins = row.at.get(own.signs).and_then(|at| chars.get(*at as usize));
        let begins = begins.map_or(row.bounds.left, |c| c.bounds.left);
        let mut title = self.words(row, own.signs..row.text.len());
        let (mut last, mut hangs) = (number, false);
        let centred = self.is_centred(number);
        while last + 1 - number < MOST_LINES {
            let (above, next) = (self.rows.all[last].2, last + 1);
            let Some(below) = self.beside(last, true) else {
                break;
            };
            let same = (below.bounds.left - begins).abs() < 0.4 * em
                && begins - row.bounds.left > 0.9 * em
                || centred && self.is_centred(next);
            if !same || !is_below(below, above) || self.rows.roles[next] != Role::Text {
                break;
            }
            join(
                &mut title,
                &self.words(below, 0..below.text.len()),
                above.divided,
            );
            (last, hangs) = (next, true);
        }
        let end = self.rows.all[last].2;
        let below = self.beside(last, true);
        let below = below.map_or(2.0, |next| {
            (next.body.top - end.body.bottom - self.layout.space) / em
        });
        let above = self.space_above(number);
        let short = self.column(last).edge - end.bounds.right > 2.0 * em;
        let title = title.trim_end_matches([' ', ':']);
        let bare = title.strip_suffix('.').unwrap_or(title);
        let label_style = row.text.iter().find(|(c, _)| c.is_alphanumeric())?.1;
        let words = bare.chars().filter(|c| c.is_alphabetic()).count();
        // A formula alone is a title if its number is set like one, and it stands apart.
        let is_formula = wordy(bare) < 0.4;
        let apart = centred && above > 0.6 && below > 0.4 && label_style == Style::Italic;
        if bare.chars().count() > LONGEST
            || has_sentence(bare)
            || !hangs && !short
            || is_formula && !apart
            || words == 0
        {
            return None;
        }
        let parts = [
            (above > 0.25, 0.6),
            (below > 0.25, 0.5),
            (short || hangs, 0.4),
            (
                self.size(row) > 1 || !matches!(label_style, Style::Roman),
                0.5,
            ),
            (!bare.starts_with(char::is_lowercase), 0.3),
            (hangs || centred, 0.3),
            (bare.ends_with([',', ';']) || bare.contains(". "), -1.0),
            (words > 100, -0.6),
        ];
        let weight = parts.iter().filter(|(yes, _)| *yes).map(|(_, worth)| worth);
        let look = Look {
            style: label_style,
            capitals: false,
            size: self.size(row),
            centred,
            runs_in: false,
        };
        let end = ['.', ':', ')', ',', '-', '–', '—', ' '];
        Some(Line {
            place: self.rows.place(number, self.number),
            before: string(&row.text[..own.signs])
                .trim_end_matches(end)
                .to_owned(),
            known: known(bare),
            title: bare.to_owned(),
            look,
            is_part: own.is_part,
            is_appendix: own.is_appendix,
            space: above,
            listed: is_listed(self.contents, &own.label, bare),
            label: own.label,
            is_result: headings::result(row, self.layout, false).is_some(),
            is_statement: false,
            at: self.order(number),
            faint: Some(weight.sum::<f32>() - 2.8),
        })
    }

    fn column(&self, number: usize) -> &Column {
        &self.layout.columns[usize::from(self.rows.all[number].0)]
    }

    /// The line before this one, or after it, in the same column.
    fn beside(&self, number: usize, after: bool) -> Option<&Row> {
        let (column, index, _) = self.rows.all[number];
        let other = if after {
            index + 1
        } else {
            index.checked_sub(1)?
        };
        self.layout.columns[usize::from(column)].rows.get(other)
    }

    /// What a part of a row says. Between tight words only the backend knows of the space.
    fn words(&self, row: &Row, part: std::ops::Range<usize>) -> String {
        let chars = &self.layer.page().chars;
        let mut words = String::new();
        let mut before: Option<usize> = None;
        for (at, (c, style)) in part.clone().zip(&row.text[part]) {
            let letter = c.is_alphabetic() && *style != Style::Math;
            let index = row.at[at] as usize;
            let space = before.filter(|_| letter).is_some_and(|before| {
                let between = chars.get(before + 1..index).unwrap_or_default();
                between.len() == 1 && between[0].value == ' '
            });
            if space {
                words.push(' ');
            }
            before = letter.then_some(index);
            match ligature(*c) {
                Some(letters) => words.push_str(letters),
                None if c.is_control() || *c == '\u{fffd}' => {}
                None => words.push(*c),
            }
        }
        words.trim().to_owned()
    }

    fn space_above(&self, number: usize) -> f32 {
        let row = self.rows.all[number].2;
        self.beside(number, false).map_or(2.0, |before| {
            (row.body.top - before.body.bottom - self.layout.space) / self.layout.em
        })
    }

    fn is_centred(&self, number: usize) -> bool {
        let (column, row) = (self.column(number), self.rows.all[number].2);
        let left = row.bounds.left - column.bounds.left;
        let right = column.edge.max(column.bounds.left) - row.bounds.right;
        let em = self.layout.em;
        left > 1.5 * em
            && right > 1.5 * em
            && (left - right).abs() < 2.5 * em + 0.1 * (left + right)
    }

    /// Whether the first word of the next line had no room in this one.
    fn is_full(&self, number: usize, next: &Row) -> bool {
        let (column, row) = (self.column(number), self.rows.all[number].2);
        let word = next.text.iter().take_while(|(c, _)| *c != ' ').count();
        let free = column.edge - row.bounds.right;
        free < (0.7 * word as f32 + 1.5) * row.size
    }

    fn size(&self, row: &Row) -> i16 {
        let larger = row.size - self.usual.unwrap_or(0.0).max(self.layout.em);
        if self.layout.scan {
            // The letters of a scan have all kinds of sizes.
            i16::from(row.size > 1.5 * self.layout.em) * 10
        } else {
            (2.0 * larger).round() as i16
        }
    }

    /// The heading that may begin with this row, and how many rows it has.
    fn line(&self, number: usize) -> Option<(Line, usize)> {
        let row = self.rows.all[number].2;
        let layout = self.layout;
        if row.number.is_some() && row.display || row.text.is_empty() || row.raised {
            return None;
        }
        let own = self::number(row);
        let from = own.as_ref().map_or(0, |own| own.signs).min(row.text.len());
        let space = self.space_above(number);
        let size = self.size(row);
        let centred = self.is_centred(number);
        let place = self.rows.place(number, self.number);
        let contents = self.contents;
        let new = |title: String, look: Look| {
            let before = own
                .as_ref()
                .map(|_| string(&row.text[..from]))
                .unwrap_or_default();
            let label = own
                .as_ref()
                .map(|own| own.label.clone())
                .unwrap_or_default();
            Line {
                place,
                before: if label.starts_with(|c: char| c.is_ascii_lowercase()) {
                    before
                } else {
                    let end = ['.', ':', ')', ',', '-', '–', '—', ' '];
                    before.trim_end_matches(end).to_owned()
                },
                known: known(&title),
                title,
                look,
                is_part: own.as_ref().is_some_and(|own| own.is_part),
                is_appendix: own.as_ref().is_some_and(|own| own.is_appendix),
                label,
                space,
                listed: false,
                is_result: false,
                is_statement: false,
                at: self.order(number),
                faint: None,
            }
        };
        let starts = space > 0.25 || centred || self.starts_paragraph(number);
        let label_style = row.text.iter().find(|(c, _)| c.is_alphanumeric())?.1;
        let bare = |look: Style| Look {
            style: look,
            capitals: false,
            size,
            centred: false,
            runs_in: true,
        };
        if own.is_some() && from >= row.text.len() {
            // "PART II" or "3" alone above the title, which is in the next line.
            let next = self.beside(number, true).filter(|next| !next.display)?;
            let of = title(&next.text, None, false).filter(|of| !of.runs_in)?;
            let strong =
                !matches!(of.style, Style::Roman | Style::Italic) || of.capitals || size > 1;
            let near = next.body.top - row.body.bottom < 3.0 * layout.em;
            if !strong || !near || !(centred || size > 1) || self::number(next).is_some() {
                return None;
            }
            let look = Look {
                style: of.style,
                capitals: of.capitals,
                size: self.size(next),
                centred,
                runs_in: false,
            };
            let line = self.whole(number + 1, 0, look, self.words(next, 0..next.text.len()));
            let (words, look, rows) = line?;
            return Some((new(words, look), rows + 1));
        }
        // Numbers stand in tables, too. That of a paragraph is strong, or has a point in it.
        let is_paragraph = own.as_ref().is_some_and(|own| {
            let digit = own.label.starts_with(|c: char| c.is_ascii_digit());
            digit
                && own.label != "0"
                && starts
                && (is_strong(label_style) || own.label.contains('.'))
                && (-1..=1).contains(&size)
        });
        let short = own
            .as_ref()
            .filter(|own| own.label.contains('.') && !row.display)
            .and_then(|_| formula(&row.text[from..]));
        let is_formula = short.is_some();
        let Some(found) = short.or_else(|| {
            title(
                &row.text[from..],
                None,
                own.is_some() && begins_strong(&row.text[from..], label_style),
            )
        }) else {
            // "1.1 (Kites)" and formulas.
            return is_paragraph.then(|| (new(String::new(), bare(label_style)), 1));
        };
        // "3.1 Kites in R" alone in its line has nothing after its title, whatever the font of "R".
        let ends = |signs: usize| {
            let own = row.text[from..from + signs].iter().rev();
            own.map(|(c, _)| *c)
                .find(|c| *c != ' ')
                .is_some_and(|c| ".:".contains(c))
        };
        let alone = own.is_some() && found.runs_in && !ends(found.signs) && self.is_alone(number);
        let rest = &row.text[from..];
        let found = if alone && !string(rest).trim_end_matches('.').contains(". ") {
            Title {
                signs: rest.len(),
                runs_in: false,
                ..found
            }
        } else {
            found
        };
        let strong = matches!(found.style, Style::Bold | Style::Caps);
        let large = size > 1 && !layout.scan || size > 0 && layout.scan;
        let first = self.words(row, from..from + found.signs);
        let known = known(&first);
        let look = Look {
            style: found.style,
            capitals: found.capitals,
            size,
            centred,
            runs_in: found.runs_in,
        };
        let marked =
            strong || found.capitals || large || found.style == Style::Italic && !layout.italic;
        if let Some(own) = &own {
            if !marked
                && (found.runs_in || is_strong(label_style) || self.is_long(number, starts))
                && known.is_none()
            {
                // A paragraph with a number and no title.
                let listed = is_listed(contents, &own.label, &first);
                if !listed && !is_paragraph {
                    return None;
                }
                let mut line = new(String::new(), bare(label_style));
                if listed {
                    line.title = first;
                    line.listed = true;
                }
                return Some((line, 1));
            }
        } else if !marked && known.is_none() && !is_listed(contents, "", &first) {
            return None;
        }
        if own.is_none() && !starts && !large {
            return None;
        }
        let (title, look, rows) = self.whole(number, from, look, first)?;
        // "APPENDIX. KITES IN G(2, 1), F(4) AND H(3)"
        let least = if own.is_none() && known.is_none() {
            0.6
        } else if strong {
            0.2
        } else {
            0.4
        };
        let sentences = title.contains(". ")
            && (!marked && has_sentence(&title)
                || title.chars().count() > 100
                || own.is_none() && !title.starts_with(char::is_numeric) && known.is_none());
        if wordy(&title) < least && !is_formula || sentences {
            return None;
        }
        let mut line = new(title, look);
        line.listed = is_listed(contents, &line.label, &line.title);
        if line.look.runs_in && found.runs_in && !layout.italic {
            let rest = row.text[from + found.signs..].iter();
            let mut rest = rest.filter(|(c, style)| c.is_alphabetic() && *style != Style::Math);
            line.is_statement = line.look.style != Style::Italic
                && rest
                    .next()
                    .is_some_and(|(_, style)| *style == Style::Italic);
        }
        const LOOPS: [&str; 9] = [
            "for", "while", "if", "return", "end", "repeat", "until", "else", "do",
        ];
        if LOOPS.contains(&line.title.split(' ').next().unwrap_or_default()) {
            return None;
        }
        // "1. if x is one" is a part of a list.
        let small = line.title.starts_with(char::is_lowercase);
        if small && !strong && !line.listed {
            return None;
        }
        Some((line, rows))
    }

    /// Whether a row is short, with space above and below: a line of its own.
    fn is_alone(&self, number: usize) -> bool {
        const SPACE: f32 = 0.25;
        let row = self.rows.all[number].2;
        let below = self.beside(number, true).map_or(2.0, |next| {
            (next.body.top - row.body.bottom - self.layout.space) / self.layout.em
        });
        self.column(number).edge - row.bounds.right > 2.0 * self.layout.em
            && self.space_above(number) > SPACE
            && below > SPACE
    }

    /// Whether the text of a row without a style of its own is more than a title.
    fn is_long(&self, number: usize, starts: bool) -> bool {
        let row = self.rows.all[number].2;
        let Some(next) = self.beside(number, true) else {
            return false;
        };
        let near = next.body.top - row.body.bottom < self.layout.space + 0.35 * self.layout.em;
        !starts || near && self.is_full(number, next) || next.display
    }

    /// Further right than the line before, or after one that is not full.
    fn starts_paragraph(&self, number: usize) -> bool {
        let row = self.rows.all[number].2;
        let column = self.column(number);
        let em = self.layout.em;
        self.beside(number, false).is_none_or(|before| {
            before.display
                || column.edge - before.bounds.right > 2.0 * em
                || row.bounds.left - before.bounds.left > 0.8 * em
        })
    }

    /// The whole title that begins with a row, if it goes on in the next ones.
    fn whole(
        &self,
        number: usize,
        from: usize,
        mut look: Look,
        mut words: String,
    ) -> Option<(String, Look, usize)> {
        let mut last = number;
        let indent = self.rows.all[number].2.bounds.left;
        while !look.runs_in && last + 1 - number < MOST_LINES {
            let row = self.rows.all[last].2;
            let next = last + 1;
            let Some((column, _, below)) = self.rows.all.get(next) else {
                break;
            };
            if *column != self.rows.all[number].0 || self.rows.roles[next] != Role::Text {
                break;
            }
            let near =
                below.body.top - row.body.bottom < self.layout.space.max(0.0) + 0.9 * row.size;
            let same = (below.size - row.size).abs() < 0.06 * row.size || self.layout.scan;
            let centred = look.centred && self.is_centred(next);
            // Two centred lines are one title only if the first one is long.
            // "9 One conjecture and" goes on below its first word, and not below its number.
            let hangs = from > 0 && !look.centred && below.bounds.left - indent > 0.7 * row.size;
            let full = self.is_full(last, below)
                || hangs
                || centred
                    && row.bounds.right - row.bounds.left
                        > 0.45 * (self.column(number).edge - self.column(number).bounds.left);
            if !near || !same || !full || below.display && below.letters.all() < 3 {
                break;
            }
            let Some(more) = title(
                &below.text,
                Some((look.style, look.capitals)),
                is_strong(look.style),
            ) else {
                break;
            };
            // "Definition" in bold below a title in small capitals begins something else.
            let fits = look.style == more.style
                && (!look.centred || self.is_centred(next))
                && (!look.capitals
                    || look.style != Style::Roman
                    || more.capitals
                    || more.signs < 6);
            // Titles in the style of the text end with their line.
            let plain = look.style == Style::Roman && !look.capitals && look.size < 2;
            let short = self.column(next).edge - below.bounds.right > 2.0 * self.layout.em;
            if !fits
                || plain && !centred && !(hangs && short)
                || self::number(below).is_some_and(|own| own.label.contains('.'))
            {
                break;
            }
            // A title that begins further right than its next line is the beginning of a paragraph.
            if look.style == Style::Italic
                && !look.centred
                && indent - below.bounds.left > 0.8 * self.layout.em
                && !more.runs_in
                && below.bounds.right > self.column(next).edge - self.layout.em
            {
                return None;
            }
            join(&mut words, &self.words(below, 0..more.signs), row.divided);
            look.runs_in = more.runs_in;
            last = next;
            if words.chars().count() > LONGEST {
                return None;
            }
            if look.centred && !centred {
                break;
            }
        }
        let words = words.trim_end_matches([' ', ':', ',']);
        // "etc." and "f.p.c." keep their point.
        let words = words.strip_suffix('.').unwrap_or(words).trim_end();
        Some((words.to_owned(), look, last + 1 - number))
    }
}

/// Whether the table of contents has this title.
fn is_listed(contents: &[Contents], label: &str, title: &str) -> bool {
    let letters = |text: &str| -> String {
        let plain = plain(text);
        plain
            .chars()
            .filter(|c| c.is_alphanumeric())
            .take(30)
            .collect()
    };
    let mut same = contents
        .iter()
        .filter(|line| line.label == label)
        .peekable();
    if same.peek().is_none() {
        return false;
    }
    let own = letters(title);
    own.len() > 3
        && same.any(|line| {
            let other = letters(&line.title);
            other.len() > 3 && (own.starts_with(&other) || other.starts_with(&own))
        })
}

fn is_address(title: &str) -> bool {
    let title = plain(title);
    let mut words = title.split(|c: char| !c.is_alphabetic());
    words.any(|word| {
        [
            "dept",
            "department",
            "institute",
            "institut",
            "laboratoire",
            "college",
        ]
        .contains(&word)
            || word.starts_with("universi") && word != "universal" && word != "universality"
    })
}

/// Whether a line without a number is set like a heading, but is none.
fn is_other(line: &Line, row: &Row, layout: &Layout) -> bool {
    if line.known.is_some() {
        return false;
    }
    let letters = line.title.chars().filter(|c| c.is_alphabetic()).count();
    let word: String = line
        .title
        .chars()
        .take_while(|c| c.is_alphabetic() || *c == '-')
        .collect();
    let first = plain(&word);
    let steps = STEPS.contains(&first.as_str()) || STEPS.contains(&first.trim_end_matches('s'));
    let words = line.title.split([' ', '-']);
    // "Reformulation 4.13", "Setup 3"
    let numbered = line.title.rsplit(' ').next().is_some_and(|last| {
        last.starts_with(|c: char| c.is_ascii_digit()) && line.title.split(' ').count() == 2
    });
    let is_named = name(&word).class == Class::Result
        && line.title[word.len()..]
            .trim_start()
            .starts_with(|c: char| c.is_ascii_digit());
    letters < 4
        || line.is_statement
        || steps
        || is_named
        || line.title.contains(|c: char| "=→⇄≤≥<>↦×⊂∈−∪".contains(c))
        || numbered
        || !line
            .title
            .starts_with(|c: char| c.is_uppercase() || !c.is_alphabetic() && c != '(')
        || is_address(&line.title)
        || line.title.split([' ', '-']).count() < 4
            && words
                .clone()
                .any(|word| name(word).class == Class::Result && !name(word).plural)
        || line.title.ends_with([',', ';', '='])
        || headings::result(row, layout, true).is_some()
        || headings::is_item(row)
        || line.title.contains('@')
        || line.title.contains("http")
}

/// Whether "3 Examples" or "2.3 Example: Red kites" is the title of a section, and not a result.
fn is_title(line: &Line) -> bool {
    const RESULTS: [&str; 7] = [
        "theorem",
        "lemma",
        "proposition",
        "corollary",
        "definition",
        "conjecture",
        "claim",
    ];
    let end = line.title.find(|c: char| !c.is_alphabetic());
    let word = &line.title[..end.unwrap_or(line.title.len())];
    let name = name(word);
    !line.look.runs_in && (name.plural || !RESULTS.contains(&name.means.as_str()))
}

/// Most rows of a page begin in the middle of a sentence.
fn is_worth_a_look(row: &Row, layout: &Layout) -> bool {
    let Some((first, style)) = row
        .text
        .iter()
        .find(|(c, _)| c.is_alphanumeric() || *c == '§')
    else {
        return false;
    };
    let marked =
        matches!(style, Style::Bold | Style::Caps) || *style == Style::Italic && !layout.italic;
    marked || !first.is_lowercase() || row.size > layout.em + 0.7
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::{PAGE, page, text};
    use super::*;

    /// `*` begins bold letters, `_` italics, `$` maths, and `|` ends them.
    fn signs(text: &str) -> Vec<(char, Style)> {
        let mut style = Style::Roman;
        let mut signs = Vec::new();
        for c in text.chars() {
            match c {
                '*' => style = Style::Bold,
                '_' => style = Style::Italic,
                '$' => style = Style::Math,
                '|' => style = Style::Roman,
                ' ' => signs.push((c, Style::None)),
                _ => signs.push((c, style)),
            }
        }
        signs
    }

    /// The title at the beginning of a text, and whether the text goes on after it.
    fn found(text: &str, strong: bool) -> Option<(String, bool)> {
        let signs = signs(text);
        let title = title(&signs, None, strong)?;
        Some((string(&signs[..title.signs]), title.runs_in))
    }

    #[test]
    fn a_title_ends_with_its_style() {
        for (text, title, runs_in) in [
            ("*Red kites| We have", "Red kites", true),
            ("*Red kites.| We have", "Red kites.", true),
            ("*Red kites|", "Red kites", false),
            ("_Red kites.| We have a word", "Red kites.", true),
            ("*Kites of size| $n|. For each of", "Kites of size n.", true),
            ("*Kites of size| $n|", "Kites of size n", false),
            (
                "*Kites in| R-Mod(X). Recall that",
                "Kites in R-Mod(X).",
                true,
            ),
            ("*The| SO(3) *kites|", "The SO(3) kites", false),
            // The first letter of a word comes from another font.
            ("Γ*-kites and strings|", "Γ-kites and strings", false),
            ("Γ*-kites.| We have", "Γ-kites.", true),
            ("*k|-kites. We have", "k-kites. We have", false),
            // The word that is defined there is bold as well.
            ("*Red kites.| A *red kite| is a kite", "Red kites.", true),
            ("RED KITES. We have a word", "RED KITES.", true),
            ("Red kites and more", "Red kites and more", false),
        ] {
            let own = found(text, false);
            assert_eq!(own, Some((title.into(), runs_in)), "{text}");
        }
        assert_eq!(found("$x + y|", false), None);
        // Of a title with a strong number the first word may be a formula.
        let own = found("PU(2) *kites.| We have", true);
        assert_eq!(own, Some(("PU(2) kites.".into(), true)));
        let own = found("$O|(p, q) × $Sp|(n). This case is", true);
        assert_eq!(own, Some(("O(p, q) × Sp(n)".into(), true)));
    }

    #[test]
    fn a_sentence_is_told_from_a_point_in_a_title() {
        assert!(has_sentence("Kites are red. We have"));
        for title in [
            "The St. Petersburg kite",
            "Kites vs. strings",
            "Red kites",
            "Kites of size n. And",
        ] {
            assert!(!has_sentence(title), "{title}");
        }
    }

    #[test]
    fn numbers_of_sections_are_known() {
        for label in [
            "3", "12", "3.1", "3.1.2", "A", "A.2", "IV", "3.B", "SM1.2", "S1", "XIV",
        ] {
            assert!(is_number(label), "{label}");
        }
        for word in [
            "",
            "a",
            "1997",
            "3.",
            ".2",
            "3..1",
            "x.1",
            "Kites",
            "1.2.3.4.5.6",
            "3-1",
        ] {
            assert!(!is_number(word), "{word}");
        }
    }

    #[test]
    fn usual_titles_are_known_in_every_way_to_write_them() {
        for (title, own) in [
            ("References", Some(Known::Usual)),
            ("REFERENCES.", Some(Known::Usual)),
            ("R e f e r e n c e s", Some(Known::Usual)),
            ("Références", Some(Known::Usual)),
            ("Appendix. Knots", Some(Known::Usual)),
            ("Appendix: Knots", Some(Known::Usual)),
            ("Danksagung", Some(Known::Usual)),
            ("Einführung", Some(Known::Introduction)),
            ("Résumé", Some(Known::LeftOut)),
            ("Table of Contents", Some(Known::LeftOut)),
            ("Appendix on knots", None),
            ("References to kites", None),
            ("Kites", None),
        ] {
            assert_eq!(known(title), own, "{title}");
        }
    }

    #[test]
    fn lines_of_a_title_are_joined() {
        for (first, next, divided, whole) in [
            ("Red", "kites", false, "Red kites"),
            ("Red ki-", "tes", false, "Red kites"),
            ("Red ki", "tes", true, "Red kites"),
            ("Addario", "Berry", true, "Addario-Berry"),
            ("Fourier-", "Mukai", false, "Fourier-Mukai"),
            ("Kites –", "and strings", false, "Kites –and strings"),
            ("", "Kites", false, "Kites"),
        ] {
            let mut title = first.to_owned();
            join(&mut title, next, divided);
            assert_eq!(title, whole);
        }
    }

    #[test]
    fn formulas_are_not_wordy_and_addresses_no_titles() {
        assert_eq!(wordy("Red kites"), 1.0);
        assert_eq!(wordy("x + y = z"), 0.0);
        assert!(wordy("The case p = 2") > 0.6);
        assert_eq!(wordy(""), 0.0);
        assert!(is_address("Department of Kites") && is_address("Université du Nord"));
        assert!(!is_address("Universal kites") && !is_address("Universality"));
    }

    #[test]
    fn small_letters_and_formulas_are_no_capitals() {
        assert!(in_capitals(&signs("RED KITES"), 4));
        assert!(in_capitals(&signs("KITES IN $x|"), 4));
        assert!(!in_capitals(&signs("Red Kites"), 4));
        assert!(!in_capitals(&signs("RED"), 4));
        assert!(!in_capitals(&signs("Q(A, B) = Q(C, D)"), 4));
    }

    /// The lines of a page that may be headings.
    fn lines(layer: &TextLayer) -> Vec<Line> {
        let layout = Layout::with_size(layer, PAGE, None);
        let page = Page {
            rows: &Rows::new(&layout),
            layout: &layout,
            layer,
            number: 0,
            usual: None,
            contents: &[],
            listed: &[],
        };
        page.find().0
    }

    const FULL: &str = "We have a word here, and now more of them for a full line.";

    /// A line of a paper with space around it, as "label|title".
    fn alone(line: &str) -> Option<String> {
        let own = lines(&text(&[FULL, FULL, "", line, "", FULL, FULL]));
        assert!(own.len() < 2);
        own.first()
            .map(|own| format!("{}|{}", own.label, own.title))
    }

    #[test]
    fn a_number_is_told_from_other_words() {
        for (line, own) in [
            ("*3 Red kites|", "3|Red kites"),
            ("*3. Red kites|", "3|Red kites"),
            ("*§ 3. Red kites|", "3|Red kites"),
            ("*§3 Red kites|", "3|Red kites"),
            ("*3.1.Red kites|", "3.1|Red kites"),
            ("*3.1 Red kites|", "3.1|Red kites"),
            ("*Section 3. Red kites|", "3|Red kites"),
            ("*Chapter 3. Red kites|", "3|Red kites"),
            ("*Appendix B. Red kites|", "B|Red kites"),
            ("*IV. Red kites|", "IV|Red kites"),
            ("*VIII. Red kites|", "VIII|Red kites"),
            ("*A2 Red kites|", "A2|Red kites"),
            ("*A. Red kites|", "A|Red kites"),
            ("*A Red kites|", "A|Red kites"),
            ("*a) Red kites|", "a|Red kites"),
            ("*a.1) Red kites|", "a.1|Red kites"),
            ("*3 2 kites|", "3|2 kites"),
            // These have none.
            ("*A red kite|", "|A red kite"),
            ("*Kites 3|", ""),
            ("*Chapters on kites|", "|Chapters on kites"),
            ("*53111 Bonn|", ""),
            ("*531 11 Kites|", ""),
            ("*3 = 1 for kites|", ""),
            ("*3 − 1 kites|", ""),
            ("a) Red kites", ""),
            ("A2 Red kites", ""),
        ] {
            let own = (!own.is_empty()).then(|| own.to_owned());
            assert_eq!(alone(line), own, "{line}");
        }
        let kind = |line: &str| {
            let own = lines(&text(&[FULL, "", line, "", FULL]));
            own.first().map(|own| (own.is_part, own.is_appendix))
        };
        assert_eq!(kind("*Chapter 3. Red kites|"), Some((true, false)));
        assert_eq!(kind("*Appendix B. Red kites|"), Some((false, true)));
        assert_eq!(kind("*Section 3. Red kites|"), Some((false, false)));
    }

    /// A column from 50 to 345, with this heading in it.
    fn column(own: &[(&str, f32)]) -> Vec<Line> {
        let mut all = vec![(FULL, 50.0, 60.0), (FULL, 50.0, 72.0)];
        let own = own.iter().enumerate();
        all.extend(own.map(|(row, (line, left))| (*line, *left, 100.0 + 12.0 * row as f32)));
        all.extend([(FULL, 50.0, 180.0), (FULL, 50.0, 192.0)]);
        lines(&page(&all))
    }

    #[test]
    fn centred_is_what_has_as_much_space_on_both_sides() {
        let centred = |title: &str, left: f32| column(&[(title, left)])[0].look.centred;
        // 45 points of letters in 290. The two sides may differ by 49.
        for (left, own) in [(146.0, false), (149.0, true), (196.0, true), (199.0, false)] {
            assert_eq!(centred("*Red kites|", left), own, "{left}");
        }
        // Each side has at least 15 of the 35 that are free.
        let long = format!("*{}|", &"Kites ".repeat(9)[..51]);
        for (left, own) in [(64.0, false), (67.0, true), (71.0, false)] {
            assert_eq!(centred(&long, left), own, "{left}");
        }
    }

    #[test]
    fn a_title_goes_on_if_the_next_word_had_no_room() {
        let title = |letters: usize| {
            let first = format!("*{}|", "Kites and strings ".repeat(4)[..letters].trim());
            column(&[(&first, 50.0), ("*knots too|", 50.0)])[0]
                .title
                .clone()
        };
        // "knots" needs 50 points. After 50 letters there are 40, and after 47 there are 55.
        assert!(title(50).ends_with("knots too"));
        assert!(!title(47).contains("knots"));
        // In the middle the first line has to be long.
        let centred = |first: &str| {
            let left = |text: &str| 197.0 - 2.5 * text.len() as f32;
            let (a, b) = (format!("*{first}|"), "*and strings|");
            column(&[(&a, left(first)), (b, left("and strings"))])[0]
                .title
                .clone()
        };
        assert_eq!(
            centred("Red kites, blue kites, knots"),
            "Red kites, blue kites, knots and strings"
        );
        assert_eq!(centred("Red kites, blue kites"), "Red kites, blue kites");
    }

    #[test]
    fn size_and_space_are_measured() {
        let own = &column(&[("*Red kites|", 50.0)])[0];
        // 18 points instead of 2, in letters of 10.
        assert!((own.space - 1.6).abs() < 0.05, "{}", own.space);
        assert_eq!(own.look.size, 0);
        let first = lines(&text(&["*Red kites|", "", FULL, FULL]));
        assert_eq!(first[0].space, 2.0);
        // Half points more than the text.
        for (size, own) in [(10.2, 0), (11.0, 2), (14.0, 8), (9.0, -2)] {
            let mut chars = Vec::new();
            for (title, top, size) in [
                ("Red kites", 100.0, size),
                (FULL, 60.0, 10.0),
                (FULL, 150.0, 10.0),
            ] {
                for (at, value) in title.chars().chain(['\n']).enumerate() {
                    let left = 50.0 + 5.0 * at as f32;
                    let empty = value.is_whitespace();
                    let (right, bottom) = if empty {
                        (left, top)
                    } else {
                        (left + 5.0, top + size)
                    };
                    let bounds = frakreader_model::Rect {
                        left,
                        top,
                        right,
                        bottom,
                    };
                    chars.push(frakreader_model::Char {
                        value,
                        font: u16::from(size != 10.0),
                        size,
                        bounds,
                    });
                }
            }
            let fonts = ["CMR10", "CMBX12"].map(String::from).into();
            let layer = TextLayer::new(frakreader_model::PageText {
                squares: Vec::new(),
                fonts,
                chars,
            });
            assert_eq!(lines(&layer)[0].look.size, own, "{size}");
        }
    }

    #[test]
    fn a_strong_number_does_not_need_a_strong_first_word() {
        let bold = |text: &str| begins_strong(&signs(text), Style::Roman);
        assert!(begins_strong(&signs("Red kites"), Style::Bold));
        assert!(bold("SO(3) *red kites|"));
        assert!(!bold("SO(3) *kites|") && !bold("*Kites| are red and blue"));
        assert!(!bold("We have a word and *red kites|"));
        assert!(!bold("SO(3) $x y| *a b|"));
    }

    #[test]
    fn a_long_title_ends_with_its_last_line() {
        const LONG: &str = "*3 Kites and strings and knots and birds and mice and|";
        let titles = |own: &[(&str, f32)]| -> Vec<String> {
            column(own).into_iter().map(|line| line.title).collect()
        };
        let first = "Kites and strings and knots and birds and mice and";
        let whole = |next: &str| format!("{first} {next}");
        assert_eq!(
            titles(&[(LONG, 50.0), ("*red ones|", 50.0)]),
            [whole("red ones")]
        );
        // The text goes on after the title.
        let own = titles(&[(LONG, 50.0), ("*red ones.| We have a word", 50.0)]);
        assert_eq!(own, [whole("red ones")]);
        // Another style, or a number with a point.
        assert_eq!(titles(&[(LONG, 50.0), ("_red ones|", 50.0)])[0], first);
        let own = titles(&[(LONG, 50.0), ("*3.1 Red ones|", 50.0)]);
        assert_eq!(own, [first, "Red ones"]);
        // At most five lines.
        let next = LONG.replace("3 K", "k");
        let mut many = vec![(LONG, 50.0)];
        many.extend([(next.as_str(), 50.0); 5]);
        let long = titles(&many);
        assert!(
            long.is_empty() || long[0].matches("kites").count() < 5,
            "{long:?}"
        );
        // A title below its first word goes on, also where there was room.
        assert_eq!(
            titles(&[("*3 Red kites|", 50.0), ("*and knots|", 60.0)]),
            ["Red kites and knots"]
        );
        assert_eq!(
            titles(&[("*3 Red kites|", 50.0), ("*and knots|", 55.0)])[0],
            "Red kites"
        );
        // The beginning of a paragraph in italics.
        let italic = "_Kites and strings and knots and birds and mice an|";
        let next = "_red kites and blue kites and green kites and more of them|";
        assert!(titles(&[(italic, 65.0), (next, 50.0)]).is_empty());
        // Too far below.
        let mut all = vec![
            (FULL, 50.0, 60.0),
            (LONG, 50.0, 90.0),
            ("*red ones|", 50.0, 114.0),
        ];
        all.push((FULL, 50.0, 150.0));
        assert_eq!(lines(&page(&all))[0].title, first);
        all[2].2 = 108.0;
        assert_eq!(lines(&page(&all))[0].title, whole("red ones"));
    }

    #[test]
    fn a_number_alone_belongs_to_the_title_below_it() {
        let titles = |number: &str, left: f32, below: &str, gap: f32| -> Vec<String> {
            let middle = 195.0 - 2.5 * (below.trim_matches(['*', '|']).len() as f32);
            let all = [
                (FULL, 50.0, 60.0),
                (number, left, 100.0),
                (below, middle, 110.0 + gap),
                (FULL, 50.0, 190.0),
            ];
            let own = lines(&page(&all)).into_iter();
            own.map(|line| format!("{}|{}", line.label, line.title))
                .collect()
        };
        assert_eq!(
            titles("*Chapter 3|", 170.0, "*Red kites|", 14.0),
            ["3|Red kites"]
        );
        assert_eq!(titles("*3|", 192.0, "*Red kites|", 14.0), ["3|Red kites"]);
        assert_eq!(titles("*3|", 192.0, "RED KITES", 14.0), ["3|RED KITES"]);
        // Not in the middle, too far, no title, or a title with its own number.
        assert_eq!(titles("*3|", 50.0, "*Red kites|", 14.0), ["|Red kites"]);
        assert_eq!(titles("*3|", 192.0, "*Red kites|", 31.0), ["|Red kites"]);
        assert!(titles("*3|", 192.0, "Red kites", 14.0).is_empty());
        assert_eq!(titles("*3|", 192.0, "*4 Red kites|", 14.0), ["4|Red kites"]);
    }

    #[test]
    fn lines_set_like_headings_are_not_all_headings() {
        for title in [
            "Red kites",
            "The case of 3 kites",
            "Applications to lemmas",
            "Examples",
            "Theorems on kites",
            "A theorem on red kites",
            "The 3rd kite",
        ] {
            assert_eq!(
                alone(&format!("*{title}|")),
                Some(format!("|{title}")),
                "{title}"
            );
        }
        for title in [
            "Kit",
            "Step 1",
            "Steps",
            "Reformulation 4.13",
            "Setup 3",
            "Kites ⊂ strings",
            "red kites",
            "(red kites)",
            "Department of Kites",
            "Main theorem",
            "Lemma on kites",
            "Red kites;",
            "Theorem 3",
            "Theorem 3 on kites and more",
            "kite@kites.org is mine",
            "Kites at http://kites.org",
        ] {
            assert_eq!(alone(&format!("*{title}|")), None, "{title}");
        }
        // The word of a statement is bold, and what it says is in italics.
        assert_eq!(alone("*Red kites.| _All of them fly|"), None);
        assert_eq!(
            alone("*Red kites.| All of them fly"),
            Some("|Red kites".into())
        );
        assert_eq!(
            alone("*3.1 Red kites.| _All of them fly|"),
            Some("3.1|Red kites".into())
        );
        for word in ["for", "while", "return"] {
            assert_eq!(alone(&format!("*3 {word} red kites|")), None);
        }
    }

    #[test]
    fn results_and_sections_about_them_are_told_apart() {
        let own = |title: &str, runs_in: bool| {
            let mut own = lines(&text(&[FULL, "", "*3.1 Red kites|", "", FULL])).remove(0);
            own.title = title.into();
            own.look.runs_in = runs_in;
            is_title(&own)
        };
        for title in [
            "Examples",
            "Example: Red kites",
            "Remarks",
            "Theorems",
            "Proofs",
        ] {
            assert!(own(title, false) && !own(title, true), "{title}");
        }
        for title in ["Theorem", "Lemma", "Definition", "Claim (red kites)"] {
            assert!(!own(title, false), "{title}");
        }
        let result = |line: &str| lines(&text(&[FULL, "", line, "", FULL]))[0].is_result;
        assert!(result("*3.1 Theorem.| _All of them fly|"));
        assert!(!result("*3.1 Red kites.| _All of them fly|"));
        assert!(!result("*3.1 Examples|"));
    }

    #[test]
    fn a_paragraph_with_a_number_has_no_title() {
        // With a line above it that is not full, and with space or not.
        let goes_on = |line: &str, above: &str| {
            let mut all = vec![FULL, above, line, FULL, FULL];
            if above.is_empty() {
                all.insert(1, FULL);
            }
            let own = lines(&text(&all));
            own.first()
                .map(|own| format!("{}|{}", own.label, own.title))
        };
        let long = "We have a word here, and now more of them for a line.";
        let own = |number: &str| goes_on(&format!("{number} {long}"), "");
        assert_eq!(own("3.1."), Some("3.1|".into()));
        assert_eq!(own("*3.|"), Some("3|".into()));
        assert_eq!(own("3."), None);
        assert_eq!(own("*0.|"), None);
        assert_eq!(own("*A.|"), None);
        let line = format!("3.1. {long}");
        assert_eq!(goes_on(&line, "Kites."), Some("3.1|".into()));
        // In the middle of a paragraph a line begins with a number by chance.
        assert_eq!(goes_on(&line, FULL), None);
        // A line that is not full is a title, and one alone.
        assert_eq!(
            alone("3.1. Kites that are red"),
            Some("3.1|Kites that are red".into())
        );
        let short = goes_on("3.1. Kites that are red", "");
        assert_eq!(short, Some("3.1|Kites that are red".into()));
        // In a paper in which the text is upright, italics are a title.
        assert_eq!(
            alone("3.1. _Red kites.| We have a word"),
            Some("3.1|Red kites".into())
        );
        assert_eq!(alone("*3| red kites that fly"), Some("3|".into()));
    }

    #[test]
    fn titles_are_found_in_the_table_of_contents() {
        let layer = text(&[FULL, "", "*3 Red kites|", "", FULL]);
        let place = lines(&layer)[0].place;
        let contents = |label: &str, title: &str| {
            vec![Contents {
                label: label.into(),
                title: title.into(),
                place,
            }]
        };
        for (label, title, own) in [
            ("3", "Red kites", true),
            ("3", "RED KITES", true),
            ("3", "Red kites and strings", true),
            ("3", "Red", false),
            ("4", "Red kites", false),
            ("3", "Blue kites", false),
        ] {
            assert_eq!(
                is_listed(&contents(label, title), "3", "Red kites"),
                own,
                "{title}"
            );
        }
        assert!(is_listed(
            &contents("3", "Red kites"),
            "3",
            "Red kites and strings"
        ));
        assert!(!is_listed(&contents("3", "Red kites"), "3", "Red"));
        assert!(!is_listed(&[], "3", "Red kites"));
    }

    #[test]
    fn a_title_may_be_one_formula() {
        let own = |text: &str| {
            let signs = signs(text);
            let own = formula(&signs)?;
            Some((string(&signs[..own.signs]), own.runs_in))
        };
        let some = |title: &str, runs_in| Some((title.to_owned(), runs_in));
        assert_eq!(
            own("$O|(p, q) × $Sp|(n). This case"),
            some("O(p, q) × Sp(n)", true)
        );
        assert_eq!(own("$O|(p, q)."), some("O(p, q)", false));
        assert_eq!(own("$O|(2.5) in $Sp|(n). This"), None);
        assert_eq!(own("$O|(2.5) = $x|. This"), some("O(2.5) = x", true));
        assert_eq!(own("$O|(p, q) is this one. We"), None);
        assert_eq!(own("O(p, q). This case"), None);
        assert_eq!(own("$O|(p, q)"), None);
        // "SO", "det" and the like are names in formulas.
        assert_eq!(own("det $x|. This case"), some("det x", true));
    }

    #[test]
    fn small_words_do_not_end_a_title() {
        for (text, title, runs_in) in [
            ("*The| p, q *kites| We have", "The p, q kites", true),
            ("*Kites a| We have", "Kites a", true),
            ("*Kites.| A word", "Kites.", true),
            ("KITES IN GLn", "KITES IN GLn", false),
            ("KITES IN R. We have", "KITES IN R.", true),
            ("KITES: We have", "KITES:", true),
            // One word in between has the style of the text by mistake.
            ("*Red| and *blue kites| We have", "Red and blue kites", true),
        ] {
            assert_eq!(found(text, false), Some((title.into(), runs_in)), "{text}");
        }
    }

    #[test]
    fn what_stands_in_the_table_of_contents_is_no_heading() {
        let layer = text(&[
            FULL,
            "",
            "*1 Red kites|",
            "",
            "*Blue kites|",
            "",
            "*2 Knots|",
            "",
            "*Strings|",
            "",
            FULL,
        ]);
        let all = lines(&layer);
        assert_eq!(all.len(), 4);
        let contents = |line: &Line, column: u8| Contents {
            label: line.label.clone(),
            title: line.title.clone(),
            place: Place {
                column,
                ..line.place
            },
        };
        let with = |listed: &[Contents]| -> Vec<String> {
            let layout = Layout::with_size(&layer, PAGE, None);
            let page = Page {
                rows: &Rows::new(&layout),
                layout: &layout,
                layer: &layer,
                number: 0,
                usual: None,
                contents: listed,
                listed,
            };
            page.find().0.into_iter().map(|line| line.title).collect()
        };
        // What is between its lines belongs to it.
        assert_eq!(
            with(&[contents(&all[0], 0), contents(&all[2], 0)]),
            ["Strings"]
        );
        assert_eq!(
            with(&[contents(&all[2], 0)]),
            ["Red kites", "Blue kites", "Strings"]
        );
        // It is in the other column.
        assert_eq!(with(&[contents(&all[0], 1)]).len(), 4);
    }

    #[test]
    fn captions_and_proofs_are_no_headings() {
        for line in [
            "*Figure 3. Red kites|",
            "*Proof.| We have a word",
            "*Proof of Theorem 3|",
            "*3) =|",
        ] {
            assert_eq!(alone(line), None, "{line}");
        }
    }

    #[test]
    fn words_that_touch_are_told_apart() {
        let layer = |title: &[char]| {
            let mut own = text(&[FULL, "", "", FULL]).page().clone();
            let mut left = 50.0;
            for value in title {
                let wide = if value.is_whitespace() { 0.0 } else { 5.0 };
                let bounds = frakreader_model::Rect {
                    left,
                    top: 90.0,
                    right: left + wide,
                    bottom: 100.0,
                };
                own.chars.push(frakreader_model::Char {
                    value: *value,
                    font: 1,
                    size: 10.0,
                    bounds,
                });
                left += wide;
            }
            TextLayer::new(own)
        };
        let title = |text: &str| {
            lines(&layer(&text.chars().collect::<Vec<_>>()))[0]
                .title
                .clone()
        };
        assert_eq!(title("Red kites"), "Red kites");
        assert_eq!(title("Redkites"), "Redkites");
        // Signs that the font does not explain are left out.
        assert_eq!(title("Red\u{1}k\u{fffd}ites"), "Redkites");
        assert_eq!(title("De\u{fb01}ned kites"), "Defined kites");
    }

    #[test]
    fn a_heading_does_not_stand_in_a_paragraph() {
        let first = |rows: &[(&str, f32)]| {
            let rows: Vec<(&str, f32, f32)> = rows
                .iter()
                .enumerate()
                .map(|(at, (row, left))| (*row, *left, 60.0 + 12.0 * at as f32))
                .collect();
            let own = lines(&page(&rows));
            own.first().map(|own| own.title.clone())
        };
        let after = |above: &str, left: f32| {
            let run = "*Red kites.| We have a word here, and more.";
            first(&[
                (FULL, 50.0),
                (above, 50.0),
                (run, left),
                (FULL, 50.0),
                (FULL, 50.0),
            ])
        };
        let title = Some("Red kites".to_owned());
        // Further right than the text, by 8 points at least, or after a line with 20 points free.
        assert_eq!(after(FULL, 50.0), None);
        assert_eq!(after(FULL, 57.0), None);
        assert_eq!(after(FULL, 59.0), title);
        assert_eq!(after(&FULL[..53], 50.0), title);
        assert_eq!(after(&FULL[..55], 50.0), None);
        // The first line of a page begins a paragraph as well.
        assert_eq!(
            first(&[("*Red kites.| We have a word here.", 50.0), (FULL, 50.0)]),
            title
        );
    }

    #[test]
    fn titles_begin_with_a_capital_and_are_no_sentences() {
        for (line, own) in [
            ("*3.1 red kites|", Some("3.1|red kites")),
            ("3.1 red kites", None),
            ("3.1 Red kites", Some("3.1|Red kites")),
            (
                "*3.1 Red kites. Blue kites|",
                Some("3.1|Red kites. Blue kites"),
            ),
            ("*Red kites. Blue kites|", None),
            ("*3.| Kites that are red", Some("3|")),
            ("*3.| Introduction", Some("3|Introduction")),
            ("*x + y = z + 1|", None),
            ("*3.1 x + y = z + 1|", None),
            ("3 RED KITES", Some("3|RED KITES")),
            ("3 Introduction", Some("3|Introduction")),
            ("References", Some("|References")),
            ("Red kites", None),
        ] {
            assert_eq!(alone(line).as_deref(), own, "{line}");
        }
    }

    #[test]
    fn a_word_with_a_number_may_be_a_part_or_none() {
        for (line, own) in [
            ("*Kapitel 3. Red kites|", "3|Red kites"),
            ("*Sect. 3. Red kites|", "3|Red kites"),
            ("*XII Red kites|", "XII|Red kites"),
            ("*I Red kites|", "I|Red kites"),
            ("*1.2.3.4.5 Red kites|", "1.2.3.4.5|Red kites"),
            ("*A2 = 3 kites|", ""),
            ("*A.2 Red kites|", "A.2|Red kites"),
            ("A.2 Red kites", "A.2|Red kites"),
            ("*3 17 kites|", "|3 17 kites"),
            ("*3 / 7 kites|", "|3 / 7 kites"),
            ("*3 $x* kites are red|", "3|x kites are red"),
        ] {
            let own = (!own.is_empty()).then(|| own.to_owned());
            assert_eq!(alone(line), own, "{line}");
        }
    }

    #[test]
    fn a_line_that_begins_in_a_sentence_is_not_looked_at() {
        let layer = text(&[
            "Red kites",
            "red kites",
            "*red kites|",
            "_red kites|",
            "3 kites",
            "§ red",
            "...",
            FULL,
        ]);
        let layout = Layout::with_size(&layer, PAGE, None);
        let rows = layout.columns.iter().flat_map(|column| &column.rows);
        let own: Vec<bool> = rows.map(|row| is_worth_a_look(row, &layout)).collect();
        assert_eq!(own, [true, false, true, true, true, true, false, true]);
    }

    #[test]
    fn the_next_line_of_a_title_is_set_like_the_first() {
        let title = |first: &str, below: &str, left: f32| {
            let own = column(&[(first, 50.0), (below, left)]);
            own.first().map(|own| own.title.clone()).unwrap_or_default()
        };
        // Capitals go on in capitals.
        let loud = "3 KITES AND STRINGS AND KNOTS AND BIRDS AND MICE AND";
        assert!(title(loud, "STRINGS", 50.0).ends_with("AND STRINGS"));
        assert!(title(loud, "Strings and more", 50.0).ends_with("MICE AND"));
        // In the style of the text only what hangs and is short belongs to the title.
        let plain = "3.1 Kites and strings and knots and birds and mice";
        assert!(title(plain, "and strings", 70.0).ends_with("mice and strings"));
        assert!(!title(plain, "and strings", 50.0).ends_with("mice and strings"));
        // A centred title does not go on at the left.
        let own = column(&[
            ("*Red kites, blue kites, green kites|", 107.0),
            ("*and strings|", 50.0),
        ]);
        assert_eq!(own[0].title, "Red kites, blue kites, green kites");
        assert!(own[0].look.centred);
        // A number with a point begins another heading, and one without may be a part of the title.
        let bold = "*3 Kites and strings and knots and birds and mice and in|";
        assert!(title(bold, "*3 birds|", 50.0).ends_with("in 3 birds"));
        assert!(title(bold, "*3.1 birds|", 50.0).ends_with("and in"));
    }
}
