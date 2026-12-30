//! References that the document has no link for, used as a reader uses them, without a window.

use std::sync::Arc;
use std::time::Duration;

use frakreader_model::{Aim, Destination, Index, Link, Rect, Target, WebAddress};
use iced::keyboard;
use iced::keyboard::key::Named;

use super::previews::tests::{answer, boxed, some};
use super::tests::{on, press, send, split, viewer};
use super::*;
use crate::inferred::tests::{index, mention, place};
use crate::inferred::{Allowed, Sure};
use crate::page::Origin;
use crate::preview::cards::InBox;
use crate::preview::rules::DELAY;
use crate::tab::Indexed;

/// On page 3: "Lemma 2.1", "[12]" with less trust, "Theorem 5" of [12], and an address.
fn paper() -> Index {
    let at = |top: f32| vec![place(3, 100.0, top, 160.0)];
    let mut found = index();
    let address = WebAddress::new("https://arxiv.org/abs/math/9508203").unwrap();
    let mut part = mention(at(140.0), "Theorem 5", Aim::Entry(0), 95);
    part.part = "Theorem 5".into();
    found.mentions = vec![
        mention(at(100.0), "Lemma 2.1", Aim::Thing(0), 95),
        mention(at(120.0), "[12]", Aim::Entry(0), 75),
        part,
        mention(at(160.0), "math/9508203", Aim::Web(address), 95),
    ];
    found
}

const LEMMA: usize = 0;
const CITED: usize = 1;
const PART: usize = 2;
const ADDRESS: usize = 3;

fn with_index(links: Vec<Link>) -> Viewer {
    let mut viewer = viewer(3, None);
    viewer.tab_mut().set_links(3, links);
    viewer.tab_mut().index = Indexed::Missing;
    let id = viewer.tab().id;
    viewer.heard_of_index(id, Some(Arc::new(paper())));
    viewer
}

fn id(viewer: &Viewer, mention: usize) -> LinkId {
    let links = viewer.tab().links_of(3, Allowed::ALL);
    let mut links = links.filter(|(id, _)| id.origin == Origin::Index);
    let place = 100.0 + 20.0 * mention as f32;
    let found = links.find(|(_, link)| (link.bounds.top - place).abs() < 0.1);
    found.expect("it is on the page").0
}

fn rest_on(viewer: &mut Viewer, mention: usize) {
    let link = id(viewer, mention);
    send(viewer, Message::Hover(Some(link)));
    answer(viewer);
    std::thread::sleep(DELAY + Duration::from_millis(5));
    send(viewer, Message::PreviewDue);
}

/// The title of the hover preview and what stands beside it.
fn hovering(viewer: &Viewer) -> Option<(String, Option<&'static str>)> {
    let card = viewer.hover_card(viewer.active, &viewer.pane)?;
    Some((card.title, card.label))
}

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

fn set(viewer: &mut Viewer, links: bool, previews: bool) {
    send(viewer, Message::InferredLinks(links));
    send(viewer, Message::InferredPreviews(previews));
}

#[test]
fn a_click_jumps_and_back_returns() {
    let mut viewer = with_index(Vec::new());
    let link = id(&viewer, LEMMA);
    send(&mut viewer, Message::Follow(link));
    assert_eq!(page(&viewer), 20);
    press(&mut viewer, Named::ArrowLeft, keyboard::Modifiers::ALT);
    assert_eq!(page(&viewer), 3);
    press(&mut viewer, Named::ArrowRight, keyboard::Modifiers::ALT);
    assert_eq!(page(&viewer), 20);
}

#[test]
fn previews_say_that_they_are_inferred_and_how_sure_that_is() {
    let mut viewer = with_index(Vec::new());
    rest_on(&mut viewer, LEMMA);
    let theorem = |page: usize| format!("Theorem {page}");
    assert_eq!(hovering(&viewer), Some((theorem(20), Some("Inferred"))));
    rest_on(&mut viewer, CITED);
    let low = Some("Inferred, low confidence");
    assert_eq!(hovering(&viewer), Some((theorem(21), low)));
    // "[12, Theorem 5]" shows the entry, and names the theorem.
    rest_on(&mut viewer, PART);
    let title = format!("{}, Theorem 5", theorem(21));
    assert_eq!(hovering(&viewer), Some((title.clone(), Some("Inferred"))));
    let link = id(&viewer, PART);
    send(&mut viewer, Message::OpenBox(link));
    answer(&mut viewer);
    let card = viewer.popup_card(viewer.active).unwrap();
    assert_eq!((card.title, card.label), (title, Some("Inferred")));
}

