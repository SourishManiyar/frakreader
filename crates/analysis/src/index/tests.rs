use std::time::{Duration, Instant};

use frakreader_model::{Aim, Char, Index, Mention, PageText, Rect, Size, ThingKind};

use super::Builder;
use crate::text::TextLayer;

pub const PAGE: Size = Size {
    width: 400.0,
    height: 600.0,
};
const FONTS: [&str; 4] = ["CMR10", "CMBX10", "CMTI10", "CMMI10"];

/// A page of lines, each with its left side and its height. Letters are 5 wide and 10 high.
/// `*` begins bold letters, `_` italics, `$` maths, and `|` ends them.
pub fn page(lines: &[(&str, f32, f32)]) -> TextLayer {
    let mut chars = Vec::new();
    for (text, left, top) in lines {
        let (mut x, mut font) = (*left, 0);
        for value in text.chars().chain(['\n']) {
            match value {
                '*' => font = 1,
                '_' => font = 2,
                '$' => font = 3,
                '|' => font = 0,
                _ => {
                    let empty = value.is_whitespace();
                    chars.push(Char {
                        value,
                        font,
                        size: 10.0,
                        bounds: Rect {
                            left: x,
                            top: *top,
                            right: if empty { x } else { x + 5.0 },
                            bottom: if empty { *top } else { top + 10.0 },
                        },
                    });
                    x += 5.0;
                }
            }
        }
    }
    TextLayer::new(PageText {
        squares: Vec::new(),
        fonts: FONTS.map(String::from).into(),
        chars,
    })
}

/// Lines below each other, 60 letters at most. An empty one leaves space.
pub fn text(lines: &[&str]) -> TextLayer {
    let lines = lines.iter().enumerate();
    let lines = lines.map(|(row, line)| (*line, 50.0, 60.0 + 12.0 * row as f32));
    page(&lines.collect::<Vec<_>>())
}

pub fn index(pages: Vec<TextLayer>) -> Index {
    let mut builder = Builder::new();
    for page in pages {
        builder.add(page, PAGE);
    }
    builder.finish()
}

/// What a mention points to, in short: "Theorem 5", "(2)", "\[12\]", an address, or nothing.
fn aim(index: &Index, mention: &Mention) -> String {
    match &mention.aim {
        Some(Aim::Thing(thing)) => {
            let thing = &index.things[*thing];
            match thing.kind {
                ThingKind::Equation => format!("({})", thing.label),
                _ => format!("{} {}", thing.name, thing.label),
            }
        }
        Some(Aim::Entry(entry)) => format!("[{}]", index.entries[*entry].label),
        Some(Aim::Web(address)) => address.as_str().into(),
        None => "nothing".into(),
    }
}

fn aims(index: &Index) -> Vec<(String, String)> {
    let mentions = index.mentions.iter();
    mentions.map(|m| (m.text.clone(), aim(index, m))).collect()
}

/// A paper with a Theorem 5, a Lemma 6, a Section 2, a formula (5) and entries 11 and 12,
/// and this sentence.
fn paper_with(sentence: &str) -> Index {
    let first = text(&[
        "*1 Introduction|",
        "",
        "We have a word here, and now more of them for a full line.",
        "",
        "*Theorem 5.| _All of the kites that fly are red ones, or not.|",
        "",
        "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
        "",
        "*2 Kites|",
        "",
        "We have a word here, and now more of them for a full line.",
    ]);
    let second = page(&[
        (
            "We have a word here, and now more of them for a full line.",
            50.0,
            60.0,
        ),
        ("$x = y + z|", 150.0, 84.0),
        ("(5)", 325.0, 84.0),
        (
            "We have a word here, and now more of them for a full line.",
            50.0,
            108.0,
        ),
        (sentence, 50.0, 120.0),
        (
            "We have a word here, and now more of them for a full line.",
            50.0,
            132.0,
        ),
        ("*References|", 50.0, 160.0),
        (
            "[11] C. Durrett, Kites, Imaginary Press, 1990.",
            50.0,
            180.0,
        ),
        (
            "[12] A. Nobody, More kites, Imaginary Press, 1995.",
            50.0,
            192.0,
        ),
    ]);
    index(vec![first, second])
}

/// "Theorem 5 of \[12\]" is never the Theorem 5 of this paper, however it is written.
#[test]
fn results_of_other_papers_are_never_taken_for_those_of_this_one() {
    for sentence in [
        "see [12, Theorem 5] for it.",
        "see [12, Thm. 5] for it.",
        "see [12, Theorem 5 and Lemma 6] for it.",
        "see [12; Theorem 5] for it.",
        "see [12: Theorem 5] for it.",
        "see [12, p. 7, Theorem 5] for it.",
        "see [12, Section 2, Theorem 5] for it.",
        "see [11, 12, Theorem 5] for it.",
        "see [see 12, Theorem 5] for it.",
        "by Theorem 5 of [12] it is.",
        "by Theorem 5 in [12] it is.",
        "by Theorem 5 from [12] it is.",
        "by Theorem 5 (ii) of [12] it is.",
        "by Theorems 5 and 6 of [12] it is.",
        "by Theorem 5 and Lemma 6 of [12] it is.",
        "by Theorem 5 and Lemma 6 in [12] it is.",
        "by Theorem 5 in Section 2 of [12] it is.",
        "by Theorem 5 of Nobody [12] it is.",
        "by Theorem 5 of A. Nobody [12] it is.",
        "by Theorem 5 of the paper [12] it is.",
        "by Theorem 5 of Nobody and Durrett [12] it is.",
        "by Theorem 5 of Nobody et al. [12] it is.",
        "by Theorem 5 of Nobody's book [12] it is.",
        "by Theorem 5 [12] it is.",
        "by Theorem 5 (see [12]) it is.",
        "by Theorem 5 ([12]) it is.",
        "by [12] Theorem 5 it is.",
        "see [12], Theorem 5.",
        "see [12], Chapter 1, Theorem 5.",
        "see [12] (Theorem 5) for it.",
        "see [12, Chapter 1], Theorem 5.",
        "by Theorem 5 of loc. cit. it is.",
        "by Theorem 5 of that paper it is.",
        "by Theorem 5 of Nobody (1995) it is.",
        "by Theorem 5 of Nobody it is.",
        "by Durrett (1990, Theorem 5) it is.",
        "by Durrett (1990), Theorem 5, it is.",
        "by Durrett [1990, Theorem 5] it is.",
        "by Durrett [1990] (Theorem 5) it is.",
        "by formula (5) of [12] it is.",
        "see [12, (5)] for it.",
        "see [12, Section 2] for it.",
        "by Section 2 of [12] it is.",
    ] {
        let index = paper_with(sentence);
        assert_eq!(index.entries.len(), 2, "{sentence}");
        for mention in &index.mentions {
            let own = matches!(mention.aim, Some(Aim::Thing(_)));
            assert!(
                !own,
                "{sentence}: {:?} is {}",
                mention.text,
                aim(&index, mention)
            );
        }
    }
}

#[test]
fn results_of_this_paper_are_still_found_beside_citations() {
    for (sentence, expected) in [
        ("by Theorem 5 and [12] it is.", "Theorem 5"),
        ("by [12] and Theorem 5 it is.", "Theorem 5"),
        ("by [12, Lemma 1] and Theorem 5.", "Theorem 5"),
        ("by Theorem 5. In [12] it is.", "Theorem 5"),
        ("by Theorem 5 of Section 2 it is.", "Theorem 5"),
        ("in 1995, Theorem 5 was new.", "Theorem 5"),
        ("by Theorem 5, see also [12].", "Theorem 5"),
        ("by the proof of Lemma 6 it is.", "Lemma 6"),
        ("by formula (5) and [12] it is.", "(5)"),
    ] {
        let index = paper_with(sentence);
        let found = aims(&index);
        assert!(
            found.iter().any(|(_, aim)| aim == expected),
            "{sentence}: {found:?}"
        );
    }
}

#[test]
fn another_paper_is_the_target_and_says_which_part() {
    for (sentence, part) in [
        ("see [12, Theorem 5] for it.", "Theorem 5"),
        ("by Theorem 5 of [12] it is.", "Theorem 5"),
        ("see [12, p. 7, Theorem 5] for it.", "p. 7, Theorem 5"),
    ] {
        let index = paper_with(sentence);
        let mut mentions = index.mentions.iter();
        let found = mentions.find(|m| m.part == part);
        let found = found.unwrap_or_else(|| panic!("{sentence}: {:?}", index.mentions));
        assert_eq!(aim(&index, found), "[12]", "{sentence}");
    }
}

#[test]
fn lists_ranges_and_short_forms_are_several_mentions() {
    let found = |sentence: &str| {
        let index = paper_with(sentence);
        let found = aims(&index).into_iter().filter(|(_, aim)| aim != "nothing");
        found.map(|(_, aim)| aim).collect::<Vec<_>>()
    };
    assert_eq!(
        found("by Thm. 5 and Lem. 6 it is."),
        ["Theorem 5", "Lemma 6"]
    );
    assert_eq!(
        found("see [11, 12] and [11–12]."),
        ["[11]", "[12]", "[11]", "[12]"]
    );
    assert_eq!(found("by Eq. (5) in §2 it is."), ["(5)", "Section 2"]);
    assert_eq!(found("by Theorem 5(ii) it is."), ["Theorem 5"]);
    // Neither an interval, a value, nor a pair.
    assert_eq!(found("all $x| in [11, 12] are small."), [""; 0]);
    assert_eq!(found("so [0, 11] is long."), [""; 0]);
    assert_eq!(found("as $f|(5) is small."), [""; 0]);
}

#[test]
fn each_part_of_a_reference_has_its_place() {
    let index = paper_with("by Theorem 5 and Lemma 6 it is.");
    let areas: Vec<_> = index
        .mentions
        .iter()
        .map(|m| (m.places.len(), m.places[0].area))
        .collect();
    assert_eq!(areas.len(), 2);
    assert_eq!(
        (areas[0].0, areas[0].1.left, areas[0].1.right),
        (1, 65.0, 110.0)
    );
    assert_eq!(
        (areas[1].0, areas[1].1.left, areas[1].1.right),
        (1, 135.0, 170.0)
    );
    assert_eq!(index.mentions[0].places[0].page, 1);
    let sentence = &index.mentions[0].sentence;
    assert!(
        sentence.ends_with("by Theorem 5 and Lemma 6 it is."),
        "{sentence}"
    );
}

