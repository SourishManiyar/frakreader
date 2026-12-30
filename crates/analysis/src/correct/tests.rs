use frakreader_model::Entry;

use super::*;
use crate::depends::Needs;
use crate::depends::tests::{Chance, Paper, made_up, place};

fn numbered(changes: &[Change]) -> Vec<Correction> {
    let all = changes.iter().cloned().enumerate();
    all.map(|(made, change)| Correction {
        made: made as i64,
        change,
    })
    .collect()
}

fn apply(index: &Index, changes: &[Change]) -> Corrected {
    correct(&Arc::new(index.clone()), &numbered(changes))
}

/// It has to be applied without a complaint.
fn done(index: &Index, changes: &[Change]) -> Arc<Index> {
    let corrected = apply(index, changes);
    assert_eq!(corrected.failed, []);
    corrected.index
}

fn thing(index: &Index, number: usize) -> Anchor {
    anchor(index, &Aim::Thing(number)).unwrap()
}

fn on(index: &Index, of: usize) -> Vec<On> {
    let needs = needs(index, of).all.into_iter();
    needs.map(|need| need.on).collect()
}

fn needs(index: &Index, of: usize) -> Needs {
    Dependencies::new(index).needs(index, of)
}

/// Lemmas 1 to 3, each of one line, and a proof of the last one that refers to the first.
fn three() -> (Paper, [usize; 3]) {
    let mut paper = Paper::default();
    let all = ["1", "2", "3"].map(|label| paper.result(label, 1));
    paper.proof(&[all[2]], 95, 10, &[all[0]]);
    name_mentions(&mut paper);
    (paper, all)
}

/// The mentions of the made-up papers have no words.
fn name_mentions(paper: &mut Paper) {
    let Index {
        mentions, things, ..
    } = &mut paper.index;
    for mention in mentions {
        if let Some(Aim::Thing(thing)) = mention.aim {
            mention.text = format!("Lemma {}", things[thing].label);
        }
    }
}

fn entry(label: &str, text: &str, line: usize) -> Entry {
    Entry {
        label: label.into(),
        text: text.into(),
        arxiv: None,
        doi: None,
        authors: String::new(),
        title: String::new(),
        start: place(line),
        free: f32::INFINITY,
        end: place(line),
    }
}

fn need(index: &Index, of: usize, on: usize, needed: bool) -> Change {
    Change::Need {
        of: thing(index, of),
        on: thing(index, on),
        part: Some(String::new()),
        needed,
    }
}

fn reference(index: &Index, mention: usize, to: Option<usize>) -> Change {
    let mention = &index.mentions[mention];
    Change::Reference {
        places: mention.places.clone(),
        was: Was::Reference(mention.text.clone()),
        to: to.map(|to| thing(index, to)),
        part: String::new(),
        quote: None,
    }
}

#[test]
fn without_corrections_it_is_the_same_index_in_memory() {
    let (paper, [a, ..]) = three();
    let index = Arc::new(paper.index);
    assert!(Arc::ptr_eq(&index, &correct(&index, &[]).index));
    // Also if none of them could be applied.
    let gone = Change::StatementEnd {
        of: Anchor {
            place: place(77),
            ..thing(&index, a)
        },
        end: place(78),
    };
    let corrected = correct(&index, &numbered(&[gone]));
    assert_eq!(corrected.failed, [(0, Why::NotThere)]);
    assert!(Arc::ptr_eq(&index, &corrected.index));
}

#[test]
fn a_proof_can_be_none_or_that_of_something_else() {
    let (paper, [a, b, c]) = three();
    let index = &paper.index;
    let at = index.proofs[0].start;
    let of = |of: &[usize]| Change::Proof {
        at,
        of: of.iter().map(|of| thing(index, *of)).collect(),
    };
    let none = done(index, &[of(&[])]);
    assert!(on(&none, c).is_empty() && needs(&none, c).proofs.is_empty());
    let other = done(index, &[of(&[b])]);
    assert!(on(&other, c).is_empty());
    assert_eq!(on(&other, b), [On::Result(a)]);
    assert_eq!(other.by_hand.proofs, [0]);
    // All results are given at once, so the later word is the whole truth.
    let both = done(index, &[of(&[b]), of(&[b, c])]);
    assert_eq!((on(&both, b).len(), on(&both, c).len()), (1, 1));
    let corrected = apply(index, &[of(&[b]), of(&[])]);
    assert_eq!(corrected.replaced, [0]);
    assert!(corrected.index.proofs[0].of.is_empty());
    // One of the results is not there any more: then nothing is changed.
    let mut fewer = index.clone();
    fewer.things[b].label = "7".into();
    let corrected = apply(&fewer, &[of(&[b, c])]);
    assert_eq!(corrected.failed, [(0, Why::NotThere)]);
    assert_eq!(corrected.index.proofs[0].of, [c]);
}

