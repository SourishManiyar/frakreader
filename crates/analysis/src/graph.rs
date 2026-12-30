//! What a result needs, as boxes and arrows: the same as the list shows, but each thing is there
//! only once, however many need it. Where they stand is not decided here (`layers`).

use std::collections::{HashMap, HashSet};

use frakreader_model::Index;

use crate::depends::{Dependencies, Need, Needs, On};

/// What is shown beside the results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub papers: bool,
    pub formulas: bool,
}

impl Shown {
    fn has(self, on: &On) -> bool {
        match on {
            On::Result(_) => true,
            On::Other(_) => self.formulas,
            On::Paper(..) => self.papers,
        }
    }
}

/// What a box does not show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    pub papers: usize,
    pub formulas: usize,
    pub doubtful: usize,
}

/// One box needs another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrow {
    /// By their number in [`Graph::boxes`].
    pub from: usize,
    pub to: usize,
    /// The number of the need among [`Needs::all`] of the box it leaves.
    pub need: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    /// The result that was asked about first, then results in the order in which they are met, then
    /// papers and formulas.
    pub boxes: Vec<On>,
    pub arrows: Vec<Arrow>,
    /// What each result needs. The results are the first ones of the boxes.
    pub needs: Vec<Needs>,
    /// For each result what is not drawn.
    pub hidden: Vec<Hidden>,
}

impl Graph {
    pub fn new(depends: &Dependencies, index: &Index, top: usize, shown: Shown) -> Self {
        let mut graph = Self::default();
        let mut known: HashMap<On, usize> = HashMap::new();
        for (of, needs) in depends.tree(index, top) {
            known.insert(On::Result(of), graph.boxes.len());
            graph.boxes.push(On::Result(of));
            graph.needs.push(needs);
        }
        for from in 0..graph.needs.len() {
            let mut hidden = Hidden {
                doubtful: graph.needs[from].doubtful.len(),
                ..Hidden::default()
            };
            let mut papers = HashSet::new();
            for (number, need) in graph.needs[from].all.iter().enumerate() {
                if !shown.has(&need.on) {
                    match need.on {
                        // Several places in a paper are still one.
                        On::Paper(entry, _) => hidden.papers += usize::from(papers.insert(entry)),
                        _ => hidden.formulas += 1,
                    }
                    continue;
                }
                let to = *known.entry(need.on.clone()).or_insert_with(|| {
                    graph.boxes.push(need.on.clone());
                    graph.boxes.len() - 1
                });
                graph.arrows.push(Arrow {
                    from,
                    to,
                    need: number,
                });
            }
            graph.hidden.push(hidden);
        }
        graph
    }

    /// What an arrow stands for.
    pub fn need(&self, arrow: usize) -> Option<&Need> {
        let arrow = self.arrows.get(arrow)?;
        self.needs.get(arrow.from)?.all.get(arrow.need)
    }

    pub fn pairs(&self) -> Vec<(usize, usize)> {
        self.arrows
            .iter()
            .map(|arrow| (arrow.from, arrow.to))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Aim, ThingKind};

    use super::*;
    use crate::depends::tests::Paper;

    const RESULTS: Shown = Shown {
        papers: false,
        formulas: false,
    };
    const ALL: Shown = Shown {
        papers: true,
        formulas: true,
    };

    fn graph(paper: &Paper, top: usize, shown: Shown) -> Graph {
        Graph::new(&Dependencies::new(&paper.index), &paper.index, top, shown)
    }

    /// Theorem 0 needs 1 and 2, which both need 3. 2 needs a formula and a paper as well.
    fn diamond() -> Paper {
        let mut paper = Paper::default();
        let all: Vec<usize> = ["0", "1", "2", "3"]
            .map(|label| paper.result(label, 1))
            .into();
        let formula = paper.thing(ThingKind::Equation, "(1)", 1);
        paper.proof(&[all[0]], 95, 3, &[all[1], all[2]]);
        paper.proof(&[all[1]], 95, 3, &[all[3]]);
        let line = paper.lines;
        paper.proof(&[all[2]], 95, 5, &[all[3], formula]);
        paper.mention(line + 2, Aim::Entry(0), 95);
        paper.mention(line + 3, Aim::Thing(all[0]), 40);
        paper
    }

    #[test]
    fn what_is_needed_twice_is_one_box_with_two_arrows() {
        let graph = graph(&diamond(), 0, RESULTS);
        assert_eq!(graph.boxes, [0, 1, 2, 3].map(On::Result));
        assert_eq!(graph.pairs(), [(0, 1), (0, 2), (1, 3), (2, 3)]);
        for arrow in 0..graph.arrows.len() {
            let to = &graph.boxes[graph.arrows[arrow].to];
            assert_eq!(&graph.need(arrow).unwrap().on, to);
        }
        assert_eq!(graph.need(4), None);
    }

    #[test]
    fn what_is_not_shown_is_counted() {
        let hidden = |shown| graph(&diamond(), 0, shown).hidden[2];
        let count = |papers, formulas| Hidden {
            papers,
            formulas,
            doubtful: 1,
        };
        assert_eq!(hidden(RESULTS), count(1, 1));
        assert_eq!(hidden(ALL), count(0, 0));
        let papers = Shown {
            papers: true,
            ..RESULTS
        };
        assert_eq!(hidden(papers), count(0, 1));
        let all = graph(&diamond(), 0, ALL);
        assert_eq!(all.boxes[4..], [On::Other(4), On::Paper(0, String::new())]);
        assert_eq!(all.pairs()[4..], [(2, 4), (2, 5)]);
    }

    /// [16, Theorem 5] and [16, Lemma 2] are two things that are needed, but one paper.
    #[test]
    fn several_places_in_a_paper_are_counted_as_one() {
        let mut paper = Paper::default();
        for label in ["16", "39"] {
            paper.index.entries.push(frakreader_model::Entry {
                label: label.into(),
                text: String::new(),
                arxiv: None,
                doi: None,
                authors: String::new(),
                title: String::new(),
                start: crate::depends::tests::place(900),
                free: f32::INFINITY,
                end: crate::depends::tests::place(900),
            });
        }
        let a = paper.result("1", 1);
        let line = paper.lines;
        paper.proof(&[a], 95, 6, &[]);
        let places = [(0, "Theorem 5"), (0, "Lemma 2"), (1, ""), (0, "")];
        for (at, (entry, part)) in places.into_iter().enumerate() {
            let number = paper.mention(line + at, Aim::Entry(entry), 95);
            paper.index.mentions[number].part = part.into();
        }
        assert_eq!(graph(&paper, a, RESULTS).hidden[0].papers, 2);
        assert_eq!(graph(&paper, a, ALL).arrows.len(), 4);
    }

    #[test]
    fn a_circle_has_an_arrow_back() {
        let mut paper = Paper::default();
        let (a, b) = (paper.result("1", 1), paper.result("2", 1));
        paper.proof(&[a], 95, 2, &[b]);
        paper.proof(&[b], 95, 2, &[a]);
        assert_eq!(graph(&paper, b, RESULTS).pairs(), [(0, 1), (1, 0)]);
    }
}