/// "Theorem" at the end of a page, and "5" at the beginning of the next one. The lines at
/// the top of each page are not between them.
#[test]
fn a_reference_goes_on_in_the_next_line_and_on_the_next_page() {
    let pages = |end: &str, start: &str| {
        let head = ("A PAPER ON KITES", 150.0, 20.0);
        let filler = "We have a word here, and now more of them for a full line.";
        let first = page(&[
            head,
            (
                "*Theorem 5.| _All of the kites that fly are red ones, or not.|",
                50.0,
                72.0,
            ),
            (filler, 50.0, 100.0),
        ]);
        let middle = page(&[
            head,
            (filler, 50.0, 72.0),
            (filler, 50.0, 84.0),
            (end, 50.0, 96.0),
        ]);
        let last = page(&[
            head,
            (start, 50.0, 72.0),
            (filler, 50.0, 84.0),
            (filler, 50.0, 96.0),
        ]);
        index(vec![first, middle.clone(), middle, last])
    };
    let full = "We have words for the end of this page, and by the Theorem";
    let found = pages(
        full,
        "5 it is all as it should be, and so on to the end of this.",
    );
    let over = found.mentions.iter().find(|m| m.places.len() == 2);
    let over = over.unwrap_or_else(|| panic!("{:?}", found.mentions));
    assert_eq!(aim(&found, over), "Theorem 5");
    assert_eq!((over.places[0].page, over.places[1].page), (2, 3));
    // Another paper is only named on the next page.
    let full = "We have words for the end of this page, by Theorem 5 of the";
    let found = pages(
        full,
        "book [12] it is all as it should be, and so on to the end.",
    );
    assert!(
        found
            .mentions
            .iter()
            .all(|m| m.places[0].page < 2 || m.aim.is_none()),
        "{:?}",
        found.mentions
    );
}

/// An introduction may state a result that has its place further back.
#[test]
fn a_result_that_is_stated_twice_is_one() {
    let filler = "We have a word here, and now more of them for a full line.";
    let first = text(&[
        "*1 Introduction|",
        "",
        filler,
        "",
        "*Theorem 2.1.| _All of the kites that fly are red ones, or.|",
        "",
        filler,
    ]);
    let second = text(&[
        "*2 Kites|",
        "",
        filler,
        "",
        "*Theorem 2.1.| _All of the kites that fly are red ones, or.|",
        "",
        "We prove Theorem 2.1 now, and there is not much to it.",
    ]);
    let index = index(vec![first, second]);
    let results: Vec<_> = index
        .things
        .iter()
        .filter(|t| t.kind == ThingKind::Result)
        .collect();
    assert_eq!(results.len(), 1, "{results:?}");
    assert_eq!((results[0].start.page, results[0].also.len()), (1, 1));
    assert_eq!(results[0].also[0].page, 0);
    assert_eq!(
        index.mentions.len(),
        2,
        "the first statement refers to it as well"
    );
}

#[test]
fn sentences_that_begin_with_a_reference_are_no_headings() {
    let filler = "We have a word here, and now more of them for a full line.";
    let index = index(vec![text(&[
        "*Theorem 1.| _All of the kites that fly are red ones, or not.|",
        "",
        filler,
        "Theorem 1 no longer applies if there is no wind, or not at",
        "all, as we shall see.",
    ])]);
    assert_eq!(index.things.len(), 1, "{:?}", index.things);
    assert_eq!(aims(&index), [("Theorem 1".into(), "Theorem 1".into())]);
}

/// Numbers that begin again in each part are told apart by what is near, with less trust.
#[test]
fn numbers_that_begin_again_are_doubtful() {
    let part = |title: &str, lemma: &str| {
        text(&[
            title,
            "",
            lemma,
            "",
            "We have a word here, and by Lemma 1 it is all as it should.",
        ])
    };
    let index = index(vec![
        part(
            "*1 Red kites|",
            "*Lemma 1.| _All of the kites that fly are red ones, or not.|",
        ),
        part(
            "*2 Blue kites|",
            "*Lemma 1.| _No kite stays in the air for ever, or longer.|",
        ),
    ]);
    assert_eq!(index.mentions.len(), 2);
    for mention in &index.mentions {
        assert!(mention.confidence < 90, "{mention:?}");
        let target = index.target(mention).unwrap();
        assert_eq!(target.page, mention.places[0].page);
    }
}

#[test]
fn entries_without_labels_are_found_by_author_and_year() {
    let first = text(&[
        "This is due to Durrett (1990) and to Nobody and Else (1995),",
        "but not to Durrett (1995) or Else (1990), as was thought.",
    ]);
    let second = page(&[
        ("*References|", 50.0, 60.0),
        (
            "Durrett, C. (1990). Kites that fly in the wind, or do not.",
            50.0,
            80.0,
        ),
        ("Imaginary Press.", 65.0, 92.0),
        (
            "Nobody, A. and Else, B. (1995). More about the kites that we",
            50.0,
            104.0,
        ),
        (
            "have seen. Imaginary Press. arXiv:math/9703123",
            65.0,
            116.0,
        ),
    ]);
    let index = index(vec![first, second]);
    assert_eq!(index.entries.len(), 2, "{:?}", index.entries);
    assert_eq!(index.entries[1].arxiv.as_deref(), Some("math/9703123"));
    let entries: Vec<_> = index
        .mentions
        .iter()
        .filter_map(|m| match m.aim {
            Some(Aim::Entry(entry)) => Some((m.text.as_str(), entry)),
            _ => None,
        })
        .collect();
    assert_eq!(entries, [("Durrett 1990", 0), ("Nobody Else 1995", 1)]);
}

/// A generator that always gives the same numbers.
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

/// Text from a PDF can be anything. Nothing may stop the program, and no place may lie on a
/// page that there is not.
#[test]
fn any_text_gives_an_index() {
    const WORDS: [&str; 44] = [
        "Theorem",
        "Lemmas",
        "Thm.",
        "(2.1)",
        "(5)",
        "[12",
        "]",
        "[",
        "(",
        ")",
        "of",
        "in",
        "and",
        "–",
        ",",
        ".",
        "3.2",
        "2",
        "A",
        "IV",
        "*Theorem 3.| ",
        "§",
        "§§",
        "References",
        "[1]",
        "1.",
        "1995",
        "(1995)",
        "Smith",
        "et al.",
        "arXiv:",
        "math/9703123",
        "http://",
        "www.a.org/",
        "10.1000/",
        "doi:",
        "\u{0}",
        "\u{2}",
        "é\u{301}",
        "ﬁ",
        "𝔸",
        "\u{202E}",
        "Figure 1:",
        "_x|",
    ];
    let mut numbers = Numbers(0x9E37_79B9_7F4A_7C15);
    for _ in 0..150 {
        let pages: Vec<TextLayer> = (0..1 + numbers.next(5))
            .map(|_| {
                let lines: Vec<(String, f32, f32)> = (0..numbers.next(30))
                    .map(|row| {
                        let words = (0..numbers.next(12)).map(|_| WORDS[numbers.next(WORDS.len())]);
                        let line = words.collect::<Vec<_>>().join(["", " "][numbers.next(2)]);
                        let left = [50.0, 65.0, 210.0, -20.0][numbers.next(4)];
                        let jump = [0.0, 0.0, 0.0, 300.0, -40.0][numbers.next(5)];
                        (line, left, 40.0 + 12.0 * row as f32 + jump)
                    })
                    .collect();
                let lines: Vec<_> = lines.iter().map(|(l, x, y)| (l.as_str(), *x, *y)).collect();
                page(&lines)
            })
            .collect();
        let count = pages.len();
        let index = index(pages);
        for mention in &index.mentions {
            assert!(!mention.places.is_empty());
            assert!(mention.places.iter().all(|place| place.page < count));
            match mention.aim {
                Some(Aim::Thing(thing)) => assert!(thing < index.things.len()),
                Some(Aim::Entry(entry)) => assert!(entry < index.entries.len()),
                _ => {}
            }
        }
    }
}

/// Twice as much on a page must not take four times as long.
#[test]
fn long_pages_do_not_take_forever() {
    for piece in [
        "(1) ",
        "[1] Theorem 5 ",
        "[",
        "(",
        "Theorem ",
        "Smith and ",
        "Theorem 1 and ",
        "1995 ",
        "[1, ",
        "of ",
        "a",
        "§",
        "http://a.",
        "Theorem 5 of Smith ",
        "(1),",
    ] {
        let line = piece.repeat(60_000 / piece.len());
        let lines: Vec<String> = line
            .as_bytes()
            .chunks(60)
            .map(|part| String::from_utf8_lossy(part).into_owned())
            .collect();
        let lines: Vec<(&str, f32, f32)> = lines
            .iter()
            .enumerate()
            .map(|(row, line)| (line.as_str(), 50.0, 10.0 + 12.0 * row as f32))
            .collect();
        let layer = page(&lines);
        let start = Instant::now();
        index(vec![layer]);
        let time = start.elapsed();
        assert!(time < Duration::from_secs(4), "{piece:?}: {time:?}");
    }
}

#[test]
fn a_paper_without_text_or_pages_has_an_empty_index() {
    assert_eq!(index(Vec::new()), Index::default());
    assert_eq!(index(vec![page(&[]), page(&[])]), Index::default());
    // Places and sizes that are no numbers.
    let mut text = page(&[("Theorem 1. A kite is red.", 50.0, 60.0)])
        .page()
        .clone();
    for (number, c) in text.chars.iter_mut().enumerate() {
        match number % 4 {
            0 => c.bounds.left = f32::NAN,
            1 => c.bounds.bottom = f32::INFINITY,
            2 => c.size = f32::NAN,
            _ => c.size = 0.0,
        }
    }
    index(vec![TextLayer::new(text)]);
}

