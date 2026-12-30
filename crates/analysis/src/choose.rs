//! Finds a result, a formula or an entry by what the user types: "lem 3" for Lemma 3.1, Lemma 3.2 and so
//! on, "(2" for formulas, "[12, Theorem 5" for a part of a cited paper.

use frakreader_model::{Aim, Index, Place, ThingKind};

use crate::index::names::{Class, name, plain};

/// What may be chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// A theorem, a lemma or the like.
    Result,
    /// What a result can depend on: also formulas, algorithms and papers.
    Need,
    /// Whatever a reference can lead to.
    Any,
}

/// Something that fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub aim: Aim,
    /// Of a cited paper: "Theorem 5".
    pub part: String,
}

impl Wanted {
    pub fn accepts(self, index: &Index, aim: &Aim) -> bool {
        let kind = match aim {
            Aim::Thing(thing) => index.things.get(*thing).map(|thing| thing.kind),
            Aim::Entry(_) => return self != Self::Result,
            Aim::Web(_) => return false,
        };
        match self {
            Self::Result => kind == Some(ThingKind::Result),
            Self::Need => matches!(
                kind,
                Some(ThingKind::Result | ThingKind::Equation | ThingKind::Algorithm)
            ),
            // A part of a result has no name of its own in a list.
            Self::Any => kind.is_some_and(|kind| kind != ThingKind::Item),
        }
    }
}

/// What was typed, taken apart.
#[derive(Debug, Default, PartialEq)]
struct Typed {
    /// Words in small letters.
    words: Vec<String>,
    /// The beginning of a number: "3", "3.2", "A".
    label: Option<String>,
    /// It is in brackets, as that of a formula or of an entry.
    round: bool,
    square: bool,
    part: String,
}

fn is_number(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit())
}

fn take_apart(typed: &str) -> Typed {
    let typed = typed.trim();
    let (round, square) = (typed.contains('('), typed.contains('['));
    let bare = |word: &str| {
        let word = word.trim_matches(|c: char| "()[],;".contains(c));
        plain(word)
    };
    // "[12, Theorem 5]", and also "12, Theorem 5".
    let inner = typed.trim_start_matches('[').trim_end_matches(']');
    let is_formula = |label: &str| label.contains('(');
    if let Some((label, part)) = inner.split_once(',').filter(|own| !is_formula(own.0)) {
        return Typed {
            label: Some(bare(label)).filter(|label| !label.is_empty()),
            square: true,
            part: part.trim().to_owned(),
            ..Typed::default()
        };
    }
    let mut found = Typed {
        round,
        square,
        ..Typed::default()
    };
    for word in typed.split_whitespace().map(bare) {
        if word.is_empty() {
            continue;
        }
        // "Theorem A", but not the first letter of a name.
        let letter = word.chars().count() == 1 && !found.words.is_empty();
        if found.label.is_none() && (is_number(&word) || letter || square) {
            found.label = Some(word.trim_end_matches('.').to_owned());
        } else {
            found.words.push(word.trim_end_matches('.').to_owned());
        }
    }
    found
}

/// How well a number fits: exactly, as the beginning of its parts, or as the beginning of its
/// letters.
fn label_fits(label: &str, typed: &str) -> Option<u8> {
    let label = plain(label);
    let rest = label.strip_prefix(typed)?;
    Some(match rest.chars().next() {
        None => 0,
        Some(c) if !c.is_alphanumeric() => 1,
        Some(_) => 2,
    })
}

/// Whether a word is the beginning of a name, or a short form of it: "lem", "thm".
fn name_fits(own: &str, word: &str) -> bool {
    let own = plain(own);
    let known = name(word);
    own.split(' ').any(|part| {
        part.starts_with(word)
            || known.class != Class::Other
                && !known.means.is_empty()
                && name(part).means == known.means
    })
}

