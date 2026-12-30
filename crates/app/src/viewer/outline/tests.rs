use std::sync::Arc;

use frakreader_model::{Correction, FileStamp, Password, Rect};
use frakreader_store::FileHash;
use iced::keyboard::Modifiers;
use iced::{Event, Size, mouse};

use super::super::corrections::tests::{key, letter, now, with};
use super::super::tests::{press, press_key, send, viewer};
use super::super::*;
use super::*;
use crate::needs::tests::index;
use crate::reach::Part;
use crate::reach::tests::Screen;
use crate::saver::Saved;
use crate::selection::tests::page as text_page;

const WINDOW: Size = Size::new(1300.0, 700.0);

/// "a b> c>>" is a, below it b, below that c. Each begins a page of its own.
fn entries(titles: &str) -> Vec<OutlineItem> {
    let all = titles.split_whitespace().enumerate().map(|(page, own)| {
        let title = own.trim_end_matches('>');
        OutlineItem {
            title: title.into(),
            level: (own.len() - title.len()) as u16,
            target: Some(Target::Page(Destination {
                page: page % 30,
                point: None,
                zoom: None,
            })),
        }
    });
    all.collect()
}

fn written(items: &[OutlineItem]) -> String {
    let one = |item: &OutlineItem| item.title.clone() + &">".repeat(item.level.into());
    items.iter().map(one).collect::<Vec<_>>().join(" ")
}

/// The outline of the paper.
fn shown(viewer: &Viewer) -> String {
    written(viewer.tab().outline.as_ref().unwrap().items())
}

/// The one that is being changed.
fn draft(viewer: &Viewer) -> String {
    written(viewer.tab().draft.as_ref().expect("it is changed").items())
}

fn choose(viewer: &mut Viewer, act: Act) {
    send(viewer, Message::InMenu(InMenu::Choose(act)));
}

fn act(viewer: &mut Viewer, action: InOutline) {
    send(viewer, Message::InOutline(action));
}

/// The same paper with its outline open for changes.
fn editor(titles: &str) -> Viewer {
    let mut viewer = paper(titles);
    choose(&mut viewer, Act::EditOutline(None));
    viewer
}

/// What is being typed, and of which entry.
fn typing(viewer: &Viewer) -> Option<(usize, &str)> {
    viewer.typed_field().map(|(item, _, typed)| (item, typed))
}

/// A paper whose PDF has this outline, with the sidebar shown.
fn paper(titles: &str) -> Viewer {
    let mut viewer = viewer(0, None);
    (viewer.window_width, viewer.window_height) = (WINDOW.width, WINDOW.height);
    send(&mut viewer, Message::ToggleSidebar);
    let bounds = PixelSize {
        width: 900,
        height: 600,
    };
    send(&mut viewer, Message::Bounds(bounds));
    let id = viewer.tab().id;
    viewer.heard_of_outline(id, &entries(titles));
    viewer
}

fn is_edited(viewer: &Viewer) -> bool {
    viewer.tab().outline.as_ref().unwrap().is_edited()
}

fn undo(viewer: &mut Viewer) {
    send(viewer, Message::Undo(false));
}

fn redo(viewer: &mut Viewer) {
    send(viewer, Message::Undo(true));
}

fn typed(viewer: &mut Viewer, title: &str) {
    send(viewer, Message::InOutline(InOutline::Typed(title.into())));
}

const SHIFT: Modifiers = Modifiers::SHIFT;

/// The outline is only read before the user asks to change it.
#[test]
fn nothing_can_be_changed_by_accident() {
    let mut viewer = paper("a b> c>> d e");
    key(&mut viewer, Named::F6);
    for own in [Named::ArrowUp, Named::ArrowDown] {
        press(&mut viewer, own, SHIFT);
    }
    for own in [Named::ArrowRight, Named::ArrowLeft, Named::Delete] {
        press(&mut viewer, own, SHIFT);
        key(&mut viewer, own);
    }
    let mut screen = Screen::new(WINDOW);
    let at = entry_at(&viewer, 1);
    for _ in 0..3 {
        click(&mut viewer, &mut screen, at, mouse::Button::Left);
    }
    assert_eq!(drag(&mut viewer, 0, 4.0, 0.0), None);
    // An act for the editor that comes too late does nothing either.
    choose(&mut viewer, Act::DeleteAll(0));
    act(&mut viewer, InOutline::LeadHere);
    assert_eq!(shown(&viewer), "a b> c>> d e");
    assert!(viewer.tab().draft.is_none() && !is_edited(&viewer));
    assert!(viewer.books.values().all(|book| book.outline().is_none()));
    // The menu, from the button, by a right click and with the key.
    let wanted = |at| {
        [
            Act::EditOutline(at),
            Act::CreateOutline,
            Act::ExpandAll,
            Act::CollapseAll,
        ]
    };
    // The arrows have folded something.
    choose(&mut viewer, Act::ExpandAll);
    let at = entry_at(&viewer, 3);
    let before = viewer.tab().view.as_ref().unwrap().current_page();
    click(&mut viewer, &mut screen, at, mouse::Button::Right);
    let menu = viewer.menu.clone().unwrap();
    assert_eq!(menu.items, wanted(Some(3)));
    assert!(menu.at.y > at.y && menu.at.y < at.y + 40.0, "below its row");
    assert_eq!(viewer.tab().view.as_ref().unwrap().current_page(), before);
    // Nothing was found, and nothing is folded.
    assert_eq!(menu.greyed, [Act::CreateOutline, Act::ExpandAll]);
    send(&mut viewer, Message::Escape);
    key(&mut viewer, Named::F6);
    while viewer.keyboard_at() != Part::Sidebar {
        key(&mut viewer, Named::F6);
    }
    let at = viewer.entry_with_keys();
    letter(&mut viewer, "c");
    let menu = viewer.menu.as_ref().unwrap();
    assert_eq!((&menu.items[..], menu.cursor), (&wanted(at)[..], Some(0)));
    // Down passes over what is greyed out, and Enter takes the one there.
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(viewer.menu.as_ref().unwrap().cursor, Some(3));
    key(&mut viewer, Named::Enter);
    let rows = |viewer: &Viewer| viewer.tab().outline.as_ref().unwrap().rows().to_vec();
    assert_eq!(rows(&viewer), [0, 3, 4]);
    choose(&mut viewer, Act::ExpandAll);
    assert_eq!(rows(&viewer), [0, 1, 2, 3, 4]);
}

