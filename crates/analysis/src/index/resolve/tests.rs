//! What a reference points to where there is more than one possibility, and how sure that is.
//! `index/tests.rs` says how the pages are written.

use super::super::tests::{FILLER, index, page, shown, text};
use super::*;

const ENOUGH: &str = "We have a word here.";

/// Where all references lead that are shown, for a page of these lines.
fn leads(lines: &[&str]) -> Vec<String> {
    shown(&index(vec![text(lines)]))
}

const NONE: [&str; 0] = [];

fn entries(labels: &[&str]) -> Vec<Entry> {
    let area = frakreader_model::Rect::default();
    let place = Place {
        page: 0,
        column: 0,
        area,
    };
    let entry = |label: &&str| Entry {
        label: (*label).into(),
        text: String::new(),
        arxiv: None,
        doi: None,
        authors: String::new(),
        title: String::new(),
        start: place,
        free: f32::INFINITY,
        end: place,
    };
    labels.iter().map(entry).collect()
}

#[test]
fn numbers_of_entries_follow_each_other() {
    for good in [
        &["1", "2", "3"][..],
        &["1", "2", "2a", "2b", "3"],
        &["Ath1", "Dur", "Nob"],
        &["1", "2", "3", "1", "2", "3"],
        &["7"],
        &[],
    ] {
        assert!(!has_gaps(&entries(good)), "{good:?}");
    }
    for bad in [
        &["1", "2", "4"][..],
        &["2", "3", "4"],
        &["1", "3", "2"],
        &["1", "2", "2", "3"],
        &["1", "2", "3", "1", "2", "4"],
        &["1", "2", "Nob", "4", "5"],
    ] {
        assert!(has_gaps(&entries(bad)), "{bad:?}");
    }
}

#[test]
fn another_bibliography_begins_with_the_first_label() {
    let lists = |labels: &[&str]| {
        let lists = bibliographies(&entries(labels));
        lists.into_iter().map(|list| list.len()).collect::<Vec<_>>()
    };
    assert_eq!(lists(&["1", "2", "3"]), [3]);
    assert_eq!(lists(&["1", "2", "3", "1", "2", "3", "4"]), [3, 4]);
    // So few are a list of something else.
    assert_eq!(lists(&["1", "2", "3", "1", "2"]), [0; 0]);
    assert_eq!(lists(&["", "", ""]), [3], "they have no labels");
}

#[test]
fn the_place_in_a_list_is_known_from_its_label() {
    assert_eq!(positions("3"), [(0, 3)]);
    assert_eq!(positions("c"), [(1, 99)]);
    // "(i)" is the first, or comes after "(h)".
    assert_eq!(positions("i"), [(1, 105), (2, 1)]);
    assert_eq!(positions("iv"), [(2, 4)]);
    assert_eq!(positions("iv′"), [(2, 4)]);
    assert_eq!(positions(""), []);
    assert_eq!(positions("xyz"), []);
}

#[test]
fn parts_of_a_list_stand_below_each_other() {
    let item = |label: &str, page: usize, left: f32, top: f32| {
        let area = frakreader_model::Rect {
            left,
            top,
            right: left + 100.0,
            bottom: top + 10.0,
        };
        let place = Place {
            page,
            column: 0,
            area,
        };
        (label.to_owned(), place)
    };
    let kept = |items: Vec<Item>| {
        let kept = listed(items).into_iter().map(|(label, _)| label);
        kept.collect::<Vec<_>>()
    };
    let one = item("i", 0, 60.0, 100.0);
    assert_eq!(
        kept(vec![one.clone(), item("ii", 0, 62.0, 112.0)]),
        ["i", "ii"]
    );
    assert_eq!(
        kept(vec![one.clone(), item("ii", 1, 60.0, 60.0)]),
        ["i", "ii"]
    );
    assert_eq!(kept(vec![one.clone(), item("ii", 2, 60.0, 60.0)]), NONE);
    assert_eq!(kept(vec![one.clone(), item("ii", 0, 80.0, 112.0)]), NONE);
    assert_eq!(kept(vec![one, item("iii", 0, 60.0, 112.0)]), NONE);
}

