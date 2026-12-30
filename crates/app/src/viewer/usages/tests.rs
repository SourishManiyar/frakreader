//! Usages and cited papers, used as a reader uses them, without a window. No test starts a
//! browser: `desktop::opened` notes what would have been opened.

use std::sync::Arc;

use frakreader_model::{Aim, Link, Source};
use iced::keyboard::{self, key::Named};

use super::super::previews::tests::{answer, boxed};
use super::super::tests::{on, press, press_key, send, split, to_other_side, viewer};
use super::super::*;
use crate::desktop::opened;
use crate::inferred::Allowed;
use crate::inferred::tests::{index, mention, place};
use crate::page::Origin;
use crate::panel::Kind;
use crate::preview::cards::Footer;
use crate::preview::rules::DELAY;
use crate::tab::Indexed;
use crate::usages::{InUsages, Row, State as List, Topic};

/// Lemma 2.1 on page 20 is used on pages 3, 5 and 7, and perhaps on page 9. The entry
/// \[12\] on page 21 is cited on page 3.
fn paper() -> Index {
    let at = |page: usize, top: f32| vec![place(page, 100.0, top, 160.0)];
    let mut found = index();
    let entry = &mut found.entries[0];
    entry.authors = "A. Adler and B. Bird".into();
    entry.title = "Red kites".into();
    let mut linked = mention(at(7, 300.0), "Lemma 2.1", Aim::Thing(0), 100);
    linked.source = Source::Link;
    found.mentions = vec![
        mention(at(3, 100.0), "Lemma 2.1", Aim::Thing(0), 95),
        mention(at(3, 120.0), "[12]", Aim::Entry(0), 95),
        mention(at(5, 200.0), "2.1", Aim::Thing(0), 75),
        linked,
        mention(at(9, 100.0), "2.1", Aim::Thing(0), 40),
    ];
    found
}

fn with(index: Index) -> Viewer {
    let mut viewer = viewer(3, None);
    viewer.tab_mut().set_links(3, Vec::new());
    viewer.tab_mut().index = Indexed::Missing;
    give(&mut viewer, index);
    viewer
}

fn give(viewer: &mut Viewer, index: Index) {
    let id = viewer.tab().id;
    viewer.heard_of_index(id, Some(Arc::new(index)));
}

fn key(viewer: &mut Viewer, letter: &str) {
    let key = keyboard::Key::Character(letter.into());
    press_key(viewer, key, keyboard::Modifiers::default());
}

/// The reference at this height of page 3.
fn reference(viewer: &Viewer, top: f32) -> LinkId {
    let mut links = viewer.tab().links_of(3, Allowed::ALL);
    let found = links.find(|(_, link)| (link.bounds.top - top).abs() < 0.1);
    found.expect("it is on the page").0
}

fn open_box(viewer: &mut Viewer, top: f32) {
    let link = reference(viewer, top);
    send(viewer, Message::OpenBox(link));
    answer(viewer);
}

/// The pages of the mentions that are listed, and how many more are doubtful.
fn listed(viewer: &Viewer) -> Option<(Vec<usize>, usize)> {
    let List::Found(index, asked, _) = viewer.tab().state_of_usages() else {
        return None;
    };
    let mut more = 0;
    let rows = (0..asked.count()).filter_map(|at| match asked.row(at)? {
        Row::Mention { number, .. } => Some(index.mentions[number].places[0].page),
        Row::More(count) => {
            more = count;
            None
        }
    });
    let pages = rows.collect();
    Some((pages, more))
}

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

fn footer(viewer: &Viewer) -> Option<Footer> {
    viewer.popup_card(viewer.active)?.footer
}

#[test]
fn the_box_says_how_often_it_is_used_and_u_lists_where() {
    let mut viewer = with(paper());
    open_box(&mut viewer, 100.0);
    assert_eq!(footer(&viewer).unwrap().used, "Used 3 times");
    assert!(!viewer.panel.shown);
    key(&mut viewer, "u");
    assert!(viewer.panel.shown && viewer.panel.kind == Kind::Usages);
    // The link of the document and the inferred references alike.
    assert_eq!(listed(&viewer), Some((vec![3, 5, 7], 1)));
    assert_eq!(viewer.count_usages(), 3);
    send(&mut viewer, Message::InUsages(InUsages::Doubtful));
    assert_eq!(listed(&viewer), Some((vec![3, 5, 7, 9], 1)));
    send(&mut viewer, Message::InUsages(InUsages::Doubtful));
    assert_eq!(listed(&viewer), Some((vec![3, 5, 7], 1)));
    // The button in the box does the same as the key.
    open_box(&mut viewer, 120.0);
    assert_eq!(footer(&viewer).unwrap().used, "Cited once");
    send(&mut viewer, Message::InBox(InBox::Usages));
    assert_eq!(listed(&viewer), Some((vec![3], 0)));
}

