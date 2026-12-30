//! Putting something right as a reader does it, with the mouse and with the keyboard, but without a
//! window.

use frakreader_model::Source;

use super::super::corrections::tests::{key, letter, list, listed, now, on_top, with};
use super::super::previews::tests::answer;
use super::super::tests::send;
use super::*;
use crate::corrections::InCorrections;
use crate::inferred::Allowed;
use crate::needs::tests::index;
use crate::selection::tests::page as text;
use crate::usages::Topic;

/// The paper of the list, with lines 12 points apart on every page.
fn viewer() -> Viewer {
    let mut viewer = with(index());
    let line = "Some words of a line that is long enough for this.";
    for page in 0..12 {
        let layer = TextLayer::new(text(&[line; 40]));
        viewer.tab_mut().set_text(page, layer);
    }
    viewer
}

fn row(viewer: &Viewer, number: usize) -> Row {
    viewer.tab().found_needs().unwrap().rows[number]
}

fn act(viewer: &mut Viewer, act: Act) {
    send(viewer, Message::InMenu(InMenu::Choose(act)));
}

/// The middle of a line of a page in the window, by its number from 0.
fn at(viewer: &mut Viewer, page: usize, line: usize) -> (f64, f64) {
    let top = 100.0 + 12.0 * line as f32;
    let area = Rect {
        left: 60.0,
        top,
        right: 100.0,
        bottom: top + 9.0,
    };
    let view = viewer.tab_mut().view.as_mut().unwrap();
    if view
        .place_of(page, &area)
        .is_none_or(|place| place.top < 0.0)
    {
        view.go_to(page);
    }
    send(viewer, Message::PreviewDue);
    let place = viewer
        .tab()
        .view
        .as_ref()
        .unwrap()
        .place_of(page, &area)
        .unwrap();
    (
        place.left + place.width / 2.0,
        place.top + place.height / 2.0,
    )
}

fn click(viewer: &mut Viewer, page: usize, line: usize) {
    let at = at(viewer, page, line);
    send(viewer, Message::Choosing(InChoice::Over(at)));
    send(viewer, Message::Choosing(InChoice::Click(at)));
}

fn typed(viewer: &mut Viewer, words: &str) {
    send(viewer, Message::Choosing(InChoice::Typed(words.into())));
}

fn count(viewer: &mut Viewer) -> usize {
    viewer.active_book().corrections().len()
}

fn spot(viewer: &Viewer) -> frakreader_render::Spot {
    viewer.tab().view.as_ref().unwrap().spot()
}

#[test]
fn an_end_is_moved_with_three_clicks_and_the_view_comes_back() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    viewer.tab_mut().view.as_mut().unwrap().set_fit(Fit::Width);
    let before = (spot(&viewer), listed(&viewer));
    send(&mut viewer, Message::InMenu(InMenu::Open(Of::Proof(0))));
    let menu = viewer.menu.clone().unwrap();
    assert_eq!(menu.items, acts_of_proof(0));
    act(&mut viewer, menu.items[0]);
    assert!(viewer.menu.is_none() && viewer.chooses() == Some(Choose::Line));
    // The whole page is shown meanwhile, and the present end is marked.
    let scale = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().scale();
    assert!(scale(&viewer) < before.0.scale);
    assert!(viewer.marked_lines()[1].is_some());
    // Lines 10 and 12 have the first two references.
    let over = at(&mut viewer, 0, 12);
    send(&mut viewer, Message::Choosing(InChoice::Over(over)));
    assert!(viewer.marked_lines()[0].is_some());
    click(&mut viewer, 0, 12);
    assert!(viewer.choosing_now.is_none());
    assert_eq!(
        listed(&viewer),
        before.1[..2],
        "the paper is below the end now"
    );
    assert_eq!(spot(&viewer), before.0);
    let index = now(&viewer);
    assert_eq!(index.by_hand.proofs, [0]);
    assert_eq!(index.proofs[0].end.area.top, 244.0);
    // The same line again is nothing new.
    act(&mut viewer, Act::ProofEnds(0));
    click(&mut viewer, 0, 12);
    assert_eq!(count(&mut viewer), 1);
}

