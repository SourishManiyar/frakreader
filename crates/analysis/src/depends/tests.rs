use std::time::Duration;

use frakreader_model::{Entry, Note, Proof, Rect, Thing};

use super::*;

/// A line on a page, so that everything has an order.
pub fn place(line: usize) -> Place {
    let top = 10.0 * (line % 50) as f32;
    Place {
        page: line / 50,
        column: 0,
        area: Rect {
            left: 0.0,
            top,
            right: 100.0,
            bottom: top + 8.0,
        },
    }
}

/// A paper written down line by line.
#[derive(Default)]
pub struct Paper {
    pub index: Index,
    pub lines: usize,
}

impl Paper {
    pub fn thing(&mut self, kind: ThingKind, label: &str, lines: usize) -> usize {
        self.index.things.push(Thing {
            kind,
            name: if kind == ThingKind::Result {
                "Lemma".into()
            } else {
                String::new()
            },
            label: label.into(),
            title: String::new(),
            start: place(self.lines),
            free: f32::INFINITY,
            end: place(self.lines + lines - 1),
            also: Vec::new(),
            inside: None,
        });
        self.lines += lines;
        self.index.things.len() - 1
    }

    pub fn result(&mut self, label: &str, lines: usize) -> usize {
        self.thing(ThingKind::Result, label, lines)
    }

    /// A reference in this line.
    pub fn mention(&mut self, line: usize, aim: Aim, confidence: u8) -> usize {
        self.index.mentions.push(Mention {
            places: vec![place(line)],
            text: String::new(),
            part: String::new(),
            aim: Some(aim),
            confidence,
            source: Source::Inferred,
            sentence: "By this.".into(),
            at: 0..2,
        });
        self.index.mentions.len() - 1
    }

    /// A proof of so many lines, with a reference in each of the first ones.
    pub fn proof(&mut self, of: &[usize], confidence: u8, lines: usize, to: &[usize]) {
        for (line, to) in to.iter().enumerate() {
            self.mention(self.lines + line, Aim::Thing(*to), 95);
        }
        self.index.proofs.push(Proof {
            of: of.to_vec(),
            confidence,
            start: place(self.lines),
            end: place(self.lines + lines - 1),
            named: false,
        });
        self.lines += lines;
    }

    pub fn needs(&self, of: usize) -> Needs {
        Dependencies::new(&self.index).needs(&self.index, of)
    }

    /// What a result needs, in short.
    pub fn on(&self, of: usize) -> Vec<On> {
        self.needs(of).all.into_iter().map(|need| need.on).collect()
    }
}

#[test]
fn each_need_is_there_once_with_all_that_says_so() {
    let mut paper = Paper::default();
    let (a, b) = (paper.result("1", 1), paper.result("2", 1));
    let c = paper.result("3", 2);
    let stated = paper.mention(3, Aim::Thing(a), 95);
    paper.proof(&[c], 95, 5, &[b, a, a, c]);
    // After the proof is outside of it.
    paper.mention(paper.lines, Aim::Thing(b), 95);
    let needs = paper.needs(c);
    assert_eq!(needs.proofs, [0]);
    let marks: Vec<_> = needs
        .all
        .iter()
        .map(|need| {
            (
                need.on.clone(),
                need.mentions.clone(),
                need.in_statement,
                need.in_proof,
            )
        })
        .collect();
    assert_eq!(
        marks,
        [
            (
                On::Result(a),
                vec![stated, stated + 2, stated + 3],
                true,
                true
            ),
            (On::Result(b), vec![stated + 1], false, true),
        ]
    );
    assert!(paper.needs(a).all.is_empty() && paper.needs(a).proofs.is_empty());
}

