//! Where proofs are, and what they prove. **A wrong owner is worse than none.**
//!
//! While the pages are read, `find` notes each line in a few words, and where a proof seems to
//! begin. At the end of the paper `resolve` decides where each of them ends and what it proves.

use std::ops::Range;

use frakreader_model::{Aim, Index, Place, Proof, Rect, Size, Thing, ThingKind};

use super::SHOWN;
use super::flow::{Role, Rows};
use super::names::{Class, is_label, name, plain};
use crate::lines::union;
use crate::passage::headings;
use crate::passage::rows::{Layout, Row, Style};
use crate::text::TextLayer;

/// How sure the owner of a proof is, in percent.
mod sure {
    /// The heading names it, or it stands at once before the proof.
    pub const CERTAIN: u8 = 95;
    /// A few words, or a remark, are between them.
    pub const NEAR: u8 = 75;
    /// More than that is between them.
    pub const FAR: u8 = 40;
}

/// So many lines between a result and its proof are hardly more than a remark, or the rest of
/// a statement that goes on after a list.
const FEW: usize = 25;

/// "Proof" in the languages in which papers are found, without accents.
const PROOF: [&str; 8] = [
    "proof",
    "proofs",
    "preuve",
    "demonstration",
    "beweis",
    "dimostrazione",
    "demostracion",
    "demonstracao",
];
/// What may stand before it in a heading that looks like the text around it.
const BEFORE: [&str; 21] = [
    "the",
    "a",
    "an",
    "sketch",
    "outline",
    "idea",
    "of",
    "end",
    "completion",
    "conclusion",
    "continuation",
    "rest",
    "first",
    "second",
    "third",
    "another",
    "alternative",
    "direct",
    "short",
    "simple",
    "new",
];
/// After one of these a heading no longer says what is proved: "Proof of Lemma 2 from Lemma 1".
const NO_LONGER: [&str; 17] = [
    "from", "using", "via", "by", "assuming", "given", "modulo", "implies", "with", "in", "based",
    "and", "when", "if", "that", "after", "under",
];

/// These make a sentence of it.
const VERBS: [&str; 14] = [
    "is", "are", "was", "will", "can", "follows", "uses", "goes", "we", "has", "shows", "gives",
    "works", "requires",
];

/// A line of the text, as far as it matters here.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub place: Place,
    /// The space above it, in sizes of the text more than is usual. Nothing at the top of a
    /// column.
    space: Option<f32>,
    display: bool,
    /// There is a square at its end.
    boxed: bool,
    /// It says that a claim is proved, which may be only a part of the proof.
    claim: bool,
    /// It says that a proof ends here: "as desired."
    ends: bool,
    /// It does not reach the edge of its column.
    short: bool,
    indented: bool,
}

/// Where a proof seems to begin.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// Its line, in the whole paper.
    pub line: usize,
    /// "Proof of Theorem 1.1", as far as it says what is proved.
    heading: Place,
    /// It is the title of a section.
    section: bool,
    what: What,
    /// "Second proof"
    another: bool,
    /// Its heading has a line of its own.
    alone: bool,
}

/// What a heading says about the result.
#[derive(Clone, Debug, PartialEq)]
enum What {
    /// "Proof."
    Nothing,
    /// "Proof of Theorem 1.1": the reference that is there tells which.
    Numbered,
    /// "Proof of the lemma"
    Named(String),
    /// "Proof of the main theorem"
    Main,
    /// "Proof of (ii)", "Proof of necessity"
    Part,
    /// Something that is not understood.
    Unknown,
}

/// What is known of the pages so far.
#[derive(Default)]
pub struct Proofs {
    lines: Vec<Line>,
    starts: Vec<Start>,
}

/// The squares at the end of proofs, as different fonts have them. In the fonts of the AMS
/// they are read as control characters.
fn is_box(value: char, font: &str) -> bool {
    match value {
        '\u{3}' | '\u{4}' => {
            let font = font.to_ascii_uppercase();
            font.contains("MSAM") || font.contains("TXSYA") || font.contains("PXSYA")
        }
        c => "□■∎◻◼▪▫✷⊓⊔❑❒".contains(c),
    }
}

/// A heading of a proof at the beginning of a row.
struct Heading {
    /// So many signs belong to it, and so many of those say what is proved.
    says: usize,
    what: What,
    another: bool,
    /// Nothing else is in the row.
    alone: bool,
}

/// The words of a text with where they begin and end, in signs.
fn words(text: &[char]) -> Vec<(Range<usize>, String)> {
    let mut found: Vec<(Range<usize>, String)> = Vec::new();
    let mut from = None;
    for at in 0..=text.len() {
        let inside = text.get(at).is_some_and(|c| *c != ' ');
        match (from, inside) {
            (None, true) => from = Some(at),
            (Some(start), false) => {
                // "Proof.Let"
                let mark = (start..at).find(|at| matches!(text[*at], '.' | ':'));
                let glued = mark.filter(|mark| {
                    let word: String = text[start..*mark].iter().collect();
                    mark + 1 < at && PROOF.contains(&bare(&word).as_str())
                });
                let middle = glued.map_or(at, |mark| mark + 1);
                found.push((start..middle, text[start..middle].iter().collect()));
                if middle < at {
                    found.push((middle..at, text[middle..at].iter().collect()));
                }
                from = None;
            }
            _ => {}
        }
    }
    found
}