/// Every change with the keyboard alone, and back again step by step.
#[test]
fn all_of_it_is_done_with_keys() {
    let mut viewer = paper("a b> c>> d e");
    key(&mut viewer, Named::F2);
    assert_eq!(viewer.entry_with_keys(), Some(0));
    let mut steps = vec![draft(&viewer)];
    let mut done = |viewer: &mut Viewer, wanted: &str, at: usize| {
        assert_eq!(draft(viewer), wanted);
        assert_eq!(viewer.entry_with_keys(), Some(at), "{wanted}");
        assert_eq!(shown(viewer), "a b> c>> d e", "nothing is applied yet");
        steps.push(wanted.into());
    };
    press(&mut viewer, Named::ArrowDown, SHIFT);
    done(&mut viewer, "d a b> c>> e", 1);
    key(&mut viewer, Named::Tab);
    done(&mut viewer, "d a> b>> c>>> e", 1);
    press(&mut viewer, Named::Tab, SHIFT);
    done(&mut viewer, "d a b> c>> e", 1);
    press(&mut viewer, Named::ArrowUp, SHIFT);
    done(&mut viewer, "a b> c>> d e", 0);
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::Enter);
    assert_eq!(typing(&viewer), Some((1, "b")));
    typed(&mut viewer, "new");
    act(&mut viewer, InOutline::Enter);
    done(&mut viewer, "a new> c>> d e", 1);
    press(&mut viewer, Named::Delete, SHIFT);
    done(&mut viewer, "a c> d e", 1);
    key(&mut viewer, Named::ArrowUp);
    key(&mut viewer, Named::Delete);
    done(&mut viewer, "d e", 0);
    letter(&mut viewer, "b");
    assert_eq!(typing(&viewer), Some((0, "Page 1")));
    // Esc leaves the field first and changes nothing.
    typed(&mut viewer, "something else");
    send(&mut viewer, Message::Escape);
    assert_eq!(
        (draft(&viewer), typing(&viewer)),
        ("Page 1 d e".into(), None)
    );
    assert_eq!(viewer.keyboard_at(), Part::Sidebar);
    // The menu has a key as well.
    letter(&mut viewer, "c");
    let menu = viewer.menu.as_ref().unwrap();
    assert_eq!((menu.items[0], menu.cursor), (Act::Rename(0), Some(0)));
    assert!(menu.items.contains(&Act::BackToPdf));
    send(&mut viewer, Message::Escape);
    let ctrl = |viewer: &mut Viewer, again| {
        let key = keyboard::Key::Character("z".into());
        let shift = if again { SHIFT } else { Modifiers::empty() };
        press_key(viewer, key, Modifiers::CTRL | shift);
        // Which is what the question about the fields leads to.
        send(viewer, Message::Undo(again));
    };
    ctrl(&mut viewer, false);
    for wanted in steps.iter().rev() {
        assert_eq!(draft(&viewer), *wanted);
        assert!(viewer.entry_with_keys().is_some());
        ctrl(&mut viewer, false);
    }
    assert!(!viewer.tab().draft.as_ref().unwrap().is_changed());
    for wanted in &steps[1..] {
        ctrl(&mut viewer, true);
        assert_eq!(draft(&viewer), *wanted);
    }
    // All of it is one step for the paper.
    let enter = keyboard::Key::Named(Named::Enter);
    press_key(&mut viewer, enter, Modifiers::CTRL);
    assert!(viewer.tab().draft.is_none());
    assert_eq!((shown(&viewer), is_edited(&viewer)), ("d e".into(), true));
    assert_eq!(viewer.keyboard_at(), Part::Pages, "where it was before");
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("a b> c>> d e".into(), false)
    );
    redo(&mut viewer);
    assert_eq!((shown(&viewer), is_edited(&viewer)), ("d e".into(), true));
}

/// Where an entry leads can be typed, or taken from what is seen.
#[test]
fn an_entry_can_be_led_elsewhere() {
    let mut viewer = editor("a b c");
    let place = |viewer: &Viewer| {
        let draft = viewer.tab().draft.as_ref().unwrap();
        match &draft.items()[draft.at().unwrap()].target {
            Some(Target::Page(to)) => (to.page, to.point.map(|point| point.y)),
            other => panic!("{other:?}"),
        }
    };
    let pages = viewer.tab().view.as_ref().unwrap().pages();
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::Enter);
    // From field to field.
    key(&mut viewer, Named::F2);
    assert_eq!(viewer.typed_field(), Some((1, Field::Page, "2")));
    typed(&mut viewer, "3");
    key(&mut viewer, Named::F2);
    assert_eq!(viewer.typed_field(), Some((1, Field::Height, "0")));
    assert_eq!(place(&viewer), (2, Some(0.0)));
    typed(&mut viewer, "120,5");
    act(&mut viewer, InOutline::Enter);
    assert_eq!(place(&viewer), (2, Some(120.5)));
    // What cannot be is said, and changes nothing.
    for (field, wrong) in [
        (Field::Page, "0".to_owned()),
        (Field::Page, (pages + 1).to_string()),
        (Field::Page, "x".into()),
        (Field::Height, "high".into()),
        (Field::Height, "nan".into()),
    ] {
        viewer.said = None;
        act(&mut viewer, InOutline::Type(1, field));
        typed(&mut viewer, &wrong);
        act(&mut viewer, InOutline::Enter);
        assert_eq!(place(&viewer), (2, Some(120.5)), "{wrong}");
        assert!(viewer.said.is_some(), "{wrong}");
    }
    // The same number again is no change, and nor is nothing.
    for (field, same) in [(Field::Page, "3"), (Field::Page, ""), (Field::Height, " ")] {
        let before = viewer.tab().draft.clone().unwrap();
        act(&mut viewer, InOutline::Type(1, field));
        typed(&mut viewer, same);
        act(&mut viewer, InOutline::Enter);
        let after = viewer.tab().draft.as_ref().unwrap();
        assert_eq!(before.items(), after.items());
    }
    // To what is seen, and there again: the pages hardly move.
    viewer.go_to(5);
    letter(&mut viewer, "v");
    assert_eq!(place(&viewer).0, 5);
    let before = viewer.tab().view.as_ref().unwrap().spot();
    viewer.go_to(0);
    key(&mut viewer, Named::Space);
    let after = viewer.tab().view.as_ref().unwrap().spot();
    assert_eq!(before.page, after.page);
    assert!((before.y - after.y).abs() < 5.0, "{before:?} {after:?}");
    // One without a place gets one with a page.
    let id = viewer.tab().id;
    act(&mut viewer, InOutline::Cancel);
    let mut items = entries("x");
    items[0].target = None;
    viewer.heard_of_outline(id, &items);
    choose(&mut viewer, Act::EditOutline(None));
    act(&mut viewer, InOutline::Type(0, Field::Page));
    typed(&mut viewer, "2");
    act(&mut viewer, InOutline::Enter);
    assert_eq!(place(&viewer), (1, Some(0.0)));
}