/// Each of the four combinations: whether a click jumps, and whether there are previews.
#[test]
fn the_two_settings_work_on_their_own() {
    for (links, previews) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut viewer = with_index(Vec::new());
        set(&mut viewer, links, previews);
        let shown = viewer.tab().links_in_view(viewer.prefs.inferred).len();
        let expected = match (links, previews) {
            (true, _) => 4,
            // An address has no preview.
            (false, true) => 3,
            (false, false) => 0,
        };
        assert_eq!(shown, expected, "{links} {previews}");
        rest_on(&mut viewer, LEMMA);
        assert_eq!(hovering(&viewer).is_some(), previews, "{links} {previews}");
        let link = id(&viewer, LEMMA);
        send(&mut viewer, Message::OpenBox(link));
        answer(&mut viewer);
        assert_eq!(boxed(&viewer).is_some(), previews, "{links} {previews}");
    }
}

/// Links of the document do not depend on them, also if the index has corrected them.
#[test]
fn links_of_the_document_work_with_both_settings_off() {
    let target = Destination {
        page: 22,
        point: Some(frakreader_model::Point { x: 79.0, y: 296.0 }),
        zoom: None,
    };
    let link = Link {
        bounds: place(3, 145.0, 101.0, 160.0).area,
        target: Target::Page(target),
    };
    let mut viewer = with_index(vec![link]);
    // It lies on "2.1", so the reference below it does nothing.
    let links = viewer.tab().links_of(3, Allowed::ALL);
    assert_eq!(
        links.filter(|(id, _)| id.origin == Origin::Index).count(),
        3
    );
    set(&mut viewer, false, false);
    let links = viewer.tab().links_in_view(viewer.prefs.inferred);
    let [(link, _)] = links[..] else {
        panic!("{links:?}");
    };
    send(&mut viewer, Message::OpenBox(link));
    answer(&mut viewer);
    let card = viewer.popup_card(viewer.active).unwrap();
    assert_eq!((card.title.as_str(), card.label), ("Theorem 22", None));
    send(&mut viewer, Message::Follow(link));
    assert_eq!(page(&viewer), 22);
}

/// A change of the settings reaches what is open, in every tab.
#[test]
fn switching_previews_off_closes_the_inferred_ones() {
    let mut viewer = split();
    let index = Arc::new(paper());
    for tab in 0..viewer.tabs.len() {
        viewer.tabs[tab].set_links(3, Vec::new());
        viewer.tabs[tab].set_index(&index, Arc::clone(&index));
    }
    for side in [Side::First, Side::Second] {
        on(&mut viewer, side, Message::PageInput("4".into()));
        on(&mut viewer, side, Message::PageEntered);
        let link = id(&viewer, LEMMA);
        on(&mut viewer, side, Message::OpenBox(link));
        answer(&mut viewer);
        assert!(boxed(&viewer).is_some());
    }
    rest_on(&mut viewer, CITED);
    assert!(hovering(&viewer).is_some());
    send(&mut viewer, Message::InferredLinks(false));
    assert!(hovering(&viewer).is_some(), "that is another setting");
    let boxes = |viewer: &Viewer| viewer.tabs.iter().filter(|tab| tab.popup.is_some()).count();
    assert_eq!(boxes(&viewer), 2);
    send(&mut viewer, Message::InferredPreviews(false));
    assert!(hovering(&viewer).is_none());
    assert_eq!(boxes(&viewer), 0);
}

/// A reference inside of the box is shown in it, or followed.
#[test]
fn references_in_the_box_work_too() {
    let mut paper = paper();
    let inner = vec![place(20, 100.0, 312.0, 160.0)];
    let inner = mention(inner, "[12]", Aim::Entry(0), 95);
    paper.mentions.push(inner);
    let mut viewer = with_index(Vec::new());
    viewer.tab_mut().set_links(20, Vec::new());
    let paper = Arc::new(paper);
    viewer.tab_mut().set_index(&paper, Arc::clone(&paper));
    let link = id(&viewer, LEMMA);
    send(&mut viewer, Message::OpenBox(link));
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 20"));
    let links = viewer.tab().links_of(20, Allowed::ALL);
    let inner = links.map(|(id, _)| id).next().unwrap();
    send(&mut viewer, Message::InBox(InBox::Show(inner)));
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 21"));
    send(&mut viewer, Message::Follow(inner));
    assert_eq!(page(&viewer), 21);
}

