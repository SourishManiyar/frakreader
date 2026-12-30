use frakreader_model::{Entry, Mention, Proof, Thing};

use super::*;
use crate::inferred::tests::{mention, place};
use crate::prefs::Prefs;

fn result(label: &str, page: usize) -> Thing {
    let start = place(page, 50.0, 100.0, 300.0);
    Thing {
        kind: ThingKind::Result,
        name: "Lemma".into(),
        label: label.into(),
        title: String::new(),
        start,
        free: f32::INFINITY,
        end: start,
        also: Vec::new(),
        inside: None,
    }
}

/// A reference in the proof on this page.
fn needs(page: usize, line: usize, aim: Aim) -> Mention {
    let at = vec![place(page, 100.0, 200.0 + 20.0 * line as f32, 160.0)];
    mention(at, "Lemma", aim, 95)
}

/// Lemma n is on page n with its proof. 0 needs 1, 2 and the paper \[12\]; 1 needs 2 and 3;
/// 2 needs 3; 3 needs 0 again; 4 is a formula in the proof of 1, which 2 needs as well.
pub fn index() -> Index {
    let mut formula = result("4.1", 1);
    formula.kind = ThingKind::Equation;
    formula.name.clear();
    formula.start = place(1, 50.0, 260.0, 300.0);
    let proof = |of: usize| Proof {
        of: vec![of],
        confidence: 95,
        start: place(of, 50.0, 190.0, 300.0),
        end: place(of, 50.0, 400.0, 300.0),
        named: false,
    };
    let start = place(9, 50.0, 100.0, 300.0);
    let entry = Entry {
        label: "12".into(),
        text: String::new(),
        arxiv: None,
        doi: None,
        authors: "A. Adler".into(),
        title: "Kites".into(),
        start,
        free: f32::INFINITY,
        end: start,
    };
    let mut paper = needs(0, 3, Aim::Entry(0));
    paper.part = "Theorem 5".into();
    let mut things = vec![
        result("1", 0),
        result("2", 1),
        result("3", 2),
        result("4", 3),
    ];
    things.insert(2, formula);
    // 0, 1, the formula 2, and then 3 and 4.
    let mentions = vec![
        needs(0, 1, Aim::Thing(1)),
        needs(0, 2, Aim::Thing(3)),
        paper,
        needs(1, 1, Aim::Thing(3)),
        needs(1, 2, Aim::Thing(4)),
        needs(2, 1, Aim::Thing(4)),
        needs(2, 2, Aim::Thing(2)),
        needs(3, 1, Aim::Thing(0)),
    ];
    let mut proofs = vec![proof(0), proof(1), proof(2), proof(3)];
    for (page, of) in [(2, 3), (3, 4)] {
        proofs[page].of = vec![of];
    }
    Index {
        outline: Vec::new(),
        notes: Vec::new(),
        things,
        proofs,
        entries: vec![entry],
        mentions,
        high_links: false,
        has_text: true,
        by_hand: Default::default(),
    }
}

/// The rows in short: a sign for each step, the name, and what can be done.
fn rows(index: &Index, found: &Found) -> Vec<String> {
    assert_eq!(found.rows.last(), Some(&Row::Add));
    let rows = found.rows[..found.rows.len() - 1].iter().enumerate();
    rows.map(|(at, row)| {
        let steps = "-".repeat(row.depth());
        match row {
            Row::Need {
                state, doubtful, ..
            } => {
                let name = name(index, &found.need(at).unwrap().on);
                let name = if *doubtful { format!("{name}?") } else { name };
                let state = match state {
                    State::Closed => "+".into(),
                    State::Open => "open".into(),
                    State::Empty => String::new(),
                    State::Above(under) => format!("above in {under}"),
                };
                format!("{steps}{name} {state}").trim_end().to_owned()
            }
            Row::Sentence { mention, .. } => format!("{steps}“{mention}”"),
            Row::Doubtful { count, shown, .. } => {
                let shown = if *shown { "shown" } else { "" };
                format!("{steps}{count} doubtful {shown}")
                    .trim_end()
                    .to_owned()
            }
            Row::Add => unreachable!("it is the last one"),
        }
    })
    .collect()
}

