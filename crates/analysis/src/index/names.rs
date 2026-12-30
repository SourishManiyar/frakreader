//! The words that references begin with, and the numbers after them.

/// What a word names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Class {
    Result,
    Equation,
    Section,
    Figure,
    Table,
    Algorithm,
    /// Part of a result: "part (ii)".
    Part,
    /// A capitalised word that may be a name of the author's own, such as "Setup 3".
    Other,
}

/// In the form that [`plain`] gives, each with its class and what it stands for.
const NAMES: [(&str, Class, &str); 118] = {
    use Class::{Algorithm, Equation, Figure, Part, Result, Section, Table};
    [
        ("theorem", Result, "theorem"),
        ("thm", Result, "theorem"),
        ("theoreme", Result, "theorem"),
        ("theor", Result, "theorem"),
        ("th", Result, "theorem"),
        ("satz", Result, "theorem"),
        ("teorema", Result, "theorem"),
        ("lemma", Result, "lemma"),
        ("lemmata", Result, "lemma"),
        ("lem", Result, "lemma"),
        ("lm", Result, "lemma"),
        ("lemme", Result, "lemma"),
        ("lema", Result, "lemma"),
        ("hilfssatz", Result, "lemma"),
        ("sublemma", Result, "sublemma"),
        ("proposition", Result, "proposition"),
        ("prop", Result, "proposition"),
        ("propn", Result, "proposition"),
        ("proposicion", Result, "proposition"),
        ("proposizione", Result, "proposition"),
        ("corollary", Result, "corollary"),
        ("corollarie", Result, "corollary"),
        ("cor", Result, "corollary"),
        ("coroll", Result, "corollary"),
        ("corollaire", Result, "corollary"),
        ("korollar", Result, "corollary"),
        ("corolario", Result, "corollary"),
        ("corollario", Result, "corollary"),
        ("definition", Result, "definition"),
        ("def", Result, "definition"),
        ("defn", Result, "definition"),
        ("defin", Result, "definition"),
        ("definicion", Result, "definition"),
        ("definizione", Result, "definition"),
        ("remark", Result, "remark"),
        ("rem", Result, "remark"),
        ("rmk", Result, "remark"),
        ("rk", Result, "remark"),
        ("remarque", Result, "remark"),
        ("bemerkung", Result, "remark"),
        ("observacion", Result, "remark"),
        ("osservazione", Result, "remark"),
        ("example", Result, "example"),
        ("ex", Result, "example"),
        ("exemple", Result, "example"),
        ("beispiel", Result, "example"),
        ("ejemplo", Result, "example"),
        ("esempio", Result, "example"),
        ("conjecture", Result, "conjecture"),
        ("conj", Result, "conjecture"),
        ("claim", Result, "claim"),
        ("fact", Result, "fact"),
        ("assumption", Result, "assumption"),
        ("condition", Result, "condition"),
        ("observation", Result, "observation"),
        ("notation", Result, "notation"),
        ("question", Result, "question"),
        ("hypothesis", Result, "hypothesis"),
        ("hypothese", Result, "hypothesis"),
        ("problem", Result, "problem"),
        ("probleme", Result, "problem"),
        ("property", Result, "property"),
        ("propertie", Result, "property"),
        ("propriete", Result, "property"),
        ("exercise", Result, "exercise"),
        ("exercice", Result, "exercise"),
        ("convention", Result, "convention"),
        ("construction", Result, "construction"),
        ("axiom", Result, "axiom"),
        ("scholium", Result, "scholium"),
        ("criterion", Result, "criterion"),
        ("criteria", Result, "criterion"),
        ("warning", Result, "warning"),
        ("equation", Equation, "equation"),
        ("eq", Equation, "equation"),
        ("eqn", Equation, "equation"),
        ("equ", Equation, "equation"),
        ("gleichung", Equation, "equation"),
        ("formula", Equation, "equation"),
        ("formulae", Equation, "equation"),
        ("formule", Equation, "equation"),
        ("inequality", Equation, "equation"),
        ("inequalitie", Equation, "equation"),
        ("inegalite", Equation, "equation"),
        ("identity", Equation, "equation"),
        ("identitie", Equation, "equation"),
        ("relation", Equation, "equation"),
        ("expression", Equation, "equation"),
        ("display", Equation, "equation"),
        ("section", Section, "section"),
        ("sect", Section, "section"),
        ("sec", Section, "section"),
        ("subsection", Section, "section"),
        ("subsect", Section, "section"),
        ("paragraph", Section, "section"),
        ("abschnitt", Section, "section"),
        ("appendix", Section, "appendix"),
        ("appendice", Section, "appendix"),
        ("app", Section, "appendix"),
        ("annexe", Section, "appendix"),
        ("chapter", Section, "chapter"),
        ("chap", Section, "chapter"),
        ("ch", Section, "chapter"),
        ("figure", Figure, "figure"),
        ("fig", Figure, "figure"),
        ("diagram", Figure, "diagram"),
        ("table", Table, "table"),
        ("tab", Table, "table"),
        ("tableau", Table, "table"),
        ("algorithm", Algorithm, "algorithm"),
        ("algorithme", Algorithm, "algorithm"),
        ("alg", Algorithm, "algorithm"),
        ("part", Part, "part"),
        ("item", Part, "item"),
        ("case", Part, "case"),
        ("step", Part, "step"),
        ("statement", Part, "statement"),
        ("assertion", Part, "assertion"),
    ]
};

