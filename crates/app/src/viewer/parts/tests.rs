//! The window used without the mouse.

use frakreader_model::OutlineItem;
use iced::keyboard::Modifiers;

use super::super::corrections::tests::{key, letter, list, with};
use super::super::previews::tests::{answer, boxed};
use super::super::tests::{press, send, split, viewer};
use super::super::*;
use super::*;
use crate::menu::Of;
use crate::needs::tests::index;
use crate::reach::tests::Screen;
use crate::usages::Topic;

fn page(viewer: &Viewer) -> usize {
    viewer.tab().view.as_ref().unwrap().current_page()
}

fn round(viewer: &mut Viewer, forward: bool) -> Vec<Part> {
    let shift = if forward {
        Modifiers::default()
    } else {
        Modifiers::SHIFT
    };
    let mut parts = Vec::new();
    loop {
        press(viewer, Named::F6, shift);
        parts.push(viewer.keyboard_at());
        if viewer.keyboard_at() == Part::Pages || parts.len() > 9 {
            return parts;
        }
    }
}

#[test]
fn f6_goes_around_the_parts_that_are_open() {
    let mut viewer = viewer(3, None);
    assert_eq!(
        round(&mut viewer, true),
        [Part::Toolbar, Part::Tabs, Part::Pages]
    );
    send(&mut viewer, Message::ToggleSidebar);
    send(&mut viewer, Message::TogglePanel);
    let mut all = vec![
        Part::Sidebar,
        Part::Panel,
        Part::Toolbar,
        Part::Tabs,
        Part::Pages,
    ];
    assert_eq!(round(&mut viewer, true), all);
    all.rotate_right(1);
    all.reverse();
    all.rotate_left(1);
    let back = round(&mut viewer, false);
    assert_eq!(
        back[..4],
        [Part::Tabs, Part::Toolbar, Part::Panel, Part::Sidebar]
    );
    // A part that closes gives the keyboard back.
    key(&mut viewer, Named::F6);
    assert_eq!(viewer.keyboard_at(), Part::Sidebar);
    key(&mut viewer, Named::F9);
    assert_eq!(viewer.keyboard_at(), Part::Pages);
    // Esc does so as well, and so does a click.
    key(&mut viewer, Named::F6);
    assert_eq!(viewer.keyboard_at(), Part::Panel);
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.keyboard_at(), Part::Pages);
    assert!(viewer.panel.shown);
    key(&mut viewer, Named::F6);
    send(&mut viewer, Message::Pressed(mouse::Button::Left));
    assert_eq!(viewer.keyboard_at(), Part::Pages);
}

#[test]
fn both_sides_of_a_split_view_are_parts() {
    let mut viewer = split();
    assert_eq!(viewer.active, 2);
    key(&mut viewer, Named::F6);
    assert_eq!((viewer.active, viewer.keyboard_at()), (2, Part::Toolbar));
    key(&mut viewer, Named::F6);
    key(&mut viewer, Named::F6);
    assert_eq!((viewer.active, viewer.keyboard_at()), (1, Part::Pages));
    key(&mut viewer, Named::F6);
    assert_eq!((viewer.active, viewer.keyboard_at()), (2, Part::Pages));
    press(&mut viewer, Named::F6, Modifiers::SHIFT);
    assert_eq!((viewer.active, viewer.keyboard_at()), (1, Part::Pages));
    press(&mut viewer, Named::F6, Modifiers::SHIFT);
    assert_eq!(viewer.keyboard_at(), Part::Tabs);
}

#[test]
fn a_menu_covers_the_part_and_gives_the_keyboard_back() {
    let mut viewer = viewer(3, None);
    key(&mut viewer, Named::F6);
    send(&mut viewer, Message::ToggleMoreMenu);
    assert_eq!(
        (viewer.keyboard_at(), viewer.covering()),
        (Part::Over, Some(Part::Over))
    );
    let before = page(&viewer);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(page(&viewer), before);
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.keyboard_at(), Part::Toolbar);
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.keyboard_at(), Part::Pages);
}

fn outlined() -> Viewer {
    let mut viewer = viewer(3, None);
    let item = |level, page| OutlineItem {
        title: format!("Part {page}"),
        level,
        target: Some(Target::Page(Destination {
            page,
            point: None,
            zoom: None,
        })),
    };
    let items = vec![item(0, 0), item(1, 5), item(1, 9), item(0, 20)];
    viewer.tab_mut().outline = Some(Outline::new(items));
    send(&mut viewer, Message::ToggleSidebar);
    key(&mut viewer, Named::F6);
    viewer
}