#[test]
fn at_first_only_the_direct_ones_are_seen() {
    let index = index();
    let found = Found::new(&index, 0);
    assert_eq!(
        rows(&index, &found),
        ["Lemma 2 +", "Lemma 3 +", "[12, Theorem 5] +"]
    );
    assert_eq!(found.direct().unwrap().proofs, [0]);
}

#[test]
fn a_row_opens_with_its_sentence_and_what_it_needs() {
    let index = index();
    let mut found = Found::new(&index, 0);
    assert!(found.toggle(&index, 0));
    assert_eq!(
        rows(&index, &found),
        [
            "Lemma 2 open",
            "-“0”",
            "-Lemma 3 +",
            "-Lemma 4 +",
            // It was further up already.
            "Lemma 3 above in 1",
            "[12, Theorem 5] +",
        ]
    );
    // What is above opens there, and not here.
    assert!(!found.toggle(&index, 4) && !found.toggle(&index, 1) && !found.toggle(&index, 99));
    assert!(found.toggle(&index, 2));
    assert_eq!(
        rows(&index, &found)[2..6],
        [
            "-Lemma 3 open",
            "--“3”",
            "--Lemma 4 +",
            "--Equation (4.1) +"
        ]
    );
    // And closes again.
    assert!(found.toggle(&index, 0));
    assert_eq!(rows(&index, &found).len(), 3);
}

/// Lemma 3 and the paper are doubtful for Lemma 1, and Lemma 4 is for Lemma 2.
fn with_doubts() -> Index {
    let mut index = index();
    for number in [1, 2, 4] {
        index.mentions[number].confidence = 40;
    }
    index
}

#[test]
fn doubtful_ones_are_one_line_until_they_are_asked_for() {
    let index = with_doubts();
    let mut found = Found::new(&index, 0);
    assert_eq!(rows(&index, &found), ["Lemma 2 +", "2 doubtful"]);
    assert!(found.toggle(&index, 1));
    let shown = ["2 doubtful shown", "Lemma 3? +", "[12, Theorem 5]? +"];
    assert_eq!(rows(&index, &found)[1..], shown);
    // They open to their sentences, and not to what they would need in turn.
    assert!(found.toggle(&index, 2));
    let open = ["Lemma 3? open", "-“1”", "[12, Theorem 5]? +"];
    assert_eq!(rows(&index, &found)[2..], open);
    assert_eq!(topic_of(&found, 2), Some(Topic::Thing(3)));
    assert_eq!(place_of(&index, &found, 4).map(|place| place.page), Some(9));
    // Each result has a line of its own.
    assert!(found.toggle(&index, 0));
    let inner = [
        "Lemma 2 open",
        "-“0”",
        "-Lemma 3 +",
        "-1 doubtful",
        "2 doubtful shown",
    ];
    assert_eq!(rows(&index, &found)[..5], inner);
    // What is doubtful above is listed as usual where it is sure.
    assert!(found.toggle(&index, 2));
    assert_eq!(rows(&index, &found)[2..4], ["-Lemma 3 open", "--“3”"]);
    // Another result at the top begins with it closed, and the way back leads to it open.
    let before = rows(&index, &found);
    found.go_to(&index, 1);
    assert_eq!(rows(&index, &found), ["Lemma 3 +", "1 doubtful"]);
    assert!(found.go_back(&index));
    assert_eq!(rows(&index, &found), before);
    let line = before
        .iter()
        .position(|row| row == "2 doubtful shown")
        .unwrap();
    assert!(found.toggle(&index, line));
    assert_eq!(rows(&index, &found).last().unwrap(), "2 doubtful");
}

#[test]
fn a_circle_ends_in_the_list() {
    let index = index();
    let mut found = Found::new(&index, 0);
    // Opens whatever can be opened, until nothing is left.
    while let Some(row) = (0..found.rows.len()).find(|row| {
        matches!(
            found.rows[*row],
            Row::Need {
                state: State::Closed,
                ..
            }
        )
    }) {
        assert!(found.toggle(&index, row));
        assert!(found.rows.len() < 50);
    }
    let rows = rows(&index, &found);
    assert_eq!(
        rows.iter()
            .filter(|row| row.ends_with("Lemma 1 above in 0"))
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.contains("Lemma 4 open"))
            .count(),
        1
    );
}

