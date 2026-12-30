//! How results, sections, captions and entries of a bibliography begin.

use super::Kind;
use super::rows::{Layout, Row, Style};

/// In small letters, without the "s" of the plural.
const RESULTS: [&str; 28] = [
    "theorem",
    "lemma",
    "proposition",
    "corollary",
    "definition",
    "remark",
    "example",
    "conjecture",
    "claim",
    "fact",
    "assumption",
    "condition",
    "observation",
    "notation",
    "question",
    "hypothesis",
    "hypothese",
    "problem",
    "property",
    "exercise",
    "algorithm",
    "convention",
    "sublemma",
    "axiom",
    "scholium",
    "criterion",
    "warning",
    "corollarie",
];

/// Splits off a label such as "3.1", "A.2", "IV" or "(H1)".
fn label(text: &str) -> Option<(&str, &str)> {
    let end = text.find([' ', ':', ',']).unwrap_or(text.len());
    let word = text[..end].trim_end_matches('.');
    let inner = word.trim_start_matches('(').trim_end_matches(')');
    let numeral = inner.chars().all(|c| "IVXL".contains(c));
    let short = inner.chars().count() <= 8;
    let known = |c: char| c.is_ascii_alphanumeric() || ".-–'′*∗".contains(c);
    let digit = inner.contains(|c: char| c.is_ascii_digit());
    let letter = inner.chars().count() == 1 && inner.chars().all(|c| c.is_ascii_uppercase());
    let fits =
        !inner.is_empty() && short && inner.chars().all(known) && (digit || letter || numeral);
    fits.then(|| text.split_at(word.len()))
}

fn is_strong(style: Style) -> bool {
    matches!(style, Style::Bold | Style::Caps)
}

/// The style of the first letters.
fn lead(row: &Row) -> Style {
    let mut letters = row.text.iter().filter(|(c, _)| c.is_alphabetic());
    letters.next().map_or(Style::None, |(_, style)| *style)
}

/// If a result starts here, what it is called: "Theorem 2.1". Within running text a
/// reference can be at the start of a line, so there (`strict`) it must be set apart.
pub fn result(row: &Row, layout: &Layout, strict: bool) -> Option<String> {
    if is_proof(row) {
        return None;
    }
    let text = row.string();
    let style = lead(row);
    let apart = is_strong(style) || style == Style::Italic && !layout.italic;
    if strict && !apart {
        return None;
    }
    // "2.1 Theorem." as well.
    let numbered = label(&text)
        .filter(|_| text.starts_with(|c: char| c.is_ascii_digit()))
        .map(|(number, rest)| (number, rest.trim_start_matches(['.', ' '])));
    let words = numbered.map_or(text.as_str(), |(_, rest)| rest);

    // The font of small capitals may have them as small letters: "theorem 4.7."
    let small_letters = style == Style::Caps && words.starts_with(char::is_lowercase);
    let mut at = 0;
    let mut known = false;
    // Up to three words, as in "Main Theorem". After a number only one.
    let most = if numbered.is_some() { 1 } else { 3 };
    for _ in 0..most {
        let word = &words[at..];
        let end = word
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(word.len());
        if end < 3 || !small_letters && !word.starts_with(char::is_uppercase) {
            break;
        }
        let small = word[..end].to_lowercase();
        let single = small.strip_suffix('s').unwrap_or(&small);
        known = RESULTS.contains(&small.as_str()) || RESULTS.contains(&single);
        at += end;
        if known || !words[at..].starts_with(' ') {
            break;
        }
        if label(&words[at + 1..]).is_some() {
            break;
        }
        at += 1;
    }
    let written = words[..at].trim_end();
    if written.is_empty() {
        return None;
    }
    let rest = &words[written.len()..];
    let name = capitalised(written);
    let ends = |rest: &str| {
        let rest = rest.trim_start();
        rest.is_empty() || rest.starts_with(['.', ':', '(', '[', '—', '–'])
    };
    if let Some((number, _)) = numbered {
        // "2 Notation and results" is the title of a section.
        let known = known && ends(rest);
        return (known && apart).then(|| format!("{name} {number}"));
    }
    let labelled = rest.strip_prefix(' ').and_then(label);
    match labelled {
        Some((number, after)) if known => {
            // Statements are often in italics too, and may start with a reference.
            let sure = !strict || is_strong(style) && !small_letters || ends(after);
            sure.then(|| format!("{name} {number}"))
        }
        // A name of the author's own, such as "Setup 3."
        Some((number, after))
            if is_strong(style) && ends(after) && !all_strong(row) && !small_letters =>
        {
            Some(format!("{name} {number}"))
        }
        Some(_) => None,
        None => (known && apart && ends(rest) && !rest.is_empty()).then_some(name),
    }
}