#[test]
fn doubtful_references_are_apart_and_links_are_not_doubtful() {
    let mut paper = Paper::default();
    let (a, b) = (paper.result("1", 1), paper.result("2", 1));
    let line = paper.lines;
    paper.proof(&[b], 95, 4, &[]);
    paper.mention(line, Aim::Thing(a), SHOWN - 1);
    let needs = paper.needs(b);
    assert!(needs.all.is_empty());
    assert_eq!(needs.doubtful.len(), 1);
    assert_eq!(needs.doubtful[0].on, On::Result(a));
    assert_eq!(needs.doubtful[0].mentions, [0]);
    assert!(needs.doubtful[0].in_proof && !needs.doubtful[0].in_statement);
    // Twice the same is one need, and nothing if another reference to it is sure.
    paper.mention(line + 1, Aim::Thing(a), SHOWN - 1);
    assert_eq!(paper.needs(b).doubtful[0].mentions, [0, 1]);
    paper.index.mentions[1].confidence = SHOWN;
    let needs = paper.needs(b);
    assert_eq!((needs.all.len(), needs.doubtful.len()), (1, 0));
    assert_eq!(needs.all[0].mentions, [1]);
    paper.index.mentions.pop();
    paper.index.mentions[0].source = Source::Link;
    let needs = paper.needs(b);
    assert_eq!((needs.all.len(), needs.doubtful.len()), (1, 0));
    paper.index.mentions[0].source = Source::Inferred;
    paper.index.mentions[0].confidence = SHOWN;
    assert_eq!(paper.needs(b).all.len(), 1);
    // A line of the table of contents is no reference.
    paper.index.mentions[0].sentence.clear();
    assert!(paper.needs(b).all.is_empty());
}

#[test]
fn a_proof_without_an_owner_is_not_used_unless_it_is_inside_of_another_one() {
    let mut paper = Paper::default();
    let (a, b) = (paper.result("1", 1), paper.result("2", 1));
    paper.proof(&[], 0, 3, &[a]);
    paper.proof(&[b], SHOWN - 1, 3, &[a]);
    let needs = paper.needs(b);
    assert!(needs.all.is_empty() && needs.proofs.is_empty());
    // "Proof of the claim" in the middle of a proof.
    paper.index.proofs[0].of = vec![b];
    paper.index.proofs[0].confidence = SHOWN;
    paper.index.proofs[1] = Proof {
        of: Vec::new(),
        confidence: 0,
        ..paper.index.proofs[0].clone()
    };
    assert_eq!(paper.on(b), [On::Result(a)]);
}

#[test]
fn formulas_belong_to_what_they_are_in() {
    let mut paper = Paper::default();
    let a = paper.result("1", 3);
    paper.lines -= 1;
    let inside = paper.thing(ThingKind::Equation, "1.1", 1);
    paper.index.things[inside].inside = Some(a);
    let item = paper.thing(ThingKind::Item, "ii", 1);
    paper.index.things[item].inside = Some(a);
    let free = paper.thing(ThingKind::Equation, "1.2", 1);
    let first = paper.lines;
    paper.proof(&[a], 95, 4, &[inside]);
    paper.lines = first + 2;
    let in_proof = paper.thing(ThingKind::Equation, "1.3", 1);
    paper.lines = first + 4;
    let b = paper.result("2", 1);
    let section = paper.thing(ThingKind::Section, "4", 1);
    paper.proof(&[b], 95, 9, &[inside, item, free, in_proof, section]);
    let needs = paper.needs(b);
    let found: Vec<_> = needs
        .all
        .iter()
        .map(|need| (need.on.clone(), need.proof_of))
        .collect();
    // A formula and a part of a result are that result, and sections are not listed.
    assert_eq!(
        found,
        [
            (On::Result(a), None),
            (On::Other(free), None),
            (On::Other(in_proof), Some(a))
        ]
    );
    assert_eq!(needs.all[0].mentions.len(), 2);
    // Nothing depends on its own formulas.
    paper.mention(first + 3, Aim::Thing(in_proof), 95);
    assert!(paper.on(a).is_empty());
}

#[test]
fn a_result_in_a_proof_has_its_own_references() {
    let mut paper = Paper::default();
    let (a, b, c) = (
        paper.result("1", 1),
        paper.result("2", 1),
        paper.result("3", 1),
    );
    let first = paper.lines;
    paper.proof(&[c], 95, 10, &[a]);
    paper.lines = first + 3;
    let claim = paper.result("4", 1);
    paper.proof(&[claim], 95, 2, &[b]);
    let needs = paper.needs(c);
    let found: Vec<_> = needs
        .all
        .iter()
        .map(|n| (n.on.clone(), n.stated, n.in_proof))
        .collect();
    assert_eq!(
        found,
        [
            (On::Result(a), false, true),
            (On::Result(claim), true, true)
        ]
    );
    assert_eq!(paper.on(claim), [On::Result(b)]);
}

