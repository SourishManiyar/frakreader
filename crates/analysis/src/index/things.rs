//! What a reference can point to, as the rows of one page show it: results, formulas,
//! sections, figures and tables. Which of them are what they seem is decided once the whole
//! paper has been read (`resolve`).

use std::collections::HashSet;

use frakreader_model::{Place, Rect, ThingKind};

use super::flow::{Role, Rows};
use super::names::{Class, Name, is_label, is_numeral, name, plain, same_label};
use super::outline::Section;
use crate::lines::union;
use crate::passage::Kind;
use crate::passage::headings;
use crate::passage::rows::{Layout, Row, Style};
use crate::text::TextLayer;

/// So many letters say whether two results are the same.
const OPENING: usize = 24;

/// Something that may be what references point to.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub kind: ThingKind,
    pub name: Option<Name>,
    /// As it is written: "Theorem"
    pub written: String,
    pub label: String,
    pub title: String,
    pub start: Place,
    /// See [`frakreader_model::Thing::free`]. It is filled in once the page has been read.
    pub free: f32,
    /// How much speaks for it. What begins like a result in the same font as the text may
    /// only be a sentence.
    pub strength: Strength,
    /// The number comes before the name, or in brackets: "2.1 Theorem", "Theorem (2.1)".
    pub number_first: bool,
    /// Its name and number alone, as "Theorem 3.2" in the line it begins with.
    pub heading: Rect,
    /// The first letters after that, to tell whether two results are the same.
    pub opening: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    /// A sentence with a number in front: "(28) The numbers are positive."
    Faint,
    /// It looks like the text around it.
    Weak,
    /// It looks like the text, but begins a paragraph.
    Likely,
    Clear,
    /// A section that is in the outline of the paper.
    Outlined,
}

/// A line of a table of contents.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub label: String,
    pub title: String,
    pub place: Place,
}

/// Splits "Theorem 2.1" into its name and its label.
fn split(title: &str) -> (&str, String) {
    if let Some((name, label)) = title.rsplit_once(' ') {
        let label = label.trim_start_matches('(').trim_end_matches([')', '.']);
        let digit = label.contains(|c: char| c.is_ascii_digit());
        if digit || is_label(label) {
            return (name, label.into());
        }
    }
    (title, String::new())
}

/// What is written in brackets after the number: "Zorn" in "Lemma 2.1 (Zorn). Let".
fn title_after(rest: &str) -> String {
    let rest = rest.trim_start_matches(['.', ' ', ')']);
    let Some(inner) = rest.strip_prefix('(') else {
        return String::new();
    };
    let mut depth = 1;
    for (at, c) in inner.char_indices().take(120) {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            // "Theorem 5 (i) Every" begins a list.
            let title = inner[..at].trim();
            let is_item = title.chars().count() == 1 || is_numeral(title);
            return if is_item { String::new() } else { title.into() };
        }
    }
    String::new()
}

/// How many signs of a row its heading has: "Theorem 3.2".
fn heading_length(row: &Row, label: &str) -> usize {
    let text: Vec<char> = row.text.iter().map(|(c, _)| *c).collect();
    let label: Vec<char> = label.chars().collect();
    if label.is_empty() {
        let end = text.iter().position(|c| !c.is_alphabetic() && *c != ' ');
        return end.unwrap_or(text.len()).min(40);
    }
    let at = text
        .windows(label.len())
        .take(60)
        .position(|part| part == label);
    at.map_or(0, |at| at + label.len())
}

/// A paragraph begins here: further right than the lines around it, or after a space or a
/// line that is not full.
fn starts_paragraph(rows: &Rows<'_>, layout: &Layout, number: usize) -> bool {
    let (column, index, row) = rows.all[number];
    let of = &layout.columns[usize::from(column)];
    let em = layout.em;
    let Some(before) = index.checked_sub(1).map(|i| &of.rows[i]) else {
        return true;
    };
    before.display
        || of.edge - before.bounds.right > 2.0 * em
        || row.body.top - before.body.bottom > layout.space + 0.35 * em
        || row.bounds.left - before.bounds.left > 0.8 * em
}

