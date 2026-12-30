//! What a result needs: the results, formulas and papers that its statement and its proof
//! refer to, and what those need in turn. Nothing of this is computed until it is asked for.
//!
//! What is meant is what the paper says. "By the previous lemma" is not found.

use std::collections::{HashMap, HashSet};

use frakreader_model::{Aim, Index, Mention, Note, Place, Source, ThingKind};

use crate::index::{SHOWN, is_division};

/// Something that a result needs.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum On {
    /// One of [`Index::things`] that is a result, and has needs of its own.
    Result(usize),
    /// A formula or an algorithm, also one of [`Index::things`].
    Other(usize),
    /// An entry of the bibliography, and what is meant of it: "Theorem 5".
    Paper(usize, String),
}

/// One need, with all that says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub on: On,
    /// By their number in [`Index::mentions`], in the order of reading.
    pub mentions: Vec<usize>,
    /// The statement refers to it, and so does the proof.
    pub in_statement: bool,
    pub in_proof: bool,
    /// It is stated in the middle of the proof.
    pub stated: bool,
    /// The result whose proof holds this formula.
    pub proof_of: Option<usize>,
    /// It is here because the user has said so. If nothing in the paper does, there are no
    /// mentions either.
    pub by_hand: bool,
}

/// What one result needs at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Its proofs, by their number in [`Index::proofs`].
    pub proofs: Vec<usize>,
    /// Those of the statement first, then in the order of reading.
    pub all: Vec<Need>,
    /// What it may need as well, by references that are too doubtful to be listed with those.
    /// Nothing that is there already.
    pub doubtful: Vec<Need>,
}

/// What a place in the paper belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Home {
    Statement(usize),
    Proof(usize),
}

/// A position in the order of reading.
type At = (usize, u8, f32);

struct Span {
    from: At,
    to: At,
    home: Home,
}

fn compare(a: &At, b: &At) -> std::cmp::Ordering {
    (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2))
}

fn middle(place: &Place) -> At {
    let height = (place.area.top + place.area.bottom) / 2.0;
    (place.page, place.column, height)
}

/// The position that a reference counts for. In a footnote that is where the text refers to it, and
/// nothing if that is not known.
fn home_of(index: &Index, place: &Place) -> Option<At> {
    let at = middle(place);
    let from = index
        .notes
        .partition_point(|note| note.place.page < place.page);
    let mut here = index.notes[from..]
        .iter()
        .take_while(|note| note.place.page == place.page);
    let inside = |note: &&Note| {
        let area = &note.place.area;
        note.place.column == place.column && (area.top..=area.bottom).contains(&at.2)
    };
    match here.find(inside) {
        Some(note) => note.mark.as_ref().map(middle),
        None => Some(at),
    }
}

/// Finds what belongs together in a paper, to be asked about its results.
#[derive(Clone, Debug, Default)]
pub struct Dependencies {
    /// For each result the mentions in its statement and in its proofs.
    statement: HashMap<usize, Vec<usize>>,
    proof: HashMap<usize, Vec<usize>>,
    /// For each result those that are stated in its proofs.
    stated: HashMap<usize, Vec<usize>>,
    proofs: HashMap<usize, Vec<usize>>,
    /// The results whose proof holds a formula, or a part such as "Case 1".
    formulas: HashMap<usize, Vec<usize>>,
}