#[test]
fn another_result_goes_to_the_top_and_a_way_leads_back() {
    let index = index();
    let mut found = Found::new(&index, 0);
    found.toggle(&index, 0);
    let before = rows(&index, &found);
    assert!(!found.can_go_back() && !found.go_back(&index));
    found.go_to(&index, 3);
    assert_eq!(
        (found.top, rows(&index, &found)),
        (3, vec!["Lemma 4 +".into(), "Equation (4.1) +".into()])
    );
    found.go_to(&index, 3);
    found.go_to(&index, 4);
    assert_eq!(rows(&index, &found), ["Lemma 1 +"]);
    assert!(found.go_back(&index) && found.go_back(&index));
    // As it was, with what was open.
    assert_eq!((found.top, rows(&index, &found)), (0, before));
    assert!(!found.can_go_back());
}

fn asked(index: &Index) -> Asked {
    Asked {
        link: crate::preview::rules::WholeLink {
            document: frakreader_render::DocumentId(1),
            origin: crate::page::Origin::Own,
            page: 0,
            first: 0,
            last: 0,
            target: crate::preview::rules::tests::target(1),
            topic: None,
            end: None,
        },
        found: Some(Found::new(index, 0)),
        offset: 0.0,
        cursor: Some(0),
        drawn: None,
        large: false,
    }
}

#[test]
fn the_keyboard_goes_through_the_list() {
    let index = index();
    let mut asked = asked(&index);
    let mut steps = |steps: &[Step]| {
        steps.iter().for_each(|step| asked.step(&index, *step));
        asked.cursor
    };
    use Step::{Down, In, Out, Up};
    assert_eq!(steps(&[Up]), Some(0));
    // The last one is "Add…".
    assert_eq!(steps(&[Down, Down, Down, Down]), Some(3));
    // Opens, goes in, and out again to the row it is under, which then closes.
    assert_eq!(steps(&[Up, Up, Up, In]), Some(0));
    assert_eq!(steps(&[In, Down, Down]), Some(3));
    assert_eq!(steps(&[Out]), Some(0));
    // Lemma 3 further down leads to where it can be opened.
    assert_eq!(steps(&[Down, Down, Down, Down, In]), Some(2));
    assert_eq!(steps(&[Out, Out]), Some(0));
    assert_eq!(rows(&index, asked.found.as_ref().unwrap()).len(), 3);
    // Without the keyboard nothing happens.
    asked.cursor = None;
    asked.step(&index, Down);
    assert_eq!(asked.cursor, None);
}

#[test]
fn the_keyboard_shows_and_hides_the_doubtful_ones() {
    let index = with_doubts();
    let mut asked = asked(&index);
    let mut steps = |steps: &[Step]| {
        steps.iter().for_each(|step| asked.step(&index, *step));
        (
            asked.cursor.unwrap(),
            rows(&index, asked.found.as_ref().unwrap()).len(),
        )
    };
    use Step::{Down, In, Out};
    assert_eq!(steps(&[Down, In]), (1, 4));
    // To the first one, which opens, and back to the line.
    assert_eq!(steps(&[In, In, In]), (3, 5));
    assert_eq!(steps(&[Out, Out]), (2, 4));
    assert_eq!(steps(&[Down, Out]), (1, 4));
    assert_eq!(steps(&[Out]), (1, 2));
}

#[test]
fn a_row_says_what_there_is_to_know() {
    let mut index = index();
    index.things[3].title = "Zorn".into();
    let mut found = Found::new(&index, 0);
    found.toggle(&index, 0);
    let says = |found: &Found, row: usize| {
        let Row::Need { state, .. } = found.rows[row] else {
            panic!("{row}");
        };
        remarks(&index, found, found.need(row).unwrap(), state)
    };
    assert_eq!(says(&found, 0), "p. 2");
    assert_eq!(says(&found, 2), "p. 3 · Zorn");
    assert_eq!(says(&found, 4), "further up, in Lemma 2 · p. 3 · Zorn");
    assert_eq!(says(&found, 5), "A. Adler · Kites");
    found.toggle(&index, 2);
    assert_eq!(says(&found, 5), "p. 2 · in the proof of Lemma 2");
    // Only the statement refers to it.
    let mut index = self::index();
    index.mentions[1].places = vec![place(0, 100.0, 100.0, 160.0)];
    let found = Found::new(&index, 0);
    let row = &found.need(0).unwrap();
    assert_eq!(
        remarks(&index, &found, row, State::Closed),
        "p. 3 · only in the statement"
    );
    assert_eq!(said_by(&index, row), Some(Source::Inferred));
    index.mentions[1].source = Source::Link;
    assert_eq!(said_by(&index, row), None);
}