/// "Theorem 3.2. Let", in the same font as everything else. A sentence that begins with a
/// reference goes on with a verb: "Theorem 3.2 shows".
fn weak_result(row: &Row) -> Option<(String, String)> {
    let text = row.string();
    let end = text.find(|c: char| !c.is_alphabetic())?;
    let word = &text[..end];
    let known = name(word);
    let named = matches!(known.class, Class::Result | Class::Algorithm);
    if !named || known.plural || !word.starts_with(char::is_uppercase) {
        return None;
    }
    let rest = text[end..].trim_start_matches(['.', ' ']);
    let stop = rest.find([' ', ':']).unwrap_or(rest.len());
    let label = rest[..stop]
        .trim_start_matches('(')
        .trim_end_matches(['.', ')']);
    let next = rest[stop..].trim_start_matches([':', ' ']).chars().next();
    // "Theorem 3.2 Let" and "Theorem 3.2 (Zorn)" as well, but not "Theorem 3.2 [12]".
    let goes_on = next.is_none_or(|c| c.is_uppercase() || c == '(');
    let marked = rest[..stop].ends_with('.') || rest[stop..].starts_with(':');
    let goes_on = goes_on || marked && next == Some('[');
    (is_label(label) && goes_on && (marked || next.is_some()))
        .then(|| (word.to_owned(), label.to_owned()))
}

/// Splits a row that ends in the number of a page, as a table of contents does: number, title, page.
fn contents(row: &Row) -> Option<(String, String, u32)> {
    let text = row.string();
    let (rest, last) = text.rsplit_once(' ')?;
    let number = last.trim_start_matches('.');
    if !(1..4).contains(&number.len()) || !number.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let dots = rest.contains(". . .") || rest.contains("....") || last.starts_with("..");
    let apart = row.cells.len() > 1
        && row
            .cells
            .last()
            .is_some_and(|(from, to)| to - from < (number.len() as f32 + 1.0) * row.size);
    // A table has more columns, and formulas instead of words.
    let is_table = !dots && row.cells.len() > 3;
    let word = rest
        .split(|c: char| !c.is_alphabetic())
        .any(|word| word.chars().count() > 2);
    if !dots && !apart || is_table || !word {
        return None;
    }
    let rest = rest.trim_end_matches(['.', ' ']);
    let (label, title) = section_label(rest);
    title
        .contains(|c: char| c.is_alphabetic())
        .then(|| (label, title, number.parse().unwrap_or(0)))
}

/// "(ii) every walk ends", a part of a list. Those with numbers are looked for with the
/// formulas.
fn item(row: &Row) -> Option<String> {
    let text = row.string();
    let (label, rest) = text.strip_prefix('(')?.split_once(')')?;
    let letters = label.trim_end_matches(['\'', '′']);
    let one = letters.len() == 1 && letters.starts_with(|c: char| c.is_ascii_lowercase());
    let roman = letters.len() < 6 && letters.chars().all(|c| "ivx".contains(c));
    let listed = (one || roman) && !letters.is_empty() && rest.starts_with(' ');
    listed.then(|| label.to_owned())
}

/// Whether a number is one of several that are noted beside a formula, as reasons for it:
/// "(5.2), (4.1)", or a list at the end of a line: "(5.2) & (4.1)".
fn is_one_of_several(row: &Row, length: usize) -> bool {
    let whole = row.text.len().saturating_sub(length);
    let before: String = row.text[..whole].iter().map(|(c, _)| *c).collect();
    let before = before.trim_end();
    let joints = [",", "&", "–", "-", " and", " or"];
    let word = joints
        .iter()
        .find_map(|joint| before.strip_suffix(joint))
        .map(str::trim_end);
    let word = word.and_then(|before| before.rsplit(' ').next());
    word.is_some_and(is_number)
}

/// Whether a number at the beginning of a line belongs to the sentence before or after it:
/// "(3.2) and also", "(3.2) implies".
fn is_in_sentence(row: &Row) -> bool {
    const WORDS: [&str; 25] = [
        "and", "or", "implies", "imply", "follows", "holds", "hold", "is", "are", "gives", "shows",
        "yields", "to", "becomes", "says", "means", "has", "can", "equals", "reduces", "reads",
        "states", "tells", "applies", "defines",
    ];
    let text = row.string();
    let after = text.strip_prefix('(').and_then(|text| text.split_once(')'));
    // A word alone may stand between two diagrams that have this number.
    let word = after.and_then(|(_, rest)| rest.trim_start().split_once([' ', ',']));
    word.is_some_and(|(word, _)| WORDS.contains(&word))
}

