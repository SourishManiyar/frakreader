use iced::keyboard::Modifiers;

use super::super::tests::{press, send, viewer};
use super::super::*;
use super::*;

fn key(viewer: &mut Viewer, key: Named) {
    press(viewer, key, Modifiers::default());
}

/// Those that have a way to go.
fn moving(viewer: &Viewer) -> Vec<Part> {
    let parts = Part::ALL.into_iter();
    parts
        .filter(|part| viewer.motion.part(*part) < 1.0)
        .collect()
}

#[test]
fn what_opens_moves_once_and_then_nothing_asks_for_frames() {
    let mut viewer = viewer(3, None);
    send(&mut viewer, Message::Motion(true));
    assert!(!viewer.animating());
    key(&mut viewer, Named::F9);
    assert_eq!(moving(&viewer), [Part::Sidebar]);
    assert!(viewer.animating());
    let start = Instant::now();
    for frame in 0..20 {
        send(
            &mut viewer,
            Message::Frame(start + Duration::from_millis(16 * frame)),
        );
    }
    assert!(moving(&viewer).is_empty() && !viewer.animating());
    // What closes is gone at once, and so is its movement.
    key(&mut viewer, Named::F8);
    send(&mut viewer, Message::ToggleMoreMenu);
    assert_eq!(moving(&viewer), [Part::Panel, Part::Over]);
    key(&mut viewer, Named::F8);
    send(&mut viewer, Message::CloseOverlay);
    assert!(moving(&viewer).is_empty() && !viewer.animating());
}

#[test]
fn nothing_moves_if_neither_the_user_nor_the_desktop_wants_it() {
    let mut viewer = viewer(3, None);
    // It is not known yet.
    key(&mut viewer, Named::F9);
    assert!(moving(&viewer).is_empty());
    for (desktop, user, moves) in [
        (true, None, true),
        (false, None, false),
        (false, Some(true), true),
        (true, Some(false), false),
    ] {
        viewer.prefs.motion = user;
        send(&mut viewer, Message::DesktopMoves(desktop));
        send(&mut viewer, Message::ToggleSettings);
        assert_eq!(!moving(&viewer).is_empty(), moves, "{desktop} {user:?}");
        assert_eq!(viewer.moves(), moves);
        send(&mut viewer, Message::CloseOverlay);
    }
}

#[test]
fn another_tab_shows_what_is_open_in_it_without_moving() {
    let mut viewer = super::super::tests::split();
    send(&mut viewer, Message::Motion(true));
    send(&mut viewer, Message::SelectTab(0));
    let shown = crate::preview::rules::WholeLink {
        document: viewer.tab().id,
        origin: crate::page::Origin::Document,
        page: 3,
        first: 0,
        last: 0,
        target: Destination {
            page: 9,
            point: None,
            zoom: None,
        },
        topic: None,
        end: None,
    };
    viewer.show_in_box(shown);
    let open = viewer.what_is_open();
    send(&mut viewer, Message::SelectTab(1));
    assert_ne!(viewer.what_is_open().paper, open.paper);
    send(&mut viewer, Message::SelectTab(0));
    assert!(moving(&viewer).is_empty());
}

#[test]
fn a_box_that_takes_the_place_of_a_preview_does_not_fade_in() {
    let mut viewer = viewer(3, None);
    send(&mut viewer, Message::Motion(true));
    let mut before = viewer.what_is_open();
    let mut opened = |viewer: &mut Viewer, preview| {
        (before.preview, before.parts) = (preview, [false; Part::ALL.len()]);
        viewer.motion = Motion::default();
        let _ = viewer.move_what_opened(before);
        moving(viewer)
    };
    viewer.show_in_box(crate::preview::rules::WholeLink {
        document: viewer.tab().id,
        origin: crate::page::Origin::Document,
        page: 3,
        first: 0,
        last: 0,
        target: Destination {
            page: 9,
            point: None,
            zoom: None,
        },
        topic: None,
        end: None,
    });
    viewer.sidebar.shown = true;
    assert_eq!(opened(&mut viewer, false), [Part::Sidebar, Part::Box]);
    assert_eq!(opened(&mut viewer, true), [Part::Sidebar]);
}