/// The pages get wider when the editor closes, and what is seen shifts a little. The entry that leads to
/// it is the one that is read all the same.
#[test]
fn an_entry_that_leads_to_what_is_seen_is_the_one_that_is_read() {
    let mut viewer = editor("a b c");
    let bounds = |width| Message::Bounds(PixelSize { width, height: 600 });
    send(&mut viewer, bounds(860));
    for down in [40.0, 200.0, 333.0] {
        if viewer.tab().draft.is_none() {
            choose(&mut viewer, Act::EditOutline(Some(1)));
        }
        send(&mut viewer, bounds(860));
        viewer.go_to(4);
        viewer.scroll(0.0, down, false);
        viewer.tab_mut().draft.as_mut().unwrap().choose(1);
        act(&mut viewer, InOutline::LeadHere);
        act(&mut viewer, InOutline::Apply);
        for width in [860, 900, 940] {
            send(&mut viewer, bounds(width));
            let row = viewer.tab().current_row(viewer.space_above());
            assert_eq!(row, Some(1), "{down} {width}");
        }
    }
}

/// Changes go only when the user says so twice, or with the button.
#[test]
fn changes_are_not_lost_by_accident() {
    let mut viewer = editor("a b c");
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().draft.is_none(), "there was nothing to lose");
    choose(&mut viewer, Act::EditOutline(Some(1)));
    key(&mut viewer, Named::Delete);
    send(&mut viewer, Message::Escape);
    assert_eq!(draft(&viewer), "a c");
    assert!(
        viewer
            .said
            .as_ref()
            .is_some_and(|said| said.contains("Esc"))
    );
    // Whoever goes on is warned again.
    key(&mut viewer, Named::Delete);
    send(&mut viewer, Message::Escape);
    assert_eq!(draft(&viewer), "a");
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().draft.is_none());
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("a b c".into(), false)
    );
    // Closing the tab asks as well.
    choose(&mut viewer, Act::EditOutline(Some(1)));
    key(&mut viewer, Named::Delete);
    let id = viewer.tab().id;
    send(&mut viewer, Message::CloseTab(0));
    assert_eq!(viewer.tab().id, id);
    assert!(viewer.notice.is_some());
    send(&mut viewer, Message::CloseTab(0));
    assert_ne!(viewer.tab().id, id);
}

/// Another tab in between, or the small pages: the draft waits.
#[test]
fn a_draft_waits_for_the_user() {
    let mut viewer = editor("a b c");
    key(&mut viewer, Named::Delete);
    send(&mut viewer, Message::OpenFile("/papers/other.pdf".into()));
    assert!(!viewer.sees_draft());
    send(&mut viewer, Message::SelectTab(0));
    assert_eq!(draft(&viewer), "b c");
    send(&mut viewer, Message::ShowInSidebar(sidebar::Kind::Pages));
    assert!(!viewer.sees_draft());
    send(&mut viewer, Message::ShowInSidebar(sidebar::Kind::Outline));
    assert!(viewer.sees_draft());
    // On the pages Ctrl+Z is about the paper.
    viewer.leave_part();
    undo(&mut viewer);
    assert_eq!(draft(&viewer), "b c");
    key(&mut viewer, Named::F2);
    undo(&mut viewer);
    assert_eq!(draft(&viewer), "a b c");
}

/// Whoever saves means what is seen.
#[test]
fn saving_applies_the_changes_first() {
    let mut viewer = editor("a b c");
    key(&mut viewer, Named::Delete);
    send(&mut viewer, Message::Save);
    assert!(viewer.tab().draft.is_none());
    assert_eq!(shown(&viewer), "b c");
}

/// What is typed into the field stays there, and Tab changes the level meanwhile.
#[test]
fn letters_of_a_title_do_not_reach_the_paper() {
    let mut viewer = editor("a b c");
    act(&mut viewer, InOutline::Type(1, Field::Title));
    typed(&mut viewer, "half");
    let look = viewer.prefs.look.reading;
    for own in ["d", "w", "h", "b", "3", "v"] {
        letter(&mut viewer, own);
    }
    for own in [Named::Space, Named::PageDown, Named::End, Named::Delete] {
        key(&mut viewer, own);
    }
    let ctrl_z = keyboard::Key::Character("z".into());
    press_key(&mut viewer, ctrl_z, Modifiers::CTRL);
    assert_eq!(viewer.prefs.look.reading, look);
    assert_eq!(viewer.tab().view.as_ref().unwrap().current_page(), 0);
    assert_eq!(
        (draft(&viewer), typing(&viewer)),
        ("a b c".into(), Some((1, "half")))
    );
    // These take what was typed, and one can go on typing.
    key(&mut viewer, Named::Tab);
    assert_eq!(
        (draft(&viewer), typing(&viewer)),
        ("a half> c".into(), Some((1, "half")))
    );
    press(&mut viewer, Named::Tab, SHIFT);
    press(&mut viewer, Named::ArrowDown, SHIFT);
    assert_eq!(
        (draft(&viewer), typing(&viewer)),
        ("a c half".into(), Some((2, "half")))
    );
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(typing(&viewer), Some((2, "half")), "it is the last one");
    key(&mut viewer, Named::ArrowUp);
    assert_eq!(typing(&viewer), Some((1, "c")));
    // A key that leads elsewhere takes the title first.
    typed(&mut viewer, "x");
    key(&mut viewer, Named::F9);
    assert_eq!((draft(&viewer), typing(&viewer)), ("a x half".into(), None));
    assert!(!viewer.sees_sidebar());
}

