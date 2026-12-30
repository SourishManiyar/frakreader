//! What happens to the highlights of a page when one is made, changed or removed.
//!
//! A highlight is known by its areas, because that is what a document holds. To join and to
//! cut, the characters under them are looked up in the text of the page. So nothing here is
//! a matter of a few points, and what is left of a highlight ends with a letter.

use std::ops::Range;

use frakreader_model::{Highlight, Rect, Rgb};

use crate::TextLayer;

/// How much of the text around a highlight is kept to find it again, in characters.
const AROUND: usize = 48;

/// The words of a highlight and what stands before and after it on its page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub before: String,
    pub after: String,
}

/// A highlight as the app keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub highlight: Highlight,
    /// Nothing until the text of the page has been read.
    pub words: Option<Words>,
}

impl From<Highlight> for Mark {
    fn from(highlight: Highlight) -> Self {
        Self {
            highlight,
            words: None,
        }
    }
}

/// Characters, as ranges that neither overlap nor follow each other directly.
type Runs = Vec<Range<usize>>;

fn overlap(a: &Rect, b: &Rect) -> (f32, f32) {
    (
        a.right.min(b.right) - a.left.max(b.left),
        a.bottom.min(b.bottom) - a.top.max(b.top),
    )
}

impl TextLayer {
    /// The characters under an area.
    fn under(&self, area: &Rect) -> Runs {
        let across = |c: &Rect| {
            let x = (c.left + c.right) / 2.0;
            (area.left..=area.right).contains(&x)
        };
        let down = |c: &Rect| {
            let y = (c.top + c.bottom) / 2.0;
            (area.top..=area.bottom).contains(&y)
        };
        let run = |chars: Range<usize>, inside: &dyn Fn(&Rect) -> bool| {
            let mut found = self.ink(chars).filter(|(_, c)| inside(&c.bounds));
            let first = found.next()?.0;
            Some(first..found.last().map_or(first, |(last, _)| last) + 1)
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.5;
        let pieces = || {
            let pieces = self.parts();
            pieces.filter(|(_, bounds)| {
                let (wide, high) = overlap(bounds, area);
                wide > 0.0 && high > 0.0
            })
        };
        // Usually it was made from part of one line. Then the letters of other lines that
        // reach into it, as in a formula, do not belong to it.
        for (chars, _) in pieces() {
            let Some(run) = run(chars, &across) else {
                continue;
            };
            if let [made] = self.areas(run.clone())[..] {
                let height = (made.bottom - made.top).max(area.bottom - area.top);
                let same_line = overlap(&made, area).1 > 0.7 * height;
                if same_line && near(made.left, area.left) && near(made.right, area.right) {
                    return vec![run];
                }
            }
        }
        let runs = pieces().filter_map(|(chars, _)| run(chars, &|c| across(c) && down(c)));
        runs.collect()
    }

    fn under_all(&self, areas: &[Rect]) -> Runs {
        self.tidied(areas.iter().flat_map(|area| self.under(area)).collect())
    }

    /// Sorts ranges and joins those with nothing to be seen between them.
    fn tidied(&self, mut runs: Runs) -> Runs {
        runs.retain(|run| !run.is_empty());
        runs.sort_by_key(|run| run.start);
        let mut tidy: Runs = Vec::new();
        for run in runs {
            match tidy.last_mut() {
                Some(last)
                    if run.start <= last.end || self.ink(last.end..run.start).next().is_none() =>
                {
                    last.end = last.end.max(run.end);
                }
                _ => tidy.push(run),
            }
        }
        tidy
    }

    /// What to colour for some characters. Areas of two lines that reach into each other are
    /// parted, or the paper would be darker there.
    fn areas_of(&self, runs: &Runs) -> Vec<Rect> {
        let areas = runs.iter().flat_map(|run| self.areas(run.clone()));
        let mut areas: Vec<Rect> = areas.collect();
        for index in 1..areas.len() {
            let (before, rest) = areas.split_at_mut(index);
            let (above, below) = (&mut before[index - 1], &mut rest[0]);
            let (wide, high) = overlap(above, below);
            let least = (above.bottom - above.top).min(below.bottom - below.top);
            if wide > 0.0 && high > 0.0 && high < 0.5 * least && above.top < below.top {
                let middle = (above.bottom + below.top) / 2.0;
                (above.bottom, below.top) = (middle, middle);
            }
        }
        areas
    }

    fn words(&self, runs: &Runs) -> Words {
        let (Some(first), Some(last)) = (runs.first(), runs.last()) else {
            return Words::default();
        };
        let text: Vec<String> = runs.iter().map(|run| self.text(run.clone())).collect();
        // Some characters more, for those that are not part of the text.
        let before = self.text(first.start.saturating_sub(2 * AROUND)..first.start);
        let after = self.text(last.end..last.end + 2 * AROUND);
        let skipped = before.chars().count().saturating_sub(AROUND);
        Words {
            text: text.join(" "),
            before: before.chars().skip(skipped).collect(),
            after: after.chars().take(AROUND).collect(),
        }
    }

    /// Whether an area covers the first and the last character of the page.
    pub fn reaches(&self, areas: &[Rect]) -> (bool, bool) {
        let runs = self.under_all(areas);
        let mut ink = self.ink(0..self.len()).map(|(index, _)| index);
        let first = ink.next();
        let last = ink.next_back().or(first);
        let is = |end: Option<usize>, char: Option<usize>| end.is_some() && end == char;
        (
            is(runs.first().map(|run| run.start), first),
            is(runs.last().map(|run| run.end - 1), last),
        )
    }
}

/// What is left of some characters without others.
fn without(runs: &Runs, gone: &Runs) -> Runs {
    let mut left = runs.clone();
    for gone in gone {
        left = left
            .into_iter()
            .flat_map(|run| {
                [
                    run.start..run.end.min(gone.start),
                    run.start.max(gone.end)..run.end,
                ]
            })
            .filter(|run| run.start < run.end)
            .collect();
    }
    left
}

/// A mark made anew from the characters under it. Areas without text, as over a figure, are
/// kept as they are.
fn made(layer: &TextLayer, runs: &Runs, bare: Vec<Rect>, colour: Rgb, note: String) -> Mark {
    let mut areas = layer.areas_of(runs);
    areas.extend(bare);
    Mark {
        words: Some(layer.words(runs)),
        highlight: Highlight {
            areas,
            colour,
            note,
        },
    }
}

fn bare(layer: &TextLayer, areas: &[Rect]) -> Vec<Rect> {
    let bare = areas.iter().filter(|area| layer.under(area).is_empty());
    bare.copied().collect()
}

/// Takes in all marks of the same colour that touch this one. Returns where it is then.
fn join(marks: &mut Vec<Mark>, mut index: usize, layer: &TextLayer) -> usize {
    loop {
        let mark = &marks[index];
        let runs = layer.under_all(&mark.highlight.areas);
        let touches = |other: &Mark| {
            let others = layer.under_all(&other.highlight.areas);
            let count = runs.len() + others.len();
            // Ranges that touch become one.
            !others.is_empty() && layer.tidied([&runs[..], &others].concat()).len() < count
        };
        let colour = mark.highlight.colour;
        let mut others = marks.iter().enumerate();
        let other = others.position(|(other, mark)| {
            other != index && mark.highlight.colour == colour && touches(mark)
        });
        let Some(other) = other else { return index };
        let (first, second) = (index.min(other), index.max(other));
        let second = marks.remove(second).highlight;
        let first_one = &marks[first].highlight;
        let notes = [&first_one.note, &second.note];
        let notes: Vec<&str> = notes
            .map(String::as_str)
            .into_iter()
            .filter(|n| !n.is_empty())
            .collect();
        let areas = [&first_one.areas[..], &second.areas].concat();
        let runs = layer.under_all(&areas);
        marks[first] = made(layer, &runs, bare(layer, &areas), colour, notes.join("\n"));
        index = first;
    }
}

/// Highlights these characters. Where there is another colour, the new one takes its place.
/// Returns nothing if there is nothing to be seen there.
pub fn add(
    marks: &[Mark],
    layer: &TextLayer,
    chars: Range<usize>,
    colour: Rgb,
) -> Option<Vec<Mark>> {
    let new = layer.areas(chars.clone());
    if new.is_empty() {
        return None;
    }
    let mut ink = layer.ink(chars.start.min(layer.len())..chars.end.min(layer.len()));
    let first = ink.next()?.0;
    let end = ink.next_back().map_or(first, |(last, _)| last) + 1;
    let runs: Runs = std::iter::once(first..end).collect();
    let mut result = Vec::new();
    for mark in marks {
        let old = layer.under_all(&mark.highlight.areas);
        let left = without(&old, &runs);
        if mark.highlight.colour == colour || left == old {
            result.push(mark.clone());
            continue;
        }
        let bare = bare(layer, &mark.highlight.areas);
        if !(left.is_empty() && bare.is_empty()) {
            let note = mark.highlight.note.clone();
            result.push(made(layer, &left, bare, mark.highlight.colour, note));
        }
    }
    result.push(made(layer, &runs, Vec::new(), colour, String::new()));
    let index = result.len() - 1;
    join(&mut result, index, layer);
    arrange(&mut result, layer);
    Some(result)
}

/// Gives one another colour. The text may not be known, and then nothing is joined.
pub fn recolour(marks: &[Mark], index: usize, colour: Rgb, layer: Option<&TextLayer>) -> Vec<Mark> {
    let mut marks = marks.to_vec();
    if let Some(mark) = marks.get_mut(index) {
        mark.highlight.colour = colour;
        if let Some(layer) = layer {
            join(&mut marks, index, layer);
            arrange(&mut marks, layer);
        }
    }
    marks
}

/// Puts the marks into the order of the text, and reads the words of those that have none.
pub fn arrange(marks: &mut [Mark], layer: &TextLayer) {
    for mark in marks.iter_mut().filter(|mark| mark.words.is_none()) {
        mark.words = Some(layer.words(&layer.under_all(&mark.highlight.areas)));
    }
    // Those without text go by their height among themselves, after the others.
    marks.sort_by_cached_key(|mark| {
        let runs = layer.under_all(&mark.highlight.areas);
        let top = mark.highlight.areas.iter().map(|area| area.top);
        let top = top.fold(f32::INFINITY, f32::min);
        (
            runs.first().map_or(usize::MAX, |run| run.start),
            (top * 8.0) as i64,
        )
    });
}

/// So many characters around it must be the same, unless the words themselves are many and
/// stand in only one place.
const SURE_AROUND: usize = 16;
const SURE_WORDS: usize = 40;
/// By how many more characters the best place must fit than the next one.
const CLEARLY: usize = 6;

/// Looks for the words of a highlight in another version of the paper, given the text of its
/// pages as [`TextLayer::searchable`] gives it. Returns the page and the bytes there.
///
/// Nothing if there is any doubt: a highlight in a wrong place is worse than one that the
/// reader is told about.
pub fn find_again(words: &Words, pages: &[String]) -> Option<(usize, Range<usize>)> {
    let form = |text: &str| crate::text::searchable(text).trim().to_owned();
    let (text, before, after) = (form(&words.text), form(&words.before), form(&words.after));
    if text.is_empty() {
        return None;
    }
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| {
        a.zip(b).take_while(|(a, b)| a == b).count()
    };
    let mut places = Vec::new();
    for (number, page) in pages.iter().enumerate() {
        for (start, _) in page.match_indices(&text) {
            let end = start + text.len();
            let left = same(
                &mut page[..start].trim_end().chars().rev(),
                &mut before.chars().rev(),
            );
            let right = same(&mut page[end..].trim_start().chars(), &mut after.chars());
            places.push((left + right, number, start..end));
        }
    }
    places.sort_by_key(|(fits, ..)| std::cmp::Reverse(*fits));
    let around = before.chars().count() + after.chars().count();
    let fits_alone = places.len() == 1 && text.chars().count() >= SURE_WORDS;
    let (fits, page, bytes) = places.first()?.clone();
    let next = places.get(1).map(|(fits, ..)| *fits);
    let is_clear = next.is_none_or(|next| fits >= next + CLEARLY);
    let is_sure = around > 0 && fits >= SURE_AROUND.min(around);
    (fits_alone || is_sure && is_clear).then_some((page, bytes))
}

/// The mark under a point, the one on top if there are two.
pub fn at(marks: &[Mark], point: frakreader_model::Point) -> Option<usize> {
    let covers = |area: &Rect| {
        (area.left..=area.right).contains(&point.x) && (area.top..=area.bottom).contains(&point.y)
    };
    marks
        .iter()
        .rposition(|mark| mark.highlight.areas.iter().any(covers))
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Char, PageText, Point};

