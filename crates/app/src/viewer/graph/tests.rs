//! The graph used as a reader uses it, without a window.

use frakreader_analysis::depends::On;
use frakreader_model::Index;
use iced::{Rectangle, Size};

use super::super::corrections::tests::{key, letter, listed, with};
use super::super::previews::tests::answer;
use super::super::tests::{on, press, send, split, to_other_side};
use super::*;
use crate::menu::{Act, InMenu};
use crate::needs::tests::index;
use crate::needs::{InNeeds, name};
use crate::preview::cards::InBox;
use crate::split::Side;
use crate::usages::Topic;

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

fn open_box(viewer: &mut Viewer, thing: usize) {
    let link = viewer.tab().own_link(Topic::Thing(thing)).unwrap();
    viewer.show_in_box(link);
    send(viewer, Message::PreviewDue);
    answer(viewer);
}

/// What the window does in each frame.
fn lay_out(viewer: &mut Viewer) {
    let bounds = Rectangle::new(Point::new(900.0, 200.0), Size::new(400.0, 600.0));
    send(viewer, Message::InGraph(InGraph::Space(bounds)));
}

/// The graph of Lemma 1 in the panel, with the keyboard in it.
fn shown() -> Viewer {
    let mut viewer = with(index());
    viewer.window_width = 1300.0;
    open_box(&mut viewer, 0);
    letter(&mut viewer, "t");
    assert!(
        viewer.tab().drawn().is_none(),
        "nothing is made that is not asked for"
    );
    send(&mut viewer, Message::NeedsAsGraph(true));
    lay_out(&mut viewer);
    // The keyboard goes back to the pages, and the box closes.
    send(&mut viewer, Message::Escape);
    send(&mut viewer, Message::Escape);
    viewer
}

fn names(viewer: &Viewer) -> Vec<String> {
    let index = viewer.tab().ready_index().unwrap();
    let drawn = viewer.tab().drawn().expect("the graph is shown");
    drawn.graph.boxes.iter().map(|on| name(index, on)).collect()
}

fn box_of(viewer: &Viewer, thing: usize) -> usize {
    viewer
        .tab()
        .drawn()
        .unwrap()
        .number(&On::Result(thing))
        .unwrap()
}

fn arrow_of(viewer: &Viewer, from: usize, to: usize) -> usize {
    let ends = Some((box_of(viewer, from), box_of(viewer, to)));
    let drawn = viewer.tab().drawn().unwrap();
    (0..drawn.graph.arrows.len())
        .find(|arrow| drawn.ends(*arrow) == ends)
        .unwrap()
}

fn act(viewer: &mut Viewer, action: InGraph) {
    send(viewer, Message::InGraph(action));
}

fn top(viewer: &Viewer) -> usize {
    viewer.tab().found_needs().unwrap().top
}

const ALL: [&str; 4] = ["Lemma 1", "Lemma 2", "Lemma 3", "Lemma 4"];

#[test]
fn list_and_graph_show_the_same() {
    let mut viewer = shown();
    assert_eq!(names(&viewer), ALL);
    // A new top in one is there in the other, and so is the way back.
    send(&mut viewer, Message::NeedsAsGraph(false));
    assert!(viewer.tab().drawn().is_none(), "it is dropped");
    send(&mut viewer, Message::InNeeds(InNeeds::Top(0)));
    send(&mut viewer, Message::NeedsAsGraph(true));
    assert_eq!(names(&viewer)[0], "Lemma 2");
    send(&mut viewer, Message::InNeeds(InNeeds::Back));
    assert_eq!(names(&viewer), ALL);
    let three = box_of(&viewer, 3);
    act(&mut viewer, InGraph::Point(Some(Hit::Box(three))));
    letter(&mut viewer, "t");
    assert_eq!((top(&viewer), names(&viewer)[0].as_str()), (3, "Lemma 3"));
    send(&mut viewer, Message::NeedsAsGraph(false));
    assert_eq!(top(&viewer), 3);
    send(&mut viewer, Message::InNeeds(InNeeds::Back));
    assert_eq!(top(&viewer), 0);
}