/// Small capitals are read as capitals, or as small letters.
fn capitalised(name: &str) -> String {
    if name.starts_with(char::is_uppercase) && name.chars().any(char::is_lowercase) {
        return name.to_owned();
    }
    let words = name.split(' ').map(|word| {
        let mut chars = word.chars();
        let first = chars.next().map(|c| c.to_uppercase().to_string());
        first.unwrap_or_default() + &chars.as_str().to_lowercase()
    });
    words.collect::<Vec<_>>().join(" ")
}

fn all_strong(row: &Row) -> bool {
    let letters = row.letters;
    letters.strong > 2 && letters.roman + letters.italic == 0
}

/// Whether a row is the title of a section: all of it strong or larger, or a number and
/// then strong words, as where the text goes on in the same line.
pub fn section(row: &Row, layout: &Layout) -> bool {
    let text = row.string();
    // The letters of a scan have all kinds of sizes.
    let larger = if layout.scan { 1.5 } else { 1.1 };
    let larger = row.size > larger * layout.em && row.letters.all() > 2;
    if row.number.is_some() || row.cells.len() > 3 {
        return false;
    }
    // "9. An Example: SU(1,1)" has as many signs as letters.
    if row.display && !larger {
        let number =
            label(&text).filter(|(number, _)| number.starts_with(|c: char| c.is_ascii_digit()));
        let Some((_, title)) = number else {
            return false;
        };
        let at = text.chars().count() - title.trim_start_matches(['.', ' ']).chars().count();
        let word = row.text[at..].iter().take_while(|(c, _)| c.is_alphabetic());
        let strong = word.clone().all(|(_, style)| is_strong(*style));
        return strong && word.count() > 1;
    }
    if is_appendix(row, &text) {
        return true;
    }
    // "Theorem 3." on a line of its own.
    let is_result = result(row, layout, true).is_some();
    let (number, title) = match label(&text) {
        Some((number, rest)) => (Some(number), rest.trim_start_matches('.').trim_start()),
        None => (None, text.as_str()),
    };
    let capital = title.starts_with(char::is_uppercase);
    if larger || !is_result && (all_strong(row) || in_capitals(title, number.is_some())) {
        return row.wordy() > 0.4 && (capital || number.is_some() || larger);
    }
    let Some(number) = number.filter(|_| capital && !is_result) else {
        return false;
    };
    let at = text.chars().count() - title.chars().count();
    let first = row.text.get(at).map(|(_, style)| *style);
    let numeric = number.starts_with(|c: char| c.is_ascii_digit());
    // "A. Degrees", all of it in italics.
    let letters = row.letters;
    let italic = letters.italic > 2 && letters.roman + letters.strong == 0 && !layout.italic;
    if numeric && number.matches('.').count() > 1 && has_italic_title(&row.text[at..]) {
        return true;
    }
    // A part of a statement goes on in the next row, or is a sentence.
    let edges = layout.columns.iter().map(|column| column.edge);
    let full = edges
        .into_iter()
        .any(|edge| (edge - row.bounds.right).abs() < 2.0 * layout.em);
    let sentence = text.ends_with(['.', ',', ';', ':']) || full;
    numeric && first.is_some_and(is_strong)
        || italic && !sentence && text[number.len()..].starts_with('.')
}

/// "Appendix A. Some proofs", of which only the title is strong.
fn is_appendix(row: &Row, text: &str) -> bool {
    let labelled = text.strip_prefix("Appendix ").and_then(label);
    let Some((_, title)) = labelled else {
        return false;
    };
    let title = title.trim_start_matches(['.', ':', ' ']);
    let at = text.chars().count() - title.chars().count();
    title.starts_with(char::is_uppercase)
        && row.text.get(at).is_some_and(|(_, style)| is_strong(*style))
}

/// Whether a title in italics is at the beginning of a line that goes on in roman letters:
/// "2.1.5. Red kites. For each". A statement in italics has no such end.
fn has_italic_title(text: &[(char, Style)]) -> bool {
    let first = text
        .first()
        .is_some_and(|(_, style)| *style == Style::Italic);
    // The point that ends it, and not that of "St. Petersburg".
    let ends = |at: usize| {
        let next = text[at + 1..].iter().find(|(c, _)| *c != ' ');
        text[at].0 == '.' && next.is_none_or(|(_, style)| *style != Style::Italic)
    };
    let Some(end) = (0..text.len().min(100)).find(|at| ends(*at)) else {
        return false;
    };
    let mut letters = text[..end].iter().filter(|(c, _)| c.is_alphabetic());
    first
        && letters.clone().count() > 2
        && letters.all(|(_, style)| matches!(style, Style::Italic | Style::Math))
}

/// Whether a title is written in capitals, as by programs that only imitate small ones.
fn in_capitals(title: &str, numbered: bool) -> bool {
    let letters = || title.chars().filter(|c| c.is_alphabetic());
    letters().count() >= if numbered { 4 } else { 8 }
        && letters().filter(|c| c.is_uppercase()).count() * 10 > letters().count() * 9
}

