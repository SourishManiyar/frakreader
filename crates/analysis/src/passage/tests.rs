//! Pages made of a few lines each, to try what decides where something ends.

use frakreader_model::{Char, PageText, Size};

use super::headings::{entry, is_bibliography, is_item, is_proof, looks_like_entry, starts_list};
use super::rows::Style;
use super::*;
use crate::text::TextLayer;

const PAGE: Size = Size {
    width: 600.0,
    height: 800.0,
};
/// Where the text begins and ends across the page.
const LEFT: f32 = 80.0;
const RIGHT: f32 = 530.0;
const FONTS: [&str; 5] = ["CMR10", "CMBX10", "CMTI10", "CMMI10", "CMCSC10"];
/// A line of 90 letters that fills the text from edge to edge.
const FULL: &str =
    "The usual words of a paragraph follow one another here until the line is full of all words";

/// Part of a line: where it begins, how high it is, its size, and what it says. `*` turns
/// bold letters on and off, `/` italic ones, `$` those of formulas and `^` small capitals.
type Line<'a> = (f32, f32, f32, &'a str);

fn layer(lines: &[Line]) -> TextLayer {
    let mut chars = Vec::new();
    for (left, top, size, text) in lines {
        let mut font = 0;
        let mut x = *left;
        for value in text.chars() {
            if let Some(mark) = "*/$^".find(value) {
                font = if font == mark + 1 { 0 } else { mark + 1 };
                continue;
            }
            let end = x + 0.5 * size;
            let empty = value == ' ';
            chars.push(Char {
                value,
                font: font as u16,
                size: *size,
                bounds: Rect {
                    left: x,
                    top: *top,
                    right: if empty { x } else { end },
                    bottom: if empty { *top } else { top + 0.9 * size },
                },
            });
            x = end;
        }
    }
    TextLayer::new(PageText {
        squares: Vec::new(),
        fonts: FONTS.map(String::from).to_vec(),
        chars,
    })
}

fn layout(lines: &[Line]) -> Layout {
    Layout::new(&layer(lines), PAGE)
}

struct Paper(Vec<Layout>, Vec<(usize, Point)>);

impl Pages for Paper {
    fn count(&self) -> usize {
        self.0.len()
    }
    fn layout(&self, page: usize) -> Option<&Layout> {
        self.0.get(page)
    }
    fn stops(&self, page: usize) -> &[Point] {
        match self.1.first() {
            Some((on, point)) if *on == page => std::slice::from_ref(point),
            _ => &[],
        }
    }
}

fn paper(pages: &[&[Line]]) -> Paper {
    Paper(pages.iter().map(|page| layout(page)).collect(), Vec::new())
}

/// What is shown for a target a little above the line at this height, as (title, the pages,
/// the tops and the bottoms of its parts).
fn at(paper: &Paper, page: usize, y: f32) -> (Kind, String, Vec<(usize, f32, f32)>) {
    let point = Point {
        x: LEFT - 1.0,
        y: y - 3.0,
    };
    let found = passage(paper, page, Some(point)).expect("all pages are known");
    let parts = found.parts.iter();
    let parts = parts.map(|part| (part.page, part.area.top, part.area.bottom));
    (found.kind, found.title.unwrap_or_default(), parts.collect())
}

/// Whether a part covers the lines from this height to that one, and no other. Lines are 9
/// high and at least 11 apart.
fn covers(part: (usize, f32, f32), from: f32, to: f32) -> bool {
    (from - 8.0..=from).contains(&part.1) && (to + 9.0..to + 17.0).contains(&part.2)
}

#[track_caller]
fn check(paper: &Paper, page: usize, y: f32, kind: Kind, title: &str, to: f32) {
    let found = at(paper, page, y);
    assert_eq!((found.0, found.1.as_str()), (kind, title), "{found:?}");
    assert_eq!(found.2.len(), 1, "{found:?}");
    assert!(covers(found.2[0], y, to), "wanted up to {to}: {found:?}");
}

/// A row with this text, alone on its page.
fn row(text: &str) -> (Row, Layout) {
    let mut layout = layout(&[
        (LEFT, 100.0, 10.0, FULL),
        (LEFT, 112.0, 10.0, FULL),
        (LEFT, 124.0, 10.0, FULL),
        (LEFT, 160.0, 10.0, text),
    ]);
    let row = layout.columns[0].rows.remove(3);
    (row, layout)
}

fn result_in(text: &str, strict: bool) -> Option<String> {
    let (row, layout) = row(text);
    headings::result(&row, &layout, strict)
}

#[test]
fn headings_of_results_are_known_by_their_word_and_number() {
    for (text, title) in [
        ("*Theorem 2.1.* /Let us go/", "Theorem 2.1"),
        ("*Lemma 3* (Zorn). Let us go", "Lemma 3"),
        ("*Main Theorem.* Let us go", "Main Theorem"),
        ("*Theorem A.* Let us go", "Theorem A"),
        ("*Theorem IV.* Let us go", "Theorem IV"),
        ("*Conditions 1.* Let us go", "Conditions 1"),
        ("*Remark.* Let us go", "Remark"),
        ("*2.1 Theorem.* Let us go", "Theorem 2.1"),
        ("*2.1. Theorem* (Name). Let us go", "Theorem 2.1"),
        ("^THEOREM^ 4. /Let us go/", "Theorem 4"),
        // Small capitals that are read as small letters, as their font has them.
        ("^theorem 4.7.^ Let us go", "Theorem 4.7"),
        ("^main theorem 4.^ Let us go", "Main Theorem 4"),
        ("/Example 5./ Let us go", "Example 5"),
        ("*Assumption (H1).* Let us go", "Assumption (H1)"),
        // A name of the author's own.
        ("*Setup 3.* Let us go", "Setup 3"),
        ("*Setup VIII.* Let us go", "Setup VIII"),
        ("*Setup 3.* aaa /aaa/", "Setup 3"),
    ] {
        for strict in [true, false] {
            assert_eq!(result_in(text, strict).as_deref(), Some(title), "{text}");
        }
    }
    // A link leads there, so it is one, although it looks like any text.
    let plain = "Theorem 2.1. Let us go on";
    assert_eq!(result_in(plain, false).as_deref(), Some("Theorem 2.1"));
    for (text, title) in [
        ("Conditions 1.", "Conditions 1"),
        ("Hypothesis 2.", "Hypothesis 2"),
    ] {
        assert_eq!(result_in(text, false).as_deref(), Some(title));
    }
    assert_eq!(result_in(plain, true), None);
    // In a statement in italics a line can begin with a reference.
    assert_eq!(result_in("/Theorem 2 and the rest of it/", true), None);
    for text in [
        "Let us go on with this",
        "*Theoremlike 2.1* and so on",
        "Theorem of the day, which has no number",
        "*theorem 2.1.* Let us go",
        "/theorem 2.1./ Let us go",
        "^setup 3.^ Let us go",
        "^theorem 4.7^ says that",
        "*2 Notation and results*",
        "*Setup 3* goes on without a point",
        "*Setup.* Let us go",
        "Chapter 3. Let us go",
        "*Section 3.*",
        "2.1 Theorem. Let us go on",
        "*An 3.* Let us go",
        "*Theorem 123456789.* Let us go",
        "*Theorem x.* Let us go",
    ] {
        assert_eq!(result_in(text, true), None, "{text}");
    }
}

fn is_section(text: &str) -> bool {
    let (row, layout) = row(text);
    headings::section(&row, &layout)
}

#[test]
fn titles_of_sections() {
    for text in [
        "*1 Introduction*",
        "*3.2. The main result*",
        "*Acknowledgements*",
        "*2.1* *A title.* The text goes on in the same line",
        "/A. Degrees/",
        "IV. THE PROOF",
        "ACKNOWLEDGEMENTS",
        "^2 Results^",
        "*1 introduction*",
    ] {
        assert!(is_section(text), "{text}");
    }
    for text in [
        "Usual words of a paragraph",
        "1 Usual words without weight",
        "*Theorem 3.*",
        "*Theorem 3.* /Let us go/",
        "/A. Degrees and what they are, a sentence./",
        "/A Degrees/",
        "*not a title because it begins like this*",
        "THE",
        "II. THE",
        "*2* usual words after a strong number",
        "$ABC$ $DEF$",
        "2 *usual* words of it",
        "/A. Degrees/ of it",
        "/A. Degrees/ aaa *aaa*",
    ] {
        assert!(!is_section(text), "{text}");
    }
    // Larger than the text.
    for (size, is_title) in [(12.0, true), (11.05, true), (10.9, false)] {
        let layout = layout(&[
            (LEFT, 100.0, 10.0, FULL),
            (LEFT, 112.0, 10.0, FULL),
            (LEFT, 160.0, size, "Another title"),
        ]);
        let row = &layout.columns[0].rows[2];
        assert_eq!(headings::section(row, &layout), is_title, "{size}");
    }
}

#[test]
fn proofs_items_captions_and_entries() {
    let proof = |text: &str| is_proof(&row(text).0);
    for text in [
        "Proof. Let us",
        "PROOF: Let us",
        "/Proof of it/ goes",
        "*Proof* (short)",
        "/Proof/",
    ] {
        assert!(proof(text), "{text}");
    }
    for text in [
        "Proof of it goes",
        "/Proofs are/ hard",
        "A Proof. Let",
        "Proof",
    ] {
        assert!(!proof(text), "{text}");
    }

    let item = |text: &str| is_item(&row(text).0);
    for text in [
        "• one",
        "– one",
        "(i) one",
        "(iii) one",
        "2. one",
        "a) one",
        "(A1) one",
        "(1') one",
        "12: one",
        "(xviii) one",
    ] {
        assert!(item(text), "{text}");
    }
    for text in [
        "one",
        "(one) two",
        "etc. two",
        "(123456) two",
        "(a+1) two",
        "i one",
        "() two",
        "(a+b) c",
    ] {
        assert!(!item(text), "{text}");
    }

    let starts = |text: &str| starts_list(&row(text).0);
    for text in [
        "(i) one", "a) one", "(1) one", "0. one", "• one", "(A1) one", "(ii) one",
    ] {
        assert!(starts(text), "{text}");
    }
    for text in ["(4) one", "b) one", "12. one"] {
        assert!(!starts(text), "{text}");
    }

    let title = |text: &str| headings::caption(&row(text).0).map(|c| (c.kind, c.title));
    let figure = |title: &str| Some((Kind::Figure, title.to_owned()));
    assert_eq!(title("Figure 3: A street"), figure("Figure 3"));
    assert_eq!(title("Fig. 3. a street"), figure("Fig 3"));
    assert_eq!(title("*Figure 3* a street"), figure("Figure 3"));
    assert_eq!(title("FIGURE 2 The street"), figure("FIGURE 2"));
    assert_eq!(title("Figure 3"), figure("Figure 3"));
    assert_eq!(title("Table II"), Some((Kind::Table, "Table II".into())));
    assert_eq!(title("Figure 3 shows a street"), None);
    assert_eq!(title("figure 3: a street"), None);
    assert_eq!(title("Figures: a street"), None);
    assert_eq!(title("Tables 3: a street"), None);

    let label = |text: &str| entry(&row(text).0).map(|label| label.text);
    assert_eq!(label("[12] A. Nobody").as_deref(), Some("[12]"));
    assert_eq!(label("[Nob99a] A. Nobody").as_deref(), Some("[Nob99a]"));
    assert_eq!(label("7. A. Nobody").as_deref(), Some("7."));
    assert_eq!(label("123. A. Nobody").as_deref(), Some("123."));
    for text in [
        "[] A. Nobody",
        "1234. A. Nobody",
        "7 A. Nobody",
        "7.1 A",
        "A. Nobody",
    ] {
        assert_eq!(label(text), None, "{text}");
    }
    assert_eq!(label("[a text in brackets that is long] A"), None);
    let (bracketed, plain) = (entry(&row("[1] A").0), entry(&row("1. A").0));
    let (bracketed, plain) = (bracketed.unwrap(), plain.unwrap());
    assert!(bracketed.is_bracketed() && !plain.is_bracketed());
    assert!(bracketed.is_like(&bracketed) && !bracketed.is_like(&plain));

    let title = |text: &str| is_bibliography(&row(text).0);
    assert!(title("*References*") && title("*7. Bibliography*") && title("LITERATURE CITED"));
    assert!(!title("References to it") && !title("*Refer*"));

    let like = |text: &str| looks_like_entry(&row(text).0);
    for text in [
        "A. Nobody and others wrote it",
        "Nobody, A. Another paper",
        "Nobody and Someone, a paper of 1999",
        "Nobody, Another paper (2004a)",
    ] {
        assert!(like(text), "{text}");
    }
    for text in [
        "Nobody wrote it in 1999",
        "Nobody, in 1799 and 3004",
        "nobody, 1999",
        "Usual words, and more of them",
        "Point a. Then, what",
    ] {
        assert!(!like(text), "{text}");
    }
}

/// A theorem in italics between two paragraphs, its last line short.
fn theorem(after: Line<'static>) -> Vec<Line<'static>> {
    vec![
        (LEFT, 100.0, 10.0, FULL),
        (LEFT, 112.0, 10.0, FULL),
        (LEFT, 124.0, 10.0, FULL),
        (
            LEFT,
            150.0,
            10.0,
            "*Theorem 1.* /The usual words of a statement in italics follow one another here until it/",
        ),
        (LEFT, 162.0, 10.0, "/ends in a line that is short./"),
        after,
        (LEFT, after.1 + 12.0, 10.0, FULL),
    ]
}

#[test]
fn a_statement_in_italics_ends_with_them() {
    let title = "Theorem 1";
    // However little space there is.
    let lines = theorem((LEFT, 174.0, 10.0, FULL));
    check(&paper(&[&lines]), 0, 150.0, Kind::Result, title, 162.0);
    // Another paragraph of it, with some space.
    let lines = theorem((
        LEFT,
        178.0,
        10.0,
        "/Moreover, it goes on in italics after a little more space than usual between two lines of it/",
    ));
    check(&paper(&[&lines]), 0, 150.0, Kind::Result, title, 178.0);
    // An entry of a list may be upright.
    let lines = theorem((
        LEFT,
        178.0,
        10.0,
        "(i) upright words that belong to a list in this statement",
    ));
    check(&paper(&[&lines]), 0, 150.0, Kind::Result, title, 178.0);
    for after in [
        "/Proof./ Let us go on with this one",
        "*Lemma 2.* /Another statement in italics that has a heading of its own/",
        "*2 Another section*",
        "Figure 1: Something else",
    ] {
        let lines = theorem((LEFT, 178.0, 10.0, after));
        check(&paper(&[&lines]), 0, 150.0, Kind::Result, title, 162.0);
    }
}

/// The same in upright letters, where only the space says it.
fn remark(space: f32, left: f32, after: &'static str) -> Paper {
    let top = 162.0 + 9.0 + space;
    let lines: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, FULL),
        (LEFT, 112.0, 10.0, FULL),
        (LEFT, 124.0, 10.0, FULL),
        (
            LEFT,
            142.0,
            10.0,
            "*Remark 1.* The usual words of a remark that is upright follow one another here until it ",
        ),
        (LEFT, 162.0 - 8.0, 10.0, FULL),
        (LEFT, 166.0, 10.0, "ends in a short line."),
        (left, top + 4.0, 10.0, after),
        (LEFT, top + 16.0, 10.0, FULL),
        (LEFT, top + 28.0, 10.0, FULL),
    ];
    paper(&[&lines])
}

