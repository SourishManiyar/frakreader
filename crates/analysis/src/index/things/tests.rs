//! What is taken for a result, a formula, a section or a caption, and what is not, on small
//! made-up pages. `index/tests.rs` says how they are written.

use super::super::tests::{FILLER, index, page, text};
use super::*;
use frakreader_model::Index;

/// "Theorem 3.2", "Section 3 Kites", "(5)": everything that can be referred to.
fn all(index: &Index) -> Vec<String> {
    let things = index.things.iter().map(|thing| {
        let name = match thing.kind {
            ThingKind::Equation => return format!("({})", thing.label),
            ThingKind::Item => return format!("item {}", thing.label),
            _ => thing.name.as_str(),
        };
        let words = [name, &thing.label, &thing.title];
        let words = words.into_iter().filter(|word| !word.is_empty());
        words.collect::<Vec<_>>().join(" ")
    });
    things.collect()
}

fn on(lines: &[(&str, f32, f32)]) -> Vec<String> {
    all(&index(vec![page(lines)]))
}

fn in_text(lines: &[&str]) -> Vec<String> {
    all(&index(vec![text(lines)]))
}

const NONE: [&str; 0] = [];

/// Some old papers have no bold letters at all. Then only the place says what is a heading.
#[test]
fn a_result_in_the_font_of_the_text_begins_a_paragraph() {
    let result = "Theorem 3.2. Every kite that flies is a red one, or it is not.";
    // After a line that is not full, after a space, and further right.
    assert_eq!(
        in_text(&[FILLER, "It is so.", result, FILLER]),
        ["Theorem 3.2"]
    );
    assert_eq!(
        in_text(&[FILLER, FILLER, "", result, FILLER]),
        ["Theorem 3.2"]
    );
    let lines = [
        (FILLER, 50.0, 60.0),
        (FILLER, 50.0, 72.0),
        (&result[..58], 62.0, 84.0),
        (FILLER, 50.0, 96.0),
    ];
    assert_eq!(on(&lines), ["Theorem 3.2"]);
    // In the middle of a paragraph it is the end of a sentence.
    assert_eq!(in_text(&[FILLER, FILLER, result, FILLER, FILLER]), NONE);
}

#[test]
fn a_heading_in_the_font_of_the_text_is_told_from_a_sentence() {
    let begins = |line: &str| in_text(&[FILLER, "", line, FILLER, FILLER]);
    assert_eq!(begins("Lemma 3.2. Every kite is red."), ["Lemma 3.2"]);
    assert_eq!(begins("Lemma 3.2: Every kite is red."), ["Lemma 3.2"]);
    assert_eq!(begins("Lemma 3.2 Every kite is red."), ["Lemma 3.2"]);
    assert_eq!(begins("Lemma (3.2). Every kite is red."), ["Lemma 3.2"]);
    assert_eq!(begins("Lemma 3.2 (Zorn). Every kite."), ["Lemma 3.2 Zorn"]);
    assert_eq!(begins("Lemma 3.2. [12] Every kite."), ["Lemma 3.2"]);
    assert_eq!(begins("Lemma 3.2 shows that kites are red."), NONE);
    assert_eq!(begins("Lemma 3.2 [12] shows it for kites."), NONE);
    assert_eq!(begins("Lemmas 3.2. Every kite is red."), NONE);
    assert_eq!(begins("lemma 3.2. Every kite is red."), NONE);
    assert_eq!(begins("Kites 3.2. Every kite is red."), NONE);
}

#[test]
fn a_bold_heading_is_one_wherever_it_stands() {
    let bold = |line: &str| in_text(&[FILLER, line, FILLER]);
    assert_eq!(bold("*Theorem 3.2.| Every kite is red."), ["Theorem 3.2"]);
    assert_eq!(
        bold("*Theorem 3.2| (Zorn, 1990). Every kite."),
        ["Theorem 3.2 Zorn, 1990"]
    );
    assert_eq!(bold("*3.2 Theorem.| Every kite is red."), ["Theorem 3.2"]);
    assert_eq!(bold("*Algorithm 2.| Count the kites."), ["Algorithm 2"]);
    assert_eq!(bold("*Setup 3.| We have some kites."), ["Setup 3"]);
    assert_eq!(bold("*Definition.| A kite is a bird."), ["Definition"]);
}