/// Everything that fits, the best first, and of what fits as well the nearest to `near`, first what
/// is above it. Without words that is all there is.
pub fn choices(index: &Index, typed: &str, wanted: Wanted, near: &Place) -> Vec<Choice> {
    let typed = take_apart(typed);
    let mut found: Vec<(u8, bool, usize, Choice)> = Vec::new();
    let mut add = |fit: u8, start: &Place, rank: usize, aim: Aim| {
        let part = match aim {
            Aim::Entry(_) => typed.part.clone(),
            _ => String::new(),
        };
        let below = near.is_before(start);
        found.push((fit, below, rank, Choice { aim, part }));
    };
    let above = index
        .things
        .partition_point(|thing| !near.is_before(&thing.start));
    for (number, thing) in index.things.iter().enumerate() {
        let aim = Aim::Thing(number);
        if typed.square || !typed.part.is_empty() || !wanted.accepts(index, &aim) {
            continue;
        }
        let is_formula = thing.kind == ThingKind::Equation;
        if typed.round && !is_formula {
            continue;
        }
        let fit = match &typed.label {
            Some(label) => label_fits(&thing.label, label),
            None => Some(0),
        };
        let own = match thing.kind {
            ThingKind::Equation => "equation formula",
            ThingKind::Section if thing.name.is_empty() => "section",
            _ => &thing.name,
        };
        let title = plain(&thing.title);
        let words = typed.words.iter();
        let mut words = words.map(|word| {
            if name_fits(own, word) {
                Some(0)
            } else {
                let mut title = title.split(' ');
                title
                    .any(|part| part.starts_with(word.as_str()))
                    .then_some(1)
            }
        });
        let words = words.try_fold(0_u8, |worst, fit| Some(worst.max(fit?)));
        if let (Some(fit), Some(words)) = (fit, words) {
            let rank = number.abs_diff(above);
            // Without a word, results are meant sooner than sections.
            let other = u8::from(typed.words.is_empty() && thing.kind != ThingKind::Result);
            add(fit * 3 + words + other, &thing.start, rank, aim);
        }
    }
    for (number, entry) in index.entries.iter().enumerate() {
        let aim = Aim::Entry(number);
        if typed.round || !wanted.accepts(index, &aim) {
            continue;
        }
        let nothing = typed.label.is_none() && typed.words.is_empty();
        let text = plain(&entry.text);
        let fit = match &typed.label {
            Some(label) => label_fits(&entry.label, label),
            None => Some(0),
        };
        let has = |word: &String| {
            let mut parts = text.split(|c: char| !c.is_alphanumeric());
            parts.any(|part| part.starts_with(word.as_str()))
        };
        if let Some(fit) = fit.filter(|_| typed.words.iter().all(has)) {
            // "3" is a lemma sooner than a paper.
            let other = if typed.square { 0 } else { 2 };
            add(
                if nothing { 9 } else { fit * 3 + other },
                &entry.start,
                number,
                aim,
            );
        }
    }
    found.sort_by_key(|(fit, below, rank, _)| (*fit, *below, *rank));
    found.into_iter().map(|(.., choice)| choice).collect()
}

