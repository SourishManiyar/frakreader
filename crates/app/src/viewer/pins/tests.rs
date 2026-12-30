//! Pinned results in the viewer, without a window. What is saved is looked at in the store.

use frakreader_model::Destination;
use frakreader_render::Tile;
use frakreader_store::Highlights;

use super::super::previews::tests::{answer, boxed, prepare, right_click, theorem, with_links};
use super::super::tests::{on, open, press, send, split, to_other_side};
use super::*;
use crate::preview::cards::InBox;
use crate::saver::Saved;
use crate::split::Side;

const HASH: FileHash = FileHash([7; 32]);

fn pin(viewer: &mut Viewer, link: usize) {
    right_click(viewer, link);
    answer(viewer);
    send(viewer, Message::InBox(InBox::Pin));
}

fn titles(viewer: &Viewer) -> Vec<&str> {
    let titles = viewer
        .tab()
        .pins
        .iter()
        .map(|pin| pin.title().unwrap_or("?"));
    titles.collect()
}

/// The render thread has read this page.
fn read(viewer: &mut Viewer, page: usize) {
    viewer.tab_mut().set_text(page, theorem(page));
    send(viewer, Message::PreviewDue);
}

fn known(id: u64, pins: Vec<Pin>) -> Message {
    Message::Saved(Saved::Place(
        DocumentId(id),
        HASH,
        None,
        pins,
        Highlights::default(),
        Vec::new(),
        None,
    ))
}

/// As they would be saved.
fn saved(viewer: &Viewer) -> Vec<Pin> {
    viewer.tab().pins.iter().map(Pinned::to_saved).collect()
}

#[test]
fn the_pin_moves_the_box_to_the_panel_and_the_same_result_is_kept_once() {
    let mut viewer = with_links();
    assert!(!viewer.panel.shown);
    pin(&mut viewer, 0);
    assert_eq!(boxed(&viewer), None);
    assert!(viewer.panel.shown);
    pin(&mut viewer, 3);
    assert_eq!(titles(&viewer), ["Theorem 20", "Theorem 22"]);
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    assert!(viewer.is_pinned(0));
    send(&mut viewer, Message::InBox(InBox::Pin));
    assert_eq!(titles(&viewer), ["Theorem 20", "Theorem 22"]);
    right_click(&mut viewer, 1);
    answer(&mut viewer);
    assert!(!viewer.is_pinned(0));
}

#[test]
fn pins_are_moved_removed_and_gone_to() {
    let mut viewer = with_links();
    for link in [0, 1, 3] {
        pin(&mut viewer, link);
    }
    send(&mut viewer, Message::InPanel(InPanel::Up(2)));
    assert_eq!(titles(&viewer), ["Theorem 20", "Theorem 22", "Theorem 21"]);
    send(&mut viewer, Message::InPanel(InPanel::Down(0)));
    assert_eq!(titles(&viewer), ["Theorem 22", "Theorem 20", "Theorem 21"]);
    let nowhere = [
        InPanel::Up(0),
        InPanel::Down(2),
        InPanel::Remove(3),
        InPanel::Go(3),
    ];
    for action in nowhere {
        send(&mut viewer, Message::InPanel(action));
    }
    assert_eq!(titles(&viewer).len(), 3);
    send(&mut viewer, Message::InPanel(InPanel::Go(1)));
    let page = viewer.tab().view.as_ref().unwrap().current_page();
    assert_eq!(page, 20);
    send(&mut viewer, Message::Back);
    assert_eq!(viewer.tab().view.as_ref().unwrap().current_page(), 3);
    send(&mut viewer, Message::InPanel(InPanel::Remove(0)));
    assert_eq!(titles(&viewer), ["Theorem 20", "Theorem 21"]);
}

#[test]
fn saved_pins_come_back_and_their_titles_are_read_from_the_page() {
    let mut viewer = with_links();
    pin(&mut viewer, 0);
    let pins = saved(&viewer);
    let mut viewer = with_links();
    send(&mut viewer, known(1, pins.clone()));
    send(&mut viewer, Message::TogglePanel);
    assert_eq!(titles(&viewer), ["?"]);
    assert_eq!(viewer.prepare_pins().texts, [20]);
    read(&mut viewer, 20);
    assert_eq!(titles(&viewer), ["Theorem 20"]);
    assert_eq!(viewer.prepare_pins().texts, []);
    assert_eq!(saved(&viewer), pins);
    // The same one again, from a link.
    pin(&mut viewer, 0);
    assert_eq!(titles(&viewer).len(), 1);
}