#[test]
fn an_assumption_may_have_only_a_letter_and_a_number() {
    let begins = |line: &str| in_text(&[FILLER, "", line, "", FILLER]);
    for line in [
        "*A1| Every kite is red.",
        "*A1.| Every kite is red.",
        "*(A1)| every kite is red.",
        "(A1) Every kite is red.",
        "*H12| Every kite is red.",
    ] {
        assert_eq!(begins(line).len(), 1, "{line}");
    }
    for line in [
        "A1 Every kite is red.",
        "(A1) every kite is red.",
        "(A1) and more of them.",
        "*A123| Every kite is red.",
        "*AB1| Every kite is red.",
        "*A1|",
    ] {
        assert_eq!(begins(line), NONE, "{line}");
    }
    // In the middle of a paragraph it only begins a line.
    assert_eq!(in_text(&[FILLER, "*A1| Every kite is red.", FILLER]), NONE);
}

#[test]
fn a_title_is_divided_into_its_number_and_its_words() {
    for (line, label, title) in [
        ("3 Kites", "3", "Kites"),
        ("3. Kites", "3", "Kites"),
        ("3.1. Random kites", "3.1", "Random kites"),
        ("3) Kites", "3", "Kites"),
        ("§3 Kites", "3", "Kites"),
        ("§ 3. Kites", "3", "Kites"),
        ("IV. Kites", "IV", "Kites"),
        ("Section 3. Kites", "3", "Kites"),
        ("Section 3: Kites", "3", "Kites"),
        ("Section 3 – Kites", "3", "Kites"),
        ("Chapter 3 Kites", "3", "Kites"),
        ("Appendix A: Proofs", "A", "Proofs"),
        ("Appendix A", "A", ""),
        ("A. Proofs", "A", "Proofs"),
        ("A Colours", "A", "Colours"),
        ("A.1 Colours", "A.1", "Colours"),
        // These have no number.
        ("A new result", "", "A new result"),
        ("Q8 and others", "", "Q8 and others"),
        ("Q8.1 and others", "", "Q8.1 and others"),
        ("Kites", "", "Kites"),
        ("Appendix on kites", "", "Appendix on kites"),
        ("Section on kites", "", "Section on kites"),
    ] {
        assert_eq!(section_label(line), (label.into(), title.into()), "{line}");
    }
}

#[test]
fn a_line_of_the_contents_ends_in_a_page() {
    let line = |text: &str| {
        let found = page(&[(text, 50.0, 60.0)]);
        let size = frakreader_model::Size {
            width: 400.0,
            height: 600.0,
        };
        contents(&Layout::new(&found, size).columns[0].rows[0])
    };
    let some = |label: &str, title: &str, page| Some((label.to_owned(), title.to_owned(), page));
    assert_eq!(
        line("2 Red kites . . . . . . . 7"),
        some("2", "Red kites", 7)
    );
    assert_eq!(
        line("2 Red kites ........... 17"),
        some("2", "Red kites", 17)
    );
    assert_eq!(
        line("2 Red kites ...........17"),
        some("2", "Red kites", 17)
    );
    assert_eq!(
        line("Birds . . . . . . . . . . 123"),
        some("", "Birds", 123)
    );
    // A wide space instead of points.
    let apart = page(&[("2 Red kites", 50.0, 60.0), ("17", 330.0, 60.0)]);
    let size = frakreader_model::Size {
        width: 400.0,
        height: 600.0,
    };
    let layout = Layout::new(&apart, size);
    assert_eq!(
        contents(&layout.columns[0].rows[0]),
        some("2", "Red kites", 17)
    );
    assert_eq!(line("2 Red kites 7"), None);
    assert_eq!(line("2 Red kites . . . . 1234"), None);
    assert_eq!(line("2 Red kites . . . . seven"), None);
    assert_eq!(line("2 . . . . . . . . 7"), None, "it has no words");
}

/// A single line that ends in a number may be anything.
#[test]
fn contents_are_several_lines_near_each_other() {
    let paper = |titles: &[(&'static str, &'static str)]| {
        let mut first = Vec::new();
        for (row, (title, number)) in titles.iter().enumerate() {
            let top = 60.0 + 12.0 * row as f32;
            first.push((*title, 50.0, top));
            first.push((*number, 335.0, top));
        }
        let sections = text(&["*1 Kites|", "", FILLER, "", "*2 Birds|", "", FILLER]);
        let found = index(vec![page(&first), sections]);
        let from = found.mentions.iter().filter(|m| m.places[0].page == 0);
        from.count()
    };
    let three = [("1 Kites", "1"), ("2 Birds", "2"), ("References", "9")];
    assert_eq!(paper(&three), 2);
    assert_eq!(paper(&three[..2]), 0);
}

