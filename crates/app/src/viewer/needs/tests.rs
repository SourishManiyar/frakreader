//! The list of what a result depends on, used as a reader uses it, without a window.

use std::sync::Arc;

use iced::keyboard::{self, key::Named};

use super::super::previews::tests::{answer, boxed};
use super::super::tests::{press, press_key, send, split, to_other_side, viewer};
use super::super::*;
use crate::needs::tests::index;
use crate::needs::{InNeeds, Known, Row, name};
use crate::panel::Kind;
use crate::preview::cards::InBox;
use crate::tab::Indexed;
use crate::usages::Topic;

fn with(index: Index) -> Viewer {
    let mut viewer = viewer(3, None);
    viewer.tab_mut().path = Some("a.pdf".into());
    viewer.tab_mut().index = Indexed::Missing;
    give(&mut viewer, index);
    viewer
}

fn give(viewer: &mut Viewer, index: Index) {
    let id = viewer.tab().id;
    viewer.heard_of_index(id, Some(Arc::new(index)));
}

fn letter(viewer: &mut Viewer, letter: &str) {
    let key = keyboard::Key::Character(letter.into());
    press_key(viewer, key, keyboard::Modifiers::default());
}

fn named(viewer: &mut Viewer, key: Named) {
    press(viewer, key, keyboard::Modifiers::default());
}

/// Opens the box of one of the things, as a right click on it does.
fn open_box(viewer: &mut Viewer, thing: usize) {
    let link = viewer
        .tab()
        .own_link(Topic::Thing(thing))
        .expect("it is there");
    show(viewer, link);
}

fn show(viewer: &mut Viewer, link: crate::preview::rules::WholeLink) {
    viewer.show_in_box(link);
    // As after every message.
    send(viewer, Message::PreviewDue);
    answer(viewer);
}

/// The result at the top, and what is listed. Nothing if it is not known.
fn listed(viewer: &Viewer) -> Option<(usize, Vec<String>)> {
    let Known::Found(index, _, found) = viewer.tab().known_needs() else {
        return None;
    };
    let rows = 0..found.rows.len();
    let names = rows.filter_map(|row| Some(name(index, &found.need(row)?.on)));
    Some((found.top, names.collect()))
}

fn cursor(viewer: &Viewer) -> Option<usize> {
    viewer.tab().needs.as_ref()?.cursor
}

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

const DIRECT: [&str; 3] = ["Lemma 2", "Lemma 3", "[12, Theorem 5]"];

fn direct() -> Option<(usize, Vec<String>)> {
    Some((0, DIRECT.map(String::from).into()))
}

#[test]
fn t_lists_what_the_result_in_the_box_needs() {
    let mut viewer = with(index());
    open_box(&mut viewer, 0);
    let footer = viewer.popup_card(viewer.active).unwrap().footer;
    assert!(footer.unwrap().needs);
    letter(&mut viewer, "t");
    assert!(viewer.panel.shown && viewer.panel.kind == Kind::Needs);
    assert_eq!(listed(&viewer), direct());
    assert_eq!((viewer.count_needs(), cursor(&viewer)), (3, Some(0)));
    // The button does the same, also for another result.
    open_box(&mut viewer, 4);
    send(&mut viewer, Message::InBox(InBox::Needs));
    assert_eq!(listed(&viewer), Some((4, vec!["Lemma 1".into()])));
    // And again for the first one, whatever is at the top now.
    open_box(&mut viewer, 0);
    send(&mut viewer, Message::InBox(InBox::Needs));
    send(&mut viewer, Message::InNeeds(InNeeds::Top(1)));
    assert_eq!(listed(&viewer).unwrap().0, 3);
    send(&mut viewer, Message::InBox(InBox::Needs));
    assert_eq!(listed(&viewer), direct());
}

#[test]
fn a_formula_or_an_entry_has_no_such_button() {
    let mut viewer = with(index());
    let needs = |viewer: &Viewer| {
        viewer
            .popup_card(viewer.active)
            .unwrap()
            .footer
            .unwrap()
            .needs
    };
    open_box(&mut viewer, 2);
    assert!(!needs(&viewer));
    letter(&mut viewer, "t");
    assert!(matches!(viewer.tab().known_needs(), Known::Unknown));
    assert!(!viewer.is_in_needs(), "there is nothing to go through");
    let entry = viewer.tab().own_link(Topic::Entry(0)).unwrap();
    show(&mut viewer, entry);
    assert!(!needs(&viewer));
}

