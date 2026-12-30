//! The entries of the bibliography, with and without labels.

use frakreader_model::{Entry, Place};

use super::cited::cited;
use super::flow::{Letter, Role, Rows};
use super::mentions::is_year;
use super::names::plain;
use super::things::is_bibliography;
use super::web::{self, What};
use crate::passage::rows::{Column, Layout, Row};
use crate::passage::{Begun, headings, usual_indent};

/// Entries are not longer than this many rows.
const MOST_ROWS: usize = 25;

/// How entries begin, taken from the first one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marks {
    /// "\[12\]", "\[Ath1\]"
    Brackets,
    /// "12."
    Points,
    /// "(12)"
    Round,
    /// "12" alone, also raised.
    Bare,
    /// Nothing but the names of the authors.
    Names,
}

/// An entry that is being read.
#[derive(Clone, Debug)]
struct Draft {
    label: String,
    start: Place,
    free: f32,
    end: Place,
    /// How it is set, if it has a label, and the lower end of its last line.
    begun: Option<Begun>,
    bottom: f32,
    rows: usize,
    /// The number of its first letter among the letters of the bibliography on its page.
    letters: Vec<Letter>,
}

/// Reads the bibliography, page after page.
#[derive(Default)]
pub struct Bibliography {
    /// It has begun, and not ended.
    open: bool,
    /// A figure or a table stands between the entries.
    paused: bool,
    marks: Option<Marks>,
    entries: Vec<Draft>,
    /// How far the last entry with a number began from the left side of its column.
    inset: f32,
    /// How far right of its label an entry goes on, as was usual in the last column that says it.
    indent: Option<f32>,
    /// The entry that each row of the page belongs to.
    owners: Vec<(u32, usize)>,
}

/// A row begins less than this many sizes of the font away from another one, if both begin
/// an entry.
const ALIGNED: f32 = 1.2;
/// So many entries may be missing between two others, as their labels could not be read.
const GAP: usize = 3;

fn number(label: &str) -> Option<usize> {
    label.parse().ok()
}

impl Bibliography {
    /// Finds the rows of the page that are part of it, and marks them.
    pub fn read(&mut self, rows: &mut Rows<'_>, layout: &Layout, page: usize) {
        self.owners.clear();
        for index in 0..rows.all.len() {
            if rows.roles[index] != Role::Text {
                continue;
            }
            let (column, at, row) = rows.all[index];
            let column = &layout.columns[usize::from(column)];
            if is_bibliography(row) && !row.display {
                // A title in the table of contents is followed by other titles. At the end of
                // a page nothing follows.
                let mut next = rows.all[index + 1..].iter().take(3).peekable();
                let is_entry = |row: &Row| label(row).is_some() || headings::looks_like_entry(row);
                if next.peek().is_none() || next.any(|(.., row)| is_entry(row)) {
                    self.open = true;
                    self.marks = None;
                    rows.roles[index] = Role::Text;
                    continue;
                }
            }
            if !self.open {
                // One without a title: "[1]", "[2]" and "[3]" at the beginning of lines.
                let Some(marks) = begins_list(rows, index) else {
                    continue;
                };
                if marks != Marks::Brackets && !self.entries.is_empty() {
                    continue;
                }
                self.open = true;
                self.marks = Some(marks);
            }
            if self.ends(row, layout) {
                self.open = false;
                continue;
            }
            let place = rows.place(index, page);
            self.paused |= headings::caption(row).is_some();
            let label = if self.paused && label(row).is_none() && self.marks != Some(Marks::Names) {
                None
            } else {
                self.starts_entry(row, column, at, layout)
            };
            self.paused &= label.is_none();
            if self.paused {
                continue;
            }
            // What stands below an entry without being a part of it is no text of the paper either.
            let belongs = label.is_some() || self.goes_on(row, column, at, &place, layout);
            if let Some(label) = label {
                let (start, free) = rows.start(index, page, false);
                let begun = self.begun(row, column, layout);
                self.entries.push(Draft {
                    label,
                    start,
                    free,
                    end: place,
                    begun,
                    bottom: 0.0,
                    rows: 0,
                    letters: Vec::new(),
                });
            }
            let number = self.entries.len();
            let Some(entry) = self.entries.last_mut() else {
                continue;
            };
            entry.rows += 1;
            if entry.rows > MOST_ROWS {
                self.open = false;
                continue;
            }
            rows.roles[index] = Role::Listed;
            if !belongs {
                continue;
            }
            entry.end = place;
            entry.bottom = row.body.bottom;
            if let Some(begun) = &mut entry.begun {
                begun.add(column, row, layout.em);
            }
            self.owners.push((index as u32, number - 1));
        }
    }