#[test]
fn the_outline_is_used_with_arrows_and_enter() {
    let mut viewer = outlined();
    let row = |viewer: &Viewer| viewer.row_at(Part::Sidebar);
    let count = |viewer: &Viewer| viewer.count_rows(List::Outline);
    // Whatever was folded at first.
    assert_eq!(row(&viewer), Some(0), "the section that is read");
    key(&mut viewer, Named::ArrowLeft);
    assert_eq!((row(&viewer), count(&viewer)), (Some(0), 2));
    key(&mut viewer, Named::ArrowRight);
    assert_eq!((row(&viewer), count(&viewer)), (Some(0), 4));
    key(&mut viewer, Named::ArrowRight);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(row(&viewer), Some(2));
    key(&mut viewer, Named::Enter);
    assert_eq!((page(&viewer), viewer.keyboard_at()), (9, Part::Sidebar));
    key(&mut viewer, Named::ArrowLeft);
    assert_eq!(row(&viewer), Some(0), "the entry that it is in");
    key(&mut viewer, Named::End);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(row(&viewer), Some(3));
    key(&mut viewer, Named::PageUp);
    assert_eq!(row(&viewer), Some(0));
    // Tab goes to the buttons above, and an arrow back to the row.
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::Tab);
    assert_eq!((row(&viewer), viewer.keyboard_at()), (None, Part::Sidebar));
    assert_eq!(page(&viewer), 9, "nothing of that has moved the pages");
}

#[test]
fn the_small_pages_begin_with_the_one_in_view() {
    let mut viewer = viewer(3, None);
    send(&mut viewer, Message::ToggleSidebar);
    send(&mut viewer, Message::ShowInSidebar(sidebar::Kind::Pages));
    key(&mut viewer, Named::F6);
    assert_eq!(viewer.row_at(Part::Sidebar), Some(3));
    key(&mut viewer, Named::PageDown);
    assert_eq!((viewer.row_at(Part::Sidebar), page(&viewer)), (Some(13), 3));
    assert!(
        viewer.thumbnails_in_view().contains(&13),
        "it came into view"
    );
    key(&mut viewer, Named::Space);
    assert_eq!(page(&viewer), 13);
}

/// What a result needs has a list of its own, which other keys lead to as well.
#[test]
fn the_list_of_needs_is_the_panel() {
    let mut viewer = with(index());
    viewer.window_width = 1300.0;
    list(&mut viewer, 0);
    assert_eq!(viewer.keyboard_at(), Part::Panel);
    let cursor = |viewer: &Viewer| viewer.tab().needs.as_ref().unwrap().cursor;
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(cursor(&viewer), Some(1));
    key(&mut viewer, Named::Tab);
    assert_eq!((cursor(&viewer), viewer.keyboard_at()), (None, Part::Panel));
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(cursor(&viewer), Some(1), "where it was");
    send(&mut viewer, Message::InBox(InBox::Close));
    letter(&mut viewer, "b");
    answer(&mut viewer);
    let shown = viewer.tab().popup.as_ref().unwrap().link.topic;
    assert_eq!(shown, Some(Topic::Thing(3)));
    // The box was opened last.
    send(&mut viewer, Message::Escape);
    assert!(boxed(&viewer).is_none() && viewer.keyboard_at() == Part::Panel);
    send(&mut viewer, Message::Escape);
    assert_eq!((viewer.keyboard_at(), cursor(&viewer)), (Part::Pages, None));
}

#[test]
fn the_large_graph_gives_the_keyboard_back_to_where_it_was() {
    let mut viewer = with(index());
    viewer.window_width = 1300.0;
    list(&mut viewer, 0);
    letter(&mut viewer, "g");
    assert_eq!(viewer.keyboard_at(), Part::Graph);
    key(&mut viewer, Named::Tab);
    assert_eq!(viewer.keyboard_at(), Part::Graph);
    key(&mut viewer, Named::ArrowDown);
    assert!(viewer.is_in_graph());
    // One Esc gives the pages back, and the list has the keyboard again.
    send(&mut viewer, Message::Escape);
    assert!(!viewer.is_large(viewer.active));
    assert_eq!(viewer.keyboard_at(), Part::Panel);
    // From the pages it leads back to these.
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.keyboard_at(), Part::Pages);
    letter(&mut viewer, "g");
    assert_eq!(viewer.keyboard_at(), Part::Graph);
    letter(&mut viewer, "g");
    assert_eq!(viewer.keyboard_at(), Part::Pages);
}