/// "(2) x = y": there may be little space between a formula and its number.
#[test]
fn a_number_close_to_a_formula_counts_if_the_others_fit() {
    let formula = |top: f32, number: &'static str| {
        [("$x + y + z = a + b|", 180.0, top), (number, 130.0, top)]
    };
    let mut lines = vec![(FILLER, 50.0, 60.0)];
    lines.extend(formula(84.0, "(2.1)"));
    lines.push((FILLER, 50.0, 108.0));
    lines.extend(formula(132.0, "(2.2)"));
    lines.push((FILLER, 50.0, 156.0));
    assert_eq!(on(&lines), ["(2.1)", "(2.2)"]);
    // Twice the same is a list, or a reference beside a formula.
    let mut twice = vec![(FILLER, 50.0, 60.0)];
    twice.extend(formula(84.0, "(2)"));
    twice.push((FILLER, 50.0, 108.0));
    twice.extend(formula(132.0, "(2)"));
    twice.push((FILLER, 50.0, 156.0));
    assert_eq!(on(&twice), NONE);
}

#[test]
fn a_number_at_the_end_of_a_sentence_is_no_formula() {
    for line in [
        "We have a word here, and now more of them for you by (2.1)",
        "We have a word here, and more of them for by (2.1) & (2.2)",
        "We have a word here, and more of them by (2.1), (2.2)",
    ] {
        assert_eq!(in_text(&[FILLER, line, FILLER, FILLER]), NONE, "{line}");
    }
}

/// Some papers write "5.1." above a formula, or in front of it.
#[test]
fn a_number_with_a_point_may_belong_to_a_formula() {
    let above = [
        (FILLER, 50.0, 60.0),
        ("5.1.", 50.0, 84.0),
        ("$x + y + z = a + b + c|", 150.0, 100.0),
        (FILLER, 50.0, 124.0),
    ];
    assert_eq!(on(&above), ["(5.1)"]);
    let before = [
        (FILLER, 50.0, 60.0),
        ("5.1.", 120.0, 84.0),
        ("$x + y + z = a + b + c|", 150.0, 84.0),
        (FILLER, 50.0, 108.0),
    ];
    assert_eq!(on(&before), ["(5.1)"]);
    let text = [
        (FILLER, 50.0, 60.0),
        ("5.1.", 50.0, 84.0),
        (FILLER, 50.0, 100.0),
    ];
    assert_eq!(on(&text), NONE);
}

#[test]
fn captions_begin_paragraphs() {
    let caption = |line: &str| in_text(&[FILLER, "", line, "", FILLER]);
    assert_eq!(
        caption("Figure 6. Some red kites."),
        ["Figure 6 Some red kites."]
    );
    assert_eq!(
        caption("Table 2: Some red kites."),
        ["Table 2 Some red kites."]
    );
    assert_eq!(caption("Figure 6"), ["Figure 6"]);
    assert_eq!(caption("Figure 6 shows some red kites."), NONE);
    // The end of a sentence, and the beginning of the next one.
    let line = "Figure 6. The kites in it are red ones, and they are not few.";
    assert_eq!(in_text(&[FILLER, FILLER, line, FILLER, FILLER]), NONE);
}

#[test]
fn two_captions_beside_each_other_are_two() {
    let lines = [
        (FILLER, 50.0, 60.0),
        ("Figure 1: Red kites", 50.0, 100.0),
        ("Table 1: Birds", 230.0, 100.0),
        (FILLER, 50.0, 130.0),
    ];
    let found = on(&lines);
    assert!(
        found.iter().any(|thing| thing.starts_with("Figure 1")),
        "{found:?}"
    );
    assert!(found.contains(&"Table 1 Birds".to_owned()), "{found:?}");
    // In one line of text the second one is only named.
    let one = in_text(&[
        FILLER,
        "",
        "Figure 1: Red kites and Table 1: Birds",
        "",
        FILLER,
    ]);
    assert_eq!(one.len(), 1, "{one:?}");
}

/// "A. Nobody" wrote the paper. Appendices come after a section with a number.
#[test]
fn a_letter_is_a_section_only_after_a_number() {
    let paper = |first: &str, last: &str| {
        in_text(&[
            first,
            "",
            FILLER,
            "",
            "*1 Kites|",
            "",
            FILLER,
            "",
            last,
            "",
            FILLER,
        ])
    };
    assert_eq!(
        paper("*A. Nobody|", "*A. Proofs|"),
        ["Section 1 Kites", "Section A Proofs"]
    );
}