/// The number of a formula with little space beside it: "(2) x = y". It may also be part of a
/// list. Gives the signs of the row that belong to it as well.
fn close_number(
    row: &Row,
    layout: &Layout,
    column: u8,
) -> Option<(String, std::ops::Range<usize>, Strength)> {
    let text = row.string();
    let (whole, column) = (row.text.len(), &layout.columns[usize::from(column)]);
    let inner = |word: &str| word[1..word.len() - 1].to_owned();
    let length = |word: &str| word.chars().count();
    let first = text.find(')').map(|end| &text[..=end]);
    let first = first.filter(|word| is_number(word) && whole > length(word) + 1);
    if let Some(word) = first {
        let strength = if row.display {
            Strength::Weak
        } else {
            Strength::Faint
        };
        return Some((inner(word), 0..length(word), strength));
    }
    if !row.display && row.wordy() > 0.5 {
        return None;
    }
    let last = text
        .rsplit(' ')
        .next()
        .filter(|word| is_number(word) && whole > length(word) + 1);
    // "and (3.3)" at the end of a line is a reference.
    let after_word = |word: &str| {
        let rest: Vec<(char, Style)> = row.text[..whole - length(word)].to_vec();
        let letters = rest.iter().rev().skip_while(|(c, _)| *c == ' ');
        letters
            .take_while(|(c, style)| c.is_alphabetic() && *style != Style::Math)
            .count()
            > 1
    };
    let last = last.filter(|word| !after_word(word) && !is_one_of_several(row, length(word)));
    let at_edge = (row.bounds.right - column.edge).abs() < 0.3 * layout.em
        || (row.bounds.right - column.bounds.right).abs() < 0.3 * layout.em;
    last.filter(|_| at_edge)
        .map(|word| (inner(word), whole - length(word)..whole, Strength::Weak))
}

/// The number of a formula as it is written.
fn number_of(row: &Row) -> &str {
    row.number.as_deref().unwrap_or("(")
}

/// "(2)" or "(2.1)"
fn is_number(word: &str) -> bool {
    let inner = word
        .strip_prefix('(')
        .and_then(|word| word.strip_suffix(')'));
    inner.is_some_and(|inner| is_label(inner) && inner.contains(|c: char| c.is_ascii_digit()))
}

/// Splits "3.1. Random walks" into its number and its title. "Appendix A: Proofs" as well.
fn section_label(text: &str) -> (String, String) {
    let bare = text.trim_start_matches(['§', ' ']);
    let (word, rest) = bare.split_once(' ').unwrap_or((bare, ""));
    if name(word.trim_end_matches('.')).class == Class::Section && word.len() > 2 {
        let (label, title) = rest.split_once(' ').unwrap_or((rest, ""));
        let label = label.trim_end_matches(['.', ':', ',']);
        if is_label(label) {
            return (
                label.into(),
                title
                    .trim_start_matches(['.', ':', '-', '–', '—', ' '])
                    .into(),
            );
        }
        return (String::new(), bare.into());
    }
    let label = word.trim_end_matches(['.', ')', ':']);
    // "Q8 and others" has no number.
    let sign = label.split('.').next().is_some_and(|first| {
        first.len() > 1 && first.starts_with(|c: char| c.is_ascii_uppercase()) && !is_numeral(first)
    });
    // "A new result" is a title.
    let sure = !sign
        && (label.contains(|c: char| c.is_ascii_digit())
            || word.len() > label.len()
            || label.len() > 1);
    if is_label(label) && sure {
        (label.into(), rest.trim().into())
    } else if word.len() == 1 && is_label(word) && rest.starts_with(char::is_uppercase) {
        // "A Colours", an appendix. Whether it comes after the sections is asked later.
        (word.into(), rest.trim().into())
    } else {
        (String::new(), bare.into())
    }
}

/// What the rows of a page show.
#[derive(Default)]
pub struct Page {
    pub drafts: Vec<Draft>,
    pub items: Vec<super::resolve::Item>,
    pub contents: Vec<Contents>,
}