#[test]
fn an_upright_statement_ends_with_a_space() {
    let (remark_, title) = (Kind::Result, "Remark 1");
    let end = 166.0;
    // The usual space is 3 points.
    check(&remark(9.0, LEFT, FULL), 0, 142.0, remark_, title, end);
    // Further right, less of it is enough.
    check(
        &remark(6.6, LEFT + 15.0, "The usual words"),
        0,
        142.0,
        remark_,
        title,
        end,
    );
    let found = at(&remark(6.6, LEFT, FULL), 0, 142.0);
    assert!(found.2[0].2 > 200.0, "it goes on: {found:?}");
    // A list belongs to it, whatever the space.
    let found = at(&remark(9.0, LEFT + 15.0, "(i) The usual words"), 0, 142.0);
    assert!(found.2[0].2 > 185.0, "{found:?}");
    // "(4) and (5) show" is no list.
    check(
        &remark(9.0, LEFT, "(4) and (5) show the usual words"),
        0,
        142.0,
        remark_,
        title,
        end,
    );
}

#[test]
fn a_statement_ends_where_another_link_leads_and_after_a_box() {
    let mut lines = theorem((
        LEFT,
        178.0,
        10.0,
        "/Moreover, it goes on in italics after a little more space than usual between two lines of it/",
    ));
    let mut found = paper(&[&lines]);
    found.1 = vec![(0, Point { x: 79.0, y: 175.0 })];
    check(&found, 0, 150.0, Kind::Result, "Theorem 1", 162.0);
    // Far from the column, and on another page.
    for (page, x) in [(0, 20.0), (0, 560.0), (1, 79.0)] {
        found.1 = vec![(page, Point { x, y: 175.0 })];
        check(&found, 0, 150.0, Kind::Result, "Theorem 1", 178.0);
    }
    lines[4].3 = "/ends in a line that is short./ □";
    check(
        &paper(&[&lines]),
        0,
        150.0,
        Kind::Result,
        "Theorem 1",
        162.0,
    );
}

/// Formulas in the middle of the page with a number at its edge.
fn formulas(second: &'static str, number: &'static str) -> Paper {
    let mut lines: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, FULL),
        (LEFT, 112.0, 10.0, FULL),
        (LEFT, 124.0, 10.0, FULL),
        (220.0, 146.0, 10.0, "$x+y$ = $z+w$"),
        (RIGHT - 15.0, 146.0, 10.0, "(1)"),
        (220.0, 162.0, 10.0, second),
        (LEFT, 184.0, 10.0, FULL),
        (LEFT, 196.0, 10.0, FULL),
    ];
    if !number.is_empty() {
        lines.push((RIGHT - 15.0, 162.0, 10.0, number));
    }
    paper(&[&lines])
}

#[test]
fn a_formula_is_shown_whole_and_without_the_next_one() {
    let equation = Kind::Equation;
    // It goes on, and only the first line has a number.
    check(&formulas("= $a+b+c$", ""), 0, 146.0, equation, "(1)", 162.0);
    // Each has its own.
    let two = formulas("$a+b$ = $c$", "(2)");
    check(&two, 0, 146.0, equation, "(1)", 146.0);
    check(&two, 0, 162.0, equation, "(2)", 162.0);
    // The second goes on with the first, so both belong to it.
    let on = formulas("= $a+b+c$", "(2)");
    let found = at(&on, 0, 162.0);
    assert_eq!(found.1, "(2)");
    assert!(covers(found.2[0], 146.0, 162.0), "{found:?}");
}

#[test]
fn numbers_of_formulas() {
    let number = |lines: &[Line]| {
        let mut all: Vec<Line> = vec![
            (LEFT, 100.0, 10.0, FULL),
            (LEFT, 112.0, 10.0, FULL),
            (LEFT, 124.0, 10.0, FULL),
        ];
        all.extend(lines);
        let layout = layout(&all);
        let rows = &layout.columns[0].rows;
        let found = rows[3].number.clone();
        (found, rows[3].display, rows.len())
    };
    let some = |number: &str| Some(number.to_owned());
    let sum = "$x+y$ = $z+w$";
    let right =
        |word: &'static str, y: f32| (RIGHT - 5.0 * word.chars().count() as f32, y, 10.0, word);
    for word in ["(1)", "(2.1a)", "(A.4)", "(∗)", "(3′)", "(a)"] {
        let lines = [(220.0, 146.0, 10.0, sum), right(word, 146.0)];
        assert_eq!(number(&lines), (some(word), true, 4), "{word}");
    }
    for word in ["(ab)", "1.2", "(1.23456789)", "(1", "(x+1)"] {
        let lines = [(220.0, 146.0, 10.0, sum), right(word, 146.0)];
        assert_eq!(number(&lines).0, None, "{word}");
    }
    // On the left.
    let lines = [(LEFT, 146.0, 10.0, "(5)"), (220.0, 146.0, 10.0, sum)];
    assert_eq!(number(&lines), (some("(5)"), true, 4));
    // Below the formula, for want of space.
    let long =
        "$x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x+y+x$";
    let lines = [(LEFT + 10.0, 146.0, 10.0, long), right("(7)", 158.0)];
    assert_eq!(number(&lines), (some("(7)"), true, 4));
    // Far below it, it stands alone.
    let lines = [(LEFT + 10.0, 146.0, 10.0, long), right("(7)", 190.0)];
    assert_eq!(number(&lines), (None, true, 5));
    // In a sentence it is a reference.
    let lines = [(
        LEFT,
        146.0,
        10.0,
        "(5) shows the usual words of a paragraph",
    )];
    assert_eq!(number(&lines), (None, false, 4));
}

/// Entries that begin at the edge and go on further right.
#[test]
fn entries_of_a_bibliography_end_where_the_next_begins() {
    let hanging: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, "*References*"),
        (
            LEFT,
            120.0,
            10.0,
            "A. Nobody. The usual words of a paragraph follow one another here until the line is full",
        ),
        (
            LEFT + 15.0,
            132.0,
            10.0,
            "and a second line. Imaginary Press, 1999.",
        ),
        (LEFT, 146.0, 10.0, "B. Nobody. Another one, 2001."),
        (
            LEFT,
            160.0,
            10.0,
            "C. Nobody. The usual words of a paragraph follow one another here until the line is full",
        ),
        (
            LEFT + 15.0,
            172.0,
            10.0,
            "and a second line. Imaginary Press, 2003.",
        ),
    ];
    let paper_ = paper(&[&hanging]);
    check(&paper_, 0, 120.0, Kind::Reference, "", 132.0);
    check(&paper_, 0, 146.0, Kind::Reference, "", 146.0);
    check(&paper_, 0, 160.0, Kind::Reference, "", 172.0);

    let labelled: Vec<Line> = vec![
        (
            LEFT + 5.0,
            120.0,
            10.0,
            "[9] A. Nobody. The usual words of a paragraph follow one another here until the line is",
        ),
        (
            LEFT + 25.0,
            132.0,
            10.0,
            "and a second line. Imaginary Press, 1999.",
        ),
        (LEFT, 146.0, 10.0, "[10] B. Nobody. Another one, 2001."),
        (LEFT, 160.0, 10.0, "[11] C. Nobody. The usual words"),
        (LEFT, 200.0, 10.0, "The end of the list and of the paper."),
    ];
    let paper_ = paper(&[&labelled]);
    check(&paper_, 0, 120.0, Kind::Reference, "[9]", 132.0);
    check(&paper_, 0, 146.0, Kind::Reference, "[10]", 146.0);
    check(&paper_, 0, 160.0, Kind::Reference, "[11]", 160.0);
}

#[test]
fn a_section_shows_its_first_lines_and_no_other_section() {
    let mut lines: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, "*2 The proof*"),
        (LEFT, 118.0, 10.0, "*2.1 Beginning*"),
    ];
    lines.extend((0..30).map(|line| (LEFT, 136.0 + 12.0 * line as f32, 10.0, FULL)));
    let long = paper(&[&lines]);
    let end = 136.0 + 12.0 * (SECTION_ROWS - 1) as f32;
    check(&long, 0, 100.0, Kind::Section, "2 The proof", end);
    lines.truncate(4);
    lines.push((LEFT, 172.0, 10.0, "*2.2 Another*"));
    lines.push((LEFT, 190.0, 10.0, FULL));
    let short = paper(&[&lines]);
    check(&short, 0, 100.0, Kind::Section, "2 The proof", 148.0);
}

/// Two columns of lines, with a title over both.
fn columns() -> Vec<Line<'static>> {
    const SHORT: &str = "Usual words of a line that is full here";
    let mut lines: Vec<Line> = vec![(150.0, 80.0, 14.0, "*A title over both of the columns*")];
    for line in 0..20 {
        let y = 120.0 + 12.0 * line as f32;
        lines.push((LEFT, y, 10.0, SHORT));
        lines.push((320.0, y, 10.0, SHORT));
    }
    lines
}

#[test]
fn reading_on_goes_through_the_columns_and_the_pages() {
    let lines = columns();
    let paper = paper(&[&lines, &[(LEFT, 100.0, 10.0, FULL)], &[]]);
    let part = |left: f32, right: f32, top: f32, bottom: f32| Part {
        page: 0,
        area: Rect {
            left,
            top,
            right,
            bottom,
        },
    };
    let rounded = |part: Option<Part>| {
        part.map(|Part { page, area: a }| {
            [page as f32, a.left, a.top, a.right, a.bottom].map(f32::round)
        })
    };
    let layout = &paper.0[0];
    assert_eq!(layout.columns.len(), 3);
    let last = 120.0 + 12.0 * 19.0 + 9.0 + SPACE;
    let (left_end, right_end) = (LEFT + 195.0 + SPACE, 320.0 + 195.0 + SPACE);
    // From the left column on.
    let next = after(&paper, &part(90.0, 200.0, 120.0, 150.0));
    assert_eq!(
        rounded(next),
        Some([0.0, LEFT - SPACE, 150.0, left_end, last].map(f32::round))
    );
    let next = after(&paper, &next.unwrap());
    let top = 120.0 - SPACE;
    assert_eq!(
        rounded(next),
        Some([0.0, 320.0 - SPACE, top, right_end, last].map(f32::round))
    );
    // From the right one on, first its rest and then the next page.
    let next = after(&paper, &part(330.0, 400.0, 120.0, 150.0));
    assert_eq!(
        rounded(next),
        Some([0.0, 320.0 - SPACE, 150.0, right_end, last].map(f32::round))
    );
    let next = after(&paper, &next.unwrap()).unwrap();
    assert_eq!((next.page, next.area.top), (1, 100.0 - SPACE));
    // From something over both.
    let next = after(&paper, &part(90.0, 500.0, 80.0, 100.0));
    assert_eq!(
        rounded(next),
        Some([0.0, LEFT - SPACE, 100.0, right_end, last].map(f32::round))
    );
    // An empty page is shown whole, and there the paper ends.
    let next = after(
        &paper,
        &Part {
            page: 1,
            area: Rect {
                left: 80.0,
                top: 90.0,
                right: 520.0,
                bottom: 109.0 + SPACE,
            },
        },
    );
    let next = next.unwrap();
    assert_eq!((next.page, next.area), (2, paper.0[2].page));
    assert_eq!(after(&paper, &next), None);

    // As wide as the column it is in.
    let wide = |left, right| rounded(Some(in_column(&paper, &part(left, right, 130.0, 150.0))));
    let row = |left: f32, right: f32| Some([0.0, left, 130.0, right, 150.0].map(f32::round));
    assert_eq!(wide(90.0, 200.0), row(LEFT - SPACE, left_end));
    assert_eq!(wide(330.0, 400.0), row(320.0 - SPACE, right_end));
    assert_eq!(wide(90.0, 500.0), row(LEFT - SPACE, right_end));
    assert_eq!(
        wide(20.0, 200.0),
        row(20.0, left_end),
        "never less than before"
    );
    let unknown = Part {
        page: 9,
        ..part(90.0, 200.0, 1.0, 2.0)
    };
    assert_eq!(in_column(&paper, &unknown), unknown);
}

#[test]
fn a_target_that_is_nothing_known_shows_the_page_from_there() {
    let lines = columns();
    let paper = paper(&[&lines]);
    let area = |x: f32, y: f32| {
        let found = passage(&paper, 0, Some(Point { x, y })).unwrap();
        assert_eq!((found.kind, found.title), (Kind::Page, None));
        found.parts[0].area
    };
    let last = 120.0 + 12.0 * 19.0 + 9.0 + SPACE;
    // From the row on that is at this height or below it, in this column.
    let left = area(LEFT - 1.0, 207.0);
    assert_eq!((left.top, left.bottom), (204.0, last));
    assert!(
        (left.left, left.right) == (LEFT - SPACE, LEFT + 195.0 + SPACE),
        "{left:?}"
    );
    let right = area(318.0, 210.0);
    assert!(right.left > 300.0 && right.right > 500.0, "{right:?}");
    // Below all text there is little to show, so it is the end of the page.
    let end = area(LEFT, 700.0);
    assert_eq!(
        (end.left, end.right, end.bottom),
        (0.0, PAGE.width, PAGE.height)
    );
    assert_eq!(end.top, 640.0);
    let off = area(LEFT, -900.0);
    assert!(off.top <= 120.0 && off.bottom > 300.0, "{off:?}");
}