#[test]
fn a_click_jumps_and_back_returns() {
    let mut viewer = with(index());
    send(&mut viewer, Message::GoToPage(7));
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    for (action, to) in [
        (InNeeds::Go(1), 2),
        (InNeeds::Go(2), 9),
        (InNeeds::GoToTop, 0),
        (InNeeds::Proof(1), 1),
    ] {
        send(&mut viewer, Message::InNeeds(action));
        assert_eq!(page(&viewer), to, "{action:?}");
        assert_eq!(listed(&viewer), direct(), "the list stays");
        press(&mut viewer, Named::ArrowLeft, keyboard::Modifiers::ALT);
        assert_eq!(page(&viewer), 7, "{action:?}");
    }
    // An open row leads to the reference that it shows.
    send(&mut viewer, Message::InNeeds(InNeeds::Toggle(1)));
    send(&mut viewer, Message::InNeeds(InNeeds::Go(2)));
    assert_eq!(page(&viewer), 0);
    // They were clicked just before the list changed.
    for action in [
        InNeeds::Go(99),
        InNeeds::Proof(99),
        InNeeds::Toggle(99),
        InNeeds::Show(99),
        InNeeds::Top(99),
    ] {
        send(&mut viewer, Message::InNeeds(action));
    }
    assert_eq!(page(&viewer), 0);
}

#[test]
fn a_right_click_opens_the_box_of_a_row() {
    let mut viewer = with(index());
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    send(&mut viewer, Message::InBox(InBox::Close));
    assert_eq!(boxed(&viewer), None);
    // It is on another page than the one in view.
    assert_ne!(page(&viewer), 2);
    send(&mut viewer, Message::InNeeds(InNeeds::Show(1)));
    answer(&mut viewer);
    assert!(boxed(&viewer).is_some());
    let popup = viewer.tab().popup.as_ref().unwrap();
    assert_eq!(popup.link.topic, Some(Topic::Thing(3)));
    assert_eq!(listed(&viewer), direct(), "the list stays");
    // The same again closes it.
    send(&mut viewer, Message::InNeeds(InNeeds::Show(1)));
    assert_eq!(boxed(&viewer), None);
}

#[test]
fn the_list_can_be_used_without_the_mouse() {
    let mut viewer = with(index());
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    let before = page(&viewer);
    named(&mut viewer, Named::ArrowDown);
    assert_eq!((cursor(&viewer), page(&viewer)), (Some(1), before));
    named(&mut viewer, Named::ArrowRight);
    let open = viewer
        .tab()
        .needs
        .as_ref()
        .unwrap()
        .found
        .as_ref()
        .unwrap()
        .rows
        .len();
    assert_eq!(open, 7, "with the row to add one");
    named(&mut viewer, Named::ArrowLeft);
    named(&mut viewer, Named::Enter);
    assert_eq!((cursor(&viewer), page(&viewer)), (Some(1), 2));
    // T makes it the top, and Backspace goes back.
    letter(&mut viewer, "t");
    assert_eq!((listed(&viewer).unwrap().0, cursor(&viewer)), (3, Some(0)));
    named(&mut viewer, Named::Backspace);
    assert_eq!((listed(&viewer), cursor(&viewer)), (direct(), Some(0)));
    named(&mut viewer, Named::Backspace);
    assert_eq!(listed(&viewer), direct());
    // Esc leaves the list, which was opened last, and then closes the box.
    send(&mut viewer, Message::Escape);
    assert!(boxed(&viewer).is_some() && !viewer.is_in_needs());
    send(&mut viewer, Message::Escape);
    assert!(boxed(&viewer).is_none());
    named(&mut viewer, Named::ArrowDown);
    assert_eq!(cursor(&viewer), None);
    // T goes into the list again.
    letter(&mut viewer, "t");
    assert_eq!((listed(&viewer), cursor(&viewer)), (direct(), Some(0)));
    // A click with the mouse leaves it as well, and another list does not hear the keys.
    send(&mut viewer, Message::InNeeds(InNeeds::Go(0)));
    assert!(!viewer.is_in_needs());
    letter(&mut viewer, "t");
    send(&mut viewer, Message::ShowInPanel(Kind::Pinned));
    assert!(!viewer.is_in_needs());
}