#[test]
fn a_row_jumps_to_the_reference_and_back_returns() {
    let mut viewer = with(paper());
    open_box(&mut viewer, 100.0);
    key(&mut viewer, "u");
    send(&mut viewer, Message::InUsages(InUsages::Go(3)));
    assert_eq!(page(&viewer), 7);
    assert!(listed(&viewer).is_some(), "the list stays");
    press(&mut viewer, Named::ArrowLeft, keyboard::Modifiers::ALT);
    assert_eq!(page(&viewer), 3);
    // It was clicked just before another index came.
    send(&mut viewer, Message::InUsages(InUsages::Go(99)));
    assert_eq!(page(&viewer), 3);
}

/// A right click on the lemma itself, whatever the settings for inferred references say.
#[test]
fn a_right_click_on_a_heading_opens_the_box_with_it() {
    for allowed in [true, false] {
        let mut viewer = with(paper());
        send(&mut viewer, Message::InferredLinks(allowed));
        send(&mut viewer, Message::InferredPreviews(allowed));
        send(&mut viewer, Message::GoToPage(20));
        viewer.tab_mut().set_links(20, Vec::new());
        let own = viewer.tab().own_in_view();
        let (heading, _) = own.first().expect("the lemma is on this page");
        assert_eq!((heading.origin, heading.page), (Origin::Own, 20));
        // It is no link, so nothing else may happen with it.
        let links = viewer.tab().links_in_view(Allowed::ALL);
        assert!(links.iter().all(|(id, _)| id.origin != Origin::Own));
        let heading = *heading;
        send(&mut viewer, Message::OpenBox(heading));
        answer(&mut viewer);
        assert_eq!(boxed(&viewer).as_deref(), Some("Theorem 20"));
        let card = viewer.popup_card(viewer.active).unwrap();
        assert_eq!(card.label, None, "nothing about it is inferred");
        assert_eq!(footer(&viewer).unwrap().used, "Used 3 times");
        key(&mut viewer, "u");
        assert_eq!(listed(&viewer), Some((vec![3, 5, 7], 1)));
        // The same again closes it.
        send(&mut viewer, Message::OpenBox(heading));
        assert_eq!(boxed(&viewer), None);
    }
}

#[test]
fn a_link_of_the_document_knows_what_it_leads_to() {
    let lemma = index().things[0].start;
    let link = Link {
        bounds: place(3, 300.0, 400.0, 360.0).area,
        target: Target::Page(Destination {
            page: lemma.page,
            point: Some(lemma.point()),
            zoom: None,
        }),
    };
    let mut viewer = with(paper());
    viewer.tab_mut().set_links(3, vec![link]);
    open_box(&mut viewer, 400.0);
    assert_eq!(footer(&viewer).unwrap().used, "Used 3 times");
}

/// The box was opened before the paper was read.
#[test]
fn the_list_comes_when_the_index_does_and_the_box_does_not_move() {
    let lemma = index().things[0].start;
    let link = Link {
        bounds: place(3, 300.0, 400.0, 360.0).area,
        target: Target::Page(Destination {
            page: lemma.page,
            point: Some(lemma.point()),
            zoom: None,
        }),
    };
    let mut viewer = viewer(3, None);
    viewer.tab_mut().path = Some("a.pdf".into());
    viewer.tab_mut().set_links(3, vec![link]);
    viewer.tab_mut().index = Indexed::Missing;
    open_box(&mut viewer, 400.0);
    key(&mut viewer, "u");
    assert!(matches!(viewer.tab().state_of_usages(), List::NotReady));
    let before = viewer.popup_card(viewer.active).unwrap();
    give(&mut viewer, paper());
    assert_eq!(listed(&viewer), Some((vec![3, 5, 7], 1)));
    let after = viewer.popup_card(viewer.active).unwrap();
    assert_eq!((before.bounds, before.footer), (after.bounds, after.footer));
}