/// The parts of a list begin with 1 again and again. The numbers of sections grow.
#[test]
fn numbered_parts_of_a_list_are_no_sections() {
    let found = in_text(&[
        "*1 Kites|",
        "",
        FILLER,
        "",
        "*1. Red| ones are the best of all kites that you will find.",
        "*2. Blue| ones are the best of all birds that you will see.",
        "",
        "*2 Birds|",
        "",
        FILLER,
        "",
        "*1. Red| ones are the best of all kites that you will find.",
        "*2. Blue| ones are the best of all birds that you will see.",
        "",
        "*3 Clouds|",
        "",
        FILLER,
    ]);
    assert_eq!(
        found,
        ["Section 1 Kites", "Section 2 Birds", "Section 3 Clouds"]
    );
}

#[test]
fn a_title_in_brackets_ends_with_its_own_bracket() {
    assert_eq!(title_after(" (Zorn). Let"), "Zorn");
    assert_eq!(title_after(". (Zorn (1935)) Let"), "Zorn (1935)");
    assert_eq!(title_after(" Let (it) be"), "");
    // It begins a list.
    for rest in [". (1) Every kite", " (iii) Every kite", ". (a) Every kite"] {
        assert_eq!(title_after(rest), "", "{rest}");
    }
    assert_eq!(title_after(" (never closed"), "");
}

/// Without space beside it the number must end where the lines end.
#[test]
fn a_number_close_behind_a_formula_stands_at_the_edge() {
    let paper = |right: f32, second: &'static str| {
        let formula = |top: f32, number: &'static str| {
            // FILLER ends at 340.
            let left = right - 5.0 * number.len() as f32;
            [
                ("$x + y + z = a + b|", left - 100.0, top),
                (number, left, top),
            ]
        };
        let mut lines = vec![(FILLER, 50.0, 60.0)];
        lines.extend(formula(84.0, "(2)"));
        lines.push((FILLER, 50.0, 108.0));
        lines.extend(formula(132.0, second));
        lines.push((FILLER, 50.0, 156.0));
        on(&lines)
    };
    let edge = 50.0 + 5.0 * FILLER.len() as f32;
    assert_eq!(paper(edge, "(3)"), ["(2)", "(3)"]);
    assert_eq!(paper(edge - 40.0, "(3)"), NONE, "far from the edge");
}

/// "in (2.1) f" within a formula, and a number that says why.
#[test]
fn a_number_that_is_one_of_several_beside_a_formula_is_a_reason() {
    let noted = |line: &'static str| {
        on(&[
            (FILLER, 50.0, 60.0),
            (line, 150.0, 84.0),
            (FILLER, 50.0, 108.0),
        ])
    };
    assert_eq!(noted("$x + y = z|      (2.1), (2.2)"), NONE);
    assert_eq!(noted("$x + y = z|      by (2.1)"), NONE);
}

#[test]
fn a_paragraph_begins_after_space_or_further_right() {
    let result = "Theorem 3.2. Every kite that flies is a red one, or not.";
    let below = |left: f32, space: f32| {
        on(&[
            (FILLER, 50.0, 60.0),
            (FILLER, 50.0, 72.0),
            (result, left, 84.0 + space),
            (FILLER, 50.0, 96.0 + space),
            (FILLER, 50.0, 108.0 + space),
        ])
    };
    assert_eq!(below(50.0, 0.0), NONE);
    assert_eq!(below(50.0, 2.0), NONE, "a little more space is chance");
    assert_eq!(below(50.0, 6.0), ["Theorem 3.2"]);
    assert_eq!(
        below(55.0, 0.0),
        NONE,
        "half a letter further right is chance"
    );
    assert_eq!(below(60.0, 0.0), ["Theorem 3.2"]);
    // After a line that is not full, by two letters or more.
    let after = |line: &str| in_text(&[FILLER, FILLER, line, result, FILLER, FILLER]);
    let cut = |by: usize| &FILLER[..FILLER.len() - by];
    assert_eq!(after(cut(2)), NONE);
    assert_eq!(after(cut(8)), ["Theorem 3.2"]);
}

#[test]
fn the_title_of_a_bibliography_may_have_a_number() {
    let is_title = |line: &str| {
        let layer = text(&[FILLER, "", line, "", FILLER]);
        let layout = Layout::new(
            &layer,
            frakreader_model::Size {
                width: 400.0,
                height: 600.0,
            },
        );
        let rows = &layout.columns[0].rows;
        rows.iter().any(is_bibliography)
    };
    for line in [
        "References",
        "REFERENCES",
        "7 References",
        "7. References",
        "7.1. Bibliography:",
        "R E F E R E N C E S",
        "Literature cited",
        "Références",
    ] {
        assert!(is_title(line), "{line}");
    }
    for line in ["Referees", "References to kites", "A References", "7."] {
        assert!(!is_title(line), "{line}");
    }
}