/// "(2)" is the second part of a lemma here, and not the formula (2) much further on.
#[test]
fn a_part_of_a_list_is_not_taken_for_a_formula() {
    let first = text(&[
        "*Lemma 1.| _The following are the same for every walk.|",
        "_(1) It ends at a corner after some time.|",
        "_(2) It passes every street at most twice.|",
        "",
        "_Proof.| That the first of them gives the other is clear.",
        "So there is nothing left to show, and (2) follows at once.",
        "",
        "Something else begins here, and it has nothing to do with",
        "what was shown before about any walks and their corners.",
    ]);
    let second = page(&[
        (
            "The number of all steps is what we need now, which is",
            50.0,
            60.0,
        ),
        ("$x = y + z|", 150.0, 84.0),
        ("(2)", 335.0, 84.0),
        (
            "and that was to be shown for all of the numbers here.",
            50.0,
            108.0,
        ),
    ]);
    let index = index(vec![first, second]);
    let two = index.mentions.iter().filter(|m| m.text == "(2)");
    assert!(two.clone().all(|m| m.confidence < super::SHOWN), "{two:?}");
    let items = index.things.iter().filter(|t| t.kind == ThingKind::Item);
    let items: Vec<_> = items.map(|t| (t.label.as_str(), t.inside)).collect();
    assert_eq!(items, [("1", Some(0)), ("2", Some(0))]);
}

#[test]
fn parts_of_a_result_are_known_and_references_in_a_line_are_none() {
    let index = index(vec![text(&[
        "*Lemma 1.| _The following are the same for every walk.|",
        "_(i) It ends at a corner after some time.|",
        "_(ii) It passes every street at most twice.|",
        "_(iii) It is short.|",
        "",
        "_Proof.| We begin with the first of them, and see that by",
        "(i) nothing is lost. The rest is clear.",
    ])]);
    let items = index.things.iter().filter(|t| t.kind == ThingKind::Item);
    let items: Vec<_> = items.map(|t| t.label.as_str()).collect();
    assert_eq!(items, ["i", "ii", "iii"]);
}

/// Where formulas and results are counted together, the number of a lemma beside a formula
/// says why that holds.
#[test]
fn a_number_noted_beside_a_formula_is_a_reference() {
    let mut first = vec![("*1 Walks|", 50.0, 60.0)];
    let numbers: Vec<(String, String)> = (1..7)
        .map(|n| {
            let result = format!("*Lemma (1.{}).| _Every walk of kind {n} ends.|", 2 * n);
            (result, format!("(1.{})", 2 * n + 1))
        })
        .collect();
    for (n, (result, number)) in numbers.iter().enumerate() {
        let top = 90.0 + 80.0 * n as f32;
        first.push((result, 50.0, top));
        first.push(("$x = y + z|", 150.0, top + 24.0));
        first.push((number, 325.0, top + 24.0));
        first.push(("and so on, as it was before.", 50.0, top + 48.0));
    }
    let second = page(&[
        (
            "This gives, as we have seen before, all that is needed:",
            50.0,
            60.0,
        ),
        ("$a = b + c|", 150.0, 84.0),
        ("(1.4)", 325.0, 84.0),
        ("$= d + e|", 150.0, 108.0),
        ("(1.3), (1.6)", 290.0, 108.0),
        (
            "and the rest is clear by (1.4) and by (1.6) once more.",
            50.0,
            132.0,
        ),
    ]);
    let index = index(vec![page(&first), second]);
    let places = |label: &str| {
        let mentions = index.mentions.iter().filter(|m| m.text == label);
        let targets = mentions.map(|m| index.target(m).map(|t| t.page));
        targets.collect::<Vec<_>>()
    };
    assert!(!places("(1.4)").is_empty() && places("(1.6)").len() > 1);
    let all = [places("(1.4)"), places("(1.6)"), places("(1.3)")].concat();
    assert!(all.iter().all(|page| *page == Some(0)), "{all:?}");
}

#[test]
fn the_number_of_a_formula_is_no_reference_to_it() {
    let index = index(vec![page(&[
        (
            "We ask for some things of all the numbers, namely that",
            50.0,
            60.0,
        ),
        ("(27)", 50.0, 84.0),
        ("$x = y + z|", 150.0, 84.0),
        ("(28)", 50.0, 108.0),
        ("The numbers are all different", 120.0, 108.0),
        ("(29)", 50.0, 132.0),
        ("$a = b + c|", 150.0, 132.0),
        (
            "and then we make use of (28) in what follows after that.",
            50.0,
            156.0,
        ),
    ])]);
    let tops = index.mentions.iter().map(|m| m.places[0].area.top);
    assert_eq!(tops.collect::<Vec<_>>(), [156.0]);
}