#[test]
fn footnotes_are_apart_from_the_text() {
    let mut lines: Vec<Line> = (0..20)
        .map(|line| (LEFT, 100.0 + 12.0 * line as f32, 10.0, FULL))
        .collect();
    lines.extend([
        (LEFT, 600.0, 5.0, "1"),
        (
            LEFT + 3.0,
            601.0,
            8.0,
            "A note in small letters at the foot of the page that is long",
        ),
        (LEFT, 611.0, 8.0, "and goes on."),
        (LEFT, 622.0, 5.0, "2"),
        (LEFT + 3.0, 623.0, 8.0, "Another note."),
    ]);
    let paper = paper(&[&lines]);
    assert_eq!(paper.0[0].columns[0].notes, 20);
    let found = at(&paper, 0, 600.0);
    assert_eq!((found.0, found.1.as_str()), (Kind::Footnote, ""));
    assert!((612.0..622.5).contains(&found.2[0].2), "{found:?}");
    let found = at(&paper, 0, 622.0);
    assert!(found.2[0].1 > 615.0, "{found:?}");
}

#[test]
fn headers_and_numbers_of_pages_are_left_out() {
    let text = |lines: &[Line]| -> Vec<String> {
        let mut all: Vec<Line> = (0..20)
            .map(|line| (LEFT, 100.0 + 12.0 * line as f32, 10.0, FULL))
            .collect();
        all.extend(lines);
        let rows = layout(&all).columns.remove(0).rows;
        let rows = rows.iter().map(Row::string);
        rows.filter(|row| row.trim() != FULL).collect()
    };
    let nothing: Vec<String> = Vec::new();
    assert_eq!(text(&[(300.0, 740.0, 10.0, "12")]), nothing);
    assert_eq!(text(&[(300.0, 740.0, 10.0, "xii")]), nothing);
    assert_eq!(text(&[(LEFT, 40.0, 10.0, "A. NOBODY 12")]), nothing);
    assert_eq!(text(&[(LEFT, 70.0, 10.0, "12 A. NOBODY")]), nothing);
    assert_eq!(
        text(&[(LEFT, 740.0, 8.0, "Journal of nothing 12")]),
        nothing
    );
    // The beginning of a section, a line without a number near the text, and one in it.
    assert_eq!(text(&[(LEFT, 70.0, 10.0, "*3 Results*")]), ["3 Results"]);
    assert_eq!(text(&[(LEFT, 75.0, 10.0, "Some words")]), ["Some words"]);
    assert_eq!(text(&[(LEFT, 740.0, 10.0, "Some words")]), ["Some words"]);
    assert_eq!(text(&[(300.0, 400.0, 10.0, "12")]), ["12"]);
}

#[test]
fn styles_come_from_the_names_of_fonts() {
    let style = |font: &str| {
        let char = |value: char, x: f32| Char {
            value,
            font: 0,
            size: 10.0,
            bounds: Rect {
                left: x,
                top: 100.0,
                right: x + 5.0,
                bottom: 109.0,
            },
        };
        let page = PageText {
            squares: Vec::new(),
            fonts: vec![font.into()],
            chars: vec![char('a', 80.0), char('b', 85.0)],
        };
        let layout = Layout::new(&TextLayer::new(page), PAGE);
        layout.columns[0].rows[0].text[0].1
    };
    for (font, wanted) in [
        ("ABCDEF+CMMI10", Style::Math),
        ("CMSY10", Style::Math),
        ("STIXMathJax", Style::Math),
        ("Symbol", Style::Math),
        ("ABCDEF+CMBX12", Style::Bold),
        ("TimesNewRomanPS-BoldMT", Style::Bold),
        ("CMCSC10", Style::Caps),
        ("SFTI1000", Style::Italic),
        ("Times-Italic", Style::Italic),
        ("CMR10", Style::Roman),
        ("Times-Roman", Style::Roman),
    ] {
        assert_eq!(style(font), wanted, "{font}");
    }
}

// The limits, each tried from both sides. The text is 450 points wide, its size is 10, and
// lines are 3 points apart.

/// A word of so many letters.
fn word(letters: usize) -> String {
    "a".repeat(letters)
}

/// Four full lines from 100 to 145, and these lines below them.
fn below_text(lines: &[(f32, f32, f32, String)]) -> Layout {
    let mut all: Vec<Line> = (0..4)
        .map(|line| (LEFT, 100.0 + 12.0 * line as f32, 10.0, FULL))
        .collect();
    let lines = lines
        .iter()
        .map(|(x, y, size, text)| (*x, *y, *size, &**text));
    all.extend(lines);
    let layout = layout(&all);
    assert_eq!((layout.em, layout.space.round()), (10.0, 3.0));
    layout
}

/// One line below the text. Its top is at 145 and so much space.
fn after_text(space: f32, left: f32, size: f32, text: String) -> Layout {
    below_text(&[(left, 145.0 + space, size, text)])
}

fn is_text_at(layout: &Layout, row: usize) -> bool {
    is_running_text(&layout.columns[0], row, layout)
}

#[test]
fn limits_of_running_text() {
    // Far below the other lines, so that it must be long enough by itself.
    let far = |left: f32, size: f32, text: String| {
        let layout = after_text(60.0, left, size, text);
        is_text_at(&layout, 4)
    };
    assert!(
        far(LEFT, 10.0, word(50)) && !far(LEFT, 10.0, word(49)),
        "0.55 of the width"
    );
    assert!(
        far(LEFT, 9.6, word(80)) && !far(LEFT, 9.4, word(80)),
        "its size"
    );
    assert!(far(LEFT + 39.0, 10.0, word(60)) && !far(LEFT + 41.0, 10.0, word(60)));
    let share = |letters: usize| format!("{}{}", word(letters), "1".repeat(80 - letters));
    assert!(
        far(LEFT, 10.0, share(29)) && !far(LEFT, 10.0, share(27)),
        "0.35 words"
    );

    // Parts beside each other, as in a table.
    let parts = |gap: f32, more: bool| {
        let mut lines = vec![
            (LEFT, 205.0, 10.0, word(30)),
            (LEFT + 150.0 + gap, 205.0, 10.0, word(30)),
        ];
        if more {
            lines.push((LEFT + 320.0 + gap, 205.0, 10.0, word(10)));
        }
        let layout = below_text(&lines);
        assert_eq!(layout.columns[0].rows[4].cells.len(), 2 + usize::from(more));
        is_text_at(&layout, 4)
    };
    assert!(
        parts(39.0, false) && !parts(41.0, false),
        "4 sizes between two parts"
    );
    assert!(!parts(20.0, true));

    // The last line of a paragraph is short.
    let short = |space: f32, inset: f32| {
        let layout = after_text(space, LEFT + inset, 10.0, word(10));
        is_text_at(&layout, 4)
    };
    assert!(
        short(5.6, 0.0) && !short(6.4, 0.0),
        "0.3 more than the usual space"
    );
    assert!(
        short(3.0, 4.6) && !short(3.0, 5.4),
        "half a size further right"
    );
    // One after a line that is none.
    let layout = below_text(&[(LEFT, 205.0, 10.0, word(10)), (LEFT, 217.0, 10.0, word(10))]);
    assert!(!is_text_at(&layout, 4) && !is_text_at(&layout, 5));
    assert!(is_text_at(&layout, 0));
}

#[test]
fn limits_of_captions_that_go_on() {
    let goes_on = |space: f32, size: f32, text: &str| {
        let layout = below_text(&[
            (LEFT, 205.0, 10.0, "Figure 1: A street".into()),
            (LEFT, 214.0 + space, size, text.into()),
        ]);
        let rows = &layout.columns[0].rows;
        goes_on_below(&layout, &rows[4], &rows[5])
    };
    assert!(goes_on(6.2, 10.0, "with lamps") && !goes_on(6.8, 10.0, "with lamps"));
    assert!(goes_on(3.0, 9.3, "with lamps") && !goes_on(3.0, 9.1, "with lamps"));
    assert!(goes_on(3.0, 10.7, "with lamps") && !goes_on(3.0, 10.9, "with lamps"));
    assert!(!goes_on(3.0, 10.0, "Table 1: Lamps"));
    let layout = below_text(&[
        (LEFT, 205.0, 10.0, "Table 1: Lamps".into()),
        (LEFT, 217.0, 10.0, "one".into()),
        (LEFT + 60.0, 217.0, 10.0, "two".into()),
        (LEFT + 120.0, 217.0, 10.0, "six".into()),
    ]);
    let rows = &layout.columns[0].rows;
    assert!(!goes_on_below(&layout, &rows[4], &rows[5]), "a table");
}

#[test]
fn limits_of_formulas() {
    // A line with so much space on both sides, of which this share are letters of words.
    let shown = |inset: usize, free: usize, share: f32, space: f32| {
        assert_eq!((450 - inset - free) % 5, 0, "{inset} {free}");
        let signs = (450 - inset - free) / 5;
        let letters = (signs as f32 * share).round() as usize;
        let text = format!("{}${}$", word(letters), word(signs - letters));
        let layout = after_text(space, LEFT + inset as f32, 10.0, text);
        layout.columns[0].rows[4].display
    };
    let far = 30.0;
    assert!(
        shown(13, 27, 0.4, far) && !shown(11, 29, 0.4, far),
        "further right than a paragraph"
    );
    assert!(
        shown(14, 26, 0.4, far) && !shown(16, 24, 0.4, far),
        "free at the end"
    );
    assert!(
        shown(26, 4, 0.4, far) && !shown(24, 1, 0.4, far),
        "or much further right"
    );
    assert!(
        shown(20, 50, 0.48, far) && !shown(20, 50, 0.52, far),
        "half of it words"
    );
    assert!(
        shown(41, 44, 0.6, far) && !shown(39, 46, 0.6, far),
        "in the middle"
    );
    assert!(shown(46, 44, 0.6, far) && !shown(46, 39, 0.6, far));
    assert!(shown(45, 45, 0.67, far) && !shown(45, 45, 0.73, far));
    assert!(
        shown(0, 50, 0.08, far) && !shown(0, 50, 0.12, far),
        "at the edge"
    );
    // The end of a paragraph can be nothing but signs.
    assert!(!shown(0, 400, 0.0, 6.6) && shown(0, 400, 0.0, 7.4));
    // Only if the line above it is full.
    let after = |free: f32| {
        let letters = ((450.0 - free) / 5.0) as usize;
        let layout = below_text(&[
            (
                LEFT + 450.0 - free - 5.0 * letters as f32,
                148.0,
                10.0,
                word(letters),
            ),
            (LEFT, 160.0, 10.0, "$aaaaaaaa$".into()),
        ]);
        layout.columns[0].rows[5].display
    };
    assert!(!after(19.0) && after(21.0));

    // With a number it may have more words.
    let numbered = |letters: usize| {
        let layout = below_text(&[
            (
                LEFT + 100.0,
                175.0,
                10.0,
                format!("{}${}$", word(letters), word(50 - letters)),
            ),
            (RIGHT - 15.0, 175.0, 10.0, "(1)".into()),
        ]);
        let row = &layout.columns[0].rows[4];
        assert_eq!(row.number.as_deref(), Some("(1)"));
        row.display
    };
    assert!(numbered(39) && !numbered(41));
}

#[test]
fn limits_of_numbers() {
    let sum = || "$aaaaaaaaaaaaaaaaaaaa$".to_owned();
    let number = |lines: &[(f32, f32, f32, String)]| {
        let layout = below_text(lines);
        let rows = &layout.columns[0].rows;
        (rows[4].number.clone(), rows.len())
    };
    let some = Some("(1)".to_owned());
    // At the right edge, or up to 1.5 sizes from it.
    let right = |free: f32| {
        let at = RIGHT - 15.0 - free;
        number(&[(200.0, 175.0, 10.0, sum()), (at, 175.0, 10.0, "(1)".into())]).0
    };
    assert_eq!((right(14.0), right(16.0)), (some.clone(), None));
    // At the left one.
    let left = |inset: f32, gap: f32| {
        let at = LEFT + inset;
        let formula = (at + 15.0 + gap, 175.0, 10.0, sum());
        number(&[(at, 175.0, 10.0, "(1)".into()), formula]).0
    };
    assert_eq!((left(49.0, 30.0), left(51.0, 30.0)), (some.clone(), None));
    assert_eq!((left(0.0, 11.0), left(0.0, 9.5)), (some.clone(), None));
    // Not before a sentence.
    let words = |letters: usize| {
        let text = format!("{}{}", word(letters), "1".repeat(20 - letters));
        number(&[
            (LEFT, 175.0, 10.0, "(1)".into()),
            (LEFT + 40.0, 175.0, 10.0, text),
        ])
        .0
    };
    assert_eq!((words(11), words(13)), (some.clone(), None));
    // In the line below, alone.
    let below = |space: f32, free: f32| {
        number(&[
            (LEFT + 20.0, 175.0, 10.0, format!("${}$", word(80))),
            (RIGHT - 15.0 - free, 184.0 + space, 10.0, "(1)".into()),
        ])
    };
    assert_eq!(below(9.5, 0.0), (some.clone(), 5));
    assert_eq!(below(10.5, 0.0), (None, 6));
    assert_eq!(below(5.0, 9.5), (some, 5));
    assert_eq!(below(5.0, 10.5), (None, 6));
    // Below text it is no number of that.
    let layout = below_text(&[(RIGHT - 15.0, 150.0, 10.0, "(1)".into())]);
    assert_eq!(layout.columns[0].rows[3].number, None);
}

/// Where a remark ends that begins at 175 and has a second line, short, 12 below. `next` is
/// the space above the third line, how far it is to the right, and what it says.
fn ends_before(above: f32, style: &str, next: (f32, f32, &str)) -> bool {
    let heading = "*Remark 1.* ";
    let first = format!("{heading}{style}{}{style}", word(79));
    let second = format!("{style}{}{style}", word(40));
    let top = 145.0 + above;
    let (space, inset, text) = next;
    let layout = below_text(&[
        (LEFT, top, 10.0, first),
        (LEFT, top + 12.0, 10.0, second),
        (LEFT + inset, top + 21.0 + space, 10.0, text.into()),
    ]);
    let paper = Paper(vec![layout], Vec::new());
    let found = at(&paper, 0, top);
    assert_eq!((found.0, found.1.as_str()), (Kind::Result, "Remark 1"));
    found.2[0].2 < top + 21.0 + space + 1.0
}