impl Dependencies {
    pub fn new(index: &Index) -> Self {
        let mut found = Self::default();
        let mut spans: Vec<Span> = Vec::new();
        let span = |start: &Place, end: &Place, home| Span {
            from: (start.page, start.column, start.area.top - 1.0),
            to: (end.page, end.column, end.area.bottom + 1.0),
            home,
        };
        for (number, thing) in index.things.iter().enumerate() {
            if thing.kind == ThingKind::Result {
                spans.push(span(&thing.start, &thing.end, Home::Statement(number)));
            }
        }
        for (number, proof) in index.proofs.iter().enumerate() {
            // What nobody knows the owner of may be a part of the proof around it.
            if proof.of.is_empty() || proof.confidence < SHOWN {
                continue;
            }
            spans.push(span(&proof.start, &proof.end, Home::Proof(number)));
            for of in &proof.of {
                found.proofs.entry(*of).or_default().push(number);
            }
        }
        spans.sort_by(|a, b| compare(&a.from, &b.from).then(compare(&b.to, &a.to)));

        // Everything that has to be put into one of these: mentions, results and formulas.
        enum What {
            Mention(usize),
            Thing(usize),
        }
        let mut places: Vec<(At, What)> = Vec::new();
        for (number, mention) in index.mentions.iter().enumerate() {
            // A line of the table of contents, or a result that is stated once more.
            if let Some(place) = mention
                .places
                .first()
                .filter(|_| !mention.sentence.is_empty())
            {
                places.extend(home_of(index, place).map(|at| (at, What::Mention(number))));
            }
        }
        for (number, thing) in index.things.iter().enumerate() {
            if matches!(thing.kind, ThingKind::Result | ThingKind::Equation) {
                places.push((middle(&thing.start), What::Thing(number)));
            }
        }
        places.sort_by(|a, b| compare(&a.0, &b.0));

        let mut spans = spans.into_iter().peekable();
        let mut open: Vec<Span> = Vec::new();
        for (at, what) in places {
            while let Some(span) = spans.next_if(|span| compare(&span.from, &at).is_le()) {
                open.push(span);
            }
            open.retain(|span| compare(&span.to, &at).is_ge());
            // The innermost one is the one that began last.
            let own = |span: &&Span| !matches!(&what, What::Thing(thing) if span.home == Home::Statement(*thing));
            let mut home = open.iter().rev().find(own).map(|span| span.home);
            let proof = open.iter().rev().map(|span| span.home);
            let proof = proof.clone().find(|home| matches!(home, Home::Proof(_)));
            // "Case 1" in a proof is a part of it.
            if let (Some(Home::Statement(of)), Some(proof)) = (home, proof)
                && is_division(&index.things[of])
            {
                home = Some(proof);
            }
            match (what, home) {
                (_, None) => {}
                (What::Mention(mention), Some(Home::Statement(of))) => {
                    found.statement.entry(of).or_default().push(mention);
                }
                (What::Mention(mention), Some(Home::Proof(proof))) => {
                    for of in &index.proofs[proof].of {
                        found.proof.entry(*of).or_default().push(mention);
                    }
                }
                (What::Thing(_), Some(Home::Statement(_))) => {}
                (What::Thing(thing), Some(Home::Proof(proof))) => {
                    let of = &index.proofs[proof].of;
                    let is_part = is_division(&index.things[thing]);
                    if is_part || index.things[thing].kind == ThingKind::Equation {
                        found.formulas.insert(thing, of.clone());
                        continue;
                    }
                    for of in of.iter().filter(|of| **of != thing) {
                        found.stated.entry(*of).or_default().push(thing);
                    }
                }
            }
        }
        found
    }

    /// What a mention says that this result needs. Nothing for a section, a figure, an address,
    /// or a part of the result itself.
    fn on(&self, index: &Index, of: usize, mention: &Mention) -> Option<(On, Option<usize>)> {
        let number = match mention.aim.as_ref()? {
            Aim::Entry(entry) => {
                return Some((On::Paper(*entry, mention.part.trim().to_owned()), None));
            }
            Aim::Web(_) => return None,
            Aim::Thing(number) => *number,
        };
        let thing = index.things.get(number)?;
        let result = match thing.kind {
            ThingKind::Result => Some(number),
            ThingKind::Item | ThingKind::Equation => thing.inside,
            ThingKind::Algorithm => None,
            ThingKind::Section | ThingKind::Figure | ThingKind::Table => return None,
        };
        if let Some(result) = result {
            if self
                .formulas
                .get(&result)
                .is_some_and(|own| own.contains(&of))
            {
                return None;
            }
            return (result != of).then_some((On::Result(result), None));
        }
        if thing.kind == ThingKind::Item {
            return None;
        }
        let within = self.formulas.get(&number).map_or(&[][..], Vec::as_slice);
        (!within.contains(&of)).then(|| (On::Other(number), within.first().copied()))
    }