#[test]
fn a_wrong_line_is_refused_with_a_reason_and_esc_leaves_everything() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    let before = spot(&viewer);
    act(&mut viewer, Act::ProofEnds(0));
    let refused = |viewer: &Viewer| viewer.choosing_now.as_ref().unwrap().refused.clone();
    click(&mut viewer, 0, 2);
    assert!(refused(&viewer).unwrap().contains("above the beginning"));
    click(&mut viewer, 1, 12);
    assert!(refused(&viewer).unwrap().contains("proof of Lemma 2"));
    // The pages still move.
    let named = |key| keyboard::Key::Named(key);
    let y = viewer.tab().view.as_ref().unwrap().y();
    let _ = viewer.choice_key(&named(Named::End), false);
    assert!(viewer.tab().view.as_ref().unwrap().y() > y);
    // Letters do nothing here.
    letter(&mut viewer, "h");
    letter(&mut viewer, "t");
    send(&mut viewer, Message::Escape);
    assert!(viewer.choosing_now.is_none());
    assert_eq!((spot(&viewer), count(&mut viewer)), (before, 0));
    // The keyboard is in the list, which was opened after the box. So it is left before that.
    assert!(viewer.tab().popup.is_some() && viewer.is_in_needs());
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().popup.is_some() && !viewer.is_in_needs());
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().popup.is_none());
}

#[test]
fn a_proof_is_given_to_something_else_by_typing_or_with_a_click() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    act(&mut viewer, Act::Proves(0));
    assert_eq!(viewer.chooses(), Some(Choose::Thing));
    typed(&mut viewer, "lem");
    let found = |viewer: &Viewer| viewer.choosing_now.as_ref().unwrap().found.len();
    assert_eq!(found(&viewer), 3, "not the one that is wrong");
    typed(&mut viewer, "lem 4");
    assert_eq!(found(&viewer), 1);
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    assert_eq!(now(&viewer).proofs[0].of, [4]);
    assert_eq!(listed(&viewer), [""; 0]);
    send(&mut viewer, Message::Undo(false));
    assert_eq!(listed(&viewer).len(), 3);
    // A click beside everything says so, one on the statement takes it.
    act(&mut viewer, Act::Proves(0));
    click(&mut viewer, 1, 30);
    let choosing = viewer.choosing_now.as_ref().unwrap();
    assert!(choosing.refused.is_some());
    click(&mut viewer, 1, 0);
    assert_eq!(now(&viewer).proofs[0].of, [1]);
}

#[test]
fn a_proof_that_is_none_goes_and_can_be_shown_again() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    act(&mut viewer, Act::NoProof(0));
    assert!(listed(&viewer).is_empty());
    act(&mut viewer, Act::ProofIs);
    // The one without an owner is offered, and Enter takes it.
    let start = index().proofs[0].start;
    let suggested = |viewer: &Viewer| viewer.choosing_now.as_ref().unwrap().suggested;
    assert_eq!(suggested(&viewer), Some(start));
    key(&mut viewer, Named::Enter);
    let asked = viewer.choosing_now.as_ref().unwrap().asked.clone();
    assert_eq!(asked, Asked::ProofLast { of: 0, at: start });
    // Where it may end comes from the other thread, and an answer about another line is late.
    let id = viewer.tab().id;
    let mut end = index().proofs[0].end;
    let late = InChoice::Suggested(id, end, Some(end));
    send(&mut viewer, Message::Choosing(late));
    assert_eq!(suggested(&viewer), None);
    (end.area.top, end.area.bottom) = (244.0, 253.0);
    let answer = InChoice::Suggested(id, start, Some(end));
    send(&mut viewer, Message::Choosing(answer));
    key(&mut viewer, Named::Enter);
    assert_eq!(listed(&viewer).len(), 2);
    let index = now(&viewer);
    assert_eq!(
        (index.proofs[0].end, index.proofs[0].confidence),
        (end, 100)
    );
    // One correction has taken the place of the other.
    assert_eq!(count(&mut viewer), 1);
}

#[test]
fn a_statement_ends_elsewhere() {
    let mut viewer = viewer();
    list(&mut viewer, 1);
    act(&mut viewer, Act::StatementEnds);
    click(&mut viewer, 1, 5);
    let index = now(&viewer);
    assert_eq!(index.by_hand.ends, [1]);
    assert_eq!(index.things[1].end.area.top, 160.0);
}