/// Every way to write a number, and what is taken for the number and for the part.
#[test]
fn numbers_and_parts_are_read_as_they_are_written() {
    let cases: &[(&str, &[(&str, &str)])] = &[
        // The point ends the sentence.
        ("See Theorem 3.2.", &[("Theorem 3.2", "")]),
        ("See Theorem 3.2, which", &[("Theorem 3.2", "")]),
        ("By Theorem 3.2.1 we see", &[("Theorem 3.2.1", "")]),
        ("By Table A-1 we see it", &[("Table A-1", "")]),
        ("By Theorem A.1 we see it", &[("Theorem A.1", "")]),
        ("By Theorem 2.1' we see it", &[("Theorem 2.1'", "")]),
        ("By Theorem 2.1's proof it", &[("Theorem 2.1", "")]),
        ("By Theorem 3.2a we see it", &[("Theorem 3.2a", "")]),
        // Parts, with or without a space or a point before them.
        ("By Theorem 3.2(ii) we see", &[("Theorem 3.2(ii)", "(ii)")]),
        ("By Theorem 3.2 (ii) we see", &[("Theorem 3.2(ii)", "(ii)")]),
        ("By Theorem 3.2.(b) we see", &[("Theorem 3.2(b)", "(b)")]),
        ("By Theorem 3.2(b2) we see", &[("Theorem 3.2(b2)", "(b2)")]),
        ("By Theorem 3.2(3) we see", &[("Theorem 3.2(3)", "(3)")]),
        // These are not parts.
        ("By Theorem 3.2 (see it) we", &[("Theorem 3.2", "")]),
        ("By Theorem 3.2 (or) we see", &[("Theorem 3.2", "")]),
        // No number at all.
        ("By Theorem x we see that", &[]),
        ("By Theorem 3.2kg we see", &[]),
        ("By Theorem ... we see it", &[]),
        // Where to look in another paper, and what only looks like it.
        ("It is in [12, Theorem 5] too", &[("[12]", "Theorem 5")]),
        ("It is in [12, p. 7] as well", &[("[12]", "p. 7")]),
        ("It is in [12, pp. 7-9] too", &[("[12]", "pp. 7-9")]),
        ("It is in [12, §2] as well", &[("[12]", "§2")]),
        ("It is in [12, Sec. 2] too", &[("[12]", "Sec. 2")]),
        ("It is in [12, page 7] too", &[("[12]", "page 7")]),
    ];
    let mut wrong = Vec::new();
    for (sentence, expected) in cases {
        let index = paper_with(sentence);
        let here = |m: &&Mention| (m.places[0].area.top - 120.0).abs() < 1.0;
        let found = index.mentions.iter().filter(here);
        let found: Vec<_> = found.map(|m| (m.text.as_str(), m.part.as_str())).collect();
        if found != *expected {
            wrong.push(format!("{sentence}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The box of a large sign reaches into the line below, where the formula is spoken of.
#[test]
fn a_reference_right_below_a_tall_formula_is_found() {
    let lines = page(&[
        (
            "We ask for something that holds for all the numbers, so",
            50.0,
            60.0,
        ),
        ("(1.1)", 50.0, 84.0),
        ("$x = S y + z|", 150.0, 84.0),
        (
            "and for the proof of it we have to make use of (1.1) only.",
            50.0,
            104.0,
        ),
    ]);
    let mut text = lines.page().clone();
    let sign = text.chars.iter_mut().find(|c| c.value == 'S').unwrap();
    (sign.bounds.top, sign.bounds.bottom) = (70.0, 113.0);
    let index = index(vec![TextLayer::new(text)]);
    let formula = index.things.iter().find(|t| t.label == "1.1").unwrap();
    assert!(formula.start.area.bottom > 110.0, "{:?}", formula.start);
    let found: Vec<_> = index.mentions.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(found, ["(1.1)"]);
}

/// "Def-" at the end of a line, and "inition 3.1" in the next one.
#[test]
fn a_name_may_be_divided_at_the_end_of_a_line() {
    for (first, second, whole) in [
        (
            "now we have what is needed for it, by the words of Def\u{2}",
            "inition 3.1 above, and nothing more is left to be said now.",
            "Definition 3.1",
        ),
        (
            "now we have what is needed for it, by the words of Re-",
            "mark 3.2 above, and nothing more is left to be said now.",
            "Remark 3.2",
        ),
    ] {
        let index = index(vec![text(&[
            "*Definition 3.1.| A kite is a thing that flies, or a bird.",
            "",
            "*Remark 3.2.| A bird is a thing that flies, or a kite.",
            "",
            "We have a word here, and now more of them for a full line.",
            first,
            second,
            "We have a word here, and now more of them for a full line.",
        ])]);
        assert_eq!(aims(&index), [(whole.into(), whole.into())]);
        assert_eq!(index.mentions[0].places.len(), 2);
    }
}

/// "Equations (3.1) & (3.2)" in a table: the last one is no formula.
#[test]
fn the_second_of_two_numbers_at_the_end_of_a_line_is_a_reference() {
    for joint in ["&", "and", "–", ","] {
        let line = format!("Equations (3.1) {joint} (3.2)");
        let first = page(&[
            (
                "We have a word here, and now more of them for a full line.",
                50.0,
                60.0,
            ),
            ("$x = y + z|", 150.0, 84.0),
            ("(3.1)", 315.0, 84.0),
            (
                "We have a word here, and now more of them for a full line.",
                50.0,
                108.0,
            ),
            ("$a = b + c|", 150.0, 132.0),
            ("(3.2)", 315.0, 132.0),
            (
                "We have a word here, and now more of them for a full line.",
                50.0,
                156.0,
            ),
        ]);
        let left = 340.0 - 5.0 * line.chars().count() as f32;
        let second = page(&[
            (
                "We have a word here, and now more of them for a full line.",
                50.0,
                60.0,
            ),
            ("$x, y, z|", 100.0, 84.0),
            (&line, left, 84.0),
            ("$a, b|", 100.0, 100.0),
            ("a sign", left, 100.0),
            (
                "We have a word here, and now more of them for a full line.",
                50.0,
                124.0,
            ),
        ]);
        let index = index(vec![first, second]);
        let formulas = index
            .things
            .iter()
            .filter(|t| t.kind == ThingKind::Equation);
        assert_eq!(formulas.count(), 2, "{joint}");
        let found: Vec<_> = aims(&index).into_iter().map(|(_, aim)| aim).collect();
        assert_eq!(found, ["(3.1)", "(3.2)"], "{joint}");
    }
}

/// "2.1.5. Red kites. For", with a title in italics, as many styles have it on the third level.
#[test]
fn a_title_in_italics_goes_on_in_the_same_line() {
    let index = index(vec![text(&[
        "*2 Kites|",
        "",
        "We have a word here, and now more of them for a full line.",
        "",
        "2.1.1. _Red kites (all).| For each of them there is a wind, and",
        "for each wind a kite, as we shall see now.",
        "",
        "2.1.2. _Blue ones.| By §2.1.1 there is nothing more to say of it.",
        "",
        "2.1.3. _Every kite that flies is a red one, and all others are",
        "_blue, or not a kite.|",
        "",
        "2.1.4. For _all| of them there is a wind, and more. By §2.1.2",
        "we are done.",
    ])]);
    let titles = index.things.iter().filter(|t| t.kind == ThingKind::Section);
    let titles: Vec<_> = titles.map(|t| t.label.as_str()).collect();
    assert_eq!(titles, ["2", "2.1.1", "2.1.2"], "{:?}", index.things);
    let found: Vec<_> = aims(&index).into_iter().map(|(_, aim)| aim).collect();
    assert_eq!(found, ["Section 2.1.1", "Section 2.1.2"]);
}

/// A paper with Theorem 6.1, Lemma 6.2, and these lines.
fn numbered_paper(lines: &[&str]) -> Index {
    let mut all = vec![
        "*Theorem 6.1.| _All of the kites that fly are red ones, or not.|",
        "",
        "*Lemma 6.2.| _All of the kites that fly are blue ones, or no.|",
        "",
        "We have a word here, and now more of them for a full line.",
    ];
    all.extend(lines);
    all.push("We have a word here, and now more of them for a full line.");
    index(vec![text(&all)])
}

/// "By 6.1 and 6.2", as many authors write who number everything alike.
#[test]
fn a_result_may_be_called_by_its_number_alone() {
    let index = numbered_paper(&[
        "The first follows from 6.2 at once. Now apply 6.1 to it, so",
        "that the other one is clear (cf. 6.2). This proves 6.1. We use",
        "6.1 and 6.2 once more. By 6.1, 6.2 it is enough.",
    ]);
    let found: Vec<_> = aims(&index).into_iter().map(|(_, aim)| aim).collect();
    let (one, two) = ("Theorem 6.1", "Lemma 6.2");
    assert_eq!(found, [two, one, two, one, one, two, one, two]);
    assert!(index.mentions.iter().all(|m| m.confidence >= super::SHOWN));
}

/// Numbers that count something are none, also if a result has the same.
#[test]
fn a_number_that_measures_is_no_reference() {
    for line in [
        "It has a length of 6.1 cm, and a weight of 6.2 g or less.",
        "It grows by 6.1% in a year, and by 6.2 percent in the next.",
        "It is a factor of 6.1 times more, and from 6.2 million to 9.",
        "We have a bound of $x = |6.1 here, and with $x > |6.2 there.",
        "It fell from 6.1 to 5.3 and from 6.2 to 4.9 and from 7.7 to 2.",
        "The numbers 6.1 and 6.2 are close, and the 6.1 is less.",
        "This was shown in 6.1 of [12] and by 6.2 of Kites (1999).",
    ] {
        let index = numbered_paper(&[line]);
        let shown = index
            .mentions
            .iter()
            .filter(|m| m.confidence >= super::SHOWN);
        assert_eq!(shown.count(), 0, "{line}: {:?}", index.mentions);
    }
}

/// An appendix by someone else has a bibliography of its own.
#[test]
fn an_entry_is_that_of_the_next_bibliography() {
    let entries = |first: f32, names: &[&'static str]| {
        let mut rows = vec![("*References|", 50.0, first)];
        for (n, name) in names.iter().enumerate() {
            rows.push((*name, 50.0, first + 20.0 + 12.0 * n as f32));
        }
        rows
    };
    let filler = "We have a word here, and now more of them for a full line.";
    let mut first = vec![
        (filler, 50.0, 60.0),
        (
            "This is due to Durrett [2], and not to anyone else at all.",
            50.0,
            72.0,
        ),
        (filler, 50.0, 84.0),
    ];
    first.extend(entries(
        120.0,
        &[
            "[1] C. Durrett, Kites, Imaginary Press, 1990.",
            "[2] A. Nobody, More kites, Imaginary Press, 1995.",
            "[3] A. Nobody, Yet more kites, Imaginary Press, 1997.",
            "[4] A. Nobody, Yet other kites, Imaginary Press, 1998.",
        ],
    ));
    let mut second = vec![
        ("*Appendix: Birds|", 50.0, 60.0),
        (filler, 50.0, 90.0),
        (
            "This is due to others [2], and [4] says nothing about it.",
            50.0,
            102.0,
        ),
        (filler, 50.0, 114.0),
    ];
    second.extend(entries(
        150.0,
        &[
            "[1] B. Else, Birds, Imaginary Press, 1990.",
            "[2] B. Else, More birds, Imaginary Press, 1995.",
            "[3] B. Else, Yet more birds, Imaginary Press, 1997.",
        ],
    ));
    let index = index(vec![page(&first), page(&second)]);
    let found: Vec<_> = index
        .mentions
        .iter()
        .map(|m| {
            (
                m.text.as_str(),
                index.target(m).map(|t| t.page),
                m.confidence >= super::SHOWN,
            )
        })
        .collect();
    // [4] is only in the other one, which is behind.
    assert_eq!(
        found,
        [
            ("[2]", Some(0), true),
            ("[2]", Some(1), true),
            ("[4]", Some(0), false)
        ]
    );
}

/// Two diagrams with "and" between them, and the number at the left.
#[test]
fn a_number_and_one_word_beside_a_diagram_is_that_of_the_diagram() {
    let filler = "We have a word here, and now more of them for a full line.";
    let index = index(vec![page(&[
        (filler, 50.0, 60.0),
        ("$x + y = z|", 150.0, 84.0),
        ("(3.2)", 50.0, 96.0),
        ("and", 200.0, 96.0),
        ("$a + b = c|", 250.0, 108.0),
        (
            "We have a word here, and by (3.2) more of them for a line.",
            50.0,
            132.0,
        ),
    ])]);
    assert_eq!(aims(&index), [("(3.2)".into(), "(3.2)".into())]);
}

/// "By (3.1) and / (3.2) and also": the last one only begins the line.
#[test]
fn a_reference_that_begins_a_line_is_no_formula() {
    for line in [
        "and also by what was said before that, as we shall see.",
        "implies the first of them, and that is all we need now.",
        "and also $a + b < c + d = x + y < z + w = u + v < q|",
    ] {
        let filler = "We have a word here, and now more of them for a full line.";
        let index = index(vec![page(&[
            (filler, 50.0, 60.0),
            (
                "We have a word here, and more than one of them, so that by",
                50.0,
                72.0,
            ),
            ("(3.2)", 50.0, 84.0),
            (line, 90.0, 84.0),
            (
                "We have a word here, and by (3.2) more of them for a line.",
                50.0,
                96.0,
            ),
        ])]);
        assert!(index.things.is_empty(), "{line}: {:?}", index.things);
        let shown = index.mentions.iter().filter(|m| m.aim.is_some());
        assert_eq!(shown.count(), 0, "{:?}", index.mentions);
    }
}

pub const FILLER: &str = "We have a word here, and now more of them for a full line.";

/// Where every mention leads that is shown, in the order of reading.
pub fn shown(index: &Index) -> Vec<String> {
    let sure = |m: &&Mention| m.confidence >= super::SHOWN && m.aim.is_some();
    let mentions = index.mentions.iter().filter(sure);
    mentions.map(|m| aim(index, m)).collect()
}

/// A page with the formula (3.1), Theorem 3.1 and Theorem 4.1 and some lines.
fn paper_with_formula(lines: &[&str]) -> Index {
    let mut all = vec![
        (
            "*Theorem 3.1.| _All of the kites that fly are red ones.|",
            50.0,
            60.0,
        ),
        (
            "*Theorem 4.1.| _All of the kites that fly are blue ones.|",
            50.0,
            84.0,
        ),
        (FILLER, 50.0, 108.0),
        ("$x = y + z|", 150.0, 132.0),
        ("(4.1)", 325.0, 132.0),
        (FILLER, 50.0, 156.0),
    ];
    let lines = lines.iter().enumerate();
    all.extend(lines.map(|(row, line)| (*line, 50.0, 168.0 + 12.0 * row as f32)));
    all.push(("*References|", 50.0, 300.0));
    all.push(("[1] C. Durrett, Kites, Imaginary Press, 1990.", 50.0, 320.0));
    all.push(("[2] A. Nobody, Birds, Imaginary Press, 1995.", 50.0, 332.0));
    index(vec![page(&all)])
}

/// The numbers of a list are written alike: brackets begin with the formulas.
#[test]
fn a_formula_after_a_theorem_is_no_theorem() {
    let index = paper_with_formula(&["It follows from Theorem 3.1, (4.1), and more of them here."]);
    assert_eq!(shown(&index), ["Theorem 3.1", "(4.1)"]);
    let index = paper_with_formula(&["It follows from Theorems (3.1) and (4.1) that this is so."]);
    assert_eq!(shown(&index), ["Theorem 3.1", "Theorem 4.1"]);
}

/// "We derived (4.1) in [2]" may be about the formula of this paper.
#[test]
fn a_formula_in_another_paper_is_doubtful_if_this_one_has_it_too() {
    let index = paper_with_formula(&["This is how we have derived (4.1) in [2], as you can see."]);
    assert_eq!(shown(&index), ["[2]"]);
    let index = paper_with_formula(&["This is how we have derived (4.1) of [2], as you can see."]);
    assert_eq!(shown(&index), ["[2]", "[2]"]);
}

/// "[2, Lemma 7], Theorem 3.1 is": the citation has its part already.
#[test]
fn a_citation_with_a_result_does_not_take_the_next_one() {
    let index =
        paper_with_formula(&["As was shown in [2, Lemma 7], Theorem 3.1 is true for them."]);
    assert_eq!(shown(&index), ["[2]", "Theorem 3.1"]);
}

/// Bold and alone in its line, "2 Examples" is the title of a section, unless the results
/// of the paper have their numbers in front.
#[test]
fn a_title_of_one_word_that_may_be_a_result_is_a_section() {
    let paper = |theorem: &str| {
        index(vec![text(&[
            "*1 Introduction|",
            "",
            FILLER,
            "",
            theorem,
            "",
            "*2 Examples|",
            "",
            "We have a word here, and in Section 2 more of them for you.",
        ])])
    };
    let found = paper("*Theorem 1.1.| _All of the kites that fly are red ones.|");
    assert_eq!(shown(&found), ["Section 2"]);
    let found = paper("*1.1 Theorem.| _All of the kites that fly are red ones.|");
    assert!(
        found
            .things
            .iter()
            .any(|t| t.kind == ThingKind::Result && t.label == "2"),
        "{:?}",
        found.things
    );
}

/// Some authors call their assumptions A1 and A2, with nothing else in front.
#[test]
fn a_bold_letter_with_a_number_is_a_result_without_a_name() {
    let index = index(vec![text(&[
        FILLER,
        "",
        "*A1| _All of the kites that fly are red ones, or not.|",
        "",
        FILLER,
        "",
        "*A2| _All of the kites that fly are blue ones, or not.|",
        "",
        "We have seen assumptions A1 and A2 above, and Assumption A2",
        "is the one that we need. Theorem A3 is not in this paper.",
    ])]);
    let labels: Vec<_> = index.things.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["A1", "A2"], "{:?}", index.things);
    assert_eq!(shown(&index), [" A1", " A2", " A2"]);
}

/// "(5.5), two of them" begins a line. The formula has a letter: (5.5a).
#[test]
fn a_number_that_begins_a_line_is_not_a_formula_with_letters() {
    let index = index(vec![page(&[
        (FILLER, 50.0, 60.0),
        ("$x = y + z|", 150.0, 84.0),
        ("(5.5a)", 320.0, 84.0),
        ("$x = y + z|", 150.0, 98.0),
        ("(5.5b)", 320.0, 98.0),
        ("$x = y + z|", 150.0, 122.0),
        ("(5.4)", 325.0, 122.0),
        ("$x = y + z|", 150.0, 146.0),
        ("(5.6)", 325.0, 146.0),
        (
            "We have a word here, and by (5.5) more of them for a line.",
            50.0,
            170.0,
        ),
        (
            "(5.5), two copies of them are here, but this is no formula",
            50.0,
            182.0,
        ),
        (FILLER, 50.0, 194.0),
    ])]);
    let labels: Vec<_> = index.things.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["5.5a", "5.5b", "5.4", "5.6"]);
    assert_eq!(shown(&index)[0], "(5.5a)");
}

/// A line of the table of contents leads to its section, also where it names a theorem.
#[test]
fn a_line_of_the_contents_is_one_reference() {
    let line = |top: f32, title: &'static str, number: &'static str| {
        [(title, 50.0, top), (number, 330.0, top)]
    };
    let mut first = vec![("*Contents|", 50.0, 60.0)];
    first.extend(line(80.0, "1. Kites", "1"));
    first.extend(line(92.0, "2. Proof of Theorem 1.1", "2"));
    first.extend(line(104.0, "Appendix A. More about kites [2]", "2"));
    let second = text(&[
        "*1. Kites|",
        "",
        FILLER,
        "",
        "*Theorem 1.1.| _All of the kites that fly are red ones.|",
        "",
        "*2. Proof of Theorem 1.1|",
        "",
        FILLER,
        "",
        "Appendix A. *More about kites [2]|",
        "",
        FILLER,
        "",
        "*References|",
        "",
        "[1] C. Durrett, Kites, Imaginary Press, 1990.",
        "[2] A. Nobody, More kites, Imaginary Press, 1995.",
    ]);
    let index = index(vec![page(&first), second]);
    assert_eq!(
        shown(&index),
        [
            "Section 1",
            "Section 2",
            "Appendix A",
            "[2]",
            "Theorem 1.1",
            "[2]"
        ],
        "the title of Section 2 names the theorem as well"
    );
}

/// Where the shown citations lead, for a paper of these lines and a bibliography.
fn cited_in(lines: &[&str], title: &str, entries: &[&str]) -> Vec<String> {
    let mut all: Vec<&str> = vec!["*1 Introduction|", "", FILLER];
    all.extend(lines);
    all.extend([FILLER, "", title, ""]);
    all.extend(entries);
    shown(&index(vec![text(&all)]))
}

const FOUR: [&str; 4] = [
    "C. Durrett, Kites, Imaginary Press, 1990.",
    "A. Nobody, Birds and other kites, J. Wind 12 (1995), 1-9.",
    "B. Else, Kites in the rain, J. Wind 14 (1997), 20-31.",
    "D. Someone and B. Else, Red kites, J. Wind 15 (1998), 3-5.",
];

/// The same entries with labels: "[1] ", "1. ", "(1) ", "1 ".
fn labelled(before: &str, after: &str) -> Vec<String> {
    let entries = FOUR.iter().enumerate();
    entries
        .map(|(at, entry)| format!("{before}{}{after}{entry}", at + 1))
        .collect()
}

#[test]
fn labels_of_entries_come_in_many_forms() {
    let lines = ["This was shown in [1, 3], and in [2] as well, and by Else [4]."];
    let all = ["[1]", "[3]", "[2]", "[4]"];
    for (before, after) in [("[", "] "), ("", ". "), ("(", ") "), ("", " "), ("[", "]")] {
        let entries = labelled(before, after);
        let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
        for title in ["*References|", "*7. Bibliography.|", ""] {
            assert_eq!(
                cited_in(&lines, title, &entries),
                all,
                "{title} {before}1{after}"
            );
        }
    }
}

/// A list of claims is no bibliography, also at the end and with labels like one.
#[test]
fn a_list_of_sentences_is_no_bibliography() {
    let found = index(vec![text(&[
        FILLER,
        "",
        "1. Every kite is red, and so on.",
        "2. No kite is blue, or green.",
        "3. All other kites are birds, as was said.",
        "4. There are no more of them.",
        "",
        "(1) Every kite is red, and so on.",
        "(2) No kite is blue, or green.",
        "(3) All other kites are birds, as was said.",
    ])]);
    assert!(found.entries.is_empty(), "{:?}", found.entries);
}

/// "References" at the end of the contents is followed by the first section.
#[test]
fn the_contents_do_not_begin_a_bibliography() {
    let found = index(vec![text(&[
        "*References|",
        "",
        "*1 Introduction|",
        "",
        FILLER,
        "",
        "*2 Kites, and birds|",
        "",
        FILLER,
    ])]);
    assert!(found.entries.is_empty(), "{:?}", found.entries);
}

/// An entry whose label could not be read is missing, and the others are still there.
#[test]
fn a_missing_label_does_not_end_the_bibliography() {
    let entries = [
        "1. C. Durrett, Kites, Imaginary Press, 1990.",
        "2. A. Nobody, Birds and other kites, J. Wind 12 (1995), 1-9.",
        "4. D. Someone and B. Else, Red kites, J. Wind 15 (1998), 3-5.",
        "5. D. Someone, Blue kites, J. Wind 16 (1999), 3-5.",
    ];
    let mut lines = vec![FILLER, "", "*References|", ""];
    lines.extend(entries);
    let found = index(vec![text(&lines)]);
    let labels: Vec<_> = found.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["1", "2", "4", "5"]);
}

/// An entry goes on after the page and the column end, and sections may come after all of them.
#[test]
fn a_bibliography_goes_over_pages_and_ends_before_a_section() {
    let first = text(&[
        FILLER,
        "",
        "*References|",
        "",
        "1. C. Durrett, Kites and what we know about them, Imaginary",
        "Press, 1990.",
        "2. A. Nobody, Birds and other kites that are not, J. Wind 12",
    ]);
    let second = text(&[
        "(1995), 1-9, and more.",
        "3. B. Else, Kites in the rain, J. Wind 14 (1997), 20-31.",
        "",
        "*4 More about kites|",
        "",
        "This was shown in [3], and there is one more thing to say.",
        "4. D. Someone, who knew this, is not named here, in 1998.",
    ]);
    let found = index(vec![first, second]);
    let labels: Vec<_> = found.entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, ["1", "2", "3"], "{:?}", found.entries);
    let second = &found.entries[1];
    assert!(
        second.text.ends_with("J. Wind 12 (1995), 1-9, and more."),
        "{second:?}"
    );
    assert_eq!(
        (found.entries[1].start.page, found.entries[1].end.page),
        (0, 1)
    );
    assert_eq!(shown(&found), ["[3]"]);
}

/// A paper that cites in round brackets, "(2; 3)", and has formulas (1) and (2).
fn round_paper(lines: &[&str]) -> Vec<String> {
    let mut all = vec![
        (FILLER, 50.0, 60.0),
        (
            "This is well known (1; 2; 4), and more of it is in (3, 4).",
            50.0,
            72.0,
        ),
        ("$x = y + z|", 150.0, 96.0),
        ("(1)", 335.0, 96.0),
        (FILLER, 50.0, 120.0),
        ("$x = y + z|", 150.0, 144.0),
        ("(2)", 335.0, 144.0),
        (FILLER, 50.0, 168.0),
    ];
    let lines = lines.iter().enumerate();
    all.extend(lines.map(|(row, line)| (*line, 50.0, 180.0 + 12.0 * row as f32)));
    all.push(("*References|", 50.0, 300.0));
    let entries = labelled("", ". ");
    let entries = entries.iter().enumerate();
    all.extend(entries.map(|(row, entry)| (entry.as_str(), 50.0, 320.0 + 12.0 * row as f32)));
    let found = shown(&index(vec![page(&all)]));
    assert_eq!(
        found[..5],
        ["[1]", "[2]", "[4]", "[3]", "[4]"],
        "groups cite"
    );
    found[5..].to_vec()
}

#[test]
fn citations_in_round_brackets_are_told_from_formulas() {
    // No formula has this number, or a name stands before it.
    assert_eq!(
        round_paper(&["This was shown in (3), and never again by others."]),
        ["[3]"]
    );
    assert_eq!(
        round_paper(&["This was shown by Durrett (1) and others, as it is."]),
        ["[1]"]
    );
    // A formula by name.
    assert_eq!(
        round_paper(&["We look at equation (2) and at the system (1) here."]),
        ["(2)", "(1)"]
    );
    for line in [
        "We look for all solutions of (2) that there are, or not.",
        "We look for all kites that satisfy (2), if there are any.",
        "These are the conditions (2) that we have had above here.",
        "We look at the systems (1) and (2) that are given above.",
    ] {
        assert_eq!(round_paper(&[line]).last().unwrap(), "(2)", "{line}");
    }
    // Either may be meant.
    assert_eq!(
        round_paper(&["This is like the proof of (2), and like that of (1)."]),
        [""; 0]
    );
    assert_eq!(
        round_paper(&["This was shown in (2), and so it was proven in (1)."]),
        [""; 0]
    );
}

/// Pairs of numbers are no citations where the paper cites in square brackets.
#[test]
fn pairs_of_numbers_cite_nothing() {
    let lines = [
        "The points (1, 2), (2, 3) and (3, 4) are on the kite of [1],",
        "and by [2] and [3] the points (1, 4) and (2, 4) are not.",
    ];
    let entries = labelled("[", "] ");
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    assert_eq!(
        cited_in(&lines, "*References|", &entries),
        ["[1]", "[2]", "[3]"]
    );
}

/// A page on which `^` begins small raised signs, `_` small lowered ones, and `|` ends them. Between two `$` are signs of
/// formulas, and `~` before a line makes it small.
pub fn raised_page(lines: &[String]) -> TextLayer {
    let mut chars = Vec::new();
    for (row, line) in lines.iter().enumerate() {
        let (mut x, mut small, mut font) = (50.0, false, 0);
        let mut lowered = false;
        let print = if line.starts_with('~') { 0.8 } else { 1.0 };
        let top = 60.0 + 14.0 * row as f32;
        for value in line.chars().chain(['\n']) {
            match value {
                '^' => (small, lowered) = (true, false),
                '_' => (small, lowered) = (true, true),
                '|' => small = false,
                '$' => font = 3 - font,
                '~' => {}
                _ => {
                    let empty = value.is_whitespace();
                    let (width, height) = if small { (3.0, 6.0) } else { (5.0, 10.0) };
                    let (width, height) = (print * width, print * height);
                    let top = match (small, lowered) {
                        (false, _) => top,
                        (true, false) => top - 1.0,
                        (true, true) => top + 5.0,
                    };
                    chars.push(Char {
                        value,
                        font,
                        size: height,
                        bounds: Rect {
                            left: x,
                            top,
                            right: if empty { x } else { x + width },
                            bottom: if empty { top } else { top + height },
                        },
                    });
                    x += width;
                }
            }
        }
    }
    TextLayer::new(PageText {
        squares: Vec::new(),
        fonts: FONTS.map(String::from).into(),
        chars,
    })
}

#[test]
fn raised_numbers_cite_if_all_of_them_fit() {
    let paper = |lines: &[&str]| {
        let mut all: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
        all.push("References".into());
        let entries = FOUR.iter().enumerate();
        all.extend(entries.map(|(at, entry)| format!("^{}| {entry}", at + 1)));
        let found = index(vec![raised_page(&all)]);
        assert_eq!(found.entries.len(), 4, "{:?}", found.entries);
        shown(&found)
    };
    let found = paper(&[
        "This was shown by Durrett^1| and others,^2,3| and never again.",
        "Another proof^2–4| is known, and more of them are not.",
    ]);
    assert_eq!(found, ["[1]", "[2]", "[3]", "[2]", "[4]"]);
    // Numbers of footnotes, and one that is no entry.
    let found = paper(&[
        "This was shown by Durrett^1| and others,^7| and never again.",
        "Another proof^8| is known, and more of them are not.",
    ]);
    assert_eq!(found, [""; 0]);
}

/// "BGT (1987)" is by Bingham, Goldie and Teugels, or whoever has these letters.
#[test]
fn authors_may_be_named_by_their_letters() {
    let entries = [
        "C. Durrett and E. Moos, Kites, Imaginary Press, 1990.",
        "Nobody, A., Else, B. and Vann, C., Birds, J. Wind 12 (1995).",
        "B. Else, Kites in the rain, J. Wind 14 (1995), 20-31.",
    ];
    let mut lines = vec![
        FILLER,
        "This was shown in DM (1990) and in NEV(1995), Theorem 7, but",
        "not in DN (1990), and not in EB (1995) at all.",
        FILLER,
        "",
        "*References|",
        "",
    ];
    lines.extend(entries);
    let found = index(vec![text(&lines)]);
    let entries: Vec<_> = found
        .mentions
        .iter()
        .filter(|m| m.confidence >= super::SHOWN)
        .filter_map(|m| match m.aim {
            Some(Aim::Entry(entry)) => Some(entry),
            _ => None,
        })
        .collect();
    assert_eq!(entries, [0, 1]);
}

/// If a label was misread, others may have been too: "\[4\]" may be the end of entry 3.
#[test]
fn citations_are_doubtful_if_the_entries_have_gaps() {
    let all = labelled("[", "] ");
    let lines = ["This was shown in [1], and then in [2] and [4] by others."];
    let cited = |entries: &[usize]| {
        let entries: Vec<&str> = entries.iter().map(|at| all[*at].as_str()).collect();
        cited_in(&lines, "*References|", &entries)
    };
    assert_eq!(cited(&[0, 1, 2, 3]), ["[1]", "[2]", "[4]"]);
    assert_eq!(cited(&[0, 1, 3]), [""; 0], "[3] is missing");
    assert_eq!(cited(&[1, 2, 3]), [""; 0], "[1] is missing");
    assert_eq!(cited(&[0, 2, 1, 3]), [""; 0], "out of order");
}

#[test]
fn citations_are_doubtful_if_many_have_no_entry() {
    let entries = labelled("[", "] ");
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let cited = |line: &str| cited_in(&[line], "*References|", &entries);
    assert_eq!(
        cited("As in [1] and [7], and in [2], [8] and [9] by others."),
        [""; 0]
    );
    // One may be a slip of the author, and an interval is no citation.
    let some = "As in [1] and [7], and in [2], [3] and [4] and again [1], [2].";
    assert_eq!(cited(some).len(), 6);
    let some = "As in [1] and [0, 7], and in [2], for all of [0, 9] and [0, 8].";
    assert_eq!(cited(some).len(), 2);
    let named = [
        "[Dur] C. Durrett, Kites, Imaginary Press, 1990.",
        "[Nob] A. Nobody, Birds and other kites, J. Wind 12 (1995), 1-9.",
    ];
    let cited = |line: &str| cited_in(&[line], "*References|", &named);
    assert_eq!(
        cited("As in [Dur] and in [Nob], and not by anyone [see it]."),
        ["[Dur]", "[Nob]"]
    );
    assert_eq!(
        cited("As in [Dur] and [Els], and in [Som] and [Nob] or [Van]."),
        [""; 0]
    );
}

#[test]
fn results_and_formulas_are_doubtful_if_many_are_not_there() {
    let index = paper_with_formula(&[
        "By Theorem 3.1 and Lemma 3.2 and Lemma 3.3 we have what we",
        "need, by Theorem 3.4 and Theorem 4.1 and Theorem 4.2 at last.",
    ]);
    assert_eq!(shown(&index), [""; 0]);
    let index = paper_with_formula(&[
        "By Theorem 3.1 and Lemma 3.2 and Theorem 4.1 we have what we",
        "need, by Theorem 3.1 and Theorem 4.1 and Theorem 3.1 at last.",
    ]);
    assert_eq!(shown(&index).len(), 5);
    let index = paper_with_formula(&["Clear by (4.1), by (4.2) and by (4.3), and then by (4.4)."]);
    assert_eq!(shown(&index), [""; 0]);
}

/// The same lines at the top and at the bottom of every page say nothing about the paper.
#[test]
fn running_titles_are_no_part_of_the_text() {
    let page = |number: usize, line: &str| {
        let head = format!("on kites, as in Theorem 5, by A. Nobody {number}");
        let foot = format!("this is a draft of Lemma 6, page {number}");
        self::page(&[
            (&head, 50.0, 46.0),
            (FILLER, 50.0, 60.0),
            (line, 50.0, 72.0),
            (FILLER, 50.0, 84.0),
            (&foot, 50.0, 98.0),
        ])
    };
    let theorem = "*Theorem 5.| _All of the kites that fly are red ones, or not.|";
    let lemma = "*Lemma 6.| _All of the kites that fly are blue ones, or no.|";
    let found = index(vec![
        page(1, theorem),
        page(2, lemma),
        page(3, "We have a word here."),
        page(4, "By Theorem 5 it is."),
    ]);
    let pages: Vec<usize> = found.mentions.iter().map(|m| m.places[0].page).collect();
    assert_eq!(
        (shown(&found), pages),
        (vec!["Theorem 5".into()], vec![3]),
        "{found:#?}"
    );
    // On two pages it may be chance.
    let found = index(vec![page(1, theorem), page(2, lemma)]);
    assert_eq!(shown(&found).len(), 4);
}

/// What is only near the running title stays.
#[test]
fn the_first_line_of_the_text_is_no_running_title() {
    let page = |line: &str| {
        self::page(&[
            ("A. NOBODY ON KITES", 50.0, 20.0),
            (line, 50.0, 44.0),
            (FILLER, 50.0, 56.0),
            (FILLER, 50.0, 68.0),
        ])
    };
    let found = index(vec![
        page("*Theorem 5.| _All of the kites that fly are red ones.|"),
        page("By Theorem 5 it is so, and by nothing else that we know"),
        page("We have a word here, and it is not at all like the others"),
    ]);
    assert_eq!(shown(&found), ["Theorem 5"]);
}

#[test]
fn pages_are_asked_for_one_after_the_other() {
    let mut builder = Builder::new();
    for page in 0..6 {
        assert_eq!(builder.next_page(), page);
        builder.add(text(&[FILLER]), PAGE);
    }
    assert_eq!(builder.next_page(), 6);
}

/// Small letters everywhere on the first page, as in an abstract, are not the usual ones.
#[test]
fn a_paper_knows_whether_it_has_text() {
    assert!(index(vec![text(&[FILLER])]).has_text);
    assert!(!index(vec![text(&[])]).has_text);
    assert!(
        !index(vec![text(&["1 2 3"])]).has_text,
        "only the numbers of pages"
    );
}

/// Where entries have no labels, the place of a line says whether another one begins.
#[test]
fn entries_without_labels_are_told_apart_by_how_they_are_set() {
    let entries = |lines: &[(&str, f32, f32)]| {
        let mut all = vec![(FILLER, 50.0, 60.0), ("*References|", 50.0, 84.0)];
        all.extend(lines);
        let found = index(vec![page(&all)]);
        let first = found.entries.iter().map(|entry| {
            let name = entry.text.split(',').next().unwrap_or_default();
            name.to_owned()
        });
        first.collect::<Vec<_>>()
    };
    let one = "Durrett, C. (1990). Kites that fly in the wind, or do not at";
    let two = "Nobody, A. and Else, B. (1995). More about the kites that we";
    let rest = "all. Imaginary Press, and others.";
    let words = "all in the rain that they like the most. Imaginary Press, MA.";
    let more = "Hill, Else, and the others knew it. Imaginary Press, Boston.";
    // The lines after the first one begin further right.
    assert_eq!(
        entries(&[
            (one, 50.0, 108.0),
            (rest, 65.0, 120.0),
            (two, 50.0, 132.0),
            (more, 65.0, 144.0),
        ]),
        ["Durrett", "Nobody"]
    );
    // There is more space between two entries.
    assert_eq!(
        entries(&[
            (one, 50.0, 108.0),
            (rest, 50.0, 120.0),
            (two, 50.0, 140.0),
            (more, 50.0, 152.0),
        ]),
        ["Durrett", "Nobody"]
    );
    // Only the end of a line that is not full tells it.
    assert_eq!(
        entries(&[
            (one, 50.0, 108.0),
            (rest, 50.0, 120.0),
            (two, 50.0, 132.0),
            (more, 50.0, 144.0),
        ]),
        ["Durrett", "Nobody"]
    );
    // The first lines begin further right.
    assert_eq!(
        entries(&[
            (one, 62.0, 108.0),
            (words, 50.0, 120.0),
            (words, 50.0, 132.0),
            (two, 62.0, 144.0),
            (words, 50.0, 156.0),
            (words, 50.0, 168.0),
        ]),
        ["Durrett", "Nobody"]
    );
}

/// "12. Math. Ann." at the beginning of a line is no entry.
#[test]
fn a_number_in_an_entry_is_no_label() {
    let labels = |entries: &[&str]| {
        let mut lines = vec![FILLER, "", "*References|", ""];
        lines.extend(entries);
        let found = index(vec![text(&lines)]);
        let labels = found.entries.iter().map(|entry| entry.label.clone());
        labels.collect::<Vec<_>>()
    };
    assert_eq!(
        labels(&[
            "1. C. Durrett, Kites and what we know about them, volume",
            "3. A. Nobody and others, Imaginary Press, 1990.",
            "2. B. Else, Kites in the rain, J. Wind 14 (1997), volume",
            "12. A. Nobody and others, Imaginary Press, 1990.",
            "3. D. Someone, Blue kites, J. Wind 16 (1999), 3-5.",
        ]),
        ["1", "3"],
        "\"3.\" looks like one whose neighbour is missing"
    );
    assert_eq!(
        labels(&[
            "1. C. Durrett, Kites and what we know about them, volume",
            "12. A. Nobody and others, Imaginary Press, 1990.",
            "2. B. Else, Kites in the rain, J. Wind 14 (1997), 1-2.",
        ]),
        ["1", "2"]
    );
    assert_eq!(
        labels(&[
            "(1) C. Durrett, Kites and what we know about them, no.",
            "(3) was the last of them, Imaginary Press, 1990.",
            "(2) B. Else, Kites in the rain, J. Wind 14 (1997), 1-2.",
        ]),
        ["1", "2"]
    );
}

/// What comes after the bibliography is no entry.
#[test]
fn a_bibliography_ends_where_something_else_begins() {
    let last = |title: &str| {
        let found = index(vec![text(&[
            FILLER,
            "",
            "*References|",
            "",
            "Durrett, C. (1990). Kites that fly in the wind. Press.",
            "",
            "Nobody, A. (1995). More about the kites. Press.",
            "",
            title,
            "",
            "Else, B. (1996) knew more about it than all of the others.",
        ])]);
        found.entries.len()
    };
    assert_eq!(last("*Appendix|"), 2);
    assert_eq!(last("*Acknowledgements|"), 2);
    assert_eq!(last("*4 More about kites|"), 2);
}

/// In small print a last line of a few digits is a line, and no sign of a formula.
#[test]
fn the_last_digits_of_an_entry_in_small_print_belong_to_it() {
    let mut chars = Vec::new();
    let mut line = |text: &str, left: f32, top: f32, size: f32| {
        let mut x = left;
        for value in text.chars().chain(['\n']) {
            let empty = value.is_whitespace();
            chars.push(Char {
                value,
                font: 0,
                size,
                bounds: Rect {
                    left: x,
                    top,
                    right: if empty { x } else { x + size / 2.0 },
                    bottom: if empty { top } else { top + size },
                },
            });
            x += size / 2.0;
        }
    };
    for row in 0..12 {
        line(FILLER, 50.0, 60.0 + 14.0 * row as f32, 12.0);
    }
    line("References", 150.0, 240.0, 12.0);
    let entry =
        "[1] C. Durrett, Kites and what we know about them, Imaginary Press 12 (1990), 507-";
    line(entry, 50.0, 262.0, 8.0);
    line("514.", 66.0, 272.5, 8.0);
    line(
        "[2] A. Nobody, Birds and other kites, J. Wind 12 (1995), 1-9.",
        50.0,
        282.0,
        8.0,
    );
    line(
        "[3] B. Else, Kites in the rain, J. Wind 14 (1997), 20-31.",
        50.0,
        292.0,
        8.0,
    );
    let layer = TextLayer::new(PageText {
        squares: Vec::new(),
        fonts: FONTS.map(String::from).into(),
        chars,
    });
    let found = index(vec![layer]);
    let texts: Vec<&str> = found.entries.iter().map(|e| e.text.as_str()).collect();
    assert!(texts[0].ends_with("514."), "{texts:#?}");
    assert!(texts[1].starts_with("A. Nobody"), "{texts:#?}");
}

/// A long text after the last entry is no part of it.
#[test]
fn an_entry_does_not_go_on_forever() {
    let mut lines = vec![
        "*References|",
        "",
        "[1] C. Durrett, Kites, Imaginary Press, 1990.",
    ];
    lines.extend([FILLER; 30]);
    lines.push("[2] A. Nobody, Birds and other kites, J. Wind 12 (1995).");
    let found = index(vec![text(&lines)]);
    assert_eq!(found.entries.len(), 1);
    assert!(found.entries[0].text.len() < 26 * 61, "{:?}", found.entries);
    let mut lines = vec![
        "*References|",
        "",
        "[1] C. Durrett, Kites, Imaginary Press, 1990.",
    ];
    lines.extend([FILLER; 20]);
    lines.push("[2] A. Nobody, Birds and other kites, J. Wind 12 (1995).");
    assert_eq!(index(vec![text(&lines)]).entries.len(), 2);
}

/// The usual space between lines is not the same everywhere on a page.
#[test]
fn a_little_more_space_does_not_begin_an_entry() {
    let one = "Durrett, C. (1990). Kites that fly in the wind, or do not at";
    let more = "Hill, Else, and the others knew it. Imaginary Press, Boston.";
    let two = "Nobody, A. and Else, B. (1995). More about the kites that we";
    let count = |space: f32| {
        let found = index(vec![page(&[
            (FILLER, 50.0, 60.0),
            ("*References|", 50.0, 84.0),
            (one, 50.0, 108.0),
            (more, 50.0, 120.0),
            (two, 50.0, 132.0 + space),
            (more, 50.0, 144.0 + space),
        ])]);
        found.entries.len()
    };
    assert_eq!(count(1.5), 1);
    assert_eq!(count(3.0), 2);
}

/// Results that begin three pages, one after the other, are no line that is on every page.
#[test]
fn results_at_the_top_of_pages_are_no_running_head() {
    let full = "We have a word here, and now more of them for a full line.";
    let labels = [
        "*Proposition 4.2.|",
        "*Proposition 4.3.|",
        "*Proposition 4.4.|",
    ];
    let pages =
        labels.map(|label| text(&[label, "_All of the kites fly, or not.|", "", full, full]));
    let found = index(pages.into());
    let labels: Vec<&str> = found.things.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["4.2", "4.3", "4.4"]);
}

