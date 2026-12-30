//! What happens in the window when something is put right, without a window.

use frakreader_analysis::correct::anchor;
use frakreader_model::{Aim, Destination, Link, Rect, Source, Target, Was};
use frakreader_store::FileHash;
use iced::keyboard::{self, key::Named};

use super::super::previews::tests::answer;
use super::super::tests::{press, press_key, send, viewer};
use super::super::{Message, Saved, Viewer};
use super::*;
use crate::needs::tests::index;
use crate::needs::{Known, name};

const NOTHING: Allowed = Allowed {
    links: false,
    previews: false,
};

pub fn with(index: Index) -> Viewer {
    let mut viewer = viewer(0, None);
    viewer.tab_mut().path = Some("a.pdf".into());
    viewer.tab_mut().index = Indexed::Missing;
    let id = viewer.tab().id;
    for page in 0..12 {
        viewer.tab_mut().set_links(page, Vec::new());
    }
    viewer.heard_of_index(id, Some(Arc::new(index)));
    viewer
}

pub fn now(viewer: &Viewer) -> &Index {
    viewer.tab().ready_index().unwrap()
}

pub fn list(viewer: &mut Viewer, top: usize) {
    let link = viewer.tab().own_link(Topic::Thing(top)).unwrap();
    viewer.show_in_box(link);
    send(viewer, Message::PreviewDue);
    answer(viewer);
    letter(viewer, "t");
}

pub fn letter(viewer: &mut Viewer, letter: &str) {
    let key = keyboard::Key::Character(letter.into());
    press_key(viewer, key, keyboard::Modifiers::default());
}

pub fn key(viewer: &mut Viewer, key: Named) {
    press(viewer, key, keyboard::Modifiers::default());
}

pub fn listed(viewer: &Viewer) -> Vec<String> {
    let Known::Found(index, _, found) = viewer.tab().known_needs() else {
        panic!("nothing is listed");
    };
    let rows = 0..found.rows.len();
    let names = rows.filter_map(|row| Some(name(index, &found.need(row)?.on)));
    names.collect()
}

fn need(index: &Index, of: usize, on: usize, needed: bool) -> Change {
    Change::Need {
        of: anchor(index, &Aim::Thing(of)).unwrap(),
        on: anchor(index, &Aim::Thing(on)).unwrap(),
        part: Some(String::new()),
        needed,
    }
}

fn leads(index: &Index, mention: usize, to: Option<usize>) -> Change {
    let mention = &index.mentions[mention];
    Change::Reference {
        places: mention.places.clone(),
        was: Was::Reference(mention.text.clone()),
        to: to.map(|to| anchor(index, &Aim::Thing(to)).unwrap()),
        part: String::new(),
        quote: None,
    }
}

#[test]
fn the_list_stays_open_where_it_was() {
    let index = index();
    let mut viewer = with(index.clone());
    list(&mut viewer, 0);
    // The second row opens, and the keyboard goes on below it.
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::ArrowRight);
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::ArrowDown);
    viewer.tab_mut().needs.as_mut().unwrap().offset = 33.0;
    let before = listed(&viewer);
    let formula = "Equation (4.1)";
    let wanted = ["Lemma 2", "Lemma 3", "Lemma 4", formula, "[12, Theorem 5]"];
    assert_eq!(before, wanted);
    viewer.put_right(need(&index, 0, 1, false), None);
    assert_eq!(listed(&viewer), before[1..]);
    let asked = viewer.tab().needs.as_ref().unwrap();
    assert_eq!((asked.offset, asked.cursor), (33.0, Some(2)), "at Lemma 4");
    viewer.put_right(need(&index, 0, 2, true), None);
    assert_eq!(listed(&viewer).len(), 5);
    send(&mut viewer, Message::Undo(false));
    send(&mut viewer, Message::Undo(false));
    assert_eq!(listed(&viewer), before);
    assert_eq!(*now(&viewer), index);
    send(&mut viewer, Message::Undo(true));
    assert_eq!(listed(&viewer), before[1..]);
}