#[test]
fn it_is_there_only_while_it_is_seen() {
    let mut viewer = shown();
    let is_there = |viewer: &Viewer| viewer.tab().drawn().is_some();
    for (away, back) in [
        (Message::TogglePanel, Message::TogglePanel),
        (
            Message::ShowInPanel(Kind::Usages),
            Message::ShowInPanel(Kind::Needs),
        ),
    ] {
        send(&mut viewer, away);
        assert!(!is_there(&viewer));
        send(&mut viewer, back);
        assert!(is_there(&viewer));
    }
}

#[test]
fn a_click_goes_there_and_a_right_click_opens_the_box() {
    let mut viewer = shown();
    let three = box_of(&viewer, 3);
    act(&mut viewer, InGraph::Click(Hit::Box(three)));
    assert_eq!(page(&viewer), 2);
    assert_eq!(viewer.tab().drawn().unwrap().chosen, Some(three));
    press(&mut viewer, Named::ArrowLeft, keyboard::Modifiers::ALT);
    assert_eq!(page(&viewer), 0);
    act(&mut viewer, InGraph::Show(Hit::Box(three)));
    let topic = viewer.tab().popup.as_ref().unwrap().link.topic;
    assert_eq!((topic, page(&viewer)), (Some(Topic::Thing(3)), 0));
}

#[test]
fn papers_and_formulas_come_when_asked_for_and_can_be_gone_to() {
    let mut viewer = shown();
    act(&mut viewer, InGraph::Papers);
    act(&mut viewer, InGraph::Formulas);
    assert_eq!(names(&viewer)[4..], ["[12, Theorem 5]", "Equation (4.1)"]);
    act(&mut viewer, InGraph::Click(Hit::Box(4)));
    assert_eq!(page(&viewer), 9);
    // They have nothing that they depend on.
    act(&mut viewer, InGraph::Point(Some(Hit::Box(4))));
    letter(&mut viewer, "t");
    assert_eq!(top(&viewer), 0);
    act(&mut viewer, InGraph::Papers);
    assert_eq!(names(&viewer).len(), 5);
}

#[test]
fn resting_on_a_box_shows_the_preview_beside_the_panel() {
    let mut viewer = shown();
    let three = box_of(&viewer, 3);
    act(&mut viewer, InGraph::Point(Some(Hit::Box(three))));
    let link = *viewer.pane.hover.link().unwrap();
    assert_eq!(link.topic, Some(Topic::Thing(3)));
    // The page says that the cursor is on none of its links.
    send(&mut viewer, Message::Hover(None));
    assert!(viewer.pane.hover.link().is_some());
    let place = viewer.pane.beside.unwrap();
    assert!(
        place.x >= 900.0 && place.y >= 200.0,
        "in the window: {place:?}"
    );
    std::thread::sleep(crate::preview::rules::DELAY);
    send(&mut viewer, Message::PreviewDue);
    answer(&mut viewer);
    let card = viewer.hover_card(viewer.active, &viewer.pane).unwrap();
    let room = viewer.room();
    assert!(card.bounds.x + card.bounds.width <= room.x + room.width);
    let used = card.footer.unwrap().used;
    assert!(
        used.contains("proof on p. 3") && used.contains("not drawn: 1 formula"),
        "{used}"
    );
    act(&mut viewer, InGraph::Point(None));
    assert!(viewer.pane.hover.link().is_none() && viewer.pane.beside.is_none());
    // Not if the user does not want previews, but the neighbours stand out.
    viewer.prefs.hover_previews = false;
    act(&mut viewer, InGraph::Point(Some(Hit::Box(three))));
    assert!(viewer.pane.hover.link().is_none());
    assert!(viewer.tab().drawn().unwrap().standing_out(false).is_some());
}