/// A table at the top of a page, in larger letters than the entries around it.
#[test]
fn a_table_of_numbers_does_not_end_the_bibliography() {
    let small = |lines: &[&str], large: &[f32]| {
        let mut layer = text(lines).page().clone();
        for c in layer
            .chars
            .iter_mut()
            .filter(|c| !large.contains(&c.bounds.top))
        {
            c.size = 8.0;
        }
        TextLayer::new(layer)
    };
    let entry =
        |n: usize| format!("[{n}] A. Nobody, On all the kites that fly, J. Kites {n} (1999).");
    let entries: Vec<String> = (1..=9).map(entry).collect();
    let entries: Vec<&str> = entries.iter().map(String::as_str).collect();
    let mut first = vec!["*References|", ""];
    first.extend(&entries[..4]);
    for between in [
        [
            "Table 3. All kites",
            "",
            "1 2 ) 3 4 ( 5",
            "",
            "2 4 ) 1 1 ( 7",
            "",
        ],
        ["", "", "1 2 ) 3 4 ( 5", "", "2 4 ) 1 1 ( 7", ""],
    ] {
        let mut second = between.to_vec();
        second.extend(&entries[4..]);
        let pages = vec![small(&first, &[60.0]), small(&second, &[60.0, 84.0, 108.0])];
        assert_eq!(index(pages).entries.len(), 9, "{between:?}");
    }
    // A title still does.
    let mut second = vec!["*7 More kites|", "", "We have a word here, and more.", ""];
    second.extend(["[5] is a kite that flies, and so are all others that we have."]);
    let pages = vec![small(&first, &[60.0]), small(&second, &[60.0, 84.0, 108.0])];
    assert_eq!(index(pages).entries.len(), 4);
}