#[test]
fn what_replaces_something_takes_its_place_in_one_step() {
    let index = index();
    let mut viewer = with(index.clone());
    list(&mut viewer, 0);
    let made = |viewer: &mut Viewer| viewer.active_book().corrections().len();
    viewer.put_right(leads(&index, 0, Some(4)), None);
    viewer.put_right(leads(&index, 0, None), None);
    assert_eq!(made(&mut viewer), 1);
    send(&mut viewer, Message::Undo(false));
    assert_eq!(
        (made(&mut viewer), listed(&viewer)[0].as_str()),
        (1, "Lemma 4")
    );
    send(&mut viewer, Message::Undo(false));
    // Back to what the rules say, so nothing has to be noted.
    viewer.put_right(need(&index, 0, 1, false), None);
    viewer.put_right(need(&index, 0, 1, true), None);
    assert_eq!((made(&mut viewer), listed(&viewer).len()), (0, 3));
    send(&mut viewer, Message::Undo(false));
    assert_eq!((made(&mut viewer), listed(&viewer).len()), (1, 2));
    // What cannot be done is said, and nothing is noted.
    viewer.put_right(need(&index, 0, 0, true), None);
    assert!(viewer.notice.as_ref().unwrap().contains("itself"));
    assert_eq!(made(&mut viewer), 1);
    let first = viewer.active_book().corrections()[0].made;
    viewer.take_back(&[first]);
    assert_eq!((made(&mut viewer), listed(&viewer).len()), (0, 3));
}

/// The link that the reader sees at the place of a mention.
pub fn on_top(viewer: &Viewer, mention: usize, allowed: Allowed) -> Option<WholeLink> {
    let place = index().mentions[mention].places[0];
    let point = Point {
        x: place.area.left + 5.0,
        y: place.area.top + 5.0,
    };
    let link = viewer.tab().link_on(place.page, point, allowed)?;
    viewer.tab().whole_link(link)
}

#[test]
fn a_reference_leads_elsewhere_whatever_the_settings_say() {
    let index = index();
    let mut viewer = with(index.clone());
    assert!(on_top(&viewer, 0, NOTHING).is_none());
    let link = on_top(&viewer, 0, Allowed::ALL).unwrap();
    assert_eq!(link.target.page, 1);
    viewer.show_in_box(link);
    answer(&mut viewer);
    viewer.put_right(leads(&index, 0, Some(4)), None);
    // Also with both settings off.
    let link = on_top(&viewer, 0, NOTHING).unwrap();
    assert_eq!((link.target.page, link.origin), (3, Origin::ByHand));
    let about = viewer.tab().about(&link);
    assert_eq!(about.label(), Some("Corrected"));
    // The box goes over to it.
    let popup = viewer.tab().popup.as_ref().unwrap();
    assert!(popup.is_for(&link));
    // It counts as a usage of the new one, and not of the old one.
    let used = |viewer: &Viewer, thing| {
        let index = now(viewer);
        frakreader_analysis::usages::usages(index, &Aim::Thing(thing))
            .sure
            .len()
    };
    assert_eq!((used(&viewer, 1), used(&viewer, 4)), (0, 3));
    viewer.put_right(leads(&index, 0, None), None);
    assert!(on_top(&viewer, 0, Allowed::ALL).is_none());
    assert!(viewer.tab().popup.is_none());
    assert_eq!(used(&viewer, 4), 2);
    send(&mut viewer, Message::Undo(false));
    assert!(on_top(&viewer, 0, NOTHING).is_some());
}

#[test]
fn a_link_of_the_document_is_covered_and_comes_back() {
    let index = index();
    let mut viewer = with(index.clone());
    let place = index.mentions[0].places[0];
    let link = Link {
        bounds: Rect {
            left: place.area.left - 1.0,
            ..place.area
        },
        target: Target::Page(Destination {
            page: 7,
            point: None,
            zoom: None,
        }),
    };
    viewer.tab_mut().set_links(0, vec![link.clone()]);
    let seen = |viewer: &Viewer| on_top(viewer, 0, Allowed::ALL).map(|link| link.target.page);
    assert_eq!(seen(&viewer), Some(7));
    viewer.put_right(leads(&index, 0, None), None);
    assert_eq!(seen(&viewer), None, "nothing happens there any more");
    // Also if the page is read later.
    viewer.tab_mut().set_links(0, vec![link]);
    assert_eq!(seen(&viewer), None);
    viewer.put_right(leads(&index, 0, Some(4)), None);
    assert_eq!(seen(&viewer), Some(3));
    let all: Vec<i64> = viewer
        .active_book()
        .corrections()
        .iter()
        .map(|c| c.made)
        .collect();
    viewer.take_back(&all);
    assert_eq!(seen(&viewer), Some(7));
}

