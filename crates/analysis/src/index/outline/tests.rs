use super::super::tests::{index, page, sized, text};
use super::*;
use crate::Layout;
use crate::index::Rows;
use crate::text::TextLayer;

const FULL: &str = "We have a word here, and now more of them for a full line.";

/// The entries as "level title".
fn outline(pages: Vec<TextLayer>) -> Vec<String> {
    let items = index(pages).outline;
    let items = items.iter();
    items
        .map(|item| format!("{} {}", item.level, item.title))
        .collect()
}

/// A page on which each of these lines has space around it, and text below it.
fn headings(lines: &[&str]) -> TextLayer {
    let rows: Vec<&str> = lines
        .iter()
        .flat_map(|line| ["", *line, "", FULL])
        .collect();
    text(&rows)
}

fn number(text: &str) -> Vec<Count> {
    readings(text)[0].clone()
}

/// How many headings are missing between two numbers.
fn missing(before: &str, own: &str) -> Option<f32> {
    let own = readings(own);
    let steps = readings(before).into_iter().flat_map(|before| {
        let steps = own.iter().filter_map(move |own| step(&before, own));
        steps.map(|(missing, _)| missing).collect::<Vec<_>>()
    });
    steps.reduce(f32::min)
}

#[test]
fn numbers_have_to_go_on() {
    for (before, own) in [
        ("3.2", "3.3"),
        ("3.2", "4"),
        ("3.2", "3.2.1"),
        ("3.2.4", "3.3"),
        ("3.2.4", "4"),
        ("5", "A"),
        ("5.2", "A"),
        ("A", "A.1"),
        ("A.2", "B"),
        ("I", "II"),
        ("IV", "A"),
    ] {
        assert_eq!(missing(before, own), Some(0.0), "{before} {own}");
    }
    for (before, own, count) in [
        ("3", "5", 1.0),
        ("3.2", "3.5", 2.0),
        ("3", "3.2", 1.0),
        ("3.2", "4.1", 1.0),
        ("3.2", "4.3", 3.0),
        ("5", "B", 1.0),
        ("5", "A.1", 1.0),
    ] {
        assert_eq!(missing(before, own), Some(count), "{before} {own}");
    }
    for (before, own) in [
        ("3", "3"),
        ("3", "2"),
        ("3.2", "3.1"),
        ("3.2", "3"),
        ("B", "4"),
    ] {
        assert_eq!(missing(before, own), None, "{before} {own}");
    }
}

#[test]
fn letters_below_a_numeral_belong_to_it() {
    let (_, path) = step(&number("II"), &number("A")).unwrap_or_default();
    assert_eq!(path, [Count::Roman(2), Count::Letter(1)]);
    let (missing, path) = step(&path, &[Count::Letter(2)]).unwrap_or_default();
    assert_eq!((missing, path.len()), (0.0, 2));
    let (missing, path) = step(&path, &[Count::Roman(3)]).unwrap_or_default();
    assert_eq!((missing, path), (0.0, vec![Count::Roman(3)]));
}

#[test]
fn numerals_and_letters_are_read_in_every_way() {
    for (text, value) in [
        ("I", 1),
        ("IV", 4),
        ("IX", 9),
        ("XIV", 14),
        ("XL", 40),
        ("VIII", 8),
    ] {
        assert_eq!(roman(text), Some(value), "{text}");
    }
    assert_eq!(roman("A"), None);
    assert_eq!(
        readings("C"),
        [vec![Count::Letter(3)], vec![Count::Roman(100)]]
    );
    assert_eq!(readings("3.B"), [vec![Count::Number(3), Count::Letter(2)]]);
    assert_eq!(
        readings("SM2.1"),
        [vec![Count::Number(2), Count::Number(1)]]
    );
    assert_eq!(readings("B2"), [vec![Count::Letter(2), Count::Number(2)]]);
}

#[test]
fn sections_and_what_is_below_them_are_listed() {
    let found = outline(vec![
        headings(&["*1 Introduction|", "*1.1 Red kites|", "*1.2 Blue kites|"]),
        headings(&[
            "*2 Strings|",
            "*2.1 Short ones|",
            "*2.1.1 Silk|",
            "*References|",
        ]),
    ]);
    let expected = [
        "0 1 Introduction",
        "1 1.1 Red kites",
        "1 1.2 Blue kites",
        "0 2 Strings",
        "1 2.1 Short ones",
        "2 2.1.1 Silk",
        "0 References",
    ];
    assert_eq!(found, expected);
}

#[test]
fn an_entry_leads_to_the_line_of_its_heading() {
    let found = index(vec![
        headings(&["*1 Introduction|"]),
        headings(&["*2 Strings|", "*3 Knots|"]),
    ]);
    let places: Vec<(usize, f32)> = found
        .outline
        .iter()
        .filter_map(|item| match &item.target {
            Some(Target::Page(to)) => Some((to.page, to.point?.y)),
            _ => None,
        })
        .collect();
    // Two points above the line, as a link of a PDF leads.
    assert_eq!(places, [(0, 70.0), (1, 70.0), (1, 118.0)]);
}