fn bare(word: &str) -> String {
    let word = plain(word);
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
}

/// "Thm.", "Prop." and the like, whose point ends no heading.
fn is_short_form(word: &str) -> bool {
    const SHORT: [&str; 20] = [
        "thm", "thms", "th", "theor", "prop", "props", "propn", "lem", "lems", "lm", "cor",
        "coroll", "def", "defn", "eq", "eqs", "sec", "sect", "no", "conj",
    ];
    SHORT.contains(&bare(word).as_str())
}

/// The signs of a row with their numbers in the text, from its first letter on. In a tight line
/// the spaces are too small to be seen, but the document has them.
fn signs_of(row: &Row, from: usize, layer: &TextLayer) -> (Vec<(char, Style)>, Vec<u32>) {
    let chars = &layer.page().chars;
    let (mut signs, mut at) = (Vec::new(), Vec::new());
    let mut before: Option<usize> = None;
    for (sign, index) in row.text.iter().zip(&row.at).skip(from) {
        let own = *index as usize;
        let between = before.and_then(|before| chars.get(before + 1..own));
        let hidden = between.is_some_and(|all| all.iter().any(|c| c.value == ' '));
        let spaced = signs.last().is_none_or(|(c, _)| *c == ' ');
        if hidden && !spaced && sign.0 != ' ' {
            signs.push((' ', Style::None));
            at.push(*index);
        }
        if sign.0 != ' ' {
            before = Some(own);
        }
        signs.push(*sign);
        at.push(*index);
    }
    (signs, at)
}

/// Reads the heading of a proof at the beginning of a row, or in the title of a section.
fn heading(signs: &[(char, Style)], layout: &Layout, title: bool) -> Option<Heading> {
    let text: Vec<char> = signs.iter().map(|(c, _)| *c).collect();
    let words = words(&text);
    let first = words.iter().take(7);
    let first = first.map(|(_, word)| bare(word)).collect::<Vec<_>>();
    let at = first
        .iter()
        .position(|word| PROOF.contains(&word.as_str()))?;
    if !text.first()?.is_uppercase() {
        return None;
    }
    let before = &first[..at];
    // The letters of a heading are set in another font than the text after it.
    let style = signs.iter().find(|(c, _)| c.is_alphabetic())?.1;
    let apart =
        matches!(style, Style::Bold | Style::Caps) || style == Style::Italic && !layout.italic;
    let other =
        |(c, own): &(char, Style)| c.is_alphabetic() && *own != Style::Math && *own != style;
    let changes = signs.iter().position(other).unwrap_or(signs.len());
    let proof = &words[at];
    if apart && !title && changes < proof.0.end {
        return None;
    }
    let known = before.iter().all(|word| BEFORE.contains(&word.as_str()));
    if !known && (!apart || title || before.len() > 2) {
        return None;
    }
    // Where it ends: at a point or a colon that belongs to no number and no short word.
    let ends = |(range, word): &(Range<usize>, String)| {
        let last = word.trim_end_matches([')', ']', '—', '–']);
        let mark = last.ends_with([':', '.']) || word.ends_with('—');
        mark && !(last.ends_with('.') && is_short_form(last)) || range.end >= changes && apart
    };
    let end = words[at..].iter().position(ends).map(|n| at + n);
    // "Proof: of Theorem 2.", "Proof. (Theorem 2)"
    let goes_on = |end: &usize| {
        let next = words.get(at + 1).map_or("", |(_, word)| word.as_str());
        let after = words
            .get(at + 2)
            .map(|(_, word)| bare(word))
            .unwrap_or_default();
        let in_brackets = next
            .strip_prefix('(')
            .map(|word| word.trim_end_matches(')'));
        *end == at
            && (next == "of"
                || in_brackets.is_some_and(|word| {
                    word == "of" || name(word).class == Class::Result && is_label(&after)
                }))
    };
    let closed =
        |(_, word): &(Range<usize>, String)| word.contains(')') || word.ends_with(['.', ':']);
    let (end, further) = match end.filter(goes_on) {
        Some(_) => {
            // To the number, which nothing may end.
            let near = words.iter().enumerate().skip(at + 2).take(6);
            let number = |word: &str| is_label(word.trim_matches(['(', ')', '.', ':', ',']));
            let mut near = near.filter(|(_, both)| closed(both) || number(&both.1));
            (near.next().map(|(at, _)| at), true)
        }
        None => (end, false),
    };
    let limit = if title {
        words.len()
    } else {
        (at + 14).min(words.len())
    };
    let last = match end {
        Some(end) if end < limit => end,
        // The heading goes on in the next row, or has no point.
        _ if (apart || title) && changes >= text.len() => words.len() - 1,
        _ => return None,
    };
    let style_ends = apart && words[last].0.end >= changes;
    // The word at which the font changes is not part of it any more.
    let last = if style_ends && words[last].0.start >= changes && last > at && !further {
        last - 1
    } else {
        last
    };
    // "Proof of Theorem 1.1 is given" in the font of the text.
    let marked = further || words[last].1.ends_with([':', '.', ')', '—', ']']);
    if !apart && !title && !marked {
        return None;
    }
    // "Proof is by induction", "The proof of Theorem 5 is easy."
    let rest: Vec<String> = words[at + 1..=last]
        .iter()
        .map(|(_, word)| bare(word))
        .collect();
    if rest.iter().any(|word| VERBS.contains(&word.as_str())) {
        return None;
    }
    // In the font of the text it says what is proved, and nothing else.
    let article = before
        .first()
        .is_some_and(|w| ["the", "a", "an"].contains(&w.as_str()));
    let plain_words = |word: &String| {
        name(word).class != Class::Other
            || is_label(word)
            || word.chars().all(|c| !c.is_alphabetic())
            || [
                "of", "the", "and", "main", "claim", "sketch", "to", "result",
            ]
            .contains(&word.as_str())
    };
    if !apart && !title && (article || !rest.iter().all(plain_words)) {
        return None;
    }
    // "Proof of (ii) in Theorem 5" still says it.
    let at_proof = at;
    let goes_on = |at: usize| {
        rest[at] == "in" && what(&rest[..at], &words[at_proof + 1..=at_proof + at]) == What::Part
    };
    let stop = rest
        .iter()
        .enumerate()
        .position(|(at, word)| NO_LONGER.contains(&word.as_str()) && word != "and" && !goes_on(at));
    let stop = stop.map_or(last, |stop| at + stop);
    let said = &rest[..stop - at];
    let what = what(said, &words[at + 1..=stop]);
    // "On proofs.", "4. Proofs": of nothing in particular.
    if first[at] == "proofs" && what == What::Nothing {
        return None;
    }
    Some(Heading {
        says: words[stop].0.end,
        what,
        another: before.iter().any(|word| {
            [
                "second",
                "third",
                "another",
                "alternative",
                "end",
                "completion",
                "conclusion",
                "continuation",
                "rest",
            ]
            .contains(&word.as_str())
        }),
        alone: last + 1 == words.len(),
    })
}