#[test]
fn a_moved_end_changes_what_is_needed() {
    let (mut paper, [_, b, c]) = three();
    // Below the proof, as if it ended too early.
    let line = paper.lines + 1;
    paper.mention(line, Aim::Thing(b), 95);
    let index = &paper.index;
    let at = index.proofs[0].start;
    let longer = done(
        index,
        &[Change::ProofEnd {
            at,
            end: place(line),
        }],
    );
    assert_eq!(on(&longer, c).len(), 2);
    let end = place(line - 12);
    let early = apply(index, &[Change::ProofEnd { at, end }]);
    assert_eq!(early.failed, [(0, Why::EndsBefore)]);
    // The first line alone.
    let shortest = done(index, &[Change::ProofEnd { at, end: at }]);
    assert_eq!(on(&shortest, c).len(), 1);
}

#[test]
fn what_a_proof_proves_and_where_it_ends_are_two_things() {
    let (paper, [a, b, c]) = three();
    let index = &paper.index;
    let at = index.proofs[0].start;
    let new = |of: usize, end: usize| Change::NewProof {
        at,
        of: vec![thing(index, of)],
        end: place(end),
    };
    let end = |line: usize| Change::ProofEnd {
        at,
        end: place(line),
    };
    let result = |changes: &[Change]| {
        let corrected = apply(index, changes);
        let [proof] = corrected.index.proofs.as_slice() else {
            panic!("{:?}", corrected.index.proofs);
        };
        (proof.of.clone(), proof.end, corrected.replaced)
    };
    // The one that the rules know is meant, although the user has shown it anew.
    assert_eq!(result(&[new(b, 8)]), (vec![b], place(8), vec![]));
    assert_eq!(result(&[new(b, 8), end(9)]), (vec![b], place(9), vec![]));
    assert_eq!(result(&[end(9), new(b, 8)]), (vec![b], place(8), vec![0]));
    let of = Change::Proof {
        at,
        of: vec![thing(index, a)],
    };
    let all = [new(b, 8), end(9), of];
    assert_eq!(result(&all), (vec![a], place(9), vec![0]));
    let none = Change::Proof { at, of: Vec::new() };
    assert_eq!(result(&[new(c, 8), none]).0, []);
}

#[test]
fn a_proof_that_the_rules_do_not_know_can_be_shown_and_corrected() {
    let (mut paper, [_, b, _]) = three();
    paper.lines += 4;
    let first = paper.lines;
    let at = place(first);
    paper.lines += 5;
    paper.mention(first + 2, Aim::Thing(0), 95);
    let index = &paper.index;
    let new = Change::NewProof {
        at,
        of: vec![thing(index, b)],
        end: place(first + 3),
    };
    let shown = done(index, std::slice::from_ref(&new));
    assert_eq!((shown.proofs.len(), on(&shown, b).len()), (2, 1));
    assert_eq!(shown.by_hand.proofs, [1]);
    let end = Change::ProofEnd {
        at,
        end: place(first + 1),
    };
    // One correction may be about another one, in whatever order they come.
    let shorter = done(index, &[new.clone(), end.clone()]);
    assert!(on(&shorter, b).is_empty() && shorter.proofs.len() == 2);
    let mut turned = numbered(&[new, end.clone()]);
    turned.reverse();
    let turned = correct(&Arc::new(index.clone()), &turned);
    assert_eq!(turned.index, shorter);
    // Without the first one there is nothing that the second could be about.
    assert_eq!(apply(index, &[end]).failed, [(0, Why::NotThere)]);
    // To say that nothing is a proof is no error where there is none.
    let none = Change::Proof { at, of: Vec::new() };
    assert_eq!(done(index, &[none]).proofs, index.proofs);
}

/// What the user has shown and then takes for none leaves nothing behind.
#[test]
fn a_proof_that_was_shown_and_is_none_after_all_is_gone() {
    let (mut paper, [_, b, _]) = three();
    paper.lines += 5;
    let at = place(paper.lines);
    let index = &paper.index;
    let new = Change::NewProof {
        at,
        of: vec![thing(index, b)],
        end: place(paper.lines + 3),
    };
    let none = Change::Proof { at, of: Vec::new() };
    let corrected = apply(index, &[new, none.clone()]);
    assert_eq!(corrected.index.proofs, index.proofs);
    assert_eq!(corrected.replaced, [0, 1]);
    assert!(is_needless(index, &none));
}