#[test]
fn what_was_pinned_before_the_paper_was_known_is_added_to_the_saved_ones() {
    let mut other = with_links();
    pin(&mut other, 0);
    pin(&mut other, 1);
    let mut viewer = with_links();
    pin(&mut viewer, 3);
    pin(&mut viewer, 1);
    send(&mut viewer, known(1, saved(&other)));
    // The page of the second one has been read.
    assert_eq!(titles(&viewer), ["?", "Theorem 21", "Theorem 22"]);
    // One that was closed, and is heard of too late.
    send(&mut viewer, known(99, saved(&other)));
}

#[test]
fn a_changed_paper_loses_its_pins() {
    let mut viewer = with_links();
    pin(&mut viewer, 0);
    viewer.tab_mut().load = crate::tab::Load::Opening;
    viewer.tab_mut().file = None;
    open(&mut viewer, 1);
    assert_eq!(titles(&viewer).len(), 0, "they may show something else now");
}

#[test]
fn both_sides_with_the_same_paper_share_pins_and_others_have_their_own() {
    let mut viewer = with_links();
    send(&mut viewer, Message::SplitTwice);
    prepare(&mut viewer);
    pin(&mut viewer, 0);
    let pins =
        |viewer: &Viewer| -> Vec<usize> { viewer.tabs.iter().map(|tab| tab.pins.len()).collect() };
    assert_eq!(pins(&viewer), [1, 1]);
    to_other_side(&mut viewer);
    send(&mut viewer, Message::InPanel(InPanel::Remove(0)));
    assert_eq!(pins(&viewer), [0, 0]);

    let mut viewer = split();
    prepare(&mut viewer);
    let all = viewer.tabs.len();
    let mut only = vec![0; all];
    let id = viewer.tab().id;
    let link = super::super::LinkId {
        document: id,
        origin: crate::page::Origin::Document,
        page: 3,
        index: 0,
    };
    let side = Side::Second;
    on(&mut viewer, side, Message::OpenBox(link));
    answer(&mut viewer);
    on(&mut viewer, side, Message::InBox(InBox::Pin));
    only[viewer.active] = 1;
    assert_eq!(pins(&viewer), only);
}

/// The same contents in two files.
#[test]
fn a_copy_of_the_paper_has_the_pins_that_are_not_written_yet() {
    let mut viewer = with_links();
    send(&mut viewer, known(1, Vec::new()));
    pin(&mut viewer, 0);
    send(&mut viewer, Message::OpenFile("/papers/copy.pdf".into()));
    open(&mut viewer, 2);
    send(&mut viewer, known(2, Vec::new()));
    assert_eq!(viewer.tab().pins.len(), 1);
    send(&mut viewer, Message::InPanel(InPanel::Remove(0)));
    assert!(viewer.tabs.iter().all(|tab| tab.pins.is_empty()));
}

#[test]
fn only_pins_in_view_are_rendered_and_none_while_the_panel_is_hidden() {
    let mut viewer = with_links();
    let area = frakreader_model::Rect {
        left: 70.0,
        top: 100.0,
        right: 520.0,
        bottom: 500.0,
    };
    let pin = |page: usize| Pin {
        inferred: None,
        page,
        point: None,
        parts: vec![(page, area)],
    };
    send(&mut viewer, known(1, (0..30).map(pin).collect()));
    assert!(viewer.prepare_pins().tiles.is_empty());
    press(
        &mut viewer,
        iced::keyboard::key::Named::F8,
        iced::keyboard::Modifiers::empty(),
    );
    assert!(viewer.panel.shown);
    let pages = |tiles: &[Tile]| -> Vec<usize> {
        let mut pages: Vec<usize> = tiles.iter().map(|tile| tile.page).collect();
        pages.dedup();
        pages
    };
    let first = pages(&viewer.prepare_pins().tiles);
    assert!(first[0] == 0 && first.len() < 6, "{first:?}");
    send(&mut viewer, Message::PanelScrolled(1e6));
    let last = pages(&viewer.prepare_pins().tiles);
    assert!(last.ends_with(&[29]) && last.len() < 6, "{last:?}");
    // One on a page that the paper does not have, from a damaged database.
    let odd = Pin {
        inferred: None,
        page: 999,
        point: None,
        parts: vec![(999, area)],
    };
    let odd = [odd].iter().map(Pinned::from_saved).collect();
    viewer.tab_mut().pins = odd;
    send(&mut viewer, Message::PanelScrolled(0.0));
    assert!(viewer.prepare_pins().texts.is_empty());
    let nowhere = Destination {
        page: 999,
        point: None,
        zoom: None,
    };
    assert_eq!(
        viewer.tab().pins[0].target(),
        frakreader_model::Target::Page(nowhere)
    );
}