#[test]
fn rows_are_left_out_and_added_with_the_keyboard_alone() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    // The menu of the row that the keyboard is at has everything.
    letter(&mut viewer, "c");
    let menu = viewer.menu.clone().unwrap();
    assert_eq!(
        (menu.items[0], menu.cursor),
        (Act::NotNeeded(row(&viewer, 0)), Some(0))
    );
    assert!(menu.items.contains(&Act::StatementEnds) && menu.items.contains(&Act::Add));
    key(&mut viewer, Named::Enter);
    assert_eq!(listed(&viewer), ["Lemma 3", "[12, Theorem 5]"]);
    // "Add…" is the last row.
    for _ in 0..5 {
        key(&mut viewer, Named::ArrowDown);
    }
    key(&mut viewer, Named::Enter);
    typed(&mut viewer, "[12, Lemma 9");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    let all = listed(&viewer);
    assert_eq!(all, ["Lemma 3", "[12, Theorem 5]", "[12, Lemma 9]"]);
    assert!(viewer.is_in_needs(), "the keyboard is still there");
    // What was added is taken away again, and leaves no trace.
    letter(&mut viewer, "c");
    send(&mut viewer, Message::Escape);
    assert!(viewer.menu.is_none() && viewer.is_in_needs());
    let own = Act::NotNeeded(row(&viewer, 2));
    act(&mut viewer, own);
    assert_eq!((listed(&viewer).len(), count(&mut viewer)), (2, 1));
    // And so is what was left out.
    act(&mut viewer, Act::Add);
    typed(&mut viewer, "lem 2");
    send(&mut viewer, Message::Choosing(InChoice::Pick(0)));
    assert_eq!((listed(&viewer).len(), count(&mut viewer)), (3, 0));
    assert_eq!(*now(&viewer), index());
}

#[test]
fn a_reference_in_the_box_leads_elsewhere_or_is_none() {
    let mut viewer = viewer();
    let link = on_top(&viewer, 0, Allowed::ALL).unwrap();
    viewer.show_in_box(link);
    send(&mut viewer, Message::PreviewDue);
    answer(&mut viewer);
    assert!(viewer.popup_card(viewer.active).unwrap().is_reference);
    letter(&mut viewer, "c");
    let menu = viewer.menu.clone().unwrap();
    assert_eq!(menu.items, [Act::LeadsElsewhere, Act::NoReference]);
    key(&mut viewer, Named::Enter);
    typed(&mut viewer, "lem 4");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    let mention = &now(&viewer).mentions[0];
    assert_eq!(
        (&mention.aim, mention.source),
        (&Some(Aim::Thing(4)), Source::ByHand)
    );
    let link = on_top(&viewer, 0, Allowed::ALL).unwrap();
    assert_eq!(link.topic, Some(Topic::Thing(4)));
    // Once more, from what is right by hand now.
    act(&mut viewer, Act::NoReference);
    assert_eq!(count(&mut viewer), 1);
    assert!(on_top(&viewer, 0, Allowed::ALL).is_none());
    assert!(viewer.tab().popup.is_none());
    // The box of a result itself has nothing of that.
    let own = viewer.tab().own_link(Topic::Thing(0)).unwrap();
    viewer.show_in_box(own);
    send(&mut viewer, Message::PreviewDue);
    answer(&mut viewer);
    assert!(!viewer.popup_card(viewer.active).unwrap().is_reference);
    letter(&mut viewer, "c");
    assert!(viewer.menu.is_none());
}

/// Such as one of each bound.
#[test]
fn a_result_gets_a_second_proof() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    let proofs = |viewer: &Viewer| {
        let found = viewer.tab().found_needs().unwrap();
        needs::proofs_of(now(viewer), found).len()
    };
    let last = [Act::StatementEnds, Act::AnotherProof];
    assert_eq!((proofs(&viewer), viewer.acts(Of::Result)), (1, last.into()));
    act(&mut viewer, Act::AnotherProof);
    click(&mut viewer, 0, 35);
    click(&mut viewer, 0, 37);
    assert!(viewer.choosing_now.is_none());
    assert_eq!(proofs(&viewer), 2);
}

