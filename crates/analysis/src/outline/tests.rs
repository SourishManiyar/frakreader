use std::collections::HashMap;

use frakreader_model::{Destination, Point};

use super::*;
use crate::depends::tests::Chance;

fn item(title: &str, level: u16, page: usize, y: f32) -> OutlineItem {
    OutlineItem {
        title: title.into(),
        level,
        target: Some(Target::Page(Destination {
            page,
            point: Some(Point { x: 0.0, y }),
            zoom: None,
        })),
    }
}

/// "a b> c>> d" is a, below it b, below that c, and then d, each on a page of its own.
fn made(entries: &str) -> Vec<OutlineItem> {
    let made = entries.split(' ').enumerate().map(|(page, own)| {
        let title = own.trim_end_matches('>');
        item(title, (own.len() - title.len()) as u16, page, 0.0)
    });
    made.collect()
}

fn shown(items: &[OutlineItem]) -> String {
    let one = |item: &OutlineItem| item.title.clone() + &">".repeat(item.level.into());
    items.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// The outline after a change, which can also be taken back. Nothing if nothing changes.
fn after(entries: &str, change: impl Fn(&[OutlineItem]) -> Option<Edit>) -> Option<String> {
    let before = made(entries);
    let edit = change(&before)?;
    let mut items = before.clone();
    edit.apply(&mut items);
    assert!(is_sound(&items), "{}", shown(&items));
    let words = shown(&items);
    edit.inverse().apply(&mut items);
    assert_eq!(items, before);
    Some(words)
}

fn becomes(entries: &str, change: impl Fn(&[OutlineItem]) -> Option<Edit>, wanted: &str) {
    assert_eq!(after(entries, change).as_deref(), Some(wanted), "{entries}");
}

const PAPER: &str = "a b> c>> d> e f> g h>";

#[test]
fn a_title_is_one_line_and_never_empty() {
    becomes(
        "a b> c",
        |own| rename(own, 1, "  new\n name "),
        "a new name> c",
    );
    for title in ["", " \n\t", "b", " b "] {
        assert_eq!(after("a b> c", |own| rename(own, 1, title)), None);
    }
    assert_eq!(after("a", |own| rename(own, 1, "x")), None);
    let long = "ä".repeat(999);
    let edit = rename(&made("a"), 0, &long).unwrap();
    assert_eq!(edit.title().chars().count(), OutlineItem::LONGEST);
}

#[test]
fn what_is_below_a_deleted_entry_goes_too_or_one_level_up() {
    becomes(PAPER, |own| remove(own, 0, true), "e f> g h>");
    becomes(PAPER, |own| remove(own, 0, false), "b c> d e f> g h>");
    becomes(PAPER, |own| remove(own, 1, true), "a d> e f> g h>");
    becomes(PAPER, |own| remove(own, 1, false), "a c> d> e f> g h>");
    becomes(PAPER, |own| remove(own, 7, false), "a b> c>> d> e f> g");
    assert_eq!(after("a", |own| remove(own, 0, true)).as_deref(), Some(""));
    assert_eq!(after("a", |own| remove(own, 1, true)), None);
    assert_eq!(below(&made(PAPER), 0), 3);
    assert_eq!((below(&made(PAPER), 2), below(&made(PAPER), 9)), (0, 0));
}

#[test]
fn an_entry_moves_past_its_neighbours_with_what_is_below_it() {
    becomes(PAPER, |own| up(own, 4), "e f> a b> c>> d> g h>");
    becomes(PAPER, |own| down(own, 0), "e f> a b> c>> d> g h>");
    becomes(PAPER, |own| up(own, 3), "a d> b> c>> e f> g h>");
    becomes(PAPER, |own| down(own, 1), "a d> b> c>> e f> g h>");
    // From one parent to the next one, and back again.
    becomes(PAPER, |own| down(own, 3), "a b> c>> e d> f> g h>");
    becomes(PAPER, |own| up(own, 5), "a b> c>> d> f> e g h>");
    becomes("a b> c>> d e>", |own| down(own, 1), "a d b> c>> e>");
    becomes("a d b> c>> e>", |own| up(own, 2), "a b> c>> d e>");
    // At the ends, and where it would be too deep.
    for (entries, item) in [("a b", 0), ("a b> c", 1), ("a b> c>> d>", 2)] {
        assert_eq!(after(entries, |own| up(own, item)), None, "{entries}");
    }
    for (entries, item) in [("a b", 1), ("a b> c>> d", 2), ("a b>", 1), ("a", 7)] {
        assert_eq!(after(entries, |own| down(own, item)), None, "{entries}");
    }
}

#[test]
fn levels_change_with_what_is_below() {
    becomes("a b c> d", |own| indent(own, 1), "a b> c>> d");
    becomes("a b> c d>", |own| indent(own, 2), "a b> c> d>>");
    // It takes those that follow it on its old level.
    becomes("a b> c>> d> e", |own| outdent(own, 1), "a b c> d> e");
    becomes("a b> c>> d>> e>", |own| outdent(own, 2), "a b> c> d>> e>");
    assert_eq!(after("a b", |own| indent(own, 0)), None);
    assert_eq!(after("a b> c", |own| indent(own, 1)), None, "too deep");
    assert_eq!(after("a b", |own| outdent(own, 1)), None);
    assert_eq!(after("a b", |own| outdent(own, 5)), None);
    assert_eq!(after("a b", |own| indent(own, 5)), None);
}

#[test]
fn nothing_gets_deeper_than_a_pdf_is_read() {
    let mut deep: Vec<_> = (0..=OutlineItem::DEEPEST)
        .map(|level| item("x", level, 0, 0.0))
        .collect();
    assert!(is_sound(&deep));
    deep.insert(0, item("y", 0, 0, 0.0));
    assert_eq!(indent(&deep, 1), None);
    deep.pop();
    assert!(indent(&deep, 1).is_some());
    // What counts is how deep the piece itself is, wherever it was.
    let mut low = made("a b> c>> d>>> x");
    low.extend((1..=OutlineItem::DEEPEST - 1).map(|level| item("y", level, 0, 0.0)));
    let last = low.len();
    let most = levels_at(&low, 1, last).map(|own| *own.end());
    assert_eq!(most, Some(OutlineItem::DEEPEST - 2));
}

#[test]
fn an_entry_without_words_is_not_sound() {
    assert!(is_sound(&made("a b> c")));
    assert!(!is_sound(&[item("", 0, 0, 0.0)]));
    assert!(!is_sound(&made("a b>> c")));
}

#[test]
fn an_entry_can_be_dropped_where_no_other_one_gets_another_parent() {
    let paper = made(PAPER);
    let at = |item, to| levels_at(&paper, item, to).map(|own| (*own.start(), *own.end()));
    // Between "c>>" and "d>": below c, beside it or beside d.
    assert_eq!(at(7, 3), Some((1, 3)));
    // Between "a" and "b>" only below a.
    assert_eq!(at(7, 1), Some((1, 1)));
    assert_eq!(at(7, 0), Some((0, 0)));
    assert_eq!(at(0, 8), Some((0, 2)));
    // Where it is.
    assert_eq!((at(3, 3), at(3, 4)), (Some((0, 3)), Some((0, 3))));
    // Not into itself.
    assert_eq!((at(0, 1), at(0, 3), at(0, 4)), (None, None, Some((0, 0))));
    assert_eq!((at(0, 9), at(9, 0)), (None, None));
    becomes(PAPER, |own| put(own, 1, 6, 2), "a d> e f> b>> c>>> g h>");
    becomes(PAPER, |own| put(own, 5, 3, 2), "a b> c>> f>> d> e g h>");
    becomes(PAPER, |own| put(own, 3, 3, 0), "a b> c>> d e f> g h>");
    assert_eq!(after(PAPER, |own| put(own, 3, 4, 1)), None, "there it is");
    assert_eq!(
        after(PAPER, |own| put(own, 5, 3, 0)),
        None,
        "d has a parent"
    );
}

#[test]
fn a_new_entry_goes_where_it_is_in_the_paper() {
    let paper = made("a b> c>> d> e");
    for (page, y, wanted) in [
        (0, 5.0, "a x> b> c>> d> e"),
        (1, 5.0, "a b> x>> c>> d> e"),
        (2, 5.0, "a b> c>> x>> d> e"),
        (3, 5.0, "a b> c>> d> x> e"),
        (4, 5.0, "a b> c>> d> e x"),
    ] {
        let add = |own: &[OutlineItem]| {
            let (at, level) = place_for(own, page, y);
            add(own, at, item(" x ", level, page, y))
        };
        becomes("a b> c>> d> e", add, wanted);
    }
    let later = [item("a", 0, 3, 50.0)];
    assert_eq!(place_for(&later, 3, 10.0), (0, 0));
    assert_eq!(place_for(&later, 3, 49.5), (1, 0));
    assert_eq!(place_for(&[], 3, 10.0), (0, 0));
    assert!(add(&[], 0, item("x", 0, 0, 0.0)).is_some());
    for (at, level, title) in [
        (0, 1, "x"),
        (3, 0, "x"),
        (2, 0, "x"),
        (0, 0, " \n"),
        (9, 0, "x"),
    ] {
        assert_eq!(add(&paper, at, item(title, level, 0, 0.0)), None, "{at}");
    }
    let full = vec![item("a", 0, 0, 0.0); OutlineItem::MOST];
    assert_eq!(add(&full, 0, item("x", 0, 0, 0.0)), None);
    assert!(is_sound(&full) && !is_sound(&[&full[..], &full[..1]].concat()));
}

#[test]
fn entries_in_any_order_or_without_a_place_do_no_harm() {
    let mut items = vec![
        item("a", 0, 5, 0.0),
        item("b", 0, 1, 0.0),
        item("c", 0, 3, 0.0),
    ];
    items.push(OutlineItem {
        target: None,
        ..item("nowhere", 0, 0, 0.0)
    });
    assert_eq!(last_begun(&items, 2, 0.0), Some(1));
    assert_eq!(last_begun(&items, 9, 0.0), Some(0));
    assert_eq!(last_begun(&items, 0, 9.0), None);
}

#[test]
fn it_is_known_where_each_entry_went_and_which_one_was_meant() {
    let paper = made(PAPER);
    let went = |edit: &Edit| -> Vec<_> { (0..paper.len()).map(|own| edit.moved(own)).collect() };
    let edit = down(&paper, 0).unwrap();
    let wanted = [2, 3, 4, 5, 0, 1, 6, 7].map(Some);
    assert_eq!(went(&edit), wanted);
    assert_eq!((edit.about(), edit.title(), edit.range()), (2, "a", 0..6));
    assert_eq!(edit.inverse().about(), 0);
    let edit = remove(&paper, 1, true).unwrap();
    let wanted = [
        Some(0),
        None,
        None,
        Some(1),
        Some(2),
        Some(3),
        Some(4),
        Some(5),
    ];
    assert_eq!(went(&edit), wanted);
    // The next one, and after the last one the one before.
    assert_eq!((edit.about(), edit.title()), (1, "b"));
    assert_eq!((edit.inverse().about(), edit.inverse().title()), (1, "b"));
    assert_eq!(remove(&paper, 7, false).unwrap().about(), 6);
    let edit = add(&paper, 4, item("x", 1, 3, 9.0)).unwrap();
    assert_eq!(
        (edit.about(), edit.title(), edit.moved(4)),
        (4, "x", Some(5))
    );
    assert_eq!((edit.inverse().about(), edit.inverse().title()), (3, "x"));
}

#[test]
fn from_one_outline_to_another_the_same_entries_are_known_again() {
    let old = made("a b> c>> d> e");
    // Of these, d has another level, b another place in the list, and c is gone.
    let new = vec![
        old[0].clone(),
        raised(&old[3], 0),
        old[1].clone(),
        item("new", 1, 9, 0.0),
        old[4].clone(),
    ];
    let edit = Edit::between(&old, &new).unwrap();
    let went: Vec<_> = (0..5).map(|own| edit.moved(own)).collect();
    assert_eq!(went, [Some(0), Some(2), None, Some(1), Some(4)]);
    let mut items = old.clone();
    edit.apply(&mut items);
    assert_eq!(items, new);
    edit.inverse().apply(&mut items);
    assert_eq!(items, old);
    assert_eq!(Edit::between(&old, &old), None);
    // The same words twice are two entries.
    let twice = vec![item("a", 0, 0, 0.0); 2];
    let edit = Edit::between(&twice, &[item("b", 0, 1, 0.0), twice[0].clone()]).unwrap();
    assert_eq!((edit.moved(0), edit.moved(1)), (None, Some(1)));
    let all = Edit::between(&[], &old).unwrap();
    assert_eq!((all.range(), all.moved(0)), (0..0, Some(5)));
}

#[test]
fn an_entry_leads_elsewhere() {
    let paper = made(PAPER);
    let to = item("", 0, 7, 50.0).target.unwrap();
    let edit = lead(&paper, 3, to.clone()).unwrap();
    let mut items = paper.clone();
    edit.apply(&mut items);
    assert_eq!(items[3].target, Some(to.clone()));
    assert_eq!((edit.about(), edit.range()), (3, 3..4));
    // Nothing else about it is another one, nor is any other entry.
    items[3].target.clone_from(&paper[3].target);
    assert_eq!(items, paper);
    assert_eq!(lead(&paper, 3, paper[3].target.clone().unwrap()), None);
    assert_eq!(lead(&paper, paper.len(), to), None);
}

/// Several steps as one, where names and places say nothing about which entry is which.
#[test]
fn many_steps_are_one() {
    let old = made("a b c d e f");
    let mut items = old.clone();
    let mut steps = Vec::new();
    let mut go = |items: &mut Vec<OutlineItem>, edit: Option<Edit>| {
        let edit = edit.unwrap();
        edit.apply(items);
        steps.push(edit);
    };
    let edit = rename(&items, 2, "new");
    go(&mut items, edit);
    let edit = up(&items, 2);
    go(&mut items, edit);
    let edit = remove(&items, 3, false);
    go(&mut items, edit);
    assert_eq!(shown(&items), "a new b e f");
    let edit = Edit::of_steps(&old, &items, &steps).unwrap();
    // The first one and the last two have not changed.
    assert_eq!(edit.range(), 1..4);
    let went: Vec<_> = (0..6).map(|own| edit.moved(own)).collect();
    assert_eq!(went, [Some(0), Some(2), Some(1), None, Some(3), Some(4)]);
    let mut now = old.clone();
    edit.apply(&mut now);
    assert_eq!(now, items);
    edit.inverse().apply(&mut now);
    assert_eq!(now, old);
    assert_eq!(Edit::of_steps(&old, &old, &[]), None);
}

/// The parent of each entry, by its title.
fn parents(items: &[OutlineItem]) -> HashMap<String, Option<String>> {
    let parent = |at: usize| {
        let mut above = items[..at].iter().rev();
        above.find(|own| own.level < items[at].level)
    };
    let all = (0..items.len()).map(|at| {
        let parent = parent(at).map(|own| own.title.clone());
        (items[at].title.clone(), parent)
    });
    all.collect()
}

/// Any change to any entry, also those that are not possible. Says whose parent may be another one
/// afterwards.
fn anything(
    chance: &mut Chance,
    items: &[OutlineItem],
    number: usize,
) -> (Option<Edit>, Vec<String>) {
    let at = chance.below(items.len() + 1);
    let titles = |range: Range<usize>| -> Vec<String> {
        let own = items.get(range).unwrap_or_default();
        own.iter().map(|item| item.title.clone()).collect()
    };
    let itself = titles(at..at + 1);
    let new = number.to_string();
    match chance.below(12) {
        0 => (rename(items, at, &new), titles(at..end(items, at))),
        1..=3 => {
            let (page, y) = (chance.below(9), chance.below(700) as f32);
            let (to, level) = match chance.below(2) {
                0 => place_for(items, page, y),
                _ => (chance.below(items.len() + 2), chance.below(4) as u16),
            };
            (add(items, to, item(&new, level, page, y)), Vec::new())
        }
        4 => (remove(items, at, true), Vec::new()),
        5 => (remove(items, at, false), titles(at + 1..end(items, at))),
        6 => (up(items, at), itself),
        7 => (down(items, at), itself),
        8 => (indent(items, at), itself),
        9 => {
            // Those that followed it have it as their parent now.
            let own = items.get(at).map_or(0, |own| own.level);
            let mut end = at + 1;
            while items.get(end).is_some_and(|next| next.level >= own) {
                end += 1;
            }
            (outdent(items, at), titles(at..end))
        }
        _ => {
            let to = chance.below(items.len() + 2);
            (put(items, at, to, chance.below(5) as u16), itself)
        }
    }
}

/// A thousand changes, whatever they are: never a wrong level, nobody loses its parent who should
/// not, and taken back and done again everything is as it was.
#[test]
fn a_thousand_changes_can_be_taken_back_and_done_again() {
    for seed in 1..=40 {
        let mut chance = Chance(seed * 7919);
        let first = made(["", PAPER, "a", "a b> c>> d>>> e>>>>"][seed as usize % 4]);
        let first = if first[0].title.is_empty() {
            Vec::new()
        } else {
            first
        };
        let (mut items, mut edits) = (first.clone(), Vec::new());
        for number in 0.. {
            if edits.len() == 1000 {
                break;
            }
            let (edit, others) = anything(&mut chance, &items, number);
            let Some(edit) = edit else { continue };
            let before = items.clone();
            edit.apply(&mut items);
            assert!(is_sound(&items), "{} -> {}", shown(&before), shown(&items));
            let (old, new) = (parents(&before), parents(&items));
            for (title, parent) in &new {
                let is_same = old.get(title).is_none_or(|own| own == parent);
                assert!(
                    is_same || others.contains(title),
                    "{title}: {} -> {}",
                    shown(&before),
                    shown(&items)
                );
            }
            for (from, own) in before.iter().enumerate() {
                match edit.moved(from) {
                    Some(to) => {
                        let place = |item: &OutlineItem| item.target.clone();
                        assert_eq!(place(&items[to]), place(own));
                    }
                    None => assert!(!new.contains_key(&own.title)),
                }
            }
            assert!(edit.about() <= items.len());
            edits.push(edit);
        }
        let last = items.clone();
        for edit in edits.iter().rev() {
            edit.inverse().apply(&mut items);
            assert!(is_sound(&items));
        }
        assert_eq!(items, first);
        for edit in &edits {
            edit.inverse().inverse().apply(&mut items);
        }
        assert_eq!(items, last);
        // All of them as one step, and any number of them.
        let mut start = first;
        for some in std::iter::once(&edits[..]).chain(edits.chunks(1 + seed as usize)) {
            let mut end = start.clone();
            some.iter().for_each(|edit| edit.apply(&mut end));
            let one = Edit::of_steps(&start, &end, some).unwrap_or_default();
            let mut now = start.clone();
            one.apply(&mut now);
            assert_eq!(now, end);
            for own in 0..start.len() {
                let went = some.iter().try_fold(own, |at, edit| edit.moved(at));
                assert_eq!(one.moved(own), went);
            }
            one.inverse().apply(&mut now);
            assert_eq!(now, start);
            if some.len() < edits.len() {
                start = end;
            }
        }
    }
}