#[test]
fn a_pin_keeps_the_label_of_the_box() {
    let mut viewer = with_index(Vec::new());
    for (mention, label) in [(LEMMA, "Inferred"), (CITED, "Inferred, low confidence")] {
        let link = id(&viewer, mention);
        send(&mut viewer, Message::OpenBox(link));
        answer(&mut viewer);
        send(&mut viewer, Message::InBox(InBox::Pin));
        let pin = viewer.tab().pins.last().unwrap();
        assert_eq!(pin.label(), Some(label));
        // Also after a restart.
        let saved = crate::preview::pins::Pinned::from_saved(&pin.to_saved());
        assert_eq!(saved.label(), Some(label));
    }
}

/// Nothing opens, closes or moves when the index arrives while the cursor rests.
#[test]
fn the_index_changes_nothing_on_the_screen_by_itself() {
    let mut viewer = viewer(3, None);
    viewer.tab_mut().set_links(3, Vec::new());
    viewer.tab_mut().index = Indexed::Missing;
    send(&mut viewer, Message::Hover(None));
    let before = (page(&viewer), viewer.appeared);
    let document = viewer.tab().id;
    viewer.heard_of_index(document, Some(Arc::new(paper())));
    send(&mut viewer, Message::PreviewDue);
    assert_eq!(page(&viewer), before.0);
    assert!(hovering(&viewer).is_none() && boxed(&viewer).is_none());
    assert_eq!(viewer.appeared, before.1 + 1, "the page has to be told");
}

/// The references are where the words are, however the pages are laid out.
#[test]
fn references_are_found_on_turned_pages_and_pages_side_by_side() {
    for turns in 0..4 {
        for pairs in [false, true] {
            let mut viewer = with_index(Vec::new());
            if pairs {
                send(&mut viewer, Message::Spread(Spread::Pairs));
            }
            for _ in 0..turns {
                send(&mut viewer, Message::TurnRight);
            }
            let tab = viewer.tab();
            let view = tab.view.as_ref().unwrap();
            let places = tab.links_in_view(Allowed::ALL);
            assert!(!places.is_empty(), "{turns} {pairs}");
            for (link, place) in places {
                let bounds: Rect = tab.link(link).unwrap().bounds;
                assert_eq!(view.place_of(3, &bounds), Some(place));
                assert_eq!(place.width < place.height, turns % 2 == 1);
            }
        }
    }
}

/// Such a link of an old paper was sent to another page: the document does not say so.
#[test]
fn a_link_whose_page_was_corrected_is_labelled() {
    let mut paper = paper();
    paper.high_links = true;
    let to = |page: usize, y: f32| {
        Target::Page(Destination {
            page,
            point: Some(frakreader_model::Point { x: 80.0, y }),
            zoom: None,
        })
    };
    let link = |target| Link {
        bounds: place(3, 145.0, 101.0, 160.0).area,
        target,
    };
    for (target, label) in [(to(20, 98.0), None), (to(9, 98.0), Some("Inferred"))] {
        let mut viewer = viewer(3, None);
        viewer.tab_mut().set_links(3, vec![link(target)]);
        let paper = Arc::new(paper.clone());
        viewer.tab_mut().set_index(&paper, Arc::clone(&paper));
        let links = viewer.tab().links_of(3, Allowed::ALL);
        let (id, _) = links.last().unwrap();
        assert_eq!(id.origin, Origin::Document);
        let whole = viewer.tab().whole_link(id).unwrap();
        assert_eq!(whole.target.page, 20);
        assert_eq!(viewer.tab().about(&whole).label(), label);
    }
}

#[test]
fn an_address_is_a_link_to_the_web_and_has_no_preview() {
    let mut viewer = with_index(Vec::new());
    let link = id(&viewer, ADDRESS);
    // What would be handed to the browser. It is not started here.
    let Some(Target::Web(address)) = viewer.tab().link(link).map(|link| &link.target) else {
        panic!("it leads to a page");
    };
    assert_eq!(address.as_str(), "https://arxiv.org/abs/math/9508203");
    send(&mut viewer, Message::Hover(Some(link)));
    assert_eq!(viewer.pane.hovered, Some(link), "its address is shown");
    assert!(viewer.pane.hover.link().is_none());
    send(&mut viewer, Message::OpenBox(link));
    assert!(viewer.tab().popup.is_none());
    assert_eq!(Sure::of(95), Sure::Yes);
}