#[test]
fn the_list_says_plainly_why_it_is_empty() {
    let mut viewer = with(paper());
    key(&mut viewer, "u");
    assert!(viewer.panel.shown);
    assert!(matches!(viewer.tab().state_of_usages(), List::Nothing));

    // Nobody uses it.
    let mut unused = paper();
    unused.mentions.retain(|m| m.aim != Some(Aim::Thing(0)));
    let mut viewer = with(unused);
    send(&mut viewer, Message::GoToPage(20));
    viewer.tab_mut().set_links(20, Vec::new());
    let heading = viewer.tab().own_in_view()[0].0;
    send(&mut viewer, Message::OpenBox(heading));
    answer(&mut viewer);
    assert_eq!(footer(&viewer).unwrap().used, "Not used");
    key(&mut viewer, "u");
    assert_eq!(listed(&viewer), Some((vec![], 0)));

    // A scan has links perhaps, but no text.
    let mut viewer = with(Index::default());
    key(&mut viewer, "u");
    assert!(matches!(viewer.tab().state_of_usages(), List::NoText));
}

#[test]
fn a_place_without_a_number_is_said_to_be_unknown() {
    let link = Link {
        bounds: place(3, 300.0, 400.0, 360.0).area,
        target: Target::Page(Destination {
            page: 11,
            point: None,
            zoom: None,
        }),
    };
    let mut viewer = with(paper());
    viewer.tab_mut().set_links(3, vec![link]);
    open_box(&mut viewer, 400.0);
    assert_eq!(footer(&viewer), None);
    key(&mut viewer, "u");
    assert!(matches!(viewer.tab().state_of_usages(), List::Unknown));
}

/// What is saved between sessions says nothing of what was asked for.
#[test]
fn nothing_of_a_list_is_written_to_the_disk() {
    let mut viewer = with(paper());
    let before = viewer.state();
    open_box(&mut viewer, 100.0);
    key(&mut viewer, "u");
    let mut after = viewer.state();
    for name in ["pinned", "panel_usages"] {
        assert_eq!(after.settings.insert(name.into(), 0.0), Some(1.0));
    }
    assert_eq!(after, before);
}

#[test]
fn each_side_of_a_split_view_has_its_own_list() {
    let mut viewer = split();
    let index = Arc::new(paper());
    for tab in &mut viewer.tabs {
        tab.set_links(3, Vec::new());
        tab.set_index(&index, Arc::clone(&index));
    }
    on(&mut viewer, Side::Second, Message::GoToPage(3));
    let link = reference(&viewer, 100.0);
    on(&mut viewer, Side::Second, Message::OpenBox(link));
    answer(&mut viewer);
    key(&mut viewer, "u");
    assert_eq!(listed(&viewer), Some((vec![3, 5, 7], 1)));
    to_other_side(&mut viewer);
    assert_eq!(listed(&viewer), None);
}

fn cited(arxiv: Option<&str>, doi: Option<&str>) -> Viewer {
    let mut paper = paper();
    paper.entries[0].arxiv = arxiv.map(Into::into);
    paper.entries[0].doi = doi.map(Into::into);
    with(paper)
}

fn labels(viewer: &Viewer) -> Vec<&'static str> {
    let ways = footer(viewer).unwrap().ways;
    ways.iter().map(|(leads, _)| leads.label()).collect()
}

#[test]
fn a_cited_paper_is_opened_from_the_box_after_a_click_and_not_before() {
    let mut viewer = cited(Some("math/0309285"), Some("10.1000/1"));
    open_box(&mut viewer, 120.0);
    assert_eq!(labels(&viewer), ["Open on arXiv", "Open the DOI"]);
    assert!(opened::take().is_empty(), "nothing by itself");
    send(&mut viewer, Message::InBox(InBox::Open(1)));
    assert_eq!(opened::take(), ["https://doi.org/10.1000/1"]);
    send(&mut viewer, Message::InBox(InBox::Open(0)));
    assert_eq!(opened::take(), ["https://arxiv.org/abs/math/0309285"]);
    // There is no third way.
    send(&mut viewer, Message::InBox(InBox::Open(2)));
    assert!(opened::take().is_empty());
}