#[test]
fn papers_are_told_apart_by_what_is_meant_of_them() {
    let mut paper = Paper::default();
    paper.index.entries.push(Entry {
        label: "12".into(),
        text: String::new(),
        arxiv: None,
        doi: None,
        authors: String::new(),
        title: String::new(),
        start: place(900),
        free: f32::INFINITY,
        end: place(900),
    });
    let a = paper.result("1", 1);
    let line = paper.lines;
    paper.proof(&[a], 95, 5, &[]);
    for (at, part) in ["Theorem 5", "", "Theorem 5 "].iter().enumerate() {
        let number = paper.mention(line + at, Aim::Entry(0), 95);
        paper.index.mentions[number].part = (*part).into();
    }
    assert_eq!(
        paper.on(a),
        [
            On::Paper(0, "Theorem 5".into()),
            On::Paper(0, String::new())
        ]
    );
}

#[test]
fn one_proof_of_two_results_counts_for_both() {
    let mut paper = Paper::default();
    let (a, b, c) = (
        paper.result("1", 1),
        paper.result("2", 1),
        paper.result("3", 1),
    );
    paper.proof(&[b, c], 95, 3, &[a, b]);
    assert_eq!(paper.on(b), [On::Result(a)]);
    assert_eq!(paper.on(c), [On::Result(a), On::Result(b)]);
}

#[test]
fn a_circle_ends() {
    let mut paper = Paper::default();
    let (a, b) = (paper.result("1", 1), paper.result("2", 1));
    paper.proof(&[a], 95, 2, &[b]);
    paper.proof(&[b], 95, 2, &[a, b]);
    let tree = Dependencies::new(&paper.index).tree(&paper.index, a);
    let order: Vec<usize> = tree.iter().map(|(of, _)| *of).collect();
    assert_eq!(order, [a, b]);
    assert_eq!(tree[1].1.all[0].on, On::Result(a));
}

/// Numbers that look random and are the same on every run (xorshift).
pub struct Chance(pub u64);

impl Chance {
    pub fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }
}

/// Papers in which anything refers to anything, also to itself and in circles, with proofs in
/// proofs, and places that make no sense.
pub fn made_up(chance: &mut Chance, results: usize) -> Paper {
    let mut paper = Paper::default();
    for number in 0..results {
        let kind = match chance.below(6) {
            0 => ThingKind::Equation,
            _ => ThingKind::Result,
        };
        let lines = 1 + chance.below(3);
        let thing = paper.thing(kind, &number.to_string(), lines);
        if thing > 0 && kind == ThingKind::Equation {
            let of = chance.below(thing);
            let is_result = paper.index.things[of].kind == ThingKind::Result;
            paper.index.things[thing].inside = (is_result && chance.below(2) == 0).then_some(of);
        }
        let to: Vec<usize> = (0..chance.below(5))
            .map(|_| chance.below(results))
            .collect();
        let mut of = vec![chance.below(thing + 1)];
        of.retain(|of| paper.index.things[*of].kind == ThingKind::Result && chance.below(8) > 0);
        let lines = 5 + chance.below(6);
        paper.proof(&of, 60 + chance.below(40) as u8, lines, &to);
        if chance.below(4) == 0 {
            // The next result is stated in the middle of this proof.
            paper.lines -= chance.below(lines);
        }
    }
    paper
}