    /// How the entry that begins with this row is set, if it has a label.
    fn begun(&mut self, row: &Row, column: &Column, layout: &Layout) -> Option<Begun> {
        let marks = self.marks.filter(|marks| *marks != Marks::Names)?;
        let is_labelled = |row: &Row| label(row).is_some_and(|(own, _)| own == marks);
        self.indent = usual_indent(layout, column, is_labelled).or(self.indent);
        Some(Begun::new(column, row, self.indent, layout.em))
    }

    /// Whether a row without a label belongs to the last entry. What comes after the bibliography does
    /// not, such as the addresses of the authors, nor what stands at the top of the next page.
    fn goes_on(
        &self,
        row: &Row,
        column: &Column,
        at: usize,
        place: &Place,
        layout: &Layout,
    ) -> bool {
        let Some(entry) = self.entries.last() else {
            return true;
        };
        let same = (entry.end.page, entry.end.column) == (place.page, place.column);
        let space = same.then_some(row.body.top - entry.bottom);
        let begun = entry.begun.as_ref();
        // Only a running head may come before the rest of an entry.
        begun.is_none_or(|begun| (same || at < 2) && begun.goes_on(layout, column, row, space))
    }

    /// Takes the text of the rows that were marked.
    pub fn take(&mut self, listed: &[Letter]) {
        let mut now = None;
        for letter in listed {
            if letter.row == u32::MAX {
                continue;
            }
            if now.is_none_or(|(row, _)| row != letter.row) {
                now = self
                    .owners
                    .binary_search_by_key(&letter.row, |(row, _)| *row)
                    .ok()
                    .map(|at| self.owners[at]);
            }
            if let Some((_, entry)) = now {
                let letters = &mut self.entries[entry].letters;
                // It may go on in the next column or on the next page.
                if letters.last().is_some_and(|last| {
                    last.is_ink() && (last.page, last.column) != (letter.page, letter.column)
                }) {
                    letters.push(Letter {
                        c: ' ',
                        ..Letter::BREAK
                    });
                }
                letters.push(*letter);
            }
        }
    }

    /// Whether something else begins here, such as an appendix.
    fn ends(&self, row: &Row, layout: &Layout) -> bool {
        if self.entries.is_empty() || label(row).is_some() || headings::caption(row).is_some() {
            return false;
        }
        let text = row.string();
        let small = plain(&text);
        let title = ["appendix", "appendice", "acknowledg", "figure captions"];
        let known = title.iter().any(|title| small.starts_with(title));
        let numbered = text.starts_with(|c: char| c.is_ascii_digit());
        // The rows of a table may be large, and begin with a number.
        let mut words = text.split(|c: char| !c.is_alphabetic());
        let titled = words.any(|word| word.chars().count() > 3);
        headings::section(row, layout)
            && (known || titled && (row.size > 1.1 * layout.em || numbered))
            || headings::result(row, layout, true).is_some_and(|title| title.contains(' '))
    }