#[test]
fn a_tab_is_chosen_and_moved_with_keys() {
    let mut viewer = split();
    // The pair stays together: a tab goes past both.
    send(&mut viewer, Message::SelectTab(0));
    let both = Modifiers::CTRL | Modifiers::SHIFT;
    let id = viewer.tab().id;
    press(&mut viewer, Named::PageDown, both);
    assert_eq!((viewer.active, viewer.tab().id), (2, id));
    assert!(viewer.tabs[0].split.is_some());
    press(&mut viewer, Named::PageDown, both);
    assert_eq!(viewer.active, 2, "it is the last one");
    press(&mut viewer, Named::PageUp, both);
    assert_eq!((viewer.active, viewer.tab().id), (0, id));
    press(&mut viewer, Named::F6, Modifiers::SHIFT);
    assert_eq!(viewer.keyboard_at(), Part::Tabs);
    send(&mut viewer, Message::SelectTab(1));
    assert_eq!((viewer.active, viewer.keyboard_at()), (1, Part::Pages));
}

#[test]
fn a_message_closes_with_esc_when_nothing_else_is_open() {
    let mut viewer = viewer(3, None);
    viewer.notice = Some("Something went wrong.".into());
    send(&mut viewer, Message::OpenSearch);
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().search.is_none() && viewer.notice.is_some());
    send(&mut viewer, Message::Escape);
    assert!(viewer.notice.is_none());
}

/// Nobody has to close it, but it stays while the cursor is on it.
#[test]
fn a_message_goes_away_by_itself() {
    let mut viewer = viewer(3, None);
    viewer.notice = Some("Something went wrong.".into());
    send(&mut viewer, Message::PreviewDue);
    let first = viewer.times_noticed;
    send(&mut viewer, Message::RestOnNotice(true));
    send(&mut viewer, Message::NoticeOver(first));
    assert!(viewer.notice.is_some());
    // It is waited for once more.
    let second = viewer.times_noticed;
    assert!(second > first);
    send(&mut viewer, Message::RestOnNotice(false));
    send(&mut viewer, Message::NoticeOver(first));
    assert!(viewer.notice.is_some(), "that was the time of another one");
    send(&mut viewer, Message::NoticeOver(second));
    assert!(viewer.notice.is_none());
    let long = "Something went wrong that takes many words to say. ".repeat(3);
    let seconds = |words: &str| crate::viewer::time_to_read(words).as_secs();
    assert!((6..8).contains(&seconds("Something went wrong.")) && seconds(&long) >= 14);
}

/// In the real window, everything in a part is reached with Tab, and Enter does what a click does.
#[test]
fn all_buttons_of_the_toolbar_and_the_settings_are_reached() {
    let mut viewer = viewer(3, None);
    viewer.window_width = 1300.0;
    let mut screen = Screen::new(iced::Size::new(1300.0, 900.0));
    let mut reached = |viewer: &Viewer, part: Part| {
        let mut view = viewer.view();
        let (_, count) = screen.seen(&mut view, part);
        let mut sent = Vec::new();
        for number in 0..count {
            let to = if number == 0 { To::First } else { To::Next };
            screen.step(&mut view, part, to);
            assert_eq!(screen.seen(&mut view, part), (Some(number), count));
            sent.extend(screen.press(&mut view, Named::Enter).0);
        }
        sent
    };
    key(&mut viewer, Named::F6);
    let sent = reached(&viewer, Part::Toolbar);
    let has = |wanted: &str| {
        sent.iter()
            .any(|own| format!("{own:?}").starts_with(wanted))
    };
    for wanted in [
        "ToggleSidebar",
        "ZoomBy",
        "Fit(Width)",
        "OpenSearch",
        "ToggleReadingMenu",
        "ToggleMoreMenu",
        "ToggleSettings",
        "TogglePanel",
    ] {
        assert!(has(wanted), "{wanted} is not in {sent:?}");
    }
    // Back does nothing yet, so the keyboard passes it over.
    assert!(!has("Back"));
    send(&mut viewer, Message::ToggleMoreMenu);
    let sent = reached(&viewer, Part::Over);
    assert!(sent.iter().any(|own| matches!(own, Message::Print)));
    send(&mut viewer, Message::ToggleSettings);
    let sent = reached(&viewer, Part::Over);
    let pages = sent
        .iter()
        .filter(|own| matches!(own, Message::ShowSettings(_)));
    assert_eq!(pages.count(), 5);
    assert!(
        sent.iter()
            .any(|own| matches!(own, Message::SystemTitleBar(true)))
    );
}