/// "ON THE KITE ALGORITHM 7" at the top of page 7 reads like the heading of an algorithm.
fn paper_with_head(head: impl Fn(usize) -> String) -> Index {
    let entries: Vec<String> = (1..=24)
        .map(|n| (n, char::from(b'a' + n as u8)))
        .map(|(n, kind)| format!("[{n}] A. Nobody, Kites of kind {kind}, Imaginary Press, 1990."))
        .collect();
    let mut pages = Vec::new();
    for number in 0..8 {
        let head = head(number + 1);
        let mut lines = vec![(head.as_str(), 50.0, 40.0)];
        if number < 5 {
            let row = |n: usize| (FILLER, 50.0, 70.0 + 12.0 * n as f32);
            lines.extend((0..12).map(row));
            lines.push(("This was shown in [3], and in [23] as well.", 50.0, 214.0));
            lines.push((FILLER, 50.0, 226.0));
        } else {
            let mut top = 70.0;
            if number == 5 {
                lines.push(("*References|", 50.0, top));
                top += 24.0;
            }
            for entry in &entries[8 * (number - 5)..][..8] {
                lines.push((entry, 50.0, top));
                top += 12.0;
            }
        }
        pages.push(page(&lines));
    }
    index(pages)
}

#[test]
fn a_running_head_that_reads_like_a_result_does_not_end_the_bibliography() {
    let index = paper_with_head(|page| format!("*ON THE KITE ALGORITHM {page}|"));
    assert_eq!(index.entries.len(), 24);
    let titles: Vec<&str> = index.things.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["References"]);
    assert_eq!(shown(&index).len(), 10);
}