/// Each kind of result has numbers of its own.
#[test]
fn the_name_decides_between_results_with_one_number() {
    let paper = |line: &str| {
        leads(&[
            "*Theorem 2.| _All of the kites that fly are red.|",
            "",
            "*Lemma 2.| _All of the kites that fly are blue.|",
            "",
            FILLER,
            line,
            ENOUGH,
        ])
    };
    assert_eq!(paper("By Lemma 2 it is."), ["Lemma 2"]);
    assert_eq!(paper("By Theorem 2 it is."), ["Theorem 2"]);
    // There is no such thing, and guessing is worse than nothing.
    assert_eq!(paper("By Corollary 2 it is."), NONE);
}

/// The author calls Lemma 3.2 a theorem. That is kept, but not shown.
#[test]
fn a_result_by_another_name_is_kept_but_not_shown() {
    let found = index(vec![text(&[
        "*Lemma 3.2.| _All of the kites that fly are red.|",
        "",
        FILLER,
        "By Theorem 3.2 it is.",
    ])]);
    assert_eq!(shown(&found), NONE);
    let [mention] = found.mentions.as_slice() else {
        panic!("{:?}", found.mentions);
    };
    assert_eq!(
        (mention.confidence, &mention.aim),
        (sure::RENAMED, &Some(Aim::Thing(0)))
    );
}

#[test]
fn a_part_of_a_figure_or_a_formula_leads_to_the_whole() {
    let found = index(vec![page(&[
        (FILLER, 50.0, 60.0),
        ("$x = y + z|", 150.0, 84.0),
        ("(2.1)", 325.0, 84.0),
        (FILLER, 50.0, 108.0),
        ("Figure 2. Some red kites.", 50.0, 140.0),
        (FILLER, 50.0, 170.0),
        (
            "By Figure 2a and by (2.1b) and equation (2.1c) it is.",
            50.0,
            182.0,
        ),
    ])]);
    assert_eq!(shown(&found), ["Figure 2", "(2.1)", "(2.1)"]);
}

/// "Condition (2.1)" is a formula, if there is no such condition.
#[test]
fn a_name_with_a_number_in_brackets_may_be_a_formula() {
    let found = index(vec![page(&[
        (FILLER, 50.0, 60.0),
        ("$x = y + z|", 150.0, 84.0),
        ("(2.1)", 325.0, 84.0),
        (FILLER, 50.0, 108.0),
        (
            "By condition (2.1) it is, but not by Condition 2.1 here.",
            50.0,
            120.0,
        ),
    ])]);
    assert_eq!(shown(&found), ["(2.1)"]);
}

/// A paper that cites by author and year, with these entries.
fn by_year(line: &str, entries: &[&str]) -> Vec<usize> {
    let mut lines = vec![FILLER, line, FILLER, "", "*References|", ""];
    for entry in entries {
        lines.extend([*entry, ""]);
    }
    let found = index(vec![text(&lines)]);
    assert_eq!(found.entries.len(), entries.len(), "{:?}", found.entries);
    let mentions = found.mentions.iter().filter(|m| m.confidence >= SHOWN);
    let aims = mentions.filter_map(|m| match m.aim {
        Some(Aim::Entry(entry)) => Some(entry),
        _ => None,
    });
    aims.collect()
}

#[test]
fn an_author_and_a_year_name_one_entry() {
    let entries = [
        "Durrett, C. (1990). Kites. Imaginary Press.",
        "Durrett, C. and Nobody, A. (1990). Birds. Imaginary Press.",
        "Durrett, C. (1995a). Red kites. Imaginary Press.",
        "Durrett, C. (1995b). Blue kites. Imaginary Press.",
        "Durrettson, C. (1991). Clouds. Imaginary Press.",
        "Else, B., after an idea that he had from Durrett (1992).",
    ];
    // As many authors as are named.
    assert_eq!(by_year("By Durrett (1990) it is.", &entries), [0]);
    assert_eq!(
        by_year("By Durrett and Nobody (1990) it is.", &entries),
        [1]
    );
    assert_eq!(by_year("By Durrett (1995b) it is.", &entries), [3]);
    // Either of two, another person, and another year.
    assert_eq!(by_year("By Durrett (1995) it is.", &entries), [0; 0]);
    assert_eq!(by_year("By Durrett (1991) it is.", &entries), [0; 0]);
    assert_eq!(by_year("By Durrett (1999) it is.", &entries), [0; 0]);
    // The first author comes first.
    assert_eq!(
        by_year("By Nobody and Durrett (1990) it is.", &entries),
        [1]
    );
    assert_eq!(by_year("By Durrett (1992) it is.", &entries), [0; 0]);
}