pub fn find(rows: &mut Rows<'_>, layout: &Layout, layer: &TextLayer, page: usize) -> Page {
    let mut found = Page::default();
    let lines: Vec<Option<(String, String, u32)>> = rows
        .all
        .iter()
        .zip(&rows.roles)
        .map(|((.., row), role)| {
            if *role == Role::Text {
                contents(row)
            } else {
                None
            }
        })
        .collect();
    // One such line may be anything. The pages of several grow, as the numbers in a table do not.
    let near = |at: usize| {
        let from = at.saturating_sub(4);
        let near = lines[from..(at + 5).min(lines.len())].iter().flatten();
        let pages: Vec<u32> = near.map(|(.., page)| *page).collect();
        let back = pages.windows(2).filter(|two| two[1] < two[0]).count();
        pages.len() >= 3 && back * 4 < pages.len() && pages.iter().max() > pages.iter().min()
    };
    let listed: Vec<bool> = (0..lines.len())
        .map(|at| lines[at].is_some() && near(at))
        .collect();
    for number in 0..rows.all.len() {
        if rows.roles[number] != Role::Text {
            continue;
        }
        let (column, _, row) = rows.all[number];
        let place = rows.place(number, page);
        if listed[number]
            && let Some((label, title, _)) = lines[number].clone()
        {
            found.contents.push(Contents {
                label,
                title,
                place,
            });
            continue;
        }
        found.items.extend(item(row).map(|label| (label, place)));
        let alone = |label: &String| !is_one_of_several(row, label.chars().count());
        let numbers = !is_in_sentence(row);
        if let Some(label) = row.number.as_ref().filter(|label| numbers && alone(label)) {
            let label = same_label(label.trim_start_matches('(').trim_end_matches(')'));
            let whole = row.text.len();
            let length = label.chars().count() + 2;
            let at_start = row.string().starts_with(number_of(row));
            rows.taken[number] = if at_start {
                0..length
            } else {
                whole.saturating_sub(length)..whole
            };
            found.drafts.push(Draft {
                kind: ThingKind::Equation,
                name: None,
                written: String::new(),
                label,
                title: String::new(),
                start: place,
                free: f32::INFINITY,
                strength: Strength::Clear,
                number_first: false,
                heading: place.area,
                opening: String::new(),
            });
            continue;
        }
        let close = close_number(row, layout, column);
        // "(A1) Every kite is red." is an assumption.
        let close = close.filter(|(label, _, strength)| {
            *strength > Strength::Faint || !label.starts_with(|c: char| c.is_ascii_uppercase())
        });
        if numbers && let Some((label, taken, strength)) = close {
            found.drafts.push(Draft {
                kind: ThingKind::Equation,
                name: None,
                written: String::new(),
                label,
                title: String::new(),
                start: place,
                free: f32::INFINITY,
                strength,
                number_first: false,
                heading: place.area,
                opening: String::new(),
            });
            if strength > Strength::Faint {
                rows.taken[number] = taken;
                continue;
            }
        }
        // "5.1." above a formula.
        let next = rows.all.get(number + 1).filter(|(.., next)| next.display);
        let text = row.string();
        let first = text.split(' ').next().unwrap_or_default();
        if let Some(label) = first.strip_suffix('.').filter(|label| label.contains('.'))
            && (row.display && first.len() < text.len() || next.is_some() && first == text)
            && is_label(label)
            && label.starts_with(|c: char| c.is_ascii_digit())
        {
            found.drafts.push(Draft {
                kind: ThingKind::Equation,
                name: None,
                written: String::new(),
                label: label.into(),
                title: String::new(),
                start: place,
                free: f32::INFINITY,
                strength: Strength::Clear,
                number_first: false,
                heading: place.area,
                opening: String::new(),
            });
            rows.taken[number] = 0..first.chars().count();
            continue;
        }
        if let Some(second) = second_caption(row, place) {
            found.drafts.push(second);
        }
        if let Some(mut draft) = heading(rows, layout, number, place) {
            let signs = row.at.iter().take(heading_length(row, &draft.label));
            let chars = signs.filter_map(|at| layer.page().chars.get(*at as usize));
            let shown = chars
                .filter(|c| c.bounds.right > c.bounds.left)
                .map(|c| c.bounds);
            draft.heading = shown.reduce(union).unwrap_or(place.area);
            let rest = row.text.iter().skip(heading_length(row, &draft.label));
            let letters = rest.map(|(c, _)| *c).filter(|c| c.is_alphanumeric());
            draft.opening = plain(&letters.take(OPENING).collect::<String>());
            // "4. Proof of Theorem 1.2" refers to something else.
            let named = draft.kind != ThingKind::Section || !draft.label.is_empty();
            // What only may be a heading may be a reference as well.
            if named && draft.strength == Strength::Clear {
                rows.taken[number] = 0..heading_length(row, &draft.label);
            }
            found.drafts.push(draft);
        }
    }
    found
}