/// "Figure 6" alone in its line, also in the middle of a paragraph.
#[test]
fn a_caption_alone_in_its_line_is_clear() {
    let below = |line: &str| in_text(&[FILLER, FILLER, line, FILLER, FILLER]);
    assert_eq!(below("Figure 6"), ["Figure 6"]);
    assert_eq!(below("Figure 6."), ["Figure 6"]);
}

/// "(2.1) equals" goes on with a verb.
#[test]
fn a_sentence_that_begins_with_a_number_is_no_formula() {
    let begins = |line: &'static str| {
        on(&[
            ("$x + y = z|", 150.0, 60.0),
            ("(2.1)", 315.0, 60.0),
            (FILLER, 50.0, 84.0),
            (line, 50.0, 96.0),
            (FILLER, 50.0, 108.0),
            ("$x + y = z|", 150.0, 132.0),
            ("(2.3)", 315.0, 132.0),
        ])
    };
    for verb in [
        "equals", "reduces", "reads", "states", "tells", "applies", "defines",
    ] {
        let line: &'static str = format!("(2.2) {verb} $1 + O(1) = 1 + O(1)|. For the rest").leak();
        assert_eq!(begins(line), ["(2.1)", "(2.3)"], "{line}");
    }
}

/// The numbers of pages grow. Those at the end of the rows of a table need not, and a table has more
/// columns.
#[test]
fn a_table_is_no_contents() {
    let listed = |rows: &[(&str, &str)]| {
        let mut lines = Vec::new();
        for (row, (text, page)) in rows.iter().enumerate() {
            let top = 60.0 + 12.0 * row as f32;
            lines.push((*text, 50.0, top));
            lines.push((*page, 330.0, top));
        }
        let layer = page(&lines);
        let size = frakreader_model::Size {
            width: 400.0,
            height: 600.0,
        };
        let layout = Layout::new(&layer, size);
        find(&mut Rows::new(&layout), &layout, &layer, 0)
            .contents
            .len()
    };
    assert_eq!(
        listed(&[("Red kites", "2"), ("Blue kites", "2"), ("Knots", "7")]),
        3
    );
    assert_eq!(
        listed(&[("Red kites", "9"), ("Blue kites", "2"), ("Knots", "1")]),
        0
    );
    assert_eq!(
        listed(&[("Red kites", "2"), ("Blue kites", "2"), ("Knots", "2")]),
        0
    );
    assert_eq!(
        listed(&[
            ("Red   4   5", "2"),
            ("Blue   4   5", "3"),
            ("Knots   4   5", "7")
        ]),
        0
    );
}

/// What the outline does not have is no section, unless it is a paragraph with a number of its own.
#[test]
fn sections_that_the_outline_does_not_have_are_dropped() {
    let place = |top: f32| Place {
        page: 0,
        column: 0,
        area: Rect {
            left: 50.0,
            top,
            right: 200.0,
            bottom: top + 10.0,
        },
    };
    let section = |label: &str, top: f32| Section {
        label: label.into(),
        title: "Kites".into(),
        place: place(top),
        is_appendix: false,
    };
    let labels = |known: &[&str], outlined: &[&str]| -> Vec<String> {
        let (mut drafts, mut ends) = (Vec::new(), Vec::new());
        let own = known
            .iter()
            .zip(1..)
            .map(|(label, at)| section(label, 20.0 * at as f32));
        add_sections(&mut drafts, &mut ends, own.collect());
        drafts
            .iter_mut()
            .for_each(|draft| draft.strength = Strength::Clear);
        let own = outlined
            .iter()
            .zip(1..)
            .map(|(label, at)| section(label, 400.0 + 20.0 * at as f32));
        add_sections(&mut drafts, &mut ends, own.collect());
        assert_eq!(drafts.len(), ends.len());
        drafts.into_iter().map(|draft| draft.label).collect()
    };
    let known = ["A", "9", "2.7", "A.1", "Y.C", "2.1", "P"];
    assert_eq!(labels(&known, &["2", "2.1"]), ["2.7", "A.1", "2", "2.1"]);
    // Headings without numbers.
    assert_eq!(labels(&known, &[]), ["2.7", "A.1", "2.1"]);
}