/// Papers that write "(2.2)" for Theorem 2.2 have the number in front, or no formula with
/// such numbers.
#[test]
fn a_number_in_brackets_may_be_a_result() {
    let paper = |first: &str, second: &str| {
        leads(&[
            first,
            "",
            second,
            "",
            FILLER,
            "It follows from (2.2) that this is so.",
            ENOUGH,
        ])
    };
    let in_front = paper(
        "*2.1 Theorem.| _All of the kites that fly are red.|",
        "*2.2 Lemma.| _All of the kites that fly are blue.|",
    );
    assert_eq!(in_front, ["Lemma 2.2"]);
    let behind = paper(
        "*Theorem 2.1.| _All of the kites that fly are red.|",
        "*Lemma 2.2.| _All of the kites that fly are blue.|",
    );
    assert_eq!(
        behind,
        ["Lemma 2.2"],
        "no formula has a number with a point"
    );
}

/// Where formulas have such numbers of their own, "(2.2)" is one that was not read.
#[test]
fn a_number_in_brackets_is_no_result_where_formulas_have_numbers() {
    let found = index(vec![page(&[
        (
            "*Theorem 2.1.| _All of the kites that fly are red.|",
            50.0,
            60.0,
        ),
        (
            "*Lemma 2.2.| _All of the kites that fly are blue.|",
            50.0,
            84.0,
        ),
        (FILLER, 50.0, 108.0),
        ("$x = y + z|", 150.0, 132.0),
        ("(2.1)", 325.0, 132.0),
        (FILLER, 50.0, 156.0),
        (
            "It follows from (2.2) that this is so, and from (2.1).",
            50.0,
            168.0,
        ),
    ])]);
    assert_eq!(shown(&found), ["(2.1)"]);
}

/// "Lemma 1" of the second part, and the one of the first.
#[test]
fn the_nearest_one_before_a_reference_is_meant() {
    let part = |title: &str, lemma: &str| {
        text(&[
            title,
            "",
            lemma,
            "",
            FILLER,
            "By Lemma 1 it is all as it should be.",
        ])
    };
    let found = index(vec![
        part("*1 Kites|", "*Lemma 1.| _All kites that fly are red ones.|"),
        part(
            "*2 Birds|",
            "*Lemma 1.| _No bird stays in the air for ever.|",
        ),
    ]);
    let pages = found.mentions.iter().map(|m| found.target(m).unwrap().page);
    assert_eq!(pages.collect::<Vec<_>>(), [0, 1]);
    assert!(found.mentions.iter().all(|m| m.confidence == sure::CHOSEN));
}

/// The numbers beside formulas refer to nothing, and headings neither.
#[test]
fn what_is_referred_to_is_no_reference_itself() {
    let found = index(vec![page(&[
        ("*1 Kites|", 50.0, 60.0),
        (
            "*Theorem 1.1.| _All of the kites that fly are red.|",
            50.0,
            84.0,
        ),
        (FILLER, 50.0, 108.0),
        ("(1.2)", 50.0, 132.0),
        ("$x + y + z = a + b|", 150.0, 132.0),
        ("$x + y + z = a + c|", 150.0, 156.0),
        ("(1.3)", 325.0, 156.0),
        (FILLER, 50.0, 180.0),
    ])]);
    assert_eq!(found.things.len(), 4, "{:?}", found.things);
    assert_eq!(found.mentions, []);
}

/// A formula belongs to the statement that it stands in.
#[test]
fn a_formula_is_part_of_the_result_around_it() {
    let found = index(vec![page(&[
        (
            "*Theorem 1.1.| _All of the kites that fly satisfy|",
            50.0,
            60.0,
        ),
        ("$x = y + z|", 150.0, 84.0),
        ("(1.2)", 325.0, 84.0),
        (
            "_whatever the wind and the length of the line may be.|",
            50.0,
            108.0,
        ),
        ("", 50.0, 120.0),
        (
            "Proof. We have a word here, and now more of them for you,",
            50.0,
            150.0,
        ),
        ("$x = y + a|", 150.0, 174.0),
        ("(1.3)", 325.0, 174.0),
        (FILLER, 50.0, 198.0),
    ])]);
    let formulas = found
        .things
        .iter()
        .filter(|t| t.kind == ThingKind::Equation);
    let inside: Vec<_> = formulas.map(|t| (t.label.as_str(), t.inside)).collect();
    assert_eq!(inside, [("1.2", Some(0)), ("1.3", None)]);
}