#[test]
fn whatever_refers_to_whatever_it_ends_and_each_is_there_once() {
    let mut chance = Chance(0x9e37_79b9_7f4a_7c15);
    for _ in 0..300 {
        let results = 1 + chance.below(40);
        let paper = made_up(&mut chance, results);
        let depends = Dependencies::new(&paper.index);
        for top in 0..results {
            let tree = depends.tree(&paper.index, top);
            let of: HashSet<usize> = tree.iter().map(|(of, _)| *of).collect();
            assert_eq!(of.len(), tree.len());
            assert_eq!(tree[0].0, top);
            for (of, needs) in &tree {
                let on: HashSet<&On> = needs.all.iter().map(|need| &need.on).collect();
                assert_eq!(on.len(), needs.all.len());
                assert!(!on.contains(&On::Result(*of)), "it needs itself");
                assert_eq!(*needs, depends.needs(&paper.index, *of));
                for need in &needs.all {
                    assert!(need.in_statement || need.in_proof);
                    assert!(need.stated || !need.mentions.is_empty());
                    let is_there = |result| tree.iter().any(|(of, _)| *of == result);
                    assert!(!matches!(need.on, On::Result(result) if !is_there(result)));
                }
            }
        }
    }
}

#[test]
fn a_paper_with_thousands_of_results_takes_no_time() {
    let paper = made_up(&mut Chance(7), 5000);
    let start = std::time::Instant::now();
    let depends = Dependencies::new(&paper.index);
    let tree = depends.tree(&paper.index, 0);
    let most = (0..200)
        .map(|top| depends.tree(&paper.index, top).len())
        .max();
    assert!(!tree.is_empty() && most > Some(500), "{most:?}");
    // It takes a few milliseconds. This only notices if the time grows with the square.
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "{:?}",
        start.elapsed()
    );
}

/// "Case 1" in a proof: what it refers to is needed by what is proved.
#[test]
fn a_case_is_a_part_of_the_proof() {
    let mut paper = Paper::default();
    let (first, second) = (paper.result("1", 1), paper.result("2", 1));
    let from = paper.lines;
    let case = paper.result("I", 3);
    paper.index.things[case].name = "Case".into();
    paper.index.things[case].start = place(from + 1);
    paper.lines = from;
    paper.proof(&[second], 95, 4, &[]);
    paper.mention(from + 2, Aim::Thing(first), 95);
    paper.mention(from + 3, Aim::Thing(case), 95);
    let needs = Dependencies::new(&paper.index).needs(&paper.index, second);
    let on: Vec<&On> = needs.all.iter().map(|need| &need.on).collect();
    assert_eq!(on, [&On::Result(first)]);
    assert!(needs.all[0].in_proof && !needs.all[0].stated);
}

/// What a footnote refers to belongs to the place where the text refers to the footnote.
#[test]
fn a_footnote_belongs_to_where_its_mark_is() {
    let mut paper = Paper::default();
    let (first, second) = (paper.result("1", 2), paper.result("2", 2));
    let other = paper.result("3", 2);
    paper.proof(&[second], 95, 10, &[]);
    let line = paper.lines - 3;
    paper.mention(line, Aim::Thing(other), 95);
    assert_eq!(paper.on(second), [On::Result(other)]);
    let note = |mark| Note {
        place: Place {
            area: Rect {
                bottom: place(line + 1).area.bottom,
                ..place(line).area
            },
            ..place(line)
        },
        mark,
    };
    paper.index.notes = vec![note(Some(place(0)))];
    assert_eq!(
        (paper.on(first), paper.on(second)),
        (vec![On::Result(other)], vec![])
    );
    paper.index.notes = vec![note(Some(place(line - 2)))];
    assert_eq!(paper.on(second), [On::Result(other)]);
    // Those of other pages do not matter.
    let elsewhere = |page| Note {
        place: Place {
            page,
            ..note(None).place
        },
        mark: None,
    };
    let (own, page) = (note(Some(place(0))), note(None).place.page);
    paper.index.notes = vec![own, elsewhere(page + 1), elsewhere(page + 2)];
    assert_eq!(paper.on(first), [On::Result(other)]);
    if page > 0 {
        paper.index.notes = vec![elsewhere(page - 1), own];
        assert_eq!(paper.on(first), [On::Result(other)]);
    }
    // Nobody knows to what it belongs.
    paper.index.notes = vec![note(None)];
    assert_eq!((paper.on(first), paper.on(second)), (vec![], vec![]));
    // The lines above and below it are not in it.
    paper.mention(line - 1, Aim::Thing(first), 95);
    paper.mention(line + 2, Aim::Thing(first), 95);
    assert_eq!(paper.on(second), [On::Result(first)]);
}