    use super::*;

    const RED: Rgb = Rgb([255, 0, 0]);
    const BLUE: Rgb = Rgb([0, 0, 255]);

    /// Lines 12 apart from 100 down, of letters 5 wide from 50 on.
    fn layer(lines: &[&str]) -> TextLayer {
        let mut chars = Vec::new();
        for (row, line) in lines.iter().enumerate() {
            for (column, value) in line.chars().chain(['\n']).enumerate() {
                let (left, top) = (50.0 + 5.0 * column as f32, 100.0 + 12.0 * row as f32);
                let width = if value.is_whitespace() { 0.0 } else { 5.0 };
                chars.push(Char {
                    value,
                    font: 0,
                    size: 10.0,
                    bounds: Rect {
                        left,
                        top,
                        right: left + width,
                        bottom: top + 9.0,
                    },
                });
            }
        }
        TextLayer::new(PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars,
        })
    }

    const TEXT: [&str; 2] = ["let the graph be large", "and then it holds that"];

    fn find(layer: &TextLayer, words: &str) -> Range<usize> {
        let text: String = layer.page().chars.iter().map(|c| c.value).collect();
        let words = words.replace('/', "\n");
        let start = text.find(&words).expect("the words are there");
        start..start + words.len()
    }

    /// Highlights words one after the other, "/" for a new line, and tells what there is.
    fn play(steps: &[(&str, Rgb)]) -> Vec<(String, Rgb, usize)> {
        let layer = layer(&TEXT);
        let mut marks = Vec::new();
        for (words, colour) in steps {
            marks = add(&marks, &layer, find(&layer, words), *colour).unwrap();
        }
        let each = marks.into_iter().map(|mark| {
            let areas = mark.highlight.areas.len();
            (mark.words.unwrap().text, mark.highlight.colour, areas)
        });
        each.collect()
    }

    fn is(text: &str, colour: Rgb, areas: usize) -> (String, Rgb, usize) {
        (text.into(), colour, areas)
    }

    #[test]
    fn the_new_colour_wins_and_the_rest_of_the_old_one_stays() {
        // What was one highlight is still one, in two parts.
        assert_eq!(
            play(&[("the graph be", RED), ("graph", BLUE)]),
            [is("the be", RED, 2), is("graph", BLUE, 1)]
        );
        assert_eq!(
            play(&[("the graph", RED), ("graph be large/and then", BLUE)]),
            [is("the", RED, 1), is("graph be large and then", BLUE, 2)]
        );
        assert_eq!(
            play(&[("graph", RED), ("the graph be", BLUE)]),
            [is("the graph be", BLUE, 1)]
        );
        assert_eq!(
            play(&[("graph", RED), ("graph", BLUE)]),
            [is("graph", BLUE, 1)]
        );
        // Inside a word.
        assert_eq!(
            play(&[("graph", RED), ("aph", BLUE)]),
            [is("gr", RED, 1), is("aph", BLUE, 1)]
        );
    }

    #[test]
    fn those_that_touch_and_have_the_same_colour_become_one() {
        assert_eq!(
            play(&[("the", RED), ("graph", RED)]),
            [is("the graph", RED, 1)]
        );
        // Over the end of a line.
        assert_eq!(
            play(&[("large", RED), ("and", RED)]),
            [is("large and", RED, 2)]
        );
        // One that closes a gap between two.
        assert_eq!(
            play(&[("let", RED), ("graph", RED), ("the", RED)]),
            [is("let the graph", RED, 1)]
        );
        // Not with a word in between, or another colour.
        assert_eq!(
            play(&[("let", RED), ("graph", RED)]),
            [is("let", RED, 1), is("graph", RED, 1)]
        );
        assert_eq!(
            play(&[("let", RED), ("the", BLUE)]),
            [is("let", RED, 1), is("the", BLUE, 1)]
        );
        // Inside of one of the same colour nothing changes.
        assert_eq!(
            play(&[("the graph be", RED), ("graph", RED)]),
            [is("the graph be", RED, 1)]
        );
    }

    #[test]
    fn changing_the_colour_joins_as_well_and_notes_are_kept() {
        let layer = layer(&TEXT);
        let marks = add(&[], &layer, find(&layer, "the"), RED).unwrap();
        let mut marks = add(&marks, &layer, find(&layer, "graph"), BLUE).unwrap();
        marks[0].highlight.note = "one".into();
        marks[1].highlight.note = "two".into();
        let alone = recolour(&marks, 1, RED, None);
        assert_eq!(alone.len(), 2, "without its text it is not joined");
        let joined = recolour(&marks, 1, RED, Some(&layer));
        assert_eq!(joined.len(), 1);
        assert_eq!(joined[0].highlight.note, "one\ntwo");
        assert_eq!(joined[0].words.as_ref().unwrap().text, "the graph");
        // One that is cut keeps its note, and one that is not touched is the very same.
        let cut = add(&marks, &layer, find(&layer, "he"), BLUE).unwrap();
        assert_eq!(cut[0].highlight.note, "one");
        assert_eq!(recolour(&marks, 7, RED, Some(&layer)), marks);
        let elsewhere = add(&marks, &layer, find(&layer, "holds"), RED).unwrap();
        assert_eq!(elsewhere[..2], marks);
    }

    #[test]
    fn what_other_programs_have_marked_is_cut_as_well() {
        let layer = layer(&TEXT);
        // Higher than the line, and as wide as "the graph" but for a little.
        let foreign = Rect {
            left: 69.0,
            top: 98.0,
            right: 116.0,
            bottom: 111.0,
        };
        let figure = Rect {
            left: 300.0,
            top: 300.0,
            right: 400.0,
            bottom: 400.0,
        };
        let mark = Mark::from(Highlight {
            areas: vec![foreign, figure],
            colour: RED,
            note: String::new(),
        });
        let mut read = vec![mark.clone()];
        arrange(&mut read, &layer);
        assert_eq!(read[0].highlight, mark.highlight, "it is not touched");
        assert_eq!(read[0].words.as_ref().unwrap().text, "the graph");
        let other = add(&read, &layer, find(&layer, "holds"), BLUE).unwrap();
        assert_eq!(other[0].highlight, mark.highlight, "nor by one elsewhere");
        let cut = add(&read, &layer, find(&layer, "graph"), BLUE).unwrap();
        assert_eq!(cut[0].words.as_ref().unwrap().text, "the");
        assert_eq!(cut[0].highlight.areas[1], figure);
        assert_eq!(cut[1].words.as_ref().unwrap().text, "graph");
    }

    #[test]
    fn the_words_around_are_kept_in_order_to_find_it_again() {
        let layer = layer(&TEXT);
        let marks = add(&[], &layer, find(&layer, "large/and"), RED).unwrap();
        let words = marks[0].words.clone().unwrap();
        assert_eq!(words.before, "let the graph be");
        assert_eq!(words.after, "then it holds that");
        assert_eq!(add(&[], &layer, 3..4, RED), None, "only a space");
        assert_eq!(add(&[], &layer, 900..usize::MAX, RED), None);
        let all = add(&[], &layer, 0..usize::MAX, RED).unwrap();
        assert_eq!(layer.reaches(&all[0].highlight.areas), (true, true));
        assert_eq!(layer.reaches(&marks[0].highlight.areas), (false, false));
        assert_eq!(layer.reaches(&[]), (false, false));
    }

    #[test]
    fn the_one_under_the_cursor_is_found() {
        let layer = layer(&TEXT);
        let marks = add(&[], &layer, find(&layer, "the graph"), RED).unwrap();
        let marks = add(&marks, &layer, find(&layer, "holds"), BLUE).unwrap();
        let point = |x, y| Point { x, y };
        assert_eq!(at(&marks, point(80.0, 104.0)), Some(0));
        assert_eq!(at(&marks, point(80.0, 118.0)), None);
        assert_eq!(at(&marks, point(117.0, 116.0)), Some(1));
    }

    fn words(before: &str, text: &str, after: &str) -> Words {
        Words {
            text: text.into(),
            before: before.into(),
            after: after.into(),
        }
    }

    #[test]
    fn a_highlight_is_found_again_only_where_there_is_no_doubt() {
        let old = layer(&TEXT);
        let marks = add(&[], &old, find(&old, "large/and"), RED).unwrap();
        let kept = marks[0].words.clone().unwrap();
        // The lines are broken elsewhere, and there is more before it.
        let new = layer(&[
            "As we have seen, let the",
            "graph be large and then it",
            "holds that",
        ]);
        let pages = ["an introduction".to_owned(), new.searchable()];
        let (page, bytes) = find_again(&kept, &pages).unwrap();
        assert_eq!(page, 1);
        assert_eq!(new.text(new.chars_of(bytes)), "large and");

        let twice = |a: &str, b: &str| [a.to_owned(), b.to_owned()];
        let graph = words("suppose that the", "graph", "is connected and");
        // Told apart by what stands around it, also if some of that has changed.
        let found = find_again(
            &graph,
            &twice(
                "suppose that the graph is regular",
                "suppose that the graph is connected.",
            ),
        );
        assert_eq!(found.unwrap().0, 1);
        // Twice the same: either could be meant.
        let same = "suppose that the graph is connected and";
        assert_eq!(find_again(&graph, &twice(same, same)), None);
        // The word alone says nothing.
        assert_eq!(find_again(&graph, &twice("every graph has", "")), None);
        assert_eq!(find_again(&graph, &twice("every tree has", "")), None);
        // Many words do, if they are there once.
        let long = "every connected graph on n vertices has at least n minus one edges";
        let moved = words("Moreover", long, "by induction");
        let page = format!("Lemma: {long}. Proof.");
        assert_eq!(find_again(&moved, &twice("", &page)).unwrap().0, 1);
        assert_eq!(find_again(&moved, &twice(&page, &page)), None);
        // Nothing is known of it, as in a paper with a password.
        assert_eq!(find_again(&Words::default(), &twice("a", "b")), None);
    }

    /// Tall signs make the areas of two lines overlap.
    #[test]
    fn no_part_of_the_paper_is_coloured_twice() {
        let mut page = layer(&TEXT).page().clone();
        for c in &mut page.chars[4..7] {
            c.bounds.bottom += 5.0;
        }
        let layer = TextLayer::new(page);
        let marks = add(&[], &layer, 0..usize::MAX, RED).unwrap();
        let areas = &marks[0].highlight.areas;
        for (index, a) in areas.iter().enumerate() {
            for b in &areas[index + 1..] {
                let (wide, high) = overlap(a, b);
                assert!(wide <= 0.0 || high <= 0.01, "{areas:?}");
            }
        }
        // The line between them is in the middle of what both would cover.
        assert_eq!((areas[0].top, areas[0].bottom), (100.0, 113.0));
        assert_eq!((areas[1].top, areas[1].bottom), (113.0, 121.0));
        // It is still known what is under them.
        let runs = layer.under_all(areas);
        assert_eq!(runs.len(), 1, "{runs:?}");
    }

    #[test]
    fn lines_are_parted_only_where_they_reach_into_each_other_a_little() {
        let edges = |lower: f32| {
            let mut page = layer(&TEXT).page().clone();
            for c in &mut page.chars[4..7] {
                c.bounds.bottom += lower;
            }
            let marks = add(&[], &TextLayer::new(page), 0..usize::MAX, RED).unwrap();
            let areas = &marks[0].highlight.areas;
            assert_eq!(areas.len(), 2);
            (areas[0].bottom, areas[1].top)
        };
        assert_eq!(edges(0.0), (109.0, 112.0), "apart as they are");
        assert_eq!(edges(5.0), (113.0, 113.0));
        // More than half of the line below: then it is not simply the line above.
        assert_eq!(edges(9.0), (118.0, 112.0));
    }

    /// What is read under areas that come from a document.
    fn read(layer: &TextLayer, areas: &[Rect]) -> String {
        let mut marks = [Mark::from(Highlight {
            areas: areas.to_vec(),
            colour: RED,
            note: String::new(),
        })];
        arrange(&mut marks, layer);
        let [mark] = marks;
        mark.words.unwrap().text
    }

    #[test]
    fn a_letter_that_reaches_in_from_another_line_does_not_belong_to_it() {
        // A large sign in the second line, below "graph". Its middle is in the first.
        let mut page = layer(&TEXT).page().clone();
        let sign = find(&layer(&TEXT), "holds").start;
        page.chars[sign].bounds = Rect {
            left: 85.0,
            top: 92.0,
            right: 90.0,
            bottom: 121.0,
        };
        let layer = TextLayer::new(page);
        let marks = add(&[], &layer, find(&layer, "the graph"), RED).unwrap();
        let areas = &marks[0].highlight.areas;
        assert_eq!(read(&layer, areas), "the graph");
        let cut = add(&marks, &layer, find(&layer, "the"), BLUE).unwrap();
        assert_eq!(cut[1].words.as_ref().unwrap().text, "graph");
    }

    #[test]
    fn one_area_over_two_lines_covers_both() {
        let layer = layer(&TEXT);
        // As wide as "the graph" in the first line.
        let area = Rect {
            left: 70.0,
            top: 99.0,
            right: 115.0,
            bottom: 122.0,
        };
        assert_eq!(read(&layer, &[area]), "the graph then it h");
        let first = Rect {
            bottom: 110.0,
            ..area
        };
        assert_eq!(read(&layer, &[first]), "the graph");
    }

    #[test]
    fn those_over_figures_come_after_the_text_from_top_to_bottom() {
        let layer = layer(&TEXT);
        let at_height = |top: f32| {
            Mark::from(Highlight {
                areas: vec![Rect {
                    left: 300.0,
                    top,
                    right: 400.0,
                    bottom: 400.0,
                }],
                colour: RED,
                note: String::new(),
            })
        };
        let mut marks = vec![at_height(300.6), at_height(300.2)];
        marks.extend(add(&[], &layer, find(&layer, "holds"), BLUE).unwrap());
        arrange(&mut marks, &layer);
        let tops = marks.iter().map(|mark| mark.highlight.areas[0].top);
        assert_eq!(tops.collect::<Vec<_>>(), [112.0, 300.2, 300.6]);
    }

    #[test]
    fn at_the_edge_of_a_page_one_side_is_enough_to_find_it_again() {
        let pages = ["graph is connected and has no loops".to_owned()];
        let first = words("", "graph", "is connected and has no loops");
        assert_eq!(find_again(&first, &pages), Some((0, 0..5)));
        let last = words("graph is connected and has", "no loops", "");
        assert_eq!(find_again(&last, &pages), Some((0, 27..35)));
        // One word of which nothing else is known could be any.
        assert_eq!(find_again(&words("", "graph", ""), &pages), None);
    }
}
