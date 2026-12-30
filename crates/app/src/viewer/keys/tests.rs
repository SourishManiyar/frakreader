use iced::keyboard::Modifiers;

use super::super::previews::tests::{answer, boxed};
use super::super::tests::{press, send, viewer};
use super::super::*;

/// Whatever is open, it closes in the order opposite to the one in which it was opened.
#[test]
fn esc_closes_the_last_thing_first() {
    let show = |viewer: &mut Viewer| {
        let target = Destination {
            page: 9,
            point: None,
            zoom: None,
        };
        let link = crate::preview::rules::WholeLink {
            document: viewer.tab().id,
            origin: crate::page::Origin::Document,
            page: 3,
            first: 0,
            last: 0,
            target,
            topic: None,
            end: None,
        };
        viewer.show_in_box(link);
        send(viewer, Message::PreviewDue);
        answer(viewer);
    };
    let is_open = |viewer: &Viewer| (boxed(viewer).is_some(), viewer.tab().search.is_some());
    let mut viewer = viewer(3, None);
    show(&mut viewer);
    send(&mut viewer, Message::OpenSearch);
    assert_eq!(is_open(&viewer), (true, true));
    send(&mut viewer, Message::Escape);
    assert_eq!(is_open(&viewer), (true, false));
    send(&mut viewer, Message::Escape);
    assert_eq!(is_open(&viewer), (false, false));

    send(&mut viewer, Message::OpenSearch);
    show(&mut viewer);
    press(&mut viewer, Named::F6, Modifiers::default());
    send(&mut viewer, Message::ToggleSettings);
    for left in [(true, true), (true, true), (false, true), (false, false)] {
        send(&mut viewer, Message::Escape);
        assert_eq!(is_open(&viewer), left);
    }
    // Nothing is left, and that does no harm.
    send(&mut viewer, Message::Escape);
}

fn named(key: Named) -> keyboard::Key {
    keyboard::Key::Named(key)
}

#[test]
fn what_keys_do_among_buttons() {
    use super::super::keys::{AmongButtons, among_buttons};
    let previous = Some(AmongButtons::Go(To::Previous));
    let next = Some(AmongButtons::Go(To::Next));
    for (key, shift, does) in [
        (Named::Tab, false, next),
        (Named::Tab, true, previous),
        (Named::ArrowUp, false, previous),
        (Named::ArrowLeft, false, previous),
        (Named::ArrowDown, false, next),
        (Named::ArrowRight, true, next),
        (Named::PageUp, false, Some(AmongButtons::Scroll(-1.0))),
        (Named::PageDown, false, Some(AmongButtons::Scroll(1.0))),
        (Named::Home, false, Some(AmongButtons::End(0.0))),
        (Named::End, false, Some(AmongButtons::End(1.0))),
        (Named::Enter, false, Some(AmongButtons::Use)),
        (Named::Space, false, Some(AmongButtons::Use)),
        (Named::Delete, false, None),
    ] {
        assert_eq!(among_buttons(&named(key), shift), does, "{key:?} {shift}");
    }
    assert_eq!(
        among_buttons(&keyboard::Key::Character("d".into()), false),
        None
    );
}

#[test]
fn how_far_keys_read_on() {
    let by = |key, shift| super::super::keys::reads_on(&named(key), shift, 10.0, 200.0);
    assert_eq!(by(Named::ArrowDown, false), Some(10.0));
    assert_eq!(by(Named::ArrowUp, false), Some(-10.0));
    assert_eq!(by(Named::PageDown, false), Some(200.0));
    assert_eq!(by(Named::PageUp, false), Some(-200.0));
    assert_eq!(by(Named::Space, false), Some(200.0));
    assert_eq!(by(Named::Space, true), Some(-200.0));
    assert_eq!(by(Named::Home, false), None);
}