    /// The label of the entry that starts with this row, or an empty one.
    fn starts_entry(
        &mut self,
        row: &Row,
        column: &Column,
        at: usize,
        layout: &Layout,
    ) -> Option<String> {
        let label = label(row);
        let marks = match (self.marks, &label) {
            (Some(marks), _) => marks,
            (None, Some((marks, _))) => *marks,
            // A few words may stand before the first entry.
            (None, None) => {
                let next = column.rows[at + 1..].iter().take(5).filter_map(self::label);
                if next.into_iter().any(|(_, label)| label == "1") {
                    return None;
                }
                Marks::Names
            }
        };
        self.marks = Some(marks);
        let em = layout.em;
        let inset = row.bounds.left - column.bounds.left;
        match marks {
            Marks::Brackets => label
                .filter(|(own, _)| *own == marks)
                .map(|(_, label)| label),
            Marks::Points | Marks::Round | Marks::Bare => {
                let (_, label) = label.filter(|(own, _)| *own == marks)?;
                // "12. Math. Ann." may begin a line as well.
                let last = self.entries.last().and_then(|entry| number(&entry.label));
                let own = number(&label);
                let next = match (last, own) {
                    (Some(last), Some(own)) => {
                        let aligned = (inset - self.inset).abs() < ALIGNED * em;
                        own == last + 1
                            || (last + 1..=last + GAP).contains(&own) && aligned && is_entry(row)
                    }
                    _ => marks == Marks::Points || label == "1",
                };
                if next {
                    self.inset = inset;
                }
                next.then_some(label)
            }
            Marks::Names => {
                let first = self.entries.last().is_none_or(|entry| entry.rows == 0);
                let before = at.checked_sub(1).map(|at| &column.rows[at]);
                let space = before.map(|before| row.body.top - before.body.bottom);
                let hangs = crate::passage::hangs(column, em);
                let starts = if hangs {
                    inset < 0.4 * em
                } else {
                    // Where many entries are one line long, the usual space is that between
                    // entries.
                    let least = least_space(column, em);
                    let usual = layout.space.min(least + 0.25 * em);
                    let apart = space.is_some_and(|space| space > usual + 0.25 * em);
                    let short = before.is_none_or(|b| column.edge - b.bounds.right > 2.0 * em);
                    let further = inset > 0.8 * em;
                    (apart || short || further) && headings::looks_like_entry(row)
                };
                (first || starts).then(String::new)
            }
        }
    }

    /// The entries, with what their text says about where they can be read.
    pub fn finish(self) -> Vec<Entry> {
        let mut before = String::new();
        let entries = self.entries.into_iter().map(|draft| {
            let cited = cited(&draft.letters, &draft.label, &before);
            before.clone_from(&cited.authors);
            let mut arxiv = None;
            let mut doi = None;
            for printed in web::find(&draft.letters) {
                match printed.what {
                    What::Arxiv(number) => arxiv = arxiv.or(Some(number)),
                    What::Doi(number) => doi = doi.or(Some(number)),
                    What::Page(address) => {
                        // "http://arxiv.org/abs/math/0309285"
                        let known = address.split_once("arxiv.org/abs/");
                        arxiv = arxiv.or(known.map(|(_, number)| number.to_owned()));
                    }
                }
            }
            let text = super::flow::string(&draft.letters);
            let text = text.trim();
            let text = match draft.label.is_empty() {
                true => text,
                false => {
                    let bare = text.trim_start_matches(['[', '(', ' ']);
                    let bare = bare.strip_prefix(draft.label.as_str()).unwrap_or(bare);
                    bare.trim_start_matches([']', ')', '.', ' '])
                }
            };
            Entry {
                text: text.split_whitespace().collect::<Vec<_>>().join(" "),
                label: draft.label,
                arxiv,
                doi,
                authors: cited.authors,
                title: cited.title,
                start: draft.start,
                free: draft.free,
                end: draft.end,
            }
        });
        entries.collect()
    }
}