#[test]
fn a_title_ends_where_the_text_goes_on() {
    let found = outline(vec![
        headings(&["*1 Kites|"]),
        headings(&[
            "*1.1. Red kites.| For each of them we have a word.",
            "*1.2. Kites in| $G|(2,$k|). For each of them we have a word.",
            "*1.3. Proof of Theorem 2.1.| We have a word, and more.",
            "*1.4.| PU(2) *kites.| For each of them we have a word.",
            "*1.5. The group| Iso(U). For each of them we have a",
            "*1.6. Blue kites.| We do as in the lines before it",
        ]),
        headings(&["*2 Strings|"]),
    ]);
    let expected = [
        "0 1 Kites",
        "1 1.1 Red kites",
        "1 1.2 Kites in G(2,k)",
        "1 1.3 Proof of Theorem 2.1",
        "1 1.4 PU(2) kites",
        "1 1.5 The group Iso(U)",
        "1 1.6 Blue kites",
        "0 2 Strings",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_title_may_have_two_lines() {
    let first = page(&[
        (FULL, 50.0, 60.0),
        (
            "*1 The time that a kite needs to rise when it is held by|",
            50.0,
            90.0,
        ),
        ("*a string|", 60.0, 102.0),
        (FULL, 50.0, 130.0),
        (FULL, 50.0, 142.0),
        // The break is where the author wanted it.
        ("*2 One question and|", 50.0, 180.0),
        ("*many answers|", 60.0, 192.0),
        (FULL, 50.0, 220.0),
        ("*3 Knots|", 50.0, 250.0),
        // Something else, at the left side.
        ("*Remarks on them|", 50.0, 262.0),
        (FULL, 50.0, 290.0),
        ("*4 A divided ti-|", 50.0, 320.0),
        ("*tle|", 60.0, 332.0),
        (FULL, 50.0, 360.0),
    ]);
    let found = outline(vec![first]);
    let expected = [
        "0 1 The time that a kite needs to rise when it is held by a string",
        "0 2 One question and many answers",
        "0 3 Knots",
        "0 4 A divided title",
    ];
    assert_eq!(found, expected);
}

/// They begin anew in each section, and are no list: those are not strong.
#[test]
fn letters_stand_below_the_numbers() {
    let found = outline(vec![
        headings(&[
            "*1) Kites|",
            "*a) Red ones|",
            "*b) Blue ones|",
            "*b.1) Silk|",
        ]),
        headings(&[
            "*2) Strings|",
            "*a) Short ones|",
            "a) We have a word",
            "*b) Long ones|",
        ]),
    ]);
    let expected = [
        "0 1 Kites",
        "1 a) Red ones",
        "1 b) Blue ones",
        "2 b.1) Silk",
        "0 2 Strings",
        "1 a) Short ones",
        "1 b) Long ones",
    ];
    assert_eq!(found, expected);
}

/// The title, the authors, their addresses, the abstract and statements are none.
#[test]
fn what_is_no_heading_is_not_listed() {
    let found = outline(vec![
        page(&[
            ("*KITES AND STRINGS|", 150.0, 60.0),
            ("*A. Flyer|", 170.0, 90.0),
            ("*B. Runner|", 170.0, 105.0),
            ("*Department of Kites|", 150.0, 120.0),
            ("*Abstract|", 170.0, 150.0),
            (FULL, 50.0, 170.0),
            ("*1 Introduction|", 50.0, 200.0),
            (FULL, 50.0, 220.0),
            (
                "*Theorem 1.| _All of the kites that fly are red ones.|",
                50.0,
                250.0,
            ),
            (
                "*The duality.| _All of the kites that fly are red ones.|",
                50.0,
                280.0,
            ),
            (
                "*Step 1.| We have a word here, and now more of them.",
                50.0,
                310.0,
            ),
            ("*Figure 1.| A kite", 50.0, 340.0),
            (FULL, 50.0, 370.0),
        ]),
        headings(&["*2 Strings|", "*3 Knots|", "*References|"]),
    ]);
    let expected = [
        "0 1 Introduction",
        "0 2 Strings",
        "0 3 Knots",
        "0 References",
    ];
    assert_eq!(found, expected);
}

/// Lists begin with 1 again and again, also in statements.
#[test]
fn parts_of_lists_are_no_sections() {
    let found = outline(vec![
        headings(&[
            "*1 Introduction|",
            "1. If the wind is strong, then the kite rises.",
            "2. If it is weak, then the kite does not rise.",
            "3. Nothing is known in all of the other cases.",
        ]),
        headings(&[
            "*2 Strings|",
            "_3. Every kite that is red rises before the others.|",
            "_4. Every kite that is blue rises after the others.|",
            "_5. Every kite that is green does not rise at all.|",
        ]),
        headings(&["*3 Knots|"]),
    ]);
    assert_eq!(found, ["0 1 Introduction", "0 2 Strings", "0 3 Knots"]);
}

/// "2.2" alone says nothing. "2.3 Notation" does, between two titles.
#[test]
fn paragraphs_and_results_with_a_number_are_not_listed() {
    let found = outline(vec![
        headings(&[
            "*1 Kites|",
            "*2 Strings|",
            "*2.1. Red ones.| We have a word here.",
        ]),
        headings(&[
            "*2.2. Notation.| We have a word here, and more.",
            "*2.3. Blue ones.| We have a word here, and more.",
            "*2.4.| We have a word here, and now more of them here.",
            "*2.5. Example.| We have a word here, and now more.",
            "*2.6. Theorem.| _All of the kites that fly are red.|",
            "*3 Examples|",
        ]),
    ]);
    let expected = [
        "0 1 Kites",
        "0 2 Strings",
        "1 2.1 Red ones",
        "1 2.2 Notation",
        "1 2.3 Blue ones",
        "0 3 Examples",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_table_of_contents_confirms_and_is_not_listed() {
    let contents = text(&[
        "*Contents|",
        "",
        "1 Introduction . . . . . . . . . . . . . . . . . . . . 2",
        "2 Kites and how they are made . . . . . . . . . . . . 2",
        "3 Strings . . . . . . . . . . . . . . . . . . . . . . 3",
        "4 Knots . . . . . . . . . . . . . . . . . . . . . . . 3",
        "",
        FULL,
    ]);
    // Set like the text, and known only from there.
    let found = outline(vec![
        contents,
        headings(&["1 Introduction", "2 Kites and how they are made"]),
        headings(&["3 Strings", "4 Knots"]),
    ]);
    let expected = [
        "0 1 Introduction",
        "0 2 Kites and how they are made",
        "0 3 Strings",
        "0 4 Knots",
    ];
    assert_eq!(found, expected);
}

#[test]
fn headings_without_numbers_get_their_level_from_their_look() {
    let found = outline(vec![
        page(&[
            ("*INTRODUCTION|", 165.0, 60.0),
            (FULL, 50.0, 90.0),
            ("*Red kites|", 50.0, 130.0),
            (FULL, 50.0, 150.0),
            ("*Blue kites|", 50.0, 190.0),
            (FULL, 50.0, 210.0),
        ]),
        page(&[
            (FULL, 50.0, 60.0),
            ("*STRINGS AND KNOTS|", 155.0, 100.0),
            (FULL, 50.0, 130.0),
            ("*Short strings|", 50.0, 170.0),
            (FULL, 50.0, 190.0),
            ("*REFERENCES|", 170.0, 230.0),
        ]),
    ]);
    let expected = [
        "0 INTRODUCTION",
        "1 Red kites",
        "1 Blue kites",
        "0 STRINGS AND KNOTS",
        "1 Short strings",
        "0 REFERENCES",
    ];
    assert_eq!(found, expected);
}

#[test]
fn parts_stand_above_sections_that_begin_anew() {
    let found = outline(vec![
        headings(&["*Part I. Kites|", "*1 Red ones|", "*2 Blue ones|"]),
        headings(&["*Part II. Strings|", "*1 Short ones|", "*2 Long ones|"]),
        headings(&["*Appendix A. Knots|"]),
    ]);
    let expected = [
        "0 Part I Kites",
        "1 1 Red ones",
        "1 2 Blue ones",
        "0 Part II Strings",
        "1 1 Short ones",
        "1 2 Long ones",
        "1 Appendix A Knots",
    ];
    assert_eq!(found, expected);
}

/// A wrong outline is worse than none.
#[test]
fn nothing_is_shown_where_the_headings_do_not_fit_together() {
    assert!(outline(vec![headings(&["*1 Introduction|"])]).is_empty());
    assert!(outline(vec![headings(&["*Introduction|", "*References|"])]).is_empty());
    let gaps = ["*2 Kites|", "*7 Strings|", "*9 Knots|"];
    assert!(outline(vec![headings(&gaps)]).is_empty());
    assert!(outline(vec![text(&[FULL; 20])]).is_empty());
    assert!(outline(Vec::new()).is_empty());
}

/// "Section 2.1" leads to a subsection whose title was not found by its own line, and titles in the
/// index end where the text goes on.
#[test]
fn the_sections_of_the_index_gain_from_it() {
    let found = index(vec![
        headings(&["*1 Kites|", "*2 Strings|"]),
        headings(&[
            "*2.1.| PU(2) *strings.| For each of them we have a word.",
            "*2.2. Silk.| We come back to Section 2.1 and more.",
            "*3 Knots|",
        ]),
    ]);
    let sections: Vec<(&str, &str)> = found
        .things
        .iter()
        .map(|thing| (thing.label.as_str(), thing.title.as_str()))
        .collect();
    let expected = [
        ("1", "Kites"),
        ("2", "Strings"),
        ("2.1", "PU(2) strings"),
        ("2.2", "Silk"),
        ("3", "Knots"),
    ];
    assert_eq!(sections, expected);
    let mention = found.mentions.iter().find(|m| m.text == "Section 2.1");
    assert_eq!(
        mention.and_then(|m| m.aim.clone()),
        Some(frakreader_model::Aim::Thing(2))
    );
}

/// The title of a chapter is not the running head that repeats it.
#[test]
fn a_running_head_does_not_take_its_title_away() {
    let head = |title: &'static str| {
        page(&[
            (title, 50.0, 20.0),
            (FULL, 50.0, 60.0),
            (FULL, 50.0, 72.0),
            (FULL, 50.0, 84.0),
        ])
    };
    let mut pages = vec![headings(&["*1 Kites|"]), headings(&["*2 Strings|"])];
    pages.extend([(); 5].map(|()| head("2 STRINGS")));
    pages.push(headings(&["*3 Knots|"]));
    assert_eq!(outline(pages), ["0 1 Kites", "0 2 Strings", "0 3 Knots"]);
}

/// A line that is set like the text, in the middle of it.
fn line(label: &str, title: &str) -> Line {
    Line {
        place: Place {
            page: 3,
            column: 0,
            area: frakreader_model::Rect::default(),
        },
        label: label.into(),
        before: label.into(),
        title: title.into(),
        look: Look {
            style: Style::Roman,
            capitals: false,
            size: 0,
            centred: false,
            runs_in: false,
        },
        is_part: false,
        is_appendix: false,
        known: None,
        space: 1.0,
        listed: false,
        is_result: false,
        is_statement: false,
        at: 0,
        faint: None,
    }
}

/// What speaks for a heading, each compared with the same line without it.
#[test]
fn each_witness_counts() {
    let with = |change: &dyn Fn(&mut Line)| {
        let mut own = line("3.1", "Red kites");
        change(&mut own);
        weight(&own)
    };
    let plain = with(&|_| ());
    assert!(plain > 0.0 && plain < 0.5, "{plain}");
    let styled = |style| with(&move |line: &mut Line| line.look.style = style);
    let (bold, italic) = (styled(Style::Bold), styled(Style::Italic));
    assert!(bold > italic && italic > plain);
    assert_eq!(styled(Style::Caps), bold);
    for (name, more) in [
        ("capitals", with(&|line| line.look.capitals = true)),
        ("large", with(&|line| line.look.size = 2)),
        ("known", with(&|line| line.known = Some(Known::Usual))),
        ("appendix", with(&|line| line.is_appendix = true)),
        ("part", with(&|line| line.is_part = true)),
    ] {
        assert!((more - plain - 1.0).abs() < 0.01, "{name}: {more}");
    }
    assert!(with(&|line| line.look.centred = true) > plain);
    assert_eq!(with(&|line| line.look.size = 1), plain);
    // Bold is a witness already, whether in capitals or not.
    let loud = with(&|line| (line.look.style, line.look.capitals) = (Style::Bold, true));
    assert_eq!(loud, bold);
    for (name, less) in [
        ("text goes on", with(&|line| line.look.runs_in = true)),
        ("no space", with(&|line| line.space = 0.2)),
        (
            "small letter",
            with(&|line| line.title = "red kites".into()),
        ),
        ("a sentence", with(&|line| line.title = "Red kites,".into())),
        ("long", with(&|line| line.title = "Kites ".repeat(21))),
    ] {
        assert!(less < plain - 0.3, "{name}: {less}");
    }
    assert_eq!(with(&|line| line.space = 0.25), plain);
    assert_eq!(with(&|line| line.title = "Kites".repeat(24)), plain);
    // Not centred, if the text goes on.
    let both = with(&|line| (line.look.centred, line.look.runs_in) = (true, true));
    assert_eq!(both, with(&|line| line.look.runs_in = true));
    // "3. If x is" in a theorem.
    let mut part = line("3", "If it is red");
    part.look.style = Style::Italic;
    assert!(weight(&part) < 0.0);
    // The table of contents is the best witness, and a number alone says nearly nothing.
    assert!(with(&|line| line.listed = true) > bold + 1.0);
    let nothing = with(&|line| line.title.clear());
    assert!(nothing > 0.0 && nothing < plain);
    assert_eq!(with(&|line| line.is_result = true), nothing);
}

#[test]
fn a_look_belongs_to_the_level_that_has_it() {
    let look = |style, runs_in| Look {
        style,
        runs_in,
        ..line("", "").look
    };
    let (bold, runs) = (look(Style::Bold, false), look(Style::Bold, true));
    let italic = look(Style::Italic, false);
    let mut looks = Looks::default();
    looks.add(0, bold, 3.0);
    looks.add(2, italic, 1.0);
    looks.add(2, runs, 3.0);
    assert_eq!(looks.share(0, &bold), Some(1.0));
    assert_eq!(looks.share(2, &italic), Some(0.25));
    assert_eq!((looks.share(1, &bold), looks.share(9, &bold)), (None, None));
    assert_eq!((looks.level(&bold), looks.level(&runs)), (Some(0), Some(2)));
    assert_eq!(
        looks.level(&italic),
        None,
        "most of that level look otherwise"
    );
    let large = Look { size: 2, ..bold };
    assert!(!is_alike(&bold, &large) && is_alike(&bold, &Look { size: 1, ..bold }));
    let capitals = Look {
        capitals: true,
        ..bold
    };
    assert!(!is_alike(&bold, &capitals));
    let caps = look(Style::Caps, false);
    let loud = Look {
        capitals: true,
        ..caps
    };
    assert!(is_alike(&caps, &loud));
}

/// The authors stand above the abstract. An appendix never does.
#[test]
fn letters_above_the_abstract_are_names() {
    let mut abstracts = line("", "Abstract");
    abstracts.known = Some(Known::LeftOut);
    abstracts.place.page = 0;
    let mut lines = vec![
        line("A", "Flyer"),
        line("B", "Runner"),
        line("I", "Kites"),
        abstracts,
        line("A", "Knots"),
    ];
    drop_authors(&mut lines);
    let titles: Vec<&str> = lines.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(titles, ["Kites", "Abstract", "Knots"]);
}

#[test]
fn of_two_lines_that_are_the_same_the_second_one_counts() {
    let mut lines = vec![
        line("1", "Kites"),
        line("2", "Strings"),
        line("1", "KITES"),
        line("2", "Other strings"),
        line("", "Kites"),
        line("", "Kites"),
        line("3", ""),
        line("3", ""),
    ];
    drop_first_of_two(&mut lines);
    let titles: Vec<&str> = lines.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Strings",
            "KITES",
            "Other strings",
            "Kites",
            "Kites",
            "",
            ""
        ]
    );
}

fn styled(style: Style, label: &str, title: &str) -> Line {
    let mut line = line(label, title);
    line.look.style = style;
    line
}

fn bold(label: &str, title: &str) -> Line {
    styled(Style::Bold, label, title)
}

fn known(title: &str, known: Known) -> Line {
    let mut line = bold("", title);
    line.known = Some(known);
    line
}

/// The labels of the lines that make the numbering.
fn numbering(lines: &[Line], looks: Option<&Looks>) -> Vec<String> {
    let found = chain(lines, looks);
    found
        .iter()
        .map(|own| lines[own.line].label.clone())
        .collect()
}

/// The outline of a paper with these lines.
fn decided(lines: Vec<Line>) -> Vec<String> {
    let found = Headings {
        lines,
        ..Headings::default()
    }
    .finish();
    let (items, _) = found.unwrap_or_default();
    let title = |item: &OutlineItem| format!("{} {}", item.level, item.title);
    items.iter().map(title).collect()
}

#[test]
fn the_more_is_missing_the_less_a_number_goes_on() {
    let paper = |labels: &[&str]| -> Vec<String> {
        let lines: Vec<Line> = labels.iter().map(|label| bold(label, "Kites")).collect();
        numbering(&lines, None)
    };
    // Below a section more may be missing than among the sections.
    assert_eq!(paper(&["1", "1.1", "1.8"]), ["1", "1.1", "1.8"]);
    assert_eq!(paper(&["1", "2", "4"]), ["1", "2", "4"]);
    assert_eq!(paper(&["1", "2", "8"]), ["1", "2"]);
    // A long gap in bold letters is worse than the next number in plain ones.
    let lines = [
        bold("1", "Kites"),
        bold("2", "Knots"),
        bold("9", "Mice"),
        line("3", "Strings"),
    ];
    assert_eq!(numbering(&lines, None), ["1", "2", "3"]);
    for (label, count) in [("1", 0.0), ("1.1", 1.0), ("3.2", 4.0), ("A", 0.0)] {
        assert_eq!(missing_before(&number(label)), count, "{label}");
    }
    // One number alone is none, also with others that have no title.
    assert!(paper(&["1"]).is_empty());
    assert!(numbering(&[bold("1", "Kites"), bold("2", "")], None).is_empty());
}

#[test]
fn a_number_that_looks_unlike_its_level_does_not_go_on() {
    let bold_look = bold("", "").look;
    let plain_look = line("", "").look;
    let of = |shares: [(Look, f32); 2]| {
        let mut looks = Looks::default();
        for (look, weight) in shares {
            looks.add(0, look, weight);
        }
        looks
    };
    let with = |last: Line, looks: &Looks| {
        let lines = [bold("1", "Kites"), bold("2", "Knots"), last];
        numbering(&lines, Some(looks)).len() == 3
    };
    let strings = || line("3", "Strings");
    let all_bold = of([(bold_look, 1.0), (bold_look, 1.0)]);
    assert!(!with(strings(), &all_bold));
    assert!(with(bold("3", "Strings"), &all_bold));
    // One in four looks like this.
    assert!(with(strings(), &of([(bold_look, 3.0), (plain_look, 1.0)])));
    // With two in five a section may be missing before it.
    let two = of([(bold_look, 3.0), (plain_look, 2.0)]);
    assert!(with(line("4", "Strings"), &two));
    assert!(!with(line("4", "Strings"), &all_bold));
    // What the contents list, and what is no title at all, need not look like the others.
    for change in [
        |line: &mut Line| line.listed = true,
        |line: &mut Line| line.is_result = true,
        |line: &mut Line| line.title.clear(),
    ] {
        let mut own = strings();
        change(&mut own);
        assert!(with(own, &all_bold));
    }
    // Each level has its own look.
    let mut looks = of([(bold_look, 1.0), (bold_look, 1.0)]);
    looks.add(1, styled(Style::Italic, "", "").look, 1.0);
    let lines = [bold("1", "Kites"), line("1.1", "Red"), bold("2", "Knots")];
    assert_eq!(numbering(&lines, Some(&looks)), ["1", "2"]);
    // The first chain gives the looks for the next one.
    let found = decided(vec![
        bold("1", "Kites"),
        bold("2", "Knots"),
        bold("3", "Strings"),
        line("4", "If it is red"),
    ]);
    assert_eq!(found, ["0 1 Kites", "0 2 Knots", "0 3 Strings"]);
}

#[test]
fn small_letters_count_too() {
    assert_eq!(readings("a"), [vec![Count::Small(1)]]);
    assert_eq!(readings("c"), [vec![Count::Small(3)]]);
    assert!(readings("").is_empty());
    let labels = ["1", "2", "a", "a.1", "a.2", "b", "3"];
    let lines: Vec<Line> = labels.iter().map(|label| bold(label, "Kites")).collect();
    let paths: Vec<usize> = chain(&lines, None)
        .iter()
        .map(|own| own.path.len())
        .collect();
    assert_eq!(paths, [1, 1, 2, 3, 3, 2, 1]);
}

#[test]
fn what_stands_before_the_abstract_and_after_the_references_is_left_out() {
    let mut abstracts = known("Abstract", Known::LeftOut);
    abstracts.place.page = 0;
    let mut listed = bold("", "Tables of kites");
    listed.listed = true;
    let found = decided(vec![
        bold("", "On kites"),
        abstracts,
        bold("", "Red kites"),
        bold("", "Blue kites"),
        known("Remarks", Known::LeftOut),
        known("References", Known::Usual),
        bold("", "Department of Kites"),
        listed,
        known("Acknowledgements", Known::Usual),
    ]);
    let expected = [
        "0 Red kites",
        "0 Blue kites",
        "0 References",
        "0 Tables of kites",
        "0 Acknowledgements",
    ];
    assert_eq!(found, expected);
    // Without an abstract the introduction is the first one, or a number.
    let found = decided(vec![
        bold("", "On kites"),
        known("Introduction", Known::Introduction),
        bold("1", "Red kites"),
        bold("2", "Blue kites"),
    ]);
    let expected = ["0 Introduction", "0 1 Red kites", "0 2 Blue kites"];
    assert_eq!(found, expected);
}

#[test]
fn a_heading_without_a_number_needs_a_look_of_its_own() {
    let paper = |change: &dyn Fn(&mut Line)| {
        let mut lines = vec![bold("1", "Kites")];
        for title in ["Red", "Blue", "Green"] {
            let mut own = line("", title);
            change(&mut own);
            lines.push(own);
        }
        lines.push(bold("2", "Knots"));
        decided(lines)
            .into_iter()
            .skip(1)
            .take_while(|own| own != "0 2 Knots")
            .collect::<Vec<_>>()
    };
    let below = ["1 Red", "1 Blue", "1 Green"];
    assert!(paper(&|_| ()).is_empty(), "set like the text");
    assert!(paper(&|line| line.look.style = Style::Italic).is_empty());
    assert!(paper(&|line| line.look.size = 1).is_empty());
    assert_eq!(paper(&|line| line.look.size = 2), below);
    assert_eq!(paper(&|line| line.look.capitals = true), below);
    assert_eq!(paper(&|line| line.look.style = Style::Caps), below);
    // Those that look like a section are on its level.
    let level = paper(&|line| line.look.style = Style::Bold);
    assert_eq!(level, ["0 Red", "0 Blue", "0 Green"]);
    // Some space above is needed, and more where the text goes on.
    let tight = |space: f32, runs_in: bool| {
        paper(&move |line| {
            line.look.size = 2;
            (line.look.runs_in, line.space) = (runs_in, space);
        })
    };
    assert_eq!(tight(0.3, false), below);
    assert!(tight(0.29, false).is_empty());
    assert_eq!(tight(0.41, true), below);
    assert!(tight(0.4, true).is_empty());
}

#[test]
fn a_look_that_is_there_once_or_twice_is_none() {
    let paper = |count: usize, runs_in: bool| {
        let mut lines = vec![bold("1", "Kites")];
        for _ in 0..count {
            let mut own = line("", "Red");
            (own.look.size, own.look.runs_in) = (2, runs_in);
            // Centred or not is the same look.
            own.look.centred = lines.len() == 1 && !runs_in;
            lines.push(own);
        }
        lines.push(bold("2", "Knots"));
        decided(lines).len() - 2
    };
    assert_eq!((paper(1, false), paper(2, false)), (0, 2));
    assert_eq!((paper(2, true), paper(3, true)), (0, 3));
}

#[test]
fn where_sections_are_missing_nothing_is_shown() {
    let paper = |labels: &[&str]| {
        let mut lines: Vec<Line> = labels.iter().map(|label| bold(label, "Kites")).collect();
        // So that the numbers go on in spite of the gap.
        lines.iter_mut().for_each(|line| line.listed = true);
        decided(lines).len()
    };
    assert_eq!(paper(&["1", "2", "3"]), 3);
    assert_eq!(paper(&["1", "3"]), 2, "two of three");
    assert_eq!(paper(&["1", "4"]), 0, "two of four");
    assert_eq!(paper(&["1", "1.1", "1.2", "4"]), 0);
    // Two headings beside the references are the least.
    let usual = || known("References", Known::Usual);
    assert!(decided(vec![known("Introduction", Known::Introduction), usual()]).is_empty());
    let mut own = vec![known("Introduction", Known::Introduction)];
    own.extend([bold("", "Kites"), usual()]);
    assert_eq!(decided(own).len(), 3);
}

#[test]
fn only_references_are_references() {
    for title in ["References", "Bibliography", "Literatur", "Works cited"] {
        assert!(is_references(&line("", title)), "{title}");
    }
    assert!(!is_references(&line("", "Acknowledgements")));
}

#[test]
fn numbers_may_begin_anew() {
    let paper = |labels: &[&str]| {
        let lines: Vec<Line> = labels
            .iter()
            .map(|label| {
                let mut own = bold(label, "Kites");
                own.is_part = label.len() > 3;
                own
            })
            .collect();
        numbering(&lines, None)
    };
    // In a supplement after a long paper, but only with the first number.
    let all = ["1", "2", "3", "1", "2", "3"];
    assert_eq!(paper(&all), all);
    assert_eq!(paper(&["1", "2", "3", "2", "4"]), ["1", "2", "3", "4"]);
    // In a new part after any.
    assert_eq!(paper(&["VIII", "1", "XIII", "1", "2"]), ["1", "1", "2"]);
    assert_eq!(paper(&["1", "1", "2"]), ["1", "2"]);
    // A number without a title begins nothing.
    let mut lines: Vec<Line> = all.iter().map(|label| bold(label, "Kites")).collect();
    lines[3].title.clear();
    lines.truncate(4);
    assert_eq!(numbering(&lines, None), ["1", "2", "3"]);
}

#[test]
fn what_is_at_the_edge_of_a_page_is_dropped() {
    let mut own = Headings {
        lines: vec![bold("1", "Kites"), bold("2", "Knots"), bold("3", "Mice")],
        ..Headings::default()
    };
    own.lines[1].place.page = 9;
    own.retain(|place| place.page != 9);
    let labels: Vec<&str> = own.lines.iter().map(|line| line.label.as_str()).collect();
    assert_eq!(labels, ["1", "3"]);
}

#[test]
fn an_abstract_stands_on_the_first_two_pages() {
    for (page, left) in [(1, 1), (2, 2)] {
        let mut abstracts = known("Abstract", Known::LeftOut);
        abstracts.place.page = page;
        let mut lines = vec![line("A", "Flyer"), abstracts];
        drop_authors(&mut lines);
        assert_eq!(lines.len(), left, "{page}");
    }
}

#[test]
fn the_introduction_shows_what_sections_look_like_where_there_are_no_numbers() {
    let set = |line: &mut Line, look: usize| match look {
        0 => line.look.style = Style::Bold,
        1 => line.look.capitals = true,
        _ => line.look.size = 3,
    };
    for look in 0..3 {
        let mut lines = vec![
            known("Introduction", Known::Introduction),
            line("", "Kites"),
            line("", "Knots"),
        ];
        lines[0].look.style = Style::Roman;
        lines.iter_mut().for_each(|line| set(line, look));
        assert_eq!(decided(lines), ["0 Introduction", "0 Kites", "0 Knots"]);
        // With numbers these show it, and what looks otherwise is below them.
        let mut lines = vec![
            line("1", "Kites"),
            line("", "Red"),
            line("", "Blue"),
            line("2", "Knots"),
            known("Acknowledgements", Known::Usual),
        ];
        lines[4].look.style = Style::Roman;
        lines[0].look.style = Style::Caps;
        lines[3].look.style = Style::Caps;
        if look == 0 {
            continue;
        }
        for at in [1, 2, 4] {
            set(&mut lines[at], look);
        }
        let below = ["0 1 Kites", "1 Red", "1 Blue", "0 2 Knots"];
        assert_eq!(decided(lines)[..4], below, "{look}");
    }
}

/// Nothing in these fonts says that a line is a heading. Its number is missing between others.
#[test]
fn a_number_that_is_missing_is_looked_for_again() {
    let gap = |second: &[&str]| {
        let rows = [
            &["", FULL, FULL, FULL, "", ""],
            second,
            &["", "", FULL, FULL],
        ]
        .concat();
        outline(vec![
            headings(&["*1 Kites|"]),
            text(&rows),
            headings(&["*3 Knots|", "*4 Mice|"]),
        ])
    };
    let with = |title: &str| {
        vec![
            "0 1 Kites".to_owned(),
            title.into(),
            "0 3 Knots".into(),
            "0 4 Mice".into(),
        ]
    };
    assert_eq!(
        gap(&["2 Red strings and their colours"]),
        with("0 2 Red strings and their colours")
    );
    // Its second line stands below the first word, and not below the number.
    let long = gap(&[
        "2    Red strings and all of their colours: the ones with a wo",
        "     rd that goes on",
    ]);
    assert_eq!(
        long,
        with("0 2 Red strings and all of their colours: the ones with a wo rd that goes on")
    );
    // A sentence is none, and neither is a part of a list.
    let without = ["0 1 Kites", "0 3 Knots", "0 4 Mice"];
    assert_eq!(
        gap(&[
            "2 of them are red, and now more of them here for a full line.",
            FULL
        ]),
        without
    );
    assert_eq!(
        gap(&["2. Red ones are kites. We have a word, and more,"]),
        without
    );
}

/// What only would come next has to look like the others. "3 Red knots" may be a part of a list.
#[test]
fn a_number_that_would_come_next_has_to_look_like_a_heading() {
    let last = |own: [&str; 2], rows: &[&str]| {
        outline(vec![
            headings(&own),
            text(&[&[FULL, FULL, "", ""], rows, &["", "", FULL, FULL]].concat()),
        ])
    };
    let whole = ["0 1 Kites", "0 2 Strings", "0 3 Red knots"];
    let plain = ["1 Kites", "2 Strings"];
    assert_eq!(last(plain, &["3 Red knots"]), whole);
    let list = [FULL, "3 Red knots", FULL];
    assert_eq!(last(plain, &list), whole[..2]);
    assert_eq!(
        last(["*1 Kites|", "*2 Strings|"], &["3 Red knots"]),
        whole[..2]
    );
}

#[test]
fn what_the_contents_list_is_looked_for_again() {
    let contents = text(&[
        "*Contents|",
        "",
        "1 Introduction . . . . . . . . . . . . . . . . . . . . 2",
        "2 Kites and how they are made . . . . . . . . . . . . 2",
        "3 Strings . . . . . . . . . . . . . . . . . . . . . . 3",
        "4 Knots . . . . . . . . . . . . . . . . . . . . . . . 3",
    ]);
    // Neither the space around it nor its font says anything.
    let page = text(&[
        "*1 Introduction|",
        "",
        FULL,
        "2 Kites and how they are made",
        FULL,
        FULL,
        "",
        "*3 Strings|",
        "",
        FULL,
        "4 Knots",
        FULL,
    ]);
    let expected = [
        "0 1 Introduction",
        "0 2 Kites and how they are made",
        "0 3 Strings",
        "0 4 Knots",
    ];
    assert_eq!(outline(vec![contents, page]), expected);
}

/// Of a title in several fonts nothing is lost if it stands alone in its line.
#[test]
fn a_line_that_stands_alone_is_a_whole_title() {
    let found = outline(vec![headings(&[
        "*1 Proofs of Theorems| 3, 5 and 9 with words",
        "*2 Strings|",
        "*2.1. Red ones.| We have a word here.",
    ])]);
    let expected = [
        "0 1 Proofs of Theorems 3, 5 and 9 with words",
        "0 2 Strings",
        "1 2.1 Red ones",
    ];
    assert_eq!(found, expected);
}

/// "2.1 Kites that fly" is a title although its font is that of the text, where the others of its
/// level are set like this, too.
#[test]
fn plain_titles_below_sections_are_whole() {
    let found = outline(vec![
        headings(&[
            "*1 Kites|",
            "1.1 Red kites that fly",
            "1.2 Blue kites that _do| not",
        ]),
        headings(&["*2 Strings|"]),
    ]);
    let expected = [
        "0 1 Kites",
        "1 1.1 Red kites that fly",
        "1 1.2 Blue kites that do not",
        "0 2 Strings",
    ];
    assert_eq!(found, expected);
}

#[test]
fn a_title_may_be_a_formula_or_capitals_with_formulas() {
    let found = outline(vec![
        text(&["*I. KITES|", "", FULL, "", "*A. Red kites|", "", FULL, FULL]),
        page(&[
            (FULL, 50.0, 60.0),
            (FULL, 50.0, 72.0),
            ("_1.| $x = 0|", 175.0, 104.0),
            (FULL, 50.0, 136.0),
            (FULL, 50.0, 148.0),
            ("_2.| $x < 0|", 175.0, 180.0),
            (FULL, 50.0, 212.0),
        ]),
        headings(&[
            "*II. STRINGS|",
            "APPENDIX. KITES IN $g| FOR $g = D|(2,1), $F|(4) AND $G|(3)",
        ]),
    ]);
    let expected = [
        "0 I KITES",
        "1 A Red kites",
        "2 1 x = 0",
        "2 2 x < 0",
        "0 II STRINGS",
        "0 APPENDIX. KITES IN g FOR g = D(2,1), F(4) AND G(3)",
    ];
    assert_eq!(found, expected);
}

/// The number of the page after the title of the section, at the top of one page only.
#[test]
fn a_running_head_with_the_number_of_its_page_is_no_heading() {
    let head = page(&[
        ("2 RED STRINGS 3", 50.0, 60.0),
        (FULL, 50.0, 84.0),
        (FULL, 50.0, 96.0),
        ("*2 Red strings|", 50.0, 130.0),
        (FULL, 50.0, 160.0),
    ]);
    let found = outline(vec![
        headings(&["*1 Kites|"]),
        text(&[FULL, FULL]),
        head,
        headings(&["*3 Knots|"]),
    ]);
    assert_eq!(found, ["0 1 Kites", "0 2 Red strings", "0 3 Knots"]);
    let chapter = |number: &'static str, title: &'static str| {
        page(&[
            (number, 180.0, 60.0),
            (title, 185.0, 80.0),
            (FULL, 50.0, 110.0),
            (FULL, 50.0, 122.0),
        ])
    };
    let found = outline(vec![
        chapter("*Chapter 1|", "*Kites|"),
        chapter("*Chapter 2|", "*Knots|"),
    ]);
    assert_eq!(found, ["0 Chapter 1 Kites", "0 Chapter 2 Knots"]);
}

/// "Contents" lists the bibliography, and headings follow on it.
#[test]
fn headings_stand_before_the_last_bibliography() {
    let first = text(&["*Contents|", "", "*Bibliography|", "", "", FULL, FULL]);
    let found = outline(vec![
        first,
        headings(&[
            "*A word before|",
            "*1 Kites|",
            "*1.1 Red ones|",
            "*A word on wind|",
        ]),
        headings(&["*2 Strings|", "*References|"]),
    ]);
    assert!(
        found.contains(&"1 A word on wind".to_owned())
            || found.contains(&"0 A word on wind".to_owned()),
        "{found:?}"
    );
    assert!(
        found.iter().any(|title| title.ends_with("A word before")),
        "{found:?}"
    );
}

/// The numbered sections of the index and those of the outline are the same.
#[test]
fn the_index_has_the_sections_of_the_outline() {
    let sections = |pages: Vec<TextLayer>| -> Vec<String> {
        let index = index(pages);
        let sections = index
            .things
            .iter()
            .filter(|t| t.kind == frakreader_model::ThingKind::Section);
        let sections = sections.filter(|section| !section.label.is_empty());
        sections
            .map(|section| format!("{} {}", section.label, section.title))
            .collect()
    };
    let kites = || headings(&["*1 Kites|", "*2 Strings|", "*3 Knots|"]);
    // Those who wrote it have no number.
    let authors = text(&[
        "*A. Flyer and B. Flyer|",
        "",
        FULL,
        "",
        "*1 Kites|",
        "",
        FULL,
    ]);
    let rest = headings(&["*2 Strings|", "*3 Knots|"]);
    assert_eq!(
        sections(vec![authors, rest]),
        ["1 Kites", "2 Strings", "3 Knots"]
    );
    // A supplement has numbers of its own.
    assert_eq!(
        sections(vec![kites(), headings(&["*1 Mice|", "*2 Cats|"])]),
        ["1 Kites", "2 Strings", "3 Knots", "1 Mice", "2 Cats"]
    );
}

/// In the middle of the text, a line that is set like it loses far more than one with any sign of a
/// heading.
#[test]
fn a_line_without_space_and_without_any_sign_is_text() {
    let loses = |change: &dyn Fn(&mut Line)| {
        let mut own = line("3.1", "Red kites");
        change(&mut own);
        let apart = weight(&own);
        own.space = 0.2;
        ((apart - weight(&own)) * 10.0).round() / 10.0
    };
    assert_eq!(loses(&|_| ()), 3.0);
    assert_eq!(loses(&|line| line.look.size = -1), 3.0);
    assert_eq!(loses(&|line| line.look.style = Style::Caps), 0.5);
    assert_eq!(loses(&|line| line.look.capitals = true), 0.5);
    assert_eq!(loses(&|line| line.look.size = 1), 0.5);
    assert_eq!(loses(&|line| line.look.centred = true), 0.5);
}

/// Numbers the lines in the order in which they stand.
fn in_order(mut lines: Vec<Line>) -> Vec<Line> {
    for (at, line) in lines.iter_mut().enumerate() {
        line.at = 10 * (at + 1);
    }
    lines
}

/// The titles of "1", "1.1" and "2" once those that stand apart are known, where the line with "1.1"
/// could be read in this way.
#[test]
fn a_line_that_stands_apart_gives_its_number_a_title() {
    let titled = |change: &dyn Fn(&mut Vec<Line>, &mut Line)| {
        let mut lines = in_order(vec![
            bold("1", "Kites"),
            line("1.1", ""),
            bold("2", "Knots"),
        ]);
        let mut faint = line("1.1", "Red kites that fly");
        (faint.at, faint.faint) = (20, Some(-1.0));
        change(&mut lines, &mut faint);
        let numbered = chain(&lines, None);
        let headings = Headings {
            faint: vec![faint],
            ..Headings::default()
        };
        headings.give_titles(&mut lines, &numbered);
        assert!(lines.iter().all(|line| line.faint.is_none()));
        let own = lines.iter().find(|line| line.at == 20);
        own.map(|line| line.title.clone()).unwrap_or_default()
    };
    let whole = "Red kites that fly";
    assert_eq!(titled(&|_, _| ()), whole);
    // It does not stand apart far enough, is a theorem, or is another line.
    assert_eq!(titled(&|_, own| own.faint = Some(-1.05)), "");
    assert_eq!(titled(&|_, own| own.is_result = true), "");
    assert_eq!(titled(&|_, own| own.at = 10), "");
    // One that has a title keeps it.
    assert_eq!(titled(&|lines, _| lines[1].title = "Red".into()), "Red");
    // The others of its level are set apart, so this would be as well.
    let beside = |other: Line| {
        titled(&move |lines, _| {
            let mut other = other.clone();
            other.at = 25;
            lines.insert(2, other);
        })
    };
    assert_eq!(beside(bold("1.2", "Blue kites")), "");
    assert_eq!(beside(styled(Style::Caps, "1.2", "Blue kites")), "");
    let mut large = line("1.2", "Blue kites");
    large.look.size = 2;
    assert_eq!(beside(large.clone()), "");
    large.look.size = 1;
    assert_eq!(beside(large), whole);
    assert_eq!(beside(line("1.2", "Blue kites")), whole);
    // A bold number alone does not say how titles are set.
    assert_eq!(beside(bold("1.2", "")), whole);
}

/// Which of some lines are looked for again, that stand behind this one of the numbered ones.
#[test]
fn a_line_is_wanted_where_its_number_is_missing() {
    let is_wanted = |labels: &[&str], behind: usize, own: Line| {
        let lines = in_order(labels.iter().map(|label| bold(label, "Kites")).collect());
        let numbered = chain(&lines, None);
        assert_eq!(numbered.len(), labels.len());
        let mut own = own;
        own.at = 10 * behind + 5;
        !wanted(&lines, &numbered, vec![own]).is_empty()
    };
    let plain = |label: &str| line(label, "Red kites");
    assert!(is_wanted(&["1", "3"], 1, plain("2")));
    assert!(is_wanted(&["1", "4"], 1, plain("2")));
    assert!(is_wanted(&["1", "4"], 1, plain("3")), "one of several");
    assert!(is_wanted(&["1", "2"], 1, plain("1.1")));
    // The number of the next one is there already, and others lead nowhere.
    assert!(!is_wanted(&["1", "3"], 1, plain("3")));
    assert!(!is_wanted(&["1", "3"], 1, plain("1")));
    assert!(!is_wanted(&["1", "3"], 1, plain("7")));
    // Behind the last one only what comes next.
    assert!(is_wanted(&["1", "2"], 2, plain("3")));
    assert!(!is_wanted(&["1", "2"], 2, plain("4")));
    // Before the first one, and where there is none.
    assert!(is_wanted(&["2", "3"], 0, plain("1")));
    assert!(!is_wanted(&["2", "3"], 0, plain("5")));
    assert!(!is_wanted(&[], 0, plain("1")));
    // What the table of contents lists is wanted anywhere, but no result and no part.
    let listed = |change: &dyn Fn(&mut Line)| {
        let mut own = plain("7");
        own.listed = true;
        change(&mut own);
        is_wanted(&["1", "3"], 1, own)
    };
    assert!(listed(&|_| ()));
    assert!(!listed(&|line| line.is_result = true));
    assert!(!listed(&|line| line.is_part = true));
    let mut result = plain("2");
    result.is_result = true;
    assert!(!is_wanted(&["1", "3"], 1, result));
}

/// Authors put a word to the reader before the introduction, and addresses behind the references.
#[test]
fn what_stands_outside_counts_if_it_is_set_like_a_section() {
    let large = |label: &str, title: &str, page: usize| {
        let mut own = line(label, title);
        own.look.size = 2;
        (own.space, own.place.page) = (2.0, page);
        own
    };
    let paper = |change: &dyn Fn(&mut Line, &mut Line)| {
        let mut abstracts = known("Abstract", Known::LeftOut);
        abstracts.place.page = 0;
        let mut references = known("References", Known::Usual);
        references.place.page = 9;
        let (mut before, mut after) = (large("", "To the reader", 1), large("", "The authors", 9));
        change(&mut before, &mut after);
        let found = decided(vec![
            abstracts,
            before,
            large("1", "Red kites", 2),
            large("2", "Blue kites", 3),
            references,
            after,
        ]);
        let has = |title: &str| found.iter().any(|own| own.ends_with(title));
        assert!(has("1 Red kites") && has("References"), "{found:?}");
        (has("To the reader"), has("The authors"))
    };
    assert_eq!(paper(&|_, _| ()), (true, true));
    // On the page of the abstract there are the names of the authors.
    assert_eq!(paper(&|before, _| before.place.page = 0), (false, true));
    let both = |change: &dyn Fn(&mut Line)| {
        paper(&|before, after| {
            change(before);
            change(after);
        })
    };
    assert_eq!(both(&|line| line.space = 1.0), (false, false));
    assert_eq!(both(&|line| line.look.centred = true), (false, false));
    assert_eq!(both(&|line| line.look.runs_in = true), (false, false));
    assert_eq!(both(&|line| line.look.size = 1), (false, false));
}

/// How a line that is set like the text stands out, and its title. It is the third one of these.
fn stands(lines: &[(&str, f32, f32)]) -> Option<(f32, String)> {
    let layer = page(lines);
    let layout = Layout::new(&layer, super::super::tests::PAGE);
    let rows = Rows::new(&layout);
    let page = Page {
        rows: &rows,
        layout: &layout,
        layer: &layer,
        number: 3,
        usual: None,
        contents: &[],
        listed: &[],
    };
    let own = page.faint(2)?;
    Some(((own.faint? * 10.0).round() / 10.0, own.title))
}

/// Two full lines, this one so far below them, and two full ones so far below that.
fn between(own: &[&str], left: f32, above: f32, below: f32) -> Option<(f32, String)> {
    let mut lines = vec![(FULL, 50.0, 60.0), (FULL, 50.0, 72.0)];
    let mut top = 72.0 + 12.0 + above;
    for (at, own) in own.iter().enumerate() {
        lines.push((own, if at == 0 { left } else { 60.0 }, top));
        top += 12.0;
    }
    lines.push((FULL, 50.0, top + below));
    lines.push((FULL, 50.0, top + below + 12.0));
    stands(&lines)
}

#[test]
fn how_a_plain_line_stands_says_how_likely_it_is_a_heading() {
    let worth = |own: &str, above, below| between(&[own], 50.0, above, below).map(|own| own.0);
    // Space above and below, a short line, a capital.
    assert_eq!(worth("2 Red strings", 12.0, 12.0), Some(-1.0));
    assert_eq!(worth("2 red strings", 12.0, 12.0), Some(-1.3));
    assert_eq!(worth("2 Red strings,", 12.0, 12.0), Some(-2.0));
    // A quarter of a letter more than between two lines.
    assert_eq!(worth("2 Red strings", 3.0, 12.0), Some(-1.0));
    assert_eq!(worth("2 Red strings", 2.0, 12.0), Some(-1.6));
    assert_eq!(worth("2 Red strings", 12.0, 3.0), Some(-1.0));
    assert_eq!(worth("2 Red strings", 12.0, 2.0), Some(-1.5));
    // A number in italics, and a line in the middle.
    assert_eq!(worth("_2| Red strings", 12.0, 12.0), Some(-0.5));
    let centred = between(&["2 Red strings"], 170.0, 12.0, 12.0).map(|own| own.0);
    assert_eq!(centred, Some(-0.7));
    // The line has to be short, by two letters. A full one has 58 signs.
    let long = |signs: usize| {
        format!("2 {}", "Kites ".repeat(10))
            .chars()
            .take(signs)
            .collect()
    };
    let long = |signs| -> Option<f32> {
        let own: String = long(signs);
        worth(&own, 12.0, 12.0)
    };
    assert_eq!(long(53), Some(-1.0));
    assert_eq!(long(55), None);
    // A sentence, a caption, a number alone and a formula are none.
    for own in [
        "2 Red strings. We have them here",
        "2 + 3 = 5",
        "2",
        "Table 2 Red strings",
        "2 $x = y|",
    ] {
        assert_eq!(worth(own, 12.0, 12.0), None, "{own}");
    }
    // A formula counts in the middle of the line, with space and a number in italics.
    let formula =
        |own: &str, left, above, below| between(&[own], left, above, below).map(|own| own.1);
    let title = Some("$b = 0".replace('$', ""));
    assert_eq!(formula("_2| $b = 0|", 180.0, 12.0, 12.0), title);
    assert_eq!(formula("_2| $b = 0|", 50.0, 12.0, 12.0), None);
    assert_eq!(formula("2 $b = 0|", 180.0, 12.0, 12.0), None);
    assert_eq!(formula("_2| $b = 0|", 180.0, 5.0, 12.0), None);
    assert_eq!(formula("_2| $b = 0|", 180.0, 12.0, 3.0), None);
}

/// The second line of a title stands below its first word, close to it and in the same size.
#[test]
fn a_plain_title_goes_on_below_its_first_word() {
    let first = "2.1 Red strings and all of their colours are in this title";
    let of = |left: f32, down: f32| {
        stands(&[
            (FULL, 50.0, 60.0),
            (FULL, 50.0, 72.0),
            (first, 50.0, 96.0),
            ("and in this line", left, 96.0 + down),
            (FULL, 50.0, 130.0 + down),
            (FULL, 50.0, 142.0 + down),
        ])
    };
    let whole = "Red strings and all of their colours are in this title and in this line";
    // The first word begins 20 points behind the number.
    assert_eq!(of(70.0, 12.0), Some((-0.7, whole.into())));
    assert_eq!(of(73.0, 12.0), Some((-0.7, whole.into())));
    assert_eq!(of(67.0, 12.0), Some((-0.7, whole.into())));
    assert_eq!(of(76.0, 12.0), None);
    assert_eq!(of(64.0, 12.0), None);
    assert_eq!(of(50.0, 12.0), None);
    assert_eq!(of(70.0, 20.0), Some((-0.7, whole.into())));
    assert_eq!(of(70.0, 24.0), None);
}

#[test]
fn a_plain_title_goes_on_in_other_ways() {
    let words = |found: Option<(f32, String)>| found.map(|own| own.1);
    // Behind a number of one letter, which leaves just enough space for that.
    let long = "2 Red strings and all of their colours are in this title he";
    let whole = "Red strings and all of their colours are in this title he re";
    let found = between(&[long, "re"], 50.0, 12.0, 12.0);
    assert_eq!(words(found), Some(whole.into()));
    // Both lines in the middle.
    let centred = |left: f32, second: f32| {
        stands(&[
            (FULL, 50.0, 60.0),
            (FULL, 50.0, 72.0),
            ("2 Red strings and all", left, 96.0),
            ("of their colours", second, 108.0),
            (FULL, 50.0, 132.0),
            (FULL, 50.0, 144.0),
        ])
    };
    let both = "Red strings and all of their colours";
    assert_eq!(words(centred(145.0, 157.0)), Some(both.into()));
    // The next line is of the text, or this one is not in the middle.
    let first = "Red strings and all";
    assert_eq!(words(centred(145.0, 50.0)), Some(first.into()));
    assert_eq!(words(centred(50.0, 157.0)), Some(first.into()));
}

#[test]
fn a_caption_does_not_stand_as_a_heading() {
    let is_none = |own: &str| between(&[own], 50.0, 12.0, 12.0).is_none();
    assert!(!is_none("2 Kites and all of the strings"));
    assert!(is_none("Figure 2: Red strings"));
}

/// A damaged paper may give letters any size.
#[test]
fn sizes_as_different_as_can_be_are_compared() {
    let look = |size| Look {
        size,
        ..line("1", "Kites").look
    };
    assert!(!is_alike(&look(i16::MIN), &look(i16::MAX)));
    assert!(is_alike(&look(i16::MAX), &look(i16::MAX - 1)));
}

#[test]
fn headings_beside_letters_of_any_size_are_read() {
    for size in [1e6, 1e30, f32::MAX] {
        let mut lines = Vec::new();
        for number in 0..8 {
            let top = 60.0 + 80.0 * number as f32;
            lines.push(("1.2 *Red kites", 50.0, top, 10.0));
            lines.extend((3..6).map(|row| (FULL, 50.0, top + 12.0 * row as f32, size)));
        }
        outline(vec![sized(&lines)]);
    }
}