#[test]
fn limits_of_a_statement() {
    let more = "Some more words of it that are upright and long enough";
    let ends = |above: f32, space: f32, inset: f32| ends_before(above, "", (space, inset, more));
    assert!(
        !ends(3.0, 7.2, 0.0) && ends(3.0, 7.8, 0.0),
        "0.45 more than usual"
    );
    assert!(
        !ends(3.0, 5.6, 9.0) && ends(3.0, 6.4, 9.0),
        "0.3 further right"
    );
    assert!(
        !ends(3.0, 7.2, 7.5) && ends(3.0, 7.8, 7.5),
        "a little is not further right"
    );
    // With much space above it, there is as much below.
    assert!(
        !ends(17.0, 11.4, 0.0) && ends(17.0, 12.4, 0.0),
        "0.7 of that"
    );
    assert!(
        !ends(40.0, 13.6, 0.0) && ends(40.0, 14.4, 0.0),
        "but only up to 2 sizes"
    );
    assert!(ends(17.0, 8.0, 9.0), "not further right");

    // In italics.
    let italic = |space: f32, text: &str| ends_before(17.0, "/", (space, 0.0, text));
    assert!(!italic(19.0, "/more words/") && !italic(40.0, "/more words/"));
    // Upright letters end it, but not a few in a formula.
    assert!(italic(3.0, "aaaaaa 11 11 11") && !italic(3.0, "aaaaa 11 11 11"));
    assert!(italic(3.0, "/aaaa/ aaaaaaaaa 11") && !italic(3.0, "/aaaa/ aaaaaaaa 11"));
    // Without words, only the space says it.
    assert!(!italic(19.0, "aaaaa 11 11 11") && italic(21.0, "aaaaa 11 11 11"));
    // Two lines are looked at if there are few letters beside the heading.
    let of = |first: &str, second: &str| {
        let layout = below_text(&[
            (LEFT, 162.0, 10.0, format!("*Lemma 1.* {first}")),
            (LEFT, 174.0, 10.0, second.into()),
            (LEFT, 186.0, 10.0, FULL.into()),
        ]);
        let found = at(&Paper(vec![layout], Vec::new()), 0, 162.0);
        found.2[0].2 < 190.0
    };
    assert!(of("Let us", "/go on in italics here/") && of("/go on in italics here/", "/more/"));
    assert!(!of("Let us go", "on without any italics here"));
    let letters = |count: usize| of(&format!("/{}/", word(count)), &word(60));
    assert!(letters(26), "it is in italics, whatever follows");
    assert!(!letters(20));
}

/// After a formula there is some space in any case.
#[test]
fn limits_after_a_formula() {
    let ends = |space: f32, inset: f32, text: &str| {
        let layout = below_text(&[
            (LEFT, 162.0, 10.0, format!("*Remark 1.* {}", word(79))),
            (250.0, 180.0, 10.0, "$aaaaaaaaaa$".into()),
            (LEFT + inset, 189.0 + space, 10.0, text.into()),
        ]);
        let found = at(&Paper(vec![layout], Vec::new()), 0, 162.0);
        found.2[0].2 < 189.0 + space + 1.0
    };
    let more = "Some more words of it that are upright and long enough";
    assert!(!ends(24.0, 0.0, more) && ends(26.0, 0.0, more));
    assert!(
        !ends(9.0, 7.5, more) && ends(9.0, 8.5, more),
        "a new paragraph"
    );
    assert!(!ends(9.0, 15.0, "(i) an entry of a list"));
}

/// At the top of a page nothing shows how far away the text above is.
#[test]
fn a_statement_goes_on_over_the_page_unless_a_paragraph_begins() {
    let parts = |last: usize, inset: f32, style: &str, next: &str| {
        let mut first: Vec<(f32, f32, f32, String)> = Vec::new();
        first.push((
            LEFT,
            700.0,
            10.0,
            format!("*Remark 1.* {style}{}{style}", word(79)),
        ));
        first.push((LEFT, 712.0, 10.0, format!("{style}{}{style}", word(last))));
        let first = below_text(&first);
        let second = layout(&[
            (LEFT + inset, 100.0, 10.0, next),
            (LEFT, 112.0, 10.0, FULL),
            (LEFT, 124.0, 10.0, FULL),
        ]);
        at(&Paper(vec![first, second], Vec::new()), 0, 700.0)
            .2
            .len()
    };
    let text = &FULL[..80];
    assert_eq!(
        (parts(50, 15.0, "", text), parts(50, 7.5, "", text)),
        (1, 2)
    );
    // The last line on the page is full, or nearly.
    assert_eq!(
        (parts(87, 15.0, "", text), parts(85, 15.0, "", text)),
        (2, 1)
    );
    // It may still end a sentence, and then a paragraph has ended there.
    let sentence = |next: &str, inset: f32| {
        let last = format!("{}.", &FULL[..86]);
        let first = [
            (
                LEFT,
                700.0,
                10.0,
                "*Remark 1.* Usual words fill the first line of a remark up to its end here",
            ),
            (LEFT, 712.0, 10.0, last.as_str()),
        ];
        let lines: Vec<(f32, f32, f32, String)> = first
            .iter()
            .map(|(x, y, size, text)| (*x, *y, *size, (*text).to_owned()))
            .collect();
        let second = layout(&[
            (LEFT + inset, 100.0, 10.0, next),
            (LEFT, 112.0, 10.0, FULL),
            (LEFT, 124.0, 10.0, FULL),
        ]);
        at(
            &Paper(vec![below_text(&lines), second], Vec::new()),
            0,
            700.0,
        )
        .2
        .len()
    };
    assert_eq!((sentence(text, 15.0), sentence(text, 0.0)), (1, 2));
    assert_eq!(parts(50, 15.0, "", "(i) an entry of a list"), 2);
    assert_eq!(parts(50, 15.0, "/", "/more of the statement/"), 2);
}

#[test]
fn limits_of_a_target() {
    // So far above a remark that ends the page.
    let kind = |above: f32| {
        let layout = below_text(&[(LEFT, 300.0, 10.0, "*Remark 1.* Some words".into())]);
        let paper = Paper(vec![layout], Vec::new());
        let point = Point {
            x: 79.0,
            y: 300.0 - above,
        };
        passage(&paper, 0, Some(point)).unwrap().kind
    };
    assert_eq!((kind(59.0), kind(61.0)), (Kind::Result, Kind::Page));
    // A target left behind at the foot of the page before.
    let first = below_text(&[]);
    let second = layout(&[
        (LEFT, 100.0, 10.0, "*Lemma 1.* /Some words in italics/"),
        (LEFT, 118.0, 10.0, FULL),
        (LEFT, 130.0, 10.0, FULL),
    ]);
    let paper = Paper(vec![first, second], Vec::new());
    let found = at(&paper, 0, 200.0);
    assert_eq!(
        (found.1.as_str(), found.2.len(), found.2[0].0),
        ("Lemma 1", 1, 1)
    );
    // Nothing follows on the last page.
    assert_eq!(at(&paper, 1, 300.0).0, Kind::Page);
}

fn column_of(lines: &[(f32, &str)]) -> Layout {
    let lines = lines.iter().enumerate();
    let lines =
        lines.map(|(i, (inset, text))| (LEFT + inset, 100.0 + 12.0 * i as f32, 10.0, *text));
    layout(&lines.collect::<Vec<_>>())
}

#[test]
fn limits_of_hanging_entries() {
    let full = |free: usize| word(90 - free);
    let hanging = |free: usize, inset: f32| {
        let first = full(free);
        let layout = column_of(&[
            (0.0, FULL),
            (0.0, FULL),
            (0.0, &first),
            (inset, "aaaa aaaa"),
        ]);
        hangs(&layout.columns[0], 10.0)
    };
    // Two full lines without one further right come before it, so it takes two of these.
    assert!(!hanging(0, 15.0));
    let pairs = |free: usize, inset: f32| {
        let first = full(free);
        let layout = column_of(&[
            (0.0, &first),
            (inset, "aaaa aaaa"),
            (0.0, &first),
            (inset, "aaaa aaaa"),
            (0.0, FULL),
        ]);
        hangs(&layout.columns[0], 10.0)
    };
    assert!(pairs(3, 15.0) && !pairs(5, 15.0), "the first line is full");
    assert!(
        pairs(0, 7.5) && !pairs(0, 6.5),
        "the second is further right"
    );
    assert!(pairs(0, 39.0) && !pairs(0, 41.0), "but not very far");
}

#[test]
fn limits_of_entries_without_a_label() {
    let entry = "A. Nobody. aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let is = |inset: f32, text: &str| {
        let layout = column_of(&[
            (0.0, entry),
            (15.0, "aaaa aaaa"),
            (0.0, entry),
            (15.0, "aaaa aaaa"),
            (inset, text),
        ]);
        is_reference(&layout.columns[0], 4, 10.0)
    };
    assert!(is(0.0, entry) && is(4.5, entry) && !is(5.5, entry));
    assert!(!is(0.0, "usual words that are no entry"));
    assert!(!is(0.0, "A. N. 11111111111111111111"), "hardly any words");
    // Not where nothing hangs, unless a title says what it is.
    let layout = column_of(&[(0.0, FULL), (0.0, FULL), (0.0, FULL), (0.0, entry)]);
    assert!(!is_reference(&layout.columns[0], 3, 10.0));
    let layout = column_of(&[
        (0.0, "*References*"),
        (0.0, FULL),
        (0.0, FULL),
        (0.0, "words"),
    ]);
    assert!(is_reference(&layout.columns[0], 3, 10.0));
    assert!(is_reference(
        &column_of(&[(0.0, "[1] words")]).columns[0],
        0,
        10.0
    ));
}

/// Where the entry at 175 ends, if this comes so much further down and to the right.
#[test]
fn limits_between_two_entries() {
    let ends = |first: &str, inset: f32, space: f32, next: &str| {
        let layout = below_text(&[
            (LEFT, 175.0, 10.0, first.into()),
            (LEFT + inset, 184.0 + space, 10.0, next.into()),
            (LEFT, 300.0, 10.0, FULL.into()),
        ]);
        let found = at(&Paper(vec![layout], Vec::new()), 0, 175.0);
        assert_eq!(found.0, Kind::Reference, "{first}");
        found.2[0].2 < 184.0 + space + 1.0
    };
    let (one, two) = ("[1] A. Nobody, A paper", "[2] B. Nobody, Another");
    assert!(ends(one, 0.0, 3.0, two));
    assert!(
        ends(one, 24.0, 3.0, two) && !ends(one, 26.0, 3.0, two),
        "labels are aligned"
    );
    assert!(!ends(one, 20.0, 14.0, "and more") && ends(one, 20.0, 16.0, "and more"));
    // "[3]" can also be the beginning of a line of "7."
    assert!(!ends("[1] A. Nobody, A paper", 0.0, 3.0, "7. and more"));
}

/// A figure in the space from 145 on, with what is written in it, its caption and the text
/// that follows. Returns the top and the bottom of what is shown.
fn figure(caption: &str, at_caption: f32, text_below: f32, target: f32) -> (Kind, f32, f32) {
    let layout = below_text(&[
        (LEFT, at_caption, 10.0, caption.into()),
        (LEFT, text_below, 10.0, FULL.into()),
        (LEFT, text_below + 12.0, 10.0, FULL.into()),
        (LEFT, text_below + 24.0, 10.0, FULL.into()),
    ]);
    let paper = Paper(vec![layout], Vec::new());
    let point = Point { x: 79.0, y: target };
    let found = passage(&paper, 0, Some(point)).unwrap();
    let area = found.parts[0].area;
    assert_eq!((area.left, area.right), (LEFT - SPACE, RIGHT + SPACE));
    (found.kind, area.top.round(), area.bottom.round())
}

#[test]
fn limits_of_figures() {
    let kind = Kind::Figure;
    let caption = "Figure 1: A street";
    // Above the caption, up to the text.
    let above = (kind, 146.0, 312.0);
    assert_eq!(figure(caption, 300.0, 330.0, 297.0), above);
    assert_eq!(
        figure(caption, 300.0, 330.0, 250.0),
        (kind, 250.0, 312.0),
        "from the target on"
    );
    assert_eq!(figure(caption, 300.0, 330.0, 274.0), (kind, 274.0, 312.0));
    // The target is inside of the caption, between its number and its title.
    assert_eq!(figure(caption, 300.0, 330.0, 320.0), above);
    // There is hardly any space above it, so the figure is below.
    assert_eq!(figure(caption, 169.0, 330.0, 166.0), (kind, 166.0, 329.0));
    assert_eq!(figure(caption, 172.0, 330.0, 169.0), (kind, 146.0, 184.0));
    // Nor below it.
    assert_eq!(figure(caption, 169.0, 190.0, 166.0), (kind, 146.0, 181.0));

    // The rows of a table are below its title.
    let table = |target: f32| {
        let layout = below_text(&[
            (LEFT, 200.0, 10.0, "Table 1: Streets".into()),
            (LEFT, 220.0, 10.0, "one".into()),
            (LEFT + 100.0, 220.0, 10.0, "two".into()),
            (LEFT + 200.0, 220.0, 10.0, "six".into()),
            (LEFT, 260.0, 10.0, FULL.into()),
        ]);
        let paper = Paper(vec![layout], Vec::new());
        let point = Point { x: 79.0, y: target };
        let found = passage(&paper, 0, Some(point)).unwrap();
        let area = found.parts[0].area;
        (
            found.kind,
            found.title.unwrap(),
            area.top.round(),
            area.bottom.round(),
        )
    };
    let title = || "Table 1".to_owned();
    assert_eq!(table(197.0), (Kind::Table, title(), 197.0, 259.0));
    assert_eq!(table(212.0), (Kind::Table, title(), 197.0, 259.0));
    assert_eq!(table(160.0), (Kind::Table, title(), 160.0, 212.0));
}