#[test]
fn an_arrow_shows_its_sentences_and_is_put_right() {
    let mut viewer = shown();
    let arrow = arrow_of(&viewer, 0, 1);
    act(&mut viewer, InGraph::Click(Hit::Arrow(arrow)));
    let drawn = viewer.tab().drawn().unwrap();
    assert_eq!(drawn.open, Some(arrow));
    let row = drawn.row(arrow).unwrap();
    let acts = [Act::NotNeeded(row), Act::RowLeadsElsewhere(row)];
    assert_eq!(viewer.acts(Of::Arrow(arrow)), acts);
    act(&mut viewer, InGraph::Sentence(0));
    assert_eq!(page(&viewer), 0);
    // The right button opens the menu at once.
    act(&mut viewer, InGraph::Show(Hit::Arrow(arrow)));
    let menu = viewer.menu.as_ref().unwrap();
    assert_eq!((menu.items.as_slice(), menu.about), (&acts[..], None));
    assert!(menu.at.x > 900.0 && menu.at.y > 200.0);
    send(&mut viewer, Message::InMenu(InMenu::Choose(acts[0])));
    assert_eq!(names(&viewer), ["Lemma 1", "Lemma 3", "Lemma 4"]);
    let drawn = viewer.tab().drawn().unwrap();
    assert_eq!(drawn.open, None, "that arrow is gone");
    assert_eq!(listed(&viewer).len(), 2, "the list knows it too");
    press(&mut viewer, Named::Escape, keyboard::Modifiers::default());
    send(&mut viewer, Message::Undo(false));
    assert_eq!(names(&viewer), ALL);
}

#[test]
fn an_arrow_closes_with_a_click_beside_it_or_esc() {
    let mut viewer = shown();
    let open = |viewer: &Viewer| viewer.tab().drawn().unwrap().open;
    for close in [
        Message::InGraph(InGraph::CloseArrow),
        Message::InGraph(InGraph::Click(Hit::Arrow(1))),
        Message::Escape,
    ] {
        act(&mut viewer, InGraph::Click(Hit::Arrow(1)));
        assert_eq!(open(&viewer), Some(1));
        send(&mut viewer, close);
        assert_eq!(open(&viewer), None);
    }
}

/// "Add…" in the menu of a box is about the result of that box, not about the one at the top.
#[test]
fn the_menu_of_a_box_is_about_its_result() {
    let mut viewer = shown();
    let three = box_of(&viewer, 3);
    act(&mut viewer, InGraph::Point(Some(Hit::Box(three))));
    letter(&mut viewer, "c");
    let menu = viewer.menu.clone().unwrap();
    assert_eq!(menu.about, Some(3));
    // Two need it, so it is not clear which need would be meant.
    assert_eq!(menu.items[0], Act::Add);
    assert_eq!(menu.items[1], Act::ProofEnds(2));
    send(&mut viewer, Message::InMenu(InMenu::Choose(Act::Add)));
    let asked = viewer.choosing_now.as_ref().map(|own| own.asked.clone());
    assert_eq!(asked, Some(crate::choosing::Asked::Need(3)));
    send(&mut viewer, Message::Escape);
    // With one arrow to it, that comes first.
    let two = box_of(&viewer, 1);
    act(&mut viewer, InGraph::Point(Some(Hit::Box(two))));
    letter(&mut viewer, "c");
    let first = viewer.menu.as_ref().unwrap().items[0];
    let row = viewer.tab().drawn().unwrap().row(arrow_of(&viewer, 0, 1));
    assert_eq!(first, Act::NotNeeded(row.unwrap()));
}