/// What stands at a point of a page: something whose first line that is, or else the result in whose
/// statement it is.
pub fn at_point(index: &Index, wanted: Wanted, page: usize, x: f32, y: f32) -> Option<Aim> {
    let own = crate::usages::on_page(index, page).into_iter();
    let mut own = own.filter(|(aim, _)| wanted.accepts(index, aim));
    let first = own.find(|(_, area)| {
        (area.left - 2.0..area.right + 2.0).contains(&x)
            && (area.top - 2.0..area.bottom + 2.0).contains(&y)
    });
    if let Some((aim, _)) = first {
        return Some(aim);
    }
    let things = index.things.iter().enumerate();
    let holds = |start: &Place, end: &Place| {
        // In two columns, the one that the point is in: on the left of what begins in the second one,
        // or not far on the right of what is in the first.
        let column = match (start.column, end.column) {
            (0, 0) => 0,
            (2, _) => 1 + u8::from(x > start.area.left - 10.0),
            (_, 2) => 1 + u8::from(x > end.area.left - 10.0),
            _ => 1 + u8::from(x > start.area.right.max(end.area.right) + 20.0),
        };
        let at = (page, column);
        let (first, last) = ((start.page, start.column), (end.page, end.column));
        (first < at || first == at && start.area.top <= y)
            && (at < last || at == last && y <= end.area.bottom)
    };
    let mut inside = things.filter(|(number, thing)| {
        thing.kind == ThingKind::Result
            && wanted.accepts(index, &Aim::Thing(*number))
            && holds(&thing.start, &thing.end)
    });
    // The one that began last.
    inside.next_back().map(|(number, _)| Aim::Thing(number))
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Entry, Thing};

    use super::*;
    use crate::depends::tests::place;

    fn index() -> Index {
        let thing = |kind, name: &str, label: &str, title: &str, line| Thing {
            kind,
            name: name.into(),
            label: label.into(),
            title: title.into(),
            start: place(line),
            free: f32::INFINITY,
            end: place(line + 2),
            also: Vec::new(),
            inside: None,
        };
        let entry = |label: &str, text: &str, line| Entry {
            label: label.into(),
            text: text.into(),
            arxiv: None,
            doi: None,
            authors: String::new(),
            title: String::new(),
            start: place(line),
            free: f32::INFINITY,
            end: place(line),
        };
        use ThingKind::{Equation, Item, Result, Section};
        Index {
            things: vec![
                thing(Section, "", "3", "Kites", 1),
                thing(Result, "Lemma", "3.1", "", 5),
                thing(Result, "Lemma", "3.2", "Zorn", 10),
                thing(Item, "", "ii", "", 11),
                thing(Equation, "", "3.1", "", 14),
                thing(Result, "Theorem", "3.3", "", 20),
                thing(Result, "Lemma", "3.10", "", 30),
                thing(Result, "Main Theorem", "A", "", 40),
                thing(Result, "Lemma", "4", "", 45),
            ],
            entries: vec![
                entry("3", "A. Adler, Kites and more", 90),
                entry("31", "B. Müller, Walks", 91),
            ],
            ..Index::default()
        }
    }

    fn found(typed: &str, wanted: Wanted) -> Vec<String> {
        let index = index();
        let all = choices(&index, typed, wanted, &place(25)).into_iter();
        all.map(|choice| {
            let name = crate::usages::name(&index, &choice.aim);
            if choice.part.is_empty() {
                name
            } else {
                format!("{name}, {}", choice.part)
            }
        })
        .collect()
    }

    #[test]
    fn a_few_letters_and_a_number_are_enough() {
        for typed in ["lem 3", "Lemma 3", "lemma 3.", "lem. 3"] {
            let all = found(typed, Wanted::Result);
            // The nearest one above comes first.
            assert_eq!(all, ["Lemma 3.2", "Lemma 3.1", "Lemma 3.10"], "{typed}");
        }
        let exact = found("lem 3.1", Wanted::Result);
        assert_eq!(exact, ["Lemma 3.1", "Lemma 3.10"]);
        assert_eq!(
            found("thm", Wanted::Result),
            ["Theorem 3.3", "Main Theorem A"]
        );
        assert_eq!(found("theorem a", Wanted::Result), ["Main Theorem A"]);
        assert_eq!(found("zorn", Wanted::Need), ["Lemma 3.2"]);
        assert_eq!(found("lem 7", Wanted::Any), [""; 0]);
    }

    #[test]
    fn brackets_say_what_is_meant() {
        assert_eq!(found("(3", Wanted::Need), ["Equation (3.1)"]);
        assert_eq!(
            found("[3", Wanted::Need),
            ["Reference [3]", "Reference [31]"]
        );
        assert_eq!(found("[3]", Wanted::Result), [""; 0]);
        let part = ["Reference [3], Theorem 5", "Reference [31], Theorem 5"];
        assert_eq!(found("[3, Theorem 5]", Wanted::Need), part);
        assert_eq!(found("3, Theorem 5", Wanted::Need), part);
        assert_eq!(found("muller", Wanted::Any), ["Reference [31]"]);
    }

    #[test]
    fn a_number_alone_is_a_result_first() {
        let all = found("3.1", Wanted::Any);
        assert_eq!(all, ["Lemma 3.1", "Equation (3.1)", "Lemma 3.10"]);
        let all = found("3", Wanted::Any);
        assert_eq!(all[0], "Section 3");
        assert!(all.contains(&"Reference [3]".into()));
    }

    #[test]
    fn without_words_the_nearest_above_comes_first() {
        let all = found("", Wanted::Result);
        let first = ["Theorem 3.3", "Lemma 3.2", "Lemma 3.1", "Lemma 3.10"];
        assert_eq!(all[..4], first);
        assert_eq!(all.len(), 6);
        // Parts of results are not offered, and papers come last.
        let all = found(" ", Wanted::Any);
        assert_eq!((all.len(), all[9].as_str()), (10, "Reference [31]"));
    }

    #[test]
    fn a_click_chooses_what_stands_there() {
        let index = index();
        let at = |line: usize, wanted| {
            let place = place(line);
            at_point(&index, wanted, place.page, 50.0, place.area.top + 4.0)
        };
        assert_eq!(at(10, Wanted::Result), Some(Aim::Thing(2)));
        // Its second and its last line.
        assert_eq!(at(11, Wanted::Result), Some(Aim::Thing(2)));
        assert_eq!(at(12, Wanted::Need), Some(Aim::Thing(2)));
        assert_eq!(at(13, Wanted::Need), None);
        assert_eq!(at(14, Wanted::Need), Some(Aim::Thing(4)));
        assert_eq!(at(14, Wanted::Result), None);
        assert_eq!(at(1, Wanted::Any), Some(Aim::Thing(0)));
        assert_eq!(at(1, Wanted::Need), None);
        assert_eq!(at(90, Wanted::Need), Some(Aim::Entry(0)));
        // Beside it in the other column.
        let mut two = index.clone();
        let own = &mut two.things[2];
        (own.start.column, own.end.column) = (1, 1);
        let beside = |x: f32| at_point(&two, Wanted::Result, 0, x, 114.0);
        assert_eq!((beside(50.0), beside(300.0)), (Some(Aim::Thing(2)), None));
        // From the first column into the second one.
        let end = &mut two.things[2].end;
        (end.column, end.area.left, end.area.right) = (2, 200.0, 300.0);
        let at = |x: f32, y: f32| at_point(&two, Wanted::Result, 0, x, y);
        assert_eq!(at(50.0, 350.0), Some(Aim::Thing(2)));
        assert_eq!(at(250.0, 60.0), Some(Aim::Thing(2)));
        assert_eq!((at(50.0, 90.0), at(250.0, 350.0)), (None, None));
    }

    #[test]
    fn what_is_typed_is_taken_apart() {
        let label = |typed: &str| take_apart(typed).label;
        assert_eq!(label("theorem 3.1.").as_deref(), Some("3.1"));
        assert_eq!(label("lem 3 zorn").as_deref(), Some("3"));
        assert_eq!(label("[gp"), Some("gp".into()));
        // One letter is a number only after a name.
        assert_eq!((label("a"), label("thm a")), (None, Some("a".into())));
        let paper = take_apart("[12, Theorem 5 (ii)]");
        assert_eq!(
            (paper.label, paper.part),
            (Some("12".into()), "Theorem 5 (ii)".into())
        );
        assert_eq!(take_apart("(3, 4)").part, "", "a formula");
        let paper = take_apart("[12, Section 5]");
        assert!(paper.square && !paper.round && paper.words.is_empty());
        assert_eq!(
            (paper.label, paper.part),
            (Some("12".into()), "Section 5".into())
        );
        assert_eq!(take_apart(", Section 5").label, None);
        let formula = take_apart("(3.1)");
        assert!(formula.round && !formula.square && formula.words.is_empty());
        assert_eq!(formula.label.as_deref(), Some("3.1"));
    }

    #[test]
    fn a_number_fits_by_its_parts_before_its_digits() {
        assert_eq!(label_fits("3", "3"), Some(0));
        assert_eq!(label_fits("3.1", "3"), Some(1));
        assert_eq!(label_fits("31", "3"), Some(2));
        assert_eq!(label_fits("4.3", "3"), None);
        // So one that is far away comes before one that begins with other digits.
        let mut index = index();
        index.things[5].name = "Lemma".into();
        index.things[5].label = "31".into();
        index.entries[0].label = "7".into();
        let all = choices(&index, "lem 3", Wanted::Result, &place(25));
        let last = all.last().map(|choice| &choice.aim);
        assert_eq!((all.len(), last), (4, Some(&Aim::Thing(5))));
        let papers = |typed| choices(&index, typed, Wanted::Need, &place(25)).len();
        assert_eq!((papers("[3, Theorem 5]"), papers("[7]")), (1, 1));
    }

    #[test]
    fn formulas_and_sections_have_names_as_well() {
        for typed in ["eq 3.1", "equation 3", "formula 3"] {
            assert_eq!(found(typed, Wanted::Need), ["Equation (3.1)"], "{typed}");
        }
        assert_eq!(found("sec 3", Wanted::Any), ["Section 3"]);
        let mut index = index();
        index.things[0].name = "Appendix".into();
        let count = |typed| choices(&index, typed, Wanted::Any, &place(25)).len();
        assert_eq!((count("section"), count("app 3")), (0, 1));
        // Words of the title are as good, but a name comes first.
        index.things[2].title = "Main idea".into();
        let all = choices(&index, "main", Wanted::Result, &place(25));
        let all: Vec<Aim> = all.into_iter().map(|choice| choice.aim).collect();
        assert_eq!(all, [Aim::Thing(7), Aim::Thing(2)]);
    }

    #[test]
    fn a_click_may_miss_by_two_points() {
        let index = index();
        let area = place(14).area;
        let at = |x: f32, y: f32| at_point(&index, Wanted::Need, place(14).page, x, y);
        let formula = Some(Aim::Thing(4));
        let (x, y) = (area.left + 1.0, area.top + 1.0);
        assert_eq!(
            (at(area.left - 1.9, y), at(area.left - 2.1, y)),
            (formula.clone(), None)
        );
        let right = (at(area.right + 1.9, y), at(area.right + 2.1, y));
        assert_eq!(right, (formula.clone(), None));
        assert_eq!(
            (at(x, area.top - 1.9), at(x, area.top - 2.1)),
            (formula.clone(), None)
        );
        assert_eq!(
            (at(x, area.bottom + 1.9), at(x, area.bottom + 2.1)),
            (formula, None)
        );
    }

    #[test]
    fn a_click_in_the_second_column_is_not_in_the_first() {
        let mut index = index();
        index.things.truncate(3);
        let own = &mut index.things[2];
        let line = own.start.area.top;
        let page = own.start.page;
        let set = |place: &mut Place, column, left, right| {
            (place.column, place.area.left, place.area.right) = (column, left, right);
        };
        // The whole statement is in the second column, which begins at 300.
        set(&mut own.start, 2, 300.0, 500.0);
        set(&mut own.end, 2, 300.0, 400.0);
        let at = |index: &Index, x: f32| {
            let found = at_point(index, Wanted::Result, page, x, line + 14.0);
            found == Some(Aim::Thing(2))
        };
        assert_eq!(
            [289.0, 291.0, 450.0].map(|x| at(&index, x)),
            [false, true, true]
        );
        // In the first one, which ends where its longest line does.
        let own = &mut index.things[2];
        set(&mut own.start, 1, 50.0, 200.0);
        set(&mut own.end, 1, 50.0, 280.0);
        assert_eq!(
            [60.0, 299.0, 301.0].map(|x| at(&index, x)),
            [true, true, false]
        );
        // From the first one into the second one: what is below its beginning is on the left of 290.
        let own = &mut index.things[2];
        set(&mut own.end, 2, 300.0, 400.0);
        own.end.area.top = line - 60.0;
        own.end.area.bottom = line - 50.0;
        assert_eq!([289.0, 291.0].map(|x| at(&index, x)), [true, false]);
    }
}