/// A statement goes on after a figure at the top of the next page.
#[test]
fn a_figure_at_the_top_is_passed_over() {
    let first = below_text(&[
        (LEFT, 700.0, 10.0, format!("*Lemma 1.* /{}/", word(79))),
        (LEFT, 712.0, 10.0, format!("/{}/", word(90))),
    ]);
    let figure = |table: bool| {
        let mut lines: Vec<Line> = vec![(LEFT, 200.0, 10.0, "Figure 1: A street with")];
        lines.push((LEFT, 212.0, 10.0, "two lines."));
        if table {
            lines[0].3 = "Table 1: A street with";
            for x in [0.0, 100.0, 200.0] {
                lines.push((LEFT + x, 230.0, 10.0, "one"));
            }
        }
        lines.extend([
            (LEFT, 260.0, 10.0, "/The rest of the statement in italics is here, and it is a line that is long enough/"),
            (LEFT, 280.0, 10.0, FULL),
            (LEFT, 292.0, 10.0, FULL),
        ]);
        layout(&lines)
    };
    for table in [false, true] {
        let paper = Paper(vec![first.clone(), figure(table)], Vec::new());
        let found = at(&paper, 0, 700.0);
        assert_eq!(found.2.len(), 2, "{found:?}");
        assert!(covers(found.2[1], 260.0, 260.0), "{found:?}");
    }
}

#[test]
fn limits_of_columns() {
    // So many lines beside each other, and so many over both columns.
    let count = |beside: usize, over: usize| {
        let mut lines = Vec::new();
        for line in 0..beside {
            let y = 100.0 + 12.0 * line as f32;
            lines.push((LEFT, y, 10.0, word(40)));
            lines.push((LEFT + 250.0, y, 10.0, word(40)));
        }
        for line in 0..over {
            lines.push((LEFT, 400.0 + 12.0 * line as f32, 10.0, word(90)));
        }
        let lines: Vec<Line> = lines
            .iter()
            .map(|(x, y, s, t)| (*x, *y, *s, &**t))
            .collect();
        layout(&lines).columns.len()
    };
    assert_eq!((count(5, 0), count(4, 0)), (3, 1));
    assert_eq!(
        (count(9, 3), count(9, 4)),
        (3, 1),
        "hardly anything goes over the space"
    );
    // Short words beside each other are no columns.
    let short: Vec<Line> = (0..9)
        .flat_map(|line| {
            let y = 100.0 + 12.0 * line as f32;
            [(LEFT, y, 10.0, "aaaa"), (LEFT + 250.0, y, 10.0, "aaaa")]
        })
        .chain([(LEFT, 400.0, 10.0, FULL)])
        .collect();
    assert_eq!(layout(&short).columns.len(), 1);
}

#[test]
fn limits_of_headers_and_footers() {
    let rows = |lines: &[Line]| {
        let mut all: Vec<Line> = (0..20)
            .map(|line| (LEFT, 120.0 + 12.0 * line as f32, 10.0, FULL))
            .collect();
        all.extend(lines);
        layout(&all).columns[0].rows.len() - 20
    };
    // With the number of the page, up to 0.12 of its height, which is 96.
    assert_eq!(rows(&[(LEFT, 86.0, 10.0, "A. Nobody 12")]), 0);
    assert_eq!(rows(&[(LEFT, 88.0, 10.0, "A. Nobody 12")]), 1);
    // In capitals or in small letters up to 0.16, which is 128, but the text begins at 120.
    assert_eq!(rows(&[(LEFT, 98.0, 10.0, "A. NOBODY AND B. NOBODY 12")]), 0);
    assert_eq!(rows(&[(LEFT, 98.0, 10.0, "12 A. NOBODY")]), 0);
    assert_eq!(rows(&[(LEFT, 98.0, 7.0, "A. Nobody 12")]), 0);
    // Above a bibliography in smaller letters. A title is larger still.
    assert_eq!(rows(&[(LEFT, 98.0, 11.0, "12 A. NOBODY")]), 0);
    assert_eq!(rows(&[(LEFT, 98.0, 12.0, "12 A. NOBODY")]), 1);
    assert_eq!(rows(&[(LEFT, 98.0, 10.0, "A. NOBODY AND B. NOBODY")]), 1);
    assert_eq!(rows(&[(LEFT, 98.0, 7.0, "A. Nobody")]), 1);
    assert_eq!(rows(&[(LEFT, 98.0, 10.0, "X = 12")]), 1);
    // Without one, up to 0.07, which is 56.
    assert_eq!(rows(&[(LEFT, 46.0, 10.0, "A. Nobody")]), 0);
    assert_eq!(rows(&[(LEFT, 48.0, 10.0, "A. Nobody")]), 1);
    // A title is larger than the text.
    assert_eq!(rows(&[(LEFT, 46.0, 10.4, "A. Nobody")]), 0);
    assert_eq!(rows(&[(LEFT, 45.0, 10.8, "A. Nobody")]), 1);
    // Below 0.86 of the height, which is 688, if it has a number and is short.
    assert_eq!(rows(&[(LEFT, 689.0, 10.0, "A. Nobody 12")]), 0);
    assert_eq!(rows(&[(LEFT, 687.0, 10.0, "A. Nobody 12")]), 1);
    // The number alone, below 0.75, which is 600.
    assert_eq!(rows(&[(300.0, 601.0, 10.0, "12")]), 0);
    assert_eq!(rows(&[(300.0, 599.0, 10.0, "12")]), 1);
    assert_eq!(rows(&[(300.0, 601.0, 10.0, "1234")]), 0);
    assert_eq!(rows(&[(300.0, 601.0, 10.0, "12345")]), 1);
}

/// Whether a row at 205, made of these parts, is the title of a section.
fn is_title(size: f32, parts: &[(f32, &str)]) -> bool {
    let parts = parts.iter();
    let parts = parts.map(|(left, text)| (LEFT + left, 205.0, size, (*text).to_owned()));
    let layout = below_text(&parts.collect::<Vec<_>>());
    headings::section(&layout.columns[0].rows[4], &layout)
}

#[test]
fn a_title_is_no_table_and_no_formula() {
    let cells = [
        (0.0, "*Aaaa*"),
        (60.0, "*Aaaa*"),
        (120.0, "*Aaaa*"),
        (180.0, "*Aaaa*"),
    ];
    assert!(is_title(10.0, &cells[..3]) && !is_title(10.0, &cells));
    assert!(
        !is_title(10.0, &[(100.0, "*Aaaaaaaa*"), (435.0, "(1)")]),
        "it has a number"
    );
    let formula = "*Aaaaaaaa*$aaaaaaaaaa$";
    assert!(!is_title(10.0, &[(100.0, formula)]) && is_title(12.0, &[(100.0, formula)]));
}

#[test]
fn targets_that_are_no_numbers_and_empty_pages() {
    let layout = below_text(&[(LEFT, 175.0, 10.0, "*Remark 1.* Some words".into())]);
    let paper = Paper(vec![layout, Layout::new(&layer(&[]), PAGE)], Vec::new());
    let point = |x: f32, y: f32| Some(Point { x, y });
    for odd in [point(f32::NAN, 172.0), point(79.0, f32::NAN)] {
        let found = passage(&paper, 0, odd).unwrap();
        assert_eq!(
            (found.kind, found.parts[0].area),
            (Kind::Page, paper.0[0].page)
        );
    }
    let empty = passage(&paper, 1, point(100.0, 300.0)).unwrap().parts[0].area;
    assert_eq!(
        (empty.top, empty.bottom, empty.right),
        (300.0, 800.0, 600.0)
    );
}