/// The label at the beginning of a row: "[12]", "12.", "(12)", or "12" before a name.
fn label(row: &Row) -> Option<(Marks, String)> {
    if let Some(label) = headings::entry(row) {
        let marks = if label.is_bracketed() {
            Marks::Brackets
        } else {
            Marks::Points
        };
        let bare = label.text.trim_start_matches('[');
        return Some((marks, bare.trim_end_matches([']', '.']).trim().into()));
    }
    let text = row.string();
    let (marks, bare) = match text.strip_prefix('(') {
        Some(bare) => (Marks::Round, bare),
        None => (Marks::Bare, text.as_str()),
    };
    let end = bare.find(|c: char| !c.is_ascii_digit())?;
    let rest = match marks {
        Marks::Round => bare[end..].strip_prefix(')')?,
        _ => &bare[end..],
    };
    // Sections and parts of lists begin with a number, too.
    let fits = (1..=3).contains(&end) && headings::has_authors(rest.trim_start());
    fits.then(|| (marks, bare[..end].to_owned()))
}

/// The space between the two lines of a column that are closest to each other.
fn least_space(column: &Column, em: f32) -> f32 {
    let pairs = column.rows.windows(2);
    let spaces = pairs.map(|pair| pair[1].body.top - pair[0].body.bottom);
    // Parts of formulas reach into other lines.
    let spaces = spaces.filter(|space| *space > -0.2 * em);
    spaces.fold(f32::INFINITY, f32::min)
}

/// Whether a row looks like an entry after its label.
fn is_entry(row: &Row) -> bool {
    let text = row.string();
    let label = |c: char| c.is_ascii_digit() || "[]().\u{20}".contains(c);
    headings::has_authors(text.trim_start_matches(label))
}

/// Whether a list with labels begins here, one after the other: "[1]", "[2]", "[3]".
fn begins_list(rows: &Rows<'_>, index: usize) -> Option<Marks> {
    /// So many labels in order are enough.
    const ENOUGH: usize = 3;
    let labelled = |row: &Row, wanted: usize| {
        let (marks, label) = label(row)?;
        // Claims are numbered as well, but do not begin with names.
        let fits = marks == Marks::Brackets || is_entry(row);
        (number(&label) == Some(wanted) && fits).then_some(marks)
    };
    let (.., row) = rows.all[index];
    let marks = labelled(row, 1)?;
    let mut wanted = 2;
    for (.., row) in rows.all[index + 1..].iter().take(12) {
        wanted += usize::from(labelled(row, wanted) == Some(marks));
    }
    (wanted > ENOUGH).then_some(marks)
}

/// The years that an entry names, each as it is printed: "1997", "1995a".
pub fn years(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| {
        let digits = word.trim_end_matches(|c: char| c.is_ascii_lowercase());
        is_year(digits) && word.len() - digits.len() < 2
    })
}

/// Whether an entry begins with authors whose names have these first letters: "BGT" is by
/// N. Bingham, C. Goldie and J. Teugels.
pub fn has_letters(text: &str, letters: &str) -> bool {
    let words = text.split([' ', ',', '.', '&', '(']);
    // Without initials, and what joins the names.
    let names = words.filter(|word| {
        word.chars().count() > 1 && word.starts_with(char::is_uppercase) && *word != "and"
    });
    let first = names.filter_map(|word| word.chars().next());
    first.take(letters.chars().count()).eq(letters.chars())
}

/// The authors, as far as they can be told from the rest: what is written before the year or
/// the title, in the form in which names are compared.
pub fn authors(text: &str) -> String {
    let end = text
        .char_indices()
        .take(400)
        .find(|(at, c)| c.is_ascii_digit() && text[*at..].get(..4).is_some_and(is_year))
        .map_or(text.len(), |(at, _)| at);
    let end = text
        .char_indices()
        .take_while(|(at, _)| *at < end.min(260))
        .last();
    plain(&text[..end.map_or(0, |(at, c)| at + c.len_utf8())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_and_authors_are_read_from_an_entry() {
        let text = "Chen, L. and Stein, C. (1995a). On page 1204, vol. 12, 1997.";
        assert_eq!(years(text).collect::<Vec<_>>(), ["1995a", "1997"]);
        assert_eq!(authors(text), "chen, l. and stein, c. (");
        assert_eq!(authors(""), "");
    }
}