/// What the words after "Proof" say.
fn what(said: &[String], words: &[(Range<usize>, String)]) -> What {
    const EMPTY: [&str; 16] = [
        "",
        "of",
        "the",
        "sketch",
        "outline",
        "idea",
        "continued",
        "cont",
        "for",
        "to",
        "du",
        "de",
        "la",
        "des",
        "von",
        "del",
    ];
    let mut left = said
        .iter()
        .zip(words)
        .filter(|(word, _)| !EMPTY.contains(&word.as_str()))
        .peekable();
    if left.peek().is_none() {
        // "Proof of (∗)"
        let sign = |(_, word): &(Range<usize>, String)| word.contains(['∗', '*', '†']);
        return if words.iter().any(sign) {
            What::Unknown
        } else {
            What::Nothing
        };
    }
    let all: Vec<&str> = left.map(|(word, _)| word.as_str()).collect();
    let is_name = |word: &&str| matches!(name(word).class, Class::Result | Class::Algorithm);
    let has_number = |word: &str| {
        word.contains(|c: char| c.is_ascii_digit())
            || word.len() == 1 && word.chars().all(char::is_alphabetic)
    };
    if let Some(at) = all.iter().position(is_name) {
        if all[at + 1..].iter().any(|word| has_number(word)) {
            return What::Numbered;
        }
        let known = ["main", "our", "this", "paper", "result", all[at]];
        if all.contains(&"main") && all.iter().all(|word| known.contains(word)) {
            return What::Main;
        }
        return if all.len() == 1 {
            What::Named(name(all[at]).means)
        } else {
            What::Unknown
        };
    }
    if all.contains(&"main") && all.len() < 3 {
        return What::Main;
    }
    let part = |word: &&str| {
        matches!(name(word).class, Class::Part)
            || super::names::is_numeral(word)
            || word.len() == 1
            || [
                "necessity",
                "sufficiency",
                "uniqueness",
                "existence",
                "only",
                "direction",
                "converse",
                "first",
                "last",
                "second",
                "part",
                "assertion",
                "statement",
            ]
            .contains(word)
    };
    if all.iter().all(part) {
        return What::Part;
    }
    if all
        .iter()
        .any(|word| word.contains(|c: char| c.is_ascii_digit()))
    {
        return What::Numbered;
    }
    What::Unknown
}