#[test]
fn without_an_address_it_is_searched_for_where_the_user_wants() {
    let mut viewer = cited(None, None);
    open_box(&mut viewer, 120.0);
    assert_eq!(labels(&viewer), ["Search on Google Scholar"]);
    send(&mut viewer, Message::SearchSite(Site::ZbMath, true));
    send(&mut viewer, Message::SearchSite(Site::Arxiv, true));
    assert_eq!(
        labels(&viewer),
        [
            "Search on arXiv",
            "Search on Google Scholar",
            "Search on zbMATH Open"
        ]
    );
    send(&mut viewer, Message::InBox(InBox::Open(2)));
    assert_eq!(
        opened::take(),
        ["https://zbmath.org/?q=Red+kites+Adler+Bird"]
    );
    key(&mut viewer, "o");
    assert_eq!(
        opened::take(),
        ["https://arxiv.org/search/?query=Red+kites&searchtype=all"]
    );
    for site in Site::ALL {
        send(&mut viewer, Message::SearchSite(site, false));
    }
    assert!(labels(&viewer).is_empty());
    key(&mut viewer, "o");
    assert!(opened::take().is_empty(), "nowhere to look");
}

#[test]
fn a_preview_shows_the_address_and_o_opens_it() {
    let mut viewer = cited(Some("math/0309285"), None);
    let link = reference(&viewer, 120.0);
    key(&mut viewer, "o");
    assert!(opened::take().is_empty(), "nothing is shown yet");
    send(&mut viewer, Message::Hover(Some(link)));
    answer(&mut viewer);
    std::thread::sleep(DELAY + Duration::from_millis(5));
    send(&mut viewer, Message::PreviewDue);
    let card = viewer.hover_card(viewer.active, &viewer.pane).unwrap();
    let ways = card.footer.unwrap().ways;
    assert_eq!(ways[0].1.as_str(), "https://arxiv.org/abs/math/0309285");
    key(&mut viewer, "o");
    assert_eq!(opened::take(), ["https://arxiv.org/abs/math/0309285"]);
    // A lemma cannot be opened.
    let lemma = reference(&viewer, 100.0);
    send(&mut viewer, Message::Hover(None));
    send(&mut viewer, Message::OpenBox(lemma));
    answer(&mut viewer);
    key(&mut viewer, "o");
    assert!(opened::take().is_empty());
}

#[test]
fn a_topic_is_a_thing_or_an_entry() {
    for topic in [Topic::Thing(3), Topic::Entry(4)] {
        assert_eq!(Topic::of(&topic.aim()), Some(topic));
    }
}

/// The buttons stay as they were when the settings change, and the count is the same.
#[test]
fn the_settings_do_not_change_what_is_counted() {
    let mut viewer = with(paper());
    open_box(&mut viewer, 100.0);
    key(&mut viewer, "u");
    let before = listed(&viewer);
    send(&mut viewer, Message::InferredLinks(false));
    send(&mut viewer, Message::InferredPreviews(false));
    assert_eq!(boxed(&viewer), None, "an inferred preview goes at once");
    assert_eq!(listed(&viewer), before);
}

/// The file was built anew by LaTeX: what was listed may be somewhere else now.
#[test]
fn another_index_gives_another_list() {
    let mut viewer = with(paper());
    open_box(&mut viewer, 100.0);
    key(&mut viewer, "u");
    let mut changed = paper();
    changed.mentions.pop();
    changed.mentions.truncate(3);
    let index = Arc::new(changed);
    viewer.tab_mut().set_index(&index, Arc::clone(&index));
    assert_eq!(listed(&viewer), Some((vec![3, 5], 0)));
}

#[test]
fn the_list_is_used_without_the_mouse() {
    let mut viewer = with(paper());
    viewer.window_width = 1300.0;
    let link = viewer.tab().own_link(Topic::Thing(0)).unwrap();
    viewer.show_in_box(link);
    send(&mut viewer, Message::PreviewDue);
    answer(&mut viewer);
    key(&mut viewer, "u");
    send(
        &mut viewer,
        Message::InBox(crate::preview::cards::InBox::Close),
    );
    let named = |viewer: &mut Viewer, key| press(viewer, key, keyboard::Modifiers::default());
    named(&mut viewer, Named::F6);
    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    let before = page(&viewer);
    named(&mut viewer, Named::ArrowDown);
    assert_eq!(page(&viewer), before);
    named(&mut viewer, Named::Enter);
    assert_eq!(page(&viewer), 5);
    // The doubtful ones are shown and hidden at the last row.
    named(&mut viewer, Named::End);
    let count = |viewer: &Viewer| viewer.tab().usages.as_ref().unwrap().count();
    let rows = count(&viewer);
    named(&mut viewer, Named::Enter);
    assert_eq!(count(&viewer), rows + 1);
    named(&mut viewer, Named::Enter);
    assert_eq!(count(&viewer), rows);
}