fn heading(rows: &Rows<'_>, layout: &Layout, number: usize, place: Place) -> Option<Draft> {
    let (.., row) = rows.all[number];
    let text = row.string();
    let draft = |kind, written: &str, label: String, title: String, strength| Draft {
        kind,
        name: Some(name(written.split(' ').next_back().unwrap_or_default())),
        written: written.into(),
        label,
        title,
        start: place,
        free: f32::INFINITY,
        strength,
        number_first: text.starts_with(|c: char| c.is_ascii_digit() || c == '(')
            || text
                .split(' ')
                .nth(1)
                .is_some_and(|word| word.starts_with('(')),
        heading: place.area,
        opening: String::new(),
    };
    if let Some(caption) = headings::caption(row) {
        let (written, label) = split(&caption.title);
        let title = text.split_once(&label).map_or("", |(_, rest)| rest);
        let title = title.trim_start_matches(['.', ':', '-', '–', '—', ' ']);
        let kind = match caption.kind {
            Kind::Table => ThingKind::Table,
            _ => ThingKind::Figure,
        };
        // "Figure 6. The" may also be the end of a sentence.
        let alone = title.is_empty() && row.string().split(' ').count() < 3;
        let strength = if alone || starts_paragraph(rows, layout, number) {
            Strength::Clear
        } else {
            Strength::Weak
        };
        return Some(draft(kind, written, label, title.into(), strength));
    }
    if let Some(title) = headings::result(row, layout, true) {
        let (written, label) = split(&title);
        let after = text.split_once(&label).map_or("", |(_, rest)| rest);
        let after = if label.is_empty() {
            text.get(written.len()..).unwrap_or_default()
        } else {
            after
        };
        let known = name(written.split(' ').next_back().unwrap_or_default());
        let kind = match known.class {
            Class::Algorithm => ThingKind::Algorithm,
            Class::Section | Class::Figure | Class::Table => return None,
            _ => ThingKind::Result,
        };
        return Some(draft(
            kind,
            written,
            label,
            title_after(after),
            Strength::Clear,
        ));
    }
    if let Some((written, label)) = weak_result(row) {
        let strength = if starts_paragraph(rows, layout, number) {
            Strength::Likely
        } else {
            Strength::Weak
        };
        let after = text.split_once(&label).map_or("", |(_, rest)| rest);
        return Some(draft(
            ThingKind::Result,
            &written,
            label,
            title_after(after),
            strength,
        ));
    }
    if let Some((label, strength)) = lettered(row)
        && starts_paragraph(rows, layout, number)
    {
        return Some(draft(ThingKind::Result, "", label, String::new(), strength));
    }
    if headings::section(row, layout) && !headings::is_proof(row) {
        let (label, title) = section_label(&text);
        let written = if text.trim_start().to_lowercase().starts_with("app") {
            "Appendix"
        } else {
            "Section"
        };
        // A title may be followed by text in the same line, but so is a part of a list.
        let edge = layout.columns[usize::from(rows.all[number].0)].edge;
        let strength = if edge - row.bounds.right > 2.0 * layout.em || row.size > 1.1 * layout.em {
            Strength::Clear
        } else {
            Strength::Likely
        };
        return Some(draft(ThingKind::Section, written, label, title, strength));
    }
    None
}

/// "A1 Every kite is red.", with a bold label, or "(H2) Every kite is red.": an assumption
/// that has no other name.
fn lettered(row: &Row) -> Option<(String, Strength)> {
    let text = row.string();
    let (word, rest) = text.split_once(' ')?;
    let inner = word
        .strip_prefix('(')
        .and_then(|word| word.strip_suffix(')'));
    let label = inner.unwrap_or(word).trim_end_matches(['.', ':']);
    let number = label.strip_prefix(|c: char| c.is_ascii_uppercase())?;
    let fits = (1..3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit());
    let bold = |(_, style): &(char, Style)| *style == Style::Bold;
    let strong = row.text.iter().take(word.chars().count()).all(bold);
    // All of it in bold is a title.
    let goes_on = row
        .text
        .iter()
        .skip(word.chars().count() + 1)
        .any(|sign| !bold(sign));
    if !fits || rest.is_empty() || !goes_on || inner.is_none() && !strong || row.display {
        return None;
    }
    let sentence = rest.starts_with(char::is_uppercase) && !is_in_sentence(row);
    let strength = if strong {
        Strength::Clear
    } else {
        Strength::Likely
    };
    (strong || sentence).then(|| (label.to_owned(), strength))
}