#[test]
fn what_the_index_says_already_needs_no_correction() {
    let (paper, [a, b, c]) = three();
    let index = &paper.index;
    let proof = &index.proofs[0];
    let of = |of: &[usize]| Change::Proof {
        at: proof.start,
        of: of.iter().map(|of| thing(index, *of)).collect(),
    };
    let end = |end| Change::ProofEnd {
        at: proof.start,
        end,
    };
    let stated = |end| Change::StatementEnd {
        of: thing(index, a),
        end,
    };
    for (change, needless) in [
        (of(&[c]), true),
        (of(&[b]), false),
        (of(&[]), false),
        (end(proof.end), true),
        (end(place(7)), false),
        (stated(place(0)), true),
        (stated(place(1)), false),
        (need(index, c, a, true), true),
        (need(index, c, a, false), false),
        (need(index, c, b, false), true),
        (need(index, c, b, true), false),
    ] {
        assert_eq!(is_needless(index, &change), needless, "{change:?}");
    }
    // What was doubtful until now is not said already.
    let mut doubtful = index.clone();
    doubtful.proofs[0].confidence = 40;
    assert!(!is_needless(&doubtful, &of(&[c])));
    doubtful = index.clone();
    doubtful.mentions[0].confidence = 40;
    assert!(!is_needless(&doubtful, &need(index, c, a, true)));
    assert!(!is_needless(&doubtful, &need(index, c, a, false)));
}

#[test]
fn the_reference_at_a_place_is_the_one_that_fits_best() {
    let (mut paper, [a, b, _]) = three();
    let whole = place(4);
    paper.mention(4, Aim::Thing(a), 95);
    let mut part = place(4);
    part.area.right = 30.0;
    paper.mention(4, Aim::Thing(b), 95);
    paper.index.mentions[2].places = vec![part];
    let at = |places: &[Place]| reference_at(&paper.index, places).and_then(|m| m.aim.clone());
    assert_eq!(at(&[whole]), Some(Aim::Thing(a)));
    assert_eq!(at(&[part]), Some(Aim::Thing(b)));
    assert_eq!(at(&[place(9)]), None);
    assert!(is_same_place(&[whole], &[whole]) && !is_same_place(&[whole], &[part]));
}

#[test]
fn a_statement_ends_elsewhere_and_a_formula_in_it_counts_as_the_result() {
    let mut paper = Paper::default();
    let (a, b) = (paper.result("1", 2), paper.result("2", 1));
    paper.lines = 2;
    let formula = paper.thing(ThingKind::Equation, "1.1", 1);
    paper.lines = 4;
    let b = {
        paper.index.things[b].start = place(4);
        paper.index.things[b].end = place(4);
        b
    };
    paper.lines = 5;
    paper.proof(&[b], 95, 3, &[formula]);
    let index = &paper.index;
    assert_eq!(on(index, b), [On::Other(formula)]);
    let end = |line| Change::StatementEnd {
        of: thing(index, a),
        end: place(line),
    };
    let longer = done(index, &[end(3)]);
    assert_eq!(on(&longer, b), [On::Result(a)]);
    assert_eq!(
        (&longer.by_hand.ends, longer.things[a].end),
        (&vec![a], place(3))
    );
    // And the other way round.
    let shorter = correct(&longer, &numbered(&[end(1)])).index;
    assert_eq!(on(&shorter, b), [On::Other(formula)]);
    // A formula that counts as a result cannot be left out alone.
    let without = [end(3), need(index, b, formula, false)];
    assert_eq!(apply(index, &without).failed, [(1, Why::Unsure)]);
    assert_eq!(
        on(&done(index, &[need(index, b, formula, false)]), b).len(),
        0
    );
}

#[test]
fn a_need_is_added_or_left_out_and_the_reference_stays() {
    let (paper, [a, b, c]) = three();
    let index = &paper.index;
    let without = done(index, &[need(index, c, a, false)]);
    assert!(on(&without, c).is_empty());
    assert_eq!(without.mentions, index.mentions);
    let more = done(index, &[need(index, c, b, true)]);
    let all = needs(&more, c).all;
    assert_eq!((all.len(), &all[1].on), (2, &On::Result(b)));
    assert!(all[1].by_hand && all[1].mentions.is_empty() && !all[0].by_hand);
    // Nothing is there twice, if the paper says the same.
    let same = done(index, &[need(index, c, a, true)]);
    assert_eq!(needs(&same, c).all, needs(index, c).all);
    // The later one counts.
    let changes = [need(index, c, a, false), need(index, c, a, true)];
    let corrected = apply(index, &changes);
    assert_eq!(corrected.replaced, [0]);
    assert_eq!(on(&corrected.index, c), [On::Result(a)]);
    let itself = apply(index, &[need(index, c, c, true)]);
    assert_eq!(itself.failed, [(0, Why::Itself)]);
}

