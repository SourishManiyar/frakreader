//! Entries as they are set in different styles. Words between underscores are in italics.

use super::*;

/// An entry as it is printed. "_" begins and ends italics.
fn letters_of(text: &str) -> Vec<Letter> {
    let mut italic = false;
    let mut letters = Vec::new();
    for c in text.chars() {
        if c == '_' {
            italic = !italic;
            continue;
        }
        let style = match c {
            ' ' => Style::None,
            _ if italic => Style::Italic,
            _ => Style::Roman,
        };
        letters.push(Letter {
            c,
            style,
            row: 0,
            ..Letter::BREAK
        });
    }
    letters
}

#[track_caller]
fn check(entry: &str, authors: &str, title: &str) {
    let label = entry
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next());
    let found = cited(
        &letters_of(entry),
        label.unwrap_or_default(),
        "A. Before and B. Former",
    );
    assert_eq!(
        (found.authors.as_str(), found.title.as_str()),
        (authors, title)
    );
}

#[test]
fn a_title_in_italics_is_told_from_a_journal_in_italics() {
    check(
        "[12] A. Adler and B. C. Bird, _Red kites and their strings_, Ann. Math. 12 (1990), 1–20.",
        "A. Adler and B. C. Bird",
        "Red kites and their strings",
    );
    check(
        "A. Adler and B. C. Bird. Red kites and their strings. _J. Kites_, 12:1–20, 1990.",
        "A. Adler and B. C. Bird",
        "Red kites and their strings",
    );
    check(
        "A. Adler, Red kites and their strings, _Journal of Kites_ 12 (1990), 1–20.",
        "A. Adler",
        "Red kites and their strings",
    );
    check(
        "A. Adler. _Red Kites_. Kite Press, 1990.",
        "A. Adler",
        "Red Kites",
    );
}

#[test]
fn a_formula_belongs_to_the_title() {
    check(
        "A. Adler, _Operators on_ Γ0(m), Ann. Math. 12 (1990), 1–20.",
        "A. Adler",
        "Operators on Γ0(m)",
    );
    check(
        "A. Adler, _On the maps of_ SL2(R) _and their kites_, Ann. Math. 12 (1990).",
        "A. Adler",
        "On the maps of SL2(R) and their kites",
    );
}

#[test]
fn a_title_that_is_only_partly_in_italics_is_whole() {
    check(
        "A. Adler, _On flatness of_ Bird’s kites and their strings, Ann. Kites 12 (1990).",
        "A. Adler",
        "On flatness of Bird’s kites and their strings",
    );
}

#[test]
fn names_are_known_in_every_order() {
    let title = "The colours of kites";
    for (names, authors) in [
        ("Adler, A. (1990).", "Adler, A."),
        (
            "Adler, A., Bird, B. C. and Cole, D. (1990a).",
            "Adler, A., Bird, B. C. and Cole, D.",
        ),
        ("ADLER, A. and BIRD, B. (1990).", "ADLER, A. and BIRD, B."),
        ("Adler, A., Bird, B.:", "Adler, A., Bird, B."),
        (
            "A. Adler, B. Bird, and C. Cole.",
            "A. Adler, B. Bird, and C. Cole",
        ),
        (
            "Anna Adler, Ben Bird, and Carl Cole.",
            "Anna Adler, Ben Bird, and Carl Cole",
        ),
        (
            "J.-P. van der Berg and Yu. Cole.",
            "J.-P. van der Berg and Yu. Cole",
        ),
        ("A. Li.", "A. Li"),
        ("Adler JW, Bird BC.", "Adler JW, Bird BC"),
        ("A. Adler. —", "A. Adler"),
        ("A. Adler,B. Bird:", "A. Adler, B. Bird"),
    ] {
        check(
            &format!("{names} {title}. Ann. Kites 12, 1–20."),
            authors,
            title,
        );
    }
}

#[test]
fn quotation_marks_hold_the_title_if_it_begins_with_them() {
    let (authors, title) = ("A. Adler", "Kites, strings, and knots");
    for entry in [
        "A. Adler, “Kites, strings, and knots,” Ann. Kites 12 (1990).",
        "A. Adler, ”Kites, strings, and knots,” Ann. Kites 12 (1990).",
        "A. Adler, ``Kites, strings, and knots,'' Ann. Kites 12 (1990).",
        "A. Adler, \\Kites, strings, and knots,\" Ann. Kites 12 (1990).",
        "A. Adler, „Kites, strings, and knots“, Ann. Kites 12 (1990).",
    ] {
        check(entry, authors, title);
    }
    check(
        "A. Adler. On the so-called “string” of a kite. Ann. Kites 12 (1990).",
        "A. Adler",
        "On the so-called “string” of a kite",
    );
}