#[test]
fn what_goes_over_both_columns_is_found_from_either() {
    let mut lines = columns();
    lines.push((
        LEFT,
        600.0,
        10.0,
        "*Lemma 7.* aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ));
    let paper = paper(&[&lines]);
    for x in [79.0, 319.0] {
        let found = passage(&paper, 0, Some(Point { x, y: 570.0 })).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lemma 7"));
    }
    // Further up it is not next.
    let found = passage(&paper, 0, Some(Point { x: 79.0, y: 207.0 })).unwrap();
    assert!(found.parts[0].area.right < 300.0, "{found:?}");
}

#[test]
fn a_statement_goes_on_from_the_right_column_to_the_next_page() {
    let mut lines = columns();
    let last = lines.len() - 1;
    lines[last].3 = "*Lemma 7.* /Usual words of a line that/";
    let next: Vec<Line> = vec![
        (
            LEFT,
            100.0,
            10.0,
            "/and here is the rest of it in italics./",
        ),
        (LEFT, 118.0, 10.0, FULL),
        (LEFT, 130.0, 10.0, FULL),
    ];
    // Between them there may be a page with nothing but a figure.
    let figure: Vec<Line> = vec![(LEFT, 300.0, 10.0, "Figure 1: A street")];
    for pages in [vec![&lines, &next], vec![&lines, &figure, &next]] {
        let pages: Vec<&[Line]> = pages.into_iter().map(Vec::as_slice).collect();
        let paper = paper(&pages);
        let y = lines[last].1 - 3.0;
        let found = passage(&paper, 0, Some(Point { x: 319.0, y })).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lemma 7"));
        let on: Vec<usize> = found.parts.iter().map(|part| part.page).collect();
        assert_eq!(on, [0, pages.len() - 1]);
        assert!(found.parts[1].area.bottom < 118.0);
    }
}

#[test]
fn a_target_below_a_caption_belongs_to_it() {
    let title = |target: f32| {
        let layout = below_text(&[
            (LEFT, 200.0, 10.0, "Table 1".into()),
            (LEFT, target + 2.0, 10.0, "*Lemma 1.* Some words".into()),
        ]);
        let paper = Paper(vec![layout], Vec::new());
        at(&paper, 0, target + 3.0).1
    };
    // The caption ends at 209.
    assert_eq!(
        (title(212.0), title(222.0)),
        ("Table 1".into(), "Table 1".into())
    );
    assert_eq!(title(226.0), "Lemma 1");
}

#[test]
fn more_limits_of_a_statement() {
    let ends = |lines: &[(f32, f32, f32, String)], top: f32, before: f32| {
        let found = at(&Paper(vec![below_text(lines)], Vec::new()), 0, top);
        assert_eq!(found.0, Kind::Result);
        found.2[0].2 < before + 1.0
    };
    // The space below a formula says nothing about the one below the statement.
    let remark = |after: f32, next: &str| {
        [
            (250.0, 175.0, 10.0, "$aaaaaaaaaa$".to_owned()),
            (LEFT, 201.0, 10.0, format!("*Remark 1.* {}", word(79))),
            (LEFT, 213.0, 10.0, word(40)),
            (LEFT, 222.0 + after, 10.0, next.to_owned()),
        ]
    };
    let more = "Some more words of it that are upright and long enough";
    assert!(!ends(&remark(7.2, more), 201.0, 229.2) && ends(&remark(8.2, more), 201.0, 230.2));
    assert!(ends(&remark(3.0, "Figure 1: A street"), 201.0, 225.0));
}

#[test]
fn more_limits_between_two_entries() {
    let ends = |inset: f32| {
        let layout = below_text(&[
            (LEFT + 5.0, 175.0, 10.0, "[1] A. Nobody, A paper".into()),
            (LEFT + inset, 187.0, 10.0, "[2] B. Nobody, Another".into()),
        ]);
        at(&Paper(vec![layout], Vec::new()), 0, 175.0).2[0].2 < 188.0
    };
    assert!(ends(28.0) && !ends(31.0));

    let hanging = |inset: f32| {
        let entry = format!("A. Nobody, {}", word(79));
        let mut lines = Vec::new();
        for (i, left) in [0.0, 15.0, 0.0, 15.0, 0.0, inset].into_iter().enumerate() {
            let text = if left == 0.0 {
                entry.clone()
            } else {
                "aaaa aaaa".into()
            };
            lines.push((LEFT + left, 100.0 + 12.0 * i as f32, 10.0, text));
        }
        let lines: Vec<Line> = lines
            .iter()
            .map(|(x, y, s, t)| (*x, *y, *s, &**t))
            .collect();
        at(&paper(&[&lines]), 0, 148.0).2[0].2 < 161.0
    };
    assert!(hanging(3.0) && !hanging(6.0));
    let first = |inset: f32| {
        let full = word(89);
        let layout = column_of(&[
            (0.0, "aaaa"),
            (inset, &full),
            (15.0, "aaaa aaaa"),
            (inset, &full),
            (15.0, "aaaa aaaa"),
        ]);
        hangs(&layout.columns[0], 10.0)
    };
    assert!(first(3.0) && !first(6.0));
}

#[test]
fn more_limits_of_formulas() {
    let shown = |upper: &str, number: bool, space: f32, target: f32| {
        let mut lines = vec![
            (220.0, 175.0, 10.0, upper.to_owned()),
            (220.0, 184.0 + space, 10.0, "$aaaa$".to_owned()),
        ];
        if number {
            lines.push((RIGHT - 15.0, 175.0, 10.0, "(1)".into()));
        }
        let found = at(&Paper(vec![below_text(&lines)], Vec::new()), 0, target);
        assert_eq!(found.0, Kind::Equation);
        (found.2[0].1 < 176.0, found.2[0].2 > 184.0 + space + 5.0)
    };
    assert_eq!(shown("$aaaaaa$", false, 14.0, 175.0), (true, true));
    assert_eq!(shown("$aaaaaa$", false, 17.0, 175.0), (true, false));
    // The one above has a number, and this one does not go on with it.
    assert_eq!(shown("$aaaaaa$", true, 5.0, 189.0), (false, true));
    assert_eq!(shown("$aaaaaa$", false, 5.0, 189.0), (true, true));
    // Just further right than the first line of a paragraph.
    let text = format!("{}${}$", word(33), word(49));
    let layout = after_text(30.0, LEFT + 11.6, 10.0, text);
    assert!(!layout.columns[0].rows[4].display);
}

#[test]
fn more_limits_of_figures() {
    let shown = |lines: &[(f32, f32, &str)], target: f32| {
        let lines = lines.iter();
        let lines = lines.map(|(left, top, text)| (LEFT + left, *top, 10.0, (*text).to_owned()));
        let layout = below_text(&lines.collect::<Vec<_>>());
        let paper = Paper(vec![layout], Vec::new());
        let point = Point { x: 79.0, y: target };
        let found = passage(&paper, 0, Some(point)).unwrap();
        let area = found.parts[0].area;
        (
            found.title.unwrap_or_default(),
            area.top.round(),
            area.bottom.round(),
        )
    };
    let one = |top: f32, bottom: f32| ("Figure 1".to_owned(), top, bottom);
    let caption = (0.0, 300.0, "Figure 1: A street");
    let table = |y: f32| [(0.0, y, "one"), (100.0, y, "two"), (200.0, y, "six")];
    // Nothing is below it.
    assert_eq!(shown(&[caption], 297.0), one(146.0, 312.0));
    assert_eq!(
        shown(&[caption, (0.0, 330.0, FULL)], 280.0),
        one(146.0, 312.0)
    );
    // Something of another one is below it.
    let [a, b, c] = table(330.0);
    assert_eq!(
        shown(&[caption, a, b, c, (0.0, 400.0, FULL)], 297.0),
        one(146.0, 312.0)
    );
    // The caption of another one is above it.
    let before = (0.0, 200.0, "Figure 7: A town");
    assert_eq!(
        shown(&[before, caption, (0.0, 330.0, FULL)], 297.0),
        one(210.0, 312.0)
    );
    // A table above its caption, with text or nothing below.
    let [a, b, c] = table(250.0);
    let caption = (0.0, 300.0, "Table 1: Streets");
    let one = |top: f32, bottom: f32| ("Table 1".to_owned(), top, bottom);
    assert_eq!(shown(&[a, b, c, caption], 297.0), one(146.0, 312.0));
    assert_eq!(
        shown(&[a, b, c, caption, (0.0, 330.0, FULL)], 297.0),
        one(146.0, 312.0)
    );
}

#[test]
fn the_usual_size_and_space() {
    // One line goes too far, so that the others seem to end early.
    let long = word(97);
    let mut lines: Vec<Line> = (0..6)
        .map(|line| (LEFT, 100.0 + 14.0 * line as f32, 10.0, FULL))
        .collect();
    lines.push((LEFT, 184.0, 10.0, &long));
    assert_eq!(layout(&lines).space.round(), 5.0);

    let em = |lines: &[(f32, &str, usize)]| {
        let lines = lines
            .iter()
            .flat_map(|(size, text, count)| (0..*count).map(move |_| (*size, *text)));
        let lines = lines.enumerate();
        let lines = lines.map(|(i, (size, text))| (LEFT, 100.0 + 20.0 * i as f32, size, text));
        layout(&lines.collect::<Vec<_>>()).em
    };
    let text = "aaaaaaaaaa";
    assert_eq!(
        em(&[(10.0, text, 5), (12.0, text, 3), (8.0, text, 3)]),
        10.0
    );
    assert_eq!(
        em(&[(10.0, text, 3), (12.0, text, 5), (8.0, text, 3)]),
        12.0
    );
    // Letters of formulas and numbers do not count.
    let others = [
        (10.0, text, 2),
        (8.0, "$aaaaaaaaaa$", 5),
        (6.0, "1111111111", 5),
    ];
    assert_eq!(em(&others), 10.0);
    // On a scan the sizes differ a little.
    let near = em(&[(10.0, text, 3), (10.15, text, 3), (12.0, text, 5)]);
    assert!((9.9..10.2).contains(&near), "{near}");
}

#[test]
fn small_signs_belong_to_the_nearest_line() {
    // Two lines whose tops are 150 and 170, and a small sign between them.
    let rows = |sign: &str, top: f32, lower: f32| {
        let layout = below_text(&[
            (LEFT, 157.0, 10.0, word(60)),
            (LEFT, lower, 10.0, word(60)),
            (LEFT + 350.0, top, 6.0, sign.to_owned()),
        ]);
        let signs = layout.columns[0].rows.iter().map(|row| row.string().len());
        signs.skip(4).collect::<Vec<_>>()
    };
    // The first line ends at 166. The sign is 5.4 high.
    assert_eq!(rows("n", 167.5, 177.0), [62, 60], "4 above the second");
    assert_eq!(rows("n", 170.0, 177.0), [60, 62], "4 below the first");
    assert_eq!(rows("n", 169.0, 200.0), [62, 60]);
    assert_eq!(rows("n", 174.0, 200.0).len(), 3, "too far from both");
    // A line of small letters is one of its own.
    assert_eq!(rows("aaaaaaaaaaaaaaaaaaaa", 167.5, 177.0).len(), 3);
}

#[test]
fn parts_of_a_formula_are_put_together() {
    // They overlap by a third.
    let rows = |a: &str, b: &str| {
        let layout = below_text(&[
            (LEFT, 175.0, 10.0, a.to_owned()),
            (LEFT + 100.0, 181.0, 10.0, b.to_owned()),
        ]);
        layout.columns[0].rows.len() - 4
    };
    let (text, formula) = ("aaaaaaaaaa", "aa$aaaaaaaa$");
    assert_eq!(rows(text, text), 2);
    assert_eq!(
        (
            rows(formula, formula),
            rows(formula, text),
            rows(text, formula)
        ),
        (1, 1, 1)
    );
}

#[test]
fn cells_and_raised_signs() {
    let cells = |gap: f32| {
        let layout = below_text(&[
            (LEFT, 175.0, 10.0, "aaaaaa".into()),
            (LEFT + 30.0 + gap, 175.0, 10.0, "aaaaaa".into()),
        ]);
        layout.columns[0].rows[4].cells.len()
    };
    assert_eq!((cells(8.5), cells(10.0)), (1, 2));

    let raised = |down: f32| {
        let layout = below_text(&[
            (LEFT, 300.0 + down, 5.0, "1".into()),
            (LEFT + 3.0, 300.0, 10.0, "aaaaaa".into()),
        ]);
        assert_eq!(layout.columns[0].rows.len(), 5);
        layout.columns[0].rows[4].raised
    };
    assert!(raised(0.0) && raised(1.0) && !raised(5.0));

    // A star at the start of a line of ordinary size is no footnote.
    let notes = |lines: &[(f32, f32, f32, String)]| below_text(lines).columns[0].notes;
    assert_eq!(notes(&[(LEFT, 175.0, 10.0, "∗ aaaaaa".into())]), 5);
    let small = (LEFT, 600.0, 8.0, "aaaaaa".into());
    let note = (LEFT, 612.0, 8.0, "∗ aaaaaa".into());
    assert_eq!(notes(&[small, note]), 5);
}

#[test]
fn numbers_that_stand_alone() {
    let number = |lines: &[(f32, f32, f32, String)]| {
        let rows = below_text(lines).columns.remove(0).rows;
        rows[4].number.clone()
    };
    let alone = |inset: f32| number(&[(LEFT + inset, 175.0, 10.0, "(1)".into())]);
    assert_eq!(
        (alone(0.0), alone(9.0), alone(20.0)),
        (Some("(1)".into()), Some("(1)".into()), None)
    );
    // The end of a formula in two parts is no number.
    let sum = (LEFT + 50.0, 175.0, 10.0, "$aaaaaaaa$".into());
    let more = (RIGHT - 60.0, 175.0, 10.0, "$aaaaaaaa$ (1)".into());
    assert_eq!(number(&[sum, more]), None);
}

#[test]
fn more_limits_of_columns() {
    let count = |left: usize, right_from: f32, right_lines: usize, over: usize| {
        let (short, long) = (word(left), word(40));
        let mut lines: Vec<Line> = Vec::new();
        for line in 0..9 {
            let y = 100.0 + 12.0 * line as f32;
            lines.push((LEFT, y, 10.0, &short));
            if line < right_lines {
                lines.push((right_from, y, 10.0, &long));
            }
        }
        for line in 0..over {
            lines.push((LEFT, 400.0 + 12.0 * line as f32, 10.0, FULL));
        }
        layout(&lines).columns.len()
    };
    assert_eq!(count(40, 330.0, 1, 0), 3, "one line in the second column");
    assert_eq!(count(40, 330.0, 0, 1), 1, "none");
    assert_eq!(count(32, 330.0, 9, 0), 3);
    assert_eq!(count(33, 275.0, 9, 1), 3, "the first one is narrow");
}

#[test]
fn more_limits_of_headers_and_footers() {
    let rows = |from: f32, lines: &[Line]| {
        let mut all: Vec<Line> = (0..20)
            .map(|line| (LEFT, from + 12.0 * line as f32, 10.0, FULL))
            .collect();
        all.extend(lines);
        layout(&all).columns[0].rows.len() - 20
    };
    // How far it is from the text.
    assert_eq!(rows(95.0, &[(LEFT, 76.5, 10.0, "A. Nobody 12")]), 0);
    assert_eq!(rows(95.0, &[(LEFT, 80.0, 10.0, "A. Nobody 12")]), 1);
    // A number in larger letters, and one right below the text.
    assert_eq!(rows(120.0, &[(300.0, 601.0, 12.0, "12")]), 0);
    assert_eq!(
        rows(
            120.0,
            &[(300.0, 601.0, 10.0, "12"), (LEFT, 592.5, 10.0, "aaaa aaaa")]
        ),
        1
    );
}

/// Both columns side by side would be too small to read in a box as wide as one of them.
#[test]
fn reading_on_begins_the_next_page_with_its_left_column() {
    let titled = columns();
    let lines = &titled[1..];
    let paper = paper(&[lines, lines, &titled]);
    let end = |page: usize| Part {
        page,
        area: Rect {
            left: 320.0,
            top: 300.0,
            right: 515.0,
            bottom: 120.0 + 12.0 * 19.0 + 9.0 + SPACE,
        },
    };
    let next = after(&paper, &end(0)).unwrap();
    assert_eq!(next.page, 1);
    assert_eq!(next.area.left.round(), LEFT - SPACE);
    assert_eq!(next.area.right.round(), LEFT + 195.0 + SPACE);
    let second = after(&paper, &next).unwrap();
    assert_eq!((second.page, second.area.left.round()), (1, 320.0 - SPACE));
    // What goes over both columns must not be cut in two.
    let whole = after(&paper, &end(1)).unwrap();
    assert_eq!(whole.page, 2);
    assert_eq!(whole.area.right.round(), 320.0 + 195.0 + SPACE);
}

/// "We say that this is /quite long and good/ if …": one line does not show how it is set.
#[test]
fn a_term_in_italics_does_not_make_the_statement_italic() {
    let words = "/quite a long and good term that is in italics and fills the line up to its end/";
    let first = format!("*Definition 4.* So /{}/", &words[1..words.len() - 1]);
    let lines = [
        (LEFT, 100.0, 10.0, first.as_str()),
        (LEFT, 112.0, 10.0, FULL),
        (LEFT, 124.0, 10.0, "if all of this is so."),
        (LEFT, 160.0, 10.0, FULL),
        (LEFT, 172.0, 10.0, FULL),
    ];
    check(
        &paper(&[&lines]),
        0,
        100.0,
        Kind::Result,
        "Definition 4",
        124.0,
    );
    // One line in italics is a statement of its own, if the text after it is not close.
    let lines = [
        (
            LEFT,
            100.0,
            10.0,
            "*Lemma 4.* /All the usual words are here and they are good./",
        ),
        (LEFT, 116.0, 10.0, FULL),
        (LEFT, 128.0, 10.0, FULL),
    ];
    check(&paper(&[&lines]), 0, 100.0, Kind::Result, "Lemma 4", 100.0);
}

/// The running head above a figure is no part of it.
#[test]
fn a_figure_at_the_top_begins_below_the_running_head() {
    let page = |head: &'static str| {
        let lines = [
            (LEFT, 60.0, 10.0, head),
            (LEFT, 300.0, 10.0, "Figure 1: A street"),
            (LEFT, 330.0, 10.0, FULL),
            (LEFT, 342.0, 10.0, FULL),
            (LEFT, 354.0, 10.0, FULL),
        ];
        at(&paper(&[&lines[usize::from(head.is_empty())..]]), 0, 300.0)
    };
    // 0.05 of the height of the page is 40.
    assert_eq!(page("").2[0].1, 40.0);
    let (kind, title, parts) = page("12 A. Nobody");
    assert_eq!((kind, title.as_str()), (Kind::Figure, "Figure 1"));
    assert_eq!(parts[0].1, 70.0);
}

/// The box of a large sign may reach far below what is seen of it.
#[test]
fn a_statement_does_not_reach_into_the_next_line() {
    let lines = [
        (
            LEFT,
            100.0,
            10.0,
            "*Lemma 4.* /All the usual words are here and they are good, so/",
        ),
        (LEFT + 50.0, 116.0, 10.0, "$x = y + z$"),
        (LEFT, 132.0, 10.0, FULL),
        (LEFT, 144.0, 10.0, FULL),
        (LEFT, 156.0, 10.0, FULL),
    ];
    let mut large = layer(&lines).page().clone();
    let sign = large
        .chars
        .iter_mut()
        .find(|c| c.bounds.top == 116.0 && c.value == 'x');
    sign.expect("the formula is there").bounds.bottom = 150.0;
    let layout = Layout::new(&TextLayer::new(large), PAGE);
    let (_, _, parts) = at(&Paper(vec![layout], Vec::new()), 0, 100.0);
    assert!((125.0..=132.0).contains(&parts[0].2), "{parts:?}");
}

/// The target of a formula may be higher than the last line above it.
#[test]
fn a_statement_in_italics_goes_on_past_the_target_of_a_formula() {
    let lines = [
        (
            LEFT,
            100.0,
            10.0,
            "*Lemma 4.* /All the usual words are here and they are good, so/",
        ),
        (LEFT, 112.0, 10.0, "/that we see that/"),
        (LEFT + 90.0, 130.0, 10.0, "$x = y + z$"),
        (LEFT, 160.0, 10.0, FULL),
        (LEFT, 172.0, 10.0, FULL),
    ];
    let mut paper = paper(&[&lines]);
    paper.1.push((0, Point { x: LEFT, y: 111.0 }));
    check(&paper, 0, 100.0, Kind::Result, "Lemma 4", 130.0);
}

fn model(page: usize, column: u8, top: f32) -> frakreader_model::Place {
    let area = Rect {
        left: LEFT,
        top,
        right: RIGHT,
        bottom: top + 9.0,
    };
    frakreader_model::Place { page, column, area }
}

/// The user has said where a statement ends.
#[test]
fn a_passage_ends_with_the_line_that_is_given() {
    let lines: Vec<Line> = (0..20)
        .map(|n| {
            let text = if n == 3 {
                "*Lemma 1.* /Kites fly./"
            } else {
                FULL
            };
            (LEFT, 100.0 + 12.0 * n as f32, 10.0, text)
        })
        .collect();
    let paper = paper(&[&lines, &lines]);
    let point = Point {
        x: LEFT - 1.0,
        y: 133.0,
    };
    let until = |end| {
        let found = passage_until(&paper, 0, Some(point), &end).unwrap();
        assert_eq!(found.title.as_deref(), Some("Lemma 1"));
        let parts = found.parts.iter();
        let parts = parts.map(|part| (part.page, part.area.top, part.area.bottom));
        parts.collect::<Vec<_>>()
    };
    let one = until(model(0, 0, 160.0));
    assert_eq!(one.len(), 1);
    assert!(
        (130.0..136.0).contains(&one[0].1) && (169.0..176.0).contains(&one[0].2),
        "{one:?}"
    );
    // Its first line alone.
    let least = until(model(0, 0, 136.0));
    assert!(least[0].2 < 150.0, "{least:?}");
    let two = until(model(1, 0, 112.0));
    assert_eq!(two.len(), 2);
    assert!(
        two[0].2 > 330.0 && (120.0..127.0).contains(&two[1].2),
        "{two:?}"
    );
    // The next page has to be read first.
    let short = Paper(vec![layout(&lines)], Vec::new());
    let missing = passage_until(&short, 0, Some(point), &model(1, 0, 112.0));
    assert_eq!(missing, Err(Needs(1)));
}

#[test]
fn a_passage_over_two_columns_has_a_part_for_each() {
    let paper = paper(&[&columns()]);
    let layout = &paper.0[0];
    let (left, right) = (&layout.columns[1], &layout.columns[2]);
    let first = &left.rows[left.rows.len() - 2];
    let point = Point {
        x: first.bounds.left,
        y: first.bounds.top - 2.0,
    };
    let end = frakreader_model::Place {
        page: 0,
        column: 2,
        area: right.rows[1].bounds,
    };
    let parts = passage_until(&paper, 0, Some(point), &end).unwrap().parts;
    assert_eq!(parts.len(), 2);
    assert!(parts[0].area.right < parts[1].area.left + 10.0);
    assert!(parts[1].area.bottom < right.rows[2].middle());
    // And the line at a point is one of the column that the point is in.
    let near = |x: f32, row: &Row| {
        let y = row.middle();
        line_near(layout, 0, Point { x, y }).map(|line| (line.column, line.area))
    };
    let (one, two) = (&left.rows[1], &right.rows[1]);
    assert_eq!(near(one.bounds.left + 5.0, one), Some((1, one.bounds)));
    assert_eq!(near(two.bounds.left + 5.0, two), Some((2, two.bounds)));
    // Behind the end of a short line it is still that line.
    assert_eq!(near(left.bounds.right - 1.0, one), Some((1, one.bounds)));
    assert_eq!(near(PAGE.width + 90.0, two), None);
    assert_eq!(super::column_of(layout, &one.bounds), 1);
    assert_eq!(super::column_of(layout, &two.bounds), 2);
    assert_eq!(
        super::column_of(layout, &layout.columns[0].rows[0].bounds),
        0
    );
}

#[test]
fn the_lines_of_a_page_come_in_the_order_of_reading() {
    let paper = paper(&[&columns()]);
    let layout = &paper.0[0];
    let all = lines(layout, 4);
    let count: usize = layout.columns.iter().map(|column| column.notes).sum();
    assert_eq!(all.len(), count);
    assert!(all.iter().all(|line| line.page == 4));
    // The title is over both columns, and then the left one is read to its end.
    let turns: Vec<u8> = all.iter().map(|line| line.column).collect();
    let mut changes = turns.clone();
    changes.dedup();
    assert_eq!(changes, [0, 1, 2]);
    for pair in all
        .windows(2)
        .filter(|pair| pair[0].column == pair[1].column)
    {
        assert!(pair[0].area.top <= pair[1].area.top);
    }
    // What is below both columns is read last.
    let mut with_foot = columns();
    with_foot.push((150.0, 400.0, 14.0, "*A line below both of the columns*"));
    let below = self::paper(&[&with_foot]);
    let foot = lines(&below.0[0], 0);
    let turns: Vec<u8> = foot.iter().map(|line| line.column).collect();
    assert_eq!((turns[0], turns[turns.len() - 1]), (0, 0), "{turns:?}");
    assert_eq!(foot.len(), all.len() + 1);
    assert!(foot[foot.len() - 1].area.top > 390.0);
    // Each is the one that a click there means.
    for line in &all {
        let middle = Point {
            x: line.area.left + 1.0,
            y: (line.area.top + line.area.bottom) / 2.0,
        };
        assert_eq!(line_near(layout, 4, middle), Some(*line));
    }
}

/// An example at the end of a page, whose last paragraph has ended there, and a paragraph on the
/// next page, below a figure or not. Says on how many pages the example is.
fn goes_over(name: &str, second: (f32, &str), with_figure: bool) -> usize {
    let first = below_text(&[
        (LEFT, 660.0, 10.0, format!("*{name} 1.* {}", word(75))),
        (LEFT, 672.0, 10.0, "ends in a short line.".into()),
        (LEFT + second.0, 684.0, 10.0, second.1.to_owned()),
        (LEFT, 696.0, 10.0, FULL.into()),
        (LEFT, 708.0, 10.0, "and it ends here.".into()),
    ]);
    let mut lines: Vec<Line> = Vec::new();
    if with_figure {
        lines.push((LEFT + 100.0, 200.0, 10.0, "Figure 1: A street"));
    }
    lines.extend([
        (LEFT + 15.0, 240.0, 10.0, &FULL[..87]),
        (LEFT, 252.0, 10.0, FULL),
        (LEFT, 290.0, 10.0, FULL),
        (LEFT, 302.0, 10.0, FULL),
    ]);
    let paper = Paper(vec![first, layout(&lines)], Vec::new());
    let found = at(&paper, 0, 660.0);
    if let Some(part) = found.2.get(1) {
        assert!(covers(*part, 240.0, 252.0), "{found:?}");
    }
    found.2.len()
}

/// Nothing at the top of a page shows whether an example goes on there. One that has had several
/// paragraphs already most often does.
#[test]
fn an_example_of_several_paragraphs_goes_on_over_the_page() {
    let paragraph = (15.0, &FULL[..87]);
    assert_eq!(goes_over("Example", paragraph, true), 2);
    assert_eq!(goes_over("Example", paragraph, false), 2);
    // One paragraph, or one with a list, says nothing. A remark is seldom that long.
    assert_eq!(goes_over("Example", (0.0, FULL), true), 1);
    assert_eq!(
        goes_over("Example", (15.0, "(i) an entry of a list"), true),
        1
    );
    assert_eq!(goes_over("Remark", paragraph, true), 1);
    assert_eq!(goes_over("Definition", paragraph, false), 1);
}

/// What is shown for a target at this height, with others that lead one line too high as well.
fn cited(lines: &[Line], y: f32) -> (Kind, String, (usize, f32, f32)) {
    let paper = Paper(vec![layout(lines)], vec![(0, Point { x: LEFT, y: 139.0 })]);
    let point = Point { x: LEFT, y };
    let found = passage(&paper, 0, Some(point)).expect("all pages are known");
    assert_eq!(found.parts.len(), 1, "{found:?}");
    let area = found.parts[0].area;
    let title = found.title.unwrap_or_default();
    (found.kind, title, (0, area.top, area.bottom))
}

#[track_caller]
fn cites(lines: &[Line], y: f32, label: &str, from: f32, to: f32) {
    let found = cited(lines, y);
    let is_it = (found.0, found.1.as_str()) == (Kind::Reference, label);
    assert!(
        is_it && covers(found.2, from, to),
        "wanted {label} from {from} to {to}: {found:?}"
    );
}

const LABELLED: [Line; 9] = [
    (LEFT, 100.0, 10.0, "*References*"),
    (
        LEFT,
        120.0,
        10.0,
        "[1] A. Nobody. The usual words of a paragraph follow one another here until it is full",
    ),
    (LEFT + 20.0, 132.0, 10.0, "(1999), 175-194."),
    (LEFT, 144.0, 10.0, "[2] B. Nobody. Another one, 2001."),
    (
        LEFT,
        156.0,
        10.0,
        "[3] C. Nobody. The usual words of a paragraph follow one another here until it is full",
    ),
    (
        LEFT + 20.0,
        168.0,
        10.0,
        "and it goes on for a second line that is as long as the first one was and full of words",
    ),
    (LEFT + 20.0, 180.0, 10.0, "175-194."),
    (
        LEFT,
        192.0,
        10.0,
        "[4] D. Nobody. The usual words of a paragraph follow one another here until it is full",
    ),
    (LEFT + 20.0, 204.0, 10.0, "and a second line, 2003."),
];

/// Links may lead onto the end of the entry before. Without the index nothing says what is meant, but
/// that the end of an entry is not.
#[test]
fn a_target_at_the_end_of_an_entry_means_the_next_one() {
    // On words, on digits that look like a formula, and on the line before the last one.
    cites(&LABELLED, 133.0, "[2]", 144.0, 144.0);
    cites(&LABELLED, 181.0, "[4]", 192.0, 204.0);
    cites(&LABELLED, 171.0, "[4]", 192.0, 204.0);
    // At the first line of an entry, that one is meant, however short it is.
    cites(&LABELLED, 118.0, "[1]", 120.0, 132.0);
    cites(&LABELLED, 121.0, "[1]", 120.0, 132.0);
    cites(&LABELLED, 141.0, "[2]", 144.0, 144.0);
    cites(&LABELLED, 145.0, "[2]", 144.0, 144.0);
    cites(&LABELLED, 154.0, "[3]", 156.0, 180.0);
    // The title is meant itself.
    assert_eq!(cited(&LABELLED, 98.0).0, Kind::Section);
}

/// An entry may go on at the top of a page, with only one more below it.
#[test]
fn one_label_is_enough() {
    let lines = [
        (
            LEFT + 20.0,
            60.0,
            10.0,
            "and it goes on here. Imaginary Press, 1999.",
        ),
        (LEFT, 72.0, 10.0, "[17] B. Nobody. The last one, 2001."),
    ];
    cites(&lines, 63.0, "[17]", 72.0, 72.0);
}

/// The names of the authors begin at the edge, and the rest further right.
#[test]
fn the_same_goes_for_entries_without_labels() {
    let hanging: Vec<(f32, f32, f32, String)> = LABELLED
        .iter()
        .map(|(left, top, size, text)| {
            let text = text.split_once("] ").map_or(*text, |(_, text)| text);
            // Lines that go on are full.
            let text = text.replace("until it is full", "until the line is full");
            (*left, *top, *size, text)
        })
        .collect();
    let hanging: Vec<Line> = hanging
        .iter()
        .map(|(left, top, size, text)| (*left, *top, *size, text.as_str()))
        .collect();
    cites(&hanging, 133.0, "", 144.0, 144.0);
    cites(&hanging, 181.0, "", 192.0, 204.0);
    for (y, from, to) in [
        (118.0, 120.0, 132.0),
        (141.0, 144.0, 144.0),
        (145.0, 144.0, 144.0),
        (154.0, 156.0, 180.0),
        (190.0, 192.0, 204.0),
    ] {
        cites(&hanging, y, "", from, to);
    }
    // Set apart by space alone.
    let apart: Vec<Line> = hanging
        .iter()
        .enumerate()
        .map(|(row, (_, top, size, text))| {
            let entry = [0, 1, 1, 2, 3, 3, 3, 4, 4][row];
            (LEFT, top + 8.0 * entry as f32, *size, *text)
        })
        .collect();
    cites(&apart, 142.0, "", 160.0, 160.0);
    cites(&apart, 158.0, "", 160.0, 160.0);
    cites(&apart, 207.0, "", 224.0, 236.0);
    cites(&apart, 178.0, "", 180.0, 204.0);
}

/// Labels end at the same place, so that "9." stands further right than "10." does.
#[test]
fn a_short_label_is_not_the_end_of_an_entry() {
    let long = "10. D. Nobody. The usual words of a paragraph follow one another here until the line is full";
    let lines: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, "*References*"),
        (
            LEFT + 5.0,
            120.0,
            10.0,
            "8. A. Nobody. The usual words follow one another here, 1998.",
        ),
        (LEFT + 5.0, 132.0, 10.0, "9. B. Nobody. Another one, 2001."),
        (LEFT, 144.0, 10.0, long),
        (LEFT + 15.0, 156.0, 10.0, "and a second line, 2003."),
        (LEFT, 168.0, 10.0, "11. E. Nobody. The last one, 2004."),
    ];
    cites(&lines, 130.0, "9.", 132.0, 132.0);
    cites(&lines, 157.0, "11.", 168.0, 168.0);
}