/// What can be clicked is at least 24 pixels high and wide, or has that much room for itself, with the
/// smallest letters and controls and in the narrowest window as well.
#[test]
fn everything_is_large_enough_to_be_hit() {
    use crate::prefs::ControlSize;
    use crate::style::LEAST;

    let mut found = 0;
    let mut small = Vec::new();
    let sizes = [(ControlSize::Small, 11.0), (ControlSize::Medium, 14.0)];
    for (size, text) in sizes {
        for width in [400.0, 1300.0] {
            let mut screen = Screen::new(iced::Size::new(width, 900.0));
            let mut look = |viewer: &mut Viewer, name: &str| {
                // The pages get what the rest leaves.
                let area = viewer.pages_area(900.0);
                let side = |length: f32| length as u32;
                let bounds = frakreader_model::PixelSize {
                    width: side(area.width - crate::scroll_bar::WIDTH),
                    height: side(area.height),
                };
                send(viewer, Message::Bounds(bounds));
                let mut view = viewer.view();
                for at in screen.clicked(&mut view) {
                    found += 1;
                    if at.width + 0.1 < LEAST || at.height + 0.1 < LEAST {
                        small.push(format!("{name}, {width} wide, {size:?}: {at:?}"));
                    }
                }
            };
            let mut viewer = with(index());
            (viewer.window_width, viewer.window_height) = (width, 900.0);
            (viewer.prefs.size, viewer.prefs.text_size) = (size, text);
            look(&mut viewer, "toolbar");
            send(&mut viewer, Message::ToggleSidebar);
            look(&mut viewer, "sidebar");
            let items = outlined().tab().outline.as_ref().unwrap().items().to_vec();
            let id = viewer.tab().id;
            viewer.heard_of_outline(id, &items);
            look(&mut viewer, "outline");
            send(&mut viewer, Message::InMenu(InMenu::Open(Of::Entry(0))));
            look(&mut viewer, "menu of an entry");
            send(&mut viewer, Message::Escape);
            send(&mut viewer, Message::ToggleSidebar);
            list(&mut viewer, 0);
            key(&mut viewer, Named::ArrowRight);
            look(&mut viewer, "box and needs");
            letter(&mut viewer, "g");
            look(&mut viewer, "graph");
            letter(&mut viewer, "g");
            send(&mut viewer, Message::NeedsAsGraph(true));
            look(&mut viewer, "graph in the panel");
            send(&mut viewer, Message::NeedsAsGraph(false));
            letter(&mut viewer, "u");
            look(&mut viewer, "usages");
            send(&mut viewer, Message::ShowInPanel(Kind::Highlights));
            look(&mut viewer, "highlights");
            send(&mut viewer, Message::ShowCorrections);
            look(&mut viewer, "corrections");
            send(&mut viewer, Message::OpenSearch);
            look(&mut viewer, "search");
            for message in [Message::ToggleReadingMenu, Message::ToggleMoreMenu] {
                send(&mut viewer, message);
                look(&mut viewer, "menu");
            }
            for page in [Page::Appearance, Page::Reading, Page::Previews] {
                send(&mut viewer, Message::ShowSettings(page));
                look(&mut viewer, "settings");
            }
        }
    }
    assert!(found > 1000, "only {found} were seen");
    small.sort();
    small.dedup();
    assert!(
        small.is_empty(),
        "{} of {found}:\n{}",
        small.len(),
        small.join("\n")
    );
}

