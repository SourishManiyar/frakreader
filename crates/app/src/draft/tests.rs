use frakreader_analysis::outline;
use frakreader_model::{Destination, Target};

use super::*;

fn items(titles: &str) -> Vec<OutlineItem> {
    let all = titles.split_whitespace().enumerate().map(|(page, own)| {
        let title = own.trim_end_matches('>');
        OutlineItem {
            title: title.into(),
            level: (own.len() - title.len()) as u16,
            target: Some(Target::Page(Destination {
                page,
                point: None,
                zoom: None,
            })),
        }
    });
    all.collect()
}

fn shown(draft: &Draft) -> String {
    let one = |item: &OutlineItem| item.title.clone() + &">".repeat(item.level.into());
    draft.items().iter().map(one).collect::<Vec<_>>().join(" ")
}

#[test]
fn it_has_an_order_of_undo_of_its_own() {
    let mut draft = Draft::new(&items("a b> c"), 1);
    assert!(!draft.is_changed() && !draft.can_step(false) && !draft.step(false));
    draft.is_warned = true;
    draft.change(outline::rename(draft.items(), 1, "x").unwrap());
    assert!(!draft.is_warned, "the user has gone on");
    draft.change(outline::remove(draft.items(), 0, false).unwrap());
    assert_eq!((shown(&draft).as_str(), draft.at()), ("x c", Some(0)));
    assert!(draft.step(false));
    assert_eq!(shown(&draft), "a x> c");
    assert!(draft.step(true));
    assert_eq!(shown(&draft), "x c");
    draft.reload();
    assert_eq!(shown(&draft), "a b> c");
    assert!(!draft.is_changed());
    // Even that is a step.
    assert!(draft.step(false) && draft.is_changed());
    assert_eq!(shown(&draft), "x c");
    // Another change leaves nothing to be done again.
    draft.change(outline::rename(draft.items(), 0, "y").unwrap());
    assert!(!draft.can_step(true));
}

/// All steps together lead to the same outline, and it is known which entry went where, whatever it is
/// called now.
#[test]
fn applied_it_is_one_step() {
    let old = items("a b> c>> d e");
    let mut draft = Draft::new(&old, 0);
    assert_eq!(draft.edit(&old), None);
    draft.change(outline::rename(draft.items(), 3, "new").unwrap());
    draft.change(outline::up(draft.items(), 3).unwrap());
    draft.change(outline::remove(draft.items(), 2, false).unwrap());
    assert_eq!(shown(&draft), "new a c> e");
    let edit = draft.edit(&old).unwrap();
    let mut now = old.clone();
    edit.apply(&mut now);
    assert_eq!(now, draft.items());
    let went: Vec<_> = (0..5).map(|item| edit.moved(item)).collect();
    assert_eq!(went, [Some(1), None, Some(2), Some(0), Some(3)]);
    edit.inverse().apply(&mut now);
    assert_eq!(now, old);
    // If the outline is another one meanwhile, this one takes its place.
    let other = items("p q");
    let mut now = other.clone();
    draft.edit(&other).unwrap().apply(&mut now);
    assert_eq!(now, draft.items());
}

#[test]
fn another_outline_is_put_in_and_taken_out() {
    let mut draft = Draft::new(&items("a b c"), 2);
    assert!(!draft.replace(&items("a b c")));
    assert!(draft.replace(&items("x c c")));
    assert_eq!(draft.at(), Some(2), "it is still that one");
    assert!(draft.replace(&[]));
    assert_eq!((draft.at(), draft.items().len()), (None, 0));
    assert!(draft.step(false) && draft.step(false));
    assert_eq!(shown(&draft), "a b c");
}