/// A line of a text may begin with a citation, and that is no entry.
#[test]
fn a_target_in_a_text_stays_there() {
    let lines: Vec<Line> = vec![
        (LEFT, 100.0, 10.0, FULL),
        (LEFT, 112.0, 10.0, FULL),
        (
            LEFT,
            124.0,
            10.0,
            "[12] shows that the usual words of a paragraph follow one another here until it is full",
        ),
        (LEFT, 136.0, 10.0, FULL),
        (LEFT, 148.0, 10.0, FULL),
    ];
    let found = cited(&lines, 110.0);
    assert_eq!((found.0, found.2.1), (Kind::Page, 110.0), "{found:?}");
}

/// Where the target is further up in an entry, nothing says what is meant. What is shown ends with the
/// entry, and not with the list.
#[test]
fn the_rest_of_an_entry_ends_where_the_next_one_begins() {
    let mut lines = LABELLED.to_vec();
    let long =
        "and it goes on for one more line that is as long as the first one was and full of words";
    lines.splice(
        5..6,
        (0..4).map(|row| (LEFT + 20.0, 168.0 + 12.0 * row as f32, 10.0, long)),
    );
    for line in &mut lines[9..] {
        line.1 += 36.0;
    }
    let found = cited(&lines, 169.0);
    assert!(found.2.2 < 228.0, "{found:?}");
}

/// Where an entry with a label ends: the lines after the first entry of this column.
#[track_caller]
fn last_entry(after: &[Line], to: f32) {
    let mut lines = vec![
        (LEFT, 100.0, 10.0, "*References*"),
        (
            LEFT,
            120.0,
            10.0,
            "[1] A. Nobody. The usual words of a paragraph follow one another here until it is full",
        ),
        (LEFT + 20.0, 132.0, 10.0, "and a second line, 1999."),
        (
            LEFT,
            144.0,
            10.0,
            "[2] B. Nobody. The usual words of a paragraph follow one another here until it is full",
        ),
    ];
    lines.extend(after);
    cites(&lines, 141.0, "[2]", 144.0, to);
}