#[test]
fn a_circle_of_added_needs_ends() {
    let (paper, [a, _, c]) = three();
    let index = done(&paper.index, &[need(&paper.index, a, c, true)]);
    let tree = Dependencies::new(&index).tree(&index, c);
    let order: Vec<usize> = tree.iter().map(|(of, _)| *of).collect();
    assert_eq!(order, [c, a]);
    assert_eq!(tree[1].1.all[0].on, On::Result(c));
}

#[test]
fn a_doubtful_need_becomes_an_ordinary_one_with_its_sentence() {
    let (mut paper, [_, b, c]) = three();
    let mention = paper.mention(5, Aim::Thing(b), 40);
    let index = &paper.index;
    assert_eq!(needs(index, c).doubtful.len(), 1);
    let right = done(index, &[need(index, c, b, true)]);
    let found = needs(&right, c);
    assert!(found.doubtful.is_empty());
    assert_eq!(found.all[1].mentions, [mention]);
    assert!(found.all[1].by_hand && found.all[1].in_proof);
    let wrong = done(index, &[need(index, c, b, false)]);
    assert!(needs(&wrong, c).doubtful.is_empty());
}

#[test]
fn what_is_meant_of_a_paper_belongs_to_the_need() {
    let (mut paper, [_, _, c]) = three();
    paper.index.entries = vec![
        entry("12", "Kites", 900),
        entry("", "A. Adler, More kites", 901),
    ];
    let index = &paper.index;
    let cite = |entry: usize, part: Option<&str>, needed| Change::Need {
        of: thing(index, c),
        on: anchor(index, &Aim::Entry(entry)).unwrap(),
        part: part.map(str::to_owned),
        needed,
    };
    let two = [
        cite(0, Some(" Theorem 5"), true),
        cite(1, Some(""), true),
        cite(0, Some(""), true),
    ];
    let all = on(&done(index, &two), c);
    assert_eq!(all[1..].len(), 3);
    assert_eq!(all[1], On::Paper(0, "Theorem 5".into()));
    let less = [cite(0, Some("Theorem 5"), true), cite(0, Some(""), false)];
    assert_eq!(on(&done(index, &less), c).len(), 2, "that is another one");
    // It was not saved which one it is.
    let unknown = apply(index, &[cite(0, None, false)]);
    assert_eq!(unknown.failed, [(0, Why::NotSaved)]);
    // An entry without a label is known by its text.
    let mut other = index.clone();
    other.entries[1].text = "B. Adler, More kites".into();
    let changes = [cite(1, Some(""), true)];
    assert_eq!(apply(&other, &changes).failed, [(0, Why::NotThere)]);
}

#[test]
fn a_reference_leads_elsewhere_or_is_none() {
    let (paper, [_, b, c]) = three();
    let index = &paper.index;
    let other = done(index, &[reference(index, 0, Some(b))]);
    assert_eq!(on(&other, c), [On::Result(b)]);
    assert_eq!(other.mentions[0].source, Source::ByHand);
    assert_eq!(other.mentions[0].sentence, index.mentions[0].sentence);
    let none = done(index, &[reference(index, 0, None)]);
    assert!(on(&none, c).is_empty());
    assert_eq!(none.mentions[0].aim, None);
    let twice = [reference(index, 0, None), reference(index, 0, Some(b))];
    let corrected = apply(index, &twice);
    assert_eq!((corrected.replaced, corrected.index), (vec![0], other));
    // The rules read another number there: it is not known what is right now.
    let mut changed = index.clone();
    changed.mentions[0].text = "Lemma 11".into();
    let corrected = apply(&changed, &[reference(index, 0, Some(b))]);
    assert_eq!(corrected.failed, [(0, Why::NotThere)]);
    // They read more of it.
    changed.mentions[0].text = "Lemma 1(ii)".into();
    done(&changed, &[reference(index, 0, Some(b))]);
    // They see nothing there. The words are still those that the user has looked at.
    changed.mentions.clear();
    let found = done(&changed, &[reference(index, 0, Some(b))]);
    assert_eq!(found.mentions.len(), 1);
    assert_eq!(on(&found, c), [On::Result(b)]);
}

#[test]
fn words_become_a_reference_at_their_place_in_the_order_of_reading() {
    let (mut paper, [_, b, c]) = three();
    paper.mention(20, Aim::Thing(b), 95);
    let index = &paper.index;
    let quote = Quote {
        before: "It is clear by ".into(),
        words: "the second lemma".into(),
        after: " above.".into(),
    };
    let made = |places: Vec<Place>, quote| Change::Reference {
        places,
        was: Was::Words,
        to: Some(thing(index, b)),
        part: String::new(),
        quote,
    };
    // It may run over two lines.
    let two = done(
        index,
        &[made(vec![place(7), place(8)], Some(quote.clone()))],
    );
    assert_eq!(two.mentions.len(), 3);
    let own = &two.mentions[1];
    assert_eq!(&own.sentence[own.at.clone()], "the second lemma");
    assert_eq!(on(&two, c).len(), 2);
    // Of a paper with a password the words are not known. It counts all the same.
    let secret = done(index, &[made(vec![place(7)], None)]);
    assert_eq!(on(&secret, c).len(), 2);
    let used = crate::usages::usages(&secret, &Aim::Thing(b));
    assert_eq!(used.sure.len(), 2);
    // A part of something longer: both are there.
    let mut part = index.mentions[0].places[0];
    part.area.right = 30.0;
    let part = done(index, &[made(vec![part], Some(quote))]);
    assert_eq!((part.mentions.len(), on(&part, c).len()), (3, 2));
}