#[test]
fn the_graph_can_be_used_without_the_mouse() {
    let mut viewer = shown();
    letter(&mut viewer, "t");
    let chosen = |viewer: &Viewer| {
        let drawn = viewer.tab().drawn().unwrap();
        match drawn.on(drawn.chosen?)? {
            On::Result(result) => Some(*result),
            _ => None,
        }
    };
    assert_eq!((viewer.is_in_needs(), chosen(&viewer)), (true, Some(0)));
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(chosen(&viewer), Some(1));
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(chosen(&viewer), Some(3));
    key(&mut viewer, Named::Enter);
    assert_eq!((page(&viewer), viewer.is_in_needs()), (2, true));
    letter(&mut viewer, "t");
    assert_eq!((top(&viewer), chosen(&viewer)), (3, Some(3)));
    key(&mut viewer, Named::Backspace);
    assert_eq!((top(&viewer), chosen(&viewer)), (0, Some(0)));
    // The keyboard stays at the same thing when the view changes.
    key(&mut viewer, Named::ArrowDown);
    send(&mut viewer, Message::NeedsAsGraph(false));
    assert_eq!(viewer.tab().needs.as_ref().unwrap().cursor, Some(0));
    key(&mut viewer, Named::ArrowDown);
    send(&mut viewer, Message::NeedsAsGraph(true));
    assert_eq!(chosen(&viewer), Some(3));
    let control = keyboard::Modifiers::CTRL;
    lay_out(&mut viewer);
    super::super::tests::press_key(&mut viewer, keyboard::Key::Character("+".into()), control);
    let zoom = |viewer: &Viewer| viewer.tab().drawn().unwrap().sight.zoom;
    assert!(zoom(&viewer) > 1.1);
    letter(&mut viewer, "f");
    assert!(zoom(&viewer) <= 1.0);
    send(&mut viewer, Message::Escape);
    assert!(!viewer.is_in_needs());
    key(&mut viewer, Named::End);
    assert!(page(&viewer) > 2, "the keys are for the pages again");
}

#[test]
fn the_large_graph_covers_the_pages_and_gives_them_back() {
    let mut viewer = shown();
    send(&mut viewer, Message::GoToPage(5));
    let before = viewer.tab().view.as_ref().unwrap().spot();
    let spot = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().spot();
    letter(&mut viewer, "g");
    assert!(viewer.is_large(viewer.active) && viewer.is_in_needs());
    assert!(!viewer.has_graph_in_panel(), "the panel has the list");
    // The keys do not reach the pages below.
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(spot(&viewer), before);
    letter(&mut viewer, "g");
    assert!(!viewer.is_large(viewer.active));
    assert_eq!(spot(&viewer), before);
    letter(&mut viewer, "g");
    send(&mut viewer, Message::Escape);
    assert!(!viewer.is_large(viewer.active));
    letter(&mut viewer, "g");
    let four = box_of(&viewer, 4);
    act(&mut viewer, InGraph::Show(Hit::Box(four)));
    assert!(viewer.is_large(viewer.active) && viewer.tab().popup.is_some());
    answer(&mut viewer);
    let own = viewer.box_in_large_graph(viewer.active, Some(Topic::Thing(4)));
    let card = viewer.popup_card(viewer.active).unwrap().bounds;
    assert!(!card.intersects(&own.unwrap()), "beside the box");
    act(&mut viewer, InGraph::Click(Hit::Box(four)));
    assert!(!viewer.is_large(viewer.active));
    assert_eq!(page(&viewer), 3);
}

#[test]
fn the_large_graph_needs_no_panel_and_takes_the_result_in_the_box() {
    let mut viewer = with(index());
    letter(&mut viewer, "g");
    assert!(viewer.panel.shown, "it says what to do");
    viewer.panel.shown = false;
    open_box(&mut viewer, 3);
    letter(&mut viewer, "g");
    assert!(viewer.is_large(viewer.active) && !viewer.panel.shown);
    assert_eq!(top(&viewer), 3);
    assert!(viewer.tab().popup.is_none(), "it would cover the graph");
    open_box(&mut viewer, 4);
    send(&mut viewer, Message::InBox(InBox::Needs));
    assert!(viewer.is_large(viewer.active));
    assert_eq!(top(&viewer), 4);
}

/// What is to be chosen is on the pages.
#[test]
fn the_pages_are_seen_while_something_is_chosen_there() {
    let mut viewer = shown();
    letter(&mut viewer, "g");
    send(&mut viewer, Message::InMenu(InMenu::Choose(Act::Add)));
    assert!(viewer.choosing_now.is_some());
    assert!(!viewer.is_large(viewer.active));
    send(&mut viewer, Message::Escape);
    assert!(viewer.is_large(viewer.active));
}

