//! What is read as a reference, shown in sentences: the marks say where each one begins and
//! ends, and which paper it is about.
//!
//! - `⟨Theorem 5⟩` is of this paper, or cites another one.
//! - `⟦Theorem 5⟧` is certainly in another paper, and `⟪Theorem 5⟫` perhaps.
//!
//! In the sentences `$` begins letters of formulas, `^` small raised ones, `_` small ones below
//! the line, `#` those of a heading, and `|` ends all of these. `/` begins a new line.

use super::*;

const MARKS: [(char, char, Kind); 3] = [
    ('⟨', '⟩', Kind::Own),
    ('⟦', '⟧', Kind::Other),
    ('⟪', '⟫', Kind::Perhaps),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Own,
    Other,
    Perhaps,
}

/// The letters of a sentence, and what is marked in it.
fn read(sentence: &str) -> (Vec<Letter>, Vec<(Range<usize>, Kind)>) {
    let mut letters: Vec<Letter> = Vec::new();
    let mut marked = Vec::new();
    let (mut open, mut style, mut small, mut taken, mut row, mut x) =
        (0, Style::Roman, 0, false, 0, 0.0);
    for c in sentence.chars() {
        if let Some((begins, _, kind)) = MARKS.iter().find(|(a, b, _)| c == *a || c == *b) {
            if c == *begins {
                open = letters.len();
            } else {
                marked.push((open..letters.len(), *kind));
            }
            continue;
        }
        match c {
            '$' => style = Style::Math,
            '^' => small = 1,
            '_' => small = -1,
            '#' => taken = true,
            '|' => (style, small, taken) = (Style::Roman, 0, false),
            _ => {
                let empty = c == ' ' || c == '/';
                let (top, height) = match small {
                    0 => (0.0, 10.0),
                    1 => (-1.0, 6.0),
                    _ => (6.0, 6.0),
                };
                letters.push(Letter {
                    c: if empty { ' ' } else { c },
                    style: if empty { Style::None } else { style },
                    small: small != 0,
                    taken,
                    row,
                    page: 0,
                    column: 0,
                    area: frakreader_model::Rect {
                        left: x,
                        top,
                        right: if empty { x } else { x + 5.0 },
                        bottom: top + height,
                    },
                });
                x += 5.0;
                row += u32::from(c == '/');
            }
        }
    }
    (letters, marked)
}

/// What is found in a sentence, marked in it again.
fn found(sentence: &str) -> Vec<(String, Kind)> {
    let (letters, _) = read(sentence);
    let found = scan(&letters).into_iter().map(|found| {
        let kind = match found.outside {
            Outside::No => Kind::Own,
            Outside::Perhaps(_) => Kind::Perhaps,
            Outside::Cited(_) | Outside::Unknown => Kind::Other,
        };
        (string(&letters[found.letters]), kind)
    });
    found.collect()
}