#[test]
fn the_heading_of_a_proof_follows_its_reference() {
    let (mut paper, [_, b, c]) = three();
    let mut heading = paper.index.mentions[0].clone();
    heading.text = "Lemma 3".into();
    heading.aim = Some(Aim::Thing(c));
    paper.index.mentions[0] = heading;
    paper.index.proofs[0].named = true;
    let index = &paper.index;
    let change = reference(index, 0, Some(b));
    let other = done(index, std::slice::from_ref(&change));
    assert_eq!(other.proofs[0].of, [b]);
    // What is said about the proof itself comes first.
    let own = Change::Proof {
        at: index.proofs[0].start,
        of: vec![thing(index, c)],
    };
    assert_eq!(done(index, &[own, change]).proofs[0].of, [c]);
}

#[test]
fn small_shifts_are_tolerated_and_other_numbers_are_not() {
    let (paper, [a, ..]) = three();
    let index = &paper.index;
    let shifted = |by: f32| {
        let mut anchor = thing(index, a);
        anchor.place.area.top += by;
        anchor
    };
    let found = |anchor: &Anchor| find(index, anchor, false);
    assert_eq!(found(&shifted(MOVED)), Ok(Aim::Thing(a)));
    assert_eq!(found(&shifted(MOVED + 1.0)), Err(Why::NotThere));
    let change = |act: &dyn Fn(&mut Anchor)| {
        let mut anchor = thing(index, a);
        act(&mut anchor);
        found(&anchor)
    };
    let known = |anchor: &mut Anchor, act: &dyn Fn(&mut Identity)| {
        act(anchor.what.as_mut().unwrap());
    };
    // Any title without a number is as good as another one, so it has to be at the same place.
    let mut titled = index.clone();
    titled.things[a].kind = ThingKind::Section;
    titled.things[a].label.clear();
    let mut title = thing(&titled, a);
    assert_eq!(find(&titled, &title, false), Ok(Aim::Thing(a)));
    title.place.area.top += NEAR + 1.0;
    assert_eq!(find(&titled, &title, false), Err(Why::NotThere));
    assert_eq!(
        change(&|own| known(own, &|what| what.label = "2".into())),
        Ok(Aim::Thing(1)),
        "the next line, which has this number"
    );
    for wrong in [
        change(&|own| known(own, &|what| what.label = "9".into())),
        change(&|own| known(own, &|what| what.name = "Theorem".into())),
        change(&|own| known(own, &|what| what.kind = Some(ThingKind::Section))),
        change(&|own| known(own, &|what| what.kind = None)),
        change(&|own| own.place.page += 1),
        change(&|own| (own.place.area.left, own.place.area.right) = (200.0, 300.0)),
    ] {
        assert_eq!(wrong, Err(Why::NotThere));
    }
    assert_eq!(
        change(&|own| known(own, &|what| what.name = "LEMMA".into())),
        Ok(Aim::Thing(a))
    );
}

#[test]
fn of_two_with_the_same_number_only_the_one_at_the_very_place_is_taken() {
    let (mut paper, [a, b, _]) = three();
    paper.index.things[b].label = "1".into();
    let first = thing(&paper.index, a);
    assert_eq!(find(&paper.index, &first, false), Ok(Aim::Thing(a)));
    let mut between = first.clone();
    between.place.area.top += 4.0;
    assert_eq!(find(&paper.index, &between, false), Err(Why::Unsure));
    // Too near to each other to be told apart.
    paper.index.things[b].start.area.top = first.place.area.top + NEAR - 1.0;
    assert_eq!(find(&paper.index, &first, false), Err(Why::Unsure));
}

#[test]
fn a_result_is_also_found_where_it_is_stated_once_more_but_its_end_is_not() {
    let (mut paper, [a, ..]) = three();
    let first = thing(&paper.index, a);
    paper.index.things[a].start = place(300);
    paper.index.things[a].end = place(301);
    paper.index.things[a].also = vec![first.place];
    assert_eq!(find(&paper.index, &first, false), Ok(Aim::Thing(a)));
    assert_eq!(find(&paper.index, &first, true), Err(Why::NotThere));
}