fn candidate(form: Form, label: &str) -> Candidate {
    Candidate {
        form,
        text: label.into(),
        label: label.into(),
        part: String::new(),
        places: vec![entries(&["1"])[0].start],
        outside: None,
        sentence: String::new(),
        at: 0..0,
    }
}

/// Whether references of this form are doubted, of which so many lead somewhere, and so many
/// nowhere.
fn doubted(form: impl Fn(usize) -> Form, label: &str, known: usize, unknown: usize) -> bool {
    let candidates: Vec<Candidate> = (0..known + unknown)
        .map(|at| candidate(form(at), label))
        .collect();
    let mut aims: Vec<Option<(Aim, u8)>> = (0..known + unknown)
        .map(|at| (at < known).then_some((Aim::Thing(0), sure::CERTAIN)))
        .collect();
    let entries: Vec<String> = (1..=8).map(|n| n.to_string()).collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    doubt_misread(&candidates, &self::entries(&entries), &mut aims);
    aims.iter().flatten().any(|(_, sure)| *sure < SHOWN)
}

/// One or two that lead nowhere may be mistakes of the author.
#[test]
fn a_few_references_that_lead_nowhere_raise_no_doubt() {
    let cited = |at: usize| Form::Cited {
        bracket: at,
        range: false,
    };
    assert!(!doubted(cited, "7", 1, 1), "one is a slip");
    assert!(!doubted(cited, "7", 8, 2), "a quarter");
    assert!(doubted(cited, "7", 7, 2));
    assert!(doubted(cited, "7", 1, 2));

    let year = |_| Form::Year {
        names: vec!["durrett".into()],
        others: false,
    };
    assert!(!doubted(year, "1990", 1, 2), "two are slips");
    assert!(!doubted(year, "1990", 6, 3), "a half");
    assert!(doubted(year, "1990", 5, 3));

    let named = |_| Form::Named(crate::index::names::name("Theorem"), false);
    assert!(!doubted(named, "3.2", 1, 2), "two are slips");
    assert!(!doubted(named, "3.2", 5, 3), "three to five");
    assert!(doubted(named, "3.2", 4, 3));
    let number = |_| Form::Number(Before::Leads, Word::Other);
    assert!(!doubted(number, "3.2", 5, 3));
    assert!(doubted(number, "3.2", 4, 3));
    assert!(!doubted(number, "3", 1, 9), "may be anything");
}

#[test]
fn a_bracket_with_a_label_that_none_can_have_raises_no_doubt() {
    let cited = |at: usize| Form::Cited {
        bracket: at,
        range: false,
    };
    for label in ["0", "1000", "see it", "Ath1"] {
        assert!(!doubted(cited, label, 1, 9), "{label}");
    }
    assert!(doubted(cited, "999", 1, 9));
}

/// Labels that are not all numbers say nothing about gaps.
#[test]
fn a_few_numbers_among_other_labels_have_no_gaps() {
    assert!(!has_gaps(&entries(&["7", "Nob", "Dur"])));
    assert!(!has_gaps(&entries(&["Dur", "3", "Nob", "Ath", "9"])));
    assert!(has_gaps(&entries(&["Dur", "3", "Nob", "9"])));
}

/// "Part 3" and "Step 3" may be of anything.
#[test]
fn a_step_is_found_but_not_shown_if_nothing_has_its_name() {
    let paper = |line: &str| {
        let found = index(vec![text(&[
            "*Theorem 3.| _All of the kites that fly are red.|",
            "",
            FILLER,
            line,
            ENOUGH,
        ])]);
        shown(&found)
    };
    assert_eq!(paper("By Theorem 3 it is."), ["Theorem 3"]);
    assert_eq!(paper("By Part 3 it is."), NONE);
    assert_eq!(paper("By Step 3 it is."), NONE);
    assert_eq!(paper("By Lemma 3 it is."), NONE);
    assert_eq!(paper("By Section 3 it is."), NONE);
    assert_eq!(paper("By Figure 3 it is."), NONE);
}