/// Numbers that do not grow with the pages are those of results.
#[test]
fn results_that_stand_apart_at_the_top_of_pages_are_no_running_head() {
    let index = paper_with_head(|page| format!("*Algorithm {}.|", 2 * page));
    let algorithms = index
        .things
        .iter()
        .filter(|t| t.kind == ThingKind::Algorithm);
    assert_eq!(algorithms.count(), 8, "{:?}", index.things);
    // Below them is the text, as below any other line.
    let close = |label: &str| text(&[label, FILLER, FILLER, FILLER]);
    let index = self::index(
        ["*Algorithm 1.|", "*Algorithm 2.|", "*Algorithm 3.|"]
            .map(close)
            .into(),
    );
    assert_eq!(index.things.len(), 3);
}

/// The same lines in letters of another size.
pub fn sized(lines: &[(&str, f32, f32, f32)]) -> TextLayer {
    let plain: Vec<_> = lines
        .iter()
        .map(|(text, x, y, _)| (*text, *x, *y))
        .collect();
    let mut read = page(&plain).page().clone();
    for c in &mut read.chars {
        let line = lines.iter().find(|line| line.2 == c.bounds.top);
        if let Some((_, left, top, size)) = line {
            let by = size / 10.0;
            c.size = *size;
            c.bounds.left = left + (c.bounds.left - left) * by;
            c.bounds.right = left + (c.bounds.right - left) * by;
            c.bounds.bottom = top + (c.bounds.bottom - top) * by;
        }
    }
    TextLayer::new(read)
}