/// Two captions beside each other are in one row: "Figure 1: Cats Table 1: Dogs".
fn second_caption(row: &Row, place: Place) -> Option<Draft> {
    headings::caption(row).filter(|_| row.cells.len() > 1)?;
    let text = row.string();
    let mut words = text.split(' ').skip(2).peekable();
    while let Some(word) = words.next() {
        let known = name(word);
        let kind = match known.class {
            Class::Figure => ThingKind::Figure,
            Class::Table => ThingKind::Table,
            _ => continue,
        };
        let label = words.peek().and_then(|next| next.strip_suffix(':'));
        if let Some(label) = label.filter(|label| is_label(label))
            && word.starts_with(char::is_uppercase)
        {
            return Some(Draft {
                kind,
                name: Some(known),
                written: word.into(),
                label: label.into(),
                title: words.skip(1).collect::<Vec<_>>().join(" "),
                start: place,
                free: f32::INFINITY,
                strength: Strength::Clear,
                number_first: false,
                heading: place.area,
                opening: String::new(),
            });
        }
    }
    None
}

/// Gives the sections what is known of them once the whole paper has been read: the title without
/// the text after it, and those that were not found by their own line. What seemed to be a section and
/// is not in the outline is none, so that both say the same: a part of a list, or "A. Nobody" who
/// wrote the paper. Only "2.3. Let x be" may still be meant by a reference to 2.3.
pub fn add_sections(
    drafts: &mut Vec<Draft>,
    ends: &mut Vec<Option<Place>>,
    sections: Vec<Section>,
) {
    let outlined: HashSet<String> = sections.iter().map(|own| own.label.clone()).collect();
    for section in sections {
        let Section {
            label,
            title,
            place,
            is_appendix,
        } = section;
        let written = if is_appendix { "Appendix" } else { "Section" };
        let same = |draft: &Draft| {
            (draft.start.page, draft.start.column) == (place.page, place.column)
                && draft.start.area.top < place.area.bottom
                && draft.start.area.bottom > place.area.top
        };
        if let Some(draft) = drafts
            .iter_mut()
            .find(|draft| draft.kind == ThingKind::Section && same(draft))
        {
            draft.title = title;
            draft.label = label;
            draft.strength = Strength::Outlined;
            continue;
        }
        let at = drafts.partition_point(|draft| draft.start.is_before(&place));
        let draft = Draft {
            kind: ThingKind::Section,
            name: Some(name(written)),
            written: written.into(),
            label,
            title,
            start: place,
            free: f32::INFINITY,
            strength: Strength::Outlined,
            number_first: true,
            heading: place.area,
            opening: String::new(),
        };
        drafts.insert(at, draft);
        ends.insert(at, None);
    }
    let is_paragraph = |label: &str| {
        let digit = |c: char| c.is_ascii_digit();
        label.split_once('.').is_some_and(|(first, rest)| {
            rest.starts_with(digit) && (first.len() == 1 || first.starts_with(digit))
        })
    };
    let keep: Vec<bool> = drafts
        .iter()
        .map(|draft| {
            draft.kind != ThingKind::Section
                || draft.label.is_empty()
                || draft.strength == Strength::Outlined
                || is_paragraph(&draft.label) && !outlined.contains(&draft.label)
        })
        .collect();
    let mut kept = keep.iter();
    drafts.retain(|_| *kept.next().unwrap_or(&true));
    let mut kept = keep.iter();
    ends.retain(|_| *kept.next().unwrap_or(&true));
}

/// Whether the bibliography begins after this row.
pub fn is_bibliography(row: &Row) -> bool {
    let text = plain(&row.string());
    let title = text.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
    let title = title.trim_end_matches(['.', ':', ' ']);
    [
        "references",
        "bibliography",
        "literature",
        "literature cited",
        "reference",
        "bibliographie",
        "literatur",
        "literaturverzeichnis",
        "referencias",
        "bibliografia",
        "riferimenti bibliografici",
        "works cited",
        "references cited",
        "selected references",
        "selected bibliography",
        "references and notes",
        "r e f e r e n c e s",
    ]
    .contains(&title)
}

#[cfg(test)]
mod tests;