/// The names of authors above the introduction look like titles of appendices.
#[test]
fn an_initial_above_the_first_section_is_no_appendix() {
    let found = index(vec![text(&[
        "*A. Nobody|",
        "",
        "*1 Introduction|",
        "",
        FILLER,
        "",
        "*2 Kites|",
        "",
        FILLER,
        "",
        "*A. Proofs|",
        "",
        FILLER,
        "It is shown in Section A and in Section 2.",
        ENOUGH,
    ])]);
    let sections: Vec<&str> = found.things.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(sections, ["Introduction", "Kites", "Proofs"]);
    assert_eq!(shown(&found), ["Section A", "Section 2"]);
}

/// An introduction states what is proved later. References mean the place in its section.
#[test]
fn a_result_is_where_its_section_is() {
    let found = index(vec![text(&[
        "*1 Introduction|",
        "",
        "*Theorem 2.1.| _All of the kites that fly are red.|",
        "",
        FILLER,
        "",
        "*2 Kites|",
        "",
        "*Theorem 2.1.| _All of the kites that fly are red.|",
        "",
        "By Theorem 2.1 it is.",
        ENOUGH,
    ])]);
    let theorem = found.things.iter().find(|t| t.label == "2.1").unwrap();
    assert_eq!(theorem.start.area.top, 60.0 + 12.0 * 8.0);
    assert_eq!(theorem.also.len(), 1);
    assert_eq!(theorem.also[0].area.top, 60.0 + 12.0 * 2.0);
}

fn draft(kind: ThingKind, label: &str, strength: Strength) -> Draft {
    let area = frakreader_model::Rect::default();
    Draft {
        kind,
        name: None,
        written: String::new(),
        label: label.into(),
        title: String::new(),
        start: Place {
            page: 0,
            column: 0,
            area,
        },
        free: f32::INFINITY,
        strength,
        number_first: false,
        heading: area,
        opening: String::new(),
    }
}

/// The numbers of the sections among these titles. A star says that one stands alone in its
/// line.
fn chain(titles: &[&str]) -> Option<Vec<String>> {
    let drafts: Vec<_> = titles
        .iter()
        .map(|title| {
            let (label, strength) = match title.strip_suffix('*') {
                Some(label) => (label, Strength::Clear),
                None => (*title, Strength::Likely),
            };
            (draft(ThingKind::Section, label, strength), None)
        })
        .collect();
    let kept = section_chain(&drafts)?;
    let kept = titles.iter().enumerate().filter(|(at, _)| kept[at]);
    Some(kept.map(|(at, title)| format!("{title}@{at}")).collect())
}

#[test]
fn the_numbers_of_sections_grow_through_the_paper() {
    let some = |kept: &[&str]| Some(kept.iter().map(ToString::to_string).collect::<Vec<_>>());
    assert_eq!(chain(&["1", "2", "3"]), some(&["1@0", "2@1", "3@2"]));
    assert_eq!(
        chain(&["1", "1.1", "1.2", "2"]),
        some(&["1@0", "1.1@1", "1.2@2", "2@3"])
    );
    // Parts of a list begin again.
    assert_eq!(
        chain(&["1*", "1", "2", "2*", "3*"]),
        some(&["1*@0", "2*@3", "3*@4"])
    );
    // After the table of contents they are all there once more.
    assert_eq!(
        chain(&["1", "2", "3", "1", "2", "3"]),
        some(&["1@3", "2@4", "3@5"])
    );
    // The same number twice is no growth.
    assert_eq!(chain(&["1", "1"]), some(&["1@1"]));
    // What stands alone counts more, so that two of these are like three others.
    assert_eq!(chain(&["7*", "8*", "1", "2"]), None, "too few are left");
    assert_eq!(chain(&["7*", "8*", "9*", "1", "2", "3", "4"]), None);
    assert_eq!(chain(&["5", "4", "3", "2", "1"]), None);
    assert_eq!(
        chain(&["5", "1", "2", "3", "4"]),
        some(&["1@1", "2@2", "3@3", "4@4"])
    );
    assert_eq!(chain(&["A", "B"]), None);
    assert_eq!(chain(&[]), None);
}