/// Without going to the page: the row that a wrong reference has brought says where it leads.
#[test]
fn a_reference_is_put_right_from_the_list() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    let acts = |viewer: &Viewer, row| viewer.acts(Of::Row(row));
    assert_eq!(
        acts(&viewer, 0),
        [
            Act::NotNeeded(row(&viewer, 0)),
            Act::RowLeadsElsewhere(row(&viewer, 0))
        ]
    );
    let own = Act::RowLeadsElsewhere(row(&viewer, 0));
    act(&mut viewer, own);
    typed(&mut viewer, "lem 4");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    assert_eq!(listed(&viewer)[0], "Lemma 4");
    // A sentence has the same, and can be none.
    send(&mut viewer, Message::InNeeds(needs::InNeeds::Toggle(0)));
    assert_eq!(
        acts(&viewer, 1),
        [
            Act::RowLeadsElsewhere(row(&viewer, 1)),
            Act::RowNoReference(row(&viewer, 1))
        ]
    );
    let own = Act::RowNoReference(row(&viewer, 1));
    act(&mut viewer, own);
    assert_eq!(listed(&viewer), ["Lemma 3", "[12, Theorem 5]"]);
    // With two references, each has its own row.
    let mut index = index();
    index.mentions[1].aim = Some(Aim::Thing(1));
    let id = viewer.tab().id;
    viewer.correct(id, Some(&Arc::new(index)));
    act(&mut viewer, Act::Add);
    send(&mut viewer, Message::Escape);
    send(&mut viewer, Message::Undo(false));
    assert_eq!(listed(&viewer)[..2], ["Lemma 4", "Lemma 2"]);
}

#[test]
fn selected_words_become_a_reference() {
    let mut viewer = viewer();
    // From one line into the next one, in the proof of the first lemma.
    let from = at(&mut viewer, 0, 20);
    let to = at(&mut viewer, 0, 21);
    let select = Message::SelectFrom {
        at: from,
        clicks: 1,
        extend: false,
    };
    send(&mut viewer, select);
    send(&mut viewer, Message::SelectTo(to));
    send(&mut viewer, Message::SelectEnd);
    letter(&mut viewer, "r");
    assert!(viewer.tab().selection.is_none());
    typed(&mut viewer, "eq 4");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    let index = now(&viewer);
    let own = index
        .mentions
        .iter()
        .find(|own| own.source == Source::ByHand)
        .unwrap();
    assert_eq!((own.places.len(), &own.aim), (2, &Some(Aim::Thing(2))));
    assert!(own.sentence.contains(&own.text) && own.sentence.len() > own.text.len());
    assert!(!own.sentence.contains('\n'));
    list(&mut viewer, 0);
    assert_eq!(listed(&viewer).len(), 4);
    assert_eq!(listed(&viewer)[3], "Equation (4.1)");
}

#[test]
fn another_tab_ends_the_choice() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    act(&mut viewer, Act::Add);
    send(&mut viewer, Message::OpenFile("/papers/b.pdf".into()));
    assert!(viewer.choosing_now.is_none());
}

#[test]
fn all_are_taken_back_only_after_a_question_and_in_one_step() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    let own = Act::NotNeeded(row(&viewer, 0));
    act(&mut viewer, own);
    let own = Act::NotNeeded(row(&viewer, 0));
    act(&mut viewer, own);
    act(&mut viewer, Act::NoProof(1));
    send(&mut viewer, Message::ShowCorrections);
    assert_eq!(viewer.panel.kind, Kind::Corrections);
    let does = |viewer: &mut Viewer, action| send(viewer, Message::InCorrections(action));
    does(&mut viewer, InCorrections::All);
    assert_eq!(count(&mut viewer), 3);
    does(&mut viewer, InCorrections::Keep);
    does(&mut viewer, InCorrections::All);
    assert_eq!(count(&mut viewer), 3, "asked again");
    does(&mut viewer, InCorrections::All);
    assert_eq!((count(&mut viewer), now(&viewer) == &index()), (0, true));
    send(&mut viewer, Message::Undo(false));
    assert_eq!(count(&mut viewer), 3);
    assert_eq!(
        viewer.said.as_deref(),
        Some("Corrected again: 3 corrections")
    );
    send(&mut viewer, Message::Undo(true));
    assert_eq!(viewer.said.as_deref(), Some("Taken back: 3 corrections"));
    send(&mut viewer, Message::Undo(false));
    let one = viewer.active_book().corrections()[2].made;
    does(&mut viewer, InCorrections::Go(one));
    assert_eq!(viewer.tab().view.as_ref().unwrap().current_page(), 1);
    does(&mut viewer, InCorrections::TakeBack(one));
    assert_eq!(count(&mut viewer), 2);
    // It is one of the lists of the panel, with a name of its own.
    send(&mut viewer, Message::ShowInPanel(Kind::Needs));
    assert_eq!(viewer.panel.kind.next(), Kind::Corrections);
    send(&mut viewer, Message::ShowInPanel(Kind::Corrections));
    assert_eq!(
        (viewer.panel.kind, count(&mut viewer)),
        (Kind::Corrections, 2)
    );
    let settings = viewer.state().settings;
    assert_eq!(settings.get("panel_corrections"), Some(&1.0));
    assert_eq!(settings.get("panel_needs"), Some(&0.0));
}