#[test]
fn the_list_says_plainly_why_it_is_empty() {
    let mut viewer = with(index());
    letter(&mut viewer, "t");
    assert!(viewer.panel.shown);
    assert!(matches!(viewer.tab().known_needs(), Known::Nothing));
    // A scan.
    let mut viewer = with(Index::default());
    letter(&mut viewer, "t");
    assert!(matches!(viewer.tab().known_needs(), Known::NoText));
    // Without a proof there is only the statement, and the list says so.
    let mut unproved = index();
    unproved.proofs.clear();
    let mut viewer = with(unproved);
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    assert_eq!(listed(&viewer), Some((0, vec![])));
}

/// The box was open before the paper was read, or it is read anew.
#[test]
fn the_list_comes_when_the_index_does() {
    let mut viewer = with(index());
    open_box(&mut viewer, 0);
    viewer.tab_mut().index = Indexed::Missing;
    letter(&mut viewer, "t");
    assert!(matches!(viewer.tab().known_needs(), Known::NotReady));
    give(&mut viewer, index());
    assert_eq!(listed(&viewer), direct());
}

/// What is saved between sessions says nothing of what was asked for.
#[test]
fn nothing_of_the_list_is_written_to_the_disk() {
    let mut viewer = with(index());
    open_box(&mut viewer, 0);
    let before = viewer.state();
    letter(&mut viewer, "t");
    named(&mut viewer, Named::ArrowRight);
    let mut after = viewer.state();
    for name in ["pinned", "panel_needs"] {
        assert_eq!(after.settings.insert(name.into(), 0.0), Some(1.0));
    }
    assert_eq!(after, before);
}

#[test]
fn each_side_of_a_split_view_has_its_own_list() {
    let mut viewer = split();
    let index = Arc::new(index());
    for tab in &mut viewer.tabs {
        tab.path = Some("a.pdf".into());
        tab.set_index(&index, Arc::clone(&index));
    }
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    assert_eq!(listed(&viewer), direct());
    to_other_side(&mut viewer);
    assert_eq!(listed(&viewer), None);
    assert!(!viewer.is_in_needs());
}

/// Only rows in view become widgets, however long the list is.
#[test]
fn rows_have_kinds_that_fit_their_names() {
    let viewer = {
        let mut viewer = with(index());
        open_box(&mut viewer, 0);
        letter(&mut viewer, "t");
        named(&mut viewer, Named::ArrowRight);
        viewer
    };
    let Known::Found(_, _, found) = viewer.tab().known_needs() else {
        panic!("it is known");
    };
    assert!(matches!(
        found.rows[1],
        Row::Sentence {
            mention: 0,
            depth: 1
        }
    ));
}

/// "2 more are doubtful" opens with a click, and with Enter.
#[test]
fn the_doubtful_ones_are_shown_and_can_be_gone_to() {
    let mut index = index();
    index.mentions[1].confidence = 40;
    index.mentions[2].confidence = 40;
    let mut viewer = with(index);
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    assert_eq!(listed(&viewer), Some((0, vec!["Lemma 2".into()])));
    // Only those that are sure are counted at the top of the panel.
    assert_eq!(viewer.count_needs(), 1);
    let before = page(&viewer);
    named(&mut viewer, Named::ArrowDown);
    named(&mut viewer, Named::Enter);
    assert_eq!(listed(&viewer), direct());
    assert_eq!((page(&viewer), viewer.count_needs()), (before, 1));
    send(&mut viewer, Message::InNeeds(InNeeds::Go(2)));
    assert_eq!(page(&viewer), 2);
    send(&mut viewer, Message::InNeeds(InNeeds::Toggle(1)));
    assert_eq!(listed(&viewer), Some((0, vec!["Lemma 2".into()])));
}