/// The one that was opened last is seen, and the other one comes back with the room.
#[test]
fn in_a_narrow_window_one_side_gives_way_to_the_other() {
    let mut viewer = viewer(3, None);
    viewer.window_width = 400.0;
    let seen = |viewer: &Viewer| {
        let (sidebar, panel) = viewer.side_widths();
        (sidebar > 0.0, panel > 0.0)
    };
    key(&mut viewer, Named::F8);
    assert_eq!(seen(&viewer), (false, true));
    key(&mut viewer, Named::F9);
    assert_eq!(seen(&viewer), (true, false));
    key(&mut viewer, Named::F8);
    assert_eq!(seen(&viewer), (false, true));
    // The sidebar was not closed, so it is there again without the panel, and in a wide window.
    viewer.window_width = 1300.0;
    assert_eq!(seen(&viewer), (true, true));
    viewer.window_width = 400.0;
    key(&mut viewer, Named::F8);
    assert_eq!(seen(&viewer), (true, false));
    key(&mut viewer, Named::F9);
    assert_eq!(seen(&viewer), (false, false));
    for width in 400..1400 {
        viewer.window_width = width as f32;
        (viewer.sidebar.shown, viewer.panel.shown) = (true, true);
        let (sidebar, panel) = viewer.side_widths();
        assert!(sidebar == 0.0 || sidebar >= 120.0, "{width}: {sidebar}");
        assert!(panel >= 180.0, "{width}: {panel}");
        assert!(sidebar + panel <= width as f32 - 200.0);
    }
}

#[test]
fn steps_in_a_list_end_at_its_ends() {
    let step = |key, row| row_step(&keyboard::Key::Named(key), row, 25);
    assert_eq!(step(Named::ArrowDown, 24), Some(25));
    assert_eq!(step(Named::ArrowDown, 25), Some(25));
    assert_eq!(
        (step(Named::ArrowUp, 3), step(Named::ArrowUp, 0)),
        (Some(2), Some(0))
    );
    assert_eq!(
        (step(Named::PageDown, 3), step(Named::PageDown, 20)),
        (Some(13), Some(25))
    );
    assert_eq!(
        (step(Named::PageUp, 13), step(Named::PageUp, 4)),
        (Some(3), Some(0))
    );
    assert_eq!(
        (step(Named::Home, 9), step(Named::End, 9)),
        (Some(0), Some(25))
    );
    assert_eq!(step(Named::Delete, 9), None);
}

/// Keys that mean something in one list do nothing in another, and never move the pages.
#[test]
fn keys_of_other_lists_do_nothing() {
    let mut viewer = outlined();
    let spot = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().y();
    let before = spot(&viewer);
    letter(&mut viewer, "1");
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(viewer.row_at(Part::Sidebar), Some(1));
    send(&mut viewer, Message::ShowInSidebar(sidebar::Kind::Pages));
    key(&mut viewer, Named::Tab);
    key(&mut viewer, Named::ArrowDown);
    assert_eq!(
        viewer.row_at(Part::Sidebar),
        Some(3),
        "the page that is read"
    );
    for named in [Named::ArrowLeft, Named::ArrowRight, Named::Delete] {
        key(&mut viewer, named);
        assert_eq!(viewer.row_at(Part::Sidebar), Some(3));
    }
    assert_eq!(viewer.count_rows(List::Outline), 4, "nothing was folded");
    assert_eq!(spot(&viewer), before);
}

/// Coming back, the keyboard is at the row where it was. The outline begins with what is read.
#[test]
fn a_list_remembers_the_row_and_the_outline_follows_the_reader() {
    let mut viewer = outlined();
    key(&mut viewer, Named::End);
    send(&mut viewer, Message::Escape);
    viewer.go_to(10);
    key(&mut viewer, Named::F6);
    assert_eq!(
        viewer.row_at(Part::Sidebar),
        Some(2),
        "the part that begins on page 9"
    );

    let mut viewer = with(index());
    viewer.window_width = 1300.0;
    list(&mut viewer, 0);
    key(&mut viewer, Named::ArrowDown);
    key(&mut viewer, Named::ArrowDown);
    let cursor = |viewer: &Viewer| viewer.tab().needs.as_ref().unwrap().cursor;
    assert_eq!(cursor(&viewer), Some(2));
    press(&mut viewer, Named::ArrowUp, Modifiers::SHIFT);
    assert_eq!(cursor(&viewer), Some(2), "that is no step in this list");
    let before = page(&viewer);
    key(&mut viewer, Named::Space);
    assert_eq!(
        page(&viewer),
        9,
        "from {before}: the paper is in the bibliography"
    );
}

#[test]
fn a_menu_beside_a_button_covers_the_rest_as_well() {
    let mut viewer = with(index());
    viewer.window_width = 1300.0;
    list(&mut viewer, 0);
    letter(&mut viewer, "c");
    assert!(viewer.menu.is_some());
    // It has keys of its own, so nothing in it is reached with Tab.
    assert_eq!(
        (viewer.keyboard_at(), viewer.covering()),
        (Part::Over, None)
    );
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.keyboard_at(), Part::Panel);
}