/// The rules have changed, and what the correction leads to has another number.
#[test]
fn one_that_was_not_found_is_made_anew_and_replaced() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    act(&mut viewer, Act::Add);
    typed(&mut viewer, "lem 4");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    assert_eq!(count(&mut viewer), 1);
    let mut other = index();
    other.things[4].label = "5".into();
    let id = viewer.tab().id;
    viewer.correct(id, Some(&Arc::new(other)));
    let failed = &viewer.indexes[&id].corrected.failed;
    let [(made, _)] = failed.as_slice() else {
        panic!("{failed:?}");
    };
    let made = *made;
    send(
        &mut viewer,
        Message::InCorrections(InCorrections::Again(made)),
    );
    typed(&mut viewer, "lem 5");
    send(&mut viewer, Message::Choosing(InChoice::Enter));
    assert_eq!(count(&mut viewer), 1);
    assert!(viewer.indexes[&id].corrected.failed.is_empty());
    assert_eq!(now(&viewer).by_hand.needs.len(), 1);
}

#[test]
fn a_line_is_chosen_with_the_arrows() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    let proof = now(&viewer).proofs[0].clone();
    act(&mut viewer, Act::ProofEnds(0));
    send(&mut viewer, Message::PreviewDue);
    let marked = |viewer: &Viewer| viewer.choosing_now.as_ref().unwrap().marked;
    assert_eq!(marked(&viewer), None);
    key(&mut viewer, Named::ArrowDown);
    let first = marked(&viewer).expect("the line after the present one");
    assert_eq!(first.page, proof.end.page);
    assert!(first.area.top > proof.end.area.top);
    key(&mut viewer, Named::ArrowDown);
    let second = marked(&viewer).unwrap();
    assert!((second.area.top - first.area.top - 12.0).abs() < 1.0);
    key(&mut viewer, Named::ArrowUp);
    assert_eq!(marked(&viewer), Some(first));
    // The cursor of the mouse rests somewhere, which changes nothing until it moves.
    key(&mut viewer, Named::Enter);
    assert!(viewer.choosing_now.is_none());
    let end = now(&viewer).proofs[0].end;
    assert_eq!((end.page, end.area.top), (first.page, first.area.top));
}

/// At the end of a page it goes on with the next one, also if that has to be shown first.
#[test]
fn the_marked_line_goes_over_a_page_break() {
    let mut viewer = viewer();
    list(&mut viewer, 0);
    act(&mut viewer, Act::ProofEnds(0));
    send(&mut viewer, Message::PreviewDue);
    let page = now(&viewer).proofs[0].end.page;
    let marked = |viewer: &Viewer| viewer.choosing_now.as_ref().unwrap().marked;
    for _ in 0..90 {
        key(&mut viewer, Named::ArrowDown);
        send(&mut viewer, Message::PreviewDue);
        if marked(&viewer).is_some_and(|line| line.page > page) {
            break;
        }
        // As if a frame had moved the page to where it glides.
        if let Some(target) = viewer.pane.glide.take() {
            let _ = target;
            viewer.tab_mut().view.as_mut().unwrap().scroll_by(0.0, 80.0);
        }
    }
    let next = marked(&viewer).unwrap();
    assert_eq!((next.page, next.area.top.round()), (page + 1, 100.0));
    key(&mut viewer, Named::ArrowUp);
    assert_eq!(marked(&viewer).unwrap().page, page);
}