/// In small letters, without accents.
pub fn plain(word: &str) -> String {
    crate::text::searchable(word)
}

/// What a word stands for, whether it is written short, in the plural or in some other
/// languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub class: Class,
    /// "theorem" also for "Thms".
    pub means: String,
    pub plural: bool,
}

pub fn name(word: &str) -> Name {
    let plain = plain(word);
    let find = |word: &str| NAMES.iter().find(|(name, ..)| *name == word);
    let known = |word: &str, plural: bool| {
        find(word).map(|(_, class, means)| Name {
            class: *class,
            means: (*means).into(),
            plural,
        })
    };
    let single = plain.strip_suffix('s').filter(|word| word.len() > 1);
    let several = ["lemmata", "formulae", "criteria"].contains(&plain.as_str())
        || ["hypotheses", "appendices"].contains(&plain.as_str());
    known(&plain, several)
        .or_else(|| single.and_then(|word| known(word, true)))
        .unwrap_or_else(|| Name {
            class: Class::Other,
            means: single.unwrap_or(&plain).into(),
            plural: single.is_some(),
        })
}

/// Whether this is a numeral such as "IV" or "ii".
pub fn is_numeral(text: &str) -> bool {
    !text.is_empty()
        && (text.chars().all(|c| "IVXLC".contains(c)) || text.chars().all(|c| "ivx".contains(c)))
}

/// Whether a text can be the number of a result, a section or a formula: "3", "3.2", "2.1a",
/// "A", "A.1", "IV", "2.1′".
pub fn is_label(text: &str) -> bool {
    let text = text.trim_end_matches(['\'', '′', '’', '*', '∗']);
    if text.is_empty() || text.len() > 10 {
        return false;
    }
    if is_numeral(text) && text.starts_with(char::is_uppercase) {
        return true;
    }
    // "A-1"
    if let Some((letter, number)) = text.split_once('-') {
        return letter.len() == 1
            && letter.bytes().all(|b| b.is_ascii_uppercase())
            && (1..3).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit());
    }
    let mut parts = text.split('.');
    let first = parts.next().unwrap_or_default();
    let digits = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit());
    let one_letter = |part: &str| part.len() == 1 && part.chars().all(|c| c.is_ascii_alphabetic());
    // "2a", or "A1", but not "2019a"
    let mixed = |part: &str| {
        part.strip_suffix(|c: char| c.is_ascii_lowercase())
            .is_some_and(|number| digits(number) && number.len() < 4)
            || part
                .strip_prefix(|c: char| c.is_ascii_uppercase())
                .is_some_and(digits)
    };
    let starts = digits(first) && first.len() < 4
        || mixed(first)
        || one_letter(first) && first.starts_with(|c: char| c.is_ascii_uppercase())
        || is_numeral(first) && first.starts_with(char::is_uppercase);
    let rest: Vec<&str> = parts.collect();
    starts
        && rest.len() < 5
        && rest.iter().enumerate().all(|(i, part)| {
            let last = i + 1 == rest.len();
            digits(part) || last && (mixed(part) || one_letter(part)) || is_numeral(part)
        })
}

/// Whether this can be the name of a formula, which stands where others have a number: "ILP",
/// "SDE+", "NLS-2".
pub fn is_formula_name(text: &str) -> bool {
    let signs = |c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || "+-–−*∗'′".contains(c);
    let letters = text.chars().filter(char::is_ascii_uppercase).count();
    text.starts_with(|c: char| c.is_ascii_uppercase())
        && (2..=8).contains(&text.chars().count())
        && letters > 1
        && text.chars().all(signs)
        // "(II)" is one of several cases.
        && !is_numeral(text)
}

/// The same number, however it is written.
pub fn same_label(label: &str) -> String {
    let same = |c: char| match c {
        '′' | '’' => '\'',
        '∗' => '*',
        // Some old fonts have a point that is read as a colon.
        ':' => '.',
        c => c,
    };
    label.chars().map(same).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_known_in_every_form() {
        for (word, means, plural) in [
            ("Theorem", "theorem", false),
            ("THEOREMS", "theorem", true),
            ("Thms", "theorem", true),
            ("Théorème", "theorem", false),
            ("Corollaries", "corollary", true),
            ("Hypotheses", "hypothesis", true),
            ("Lemmata", "lemma", true),
            ("eqs", "equation", true),
        ] {
            let found = name(word);
            assert_eq!(
                (found.means.as_str(), found.plural),
                (means, plural),
                "{word}"
            );
            assert_ne!(found.class, Class::Other, "{word}");
        }
        assert_eq!(name("Setup").class, Class::Other);
        assert_eq!(name("Setups").means, "setup");
        assert_eq!(name("s").means, "s");
    }

    #[test]
    fn numbers_come_in_many_forms() {
        for label in [
            "3", "3.2", "2.1.4", "2.1a", "A", "A.1", "A1", "IV", "IV.2", "2.1'", "2.1′", "3.A",
            "B.2.1",
        ] {
            assert!(is_label(label), "{label}");
        }
        for word in [
            "", "a", "holds", "1997", "The", "3.", ".2", "In", "3..2", "x.1", "3.2.b.1", "'",
            "2019a",
        ] {
            assert!(!is_label(word), "{word}");
        }
    }
}