/// Which of these formulas count: "3" is weak, "3?" faint, and "3!" clear.
fn weak(labels: &[&str]) -> Vec<String> {
    let drafts: Vec<_> = labels
        .iter()
        .map(|label| {
            let strength = match label.chars().last() {
                Some('?') => Strength::Faint,
                Some('!') => Strength::Clear,
                _ => Strength::Weak,
            };
            let label = label.trim_end_matches(['?', '!']);
            (draft(ThingKind::Equation, label, strength), None)
        })
        .collect();
    let found = weak_numbers(&drafts);
    let kept = labels
        .iter()
        .enumerate()
        .filter(|(at, _)| found.contains(at));
    kept.map(|(_, label)| (*label).to_owned()).collect()
}

#[test]
fn a_weak_number_is_a_formula_if_it_fits_between_others() {
    assert_eq!(weak(&["2!", "3", "9"]), ["3"], "after the second");
    assert_eq!(weak(&["3", "4!"]), ["3"], "before the fourth");
    assert_eq!(weak(&["1"]), NONE, "nothing is beside it");
    assert_eq!(weak(&["1", "1", "2!"]), NONE, "it is there twice");
    assert_eq!(weak(&["2.7"]), ["2.7"]);
    // What begins a sentence must fit on both sides, and nothing else may have its number.
    assert_eq!(weak(&["2!", "3?", "4!"]), ["3?"]);
    assert_eq!(weak(&["2!", "3?"]), NONE);
    assert_eq!(weak(&["3?", "4!"]), NONE);
    assert_eq!(weak(&["2!", "3?", "3!", "4!"]), NONE);
    assert_eq!(
        weak(&["2!", "3?", "3a!", "4!"]),
        NONE,
        "the formula is (3a)"
    );
    assert_eq!(weak(&["2!", "2a"]), NONE);
    assert_eq!(weak(&["A"]), NONE);
}

/// How sure "(2.2)" is as a result, for results and formulas with these numbers. Of the
/// results so many have the number first.
fn bare(results: &[&str], first: usize, formulas: &[&str]) -> (u8, bool) {
    let mut drafts: Vec<Draft> = Vec::new();
    for (at, label) in results.iter().enumerate() {
        let mut result = draft(ThingKind::Result, label, Strength::Clear);
        result.number_first = at < first;
        drafts.push(result);
    }
    let formulas = formulas.iter();
    drafts.extend(formulas.map(|label| draft(ThingKind::Equation, label, Strength::Clear)));
    bare_numbers(&drafts)
}

#[test]
fn results_and_formulas_may_be_counted_together() {
    let results = ["2.1", "2.3", "2.5", "2.7", "2.9"];
    let formulas = ["2.2", "2.4", "2.6", "2.8", "2.10"];
    assert_eq!(bare(&results, 0, &formulas), (sure::NUMBER, true));
    assert_eq!(
        bare(&results[..4], 0, &formulas),
        (sure::DOUBTFUL, false),
        "too few"
    );
    // One number of five that both have is too much.
    let shared = ["2.1", "2.4", "2.6", "2.8", "2.10"];
    assert_eq!(bare(&results, 0, &shared), (sure::DOUBTFUL, false));
    // Without formulas only a result can be meant, and more so with its number in front.
    assert_eq!(bare(&results, 0, &[]), (sure::CHOSEN, false));
    assert_eq!(bare(&results, 3, &[]), (sure::NUMBER, false));
    assert_eq!(
        bare(&results[..4], 2, &[]),
        (sure::CHOSEN, false),
        "half of them"
    );
}

/// "3. If they are red, then" is a part of a theorem and not Section 3, also if it stands
/// alone in its line.
#[test]
fn a_title_that_goes_on_is_a_part_of_a_list() {
    let titled = |label: &str, title: &str| {
        let mut draft = draft(ThingKind::Section, label, Strength::Clear);
        draft.title = title.into();
        (draft, None)
    };
    let drafts = [
        titled("1", "Kites"),
        titled("2", "Red kites"),
        titled("3", "Blue kites"),
        titled("1", "If they are green, then"),
        titled("2", "If they are red,"),
        titled("3", "If they are blue, then"),
    ];
    let kept = section_chain(&drafts).unwrap();
    let kept: Vec<usize> = (0..6).filter(|at| kept[at]).collect();
    assert_eq!(kept, [0, 1, 2]);
}