/// For a paper with a password.
#[test]
fn a_place_alone_has_to_be_certain() {
    let (mut paper, [a, b, _]) = three();
    let bare = |index: &Index, thing| Anchor {
        what: None,
        ..self::thing(index, thing)
    };
    let first = bare(&paper.index, a);
    assert_eq!(find(&paper.index, &first, false), Ok(Aim::Thing(a)));
    let mut off = first.clone();
    off.place.area.top += 2.0;
    assert_eq!(find(&paper.index, &off, false), Err(Why::Unsure));
    off.place.area.top += 1000.0;
    assert_eq!(find(&paper.index, &off, false), Err(Why::NotThere));
    paper.index.things[b].start.area.top = first.place.area.top + 5.0;
    assert_eq!(find(&paper.index, &first, false), Err(Why::Unsure));
    // A reference has to have the very same place, too.
    let index = &three().0.index;
    let secret = reference(index, 0, None).without_text();
    done(index, std::slice::from_ref(&secret));
    let mut wider = index.clone();
    wider.mentions[0].places[0].area.right = 200.0;
    assert_eq!(apply(&wider, &[secret]).failed, [(0, Why::Unsure)]);
}

/// A line that ends a point before another one begins may still be the same one.
#[test]
fn what_stands_beside_it_is_another_line() {
    let (paper, [a, ..]) = three();
    let found = |left, right| {
        let mut anchor = thing(&paper.index, a);
        (anchor.place.area.left, anchor.place.area.right) = (left, right);
        find(&paper.index, &anchor, false).is_ok()
    };
    // The lemma is from 0 to 100.
    assert_eq!((found(100.5, 200.0), found(101.5, 200.0)), (true, false));
    assert_eq!((found(-90.0, -0.5), found(-90.0, -1.5)), (true, false));
}

#[test]
fn two_references_share_what_both_cover() {
    let from = |left, right| {
        let mut place = place(4);
        (place.area.left, place.area.right) = (left, right);
        [place]
    };
    let own = from(50.0, 100.0);
    assert_eq!(shared(&own, &from(75.0, 125.0)), (0.5, 0.5));
    assert_eq!(shared(&own, &from(50.0, 75.0)), (1.0, 0.5));
    assert_eq!(shared(&own, &from(100.0, 150.0)), (0.0, 0.0));
    let mut other = own;
    other[0].page += 1;
    assert_eq!(shared(&own, &other), (0.0, 0.0));
}

#[test]
fn a_formula_in_a_result_is_needed_as_that_result() {
    let (mut paper, [_, b, c]) = three();
    let formula = paper.thing(ThingKind::Equation, "2.1", 1);
    let index = &paper.index;
    let own = done(index, &[need(index, c, formula, true)]);
    assert_eq!(on(&own, c)[1], On::Other(formula));
    done(index, &[need(index, c, formula, false)]);
    paper.index.things[formula].inside = Some(b);
    let index = &paper.index;
    let as_result = done(index, &[need(index, c, formula, true)]);
    assert_eq!(on(&as_result, c)[1], On::Result(b));
    // The result may be needed for other reasons.
    let without = apply(index, &[need(index, c, formula, false)]);
    assert_eq!(without.failed, [(0, Why::Unsure)]);
}

#[test]
fn a_paper_that_is_needed_already_needs_no_correction() {
    let (mut paper, [_, _, c]) = three();
    paper.index.entries = vec![entry("12", "Kites", 900), entry("13", "Walks", 901)];
    paper.mention(6, Aim::Entry(0), 95);
    let index = &paper.index;
    let cite = |entry, part: &str| Change::Need {
        of: thing(index, c),
        on: anchor(index, &Aim::Entry(entry)).unwrap(),
        part: Some(part.into()),
        needed: true,
    };
    assert!(is_needless(index, &cite(0, " ")));
    assert!(!is_needless(index, &cite(0, "Theorem 5")));
    assert!(!is_needless(index, &cite(1, "")));
    // Of a paper with a password it is not known which part. That it is needed is certain.
    let secret = Change::Need {
        of: thing(index, c),
        on: anchor(index, &Aim::Entry(1)).unwrap(),
        part: None,
        needed: true,
    };
    assert_eq!(
        on(&done(index, &[secret]), c)[2],
        On::Paper(1, String::new())
    );
}

#[test]
fn a_reference_that_the_rules_do_not_see_keeps_its_words() {
    let (paper, [_, b, _]) = three();
    let mut index = paper.index.clone();
    let changes = [reference(&index, 0, None), reference(&index, 0, Some(b))];
    index.mentions.clear();
    // The later one counts here as well.
    let corrected = apply(&index, &changes);
    assert_eq!((corrected.failed, corrected.replaced), (vec![], vec![0]));
    let [own] = corrected.index.mentions.as_slice() else {
        panic!("one reference");
    };
    assert_eq!(
        (own.text.as_str(), own.sentence.as_str()),
        ("Lemma 1", "Lemma 1")
    );
    assert_eq!(own.at, 0..7);
    let none = done(&index, &changes[..1]);
    assert_eq!(none.mentions[0].sentence, "", "it is no usage");
}