/// The same with the real field in the real window: what it takes does not get to the keys at all.
#[test]
fn the_field_takes_what_is_typed_and_a_click_elsewhere_ends_it() {
    let mut viewer = editor("a b c");
    let mut screen = Screen::new(WINDOW);
    let at = entry_at(&viewer, 1);
    click(&mut viewer, &mut screen, at, mouse::Button::Left);
    assert_eq!(typing(&viewer), Some((1, "b")));
    assert_eq!(viewer.entry_with_keys(), Some(1));
    // A click into the field is for the field.
    let sent = events(&mut viewer, &mut screen, at, press_of(mouse::Button::Left));
    assert!(sent.is_empty(), "{sent:?}");
    let key = keyboard::Key::Character("d".into());
    let event = Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Code(keyboard::key::Code::KeyD),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::default(),
        text: Some("d".into()),
        repeat: false,
    });
    let mut view = viewer.view();
    let (sent, taken) = screen.hear_at(&mut view, &event, mouse::Cursor::Available(at));
    drop(view);
    assert!(taken);
    assert!(
        matches!(&sent[..], [Message::InOutline(InOutline::Typed(own))] if own.contains('d')),
        "{sent:?}"
    );
    typed(&mut viewer, "bd");
    act(&mut viewer, InOutline::Clicked(true));
    assert!(typing(&viewer).is_some(), "it was a click into the field");
    act(&mut viewer, InOutline::Clicked(false));
    assert_eq!((draft(&viewer), typing(&viewer)), ("a bd c".into(), None));
    // The number of the page has a field of its own.
    let at = iced::Point::new(viewer.side_widths().0 - 24.0, at.y);
    click(&mut viewer, &mut screen, at, mouse::Button::Left);
    assert_eq!(viewer.typed_field(), Some((1, Field::Page, "2")));
}

/// Where a row is in the window: its middle.
fn entry_at(viewer: &Viewer, row: usize) -> iced::Point {
    let each = sidebar::row_height(&viewer.style());
    let offset = viewer.tab().list_of_outline();
    iced::Point::new(
        120.0,
        viewer.top_of_entries() + (row as f32 + 0.5) * each - offset,
    )
}

fn press_of(button: mouse::Button) -> mouse::Event {
    mouse::Event::ButtonPressed(button)
}

/// What the widgets make of an event reaches the viewer. Returns that as text.
fn events(
    viewer: &mut Viewer,
    screen: &mut Screen,
    at: iced::Point,
    event: mouse::Event,
) -> Vec<String> {
    let mut view = viewer.view();
    let cursor = mouse::Cursor::Available(at);
    let (sent, _) = screen.hear_at(&mut view, &Event::Mouse(event), cursor);
    drop(view);
    let said = sent.iter().map(|own| format!("{own:?}")).collect();
    for message in sent {
        send(viewer, message);
    }
    said
}

fn click(viewer: &mut Viewer, screen: &mut Screen, at: iced::Point, button: mouse::Button) {
    events(
        viewer,
        screen,
        at,
        mouse::Event::CursorMoved { position: at },
    );
    events(viewer, screen, at, press_of(button));
    send(viewer, Message::Pressed(button));
    events(viewer, screen, at, mouse::Event::ButtonReleased(button));
    if button == mouse::Button::Left {
        send(viewer, Message::LetGo);
    }
}

#[test]
fn a_click_goes_there_and_a_right_click_opens_the_menu() {
    let mut viewer = paper("a b> c>> d e");
    let mut screen = Screen::new(WINDOW);
    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    let at = entry_at(&viewer, 3);
    click(&mut viewer, &mut screen, at, mouse::Button::Left);
    assert_eq!(page(&viewer), 3);
    // While it is changed, a click does not turn the pages.
    choose(&mut viewer, Act::EditOutline(Some(1)));
    let at = entry_at(&viewer, 0);
    click(&mut viewer, &mut screen, at, mouse::Button::Left);
    assert_eq!(page(&viewer), 3);
    let at = entry_at(&viewer, 1);
    click(&mut viewer, &mut screen, at, mouse::Button::Right);
    let menu = viewer.menu.clone().unwrap();
    let wanted = [
        Act::Rename(1),
        Act::AddAfter(1),
        Act::Down(1),
        Act::Outdent(1),
        Act::DeleteAll(1),
        Act::DeleteAlone(1),
    ];
    assert_eq!(menu.items, wanted, "only what is possible");
    assert!(menu.at.y > at.y && menu.at.y < at.y + 40.0, "below its row");
    choose(&mut viewer, Act::DeleteAlone(1));
    assert_eq!(draft(&viewer), "a c> d e");
    // Of one with nothing below it there is one way to delete it.
    let acts = viewer.acts_of_outline(Of::Entry(1));
    assert!(acts.contains(&Act::Delete(1)) && !acts.contains(&Act::DeleteAll(1)));
}

/// A menu opens at the right edge of the sidebar, below its button or its row, however far the list is
/// scrolled.
#[test]
fn a_menu_opens_below_what_it_belongs_to() {
    let titles: Vec<String> = (0..99).map(|n| format!("t{n}")).collect();
    let mut viewer = paper(&titles.join(" "));
    let each = sidebar::row_height(&viewer.style());
    for _ in 0..2 {
        let scrolled = Message::SidebarScrolled(sidebar::Kind::Outline, 20.0 * each);
        send(&mut viewer, scrolled);
        let right = viewer.side_widths().0 - 8.0;
        let below = |y: f32| iced::Point::new(right, y);
        let head = sidebar::head_height(&viewer.style());
        let top = viewer.pages_area(viewer.window_height).y;
        assert_eq!(viewer.menu_in_outline(Of::Outline), below(top + head));
        let row = entry_at(&viewer, 23).y + each / 2.0;
        for of in [Of::Entry(23), Of::AllOfEntry(23)] {
            assert!((viewer.menu_in_outline(of).y - row).abs() < 0.01);
            assert_eq!(viewer.menu_in_outline(of).x, right);
        }
        choose(&mut viewer, Act::EditOutline(None));
    }
}

/// Takes hold of a row, moves it by so many levels to where another one is, and lets go.
fn drag(viewer: &mut Viewer, from: usize, to: f32, levels: f32) -> Option<Drop> {
    let mut screen = Screen::new(WINDOW);
    let start = entry_at(viewer, from);
    events(viewer, &mut screen, start, press_of(mouse::Button::Left));
    send(viewer, Message::HeldAt(start));
    let each = sidebar::row_height(&viewer.style());
    let end = iced::Point::new(
        start.x + levels * editor::SIDEWAYS,
        viewer.top_of_entries() + to * each - viewer.tab().list_of_outline(),
    );
    send(viewer, Message::HeldAt(end));
    let drop = viewer.entry_drop();
    // The line is drawn while it is held, and the list stays the same widget.
    let _ = viewer.view();
    send(viewer, Message::LetGo);
    assert!(viewer.editing.held.is_none());
    drop
}

