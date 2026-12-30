use frakreader_model::{Index, Rect, ThingKind};

use super::super::tests::{index, page, text};
use super::{What, ends_a_proof, heading, is_box, words};
use crate::index::names::plain;
use crate::passage::rows::{Layout, Style};
use crate::text::TextLayer;

const FULL: &str = "We have a word here, and now more of them for a full line.";

/// The line on a page made by `text`, from 0.
fn line(top: f32) -> i32 {
    ((top - 60.0) / 12.0).round() as i32
}

/// What each proof proves, and its first and last line: "Theorem 5: 3-7". On later pages the
/// line has the number of the page in front, "2/7". Nothing is said of one that is not sure.
fn proofs_of(index: &Index) -> Vec<String> {
    let at = |page: usize, top: f32| match page {
        0 => line(top).to_string(),
        page => format!("{}/{}", page + 1, line(top)),
    };
    let proofs = index.proofs.iter();
    proofs
        .map(|proof| {
            let of = proof.of.iter().map(|thing| {
                let thing = &index.things[*thing];
                format!("{} {}", thing.name, thing.label).trim().to_owned()
            });
            let of: Vec<String> = of.collect();
            let of = match (of.is_empty(), proof.confidence) {
                (true, _) => "nothing".to_owned(),
                (_, 0..70) => format!("{}?", of.join(", ")),
                (_, 70..90) => format!("perhaps {}", of.join(", ")),
                _ => of.join(", "),
            };
            let (start, end) = (&proof.start, &proof.end);
            let from = at(start.page, start.area.top);
            format!("{of}: {from}-{}", at(end.page, end.area.top))
        })
        .collect()
}

fn proofs(lines: &[&str]) -> Vec<String> {
    proofs_of(&index(vec![text(lines)]))
}

/// A Theorem 5 and a Lemma 6 in lines 2 and 4, and then these lines, from line 6 on.
fn after_two(lines: &[&str]) -> Vec<&'static str> {
    let mut all: Vec<&'static str> = vec![
        FULL,
        "",
        "*Theorem 5.| _All of the kites that fly are red ones, or not.|",
        "",
        "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
        "",
    ];
    all.extend(
        lines
            .iter()
            .map(|line| &*Box::leak(line.to_string().into_boxed_str())),
    );
    all
}