impl Proofs {
    /// Notes the lines of a page. The roles of the rows have to be known.
    pub fn read(&mut self, rows: &Rows<'_>, layout: &Layout, layer: &TextLayer, page: usize) {
        let fonts = &layer.page().fonts;
        let font = |font: u16| fonts.get(usize::from(font)).map_or("", String::as_str);
        let boxes = layer.page().chars.iter();
        let boxes: Vec<Rect> = boxes
            .filter(|c| c.bounds.right > c.bounds.left && is_box(c.value, font(c.font)))
            .map(|c| c.bounds)
            .chain(layer.page().squares.iter().copied())
            .collect();
        let boxed: Vec<usize> = boxes
            .iter()
            .filter_map(|sign| row_of_box(rows, layout, sign))
            .collect();
        let mut before: Option<(u8, &Row)> = None;
        for (number, (column, _, row)) in rows.all.iter().enumerate() {
            if rows.roles[number] != Role::Text {
                continue;
            }
            let of = &layout.columns[usize::from(*column)];
            let above = before.filter(|(own, _)| own == column);
            let space = above.map(|(_, above)| {
                (row.body.top - above.body.bottom - layout.space) / layout.em.max(1.0)
            });
            before = Some((*column, row));
            if let Some(start) = self.start(rows, layout, layer, number, page) {
                self.starts.push(start);
            }
            let text = plain(&row.string());
            // A sentence may begin in the line above.
            let sentence = match above {
                Some((_, above)) => format!("{} {text}", plain(&above.string())),
                None => text.clone(),
            };
            self.lines.push(Line {
                place: rows.place(number, page),
                space,
                display: row.display,
                boxed: boxed.contains(&number),
                claim: text.contains("claim") && !text.starts_with("claim"),
                ends: ends_a_proof(&sentence),
                short: of.edge - row.bounds.right > 2.0 * layout.em,
                indented: row.bounds.left - of.bounds.left > 0.8 * layout.em,
            });
        }
    }

    fn start(
        &self,
        rows: &Rows<'_>,
        layout: &Layout,
        layer: &TextLayer,
        number: usize,
        page: usize,
    ) -> Option<Start> {
        let (_, _, row) = rows.all[number];
        // "3.2. Proof of Theorem 1.1"
        let label = row.text.iter().position(|(c, _)| c.is_alphabetic())?;
        let numbered = label > 0 && row.text[..label].iter().any(|(c, _)| c.is_ascii_digit());
        let titled = numbered && headings::section(row, layout);
        if !titled && label > 1 && !numbered {
            return None;
        }
        let (signs, at) = signs_of(row, label, layer);
        let found = heading(&signs, layout, titled)?;
        let chars = at[..found.says]
            .iter()
            .filter_map(|at| layer.page().chars.get(*at as usize));
        let shown = chars.filter(|c| c.bounds.right > c.bounds.left);
        let area = shown.map(|c| c.bounds).reduce(union)?;
        Some(Start {
            line: self.lines.len(),
            heading: Place {
                area,
                ..rows.place(number, page)
            },
            section: numbered || found.alone && row.size > 1.1 * layout.em,
            what: found.what,
            another: found.another,
            alone: found.alone,
        })
    }

    /// Takes out what is at the edge of a page.
    pub fn retain(&mut self, keep: impl Fn(&Place) -> bool) {
        let lines = &self.lines;
        self.starts.retain(|start| keep(&lines[start.line].place));
    }

    /// The proofs of a paper of which everything else is known.
    pub fn resolve(&self, index: &Index) -> Vec<Proof> {
        Resolver::new(self, index).proofs()
    }
}

/// The row that a square ends: the one beside it, if it is the last sign there, or the one
/// above it, if it stands alone. Many squares are not part of a row, as they are read as
/// control characters.
fn row_of_box(rows: &Rows<'_>, layout: &Layout, sign: &Rect) -> Option<usize> {
    let em = layout.em.max(1.0);
    let middle = (sign.top + sign.bottom) / 2.0;
    let mine = |number: &usize| {
        let (column, _, row) = rows.all[*number];
        let bounds = &layout.columns[usize::from(column)].bounds;
        let within = bounds.left - em < sign.left && sign.right < bounds.right + 2.0 * em;
        within && rows.roles[*number] == Role::Text && row.body.top < sign.bottom
    };
    let own = (0..rows.all.len()).filter(mine);
    let body = |number: &usize| rows.all[*number].2.body;
    let last = own.max_by(|a, b| body(a).top.total_cmp(&body(b).top))?;
    let row = rows.all[last].2;
    if middle > row.bounds.bottom + 1.0 {
        return (sign.top - row.bounds.bottom < 3.0 * em).then_some(last);
    }
    if row.bounds.right > sign.right + 0.5 * em {
        return None;
    }
    // After a space or a sentence. Else it is a sign like others.
    let inside = |(c, _): &&(char, Style)| is_box(*c, "");
    let before = row.text.iter().rev().skip_while(inside).map(|(c, _)| *c);
    let apart = sign.left - row.bounds.right > 0.3 * em;
    let ends = |c: char| c == ' ' || ".,;:)]!?".contains(c);
    (apart || before.clone().next().is_none_or(ends)).then_some(last)
}

