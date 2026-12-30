//! References followed with the keyboard. Page 3 has two links of the document and one reference that
//! the index has found.

use frakreader_model::{Aim, Link, Rect};
use iced::keyboard::Modifiers;

use super::super::previews::tests::{answer, boxed};
use super::super::tests::{press, press_key, send, viewer};
use super::super::*;
use crate::chosen::Among;
use crate::inferred::tests::{index, mention, place};
use crate::reach::Part;
use crate::tab::Indexed;

fn link(top: f32, page: usize) -> Link {
    let bounds = Rect {
        left: 100.0,
        top,
        right: 160.0,
        bottom: top + 10.0,
    };
    let target = Destination {
        page,
        point: None,
        zoom: None,
    };
    Link {
        bounds,
        target: Target::Page(target),
    }
}

fn with_links() -> Viewer {
    let mut viewer = viewer(3, None);
    viewer
        .tab_mut()
        .set_links(3, vec![link(200.0, 8), link(60.0, 7)]);
    for page in [0, 1, 2, 4, 5] {
        viewer.tab_mut().set_links(page, Vec::new());
    }
    viewer.tab_mut().set_links(6, vec![link(300.0, 9)]);
    viewer.tab_mut().index = Indexed::Missing;
    let mut index = index();
    let at = vec![place(3, 100.0, 120.0, 160.0)];
    index.mentions = vec![mention(at, "Lemma 2.1", Aim::Thing(0), 95)];
    let id = viewer.tab().id;
    viewer.heard_of_index(id, Some(Arc::new(index)));
    viewer
}

fn key(viewer: &mut Viewer, key: Named) {
    press(viewer, key, Modifiers::default());
}

fn back(viewer: &mut Viewer) {
    press(viewer, Named::Tab, Modifiers::SHIFT);
}

fn letter(viewer: &mut Viewer, letter: &str) {
    let key = keyboard::Key::Character(letter.into());
    press_key(viewer, key, Modifiers::default());
}

/// The page and the height of the chosen one.
fn at(viewer: &Viewer) -> Option<(usize, f32)> {
    let id = viewer.tab().chosen()?.id;
    Some((id.page, viewer.tab().link(id)?.bounds.top))
}

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

#[test]
fn tab_goes_through_them_in_the_order_of_reading_and_enter_follows() {
    let mut viewer = with_links();
    let y = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().y();
    let before = y(&viewer);
    let mut seen = Vec::new();
    for _ in 0..3 {
        key(&mut viewer, Named::Tab);
        seen.push(at(&viewer).unwrap());
    }
    assert_eq!(seen, [(3, 60.0), (3, 120.0), (3, 200.0)]);
    assert_eq!(y(&viewer), before, "all of them are in view");
    back(&mut viewer);
    assert_eq!(at(&viewer), Some((3, 120.0)));
    key(&mut viewer, Named::Enter);
    assert_eq!(page(&viewer), 20, "where the lemma is");
    // Back again, it goes on from where it was.
    press(&mut viewer, Named::ArrowLeft, Modifiers::ALT);
    assert_eq!((page(&viewer), at(&viewer)), (3, Some((3, 120.0))));
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((3, 200.0)));
}

#[test]
fn after_the_last_one_in_view_it_goes_to_the_next_page_that_has_one() {
    let mut viewer = with_links();
    back(&mut viewer);
    assert_eq!(at(&viewer), Some((3, 200.0)), "the last one in view");
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((6, 300.0)));
    assert!(!viewer.tab().chosen_in_view().is_empty());
    // Nothing is known of page 7. As soon as it is, it goes on there by itself.
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((6, 300.0)));
    let seen = viewer.tab().view.as_ref().unwrap().pages_in_view();
    assert!(seen.contains(&7), "{seen:?}");
    viewer.tab_mut().set_links(7, vec![link(40.0, 1)]);
    send(&mut viewer, Message::PreviewDue);
    assert_eq!(at(&viewer), Some((7, 40.0)));
}