#[test]
fn each_side_of_a_split_view_has_its_own_graph() {
    let mut viewer = split();
    let paper: Index = index();
    for tab in [1, 2] {
        let id = viewer.tabs[tab].id;
        viewer.heard_of_index(id, Some(std::sync::Arc::new(paper.clone())));
    }
    to_other_side(&mut viewer);
    open_box(&mut viewer, 0);
    letter(&mut viewer, "g");
    assert!(viewer.is_large(1) && !viewer.is_large(2));
    to_other_side(&mut viewer);
    assert_eq!(viewer.active, 2);
    assert!(viewer.is_large(1) && viewer.tabs[1].drawn().is_some());
    // Looking at it does not take the keyboard away.
    let hit = Some(Hit::Box(1));
    on(
        &mut viewer,
        Side::First,
        Message::InGraph(InGraph::Point(hit)),
    );
    assert_eq!(viewer.active, 2);
    assert_eq!(viewer.tabs[1].drawn().unwrap().hovered, hit);
    on(&mut viewer, Side::First, Message::InGraph(InGraph::Large));
    assert_eq!((viewer.active, viewer.is_large(1)), (1, false));
}

#[test]
fn a_correction_in_the_large_graph_keeps_the_same_part_in_view() {
    let mut viewer = shown();
    letter(&mut viewer, "g");
    lay_out(&mut viewer);
    act(&mut viewer, InGraph::Zoom(1.3, Point::new(50.0, 80.0)));
    let arrow = arrow_of(&viewer, 0, 3);
    act(&mut viewer, InGraph::Click(Hit::Arrow(arrow)));
    let place = |viewer: &Viewer| {
        let drawn = viewer.tab().drawn().unwrap();
        drawn.bounds(box_of(viewer, 0)).unwrap()
    };
    let before = place(&viewer);
    let row = viewer.tab().drawn().unwrap().row(arrow_of(&viewer, 0, 3));
    let not_needed = Act::NotNeeded(row.unwrap());
    send(&mut viewer, Message::InMenu(InMenu::Choose(not_needed)));
    assert_eq!(names(&viewer), ALL);
    let after = place(&viewer);
    assert!((before.x - after.x).abs() < 0.01 && (before.y - after.y).abs() < 0.01);
    assert_eq!(before.width, after.width);
}

#[test]
fn the_command_line_can_ask_for_a_graph() {
    let asked = |name: &str| {
        let mut viewer = with(Index::default());
        viewer.graph_of = Some(name.into());
        let id = viewer.tab().id;
        viewer.tab_mut().index = crate::tab::Indexed::Missing;
        viewer.heard_of_index(id, Some(std::sync::Arc::new(index())));
        send(&mut viewer, Message::PreviewDue);
        viewer
    };
    let viewer = asked("lemma 3");
    assert!(viewer.is_large(viewer.active) && viewer.graph_of.is_none());
    assert_eq!(top(&viewer), 3);
    let viewer = asked("Lemma 9");
    assert!(!viewer.is_large(viewer.active));
    assert!(viewer.notice.unwrap().contains("Lemma 9"));
}

/// Whoever goes somewhere wants to see it.
#[test]
fn going_anywhere_gives_the_pages_back() {
    type Go = fn(&mut Viewer);
    let ways: [(&str, Go); 7] = [
        ("the box", |viewer| {
            open_box(viewer, 4);
            send(viewer, Message::InBox(InBox::Go));
        }),
        ("a row", |viewer| {
            send(viewer, Message::InNeeds(InNeeds::Go(1)));
        }),
        ("a page", |viewer| send(viewer, Message::GoToPage(4))),
        ("typed", |viewer| {
            send(viewer, Message::PageInput("5".into()));
            send(viewer, Message::PageEntered);
        }),
        ("back", |viewer| send(viewer, Message::Back)),
        ("forward", |viewer| send(viewer, Message::Forward)),
        ("search", |viewer| send(viewer, Message::OpenSearch)),
    ];
    for (name, go) in ways {
        let mut viewer = shown();
        send(&mut viewer, Message::GoToPage(3));
        send(&mut viewer, Message::GoToPage(6));
        send(&mut viewer, Message::Back);
        letter(&mut viewer, "g");
        assert!(viewer.is_large(viewer.active));
        go(&mut viewer);
        assert!(!viewer.is_large(viewer.active), "{name}");
    }
}