/// Whether the last sentence of a text, in small letters, ends a proof: "This completes the
/// proof.", "Lemma 6 is proved.", "as desired."
fn ends_a_proof(text: &str) -> bool {
    let Some(text) = text.trim_end().strip_suffix(['.', '!']) else {
        return false;
    };
    // The point of "Lemma 3.2" is in the middle of a word.
    let last = text.rsplit(". ").next().unwrap_or_default();
    let words = last
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric() && c != '(' && c != ')'));
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let small = |word: &&str| !["now", "thus", "therefore", "hence", "immediately"].contains(word);
    let words: Vec<&str> = words.into_iter().filter(small).collect();
    let bare = |word: &str| word.trim_matches(['(', ')']).to_owned();
    let last: Vec<String> = words
        .iter()
        .rev()
        .take(9)
        .rev()
        .map(|word| bare(word))
        .collect();
    let last: Vec<&str> = last.iter().map(String::as_str).collect();
    let ends = |with: &[&str]| last.ends_with(with);
    const AS: [&str; 7] = [
        "desired", "required", "claimed", "needed", "wanted", "asserted", "stated",
    ];
    if AS.iter().any(|word| ends(&["as", word]))
        || ends(&["we", "are", "done"])
        || ends(&["was", "to", "be", "shown"])
        || ends(&["was", "to", "be", "proved"])
        || ends(&["q.e.d"])
        || ends(&["qed"])
    {
        return true;
    }
    // Takes "the lemma", "lemma 6" or "the proof of lemma 6" from the end.
    let is_name = |word: &str| {
        let known = name(word);
        known.class == Class::Result && known.means != "claim"
            || ["result", "assertion", "statement"].contains(&word)
    };
    let without_object = |words: &[&str]| -> Option<usize> {
        let mut left = words.len();
        let number = |word: &str| is_label(word) && word.contains(|c: char| c.is_ascii_digit());
        let numbered = left > 0 && number(words[left - 1]);
        left -= usize::from(numbered);
        if left > 0 && is_name(words[left - 1]) {
            left -= 1;
            left -= usize::from(left > 0 && words[left - 1] == "main");
            let article = left > 0 && ["the", "our", "this"].contains(&words[left - 1]);
            left -= usize::from(article);
            if !article && !numbered {
                return None;
            }
            if left > 1 && words[left - 1] == "of" && words[left - 2] == "proof" {
                left -= 2;
                left -= usize::from(left > 0 && ["the", "our"].contains(&words[left - 1]));
            }
            return Some(left);
        }
        if !numbered && left > 1 && words[left - 1] == "proof" {
            let article = ["the", "our", "this"].contains(&words[left - 2]);
            return article.then_some(left - 2);
        }
        None
    };
    const DOES: [&str; 8] = [
        "proves",
        "proving",
        "completes",
        "completing",
        "concludes",
        "finishes",
        "establishes",
        "ends",
    ];
    if without_object(&last).is_some_and(|left| left > 0 && DOES.contains(&last[left - 1])) {
        return true;
    }
    // "Lemma 6 is proved", "the lemma follows"
    let is_done = last.len() > 2
        && ["is", "are"].contains(&last[last.len() - 2])
        && [
            "proved",
            "proven",
            "complete",
            "completed",
            "finished",
            "established",
        ]
        .contains(&last[last.len() - 1]);
    let subject = match last.as_slice() {
        [subject @ .., _, _] if is_done => subject,
        [subject @ .., "follows"] => subject,
        _ => return false,
    };
    without_object(subject).is_some()
}

/// A result with the lines of its statement.
struct Stated {
    thing: usize,
    lines: Range<usize>,
}

struct Resolver<'a> {
    lines: &'a [Line],
    starts: &'a [Start],
    index: &'a Index,
    /// In the order of reading.
    results: Vec<Stated>,
    /// The line that each section with a number begins with, its level, and the section.
    sections: Vec<(usize, usize)>,
    /// The bibliography, or the end.
    end: usize,
    /// Proofs end with a square in this paper.
    boxed: bool,
}

/// In the order of reading. Lines beside each other have the same height.
fn is_before(a: &Place, b: &Place) -> bool {
    let order = |place: &Place| (place.page, place.column);
    order(a) < order(b) || order(a) == order(b) && a.area.top < b.area.top - 1.0
}

/// "theorem" for "Main Theorem"
fn means(thing: &Thing) -> String {
    name(thing.name.split(' ').next_back().unwrap_or_default()).means
}

/// "Claim", "Step": what is stated in the middle of a proof.
fn is_inner(thing: &Thing) -> bool {
    let means = means(thing);
    [
        "claim",
        "fact",
        "sublemma",
        "step",
        "case",
        "assertion",
        "observation",
        "lemma",
        "subclaim",
        "property",
    ]
    .contains(&means.as_str())
}

/// "Case 1", "Step 2": in a proof these state nothing, but divide it.
pub fn is_division(thing: &Thing) -> bool {
    ["case", "step"].contains(&means(thing).as_str())
}