#[test]
fn an_entry_is_dragged_to_a_place_and_a_level() {
    for (from, to, levels, line, wanted) in [
        (0, 5.0, 0.0, Some((5, 0)), "d e a b> c>>"),
        (3, 1.0, 0.0, Some((1, 1)), "a d> b> c>> e"),
        (3, 3.0, 0.0, None, ""),
        // In its place it can still go deeper, as far as there is something above it.
        (3, 3.3, 1.0, Some((3, 1)), "a b> c>> d> e"),
        (3, 3.0, 5.0, Some((3, 3)), "a b> c>> d>>> e"),
        (3, 3.0, -9.0, Some((3, 0)), "a b> c>> d e"),
        // Not into itself.
        (0, 2.0, 0.0, Some((0, 0)), "a b> c>> d e"),
        (2, 5.0, 0.0, Some((5, 1)), "a b> d e c>"),
        (4, -30.0, 0.0, Some((0, 0)), "e a b> c>> d"),
        (0, 90.0, 0.0, Some((5, 0)), "d e a b> c>>"),
    ] {
        let mut viewer = editor("a b> c>> d e");
        let found = drag(&mut viewer, from, to, levels);
        let found = found.map(|own| (own.to, own.level));
        if let Some(line) = line {
            assert_eq!(found, Some(line), "{from} to {to} by {levels}");
            assert_eq!(draft(&viewer), wanted);
            let changed = viewer.tab().draft.as_ref().unwrap().is_changed();
            assert_eq!(changed, wanted != "a b> c>> d e");
        }
    }
    // Esc lets go of it, and beyond the sidebar it goes nowhere.
    let mut viewer = editor("a b c");
    send(&mut viewer, Message::InOutline(InOutline::Hold(0)));
    for at in [entry_at(&viewer, 0), entry_at(&viewer, 2)] {
        send(&mut viewer, Message::HeldAt(at));
    }
    assert!(viewer.entry_drop().is_some());
    send(&mut viewer, Message::Escape);
    send(&mut viewer, Message::LetGo);
    assert_eq!(draft(&viewer), "a b c");
    assert_eq!(drag(&mut viewer, 0, 3.0, 60.0), None);
    assert_eq!(draft(&viewer), "a b c");
}

/// What is folded shows whole while it is changed, and is folded again afterwards, whatever it is called
/// then.
#[test]
fn what_is_folded_stays_so_when_changes_are_applied() {
    let mut viewer = paper("a b> c>> d e");
    send(&mut viewer, Message::Fold(0));
    choose(&mut viewer, Act::EditOutline(Some(0)));
    let mut screen = Screen::new(WINDOW);
    let words = screen.words(&mut viewer.view());
    // Each has its handle and the number of its page.
    for own in ["1", "2", "3", "4", "5"] {
        assert!(words.iter().any(|word| word == own), "{own}: {words:?}");
    }
    act(&mut viewer, InOutline::Type(0, Field::Title));
    typed(&mut viewer, "new");
    act(&mut viewer, InOutline::Enter);
    press(&mut viewer, Named::ArrowDown, SHIFT);
    act(&mut viewer, InOutline::Apply);
    assert_eq!(shown(&viewer), "d new b> c>> e");
    let rows = viewer.tab().outline.as_ref().unwrap().rows().to_vec();
    assert_eq!(rows, [0, 1, 4]);
}

/// A long outline, scrolled: a change that is applied, taken back or done again leaves what is seen where
/// it is.
#[test]
fn nothing_jumps() {
    let titles: Vec<String> = (0..300).map(|n| format!("t{n}")).collect();
    let mut viewer = paper(&titles.join(" "));
    let each = sidebar::row_height(&viewer.style());
    let offset = 100.0 * each + 5.0;
    let scrolled = |offset| Message::SidebarScrolled(sidebar::Kind::Outline, offset);
    send(&mut viewer, scrolled(offset));
    // At which height an entry is seen.
    let height = |viewer: &Viewer, title: &str| {
        let outline = viewer.tab().outline.as_ref().unwrap();
        let item = outline.items().iter().position(|own| own.title == title);
        let row = outline.row_of(item.unwrap()).unwrap();
        row as f32 * each - viewer.tab().outline_offset
    };
    let before = height(&viewer, "t105");
    // The entry is in view while it is changed, and the list that is read keeps its place meanwhile.
    choose(&mut viewer, Act::EditOutline(Some(103)));
    assert!(viewer.sees_entry(103));
    assert_eq!(viewer.tab().outline_offset, offset);
    act(&mut viewer, InOutline::Cancel);
    assert_eq!(height(&viewer, "t105"), before);
    choose(&mut viewer, Act::EditOutline(Some(103)));
    key(&mut viewer, Named::Delete);
    act(&mut viewer, InOutline::Apply);
    assert_eq!(height(&viewer, "t101"), 101.0 * each - offset);
    undo(&mut viewer);
    assert_eq!(height(&viewer, "t105"), before);
    // One above that is not in view.
    choose(&mut viewer, Act::EditOutline(Some(3)));
    key(&mut viewer, Named::Delete);
    act(&mut viewer, InOutline::Apply);
    send(&mut viewer, scrolled(offset - each));
    assert!((height(&viewer, "t105") - before).abs() < 0.01);
    undo(&mut viewer);
    assert!((height(&viewer, "t105") - before).abs() < 0.01);
    redo(&mut viewer);
    assert!(
        (height(&viewer, "t105") - before).abs() < 0.01,
        "it was above"
    );
    // It is said, as it is not seen.
    assert!(
        viewer.said.as_ref().is_some_and(|said| said.contains("t3")),
        "{:?}",
        viewer.said
    );
    undo(&mut viewer);
    // A frame later the section that is read has still not pulled the list to itself.
    let offset = viewer.tab().outline_offset;
    send(&mut viewer, Message::Frame(iced::time::Instant::now()));
    assert_eq!(viewer.tab().outline_offset, offset);
}