#[test]
fn a_proof_goes_from_its_heading_to_the_square() {
    let lines = after_two(&["_Proof.| It is clear.", FULL, "That is it. □", FULL, FULL]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-8"]);
    // All of it in one line.
    let lines = after_two(&["_Proof.| It is clear. □", FULL]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6"]);
}

#[test]
fn headings_come_in_many_forms() {
    for (heading, of) in [
        ("_Proof.| It is clear.", "Lemma 6"),
        ("_Proof.|It is clear.", "Lemma 6"),
        ("*Proof:| It is clear.", "Lemma 6"),
        ("*Proof| It is clear.", "Lemma 6"),
        ("PROOF. It is clear.", "Lemma 6"),
        ("Proof. It is clear.", "Lemma 6"),
        ("Proof: It is clear.", "Lemma 6"),
        ("_Proof of Theorem 5.| It is clear.", "Theorem 5"),
        ("*Proof of Theorem 5| It is clear.", "Theorem 5"),
        ("Proof of Theorem 5. It is clear.", "Theorem 5"),
        ("PROOF OF THEOREM 5. It is clear.", "Theorem 5"),
        ("_Proof of Thm. 5.| It is clear.", "Theorem 5"),
        ("_Proof (of Theorem 5).| It is clear.", "Theorem 5"),
        ("_Proof: of Theorem 5.| It is clear.", "Theorem 5"),
        ("_Proof (Theorem 5).| It is clear.", "Theorem 5"),
        ("*Proof.| (of Theorem 5) It is clear.", "Theorem 5"),
        (
            "_Proof of Theorem 5 and Lemma 6.| It is clear.",
            "Theorem 5, Lemma 6",
        ),
        ("_Proof of Theorem 5(ii).| It is clear.", "Theorem 5"),
        ("_Sketch of proof.| It is clear.", "Lemma 6"),
        (
            "_Sketch of the proof of Theorem 5.| It is clear.",
            "Theorem 5",
        ),
        ("_Proof (sketch).| It is clear.", "Lemma 6"),
        ("_Proof of the lemma.| It is clear.", "Lemma 6"),
        (
            "_Proof of Theorem 5 from Lemma 6.| It is clear.",
            "Theorem 5",
        ),
        ("_Proof of (ii) in Theorem 5.| It is clear.", "Theorem 5"),
        (
            "_Proof of part (ii) in Theorem 5.| It is clear.",
            "Theorem 5",
        ),
        ("_Preuve.| It is clear.", "Lemma 6"),
        ("_Beweis.| It is clear.", "Lemma 6"),
    ] {
        let lines = after_two(&[heading, "That is it. □"]);
        assert_eq!(proofs(&lines), [format!("{of}: 6-7")], "{heading}");
    }
}

#[test]
fn a_sentence_about_a_proof_is_none() {
    for sentence in [
        "Theorem 5 is proved in [3].",
        "Proof of this is easy and is left to the reader who is",
        "The proof of Theorem 5 is easy.",
        "The proof of Theorem 5 shows more.",
        "A proof of Theorem 5 is in [3].",
        "Proof of Theorem 5 is given in the next section of this",
        "_Proofs are left to the reader, who is a friend.|",
        "proof. It is clear that this is the end of a sentence.",
        "Proofs that use kites are often long.",
    ] {
        let lines = after_two(&[sentence, FULL]);
        assert_eq!(proofs(&lines), [""; 0], "{sentence}");
    }
    // This one is a proof, however short it is.
    let lines = after_two(&["_Proof.| See [12, Theorem 5]. □", FULL]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6"]);
}

#[test]
fn what_stands_between_a_result_and_its_proof_makes_it_less_sure() {
    let lines = after_two(&["", FULL, "", "_Proof.| It is clear. □"]);
    assert_eq!(proofs(&lines), ["perhaps Lemma 6: 9-9"]);
    let mut far = vec![FULL; 34];
    far.push("_Proof.| It is clear. □");
    assert_eq!(proofs(&after_two(&far)), ["Lemma 6?: 40-40"]);
    // A remark about the result.
    let lines = after_two(&[
        "*Remark 7.| It is not true of birds.",
        "",
        "_Proof.| Clear. □",
    ]);
    assert_eq!(proofs(&lines), ["perhaps Lemma 6: 8-8"]);
    // Another section.
    let lines = after_two(&["*2 Birds|", "", "_Proof.| It is clear. □"]);
    assert_eq!(proofs(&lines), ["nothing: 8-8"]);
    // Nothing is stated before it.
    assert_eq!(proofs(&[FULL, "_Proof.| It is clear. □"]), ["nothing: 1-1"]);
}

#[test]
fn a_heading_that_is_not_understood_has_no_owner() {
    for heading in [
        "_Proof of the fixed point property.|",
        "_Proof of Theorem 8.|",
        "_Proof of [12, Theorem 5].|",
        "_Proof of the main theorem and more.|",
    ] {
        let line = format!("{heading} It is clear. □");
        let lines = after_two(&[&line]);
        assert_eq!(proofs(&lines), ["nothing: 6-6"], "{heading}");
    }
}

#[test]
fn one_result_can_have_several_proofs() {
    let first = "_First proof.| It is clear. □";
    let lines = after_two(&[first, "", "_Second proof.| It is clear. □"]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6", "perhaps Lemma 6: 8-8"]);
    // But one that does not say so is of something that was not found.
    let lines = after_two(&["_Proof.| It is clear. □", "", "_Proof.| It is clear. □"]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6", "nothing: 8-8"]);
    let lines = after_two(&["_Proof of (i).| Clear. □", "", "_Proof of (ii).| Clear. □"]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6", "perhaps Lemma 6: 8-8"]);
}

#[test]
fn the_result_it_names_may_be_far_away() {
    // "of the theorem", although a lemma with its own proof is between them.
    let lines = after_two(&[
        "_Proof.| Clear. □",
        "",
        FULL,
        "",
        "_Proof of the theorem.| So. □",
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-6", "perhaps Theorem 5: 10-10"]);
    let lines = after_two(&[
        "_Proof.| Clear. □",
        "",
        "_Proof of the main theorem.| So. □",
    ]);
    assert_eq!(proofs(&lines)[1], "perhaps Theorem 5: 8-8");
    // It was proved before.
    let twice = [
        "_Proof of the theorem.| So. □",
        "",
        "_Proof of the theorem.| So. □",
    ];
    let mut lines = after_two(&twice);
    lines.drain(4..6);
    assert_eq!(proofs(&lines), ["Theorem 5: 4-4", "nothing: 6-6"]);
}

#[test]
fn a_square_can_stand_in_different_places() {
    // Alone in the last line, and at the end of a formula.
    let alone = page(&[
        (
            "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
            50.0,
            60.0,
        ),
        (
            "_Proof.| It is clear, and there is more to say about it here.",
            50.0,
            84.0,
        ),
        (FULL, 50.0, 96.0),
        ("□", 345.0, 108.0),
        (FULL, 50.0, 132.0),
    ]);
    assert_eq!(proofs_of(&index(vec![alone])), ["Lemma 6: 2-4"]);
    let formula = page(&[
        (
            "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
            50.0,
            60.0,
        ),
        (
            "_Proof.| It is clear, and there is more to say about it here.",
            50.0,
            84.0,
        ),
        ("$x = y + z|.", 160.0, 108.0),
        ("□", 345.0, 108.0),
        (FULL, 50.0, 132.0),
    ]);
    assert_eq!(proofs_of(&index(vec![formula])), ["Lemma 6: 2-4"]);
}

/// The one of `amsthm` is drawn and not written.
#[test]
fn a_square_that_is_drawn_counts() {
    let lines = after_two(&["_Proof.| It is clear.", FULL, "That is it.", FULL, FULL]);
    let layer = |tops: &[f32]| {
        let mut page = text(&lines).page().clone();
        page.squares = tops
            .iter()
            .map(|top| Rect {
                left: 340.0,
                top: *top,
                right: 347.0,
                bottom: top + 7.0,
            })
            .collect();
        TextLayer::new(page)
    };
    let top = 60.0 + 12.0 * 8.0;
    assert_eq!(
        proofs_of(&index(vec![layer(&[top + 2.0])])),
        ["Lemma 6: 6-8"]
    );
    assert_eq!(proofs_of(&index(vec![layer(&[])])), ["Lemma 6: 6-10"]);
    // In a line of its own below that one, or too far away from it.
    assert_eq!(
        proofs_of(&index(vec![layer(&[top + 88.0])])),
        ["Lemma 6: 6-10"]
    );
    assert!(is_box('\u{3}', "ABCDEF+MSAM10") && !is_box('\u{3}', "ABCDEF+CMR10"));
    assert!(is_box('✷', "LASY10") && !is_box('2', "LASY10"));
}

#[test]
fn a_square_in_the_middle_of_a_line_ends_nothing() {
    let lines = after_two(&[
        "_Proof.| We know that",
        "□ is an operator, and that □ x is y.",
        "So it is. □",
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-8"]);
}

#[test]
fn without_squares_a_proof_ends_before_what_comes_next() {
    let theorem = "*Theorem 7.| _All of the kites that fly are old, or not.|";
    let next = |line: &str| {
        let lines = after_two(&["_Proof.| It is clear.", FULL, FULL, line, "", FULL]);
        proofs(&lines).remove(0)
    };
    assert_eq!(next(theorem), "Lemma 6: 6-8");
    assert_eq!(next("*2 Birds|"), "Lemma 6: 6-8");
    assert_eq!(next("_Proof of Theorem 5.| It is clear."), "Lemma 6: 6-8");
    // With words, or with space.
    let lines = after_two(&[
        "_Proof.| It is clear.",
        "This completes the proof.",
        FULL,
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-7"]);
    let lines = after_two(&["_Proof.| It is clear.", FULL, FULL, "", FULL, FULL]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-8"]);
}

#[test]
fn a_forgotten_square_does_not_take_in_what_follows() {
    let lines = after_two(&[
        "_Proof.| It is clear, but there is no square.",
        FULL,
        "",
        "*Theorem 7.| _All of the kites that fly are old, or not.|",
        "",
        "_Proof.| It is clear. □",
        "",
        "*Theorem 8.| _All of the kites that fly are new, or not.|",
        "",
        "_Proof.| It is clear. □",
        FULL,
    ]);
    assert_eq!(
        proofs(&lines),
        ["Lemma 6: 6-7", "Theorem 7: 11-11", "Theorem 8: 15-15"]
    );
}

#[test]
fn a_claim_in_a_proof_has_its_own_proof() {
    let lines = after_two(&[
        "_Proof.| It is clear, but for a claim.",
        "",
        "*Claim 1.| _All of the kites that fly are old, or not.|",
        "",
        "_Proof of the claim.| It is clear. □",
        "",
        "And so all is proved now. □",
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-12", "Claim 1: 10-10"]);
    // One that is no result is a part of the proof around it.
    let lines = after_two(&[
        "_Proof.| We claim that they are all blue.",
        FULL,
        "This proves the claim. □",
        FULL,
        "And so all is proved now. □",
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-10"]);
}

#[test]
fn a_section_can_be_a_proof_with_lemmas_in_it() {
    let lines = after_two(&[
        "*2 Proof of Theorem 5|",
        "",
        FULL,
        "",
        "*Lemma 7.| _All of the kites that fly are old, or not.|",
        "",
        "_Proof.| It is clear. □",
        "",
        FULL,
        "",
        "*3 Birds|",
        "",
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Theorem 5: 6-14", "Lemma 7: 12-12"]);
    // If the proof has a heading of its own, the rest are preparations.
    let lines = after_two(&[
        "*2 Proof of Theorem 5|",
        "",
        FULL,
        "",
        "_Proof of Theorem 5.| It is clear. □",
        "",
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Theorem 5: 10-10"]);
}

#[test]
fn a_proof_goes_on_in_the_next_column_and_on_the_next_page() {
    let mut first: Vec<&str> = after_two(&["_Proof.| It is clear, but it takes some more words."]);
    first.extend([FULL; 3]);
    let second = [FULL, FULL, "And so all is proved now. □", FULL, FULL];
    let found = index(vec![text(&first), text(&second)]);
    assert_eq!(proofs_of(&found), ["Lemma 6: 6-2/2"]);

    // Two columns with short lines, and the end is at the top of the right one.
    let short = "We have words here, and more.";
    let mut lines = vec![("*Lemma 6.| _All kites are blue.|", 30.0, 60.0)];
    lines.push(("_Proof.| It is clear, but long", 30.0, 84.0));
    lines.extend((3..20).map(|row| (short, 30.0, 60.0 + 12.0 * row as f32)));
    lines.push(("Here is something else, too.", 220.0, 60.0));
    lines.push(("And so all is proved. □", 220.0, 72.0));
    lines.extend((2..20).map(|row| (short, 220.0, 60.0 + 12.0 * row as f32)));
    let found = index(vec![page(&lines)]);
    eprintln!(
        "{}",
        crate::passage::Layout::new(
            &page(&lines),
            frakreader_model::Size {
                width: 400.0,
                height: 600.0
            }
        )
        .describe()
    );
    assert_eq!(proofs_of(&found), ["Lemma 6: 2-1"]);
    assert_eq!(
        (found.proofs[0].start.column, found.proofs[0].end.column),
        (1, 2)
    );
}

#[test]
fn the_title_of_every_page_is_no_proof() {
    let head = "_Proof of Theorem 5.|";
    let filler: Vec<_> = (3..9)
        .map(|row| (FULL, 50.0, 60.0 + 12.0 * row as f32))
        .collect();
    let mut first = vec![(head, 150.0, 20.0)];
    first.push((
        "*Theorem 5.| _All of the kites that fly are red ones.|",
        50.0,
        60.0,
    ));
    first.extend(filler.clone());
    let mut other = vec![(head, 150.0, 20.0)];
    other.extend(filler);
    let pages = vec![page(&first), page(&other), page(&other), page(&other)];
    let found = index(pages);
    assert!(
        found
            .things
            .iter()
            .any(|thing| thing.kind == ThingKind::Result)
    );
    assert_eq!(proofs_of(&found), [""; 0]);
}

#[test]
fn words_that_end_a_proof_are_known() {
    for sentence in [
        "This completes the proof.",
        "which completes the proof of the lemma.",
        "This completes the proof of Theorem 5.",
        "to find (78). This proves lemma 6.",
        "This proves the theorem.",
        "Thus, Lemma 6 is proved.",
        "Thus the main theorem is proved.",
        "Hence the lemma is proven.",
        "This establishes the lemma.",
        "The proof of Lemma 6 is now complete.",
        "and the proof is finished.",
        "and the lemma follows.",
        "so that the result follows.",
        "is an isomorphism, as claimed.",
        "are all odd (as desired).",
        "and we are done.",
        "Q.E.D.",
    ] {
        assert!(ends_a_proof(&plain(sentence)), "{sentence}");
    }
    for sentence in [
        "Lemma 6 was proved in [3].",
        "which proves (40).",
        "This proves the claim.",
        "The lemma can be stated as follows.",
        "It has the required properties.",
        "We complete the proof of Theorem 5 in the next section.",
        "This proves the lemma for l = 1.",
        "This was proved by Nobody.",
        "Now it follows from Lemma 6.",
        "The proof of Lemma 6 is as follows.",
    ] {
        assert!(!ends_a_proof(&plain(sentence)), "{sentence}");
    }
    // Over the end of a line.
    let lines = after_two(&[
        "_Proof.| It is clear, but it takes some words, and completes",
        "the proof of Lemma 6.",
        FULL,
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-7"]);
}

#[test]
fn words_know_where_they_are() {
    let found = |text: &str| {
        let text: Vec<char> = text.chars().collect();
        let words = words(&text).into_iter();
        words
            .map(|(range, word)| (range.start, range.end, word))
            .collect::<Vec<_>>()
    };
    let word = |from, to, word: &str| (from, to, word.to_owned());
    assert_eq!(
        found("Proof of 1.1"),
        [word(0, 5, "Proof"), word(6, 8, "of"), word(9, 12, "1.1")]
    );
    // Where the space after the point is missing.
    assert_eq!(
        found("Proof.Let x"),
        [word(0, 6, "Proof."), word(6, 9, "Let"), word(10, 11, "x")]
    );
    assert_eq!(
        found("a Proof:A"),
        [word(0, 1, "a"), word(2, 8, "Proof:"), word(8, 9, "A")]
    );
    assert_eq!(found("Proof."), [word(0, 6, "Proof.")]);
    assert_eq!(found("Thm.Let"), [word(0, 7, "Thm.Let")]);
    assert!(found("  ").is_empty());
}

#[test]
fn squares_have_many_fonts() {
    for font in ["MSAM10", "ABCDEF+msam7", "txsya", "pxsya"] {
        assert!(is_box('\u{3}', font) && is_box('\u{4}', font), "{font}");
    }
    for (value, font) in [
        ('\u{3}', "CMSY10"),
        ('\u{5}', "MSAM10"),
        ('o', "MSAM10"),
        ('⋄', ""),
    ] {
        assert!(!is_box(value, font), "{value:?} {font}");
    }
}

/// In a tight line the spaces are narrow, but the document still has them.
#[test]
fn a_heading_in_a_tight_line_is_read() {
    let mut layer = page(&[
        (FULL, 50.0, 60.0),
        (
            "*Theorem 5.| _All of the kites that fly are red ones, or not.|",
            50.0,
            84.0,
        ),
        (
            "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
            50.0,
            108.0,
        ),
        (
            "_Proof of Theorem 5.| It is clear, and there is more to say. □",
            50.0,
            132.0,
        ),
    ])
    .page()
    .clone();
    // Closes up the last line, but for its square.
    let mut left = 50.0;
    for c in layer
        .chars
        .iter_mut()
        .filter(|c| c.bounds.top == 132.0 && c.value != '□')
    {
        let wide = if c.value == ' ' { 1.0 } else { 5.0 };
        (c.bounds.left, c.bounds.right) = (left, left + if c.value == ' ' { 0.0 } else { 5.0 });
        left += wide;
    }
    assert_eq!(
        proofs_of(&index(vec![TextLayer::new(layer)])),
        ["Theorem 5: 6-6"]
    );
}

/// Where most words are in italics they say nothing, so only the point makes a heading.
#[test]
fn italics_make_no_heading_among_italics() {
    let full = "_We have a word here, and now more of them for a full line.|";
    let theorem = "*Theorem 5.| _All of the kites that fly are red ones, or not.|";
    let page = |line| [full, "", theorem, "", line, full, full];
    assert_eq!(proofs(&page("_Proof. It is clear. □|")), ["Theorem 5: 4-4"]);
    assert_eq!(
        proofs(&page(
            "_Proof it is, and nobody needs more than one of them.|"
        )),
        [""; 0]
    );
}

#[test]
fn unusual_words_before_a_heading_need_another_font() {
    for (heading, is_one) in [
        ("_Combinatorial proof.| It is clear. □", true),
        ("Combinatorial proof. It is clear. □", false),
        ("Second proof. It is clear. □", true),
        ("_A rather long and strange proof.| It is clear. □", false),
        ("*Proof of Theorem 5 (sketch).| It is clear. □", true),
    ] {
        let found = proofs(&after_two(&[heading]));
        assert_eq!(!found.is_empty(), is_one, "{heading}: {found:?}");
    }
}

/// What `heading` reads in a row: the words that say what is proved, what that is, and what
/// else is known. "_" begins italics, "*" bold, "$" a formula, and "|" ends them.
fn read(row: &str, title: bool, italic: bool) -> Option<(String, What, &'static str)> {
    let (mut signs, mut style) = (Vec::new(), Style::Roman);
    for c in row.chars() {
        match c {
            '_' => style = Style::Italic,
            '*' => style = Style::Bold,
            '$' => style = Style::Math,
            '|' => style = Style::Roman,
            ' ' => signs.push((' ', Style::None)),
            c => signs.push((c, style)),
        }
    }
    let layout = Layout {
        italic,
        ..Layout::default()
    };
    let found = heading(&signs, &layout, title)?;
    let says = signs[..found.says].iter().map(|(c, _)| *c).collect();
    let more = match (found.another, found.alone) {
        (true, true) => "another, alone",
        (true, false) => "another",
        (false, true) => "alone",
        (false, false) => "",
    };
    Some((says, found.what, more))
}

#[test]
fn a_heading_ends_where_it_should() {
    use What::{Main, Named, Nothing, Numbered, Part};
    let lemma = || Named("lemma".into());
    let mut wrong = Vec::new();
    for (row, says, what, more) in [
        ("_Proof.| Let x.", "Proof.", Nothing, ""),
        ("_Proof.|", "Proof.", Nothing, "alone"),
        ("_Proof|", "Proof", Nothing, "alone"),
        ("Proof. Let x.", "Proof.", Nothing, ""),
        ("Proof — Let x.", "Proof —", Nothing, ""),
        ("Proof [sketch]. Let x.", "Proof [sketch].", Nothing, ""),
        ("_Proof| Let x.", "Proof", Nothing, ""),
        ("_Proof.|Let x.", "Proof.", Nothing, ""),
        // A formula in a heading is no change of the font.
        (
            "*Proof of| $(i)| *now.| Let x.",
            "Proof of (i) now.",
            What::Unknown,
            "",
        ),
        // The point of "Thm." ends nothing, that of "Theorem 5." does.
        (
            "_Proof of Thm. 5.| Let x.",
            "Proof of Thm. 5.",
            Numbered,
            "",
        ),
        ("Proof of Thm. 5. Let x.", "Proof of Thm. 5.", Numbered, ""),
        // The number is set in another font than the words.
        (
            "_Proof of Theorem| 5. Let x.",
            "Proof of Theorem 5.",
            Numbered,
            "",
        ),
        (
            "_Proof.| (Theorem 5) Let x.",
            "Proof. (Theorem 5)",
            Numbered,
            "",
        ),
        (
            "_Proof.| (of Theorem 5) Let x.",
            "Proof. (of Theorem 5)",
            Numbered,
            "",
        ),
        (
            "Proof: of Theorem 5. Let x.",
            "Proof: of Theorem 5.",
            Numbered,
            "",
        ),
        (
            "Proof: of the lemma. Let x.",
            "Proof: of the lemma.",
            lemma(),
            "",
        ),
        ("Proof. (Theorem A and so on) Let x.", "Proof.", Nothing, ""),
        // The rest is not the name of a result.
        ("_Proof.| (See above) Let x.", "Proof.", Nothing, ""),
        // It goes on in the next row.
        ("_Proof of the main|", "Proof of the main", Main, "alone"),
        (
            "*Proof of the theorem of Miller and all the others who came before them in this|",
            "Proof of the theorem of Miller and all the others who came before them",
            What::Unknown,
            "alone",
        ),
        (
            "_Second proof of the lemma.| Let x.",
            "Second proof of the lemma.",
            lemma(),
            "another",
        ),
        ("End of proof. Let x.", "End of proof.", Nothing, "another"),
        ("_Proof of (ii).| Let x.", "Proof of (ii).", Part, ""),
        (
            "_Proof of the lemma from Theorem 5.| Let x.",
            "Proof of the lemma",
            lemma(),
            "",
        ),
        (
            "_Some strange proof.| Let x.",
            "Some strange proof.",
            Nothing,
            "",
        ),
    ] {
        let found = read(row, false, false);
        if found != Some((says.to_owned(), what, more)) {
            wrong.push(format!("{row}: {found:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_sentence_about_a_proof_is_no_heading() {
    let rows = [
        "proof. Let x.",
        "Proof of Theorem 5 now",
        "Proof of Theorem 5 now follows easily.",
        "Proof is by induction.",
        "_Proof is by induction.| Let x.",
        "Proof that there are more than ten.",
        "The proof of Theorem 5.",
        "A proof.",
        "Strange proof. Let x.",
        "Proof of the lemma of Miller. Let x.",
        "_Three words before proof.| Let x.",
        "_By| the proof.",
        "Proof of one and two and three and four and five and six and seven and eight.",
    ];
    let found = rows.map(|row| read(row, false, false).map(|found| (row, found)));
    let found: Vec<_> = found.into_iter().flatten().collect();
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn italics_say_nothing_where_most_is_in_italics() {
    let nothing = |says: &str| Some((says.to_owned(), What::Nothing, ""));
    assert_eq!(read("_Proof. Let x.|", false, true), nothing("Proof."));
    assert_eq!(read("_Proof Let x.|", false, true), None);
    assert_eq!(read("_Strange proof. Let x.|", false, true), None);
    // Bold still does.
    assert_eq!(read("*Proof| _Let x.|", false, true), nothing("Proof"));
}

#[test]
fn the_title_of_a_section_may_be_a_heading() {
    let numbered = |says: &str| Some((says.to_owned(), What::Numbered, "alone"));
    let long = "Proof of the wonderful and long and very old and really quite strange Theorem 5";
    assert_eq!(
        read("*Proof of Theorem 5|", true, false),
        numbered("Proof of Theorem 5")
    );
    assert_eq!(
        read("Proof of Theorem 5", true, false),
        numbered("Proof of Theorem 5")
    );
    assert_eq!(
        read("The proof of Theorem 5", true, false),
        numbered("The proof of Theorem 5")
    );
    assert_eq!(
        read("*Proof| of Theorem 5", true, false).map(|(says, ..)| says),
        Some("Proof".into())
    );
    assert_eq!(read("*Strange proof|", true, false), None);
    assert!(read(long, true, false).is_some());
}

/// "Case 1" and "Step 2" are no statements, but parts of the proof.
#[test]
fn a_square_in_a_case_ends_the_proof() {
    let lines = after_two(&[
        "_Proof.| There are two cases, and both of them are easy.",
        "*Case 1.| It is red, and there is nothing to do.",
        "*Case 2.| It is blue. Then the other one is not blue,",
        "and there is nothing to do. □",
        FULL,
        FULL,
    ]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-9"]);
}

/// Without a square, a little more space ends a proof. A picture leaves far more.
#[test]
fn the_room_for_a_picture_does_not_end_a_proof() {
    let proof = "_Proof.| We draw both of them, and then we look at the picture.";
    let hole = |lines: usize| {
        let mut all = after_two(&[proof, FULL]);
        all.extend(vec![""; lines]);
        all.extend([FULL, FULL]);
        proofs(&all)
    };
    assert_eq!(hole(1), ["Lemma 6: 6-7"]);
    assert_eq!(hole(8), ["Lemma 6: 6-17"]);
}

/// Where a proof of four lines ends, from line 6 on, with a square at this place: its left
/// edge and its middle. Letters are 5 wide, lines 12 high, and the text is 290 wide.
fn end_with_square(left: f32, middle: f32) -> String {
    let lines = after_two(&[
        "_Proof.| It is clear.",
        "That is it",
        "and no more.",
        FULL,
        FULL,
        FULL,
    ]);
    let mut layer = text(&lines).page().clone();
    // Beside or below line 7, "That is it", which ends at 100.
    let middle = 60.0 + 12.0 * 7.0 + middle;
    layer.squares.push(Rect {
        left,
        top: middle - 3.0,
        right: left + 6.0,
        bottom: middle + 3.0,
    });
    proofs_of(&index(vec![TextLayer::new(layer)])).join("; ")
}

#[test]
fn a_square_belongs_to_the_line_it_ends() {
    let here = "Lemma 6: 6-7";
    // Right after the words, and at the edge of the text.
    for left in [104.0, 150.0, 330.0, 345.0] {
        assert_eq!(end_with_square(left, 5.0), here, "{left}");
    }
    // Too close to them, among them, before them, and outside the column.
    for left in [100.5, 70.0, 20.0, 380.0] {
        assert_ne!(end_with_square(left, 5.0), here, "{left}");
    }
}

/// A square alone below the last line, but not far below.
#[test]
fn a_square_below_the_last_line_ends_the_proof() {
    let ends_with = |down: f32| {
        let lines = after_two(&[
            "_Proof.| It is clear.",
            "That is it.",
            "",
            "",
            "",
            "",
            FULL,
            FULL,
        ]);
        let mut layer = text(&lines).page().clone();
        let bottom = 60.0 + 12.0 * 7.0 + 10.0;
        layer.squares.push(Rect {
            left: 334.0,
            top: bottom + down,
            right: 340.0,
            bottom: bottom + down + 6.0,
        });
        index(vec![TextLayer::new(layer)])
    };
    // Both end there, one for the square and one for the space.
    assert_eq!(proofs_of(&ends_with(8.0)), ["Lemma 6: 6-7"]);
    assert_eq!(proofs_of(&ends_with(27.0)), ["Lemma 6: 6-7"]);
}

#[test]
fn a_heading_may_have_a_number_but_nothing_else_before_it() {
    let found = |line: &str| proofs(&after_two(&[line, "", FULL, FULL, FULL]));
    // The title of a section goes on to the next one.
    assert_eq!(found("*3. Proof of Theorem 5|"), ["Theorem 5: 6-10"]);
    assert_eq!(found("*3.2 Proof of Theorem 5|"), ["Theorem 5: 6-10"]);
    for line in [
        "(a) Proof. It is clear.",
        "– – Proof. It is clear.",
        "- * Proof. It is clear.",
    ] {
        assert_eq!(found(line), [""; 0], "{line}");
    }
    assert_eq!(found("(Proof. It is clear.)"), ["Lemma 6: 6-6"]);
}

/// "Proof of Theorem 5" at the top of every page is no heading.
#[test]
fn a_running_head_is_no_proof() {
    let first = after_two(&["_Proof of Theorem 5.| It is clear.", FULL, FULL]);
    let next = ["*Proof of Theorem 5|", "", FULL, FULL, FULL];
    let pages = vec![
        text(&first),
        text(&next),
        text(&next),
        text(&next),
        text(&next),
    ];
    let found = index(pages);
    assert_eq!(found.proofs.len(), 1, "{:?}", proofs_of(&found));
}

#[test]
fn a_section_goes_on_through_its_own_subsections() {
    let found = |lines: &[&str]| proofs(&after_two(lines));
    let section = "*3 Proof of Theorem 5|";
    let (inner, next) = ("*3.1 Kites|", "*4 More kites|");
    let lines = [section, "", FULL, "", inner, "", FULL, "", next, "", FULL];
    assert_eq!(found(&lines), ["Theorem 5: 6-12"]);
    // A subsection ends with the next one.
    let lines = [
        "*3.1 Proof of Theorem 5|",
        "",
        FULL,
        "",
        "*3.2 Kites|",
        "",
        FULL,
    ];
    assert_eq!(found(&lines), ["Theorem 5: 6-8"]);
}

/// A title in larger letters needs no number to be one.
#[test]
fn a_large_title_begins_a_section() {
    let ends = |size: f32| {
        let lines = after_two(&["*Proof of Theorem 5|", "", FULL, "", FULL, FULL]);
        let mut layer = text(&lines).page().clone();
        for c in layer.chars.iter_mut().filter(|c| c.bounds.top == 132.0) {
            c.size = size;
        }
        let found = index(vec![TextLayer::new(layer)]).proofs;
        line(found[0].end.area.top)
    };
    // It goes on after a space, which ends a proof in the text.
    assert_eq!((ends(12.0), ends(10.0)), (11, 8));
}

#[test]
fn a_heading_alone_may_have_space_below_it() {
    let found = |lines: &[&str]| proofs(&after_two(lines));
    assert_eq!(
        found(&["*Proof.|", "", FULL, FULL, "", FULL]),
        ["Lemma 6: 6-9"]
    );
    assert_eq!(
        found(&["_Proof.| It is clear.", "", FULL, FULL]),
        ["Lemma 6: 6-6"]
    );
}

/// Space around a formula ends nothing.
#[test]
fn space_around_a_formula_does_not_end_a_proof() {
    let mut lines: Vec<(&str, f32, f32)> = vec![
        (
            "*Lemma 6.| _All of the kites that fly are blue ones, or no.|",
            50.0,
            60.0,
        ),
        (
            "_Proof.| We see at once, and without any doubt at all, that",
            50.0,
            84.0,
        ),
        (FULL, 50.0, 96.0),
        ("$x = y + z|", 150.0, 120.0),
        (
            "and so it is all clear, as we have said before, and more.",
            50.0,
            144.0,
        ),
        (FULL, 50.0, 156.0),
    ];
    assert_eq!(proofs_of(&index(vec![page(&lines)])), ["Lemma 6: 2-8"]);
    // Without the formula it does.
    lines[3] = (FULL, 50.0, 120.0);
    assert_eq!(proofs_of(&index(vec![page(&lines)])), ["Lemma 6: 2-3"]);
}

/// The square of a claim, and then that of the whole proof.
#[test]
fn the_square_of_a_claim_does_not_end_the_proof_around_it() {
    let found = |lines: &[&str]| proofs(&after_two(lines));
    let start = "_Proof.| We have a claim, and it is red.";
    let claim = "This proves the claim. □";
    let last = "And that is all of it. □";
    assert_eq!(
        found(&[start, FULL, claim, FULL, last, FULL]),
        ["Lemma 6: 6-10"]
    );
    // The claim is named in the line before.
    let split = ["This proves the claim, as it is", "blue. □"];
    assert_eq!(
        found(&[start, FULL, split[0], split[1], FULL, last, FULL]),
        ["Lemma 6: 6-11"]
    );
    // There is no other square before the next thing begins.
    assert_eq!(found(&[start, FULL, claim, FULL, FULL]), ["Lemma 6: 6-8"]);
    let next = "*Lemma 7.| _All of the kites that fly are blue ones, or no.|";
    assert_eq!(
        found(&[start, FULL, claim, FULL, next, "_Proof.| So. □"]),
        ["Lemma 6: 6-8", "Lemma 7: 11-11"]
    );
}

#[test]
fn a_lemma_in_a_proof_has_a_proof_of_its_own() {
    let lemma = "*Lemma 7.| _All of the kites that fly are blue ones, or no.|";
    let theorem = "*Theorem 7.| _All the kites that fly are blue ones, or no.|";
    let found = |stated: &str| {
        proofs(&after_two(&[
            "_Proof.| We need something first.",
            FULL,
            stated,
            "_Proof.| So it is. □",
            "Now it is clear. □",
            FULL,
        ]))
    };
    assert_eq!(found(lemma), ["Lemma 6: 6-10", "Lemma 7: 9-9"]);
    // A theorem would not be stated there: the proof before it has no end of its own.
    assert_eq!(found(theorem), ["Lemma 6: 6-7", "Theorem 7: 9-9"]);
}

#[test]
fn the_main_theorem_is_the_only_one_and_stands_before_its_proof() {
    let main = "_Proof of the main theorem.| It is clear. □";
    let theorem = "*Theorem 5.| _All of the kites that fly are red ones, or not.|";
    assert_eq!(
        proofs(&[FULL, "", theorem, "", main]),
        ["perhaps Theorem 5: 4-4"]
    );
    assert_eq!(proofs(&[FULL, "", main, "", theorem]), ["nothing: 2-2"]);
}

#[test]
fn more_words_that_end_a_proof() {
    for (sentence, ends) in [
        ("and this is what was to be proved.", true),
        ("and this is what was to be shown.", true),
        ("this completes (the proof).", true),
        ("this completes our proof of the lemma.", true),
        ("this completes the proof of our theorem.", true),
        ("this completes proof.", false),
        ("proof.", false),
        ("the proof.", false),
        ("of lemma 6.", false),
        ("proof of lemma 6.", false),
        ("is proved.", false),
        ("the kite is proved.", false),
        ("this proves kite 6.", false),
        ("this proves lemma x.", false),
    ] {
        assert_eq!(ends_a_proof(sentence), ends, "{sentence}");
    }
}

/// "On proofs." is a remark about where they can be found.
#[test]
fn proofs_in_general_are_no_proof() {
    for heading in [
        "*On proofs.| See the book.",
        "*More on proofs.| See it.",
        "*Proofs.| See it.",
        "*4 Proofs|",
    ] {
        assert_eq!(
            proofs(&after_two(&[heading, FULL, FULL])),
            [""; 0],
            "{heading}"
        );
    }
    let both = "*Proofs of Theorem 5 and Lemma 6.| It is clear. □";
    assert_eq!(proofs(&after_two(&[both])), ["Theorem 5, Lemma 6: 6-6"]);
}

/// The box of a large sign may reach far below what is seen of it.
#[test]
fn a_proof_does_not_reach_into_the_next_line() {
    let lines = after_two(&[
        "_Proof.| It is clear.",
        "$x = y| □",
        "*Remark 7.| It is so.",
        FULL,
    ]);
    let mut layer = text(&lines).page().clone();
    let last = layer
        .chars
        .iter_mut()
        .find(|c| c.bounds.top == 144.0 && c.value == 'x');
    last.expect("the formula is there").bounds.bottom = 175.0;
    let found = index(vec![TextLayer::new(layer)]);
    assert_eq!(found.proofs[0].end.area.bottom, 156.0);
}

/// "Proof of Theorem 5 and Lemma 6" as a section, with a proof of its own for one of them.
#[test]
fn a_section_about_several_results_proves_only_those_without_their_own_proof() {
    let section = "*3 Proof of Theorem 5 and Lemma 6|";
    let own = "_Proof of Theorem 5.| It is clear. □";
    let lines = after_two(&[section, "", FULL, "", own, "", FULL]);
    assert_eq!(proofs(&lines), ["Lemma 6: 6-12", "Theorem 5: 10-10"]);
    let both = "_Proof of Theorem 5 and Lemma 6.| It is clear. □";
    let lines = after_two(&[section, "", FULL, "", both, "", FULL]);
    assert_eq!(proofs(&lines), ["Theorem 5, Lemma 6: 10-10"]);
}

/// "This proves the lemma." ends a proof at the end of a paragraph, not in the middle of one.
#[test]
fn words_end_a_proof_only_at_the_end_of_a_paragraph() {
    let full = "It is so for more than one of them. This proves the lemma.";
    let short = "It is so. This proves the lemma.";
    let ends = |last: &str, inset: f32| {
        let theorem = "*Lemma 6.| _All of the kites that fly are blue ones, or no.|";
        let start = "_Proof.| We see at once, and without any doubt at all, that";
        let mut lines = vec![
            (theorem, 50.0, 60.0),
            (start, 50.0, 84.0),
            (last, 50.0, 96.0),
        ];
        lines.push((&FULL[..54], 50.0 + inset, 108.0));
        lines.extend([(FULL, 50.0, 120.0), (FULL, 50.0, 132.0)]);
        proofs_of(&index(vec![page(&lines)])).join("; ")
    };
    // The next line begins at the edge, or further right.
    assert_eq!(ends(full, 0.0), "Lemma 6: 2-6");
    assert_eq!(ends(full, 15.0), "Lemma 6: 2-3");
    assert_eq!(ends(short, 0.0), "Lemma 6: 2-3");
}

/// A proof whose heading nobody could find is shown by the user, and where it ends is suggested.
#[test]
fn the_end_of_any_line_is_suggested_by_the_same_rules() {
    use super::where_it_ends;
    use crate::index::tests::PAGE;

    let suggested = |pages: &[&[&str]], page: usize, from: usize| {
        let layers: Vec<TextLayer> = pages.iter().map(|lines| text(lines)).collect();
        let index = index(layers.clone());
        let read = layers.into_iter().enumerate().skip(page);
        let read: Vec<_> = read.map(|(page, layer)| (page, layer, PAGE)).collect();
        let top = 60.0 + 12.0 * from as f32;
        let area = Rect {
            left: 50.0,
            top,
            right: 200.0,
            bottom: top + 10.0,
        };
        let at = frakreader_model::Place {
            page,
            column: 0,
            area,
        };
        let end = where_it_ends(&index, &at, &read)?;
        Some((end.page, line(end.area.top)))
    };
    // "We now show it." is no heading of a proof.
    let lines = after_two(&["We now show it.", FULL, "That is it. □", FULL, FULL]);
    assert_eq!(suggested(&[&lines], 0, 6), Some((0, 8)));
    // Before the next result, if there is no square. What the index knows of the pages before
    // does not matter.
    let next = after_two(&[]);
    let short = ["Nothing is here.", FULL, "", "*Lemma 7.| _More.|", FULL];
    assert_eq!(suggested(&[&next, &short], 1, 0), Some((1, 1)));
    // On the next page.
    let first = after_two(&["We now show it.", FULL]);
    let second = [FULL, "That is it. □", FULL];
    assert_eq!(suggested(&[&first, &second], 0, 6), Some((1, 1)));
    // A heading that is known gives what the index has.
    let known = after_two(&["_Proof.| It is clear.", FULL, "That is it. □", FULL]);
    assert_eq!(suggested(&[&known], 0, 6), Some((0, 8)));
    assert_eq!(suggested(&[&known], 0, 40), None);
}