#[test]
fn scrolling_does_not_lose_it_and_what_is_out_of_view_begins_anew() {
    let mut viewer = with_links();
    key(&mut viewer, Named::Tab);
    key(&mut viewer, Named::Tab);
    send(
        &mut viewer,
        Message::Scroll {
            x: 0.0,
            y: 20.0,
            smooth: false,
        },
    );
    assert_eq!(at(&viewer), Some((3, 120.0)));
    key(&mut viewer, Named::End);
    assert!(viewer.tab().chosen_in_view().is_empty());
    // Enter shows it before it follows it.
    key(&mut viewer, Named::Enter);
    assert!(!viewer.tab().chosen_in_view().is_empty());
    assert_eq!(page(&viewer), 3);
    // Far away, the next one is the first in view.
    send(&mut viewer, Message::GoToPage(6));
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((6, 300.0)));
}

#[test]
fn b_opens_its_box_and_esc_closes_that_and_then_leaves_it() {
    let mut viewer = with_links();
    key(&mut viewer, Named::Tab);
    letter(&mut viewer, "b");
    answer(&mut viewer);
    assert!(boxed(&viewer).is_some());
    send(&mut viewer, Message::Escape);
    assert!(boxed(&viewer).is_none() && at(&viewer).is_some());
    send(&mut viewer, Message::Escape);
    assert_eq!(at(&viewer), None);
    // Without one the key does nothing.
    letter(&mut viewer, "b");
    assert!(boxed(&viewer).is_none());
}

#[test]
fn n_goes_to_the_results_themselves() {
    let mut viewer = with_links();
    viewer.go_to(20);
    viewer.tab_mut().set_links(20, Vec::new());
    letter(&mut viewer, "n");
    let chosen = viewer.tab().chosen().expect("the lemma");
    assert_eq!((chosen.among, chosen.id.page), (Among::Things, 20));
    // It leads nowhere else, so Enter shows it with where it is used.
    key(&mut viewer, Named::Enter);
    answer(&mut viewer);
    assert!(boxed(&viewer).is_some());
    assert_eq!(page(&viewer), 20);
}

#[test]
fn inferred_ones_are_left_out_if_they_are_switched_off() {
    let mut viewer = with_links();
    send(&mut viewer, Message::InferredLinks(false));
    send(&mut viewer, Message::InferredPreviews(false));
    key(&mut viewer, Named::Tab);
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((3, 200.0)));
    // With previews only, Enter does not jump, as a click does not.
    send(&mut viewer, Message::InferredPreviews(true));
    back(&mut viewer);
    assert_eq!(at(&viewer), Some((3, 120.0)));
    key(&mut viewer, Named::Enter);
    assert_eq!(page(&viewer), 3);
}

#[test]
fn a_click_and_another_part_take_the_keyboard_away() {
    let mut viewer = with_links();
    key(&mut viewer, Named::Tab);
    send(&mut viewer, Message::Pressed(mouse::Button::Left));
    assert_eq!(at(&viewer), None);
    // In the toolbar, Tab goes through its buttons.
    key(&mut viewer, Named::F6);
    key(&mut viewer, Named::Tab);
    assert_eq!((at(&viewer), viewer.keyboard_at()), (None, Part::Toolbar));
}

#[test]
fn a_frame_leaves_the_same_space_on_all_sides_at_any_scale() {
    let part = frakreader_render::Place {
        left: 200.0,
        top: 100.0,
        width: 80.0,
        height: 20.0,
    };
    let at = super::around(&part, 3.0, 2.0);
    assert_eq!((at.x, at.y), (97.0, 47.0));
    assert_eq!((at.width, at.height), (46.0, 16.0));
}