/// Whether statements of this kind are seldom proved.
fn is_aside(thing: &Thing) -> bool {
    let means = means(thing);
    [
        "remark",
        "definition",
        "example",
        "notation",
        "convention",
        "question",
        "warning",
        "problem",
        "exercise",
        "conjecture",
        "assumption",
        "condition",
        "hypothesis",
        "setup",
        "note",
        "construction",
        "axiom",
        "algorithm",
    ]
    .contains(&means.as_str())
}

fn level(label: &str) -> usize {
    label.matches('.').count()
}

impl<'a> Resolver<'a> {
    fn new(read: &'a Proofs, index: &'a Index) -> Self {
        let lines = read.lines.as_slice();
        let line_of = |place: &Place| lines.partition_point(|line| is_before(&line.place, place));
        let things = index.things.iter().enumerate();
        let results = things
            .clone()
            .filter(|(_, thing)| thing.kind == ThingKind::Result)
            .map(|(thing, of)| {
                let from = line_of(&of.start);
                // Its last line is the last one that begins above its lower end.
                let end = Place {
                    area: Rect {
                        top: of.end.area.bottom - 2.0,
                        ..of.end.area
                    },
                    ..of.end
                };
                Stated {
                    thing,
                    lines: from..line_of(&end).max(from + 1),
                }
            })
            .collect();
        let sections = things
            .filter(|(_, thing)| thing.kind == ThingKind::Section && !thing.label.is_empty())
            .map(|(_, thing)| (line_of(&thing.start), level(&thing.label)))
            .collect();
        let end = index
            .entries
            .iter()
            .map(|entry| line_of(&entry.start))
            .min();
        let mut resolver = Self {
            lines,
            starts: &read.starts,
            index,
            results,
            sections,
            // There may be an appendix after the bibliography.
            end: end.map_or(lines.len(), |_| lines.len()),
            boxed: false,
        };
        let own = |start: &&Start| !start.section;
        let starts: Vec<&Start> = resolver.starts.iter().filter(own).collect();
        let with = starts.iter().filter(|start| {
            let to = resolver.next_heading(start.line + 1);
            resolver.lines[start.line..to].iter().any(|line| line.boxed)
        });
        resolver.boxed = with.count() * 2 > starts.len();
        resolver
    }

    /// The first line from this one on with which a result, a proof or a section begins.
    fn next_heading(&self, from: usize) -> usize {
        let starts = self.starts.iter().map(|start| start.line);
        let results = self.results.iter().map(|result| result.lines.start);
        let sections = self.sections.iter().map(|(line, _)| *line);
        let all = starts.chain(results).chain(sections);
        let next = all.filter(|line| *line >= from).min();
        next.unwrap_or(self.end).min(self.end)
    }

    fn next_section(&self, from: usize, level: usize) -> usize {
        let mut sections = self.sections.iter();
        let next = sections.find(|(line, own)| *line >= from && *own <= level);
        next.map_or(self.end, |(line, _)| *line).min(self.end)
    }

    fn proofs(&self) -> Vec<Proof> {
        let mut found: Vec<(Proof, bool, Range<usize>)> = Vec::new();
        for (number, start) in self.starts.iter().enumerate() {
            let end = if start.section {
                let own = self.sections.iter().find(|(line, _)| *line == start.line);
                // What only looks like a section is none, or a title without a number.
                let level = own.map_or(usize::MAX, |(_, level)| *level);
                self.next_section(start.line + 1, level)
            } else {
                self.end_of(number, 0)
            };
            let lines = start.line..end.max(start.line + 1);
            let before = found.iter().rev().find(|(_, section, _)| !section);
            let (of, confidence) = self.owners(start, before.map(|(proof, _, own)| (proof, own)));
            let mut last = self.lines[lines.end - 1].place;
            // Not into the next line, as the boxes of large signs do.
            if let Some(next) = self.lines.get(lines.end).map(|next| next.place)
                && (next.page, next.column) == (last.page, last.column)
                && next.area.top > last.area.top
            {
                last.area.bottom = last.area.bottom.min(next.area.top);
            }
            found.push((
                Proof {
                    of,
                    confidence,
                    start: start.heading,
                    end: last,
                    named: start.what == What::Numbered,
                },
                start.section,
                lines,
            ));
        }
        // A section may hold the proof under a heading of its own, after some preparations.
        let inner: Vec<(usize, Vec<usize>)> = found
            .iter()
            .filter(|(_, section, _)| !section)
            .map(|(proof, _, lines)| (lines.start, proof.of.clone()))
            .collect();
        found.retain_mut(|(proof, section, lines)| {
            let has_own = |thing: &usize| {
                let mut inner = inner.iter();
                inner.any(|(line, of)| lines.contains(line) && of.contains(thing))
            };
            if !*section || !proof.of.iter().any(has_own) {
                return true;
            }
            // "Proof of Theorems 3 and 5" is that of the ones without a proof of their own.
            proof.of.retain(|thing| !has_own(thing));
            proof.named = false;
            !proof.of.is_empty()
        });
        found.into_iter().map(|(proof, ..)| proof).collect()
    }