#[test]
fn a_menu_opens_at_its_box_or_arrow() {
    let viewer = shown();
    let drawn = viewer.tab().drawn().unwrap();
    let bounds = drawn.bounds(1).unwrap();
    let at = viewer.menu_in_graph(Of::Box(1)).unwrap();
    let corner = Point::new(
        900.0 + bounds.x + bounds.width,
        200.0 + bounds.y + bounds.height,
    );
    assert_eq!((at.x, at.y), (corner.x, corner.y + 4.0));
    let line = &drawn.layers.lines[0];
    let middle = drawn.sight.to_view(line[line.len() / 2]);
    let at = viewer.menu_in_graph(Of::Arrow(0)).unwrap();
    assert_eq!((at.x, at.y), (908.0 + middle.x, 208.0 + middle.y));
}

#[test]
fn control_and_a_sign_zoom_about_the_middle() {
    let mut viewer = shown();
    let press = |viewer: &mut Viewer, sign: &str| {
        let key = keyboard::Key::Character(sign.into());
        super::super::tests::press_key(viewer, key, keyboard::Modifiers::CTRL);
    };
    let sight = |viewer: &Viewer| viewer.tab().drawn().unwrap().sight;
    send(&mut viewer, Message::Escape);
    let before = sight(&viewer);
    press(&mut viewer, "+");
    assert_eq!(sight(&viewer), before, "the keyboard is in the pages");
    letter(&mut viewer, "t");
    let middle = Point::new(200.0, 300.0);
    let fixed = before.to_graph(middle);
    for (sign, zoom) in [("+", 1.15), ("-", 1.0), ("-", 1.0 / 1.15), ("0", 1.0)] {
        press(&mut viewer, sign);
        let now = sight(&viewer);
        assert!((now.zoom / before.zoom - zoom).abs() < 1e-3 || sign == "0");
        let there = now.to_graph(middle);
        assert!((there.x - fixed.x).hypot(there.y - fixed.y) < 0.1, "{sign}");
    }
    assert!((sight(&viewer).zoom - 1.0).abs() < 1e-4);
}

#[test]
fn a_preview_knows_the_neighbours_of_its_box() {
    let mut viewer = shown();
    let two = box_of(&viewer, 1);
    act(&mut viewer, InGraph::Point(Some(Hit::Box(two))));
    let drawn = viewer.tab().drawn().unwrap();
    let others = [0, 3, 4].map(|thing| {
        let bounds = drawn.bounds(box_of(&viewer, thing)).unwrap();
        bounds + Vector::new(900.0, 200.0)
    });
    assert_eq!(viewer.neighbours(viewer.active), others);
    // Not large, so the box of the preview does not go by the graph.
    let topic = Some(Topic::Thing(1));
    assert_eq!(viewer.box_in_large_graph(viewer.active, topic), None);
    letter(&mut viewer, "g");
    lay_out(&mut viewer);
    let own = viewer.tab().drawn().unwrap().bounds(two).unwrap();
    let own = own + Vector::new(900.0, 200.0);
    assert_eq!(viewer.box_in_large_graph(viewer.active, topic), Some(own));
}

#[test]
fn left_and_right_stay_in_the_layer() {
    let mut viewer = shown();
    act(&mut viewer, InGraph::Papers);
    letter(&mut viewer, "t");
    let chosen = |viewer: &Viewer| viewer.tab().drawn().unwrap().chosen.unwrap();
    let paper = names(&viewer).len() - 1;
    let level = |viewer: &Viewer, at: usize| viewer.tab().drawn().unwrap().layers.places[at];
    key(&mut viewer, Named::ArrowDown);
    let here = chosen(&viewer);
    let two = box_of(&viewer, 1);
    let (from, to) = if here == two {
        (two, paper)
    } else {
        (paper, two)
    };
    assert_eq!(level(&viewer, from).layer, level(&viewer, to).layer);
    let is_right = level(&viewer, to).x > level(&viewer, from).x;
    let (there, back) = if is_right {
        (Named::ArrowRight, Named::ArrowLeft)
    } else {
        (Named::ArrowLeft, Named::ArrowRight)
    };
    key(&mut viewer, there);
    assert_eq!(chosen(&viewer), to);
    key(&mut viewer, back);
    assert_eq!(chosen(&viewer), from);
}