#[test]
fn a_formula_counts_as_the_result_it_is_in() {
    let mut index = index();
    let of = |index: &Index, topic| result_of(index, topic);
    assert_eq!(of(&index, Topic::Thing(1)), Some(1));
    assert_eq!(of(&index, Topic::Thing(2)), None);
    index.things[2].inside = Some(1);
    assert_eq!(of(&index, Topic::Thing(2)), Some(1));
    assert_eq!(of(&index, Topic::Entry(0)), None);
    assert_eq!(of(&index, Topic::Thing(99)), None);
}

#[test]
fn papers_without_numbers_are_called_by_their_authors() {
    let mut index = index();
    let on = On::Paper(0, String::new());
    assert_eq!(name(&index, &on), "[12]");
    index.entries[0].label.clear();
    assert_eq!(name(&index, &on), "A. Adler");
    assert_eq!(name(&index, &On::Paper(0, "§8".into())), "A. Adler, §8");
}

#[test]
fn only_the_rows_in_view_are_made() {
    let tops: Vec<f32> = (0..=1000).map(|row| row as f32 * 40.0).collect();
    assert_eq!(in_view(&tops, 0.0, 100.0), 0..3);
    assert_eq!(in_view(&tops, 4010.0, 100.0), 100..103);
    assert_eq!(in_view(&tops, 1e9, 100.0), 997..1000);
    assert_eq!(in_view(&[0.0], 50.0, 100.0), 0..0);
    assert_eq!(scroll_to_show(&tops, 2, 0.0, 120.0), None);
    assert_eq!(scroll_to_show(&tops, 3, 0.0, 120.0), Some(40.0));
    assert_eq!(scroll_to_show(&tops, 1, 80.0, 120.0), Some(40.0));
    assert_eq!(scroll_to_show(&tops, 1000, 0.0, 120.0), None);
}

/// Rows and the lines above them have room for their letters at every size of the text.
#[test]
fn large_letters_have_room() {
    let index = index();
    let found = Found::new(&index, 0);
    for text_size in [11.0, 14.0, 20.0] {
        let style = Style::new(
            &Prefs {
                text_size,
                ..Prefs::default()
            },
            None,
        );
        let lines = style.letters(14.0) * 1.3 + style.letters(12.0) * 1.3;
        assert!(
            found.rows[0].height(&style, &index, 400.0) >= lines,
            "{text_size}"
        );
        let least = style.letters(14.0) * 1.3 + style.letters(13.0) * 1.3;
        assert!(head_height(&style, &index, &found) >= least, "{text_size}");
    }
}

#[test]
fn names_that_are_too_long_keep_their_number() {
    let short = |name: &str, letters| fitting(name.into(), letters);
    assert_eq!(short("Proposition 4.7", 15), "Proposition 4.7");
    assert_eq!(short("Proposition 4.7", 14), "Prop. 4.7");
    assert_eq!(short("Equation (4.1)", 5), "(4.1)");
    assert_eq!(short("[12, Theorem 5]", 5), "[12, Theorem 5]");
}

/// However little room there is, the number is what one wants to see.
#[test]
fn the_name_at_the_top_keeps_its_number() {
    let mut paper = index();
    paper.things[0].title = "A long theorem about kites and darts".into();
    let found = Found::new(&paper, 0);
    let style = Style::new(&Prefs::default(), None);
    let name = |room: f32| short_name_of_top(&style, &paper, &found, room);
    assert_eq!(
        name(900.0),
        "Lemma 1 (A long theorem about kites and darts)"
    );
    assert!(name(200.0).starts_with("Lemma 1 (A") && name(200.0).ends_with('…'));
    assert_eq!(name(70.0), "Lemma 1");
    assert_eq!(name(14.0), "1");
}