    /// The line after the last one of a proof.
    fn end_of(&self, number: usize, depth: usize) -> usize {
        let start = &self.starts[number];
        let limit = self.next_section(start.line + 1, usize::MAX);
        // Where it ends if there is no square: before the first thing that is not part of it.
        let mut suspect: Option<usize> = None;
        let mut at = start.line;
        while at < limit {
            let result = self.results.iter().find(|result| result.lines.start == at);
            if let Some(result) = result.filter(|_| at > start.line) {
                let thing = &self.index.things[result.thing];
                if is_division(thing) && !self.lines[at].boxed {
                    at += 1;
                    continue;
                }
                suspect = suspect.or(Some(at));
                if !is_inner(thing) {
                    break;
                }
                at = result.lines.end.max(at + 1);
                continue;
            }
            let inner = self.starts.iter().position(|start| start.line == at);
            if let Some(inner) = inner.filter(|_| at > start.line) {
                suspect = suspect.or(Some(at));
                if depth > 3 || self.starts[inner].section {
                    break;
                }
                at = self.end_of(inner, depth + 1).max(at + 1);
                continue;
            }
            if self.lines[at].boxed && !self.is_of_claim(start, at, limit) {
                return at + 1;
            }
            at += 1;
        }
        let limit = suspect.unwrap_or(limit).min(limit);
        self.without_square(start, limit)
    }

    /// Whether the square in this line ends the proof of a claim, and not the whole one: it
    /// says so, and there is another one before anything else begins.
    fn is_of_claim(&self, start: &Start, at: usize, limit: usize) -> bool {
        // "Proof of the claim" is all about it.
        if at == start.line || start.what == What::Named("claim".into()) {
            return false;
        }
        let near = &self.lines[(at - 1).max(start.line + 1)..=at];
        let next = self.next_heading(at + 1).min(limit);
        near.iter().any(|line| line.claim) && self.lines[at + 1..next].iter().any(|l| l.boxed)
    }

    /// Where a proof ends that has no square: with words that say so, or where there is more
    /// space than between two paragraphs.
    fn without_square(&self, start: &Start, limit: usize) -> usize {
        let from = start.line;
        for at in from..limit {
            let next = self.lines[..limit].get(at + 1);
            let last =
                |next: Option<&Line>| self.lines[at].short || next.is_none_or(|next| next.indented);
            if self.lines[at].ends && last(next) {
                return at + 1;
            }
            let Some(next) = next else { break };
            let text = !next.display && !self.lines[at].display;
            // Far more is the room for a picture.
            if text
                && next.space.is_some_and(|space| (0.5..4.0).contains(&space))
                && (at > from || !start.alone)
            {
                return at + 1;
            }
        }
        limit
    }

    /// The results that a reference in the heading names, or nothing.
    fn owners(&self, start: &Start, before: Option<(&Proof, &Range<usize>)>) -> (Vec<usize>, u8) {
        match &start.what {
            What::Numbered => named(self.index, &start.heading),
            What::Main => self.main(start),
            What::Named(means) => self.last_of(means, start, before),
            What::Nothing | What::Part => self.above(start, before),
            What::Unknown => (Vec::new(), 0),
        }
    }

    /// The only result that is called the main one, or else the only theorem.
    fn main(&self, start: &Start) -> (Vec<usize>, u8) {
        let only = |fits: &dyn Fn(&Thing) -> bool| {
            let mut all = self
                .results
                .iter()
                .filter(|r| fits(&self.index.things[r.thing]));
            all.next().filter(|_| all.next().is_none())
        };
        if let Some(main) = only(&|thing| plain(&thing.name).contains("main")) {
            return (vec![main.thing], sure::CERTAIN);
        }
        match only(&|thing| means(thing) == "theorem") {
            Some(theorem) if theorem.lines.start < start.line => (vec![theorem.thing], sure::NEAR),
            _ => (Vec::new(), 0),
        }
    }

    /// "Proof of the lemma": the last one before it that has no proof yet.
    fn last_of(
        &self,
        means: &str,
        start: &Start,
        before: Option<(&Proof, &Range<usize>)>,
    ) -> (Vec<usize>, u8) {
        let nothing = (Vec::new(), 0);
        let same = |result: &&Stated| self::means(&self.index.things[result.thing]) == means;
        let mut all = self.results.iter().rev().filter(same);
        let Some(last) = all.find(|result| result.lines.start < start.line) else {
            return nothing;
        };
        // Nothing but it may be before this.
        let (of, sure) = self.above(start, before);
        if of == [last.thing] {
            return (of, sure);
        }
        let first = last.lines.end;
        let next = self.starts.iter().find(|other| other.line >= first);
        let own = next.filter(|other| {
            let between = self
                .results
                .iter()
                .any(|r| (first..other.line).contains(&r.lines.start));
            other.line < start.line && !between
        });
        match own {
            Some(_) => nothing,
            None => (vec![last.thing], sure::NEAR),
        }
    }