/// A paper that is seen twice.
fn viewer_of_two() -> Viewer {
    let mut viewer = viewer(0, None);
    send(&mut viewer, Message::SplitTwice);
    viewer
}

/// The database answers before the index is built, or after another file with the same contents
/// was corrected.
#[test]
fn what_was_put_right_before_applies_to_an_index_that_is_built_later() {
    let index = index();
    let mut viewer = with(index.clone());
    viewer.put_right(need(&index, 0, 1, false), None);
    let corrections = viewer.active_book().corrections().to_vec();
    let mut again = viewer_of_two();
    let id = again.tab().id;
    let hash = FileHash([3; 32]);
    let place = Saved::Place(
        id,
        hash,
        None,
        Vec::new(),
        Default::default(),
        corrections,
        None,
    );
    send(&mut again, Message::Saved(place));
    again.heard_of_index(id, Some(Arc::new(index.clone())));
    assert_eq!(now(&again).by_hand.needs.len(), 1);
    // Both sides show the same paper, and there is one index in memory.
    let mut seen = again.tabs.iter().map(|tab| match &tab.index {
        Indexed::Ready(index) => Arc::as_ptr(index),
        _ => std::ptr::null(),
    });
    let first = seen.next().unwrap();
    assert!(!first.is_null() && seen.all(|other| other == first));
    // Without corrections it is the one that was given.
    let given = Arc::new(index);
    again.active_book().put_right(Vec::new(), &[]);
    let all: Vec<i64> = again
        .active_book()
        .corrections()
        .iter()
        .map(|c| c.made)
        .collect();
    again.take_back(&all);
    again.correct(id, Some(&given));
    let Indexed::Ready(now) = &again.tab().index else {
        panic!()
    };
    assert!(Arc::ptr_eq(now, &given));
}

#[test]
fn a_moved_end_counts_for_the_box() {
    let index = index();
    let mut viewer = with(index.clone());
    let link = viewer.tab().own_link(Topic::Thing(0)).unwrap();
    assert_eq!(link.end, None);
    viewer.show_in_box(link);
    answer(&mut viewer);
    let mut end = index.things[0].end;
    (end.area.top, end.area.bottom) = (140.0, 150.0);
    let of = anchor(&index, &Aim::Thing(0)).unwrap();
    viewer.put_right(Change::StatementEnd { of, end }, None);
    let popup = viewer.tab().popup.as_ref().unwrap();
    let shown = popup.next.as_ref().map_or(popup.link, |next| next.link);
    assert_eq!(shown.end, Some(end));
    assert_eq!(viewer.tab().about(&shown).label(), Some("Corrected"));
    assert_eq!(now(&viewer).mentions[0].source, Source::Inferred);
}

#[test]
fn the_list_is_used_without_the_mouse() {
    let index = index();
    let (one, two) = (need(&index, 0, 1, false), need(&index, 0, 3, false));
    let mut viewer = with(index);
    viewer.window_width = 1300.0;
    viewer.put_right(one, None);
    viewer.put_right(two, None);
    send(&mut viewer, Message::ShowCorrections);
    key(&mut viewer, Named::F6);
    assert_eq!(viewer.listed_corrections().len(), 2);
    key(&mut viewer, Named::ArrowDown);
    let last = viewer.listed_corrections()[1].0.made;
    key(&mut viewer, Named::Delete);
    let left: Vec<i64> = viewer
        .listed_corrections()
        .iter()
        .map(|own| own.0.made)
        .collect();
    assert!(left.len() == 1 && left[0] != last);
    // It was applied, so it need not be made anew.
    letter(&mut viewer, "c");
    assert!(viewer.choosing_now.is_none());
    key(&mut viewer, Named::Delete);
    assert!(viewer.listed_corrections().is_empty());
}