/// Whether a proof starts here.
pub fn is_proof(row: &Row) -> bool {
    let text = row.string();
    let Some(rest) = text
        .strip_prefix("Proof")
        .or_else(|| text.strip_prefix("PROOF"))
    else {
        return false;
    };
    let apart = matches!(lead(row), Style::Bold | Style::Caps | Style::Italic);
    rest.starts_with(['.', ':']) || apart && (rest.is_empty() || rest.starts_with([' ', '(']))
}

/// Whether an entry of a list starts here: "(i)", "2.", "a)" or a sign.
pub fn is_item(row: &Row) -> bool {
    let text = row.string();
    let word = text.split(' ').next().unwrap_or_default();
    if matches!(
        word,
        "•" | "–" | "—" | "∗" | "*" | "◦" | "·" | "▶" | "⋄" | "−" | "-"
    ) {
        return true;
    }
    let inner = word.trim_start_matches('(');
    let Some(inner) = inner.strip_suffix([')', '.', ':']) else {
        return false;
    };
    let inner = inner.trim_end_matches(')');
    let numeral = inner.chars().all(|c| "ivx".contains(c));
    let length = inner.chars().count();
    (1..=5).contains(&length)
        && inner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '\'' || c == '′')
        && (length == 1 || numeral || inner.contains(|c: char| c.is_ascii_digit()))
}

/// Whether this can be the first entry of a list.
pub fn starts_list(row: &Row) -> bool {
    let text = row.string();
    let word = text.split(' ').next().unwrap_or_default();
    let mut inner = word.chars().filter(|c| c.is_alphanumeric());
    match (inner.next(), inner.next()) {
        (Some(c), None) => matches!(c, 'i' | 'a' | 'A' | 'I' | '1' | '0'),
        (None, _) => true,
        // "(A1)", "(ii)" after an entry that was not seen.
        (Some(c), Some(_)) => c.is_alphabetic(),
    }
}

pub struct Caption {
    pub kind: Kind,
    /// "Figure 3"
    pub title: String,
}

/// Whether the caption of a figure or a table starts here.
pub fn caption(row: &Row) -> Option<Caption> {
    let text = row.string();
    let end = text.find([' ', '.'])?;
    let name = &text[..end];
    let kind = match name.to_lowercase().as_str() {
        "figure" | "fig" => Kind::Figure,
        "table" => Kind::Table,
        _ => return None,
    };
    let rest = text[end..].trim_start_matches(['.', ' ']);
    let (number, after) = label(rest)?;
    let marked = after.is_empty() || after.starts_with(['.', ':', '—', '–']);
    // "Figure 3 shows" begins a sentence.
    let apart = !matches!(lead(row), Style::Roman);
    let title = after.trim_start().starts_with(char::is_uppercase);
    let fits = name.starts_with(char::is_uppercase) && (marked || apart || title);
    fits.then(|| Caption {
        kind,
        title: format!("{name} {number}"),
    })
}

/// The label of an entry in a bibliography.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    /// "[12]" or "12."
    pub text: String,
}

impl Label {
    pub fn is_bracketed(&self) -> bool {
        self.text.starts_with('[')
    }

    pub fn is_like(&self, other: &Self) -> bool {
        self.is_bracketed() == other.is_bracketed()
    }
}

pub fn entry(row: &Row) -> Option<Label> {
    let text = row.string();
    if text.starts_with('[') {
        let end = text.find(']')?;
        let inner = &text[1..end];
        let short = (1..=24).contains(&inner.chars().count());
        return short.then(|| Label {
            text: text[..=end].to_owned(),
        });
    }
    let end = text.find(|c: char| !c.is_ascii_digit())?;
    ((1..=3).contains(&end) && text[end..].starts_with(". ")).then(|| Label {
        text: text[..=end].to_owned(),
    })
}

pub fn is_bibliography(row: &Row) -> bool {
    let text = row.string().to_lowercase();
    let title = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
    matches!(
        title,
        "references" | "bibliography" | "literature" | "literature cited"
    )
}

/// Whether it has a year, or a name with an initial, as an entry without a label does.
pub fn looks_like_entry(row: &Row) -> bool {
    has_authors(&row.string())
}

/// The same for the text of a row, without its label.
pub fn has_authors(text: &str) -> bool {
    let initial = |pair: &[&str]| {
        let mut chars = pair[0].chars();
        let single = chars.next().is_some_and(char::is_uppercase) && chars.next() == Some('.');
        single && pair[1].starts_with(char::is_uppercase)
    };
    let words: Vec<&str> = text.split(' ').collect();
    let year = |word: &&str| {
        let digits: String = word.chars().filter(char::is_ascii_digit).collect();
        digits.len() == 4 && (digits.starts_with("19") || digits.starts_with("20"))
    };
    let names = text.contains(',') || text.contains(" and ");
    let starts = words.windows(2).next().is_some_and(initial);
    text.starts_with(char::is_uppercase)
        && (starts || names && (words.windows(2).any(initial) || words.iter().any(year)))
}