#[test]
fn the_sidebar_and_the_panel_leave_room_for_the_pages() {
    let mut viewer = with_links();
    viewer.sidebar.shown = true;
    viewer.panel.shown = true;
    for (window, sidebar, panel) in [
        (1600.0, 260.0, 400.0),
        (800.0, 260.0, 330.0),
        (600.0, 210.0, 180.0),
        (390.0, 0.0, 180.0),
        // Too narrow for the panel.
        (380.0, 180.0, 0.0),
    ] {
        viewer.window_width = window;
        assert_eq!(viewer.side_widths(), (sidebar, panel), "{window}");
        let pages = viewer.pages_area(500.0);
        assert!(pages.x + pages.width <= window);
        assert!(pages.width >= 190.0, "{window}: {}", pages.width);
    }
    let state = viewer.state();
    assert_eq!(state.settings["pinned"], 1.0);
    assert_eq!(state.settings["pinned_width"], 400.0);
}

/// As in a split view, where the pages are small and the panel has room.
#[test]
fn pins_can_be_read_although_the_pages_are_small() {
    let mut viewer = with_links();
    pin(&mut viewer, 0);
    send(&mut viewer, Message::ZoomBy(0.2, (10.0, 10.0)));
    let scale = |viewer: &Viewer| viewer.pin_strips()[0].as_ref().unwrap().scale();
    let actual = viewer.actual_size();
    viewer.panel.width = 900.0;
    viewer.window_width = 1600.0;
    assert!((scale(&viewer) - actual).abs() < 1e-9, "{}", scale(&viewer));
    // Not wider than the panel.
    viewer.panel.width = 180.0;
    let strip = viewer.pin_strips().remove(0).unwrap();
    assert!(strip.width() <= f64::from(panel::paper_width(180.0)) + 1.0);
}

#[test]
fn pins_are_used_without_the_mouse() {
    use crate::reach::Part;
    use iced::keyboard::{Modifiers, key::Named};

    let mut viewer = with_links();
    viewer.window_width = 1300.0;
    for link in [0, 1, 3] {
        pin(&mut viewer, link);
    }
    send(&mut viewer, Message::InBox(InBox::Close));
    let none = Modifiers::default();
    press(&mut viewer, Named::F6, none);
    assert_eq!(viewer.row_at(Part::Panel), Some(0));
    press(&mut viewer, Named::ArrowDown, Modifiers::SHIFT);
    assert_eq!(titles(&viewer), ["Theorem 21", "Theorem 20", "Theorem 22"]);
    assert_eq!(viewer.row_at(Part::Panel), Some(1), "it goes along");
    press(&mut viewer, Named::Enter, none);
    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    assert_eq!((page(&viewer), viewer.keyboard_at()), (20, Part::Panel));
    press(&mut viewer, Named::End, none);
    press(&mut viewer, Named::Delete, none);
    assert_eq!(titles(&viewer), ["Theorem 21", "Theorem 20"]);
    assert_eq!(viewer.row_at(Part::Panel), Some(1), "the last one now");
    press(&mut viewer, Named::ArrowUp, Modifiers::SHIFT);
    assert_eq!(titles(&viewer), ["Theorem 20", "Theorem 21"]);
    // The last one takes the rows along, and Tab still finds the buttons.
    press(&mut viewer, Named::Delete, none);
    press(&mut viewer, Named::Delete, none);
    assert_eq!(
        (viewer.row_at(Part::Panel), titles(&viewer).len()),
        (None, 0)
    );
    press(&mut viewer, Named::Tab, none);
    assert_eq!(viewer.keyboard_at(), Part::Panel);
}
