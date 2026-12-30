//! Footnotes, and where the text refers to them. What a footnote says belongs there, wherever on
//! the page it stands.

use frakreader_model::{Note, Place};

use super::flow::{Role, Rows};
use crate::lines::union;
use crate::passage::rows::{Row, Style};
use crate::text::TextLayer;

/// Signs that mark footnotes where these have no numbers.
const SIGNS: &str = "*∗†‡§¶";
/// A mark has no more signs than this.
const LONGEST: usize = 3;

/// The raised signs of a row, each run of them with the place in the row where it begins and ends.
fn raised(row: &Row, layer: &TextLayer) -> Vec<(String, usize, usize)> {
    let chars = &layer.page().chars;
    let is_mark = |at: usize| {
        let Some(c) = chars.get(row.at[at] as usize) else {
            return false;
        };
        let small = c.size < 0.8 * row.size && c.bounds.bottom < row.body.bottom - 0.1 * row.size;
        row.text[at].0 != ' ' && (small || SIGNS.contains(c.value))
    };
    let mut found: Vec<(String, usize, usize)> = Vec::new();
    for at in (0..row.text.len()).filter(|at| is_mark(*at)) {
        match found.last_mut() {
            Some((text, _, end)) if *end == at => {
                text.push(row.text[at].0);
                *end += 1;
            }
            _ => found.push((row.text[at].0.into(), at, at + 1)),
        }
    }
    found
}

/// Whether a run of raised signs stands after a word or the end of a sentence. After a letter of
/// a formula it is an exponent.
fn follows_words(row: &Row, at: usize) -> bool {
    let before = row.text[..at].iter().rev().find(|(c, _)| *c != ' ');
    before.is_some_and(|(_, style)| *style != Style::Math)
}

/// The footnotes of a page. The roles of its rows have to be known.
pub fn find(rows: &Rows<'_>, layer: &TextLayer, page: usize) -> Vec<Note> {
    let mut notes: Vec<(String, Note)> = Vec::new();
    for (number, (column, _, row)) in rows.all.iter().enumerate() {
        if rows.roles[number] != Role::Aside {
            continue;
        }
        let place = rows.place(number, page);
        let mark = raised(row, layer).into_iter().next();
        let mark = mark.filter(|(text, from, _)| *from == 0 && text.chars().count() <= LONGEST);
        match (mark, notes.last_mut()) {
            (None, Some((_, note))) if note.place.column == *column => {
                note.place.area = union(note.place.area, place.area);
            }
            (mark, _) => {
                let mark = mark.map(|(text, ..)| text).unwrap_or_default();
                notes.push((mark, Note { place, mark: None }));
            }
        }
    }
    if notes.is_empty() {
        return Vec::new();
    }
    let mut marks: Vec<(String, Place)> = Vec::new();
    for (number, (_, _, row)) in rows.all.iter().enumerate() {
        if rows.roles[number] == Role::Text {
            let own = raised(row, layer).into_iter();
            let own = own.filter(|(_, from, _)| follows_words(row, *from));
            marks.extend(own.map(|(text, ..)| (text, rows.place(number, page))));
        }
    }
    let with_mark = notes.into_iter().map(|(text, note)| {
        let mut same = marks.iter().filter(|(own, _)| *own == text);
        // Two of them say nothing.
        let only = same.next().filter(|_| same.next().is_none());
        let mark = only.map(|(_, place)| *place);
        Note { mark, ..note }
    });
    with_mark.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::tests::{PAGE, raised_page};
    use crate::passage::Layout;

    /// The marks of the footnotes below these lines, by the line in which they are. `^` begins
    /// small raised signs, `|` ends them and `~` begins small print.
    fn marks(lines: &[&str]) -> Vec<Option<usize>> {
        let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        let layer = raised_page(&lines);
        let layout = Layout::new(&layer, PAGE);
        let notes = find(&Rows::new(&layout), &layer, 4);
        let line = |place: Place| ((place.area.top - 58.0) / 14.0) as usize;
        assert!(notes.iter().all(|note| note.place.page == 4));
        notes.iter().map(|note| note.mark.map(line)).collect()
    }

    const FULL: &str = "We have a word here, and now more of them for a full line.";

    #[test]
    fn a_footnote_is_found_by_its_mark() {
        let found = marks(&[
            FULL,
            "Kites are red,^1| and some of them are blue in the wind.",
            FULL,
            "Some more are green.^2| But most of them are of no colour.",
            FULL,
            "~^1| As was shown by others, and then by nobody else at all.",
            "~It has a second line.",
            "~^2| This is another one, and it is as small as the first.",
        ]);
        assert_eq!(found, [Some(1), Some(3)]);
    }

    #[test]
    fn a_mark_that_is_there_twice_or_not_at_all_says_nothing() {
        let found = marks(&[
            FULL,
            "Kites are red,^1| and some^1| of them are blue in the wind.",
            FULL,
            FULL,
            "~^1| As was shown by others, and then by nobody else at all.",
            "~^2| This is another one, and it is as small as the first.",
        ]);
        assert_eq!(found, [None, None]);
        assert!(marks(&[FULL, "Kites are red,^1| or not.", FULL]).is_empty());
    }

    /// A star is a mark although it is as large as the letters around it. What is small but stands
    /// low is an index.
    #[test]
    fn a_sign_is_a_mark_and_a_lowered_number_is_none() {
        let found = marks(&[
            FULL,
            "Kites are red,* and some of them are blue in the wind.",
            "The kite number_1| is the largest of them, and it is green.",
            FULL,
            "~* As was shown by others, and then by nobody else at all.",
            "~^1| This is another one, and it is as small as the first.",
        ]);
        assert_eq!(found, [Some(1), None]);
    }

    #[test]
    fn a_mark_may_have_two_signs_and_a_line_two_marks() {
        let found = marks(&[
            FULL,
            "Kites are red,^12| and some^13| of them are blue in the wind.",
            FULL,
            "~^12| As was shown by others, and then by nobody else at all.",
            "~^13| This is another one, and it is as small as the first.",
        ]);
        assert_eq!(found, [Some(1), Some(1)]);
    }

    #[test]
    fn an_exponent_is_no_mark() {
        let found = marks(&[
            FULL,
            "Now $x$^2| is large, and kites are red.^2| Some are blue, too.",
            FULL,
            "Now $x$^3| is large, and kites are red.",
            FULL,
            "~^2| As was shown by others, and then by nobody else at all.",
            "~^3| This is another one, and it is as small as the first.",
        ]);
        assert_eq!(found, [Some(1), None]);
    }
}