/// Where the user is in the list stays, whatever is taken back elsewhere.
#[test]
fn the_keyboard_stays_at_its_entry() {
    let mut viewer = paper("a b> c>> d e f");
    key(&mut viewer, Named::F6);
    key(&mut viewer, Named::F2);
    key(&mut viewer, Named::Delete);
    act(&mut viewer, InOutline::Apply);
    assert_eq!(shown(&viewer), "d e f");
    assert_eq!(viewer.entry_with_keys(), Some(0), "it was there before");
    key(&mut viewer, Named::End);
    assert_eq!(viewer.entry_with_keys(), Some(2));
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), viewer.entry_with_keys()),
        ("a b> c>> d e f".into(), Some(5))
    );
    redo(&mut viewer);
    assert_eq!(viewer.entry_with_keys(), Some(2));
    // Until there is none left.
    key(&mut viewer, Named::F2);
    for _ in 0..3 {
        key(&mut viewer, Named::Delete);
    }
    assert_eq!(
        (draft(&viewer), viewer.row_at(Part::Sidebar)),
        (String::new(), None)
    );
    undo(&mut viewer);
    assert_eq!(viewer.entry_with_keys(), Some(0));
    redo(&mut viewer);
    act(&mut viewer, InOutline::Apply);
    assert_eq!((shown(&viewer), is_edited(&viewer)), (String::new(), true));
}

fn with_words(titles: &str) -> Viewer {
    let mut viewer = paper(titles);
    for page in 0..3 {
        let text = text_page(&["some words here", "and more below"]);
        viewer.tab_mut().set_text(page, TextLayer::new(text));
    }
    viewer
}

/// Where the first letter of a line of that text is in the pages.
fn place_of(viewer: &Viewer, line: f32) -> (f64, f64) {
    let top = 100.0 + 12.0 * line;
    let part = Rect {
        left: 50.0,
        top,
        right: 55.0,
        bottom: top + 9.0,
    };
    let view = viewer.tab().view.as_ref().unwrap();
    let place = view.place_of(0, &part).expect("it is in view");
    (place.left + 0.2, place.top + place.height / 2.0)
}

fn new_entry(viewer: &Viewer) -> (String, usize, f32) {
    let item = typing(viewer).expect("its title is to be typed").0;
    let own = &viewer.tab().draft.as_ref().unwrap().items()[item];
    let Some(Target::Page(to)) = &own.target else {
        panic!("it leads nowhere");
    };
    (own.title.clone(), to.page, to.point.unwrap().y)
}

#[test]
fn a_new_entry_leads_to_the_words_the_line_or_the_top() {
    // The selected words win over the line under the cursor.
    let mut viewer = with_words("");
    let (from, to) = (place_of(&viewer, 0.0), place_of(&viewer, 0.0));
    viewer.pointed.set(Some(place_of(&viewer, 1.0)));
    let start = |clicks| Message::SelectFrom {
        at: from,
        clicks,
        extend: false,
    };
    send(&mut viewer, start(2));
    send(&mut viewer, Message::SelectTo(to));
    send(&mut viewer, Message::SelectEnd);
    letter(&mut viewer, "b");
    assert_eq!(new_entry(&viewer), ("some".into(), 0, 100.0));
    send(&mut viewer, Message::InOutline(InOutline::Enter));
    // Without a selection it is that line.
    viewer.tab_mut().selection = None;
    viewer.pointed.set(Some(place_of(&viewer, 1.0)));
    letter(&mut viewer, "b");
    assert_eq!(new_entry(&viewer), ("and more below".into(), 0, 112.0));
    send(&mut viewer, Message::Escape);
    assert_eq!(draft(&viewer), "some and more below");
    // With the keys alone the mouse does not count, wherever it was left.
    viewer.pointed.set(Some(place_of(&viewer, 1.0)));
    key(&mut viewer, Named::ArrowUp);
    letter(&mut viewer, "b");
    assert_eq!(new_entry(&viewer).0, "some words here");
    // On a page without words, it is called after that.
    send(&mut viewer, Message::Escape);
    viewer.go_to(7);
    letter(&mut viewer, "b");
    assert_eq!(
        (new_entry(&viewer).0, new_entry(&viewer).1),
        ("Page 8".into(), 7)
    );
}

/// In a scan the boxes of the letters begin above the ink, so a line at the edge is cut off without being
/// seen to be. It counts while at least half of it is in view.
#[test]
fn the_line_at_the_upper_edge_counts_though_it_is_cut_off() {
    // The lines are from 100 to 109 and from 112 to 121.
    for (cut, wanted) in [
        (-3.0, "some words here"),
        (0.5, "some words here"),
        (4.0, "some words here"),
        (5.0, "and more below"),
        (11.5, "and more below"),
        (16.0, "and more below"),
        (17.0, "Page 1"),
    ] {
        let mut viewer = with_words("");
        let line = Rect {
            left: 50.0,
            top: 100.0,
            right: 55.0,
            bottom: 109.0,
        };
        let view = viewer.tab().view.as_ref().unwrap();
        let place = view.place_of(0, &line).unwrap();
        viewer.scroll(0.0, place.top + cut * place.height / 9.0, false);
        letter(&mut viewer, "b");
        assert_eq!(new_entry(&viewer).0, wanted, "{cut}");
    }
}

/// A sign that hangs below a line that is mostly hidden does not bring that back.
#[test]
fn a_line_is_judged_as_a_whole() {
    let mut page = text_page(&["some words here", "and more below"]);
    let last = page.chars.iter().position(|own| own.value == 'h').unwrap();
    page.chars[last].bounds.top += 5.0;
    page.chars[last].bounds.bottom += 2.0;
    let layer = TextLayer::new(page);
    let title = |y| first_line(&layer, y).map(|(title, _)| title);
    assert_eq!(title(100.0).as_deref(), Some("some words here"));
    assert_eq!(title(105.0).as_deref(), Some("some words here"));
    // The letter begins at 105, and the line is over at 111.
    assert_eq!(title(105.6).as_deref(), Some("and more below"));
    assert_eq!(title(130.0), None);
}

#[test]
fn a_new_entry_goes_where_it_belongs_or_behind_the_one_that_was_asked() {
    let mut viewer = paper("a b> c>> d e");
    viewer.go_to(2);
    letter(&mut viewer, "b");
    assert_eq!(draft(&viewer), "a b> c>> Page 3>> d e");
    send(&mut viewer, Message::Escape);
    undo(&mut viewer);
    choose(&mut viewer, Act::AddAfter(0));
    assert_eq!(draft(&viewer), "a b> c>> Page 3 d e");
    let full = vec!["x"; OutlineItem::MOST].join(" ");
    let mut viewer = paper(&full);
    letter(&mut viewer, "b");
    assert!(viewer.notice.is_some() && !viewer.tab().draft.as_ref().unwrap().is_changed());
}

