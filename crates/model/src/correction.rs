//! What the user has put right about a paper. The index is thrown away when the rules change,
//! and the numbers of its things with it, so a correction holds none of these: it knows its
//! place on the page, and what stood there by its kind and number.

use crate::{Place, ThingKind};

/// What something is, so that nothing else is taken for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// Nothing for an entry of the bibliography.
    pub kind: Option<ThingKind>,
    /// "Lemma". For an entry the first letters of its text.
    pub name: String,
    pub label: String,
}

/// A result, a formula, a section or an entry, as a correction remembers it.
#[derive(Clone, Debug, PartialEq)]
pub struct Anchor {
    pub place: Place,
    /// Nothing if it must not be saved, because the paper has a password.
    pub what: Option<Identity>,
}

/// The words of a reference, with those around them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quote {
    pub before: String,
    pub words: String,
    pub after: String,
}

/// What stood where a reference is corrected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Was {
    /// Words in which nothing was seen. The user has made them a reference.
    Words,
    /// A reference that is written like this. Empty if the index did not know it, as for some
    /// links of the document.
    Reference(String),
    /// A reference, but its words must not be saved.
    Secret,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    /// The proof that begins here proves these, or nothing: then it is no proof.
    Proof { at: Place, of: Vec<Anchor> },
    /// The last line of the proof that begins here.
    ProofEnd { at: Place, end: Place },
    /// From here to there is a proof of these.
    NewProof {
        at: Place,
        of: Vec<Anchor>,
        end: Place,
    },
    /// The last line of a statement.
    StatementEnd { of: Anchor, end: Place },
    /// A result needs something, or does not need it.
    Need {
        of: Anchor,
        on: Anchor,
        /// Of a cited paper: "Theorem 5". Nothing if there is one that must not be saved.
        part: Option<String>,
        needed: bool,
    },
    /// A reference leads there, or nowhere: then it is none.
    Reference {
        /// One for each part of a line.
        places: Vec<Place>,
        was: Was,
        to: Option<Anchor>,
        /// The part of the target that is meant.
        part: String,
        /// Of one that the index did not know.
        quote: Option<Quote>,
    },
}

/// Something that the user has put right.
#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    /// When, in nanoseconds since 1970. No two of a paper have the same, and of two about the
    /// same thing the later one counts.
    pub made: i64,
    pub change: Change,
}

impl Anchor {
    fn without_text(self) -> Self {
        Self { what: None, ..self }
    }
}

impl Change {
    /// What of it may be saved for a paper with a password: places, and nothing that is
    /// written there.
    pub fn without_text(self) -> Self {
        let bare = |all: Vec<Anchor>| all.into_iter().map(Anchor::without_text).collect();
        match self {
            Self::Proof { at, of } => Self::Proof { at, of: bare(of) },
            Self::NewProof { at, of, end } => Self::NewProof {
                at,
                of: bare(of),
                end,
            },
            Self::ProofEnd { .. } => self,
            Self::StatementEnd { of, end } => Self::StatementEnd {
                of: of.without_text(),
                end,
            },
            Self::Need {
                of,
                on,
                part,
                needed,
            } => Self::Need {
                of: of.without_text(),
                on: on.without_text(),
                part: part.filter(String::is_empty),
                needed,
            },
            Self::Reference {
                places, was, to, ..
            } => Self::Reference {
                places,
                was: match was {
                    Was::Words => Was::Words,
                    _ => Was::Secret,
                },
                to: to.map(Anchor::without_text),
                part: String::new(),
                quote: None,
            },
        }
    }

    /// Where it is about something, to go there.
    pub fn place(&self) -> Option<Place> {
        match self {
            Self::Proof { at, .. } | Self::ProofEnd { at, .. } | Self::NewProof { at, .. } => {
                Some(*at)
            }
            Self::StatementEnd { of, .. } | Self::Need { of, .. } => Some(of.place),
            Self::Reference { places, .. } => places.first().copied(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    fn place(page: usize) -> Place {
        let area = Rect {
            left: 1.0,
            top: 2.0,
            right: 3.0,
            bottom: 4.0,
        };
        Place {
            page,
            column: 0,
            area,
        }
    }

    fn anchor(page: usize) -> Anchor {
        let what = Identity {
            kind: None,
            name: "secret".into(),
            label: "secret".into(),
        };
        Anchor {
            place: place(page),
            what: Some(what),
        }
    }

    fn reference(was: Was) -> Change {
        Change::Reference {
            places: vec![place(6), place(7)],
            was,
            to: Some(anchor(8)),
            part: "secret".into(),
            quote: Some(Quote {
                before: "secret".into(),
                words: "secret".into(),
                after: "secret".into(),
            }),
        }
    }

    #[test]
    fn of_a_paper_with_a_password_only_places_are_kept() {
        let (at, end) = (place(1), place(2));
        let need = |part: &str| Change::Need {
            of: anchor(5),
            on: anchor(9),
            part: Some(part.into()),
            needed: true,
        };
        let all = [
            (
                1,
                Change::Proof {
                    at,
                    of: vec![anchor(3)],
                },
            ),
            (1, Change::ProofEnd { at, end }),
            (
                1,
                Change::NewProof {
                    at,
                    of: vec![anchor(3)],
                    end,
                },
            ),
            (4, Change::StatementEnd { of: anchor(4), end }),
            (5, need("secret")),
            (6, reference(Was::Reference("secret".into()))),
        ];
        for (page, change) in all {
            assert_eq!(change.place(), Some(place(page)));
            let bare = change.clone().without_text();
            assert!(!format!("{bare:?}").contains("secret"), "{bare:?}");
            assert_eq!(bare.place(), change.place());
            // Nothing more is lost the second time.
            assert_eq!(bare.clone().without_text(), bare);
        }
        // That nothing was typed is no secret, and neither is that there was no reference.
        let Change::Need { part, .. } = need("").without_text() else {
            unreachable!();
        };
        assert_eq!(part, Some(String::new()));
        let was = |was| match reference(was).without_text() {
            Change::Reference { was, .. } => was,
            _ => unreachable!(),
        };
        assert_eq!(was(Was::Words), Was::Words);
        assert_eq!(was(Was::Reference(String::new())), Was::Secret);
    }
}