#[test]
fn another_reference_does_not_change_whose_proof_it_is() {
    let (mut paper, [a, b, c]) = three();
    paper.mention(5, Aim::Thing(a), 95);
    name_mentions(&mut paper);
    let proof = &mut paper.index.proofs[0];
    (proof.of, proof.named) = (vec![c], true);
    let index = &paper.index;
    // The reference in the heading leads to another lemma, but nobody has looked at it.
    let other = done(index, &[reference(index, 1, Some(b))]);
    assert_eq!(other.proofs[0].of, [c]);
    let none = done(index, &[reference(index, 0, None)]);
    assert_eq!(none.proofs[0].of, [c]);
}

#[test]
fn numbers_are_read_from_what_is_written() {
    for (text, number) in [
        ("Theorem 3.2(ii)", "3.2"),
        ("[12, Theorem 5]", "12"),
        ("[Ath1]", "ath1"),
        ("(2.1)", "2.1"),
        ("Lemma 4.", "4"),
        ("part (ii)", "partii"),
        ("Theorem A", "theorema"),
    ] {
        assert_eq!(number_in(text), number, "{text}");
    }
}

#[test]
fn an_end_above_the_beginning_or_in_another_proof_is_refused() {
    let (mut paper, [a, _, _]) = three();
    paper.proof(&[a], 95, 5, &[]);
    let index = &paper.index;
    let (one, two) = (&index.proofs[0], &index.proofs[1]);
    let check = |line: usize| check_end(index, &one.start, &place(line), Some(0));
    assert_eq!(check(2), Some(Refused::Before));
    assert_eq!(check(3), None);
    assert_eq!(check(12), None);
    assert_eq!(check(14), Some(Refused::InProof(1)));
    // The last line of both.
    assert_eq!(check(17), None);
    assert_eq!(check_end(index, &two.start, &place(14), Some(1)), None);
    // One inside of another may end there.
    assert_eq!(check_end(index, &place(5), &place(7), None), None);
    let mut none = index.clone();
    none.proofs[1].of.clear();
    let into = check_end(&none, &one.start, &place(14), Some(0));
    assert_eq!(into, None, "it proves nothing, so it does not matter");
}

/// Any correction that a user could make, and some that make no sense.
fn any(chance: &mut Chance, index: &Index) -> Change {
    let some = |chance: &mut Chance| Aim::Thing(chance.below(index.things.len()));
    let line = |chance: &mut Chance| place(chance.below(400));
    let anchored = |chance: &mut Chance| {
        let aim = match chance.below(5) {
            0 if !index.entries.is_empty() => Aim::Entry(chance.below(index.entries.len())),
            _ => some(chance),
        };
        let mut anchor = anchor(index, &aim).unwrap();
        match chance.below(12) {
            0 => anchor.place = line(chance),
            1 => anchor.what = None,
            2 => anchor.place.area.top += chance.below(30) as f32,
            _ => {}
        }
        anchor
    };
    let start = |chance: &mut Chance| match chance.below(4) {
        0 => line(chance),
        _ => index.proofs[chance.below(index.proofs.len())].start,
    };
    let after = |chance: &mut Chance, start: &Place| {
        let from = start.page * 50 + (start.area.top / 10.0) as usize;
        place((from + chance.below(12)).saturating_sub(1))
    };
    let of = |chance: &mut Chance| (0..chance.below(3)).map(|_| anchored(chance)).collect();
    match chance.below(7) {
        0 => Change::Proof {
            at: start(chance),
            of: of(chance),
        },
        1 => {
            let at = start(chance);
            let end = after(chance, &at);
            Change::ProofEnd { at, end }
        }
        2 => {
            let at = start(chance);
            let end = after(chance, &at);
            let of = of(chance);
            Change::NewProof { at, of, end }
        }
        3 => {
            let of = anchored(chance);
            let end = after(chance, &of.place);
            Change::StatementEnd { of, end }
        }
        4 | 5 => Change::Need {
            of: anchored(chance),
            on: anchored(chance),
            part: (chance.below(5) > 0).then(|| ["", "Theorem 5"][chance.below(2)].to_owned()),
            needed: chance.below(2) == 0,
        },
        _ => {
            let known = chance.below(index.mentions.len().max(1));
            let (places, was) = match index.mentions.get(known) {
                Some(mention) if chance.below(3) > 0 => (
                    mention.places.clone(),
                    match chance.below(8) {
                        0 => Was::Secret,
                        1 => Was::Reference(String::new()),
                        _ => Was::Reference(mention.text.clone()),
                    },
                ),
                _ => (vec![line(chance)], Was::Words),
            };
            Change::Reference {
                places,
                was,
                to: (chance.below(4) > 0).then(|| anchored(chance)),
                part: String::new(),
                quote: (chance.below(2) == 0).then(|| Quote {
                    words: "this".into(),
                    ..Quote::default()
                }),
            }
        }
    }
}