#[test]
fn commas_end_a_title_only_where_commas_stand_between_the_parts() {
    check(
        "A. Adler, Kites, strings and knots, Kite Press, 1990.",
        "A. Adler",
        "Kites, strings and knots",
    );
    check(
        "Adler, A.: Kites in the North, Alaska and Norway. Ann. Kites 12, 1–20 (1990).",
        "Adler, A.",
        "Kites in the North, Alaska and Norway",
    );
    check(
        "A. Adler, Kites of the North, in “Wind and weather”, Kite Press, 1990.",
        "A. Adler",
        "Kites of the North",
    );
    check(
        "A. Adler. Kites and strings I. Ann. Kites 12 (1990).",
        "A. Adler",
        "Kites and strings I",
    );
    check(
        "A. Adler: What is a kite? Ann. Kites 12.",
        "A. Adler",
        "What is a kite?",
    );
    check(
        "A. Adler. Moduli of kites (2001). Preprint.",
        "A. Adler",
        "Moduli of kites",
    );
}

#[test]
fn a_line_stands_for_the_authors_before() {
    let before = "A. Before and B. Former";
    check(
        "[3] ———, _More kites_, Ann. Kites 13 (1991).",
        before,
        "More kites",
    );
    check(", More kites, Ann. Kites 13 (1991).", before, "More kites");
}

#[test]
fn in_doubt_there_is_no_title() {
    for (entry, authors) in [
        ("A. Adler, Private communication, June 2000.", "A. Adler"),
        (
            "A. Adler and B. Bird, in preparation.",
            "A. Adler and B. Bird",
        ),
        ("A. Adler, a note in preparation.", "A. Adler"),
        ("A. Adler (2000), in preparation.", "A. Adler"),
    ] {
        check(entry, authors, "");
    }
    // The address of the author after the last entry.
    let address = "A. Adler Department of Kites, University of the North, Tromsø";
    assert_eq!(cited(&letters_of(address), "", "").title, "");
    assert_eq!(cited(&[], "", ""), Cited::default());
    assert_eq!(cited(&letters_of("[12]"), "12", "").title, "");
}

#[test]
fn last_names_are_taken_from_every_form_of_names() {
    let names = |authors| surnames(authors, 3).join(" ");
    assert_eq!(names("J. Smith and A. B. Jones"), "Smith Jones");
    assert_eq!(
        names("Smith, J., Jones, A. B. and Lee, C."),
        "Smith Jones Lee"
    );
    assert_eq!(names("John Smith, Amy van der Berg"), "Smith Berg");
    assert_eq!(
        names("A. Adler, B. Bird, C. Cole, and D. Dale"),
        "Adler Bird Cole"
    );
    assert_eq!(names("A. Adler and B. Bird, eds"), "Adler Bird");
    assert_eq!(names("H.W.Lenstra, Jr"), "Lenstra");
    assert_eq!(names(""), "");
}

#[test]
fn initials_may_have_no_points_and_stand_behind_the_name() {
    let title = "The colours of kites";
    for (names, authors) in [
        ("T T Q Adler,", "T T Q Adler"),
        ("JW Adler, BC Bird,", "JW Adler, BC Bird"),
        ("Adler, A., Bird, B. C.,", "Adler, A., Bird, B. C."),
        (
            "Adler, A. and van der Berg, B.,",
            "Adler, A. and van der Berg, B.",
        ),
        ("J. d'Alembert,", "J. d'Alembert"),
        ("J. d’Alembert,", "J. d’Alembert"),
        ("H. A¸dler,", "H. A¸dler"),
        ("A. Adler & B. Bird,", "A. Adler & B. Bird"),
        ("A. Adler and B. Bird, eds.,", "A. Adler and B. Bird, eds"),
        ("A. Adler et al.,", "A. Adler et al"),
        ("A. Adler, B. Bird (2001)", "A. Adler, B. Bird"),
    ] {
        check(
            &format!("{names} {title}, Ann. Kites 12, 1–20."),
            authors,
            title,
        );
    }
}

#[test]
fn the_first_title_counts_where_there_are_several() {
    check(
        "A. Adler, _Kites_, Lecture Notes in Kites 12, _Kite Press_, 1990.",
        "A. Adler",
        "Kites",
    );
    check(
        "A. Adler, _Red kites_, Ann. Kites 12 (1990); _Blue kites_, Ann. Kites 13 (1991).",
        "A. Adler",
        "Red kites",
    );
    check(
        "A. Adler, “Red kites,” Ann. Kites 12 (1990); “Blue kites,” Ann. Kites 13 (1991).",
        "A. Adler",
        "Red kites",
    );
}

#[test]
fn quotation_marks_may_be_two_letters_and_apostrophes_are_none() {
    check(
        "A. Adler, ‘‘Kites, strings, and knots,’’ Ann. Kites 12 (1990).",
        "A. Adler",
        "Kites, strings, and knots",
    );
    check(
        "A. Adler, “Adler’s kite, and its strings,” Ann. Kites 12 (1990).",
        "A. Adler",
        "Adler’s kite, and its strings",
    );
    check(
        "A. Adler. Adler’s kite and Bird’s strings. Ann. Kites 12 (1990).",
        "A. Adler",
        "Adler’s kite and Bird’s strings",
    );
}

#[test]
fn a_line_may_be_followed_by_a_point() {
    let before = "A. Before and B. Former";
    check(
        "[3] ———. Kites in the North, Alaska. Ann. Kites 13.",
        before,
        "Kites in the North, Alaska",
    );
    check(
        "[3] ———, Kites in the North, Ann. Kites 13.",
        before,
        "Kites in the North",
    );
}