/// The key works on the pages as well, before the outline was ever read.
#[test]
fn a_new_entry_waits_for_the_outline_and_opens_the_sidebar() {
    for (new, wanted) in [(true, "a b c d e Page 5 f g"), (false, "a b c d e f g")] {
        let mut viewer = viewer(4, None);
        if new {
            letter(&mut viewer, "b");
        }
        // Whoever asks for the outline as well does not lose the entry.
        key(&mut viewer, Named::F2);
        assert!(viewer.sees_outline() && viewer.tab().draft.is_none());
        let id = viewer.tab().id;
        viewer.heard_of_outline(id, &entries("a b c d e f g"));
        let _ = viewer.go_on_editing();
        assert_eq!(draft(&viewer), wanted);
        assert_eq!(typing(&viewer), new.then_some((5, "Page 5")));
    }
}

#[test]
fn an_empty_outline_can_be_edited_and_stays_when_the_headings_are_found() {
    let mut viewer = paper("");
    let mut screen = Screen::new(WINDOW);
    let words = screen.words(&mut viewer.view());
    assert!(words.iter().any(|own| own == "Add an entry"), "{words:?}");
    act(&mut viewer, InOutline::Add);
    act(&mut viewer, InOutline::Apply);
    assert_eq!(shown(&viewer), "Page 1");
    // The index comes.
    let mut found = index();
    found.outline = entries("h1 h2");
    let id = viewer.tab().id;
    viewer.tab_mut().index = Indexed::Missing;
    viewer.heard_of_index(id, Some(Arc::new(found)));
    assert_eq!(shown(&viewer), "Page 1");
    choose(&mut viewer, Act::CreateOutline);
    act(&mut viewer, InOutline::Apply);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("h1 h2".into(), false),
        "it is the inferred one again"
    );
    let acts = viewer.acts_of_outline(Of::Outline);
    assert!(viewer.greyed(&acts).contains(&Act::CreateOutline));
    // That is a step like any other.
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("Page 1".into(), true)
    );
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("h1 h2".into(), false)
    );
}

/// Highlights, corrections and the outline: the last one goes first.
#[test]
fn there_is_one_order_of_steps() {
    let mut found = index();
    found.outline = entries("a b c");
    let mut viewer = with(found);
    send(&mut viewer, Message::ToggleSidebar);
    let id = viewer.tab().id;
    viewer.heard_of_outline(id, &[]);
    assert_eq!(shown(&viewer), "a b c", "inferred");
    let proof = now(&viewer).proofs[0].start;
    let no_proof = frakreader_model::Change::Proof {
        at: proof,
        of: Vec::new(),
    };
    let before = now(&viewer).clone();
    viewer.put_right(no_proof, None);
    let corrected = now(&viewer).clone();
    assert_ne!(before, corrected);
    choose(&mut viewer, Act::EditOutline(None));
    choose(&mut viewer, Act::Delete(1));
    act(&mut viewer, InOutline::Apply);
    let area = Rect {
        left: 1.0,
        top: 1.0,
        right: 9.0,
        bottom: 9.0,
    };
    let mark = frakreader_model::Highlight {
        areas: vec![area],
        colour: crate::style::INKS[0].on_white,
        note: String::new(),
    };
    viewer.change_pages(vec![(0, vec![mark.into()])]);
    let marks = |viewer: &Viewer| viewer.books[&id].list(None).len();
    assert_eq!((marks(&viewer), shown(&viewer)), (1, "a c".into()));
    undo(&mut viewer);
    assert_eq!((marks(&viewer), shown(&viewer)), (0, "a c".into()));
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("a b c".into(), false)
    );
    assert_eq!(*now(&viewer), corrected);
    undo(&mut viewer);
    assert_eq!(*now(&viewer), before);
    for _ in 0..3 {
        redo(&mut viewer);
    }
    assert_eq!((marks(&viewer), shown(&viewer)), (1, "a c".into()));
    assert_eq!(*now(&viewer), corrected);
}

/// The same paper in two tabs, and as another file.
#[test]
fn all_tabs_with_the_paper_have_the_same_outline() {
    let hash = FileHash([5; 32]);
    let known = |id| {
        let saved = Some(entries("a b> c"));
        let none: Vec<Correction> = Vec::new();
        Message::Saved(Saved::Place(
            id,
            hash,
            None,
            Vec::new(),
            Default::default(),
            none,
            saved,
        ))
    };
    let mut viewer = paper("x y");
    let first = viewer.tab().id;
    send(&mut viewer, known(first));
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("a b> c".into(), true)
    );
    send(&mut viewer, Message::OpenFile("/papers/copy.pdf".into()));
    let second = viewer.tab().id;
    super::super::tests::open(&mut viewer, second.0);
    viewer.heard_of_outline(second, &entries("x y"));
    assert_eq!(shown(&viewer), "x y");
    send(&mut viewer, known(second));
    assert_eq!(shown(&viewer), "a b> c");
    choose(&mut viewer, Act::EditOutline(Some(0)));
    choose(&mut viewer, Act::DeleteAll(0));
    act(&mut viewer, InOutline::Apply);
    let titles = |tab: &Tab| tab.outline.as_ref().unwrap().items().len();
    assert_eq!(viewer.tabs.iter().map(titles).collect::<Vec<_>>(), [1, 1]);
    send(&mut viewer, Message::SelectTab(0));
    undo(&mut viewer);
    assert_eq!(viewer.tabs.iter().map(titles).collect::<Vec<_>>(), [3, 3]);
    // Which was saved, so it goes back only on request.
    choose(&mut viewer, Act::EditOutline(None));
    choose(&mut viewer, Act::BackToPdf);
    assert_eq!(
        (draft(&viewer), shown(&viewer)),
        ("x y".into(), "a b> c".into())
    );
    act(&mut viewer, InOutline::Apply);
    assert_eq!((shown(&viewer), is_edited(&viewer)), ("x y".into(), false));
}