/// What has to hold for each correction that was applied, whatever else was.
fn holds(index: &Index, base: &Index, change: &Change) {
    match change {
        Change::Need {
            of,
            on,
            part,
            needed,
        } => {
            let of = find_result(base, of, false).unwrap();
            let on = match find(base, on, false).unwrap() {
                Aim::Entry(entry) => {
                    On::Paper(entry, part.clone().unwrap_or_default().trim().to_owned())
                }
                Aim::Thing(thing) => match index.things[thing].inside {
                    Some(result) => On::Result(result),
                    None if index.things[thing].kind == ThingKind::Result => On::Result(thing),
                    None => On::Other(thing),
                },
                Aim::Web(_) => unreachable!(),
            };
            let needs = needs(index, of);
            let listed = |list: &[crate::depends::Need]| list.iter().any(|need| need.on == on);
            assert_eq!(listed(&needs.all), *needed, "{on:?}");
            assert!(!listed(&needs.doubtful));
        }
        Change::StatementEnd { of, end } => {
            let of = find_result(base, of, true).unwrap();
            assert_eq!(index.things[of].end, *end);
        }
        Change::Reference { places, to, .. } => {
            let to = to.as_ref().map(|to| find(base, to, false).unwrap());
            let own = index.mentions.iter().filter(|m| m.source == Source::ByHand);
            let mut own = own.filter(|m| shared(&m.places, places).0 > TOUCHES);
            assert!(own.any(|mention| mention.aim == to));
        }
        // Two things in one, of which only one may count.
        Change::Proof { .. } | Change::ProofEnd { .. } | Change::NewProof { .. } => {}
    }
}

/// Many small papers with random corrections: nothing panics, the order makes no difference,
/// twice is the same as once, and what was applied holds.
#[test]
fn whatever_is_corrected_the_index_makes_sense() {
    let mut chance = Chance(0x5eed_1e55_c0de_cafe);
    let (mut applied, mut failed, mut replaced) = (0, 0, 0);
    for _ in 0..1500 {
        let results = 2 + chance.below(25);
        let mut paper = made_up(&mut chance, results);
        paper.index.entries = vec![entry("1", "One", 700), entry("2", "Two", 701)];
        name_mentions(&mut paper);
        paper
            .index
            .mentions
            .sort_by(|a, b| in_order(&a.places[0], &b.places[0]));
        let base = Arc::new(paper.index);
        let before = Index::clone(&base);
        let changes: Vec<Change> = (0..1 + chance.below(12))
            .map(|_| any(&mut chance, &base))
            .collect();
        let mut all = numbered(&changes);
        let once = correct(&base, &all);
        assert_eq!(*base, before);
        assert_eq!(correct(&base, &[]).index, base);
        assert_eq!(correct(&once.index, &all).index, once.index, "{changes:?}");
        // In another order.
        for at in (1..all.len()).rev() {
            all.swap(at, chance.below(at + 1));
        }
        let turned = correct(&base, &all);
        assert_eq!(turned.index, once.index);
        assert_eq!(
            (&turned.failed, &turned.replaced),
            (&once.failed, &once.replaced)
        );
        let index = &once.index;
        let things = index.things.len();
        assert_eq!(things, base.things.len());
        for proof in &index.proofs {
            assert!(
                proof
                    .of
                    .iter()
                    .all(|of| index.things[*of].kind == ThingKind::Result)
            );
            assert!(!ends_before(&proof.start, &proof.end));
        }
        let pairs = index.mentions.windows(2);
        for pair in pairs {
            assert!(in_order(&pair[0].places[0], &pair[1].places[0]).is_le());
        }
        for own in &all {
            let is_failed = once.failed.iter().any(|(made, _)| *made == own.made);
            let is_replaced = once.replaced.contains(&own.made);
            assert!(!(is_failed && is_replaced));
            failed += usize::from(is_failed);
            replaced += usize::from(is_replaced);
            if !is_failed && !is_replaced {
                applied += 1;
                holds(index, &base, &own.change);
            }
        }
        for top in 0..things {
            Dependencies::new(index).tree(index, top);
        }
    }
    // All of it happens often.
    assert!(
        applied > 3000 && failed > 1000 && replaced > 100,
        "{applied} {failed} {replaced}"
    );
}