    /// The result that stands before a proof.
    fn above(&self, start: &Start, before: Option<(&Proof, &Range<usize>)>) -> (Vec<usize>, u8) {
        let nothing = (Vec::new(), 0);
        let above = self.results.iter().enumerate().rev();
        let mut above = above.filter(|(_, result)| result.lines.start < start.line);
        let Some((number, result)) = above.next() else {
            return nothing;
        };
        // One proof after the other.
        if let Some((proof, lines)) = before.filter(|(_, own)| own.start >= result.lines.start) {
            let follows = start.line.saturating_sub(lines.end) < FEW;
            let goes_on = start.another || start.what == What::Part;
            return if goes_on && follows && !lines.contains(&start.line) {
                (proof.of.clone(), proof.confidence.min(sure::NEAR))
            } else {
                nothing
            };
        }
        let from = result.lines.end;
        if self
            .sections
            .iter()
            .any(|(line, _)| (from..start.line).contains(line))
        {
            return nothing;
        }
        let between = start.line.saturating_sub(from);
        let sure = match between {
            0 => sure::CERTAIN,
            n if n <= FEW => sure::NEAR,
            _ => sure::FAR,
        };
        let thing = &self.index.things[result.thing];
        if !is_aside(thing) {
            return (vec![result.thing], sure);
        }
        // "Theorem 1. … Remark 2. … Proof." is a proof of the theorem, if that is near.
        let other = number.checked_sub(1).map(|other| &self.results[other]);
        let proved = |other: &&Stated| {
            let near = result.lines.start.saturating_sub(other.lines.end) <= 1;
            let mut starts = self.starts.iter();
            let own = starts.any(|s| (other.lines.start..start.line).contains(&s.line));
            near && !own && !is_aside(&self.index.things[other.thing])
        };
        match other.filter(proved) {
            Some(other) => (vec![other.thing], sure::NEAR),
            None => (vec![result.thing], sure.min(sure::NEAR)),
        }
    }
}

/// The last line of a proof that begins with this one, by the same rules as for all others. `pages` are
/// read from the one it begins on, up to the one with the next thing of which the index knows. Nothing
/// if there is no such line.
pub fn where_it_ends(
    index: &Index,
    at: &Place,
    pages: &[(usize, TextLayer, Size)],
) -> Option<Place> {
    let mut read = Proofs::default();
    for (page, layer, size) in pages {
        let layout = Layout::new(layer, *size);
        read.read(&Rows::new(&layout), &layout, layer, *page);
    }
    let same = |line: &Line| {
        let (own, wanted) = (&line.place, at);
        let middle = (wanted.area.top + wanted.area.bottom) / 2.0;
        (own.page, own.column) == (wanted.page, wanted.column)
            && (own.area.top - 1.0..own.area.bottom + 1.0).contains(&middle)
    };
    let line = read.lines.iter().position(same)?;
    let number = read.starts.partition_point(|start| start.line < line);
    if read
        .starts
        .get(number)
        .is_none_or(|start| start.line != line)
    {
        let start = Start {
            line,
            heading: *at,
            section: false,
            what: What::Nothing,
            another: false,
            alone: false,
        };
        read.starts.insert(number, start);
    }
    let mut resolver = Resolver::new(&read, index);
    // Only what is on these pages can end it.
    let here = |thing: usize| {
        let start = index.things[thing].start.page;
        pages.iter().any(|(page, ..)| *page == start)
    };
    resolver.results.retain(|result| here(result.thing));
    let end = resolver.end_of(number, 0).max(line + 1);
    Some(read.lines[end - 1].place)
}

/// The results that the heading of a proof names. Nothing if one of its references is doubtful
/// or leads somewhere else.
pub fn named(index: &Index, heading: &Place) -> (Vec<usize>, u8) {
    let inside = |area: &Rect| {
        let own = &heading.area;
        let (x, y) = (
            (area.left + area.right) / 2.0,
            (area.top + area.bottom) / 2.0,
        );
        (own.left..own.right + 1.0).contains(&x) && (own.top - 1.0..own.bottom + 1.0).contains(&y)
    };
    let mut of = Vec::new();
    let mut sure = sure::CERTAIN;
    // They are in the order of reading.
    let page = |mention: &frakreader_model::Mention| mention.places.first().map_or(0, |p| p.page);
    let from = index.mentions.partition_point(|m| page(m) < heading.page);
    let here = index.mentions[from..].iter();
    for mention in here.take_while(|mention| page(mention) == heading.page) {
        if !mention
            .places
            .first()
            .is_some_and(|place| inside(&place.area))
        {
            continue;
        }
        let Some(Aim::Thing(thing)) = mention.aim.as_ref().filter(|_| mention.confidence >= SHOWN)
        else {
            return (Vec::new(), 0);
        };
        let thing = match index.things[*thing].inside {
            Some(result) => result,
            None => *thing,
        };
        if index.things[thing].kind != ThingKind::Result {
            return (Vec::new(), 0);
        }
        if !of.contains(&thing) {
            of.push(thing);
        }
        sure = sure.min(mention.confidence);
    }
    if of.is_empty() { (of, 0) } else { (of, sure) }
}

#[cfg(test)]
mod tests;