    /// What this result needs at once, each only one time.
    pub fn needs(&self, index: &Index, of: usize) -> Needs {
        let list = |map: &HashMap<usize, Vec<usize>>| map.get(&of).cloned().unwrap_or_default();
        let mut needs = Needs {
            proofs: list(&self.proofs),
            ..Needs::default()
        };
        let mut known: HashMap<On, usize> = HashMap::new();
        let add = |list: &mut Vec<Need>, known: &mut HashMap<On, usize>, on: On, proof_of| {
            *known.entry(on.clone()).or_insert_with(|| {
                list.push(Need {
                    on,
                    mentions: Vec::new(),
                    in_statement: false,
                    in_proof: false,
                    stated: false,
                    proof_of,
                    by_hand: false,
                });
                list.len() - 1
            })
        };
        let mut doubtful = Vec::new();
        let parts = [(list(&self.statement), true), (list(&self.proof), false)];
        for (mentions, in_statement) in parts {
            for number in mentions {
                let mention = &index.mentions[number];
                let Some((on, proof_of)) = self.on(index, of, mention) else {
                    continue;
                };
                if mention.source != Source::Link && mention.confidence < SHOWN {
                    doubtful.push((on, proof_of, number, in_statement));
                    continue;
                }
                let at = add(&mut needs.all, &mut known, on, proof_of);
                let need = &mut needs.all[at];
                need.mentions.push(number);
                need.in_statement |= in_statement;
                need.in_proof |= !in_statement;
            }
        }
        for thing in list(&self.stated) {
            let at = add(&mut needs.all, &mut known, On::Result(thing), None);
            (needs.all[at].in_proof, needs.all[at].stated) = (true, true);
        }
        let mut known_doubtful = HashMap::new();
        for (on, proof_of, number, in_statement) in doubtful {
            if known.contains_key(&on) {
                continue;
            }
            let at = add(&mut needs.doubtful, &mut known_doubtful, on, proof_of);
            let need = &mut needs.doubtful[at];
            need.mentions.push(number);
            need.in_statement |= in_statement;
            need.in_proof |= !in_statement;
        }
        self.put_right(index, of, &mut needs);
        needs
    }

    /// What the user has said about these needs comes last.
    fn put_right(&self, index: &Index, of: usize, needs: &mut Needs) {
        for own in index.by_hand.needs.iter().filter(|own| own.of == of) {
            let (on, proof_of) = match own.on {
                Aim::Entry(entry) => (On::Paper(entry, own.part.clone()), None),
                Aim::Thing(thing) if index.things[thing].kind == ThingKind::Result => {
                    (On::Result(thing), None)
                }
                Aim::Thing(thing) => {
                    let within = self.formulas.get(&thing);
                    (On::Other(thing), within.and_then(|of| of.first().copied()))
                }
                Aim::Web(_) => continue,
            };
            if !own.needed {
                needs.all.retain(|need| need.on != on);
                needs.doubtful.retain(|need| need.on != on);
                continue;
            }
            // The rules may say the same by now.
            if needs.all.iter().any(|need| need.on == on) {
                continue;
            }
            let doubtful = needs.doubtful.iter().position(|need| need.on == on);
            let known = doubtful.map(|at| needs.doubtful.remove(at));
            let bare = Need {
                on,
                mentions: Vec::new(),
                in_statement: false,
                in_proof: false,
                stated: false,
                proof_of,
                by_hand: true,
            };
            needs.all.push(Need {
                by_hand: true,
                ..known.unwrap_or(bare)
            });
        }
    }

    /// Everything that a result needs, also what is needed by something it needs. The result
    /// itself comes first, and each only once, so this ends also where results refer to each
    /// other in a circle.
    pub fn tree(&self, index: &Index, top: usize) -> Vec<(usize, Needs)> {
        let mut found = Vec::new();
        let mut known = HashSet::from([top]);
        let mut waiting = std::collections::VecDeque::from([top]);
        while let Some(of) = waiting.pop_front() {
            let needs = self.needs(index, of);
            for need in &needs.all {
                if let On::Result(result) = need.on
                    && known.insert(result)
                {
                    waiting.push_back(result);
                }
            }
            found.push((of, needs));
        }
        found
    }
}

#[cfg(test)]
pub(crate) mod tests;