/// An abstract, notes and captions may have more letters than the text of the first pages.
#[test]
fn small_print_on_the_first_pages_does_not_make_titles_of_the_text() {
    let front = || {
        let small = (0..22).map(|n| (FILLER, 50.0, 60.0 + 10.0 * n as f32, 8.0));
        let text = (0..8).map(|n| (FILLER, 50.0, 300.0 + 13.0 * n as f32, 10.0));
        sized(&small.chain(text).collect::<Vec<_>>())
    };
    let rest = || {
        let text = (0..30).map(|n| (FILLER, 50.0, 60.0 + 13.0 * n as f32, 10.0));
        sized(&text.collect::<Vec<_>>())
    };
    let pages = vec![front(), front(), front(), rest(), rest(), rest(), rest()];
    let index = index(pages);
    assert!(index.things.is_empty(), "{:?}", index.things);
}

/// The first pages wait until it is known how large the text is, but not for ever.
#[test]
fn so_many_pages_are_read_ahead_as_the_size_of_the_text_needs() {
    let lines = |small: usize, large: usize| {
        let small = (0..small).map(|n| (FILLER, 50.0, 60.0 + 10.0 * n as f32, 8.0));
        let text = (0..large).map(|n| (FILLER, 50.0, 300.0 + 13.0 * n as f32, 10.0));
        sized(&small.chain(text).collect::<Vec<_>>())
    };
    let waits = |small: usize, large: usize| {
        let mut builder = Builder::new();
        let mut pages = 0;
        while builder.pages == 0 {
            builder.add(lines(small, large), PAGE);
            pages += 1;
        }
        // From then on each page is read at once.
        builder.add(lines(small, large), PAGE);
        assert!(builder.ahead.is_empty() && builder.pages == pages + 1);
        pages
    };
    assert_eq!(waits(0, 20), super::AHEAD);
    // Notes that are smaller than the text do not matter, however many there are.
    assert_eq!(waits(9, 10), super::AHEAD);
    // Small print has more letters, but the text has a quarter as many.
    assert_eq!(waits(20, 5), super::MOST_AHEAD);
    assert_eq!(waits(20, 4), super::AHEAD);
}

/// If two sizes have as many letters, it is the smaller one, whichever was first.
#[test]
fn the_usual_size_does_not_depend_on_chance() {
    let mut builder = Builder::new();
    for (size, count) in [(24, 100), (20, 100), (16, 99), (22, 100)] {
        builder.sizes.insert(size, count);
    }
    assert_eq!(builder.usual_size(), Some(20));
    // A size that is only half a point larger is the same one, as it is rounded.
    let knows = |sizes: &[(u32, usize)]| {
        let mut builder = Builder::new();
        builder.sizes.extend(sizes.iter().copied());
        builder.knows_size()
    };
    assert!(knows(&[(20, 100), (21, 90)]));
    assert!(!knows(&[(20, 100), (22, 90)]));
    assert!(knows(&[(20, 100), (18, 90)]) && knows(&[]));
}

/// "(KFM)" beside a formula is its number.
#[test]
fn a_formula_may_have_a_name_for_a_number() {
    let with = |left: &str, right: &str, line: &str| {
        index(vec![page(&[
            (FILLER, 50.0, 60.0),
            (left, 50.0, 84.0),
            ("$x = y + z - w + u|", 150.0, 84.0),
            (right, 325.0, 84.0),
            (FILLER, 50.0, 108.0),
            (line, 50.0, 120.0),
            (FILLER, 50.0, 132.0),
        ])])
    };
    let line = "It follows from (KFM) and the kite flow (KFM+) that it is.";
    assert_eq!(shown(&with("(KFM)", "", line)), ["(KFM)"]);
    assert_eq!(shown(&with("", "(KFM)", line)), ["(KFM)"]);
    assert_eq!(shown(&with("", "(KFM+)", line)), ["(KFM+)"]);
    // Also where it begins a sentence, as it is never a part of a list.
    let line = "We have a word here. (KFM) flies well, as we have seen it.";
    assert_eq!(shown(&with("(KFM)", "", line)), ["(KFM)"]);
    // The paper before it is where that is from. It is still the formula of this one.
    let line = "We use the kite flow of [3] (KFM) in this section, as before.";
    assert_eq!(shown(&with("(KFM)", "", line)), ["(KFM)"]);
    // "(II)" is one of several cases.
    let line = "It follows from (II) and from what we have seen that it is.";
    assert_eq!(shown(&with("(II)", "", line)), [""; 0]);
    // Words in brackets are no names, and neither is a short form in a sentence.
    assert_eq!(
        shown(&with("", "(Zorn)", "We use (Zorn) here, as well.")),
        [""; 0]
    );
    let index = index(vec![text(&[
        FILLER,
        "(KFM) This is a sentence that begins with a short form.",
        "The kite flow model (KFM) is what we look at in this one.",
    ])]);
    assert!(index.things.is_empty(), "{:?}", index.things);
}

/// The addresses of the authors are no part of the last entry, and neither is a running head between
/// two parts of an entry.
#[test]
fn an_entry_ends_before_what_comes_after_the_bibliography() {
    let full = "We have a word here, and now more of them for a full line.";
    let first = page(&[
        (full, 50.0, 60.0),
        ("*References|", 50.0, 500.0),
        (
            "[1] C. Durrett, Kites and their strings, a first volume and",
            50.0,
            520.0,
        ),
        ("an index, 1990.", 70.0, 532.0),
        (
            "[2] A. Nobody, More kites, with many pictures of all of",
            50.0,
            544.0,
        ),
    ]);
    let second = page(&[
        ("*KITES| of a town, and what is known", 50.0, 60.0),
        ("them, 1995.", 70.0, 90.0),
        (
            "[3] B. Nobody, The last kite, Imaginary Press, and an",
            50.0,
            102.0,
        ),
        ("index, 1996.", 70.0, 114.0),
        (
            "Department of Kites, University of the Town, 1 Long Street",
            60.0,
            137.0,
        ),
        ("nobody@example.org", 50.0, 149.0),
    ]);
    let found = index(vec![first, second]);
    let texts: Vec<&str> = found.entries.iter().map(|own| own.text.as_str()).collect();
    let expected = [
        "C. Durrett, Kites and their strings, a first volume and an index, 1990.",
        "A. Nobody, More kites, with many pictures of all of them, 1995.",
        "B. Nobody, The last kite, Imaginary Press, and an index, 1996.",
    ];
    assert_eq!(texts, expected);
    assert_eq!(found.entries[2].end.area.top, 114.0);
    // The line above the first one is the title, and above the second one the end of the first.
    let free: Vec<f32> = found.entries.iter().map(|own| own.free).collect();
    assert_eq!(free, [15.0, 7.0, 7.0]);
}

/// A high sign in the first line of an entry reaches into the line above. A link to it must not show
/// that one.
#[test]
fn a_high_sign_does_not_move_the_start_of_an_entry_into_the_line_above() {
    let mut own = page(&[
        ("*References|", 50.0, 60.0),
        ("[1] C. Durrett, Kites and their strings, 1990.", 50.0, 80.0),
        (
            "[2] A. Nobody, Gaps in kites, Imaginary Press, 1995.",
            50.0,
            92.0,
        ),
    ])
    .page()
    .clone();
    let sign = own.chars.iter_mut().rev().find(|c| c.value == 'G').unwrap();
    sign.bounds.top = 82.0;
    let found = index(vec![TextLayer::new(own)]);
    let entry = &found.entries[1];
    // The middle of the first entry is at 85.
    assert!(entry.start.point().y > 85.0, "{entry:?}");
    assert!(entry.free >= 2.0, "{entry:?}");
}