/// All that is wrong is listed at once.
#[track_caller]
fn check(sentences: &[&str]) {
    let mut wrong = String::new();
    for sentence in sentences {
        let (letters, marked) = read(sentence);
        let marked = marked.into_iter();
        let expected: Vec<_> = marked
            .map(|(at, kind)| (string(&letters[at]), kind))
            .collect();
        let found = found(sentence);
        if found != expected {
            wrong += &format!("{sentence}\n    found {found:?}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn results_are_named_in_many_ways() {
    check(&[
        "By ⟨Theorem 3.2⟩ it is.",
        "By ⟨Theorem 3.2⟩.",
        "By ⟨Theorem 3⟩, it is.",
        "By ⟨Thm. 3.2⟩ it is, and by ⟨thm. 3.2⟩.",
        "By ⟨Theorem 3.2(ii)⟩ and ⟨Lemma 4 (a)⟩ it is.",
        "By ⟨Theorem 3.2.(ii)⟩ it is.",
        "By ⟨Theorem (3.2)⟩ it is.",
        "By ⟨Theorem A⟩, by ⟨Theorem IV⟩ and ⟨Theorem A.1⟩.",
        "By ⟨Lemma 2.1′⟩ it is.",
        "By ⟨Lemma2.1⟩ it is.",
        "By ⟨Theorem/3.2⟩ it is.",
        "Now ⟨Step 2.1⟩ and ⟨Setup 3⟩ are done.",
        "The ⟨Section 4⟩ begins, and ⟨§4⟩ and ⟨§ 4⟩ and ⟨Sect. 4⟩.",
        "See ⟨Appendix B⟩ and ⟨appendix B⟩.",
        "See ⟨Table A-1⟩ and ⟨Figure 2a⟩.",
        "By ⟨Théorème 3⟩ and ⟨Satz 4⟩.",
    ]);
}

#[test]
fn other_words_and_numbers_are_no_references() {
    check(&[
        "A theorem a day, and theorem I like.",
        "The theorems hold. A Lemma is short.",
        "In 1995 it was new, and In 7 days.",
        "We have a case 3 and a step 4 here.",
        "It has 3.2 parts, and Using (that) too.",
        "Some eq 5 is odd, and the ex 3 too.",
        "By Theorem 3.2abc it is.",
        "By Theorem 1997 it is not.",
        "By #Theorem 3.2| it is.",
        "By Theorem #3.2| it is.",
        "By Theorem ($x|) it is.",
        "By Theorem (3.2 it is.",
        "By Theorem $x| it is.",
        // Raised, it cites something.
        "By Theorem^⟨3⟩| it is.",
    ]);
}

#[test]
fn the_members_of_a_list_are_found_one_by_one() {
    check(&[
        "By ⟨Lemmas 2.1⟩ and ⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩, ⟨2.3⟩ and ⟨2.5⟩ it is.",
        "By ⟨Lemmas 2.1⟩, ⟨2.3⟩, and ⟨2.5⟩ it is.",
        "By ⟨Lemmas 2.1⟩–⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩--⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩ to ⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩ through ⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩ & ⟨2.3⟩ it is.",
        "By ⟨Lemmas 2.1⟩ resp. ⟨2.3⟩ it is.",
        "By ⟨Lemmas 2⟩ and ⟨3⟩ it is.",
        "By ⟨Lemma 2.1⟩ and ⟨2.3⟩ it is.",
        "By ⟨Lemma 2.1⟩, ⟨2.3⟩ it is.",
        "By ⟨Lemma 2.1(i)⟩ and ⟨2.3(ii)⟩ it is.",
        "By ⟨Lemma 2.1(i)⟩ and (ii) it is.",
        "By ⟨Theorems (2.1)⟩ and ⟨(2.3)⟩ it is.",
        "By ⟨§§2⟩ and ⟨3⟩ it is.",
        "By ⟨Theorem 3.1⟩, ⟨Lemma 2.2⟩ and ⟨(4.1)⟩ it is.",
    ]);
}

#[test]
fn what_only_looks_like_a_list_ends_it() {
    check(&[
        "By ⟨Lemma 3⟩ and 4 others it is.",
        "By ⟨Lemma 3⟩, 4 others are.",
        "By ⟨Lemma 2.1⟩, 3 of them are.",
        "By ⟨Lemmas 5⟩, 1998 was new.",
        "By ⟨Lemma 2.1⟩ but 2.3 is not.",
        "By ⟨Lemma 2.1⟩ and #2.3| it is.",
        "By ⟨Lemma 2.1⟩ and (2.3 it is.",
    ]);
}

#[test]
fn formulas_stand_in_brackets() {
    check(&[
        "By ⟨(3.2)⟩ it is, and by ⟨(5)⟩.",
        "By ⟨equation (3.2)⟩ and ⟨eq. (5)⟩ and ⟨Eqs. (5)⟩.",
        "By (⟨3.2⟩, ⟨3.4⟩) it is.",
        "By (⟨3.2⟩–⟨3.4⟩) it is.",
        "By ⟨(3.2)⟩–⟨(3.4)⟩ and ⟨(2.1a)⟩ it is.",
        "By ⟨(∗)⟩ and ⟨(∗∗)⟩ and ⟨(†)⟩ and ⟨(H1)⟩.",
        "It is by⟨(5)⟩ where a space is missing.",
        "The points $f|(5) and x_2|(5) and g)(5) are none.",
        "The points (a, b) and (3.2, x) are none.",
        "By (3.2 and more, it is.",
        "By (∗∗∗∗∗) it is.",
    ]);
}

/// Whether these cite something is known once the whole paper was read.
#[test]
fn lists_of_numbers_in_round_brackets_may_cite() {
    check(&[
        "This is known (⟨2⟩; ⟨5⟩; ⟨7⟩).",
        "This is known (⟨2⟩, ⟨5⟩).",
        "This is known (⟨2⟩–⟨5⟩).",
    ]);
    let forms = |sentence: &str| {
        let (letters, _) = read(sentence);
        let found = scan(&letters).into_iter();
        found.map(|found| found.form).collect::<Vec<_>>()
    };
    let list = |bracket, raised| Form::Listed { bracket, raised };
    assert_eq!(
        forms("It is (2; 5) and (7; 8)."),
        [
            list(0, false),
            list(0, false),
            list(1, false),
            list(1, false)
        ]
    );
    assert_eq!(
        forms("Durrett^2,5| was first."),
        [list(0, true), list(0, true)]
    );
}

#[test]
fn raised_numbers_stand_after_words() {
    check(&[
        "By Durrett^⟨2⟩| it is.",
        "By Durrett,^⟨2⟩,⟨5⟩| and others.^⟨12⟩–⟨14⟩|",
        "By Durrett ^⟨2⟩| it is.",
        // Powers, and what stands below the line.
        "The square $x|^2| and of 3^2| and of A^2| too.",
        "The sum of kites_2| and more.",
        // Too long, or not only numbers.
        "By Durrett^1995| and others^2a| too.",
        "^2| begins a footnote.",
    ]);
}

#[test]
fn citations_stand_in_square_brackets() {
    check(&[
        "See [⟨12⟩] and [⟨3⟩, ⟨5⟩].",
        "See [⟨3⟩, ⟨5⟩–⟨7⟩] and [⟨3⟩; ⟨5⟩].",
        "See [⟨Ath1⟩] and [⟨BK72a⟩, ⟨H-P⟩].",
        "See [see ⟨12⟩] and [cf. ⟨12⟩].",
        "See [⟨12, Theorem 5⟩] and [⟨12, p. 7⟩].",
        "See [⟨12, Theorem 5, p. 7⟩] and [⟨12: Section 2⟩].",
        "See [⟨12, §2⟩] and [⟨12, (5)⟩].",
        // No citations.
        "All $x| in [0, 1] are small, as $f|[2] is.",
        "Let $f|: $X| → [1, ∞] and $x| ∈ [1, 2] and $A| = [10] be so.",
        "It falls on [1, $P|/2] and on [2, ∞) as well.",
        "See [⟨12, Theorem $A|⟩] too.",
        "All 3[2] and x_2|[3] and g)[4] are none.",
        "See [$n|] and [a very long remark that is none].",
        "See [12 and more, it never ends.",
        // The bracket inside may still be one.
        "See [1, [⟨2⟩] too.",
    ]);
}

#[test]
fn a_citation_says_which_part_is_meant() {
    let part = |sentence: &str| {
        let (letters, _) = read(sentence);
        let found = scan(&letters).into_iter().next().expect("one is found");
        (found.label, found.part)
    };
    let expected = |label: &str, part: &str| (label.to_owned(), part.to_owned());
    assert_eq!(part("[12, Theorem 5]"), expected("12", "Theorem 5"));
    assert_eq!(
        part("[12, Theorem 5, p. 7]"),
        expected("12", "Theorem 5, p. 7")
    );
    assert_eq!(part("[12: §2]"), expected("12", "§2"));
    assert_eq!(part("[12]"), expected("12", ""));
    assert_eq!(part("Theorem 3.2(ii)"), expected("3.2", "(ii)"));
    assert_eq!(part("Theorem 3.2.(ii)"), expected("3.2", "(ii)"));
    assert_eq!(part("by 3.2 (ii) it is"), expected("3.2", "(ii)"));
}

#[test]
fn authors_and_years_cite() {
    check(&[
        "This is by ⟨Durrett (2019⟩).",
        "This is by ⟨Durrett and Nobody (2019⟩).",
        "This is by ⟨Durrett, Nobody, and Else (2019⟩).",
        "This is by ⟨Durrett et al. (2019a⟩) too.",
        "This is known (⟨Durrett, 2019⟩).",
        "This is known (⟨Durrett 2019⟩; ⟨Nobody 1995⟩).",
        "This is by ⟨Durrett (1995⟩, ⟨1997⟩).",
        "This is by ⟨Durrett’s (1995⟩) book.",
        "This is by ⟨van Durrett (1995⟩).",
        "This is by ⟨de la Durrett (1995⟩).",
        // The initials belong to the name.
        "This is by ⟨R. T. Durrett (1995⟩).",
    ]);
}

#[test]
fn other_years_cite_nothing() {
    check(&[
        "This was new in (1995).",
        "Since March (1995) and In 1995 it is.",
        "By Durrett (12345) and Durrett (1595).",
        "By Durrett (1995ab) it is.",
        "By Theorem (1995) it is not.",
    ]);
}

#[test]
fn a_result_of_another_paper_is_known_by_what_stands_beside_it() {
    check(&[
        "By ⟦Theorem 5⟧ of [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ in [⟨12⟩] it is.",
        "By ⟦Theorems 5⟧ and ⟦6⟧ of [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of the recent paper [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of J. Nobody [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of Nobody et al. [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of ⟨Durrett (1995⟩) it is.",
        "By ⟦Theorem 5⟧ of Durrett it is.",
        "By ⟦Theorem 5⟧ of loc. cit. it is.",
        "By ⟦Theorem 5⟧ of their paper it is.",
        "By [⟨12⟩] ⟦Theorem 5⟧ it is.",
        "By [⟨12⟩] (⟦Theorem 5⟧) it is.",
        "By ⟨Durrett (1995⟩, ⟦Theorem 5⟧) it is.",
        "By ⟨Durrett (1995⟩) (⟦Theorem 5⟧) it is.",
        "By ⟨Durrett [1995⟩] ⟦Theorem 5⟧ it is.",
        "By ⟦(5)⟧ of [⟨12⟩] it is.",
        "By ⟦5.1⟧ of [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ in ⟦Section 2⟧ of [⟨12⟩] it is.",
    ]);
}

#[test]
fn in_doubt_a_result_may_be_of_either_paper() {
    check(&[
        "By ⟪Theorem 5⟫ [⟨12⟩] it is.",
        "By ⟪Theorem 5⟫ (see [⟨12⟩]) it is.",
        "By ⟪Theorem 5⟫ by [⟨12⟩] it is.",
        "By [⟨12⟩], ⟪Theorem 5⟫ is.",
        "By ⟨Durrett (1995⟩), ⟪Theorem 5⟫ is.",
        "By ⟪Theorem 5⟫ in [⟨12⟩, ⟨13⟩] it is.",
        "By ⟪(5)⟫ in [⟨12⟩] it is.",
        "By ⟪Theorem 5⟫ and ⟦Lemma 6⟧ of [⟨12⟩] it is.",
        "By [⟨12⟩], ⟪Section 2⟫, ⟪Theorem 5⟫ it is.",
        "By [⟨12⟩], ⟪Theorem 5⟫ and ⟪Lemma 6⟫ it is.",
    ]);
}

#[test]
fn a_result_of_this_paper_stays_its_own_beside_a_citation() {
    check(&[
        "By ⟨Theorem 5⟩ and [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩. In [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩ of ⟨Section 2⟩ it is.",
        "By ⟨Theorem 5⟩ of the main part; see [⟨12⟩].",
        "By ⟨Theorem 5⟩ of this paper it is.",
        "By ⟨Theorem 5⟩ of what we said in [⟨12⟩].",
        "By [⟨12, Lemma 7⟩], ⟨Theorem 5⟩ is.",
        "By [⟨12⟩]. ⟨Theorem 5⟩ is.",
        "In 1919, ⟨Theorem 5⟩ was new.",
        // A formula after a citation is of this paper.
        "By [⟨12⟩], ⟨(5)⟩ is.",
    ]);
}

#[test]
fn numbers_alone_need_a_word_before_them() {
    check(&[
        "By ⟨3.2⟩ and ⟨3.4⟩ it is.",
        "Now use ⟨3.2⟩, ⟨3.4⟩ here.",
        "The proof of ⟨3.2⟩ is short (cf. ⟨3.4⟩).",
        "By ⟨3.2(ii)⟩ and ⟨3.4 (a)⟩ it is.",
        "The number 3.2 and the size of 3.4 are none.",
        "It ends. 3.2 begins, and 3.4 too.",
        "By 3.2 cm, by 3.2%, by 3.2 $x| and by 3.2 percent.",
        "By 3 of them, and by 12 more.",
        "By $x| 3.2 it is not.",
    ]);
}

/// What the word before "(5)" says of it.
#[test]
fn the_word_before_a_number_says_how_sure_it_is() {
    let before = |sentence: &str| {
        let (letters, _) = read(sentence);
        let mut found = scan(&letters)
            .into_iter()
            .filter_map(|found| match found.form {
                Form::Number(before, word) => Some((before, word)),
                _ => None,
            });
        found
            .next_back()
            .unwrap_or_else(|| panic!("nothing in {sentence}"))
    };
    use super::Before::{Leads, Other, Part, Start};
    for (sentence, expected) in [
        ("we see by (5) that", Leads),
        ("we see from it (cf. (5) here", Leads),
        ("by (4) and (5) it is", Leads),
        ("by (4), (5) it is", Leads),
        ("by (4)–(5) it is", Leads),
        ("in part (5) it is", Part),
        ("in the case (5) it is", Part),
        ("in part (4) and (5) it is", Part),
        ("(5) the kites are red", Start),
        ("This ends. (5) the kites are red", Start),
        ("This ends/(5) implies the rest", Other),
        ("(5) implies the rest", Leads),
        ("some kites (5) are red", Other),
        ("some kites, (5) are red", Other),
        ("some kites and (5) are red", Other),
        ("all of $x| (5) is red", Other),
    ] {
        assert_eq!(before(sentence).0, expected, "{sentence}");
    }
    for (sentence, expected) in [
        ("we take the system (5) here", Word::Formula),
        ("we take the systems (4) and (5) here", Word::Formula),
        ("we take all solutions of (5) here", Word::Formula),
        ("we take the proof of (5) here", Word::Other),
        ("we know this from Bautin (5) here", Word::Person),
        ("we know. By (5) it is", Word::Other),
        ("we know. Bautin (5) said it", Word::Other),
        ("we know this in (5) here", Word::Other),
    ] {
        assert_eq!(before(sentence).1, expected, "{sentence}");
    }
}

#[test]
fn a_sentence_is_kept_whole_or_cut_between_words() {
    let around = |text: &str, word: &str| {
        let (letters, _) = read(text);
        let whole = string(&letters);
        let at = whole.chars().collect::<Vec<_>>();
        let word: Vec<char> = word.chars().collect();
        let start = at
            .windows(word.len())
            .position(|part| part == word)
            .unwrap();
        let (words, at) = sentence(&letters, &(start..start + word.len()));
        let marked: String = word.iter().collect();
        let marked = marked.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(words[at], marked);
        words
    };
    assert_eq!(
        around("It was. By Lemma 2 it is so. And more.", "Lemma 2"),
        "By Lemma 2 it is so."
    );
    // The points of initials and of short forms do not end it.
    assert_eq!(
        around("It was. So J. Smith has Thm. A here. And more.", "Thm. A"),
        "So J. Smith has Thm. A here."
    );
    // The reference begins or ends the sentence, or goes over a line.
    assert_eq!(
        around("It was. Lemma 2 is so.", "Lemma 2"),
        "Lemma 2 is so."
    );
    assert_eq!(around("It was. See  Lemma 2", "Lemma 2"), "See Lemma 2");
    assert_eq!(
        around("It is by Lemma  2 so.", "Lemma  2"),
        "It is by Lemma 2 so."
    );
    let long = "words and ".repeat(40);
    let cut = around(&format!("{long}Lemma 2 {long}"), "Lemma 2");
    assert!(cut.len() < 2 * AROUND + 12, "{cut}");
    assert!(
        cut.starts_with("and ") || cut.starts_with("words "),
        "{cut}"
    );
    assert!(cut.ends_with(" and") || cut.ends_with(" words"), "{cut}");
}

/// "of" may be followed by a paper, by a part of this one, or by anything else.
#[test]
fn what_follows_of_says_whose_result_it_is() {
    check(&[
        "By ⟦Theorem 5⟧ of Smith it is.",
        "By ⟦Theorem 5⟧ of Smith and Jones it is.",
        "By ⟦Theorem 5⟧ of J. Smith it is.",
        "By ⟦Theorem 5⟧ of the famous paper of Smith it is.",
        "By ⟦Theorem 5⟧ of Smith et al. [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of the paper [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ of ⟨Smith 1999⟩ it is.",
        "By ⟦Theorem 5⟧ of loc. cit. it is.",
        "By ⟦Theorem 5⟧ of the previous paper it is.",
        "By ⟦Theorem 5⟧ of ⟦Section 2⟧ of [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩ of ⟨Section 2⟩ it is.",
        "By ⟨Theorem 5⟩ of ⟨Sect. 2⟩ it is.",
        "By ⟨Theorem 5⟩ of the kites it is.",
        "By ⟨Theorem 5⟩ of the kites. See [⟨12⟩] too.",
        "By ⟨Theorem 5⟩ of the paper. Then [⟨12⟩] is.",
        "By ⟨Theorem 5⟩ of 1999 it is.",
        "By ⟨Theorem 5⟩ of X it is.",
        "By ⟨Theorem 5⟩ of the Galois kind it is.",
        "By ⟨Theorem 5⟩ of the paper; see [⟨12⟩] too.",
    ]);
}

/// What stands before "Theorem 5" may be the paper that it is in.
#[test]
fn what_stands_before_a_result_may_be_its_paper() {
    check(&[
        "In [⟨12⟩] ⟦Theorem 5⟧ is shown.",
        "In [⟨12⟩], ⟪Theorem 5⟫ is shown.",
        "In [⟨12⟩] (⟦Theorem 5⟧) it is shown.",
        "In [⟨12⟩](⟦Theorem 5⟧) it is shown.",
        "In it (⟨Theorem 5⟩) it is shown.",
        "In [this one and the next] (⟨Theorem 5⟩) it is shown.",
        "See ⟨Smith (2019⟩, ⟦Theorem 5⟧) for it.",
        "See ⟨Smith (2019⟩), ⟪Theorem 5⟫ for it.",
        "See ⟨Smith (2019a⟩), ⟪Theorem 5⟫ for it.",
        "See ⟨Smith (2019⟩) (⟦Theorem 5⟧) for it.",
        "See ⟨Smith [2009⟩], ⟪Theorem 5⟫ for it.",
        "It was in 1919, ⟨Section 2⟩ says so.",
        "See [⟨12⟩] for it: ⟨Theorem 5⟩ is new.",
    ]);
}

#[test]
fn brackets_of_other_kinds_are_not_citations() {
    check(&[
        "On [a, b) it is.",
        "Take the [see it now or never] here.",
        "Take [] and [ ] here.",
        "Take [a word here and there and more] of it.",
        "See [⟨12, (a), p. 7⟩] of it.",
        "See [⟨Ath1⟩] and [⟨AB99, Section 3⟩] of it.",
        "See [⟨12: §2⟩] of it.",
    ]);
}

#[test]
fn the_end_of_the_text_ends_a_reference_as_well() {
    check(&[
        "By ⟨Theorem 5⟩",
        "By ⟨(5)⟩",
        "See [⟨12⟩]",
        "By ⟨Theorem 5(ii)⟩",
        "By ⟨Theorems 5⟩ and ⟨6⟩",
        "By Theorem",
        "By ⟨Theorem 5⟩ of",
        "By ⟨Theorem 5⟩ and",
        "See [12",
        "See (5",
        "See §",
        "",
    ]);
}

/// What is found, "Theorem 2.1(ii)", and for a citation also its part: "[12] Theorem 5".
fn named(sentence: &str) -> Vec<String> {
    let found = scan(&read(sentence).0).into_iter();
    let words = found.map(|found| match found.form {
        Form::Cited { .. } => format!("{} {}", found.text, found.part),
        _ => found.text,
    });
    words.map(|words| words.trim().to_owned()).collect()
}

/// All that is wrong is listed at once.
#[track_caller]
fn check_names(cases: &[(&str, &[&str])]) {
    let wrong = cases
        .iter()
        .filter(|(sentence, expected)| named(sentence) != *expected);
    let wrong: Vec<_> = wrong
        .map(|(sentence, _)| (sentence, named(sentence)))
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn every_member_of_a_list_has_the_name_and_its_own_part() {
    check_names(&[
        (
            "By Theorems 2.1 and 3.2 it is.",
            &["Theorem 2.1", "Theorem 3.2"][..],
        ),
        (
            "By Theorems 2.1(i), 3.2(ii) it is.",
            &["Theorem 2.1(i)", "Theorem 3.2(ii)"],
        ),
        ("By Theorem 2.1(i) and (ii) it is.", &["Theorem 2.1(i)"]),
        (
            "By Theorem 2.1(i), (ii) and 3.2 it is.",
            &["Theorem 2.1(i)", "Theorem 3.2"],
        ),
        (
            "By Theorem 2.1 and 3.2 it is.",
            &["Theorem 2.1", "Theorem 3.2"],
        ),
        ("By Theorem 3 and 4 others it is.", &["Theorem 3"]),
        ("By Theorems 3 and 4 it is.", &["Theorem 3", "Theorem 4"]),
        ("By Theorems 3–5 it is.", &["Theorem 3", "Theorem 5"]),
        ("By Theorem 3–5 it is.", &["Theorem 3", "Theorem 5"]),
        ("By Theorems 3, 1998 it is.", &["Theorem 3"]),
        ("By Theorem 2.1, 3 cm away, it is.", &["Theorem 2.1"]),
        (
            "By Theorem (2.1) and (3.2) it is.",
            &["Theorem 2.1", "Theorem 3.2"],
        ),
        ("By Theorem 2.1, (3.2) it is.", &["Theorem 2.1", "(3.2)"]),
        (
            "By Corollaries 3 and 4 it is.",
            &["Corollary 3", "Corollary 4"],
        ),
        ("By Lemmas A and B it is.", &["Lemma A", "Lemma B"]),
        ("By Lemma 3 and Theorem 4 it is.", &["Lemma 3", "Theorem 4"]),
        ("By Theorem/3.2 it is.", &["Theorem 3.2"]),
        ("By §§3 and 4 it is.", &["§3", "§4"]),
        ("By Eqs. 3 and 4 it is.", &["Eq. 3", "Eq. 4"]),
        ("By Thm. 2.1. Then it is.", &["Thm. 2.1"]),
        ("See the lemma and the theorem.", &[]),
    ]);
}

#[test]
fn what_follows_an_entry_in_its_bracket_is_a_part_of_it() {
    check_names(&[
        ("See [12, Theorem 5].", &["[12] Theorem 5"]),
        ("See [12, (a), p. 7].", &["[12] (a), p. 7"]),
        ("See [12, §2].", &["[12] §2"]),
        ("See [12; Theorem 5].", &["[12] Theorem 5"]),
        ("See [12: Theorem 5].", &["[12] Theorem 5"]),
        ("See [12, vol. 2].", &["[12] vol. 2"]),
        ("See [12, 13].", &["[12]", "[13]"]),
        ("See [12, 13, Theorem 5].", &["[12]", "[13] Theorem 5"]),
        ("See [ 12 , 13 ].", &["[12]", "[13]"]),
        ("See [see 12].", &["[12]"]),
        ("See [see also 12, p. 3].", &["[12] p. 3"]),
        ("See [cf. 12].", &["[12]"]),
        ("See [3, 5–7].", &["[3]", "[5]", "[7]"]),
        ("See [3, 5 – 7].", &["[3]", "[5]", "[7]"]),
        ("See [Ath1, BK72a, H-P].", &["[Ath1]", "[BK72a]", "[H-P]"]),
        ("See [A–B].", &["[A–B]"]),
        ("See [12, Theorem (5)].", &["[12] Theorem (5)"]),
        ("See [12, (3, 4)].", &["[12] (3, 4)"]),
        // None of these is one.
        ("See $f|[12].", &[]),
        ("See 3[12].", &[]),
        ("See f(x)[12].", &[]),
        ("Take $x| in [1, 2].", &[]),
        ("Take $n| in [$a|, 2].", &[]),
        ("See [∗].", &[]),
        ("See [a letter that is too long].", &[]),
        ("See [12, [13]].", &["[13]"]),
        ("See [one two three 4].", &[]),
        ("See [one two 3].", &["[one two 3]"]),
    ]);
}

#[test]
fn numbers_in_brackets_are_formulas_where_nothing_else_is_meant() {
    check_names(&[
        ("By (3.2) it is.", &["(3.2)"]),
        (
            "By (3.2), (3.3) and (3.4) it is.",
            &["(3.2)", "(3.3)", "(3.4)"],
        ),
        ("By (2.1, 2.2) it is.", &["(2.1)", "(2.2)"]),
        ("By (3.2)–(3.4) it is.", &["(3.2)", "(3.4)"]),
        ("By (3.2a) and (3.2′) it is.", &["(3.2a)", "(3.2′)"]),
        ("By(3.2) it is.", &["(3.2)"]),
        ("Take $f|(3) here.", &[]),
        ("Take f_i|(3) here.", &[]),
        ("Take (3.2 cm) here.", &[]),
        ("Take (3.2 here.", &[]),
        ("Take () here.", &[]),
        ("In (1998) it was.", &[]),
        (
            "By (2.1, 2.2, 2.3, 2.4, 2.5, 2.6, 2.7, 2.8) it is.",
            &[
                "(2.1)", "(2.2)", "(2.3)", "(2.4)", "(2.5)", "(2.6)", "(2.7)", "(2.8)",
            ],
        ),
        (
            "By (2.1, 2.2, 2.3, 2.4, 2.5, 2.6, 2.7, 2.8, 2.9) it is.",
            &[],
        ),
    ]);
}

/// Raised numbers behind a word cite, those behind a letter of a formula do not.
#[test]
fn raised_numbers_are_told_from_powers() {
    check_names(&[
        ("This is known^3| and well.", &["[3]"]),
        ("This is known^3,5| and well.", &["[3]", "[5]"]),
        ("This is known,^3| and well.", &["[3]"]),
        ("This is known.^3|", &["[3]"]),
        ("Take $x^3| and well.", &[]),
        ("Take x^3| and well.", &[]),
        ("This is known_3| and well.", &[]),
    ]);
}

/// Numbers alone, as authors write who count everything together.
#[test]
fn numbers_without_a_name_follow_words_that_lead_to_them() {
    check_names(&[
        ("By 3.2 it is.", &["3.2"]),
        ("By 3.2 and 3.4 it is.", &["3.2", "3.4"]),
        ("By 3.2 and 3 it is.", &["3.2"]),
        ("By 3.2(ii) it is.", &["3.2(ii)"]),
        ("By 3.2 cm it is.", &[]),
        ("By 3.2 % it is.", &[]),
        ("By 3.2 and 3.4 cm it is.", &[]),
        ("By 3 it is.", &[]),
        ("It is 3.2 there.", &[]),
        ("By #3.2| it is.", &[]),
        (
            "By 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9 it is.",
            &["1.1", "1.2", "1.3", "1.4", "1.5", "1.6", "1.7", "1.8"],
        ),
    ]);
}

/// "of [12]" holds for all results that are named before it.
#[test]
fn a_citation_holds_for_a_group_of_results() {
    check(&[
        "By ⟪Theorem 5⟫ and ⟦Lemma 6⟧ of [⟨12⟩] it is.",
        "By ⟪Theorem 5⟫, ⟪Lemma 6⟫ and ⟦Lemma 7⟧ of [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩, ⟪Lemma 6⟫ [⟨12⟩] it is.",
        "By ⟦Theorem 5⟧ in ⟦Section 2⟧ of [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩, and then by ⟦Lemma 6⟧ of [⟨12⟩] it is.",
        "By ⟨Theorem 5⟩. Then ⟦Lemma 6⟧ of [⟨12⟩] is.",
        "In [⟨12⟩] ⟦Theorem 5⟧, ⟦Lemma 6⟧ are shown.",
        "In [⟨12⟩] ⟦Theorem 5⟧ and ⟪Lemma 6⟫ are shown.",
        "In [⟨12⟩] ⟦Theorem 5⟧ is, but ⟨Lemma 6⟩ is new.",
    ]);
}

#[test]
fn a_year_cites_only_behind_a_name() {
    check_names(&[
        ("See Smith (2019) for it.", &["Smith 2019"]),
        ("See Smith (2019a) for it.", &["Smith 2019a"]),
        (
            "See Smith (2019, 2020) for it.",
            &["Smith 2019", "Smith 2020"],
        ),
        ("See Smith and Jones (2019) for it.", &["Smith Jones 2019"]),
        ("See J. Smith (2019) for it.", &["Smith 2019"]),
        ("See Smith (20190) for it.", &[]),
        ("See Smith (1219) for it.", &[]),
        ("In 2019 it was.", &[]),
        ("On May 2019 it was.", &[]),
    ]);
}

#[test]
fn small_signs_behind_a_number_are_no_part_of_it() {
    check(&[
        "By ⟨Theorem 3⟩^a| it is.",
        "By ⟨Theorem 3.2⟩^†| it is.",
        "By Theorem 3kg it is.",
    ]);
}

#[test]
fn a_paper_named_right_before_a_result_owns_it() {
    check(&[
        "See ⟨Smith [2009⟩] ⟦Theorem 5⟧ for it.",
        "See ⟨Smith (2019⟩) ⟦Theorem 5⟧ for it.",
        "See ⟨Smith (2019⟩) for it, ⟨Theorem 5⟩ is new.",
        "By ⟦Theorem 5⟧ of ⟦Sect. 2⟧ of [⟨12⟩] it is.",
    ]);
}

#[test]
fn labels_of_entries_are_short_and_have_few_words() {
    check_names(&[
        ("See [Abcdefghijklm4] here.", &["[Abcdefghijklm4]"]),
        ("See [Abcdefghijklmn4] here.", &[]),
        ("See [a b 4] here.", &["[a b 4]"]),
        ("See [a b c 4] here.", &[]),
        ("See [12, p. (3), 13] here.", &["[12] p. (3)", "[13]"]),
        ("See [12, p. 3, 13] here.", &["[12] p. 3", "[13]"]),
        ("See [-12] here.", &[]),
        ("See [12?] here.", &[]),
    ]);
}