/// The addresses of the authors come after the last entry, often in smaller letters and with little
/// space.
#[test]
fn addresses_are_no_part_of_the_last_entry() {
    let second = (LEFT + 20.0, 156.0, 10.0, "and a second line, 2001.");
    last_entry(&[second], 156.0);
    // Further to the left than entries go on, in small capitals, or far below.
    last_entry(
        &[
            second,
            (
                LEFT,
                173.0,
                10.0,
                "Department of Kites, University of the Town",
            ),
        ],
        156.0,
    );
    last_entry(
        &[
            second,
            (LEFT + 20.0, 173.0, 10.0, "^DEPARTMENT OF KITES, THE TOWN^"),
        ],
        156.0,
    );
    last_entry(
        &[
            second,
            (LEFT + 20.0, 184.0, 10.0, "Department of Kites, the Town"),
        ],
        156.0,
    );
    // A line of the entry with large signs, and one with a little more space above it.
    let large = (LEFT + 20.0, 168.0, 13.0, "decompositions 31 (1990)");
    last_entry(&[second, large], 170.0);
    let lower = (LEFT + 20.0, 171.0, 10.0, "and a third line.");
    last_entry(&[second, lower], 171.0);
}

/// What an entry at the end of a page shows of the next one.
#[test]
fn an_entry_goes_on_after_a_page_break_only_where_it_would() {
    let first = |last: &'static str| {
        layout(&[
            (LEFT, 100.0, 10.0, "*References*"),
            (
                LEFT,
                120.0,
                10.0,
                "[1] A. Nobody. The usual words of a paragraph follow one another here until it is full",
            ),
            (LEFT + 20.0, 132.0, 10.0, "and a second line, 1999."),
            (LEFT, 144.0, 10.0, last),
        ])
    };
    let full =
        "[2] B. Nobody. The usual words of a paragraph follow one another here until it is full";
    let parts = |last: &'static str, next: &[Line]| {
        let paper = Paper(vec![first(last), layout(next)], Vec::new());
        let found = at(&paper, 0, 144.0);
        assert_eq!((found.0, found.1.as_str()), (Kind::Reference, "[2]"));
        found
            .2
            .iter()
            .skip(1)
            .map(|part| (part.1.round(), part.2.round()))
            .collect::<Vec<_>>()
    };
    let rest = (
        LEFT + 20.0,
        100.0,
        10.0,
        "and it goes on here. Imaginary Press, 2001.",
    );
    let third = (LEFT, 112.0, 10.0, "[3] C. Nobody. The last one, 2002.");
    assert_eq!(parts(full, &[rest, third]), [(97.0, 111.0)]);
    assert!(parts(full, &[(LEFT, 100.0, 10.0, third.3)]).is_empty());
    // The names of the authors begin at the edge.
    let address = (
        LEFT,
        100.0,
        10.0,
        "Department of Kites, University of the Town",
    );
    assert!(parts(full, &[address]).is_empty());
    // A running head that is not known as one is passed over, but not another entry.
    let head = (
        LEFT,
        80.0,
        10.0,
        "*THE KITES OF A TOWN* and what is known of them",
    );
    assert_eq!(parts(full, &[head, rest, third]), [(95.0, 111.0)]);
    let short = (LEFT, 88.0, 10.0, "[3] C. Nobody, 2002, and in");
    assert!(parts(full, &[short, rest]).is_empty());
    // Where no entry has a second line, a sentence that has ended was the last one.
    let bare = |last: &'static str| {
        let own = layout(&[
            (
                LEFT,
                120.0,
                10.0,
                "[1] A. Nobody. The usual words of a paragraph follow one another here until it is full",
            ),
            (LEFT, 144.0, 10.0, last),
        ]);
        let paper = Paper(vec![own, layout(&[address])], Vec::new());
        at(&paper, 0, 144.0).2.len()
    };
    assert_eq!(bare("[2] B. Nobody. 2001."), 1);
    assert_eq!(bare("[2] B. Nobody, and"), 2);
}

/// "3. A. Nobody" in a list of such, also on a page without its title, and where a line stands for the
/// same author.
#[test]
fn numbers_without_brackets_are_labels_in_a_list_of_names() {
    let long = "3. A. Nobody. The usual words of a paragraph follow one another here until the line is full";
    let lines: Vec<Line> = vec![
        (LEFT, 60.0, 10.0, long),
        (LEFT + 15.0, 72.0, 10.0, "and a second line, 1999."),
        (LEFT, 84.0, 10.0, "4. *B. Nobody.* Another one, 2001."),
        (LEFT, 96.0, 10.0, "5. ----, The third one."),
        (LEFT, 108.0, 10.0, "6. C. Nobody. The last one, 2003."),
    ];
    cites(&lines, 57.0, "3.", 60.0, 72.0);
    cites(&lines, 73.0, "4.", 84.0, 84.0);
    cites(&lines, 81.0, "4.", 84.0, 84.0);
    cites(&lines, 93.0, "5.", 96.0, 96.0);
    // The parts of a statement are none.
    let parts: Vec<Line> = vec![
        (LEFT, 60.0, 10.0, FULL),
        (LEFT, 72.0, 10.0, "1. The kites are red."),
        (LEFT, 84.0, 10.0, "2. The kites are blue."),
    ];
    assert_ne!(cited(&parts, 81.0).0, Kind::Reference);
}

/// Four full lines, and below them one with this text, so far to the right of the edge.
fn below_full(inset: f32, text: &str) -> (Layout, Row) {
    let mut layout = below_text(&[(LEFT + inset, 160.0, 10.0, text.into())]);
    let row = layout.columns[0].rows.remove(4);
    (layout, row)
}

/// An entry whose label is at the edge of the column, and that goes on this much further right.
fn begun(indent: Option<f32>) -> Begun {
    Begun {
        left: LEFT,
        inset: 0.0,
        indent,
        is_complete: false,
    }
}

/// Lines have a space of 3 between them, and letters a size of 10.
#[test]
fn limits_of_what_belongs_to_an_entry() {
    let goes_on = |begun: Begun, inset: f32, space: Option<f32>, text: &str| {
        let (layout, row) = below_full(inset, text);
        begun.goes_on(&layout, &layout.columns[0], &row, space)
    };
    let words = "and more words here";
    let some = |inset: f32, space: f32| goes_on(begun(Some(20.0)), inset, Some(space), words);
    // Close by, any line belongs to it.
    assert!(some(0.0, 5.8) && !some(0.0, 6.2));
    // With more space, only one that stands where others do.
    assert!(some(14.5, 10.0) && some(25.5, 10.0));
    assert!(!some(13.5, 10.0) && !some(26.5, 10.0));
    assert!(some(20.0, 14.8) && !some(20.0, 15.2));
    let unknown = |space: f32| goes_on(begun(None), 0.0, Some(space), words);
    assert!(unknown(14.8) && !unknown(15.2));

    // At the top of a page there is no space that says something.
    let next = |begun: Begun, inset: f32| goes_on(begun, inset, None, words);
    for (inset, fits) in [(9.5, false), (10.5, true), (29.5, true), (30.5, false)] {
        assert_eq!(next(begun(Some(20.0)), inset), fits, "{inset}");
    }
    // The margin of the page or the edge of the column may be another one.
    let other = |left: f32, inset: f32| Begun {
        left,
        inset,
        ..begun(Some(20.0))
    };
    assert!(next(other(LEFT + 100.0, 0.0), 20.0) && next(other(LEFT, 50.0), 20.0));
    assert!(next(other(LEFT + 100.0, 5.0), 30.0) && !next(other(LEFT + 100.0, 50.0), 20.0));
    assert!(next(begun(None), 0.0));
    let complete = Begun {
        is_complete: true,
        ..begun(None)
    };
    assert!(!next(complete, 0.0));

    // What looks like a title is one, unless it stands exactly where the entry goes on.
    let title = |indent: f32, inset: f32, space: f32| {
        goes_on(
            begun(Some(indent)),
            inset,
            Some(space),
            "^THE KITES OF A TOWN^",
        )
    };
    assert!(title(20.0, 20.0, 5.8) && !title(20.0, 20.0, 6.2));
    assert!(title(20.0, 14.5, 5.0) && !title(20.0, 13.5, 5.0));
    assert!(title(20.0, 25.5, 5.0) && !title(20.0, 26.5, 5.0));
    assert!(title(10.5, 10.5, 5.0) && !title(9.5, 9.5, 5.0));
}

#[test]
fn limits_of_a_complete_entry() {
    // A letter is 5 wide, and the lines above end 450 from the edge.
    let is_complete = |letters: usize, end: &str| {
        let (layout, row) = below_full(0.0, &format!("{}{end}", word(letters - 1)));
        Begun::new(&layout.columns[0], &row, None, 10.0).is_complete
    };
    assert!(is_complete(85, ".") && !is_complete(87, "."));
    assert!(!is_complete(85, "a"));
}

#[test]
fn how_far_entries_go_on_is_what_most_do() {
    let indent = |lines: &[(f32, f32, &str)]| {
        let mut top = 100.0;
        let mut all: Vec<Line> = Vec::new();
        for (inset, space, text) in lines {
            top += 9.0 + space;
            all.push((LEFT + inset, top, 10.0, text));
        }
        let mut layout = layout(&all);
        layout.space = 3.0;
        usual_indent(&layout, &layout.columns[0], |row| entry(row).is_some())
    };
    let label = (0.0, 3.0, "[1] A. Nobody. A paper with a long title");
    let next = |inset: f32| (inset, 3.0, "and its second line");
    assert_eq!(indent(&[label, label]), None);
    let found = indent(&[
        label,
        next(20.0),
        next(50.0),
        label,
        next(22.0),
        label,
        next(40.0),
    ]);
    assert_eq!(found, Some(22.0));
    // A line further down may be something else.
    assert_eq!(indent(&[label, (30.0, 5.8, "and more")]), Some(30.0));
    assert_eq!(indent(&[label, (30.0, 6.2, "Department of Kites")]), None);
}

#[test]
fn limits_of_a_target_at_the_end_of_an_entry() {
    let full =
        "[1] A. Nobody. The usual words of a paragraph follow one another here until it is full";
    // The line before the second entry, how far that is below the target, and its text.
    let means = |inset: f32, above: f32, text: &str| {
        let lines = [
            (LEFT, 100.0, 10.0, full),
            (LEFT + inset, 112.0, 10.0, text),
            (LEFT, 124.0, 10.0, "[2] B. Nobody. The next one, 2001."),
            (LEFT + 20.0, 136.0, 10.0, "and more"),
        ];
        let layout = layout(&lines);
        let point = Point {
            x: LEFT,
            y: 124.0 - above,
        };
        next_entry(&layout, &layout.columns[0], 1, point) == Some(2)
    };
    assert!(means(20.0, 9.0, "and more") && means(20.0, 29.8, "and more"));
    assert!(!means(20.0, 30.2, "and more"), "too far below");
    assert!(means(5.5, 9.0, "and more") && !means(4.5, 9.0, "and more"));
    for digits in ["1999), 5-7.", "(1999), 5-7."] {
        assert!(
            means(10.5, 9.0, digits) && !means(9.5, 9.0, digits),
            "{digits}"
        );
    }
    assert!(!means(
        20.0,
        9.0,
        "[a label that is longer than any] A. Nobody"
    ));
    assert!(
        !means(20.0, 9.0, "*KITES AND STRINGS OF A TOWN*"),
        "a title"
    );
}

/// The same without labels, where the title says what the list is.
#[test]
fn limits_of_entries_that_are_set_apart() {
    let name = "A. Nobody. The usual words of a paper";
    let begins = |inset: f32, space: f32, text: &str| {
        let lines = [
            (LEFT, 100.0, 10.0, "*References*"),
            (LEFT, 120.0, 10.0, name),
            (LEFT, 132.0, 10.0, "and a second line"),
            (LEFT + inset, 141.0 + space, 10.0, text),
            (LEFT, 153.0 + space, 10.0, "with one more line"),
        ];
        let mut layout = layout(&lines);
        layout.space = 3.0;
        let point = Point { x: LEFT, y: 130.0 };
        next_entry(&layout, &layout.columns[0], 2, point) == Some(3)
    };
    let other = "B. Nobody. Another one, 2001.";
    assert!(begins(0.0, 5.7, other) && !begins(0.0, 5.3, other));
    assert!(!begins(0.0, 9.0, "and no name"));
    assert!(
        begins(0.0, 3.0, "7. Kites without a name"),
        "a number says it as well"
    );
    // Where lines hang, the edge says it.
    let hanging = |inset: f32| {
        let lines = [
            (LEFT, 100.0, 10.0, "*References*"),
            (LEFT, 120.0, 10.0, FULL),
            (LEFT + 15.0, 132.0, 10.0, "and a second line"),
            (LEFT + inset, 144.0, 10.0, other),
            (LEFT, 156.0, 10.0, FULL),
            (LEFT + 15.0, 168.0, 10.0, "and a second line"),
        ];
        let layout = layout(&lines);
        let point = Point { x: LEFT, y: 130.0 };
        next_entry(&layout, &layout.columns[0], 2, point)
    };
    assert_eq!((hanging(3.5), hanging(4.5)), (Some(3), Some(4)));
}

/// Where nothing in the setting shows the entries, the links of the others do. Where the edge does,
/// they may be a line too high, and say nothing.
#[test]
fn a_link_ends_an_entry_only_where_nothing_else_does() {
    let ends = |inset: f32| {
        let lines = [
            (LEFT, 100.0, 10.0, "*References*"),
            (LEFT, 120.0, 10.0, FULL),
            (LEFT + inset, 132.0, 10.0, FULL),
            (LEFT + inset, 144.0, 10.0, FULL),
        ];
        // It leads into the second line, onto what comes after that.
        let stop = Point { x: LEFT, y: 140.0 };
        let paper = Paper(vec![layout(&lines)], vec![(0, stop)]);
        let found = at(&paper, 0, 120.0);
        assert_eq!(found.0, Kind::Reference);
        found.2[0].2.round()
    };
    assert_eq!((ends(0.0), ends(15.0)), (143.0, 159.0));
}

/// Two names after numbers are enough, but the numbers have to follow each other.
#[test]
fn numbers_that_do_not_follow_each_other_are_no_list() {
    let is_list = |numbers: [&str; 2]| {
        let lines = numbers.map(|number| format!("{number}. A. Nobody. A paper, 2001."));
        let layout = column_of(&[(0.0, FULL), (0.0, &lines[0]), (0.0, &lines[1])]);
        is_reference(&layout.columns[0], 1, 10.0)
    };
    assert!(is_list(["3", "4"]) && is_list(["4", "3"]));
    assert!(!is_list(["3", "7"]));
}