/// While the box of the chosen one is open, the arrows read on in it, and the page stays.
#[test]
fn the_arrows_scroll_the_box_that_was_opened_with_a_key() {
    let mut viewer = with_links();
    let y = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().y();
    let from = |viewer: &Viewer| viewer.tab().popup.as_ref().unwrap().from;
    let page = y(&viewer);
    key(&mut viewer, Named::Tab);
    letter(&mut viewer, "b");
    answer(&mut viewer);
    if !viewer.box_scrolls() {
        // A low window, so that not all of it fits.
        send(
            &mut viewer,
            Message::Bounds(PixelSize {
                width: 986,
                height: 160,
            }),
        );
        answer(&mut viewer);
    }
    assert!(viewer.box_scrolls());
    let page = if y(&viewer) == page { page } else { y(&viewer) };
    key(&mut viewer, Named::ArrowDown);
    let line = from(&viewer);
    assert!(line > 0.0);
    key(&mut viewer, Named::ArrowUp);
    assert_eq!((from(&viewer), y(&viewer)), (0.0, page));
    // Its buttons have the same keys for that.
    key(&mut viewer, Named::F6);
    assert_eq!(viewer.keyboard_at(), Part::Box);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!((from(&viewer), y(&viewer)), (line, page));
    send(&mut viewer, Message::Escape);
    send(&mut viewer, Message::Escape);
    assert!(boxed(&viewer).is_none());
    key(&mut viewer, Named::ArrowDown);
    assert!(viewer.pane.glide.is_some(), "now it is the page that moves");
}

/// What comes into view leaves the same space on the side where it came from, and no page is jumped.
#[test]
fn what_is_chosen_out_of_view_comes_just_into_it() {
    let mut viewer = with_links();
    for _ in 0..4 {
        key(&mut viewer, Named::Tab);
    }
    assert_eq!(at(&viewer), Some((6, 300.0)));
    let window = |viewer: &Viewer| f64::from(viewer.tab().view.as_ref().unwrap().window().height);
    let place = |viewer: &Viewer| viewer.tab().chosen_in_view()[0];
    let below = window(&viewer) - place(&viewer).top - place(&viewer).height;
    assert!((below - 60.0).abs() < 1.0, "{below}");
    // Above the first part of a page it is the same.
    for _ in 0..3 {
        back(&mut viewer);
    }
    assert_eq!(at(&viewer), Some((3, 60.0)));
    let above = place(&viewer).top;
    assert!((above - 60.0).abs() < 1.0, "{above}");
    // On a screen with twice as many pixels it is as much to the eye.
    send(&mut viewer, Message::ScaleFactor(2.0));
    send(&mut viewer, Message::GoToPage(10));
    viewer.tab_mut().set_links(9, Vec::new());
    viewer.tab_mut().set_links(8, Vec::new());
    viewer.tab_mut().set_links(7, vec![link(300.0, 1)]);
    viewer.tab_mut().set_links(10, Vec::new());
    back(&mut viewer);
    assert_eq!(at(&viewer).map(|(page, _)| page), Some(7));
    let above = place(&viewer).top;
    assert!((above - 120.0).abs() < 1.0, "{above}");
}

/// The references of a document that is read again are found by their places.
#[test]
fn the_chosen_one_is_still_there_after_a_correction() {
    let mut viewer = with_links();
    key(&mut viewer, Named::Tab);
    key(&mut viewer, Named::Tab);
    assert_eq!(at(&viewer), Some((3, 120.0)));
    // Another one before it, so its number is not the same.
    let mut index = index();
    let before = vec![place(3, 100.0, 80.0, 160.0)];
    let same = vec![place(3, 100.0, 120.0, 160.0)];
    index.mentions = vec![
        mention(before, "Lemma 2.1", Aim::Thing(0), 95),
        mention(same, "Lemma 2.1", Aim::Thing(0), 95),
    ];
    let id = viewer.tab().id;
    let old = viewer.tab().chosen().unwrap().id;
    viewer.tab_mut().index = Indexed::Missing;
    viewer.indexes.clear();
    viewer.heard_of_index(id, Some(Arc::new(index)));
    assert_eq!(at(&viewer), Some((3, 120.0)));
    assert_ne!(viewer.tab().chosen().unwrap().id, old);
    back(&mut viewer);
    assert_eq!(at(&viewer), Some((3, 80.0)));
}