/// Of a paper with a password nothing is handed over, and the user is told.
#[test]
fn a_paper_with_a_password_keeps_its_outline_for_itself() {
    let mut viewer = paper("a b c");
    viewer.tab_mut().password = Some(Password::new("walk".into()));
    viewer.tab_mut().file = Some(FileStamp {
        bytes: 1,
        modified: 1,
    });
    choose(&mut viewer, Act::EditOutline(None));
    choose(&mut viewer, Act::Delete(1));
    act(&mut viewer, InOutline::Apply);
    assert!(
        viewer
            .said
            .as_ref()
            .is_some_and(|said| said.contains("password"))
    );
    let mut screen = Screen::new(WINDOW);
    let mut view = viewer.view();
    let words = screen.words(&mut view);
    drop(view);
    assert!(
        words.iter().any(|own| own == "Edited, not saved"),
        "{words:?}"
    );
    let id = viewer.tab().id;
    let changes = viewer.books.get_mut(&id).unwrap().take_unsaved(true);
    assert!(changes.is_empty(), "{changes:?}");
    // It is said once.
    viewer.said = None;
    choose(&mut viewer, Act::EditOutline(None));
    choose(&mut viewer, Act::Delete(1));
    act(&mut viewer, InOutline::Apply);
    assert_eq!(viewer.said, None);
}

/// Every button that works, with Tab and Enter.
#[test]
fn the_buttons_are_reached_with_the_keyboard() {
    let reached = |viewer: &mut Viewer| {
        let mut screen = Screen::new(WINDOW);
        let mut view = viewer.view();
        let (_, count) = screen.seen(&mut view, Part::Sidebar);
        let mut sent = Vec::new();
        for number in 0..count {
            let to = if number == 0 {
                crate::reach::To::First
            } else {
                crate::reach::To::Next
            };
            screen.step(&mut view, Part::Sidebar, to);
            sent.extend(screen.press(&mut view, Named::Enter).0);
        }
        let said: Vec<_> = sent.iter().map(|own| format!("{own:?}")).collect();
        said.join("; ")
    };
    let mut viewer = paper("a b c");
    key(&mut viewer, Named::F6);
    key(&mut viewer, Named::Tab);
    let sent = reached(&mut viewer);
    assert!(sent.contains("InMenu(Open(Outline"), "{sent}");
    let mut viewer = editor("a b c");
    act(&mut viewer, InOutline::Type(1, Field::Title));
    typed(&mut viewer, "x");
    act(&mut viewer, InOutline::Enter);
    // Up from the first entry leads to them.
    key(&mut viewer, Named::Home);
    key(&mut viewer, Named::ArrowUp);
    assert_eq!(viewer.entry_with_keys(), None);
    let sent = reached(&mut viewer);
    for wanted in [
        "InMenu(Open(Outline",
        "InOutline(Add",
        "DeleteAll(0",
        "Down(0",
        "Step(false",
        "GoThere",
        "LeadHere",
        "Apply",
        "Cancel",
        "Reload",
    ] {
        assert!(sent.contains(wanted), "{wanted}: {sent}");
    }
    // Those that do nothing are passed over, and so are single rows, which may be hundreds.
    for wrong in ["Step(true", "Outdent", "Indent", "Up(", "Type(", "Entry("] {
        assert!(!sent.contains(wrong), "{wrong}: {sent}");
    }
    // An arrow leads back to the entries.
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(viewer.entry_with_keys(), Some(0));
}

/// From the key to the rows that are drawn anew. In a build for tests this is far slower than in the app,
/// so the time is only printed, and measured with `--release`.
#[test]
fn a_change_of_a_long_outline_is_quick() {
    let titles: Vec<String> = (0..2000)
        .map(|n| format!("Section{n}{}", ">".repeat([0, 1, 2, 2, 1][n % 5])))
        .collect();
    let mut viewer = paper(&titles.join(" "));
    let mut screen = Screen::new(WINDOW);
    key(&mut viewer, Named::F2);
    key(&mut viewer, Named::End);
    screen.words(&mut viewer.view());
    let mut times = Vec::new();
    for round in 0..30 {
        let key = [Named::ArrowUp, Named::ArrowRight, Named::Delete][round % 3];
        let modifiers = if key == Named::Delete {
            Modifiers::empty()
        } else {
            SHIFT
        };
        let start = std::time::Instant::now();
        press(&mut viewer, key, modifiers);
        screen.words(&mut viewer.view());
        times.push(start.elapsed());
        let start = std::time::Instant::now();
        undo(&mut viewer);
        screen.words(&mut viewer.view());
        times.push(start.elapsed());
    }
    times.sort();
    println!(
        "changes of 2,000 entries: {:?} on average, {:?} at most",
        times[30], times[59]
    );
    assert!(times[30] < std::time::Duration::from_secs(1));
}

/// A paper has one outline. The one from the headings is shown when the user asks, and takes the place
/// of the other one only when the user applies it.
#[test]
fn the_inferred_outline_is_looked_at_and_taken_or_not() {
    let mut viewer = paper("P.812 P.813 P.814 P.815");
    let greyed = |viewer: &Viewer| viewer.greyed(&[Act::CreateOutline]);
    assert_eq!(greyed(&viewer), [Act::CreateOutline], "nothing was found");
    let mut found = index();
    found.outline = entries("1 1.1> 2");
    let id = viewer.tab().id;
    viewer.tab_mut().index = Indexed::Missing;
    viewer.heard_of_index(id, Some(Arc::new(found)));
    assert_eq!(shown(&viewer), "P.812 P.813 P.814 P.815");
    assert!(greyed(&viewer).is_empty());
    choose(&mut viewer, Act::CreateOutline);
    let edited = |viewer: &Viewer| {
        viewer
            .books
            .get(&id)
            .and_then(|book| book.outline())
            .is_some()
    };
    let words = Screen::new(WINDOW).words(&mut viewer.view());
    assert!(
        words
            .iter()
            .any(|own| own.starts_with("Made from the headings")),
        "{words:?}"
    );
    // Looking changes nothing, neither here nor in what is saved.
    assert_eq!(draft(&viewer), "1 1.1> 2");
    assert_eq!(shown(&viewer), "P.812 P.813 P.814 P.815");
    assert!(!edited(&viewer));
    act(&mut viewer, InOutline::Cancel);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("P.812 P.813 P.814 P.815".into(), false)
    );
    // It can be put right before it is taken. What was there is one step away.
    choose(&mut viewer, Act::CreateOutline);
    undo(&mut viewer);
    assert_eq!(draft(&viewer), "P.812 P.813 P.814 P.815");
    redo(&mut viewer);
    choose(&mut viewer, Act::Delete(2));
    act(&mut viewer, InOutline::Apply);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("1 1.1>".into(), true)
    );
    undo(&mut viewer);
    assert_eq!(
        (shown(&viewer), is_edited(&viewer)),
        ("P.812 P.813 P.814 P.815".into(), false)
    );
}
