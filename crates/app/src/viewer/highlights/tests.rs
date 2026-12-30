//! Highlights in the viewer, without a window. The rules for joining and cutting are tested
//! in `frakreader-analysis`, and what is kept of a paper in `highlights.rs`.

use frakreader_render::Fit;
use frakreader_store::{Lost, Words};
use iced::keyboard;

use super::super::tests::{on, open, press_key, send, split, viewer};
use super::*;
use crate::look::Reading;
use crate::panel::Kind;
use crate::saver::Saved;
use crate::selection;
use crate::split::Side;
use crate::style::INKS;

const HASH: FileHash = FileHash([7; 32]);
const YELLOW: Rgb = INKS[0].on_white;
const PINK: Rgb = INKS[3].on_white;
const LINES: [&str; 2] = ["some words here", "and more below"];

/// A paper whose pages 3 to 5 have two lines of text, and nothing highlighted.
fn with_text() -> Viewer {
    let mut viewer = viewer(3, None);
    for page in 3..6 {
        read(&mut viewer, page);
        viewer.active_book().read(page, Vec::new());
    }
    viewer
}

fn layer() -> TextLayer {
    TextLayer::new(selection::tests::page(&LINES))
}

fn read(viewer: &mut Viewer, page: usize) {
    viewer.tab_mut().set_text(page, layer());
}

/// Goes to a page, whose text is read again if it was dropped meanwhile.
fn go_to(viewer: &mut Viewer, page: usize) {
    viewer.go_to(page);
    read(viewer, page);
}

/// Where a letter is in the window.
fn letter(viewer: &Viewer, page: usize, column: f32, row: f32) -> (f64, f64) {
    let (left, top) = (50.0 + 5.0 * column, 100.0 + 12.0 * row);
    let part = Rect {
        left,
        top,
        right: left + 5.0,
        bottom: top + 9.0,
    };
    let view = viewer.tab().view.as_ref().unwrap();
    let place = view.place_of(page, &part).expect("it is in view");
    (place.left + 0.2, place.top + place.height / 2.0)
}

/// From the start of one letter to that of another one: page, column and row.
fn select(viewer: &mut Viewer, from: (usize, f32, f32), to: (usize, f32, f32)) {
    let from = letter(viewer, from.0, from.1, from.2);
    let to = letter(viewer, to.0, to.1, to.2);
    let start = Message::SelectFrom {
        at: from,
        clicks: 1,
        extend: false,
    };
    send(viewer, start);
    send(viewer, Message::SelectTo(to));
    send(viewer, Message::SelectEnd);
}

fn click(viewer: &mut Viewer, page: usize, column: f32, row: f32) {
    let at = letter(viewer, page, column, row);
    let start = Message::SelectFrom {
        at,
        clicks: 1,
        extend: false,
    };
    send(viewer, start);
    send(viewer, Message::SelectEnd);
}

fn press(viewer: &mut Viewer, key: &str, modifiers: keyboard::Modifiers) {
    press_key(viewer, keyboard::Key::Character(key.into()), modifiers);
}

/// The words that are highlighted on the pages with text, and their colours.
fn words(viewer: &Viewer) -> Vec<(usize, String, Rgb)> {
    let book = viewer.book(viewer.tab()).unwrap();
    let marks = (3..6).flat_map(|page| {
        let marks = book.on_page(page).iter();
        marks.map(move |mark| {
            let words = mark.words.clone().unwrap_or_default();
            (page, words.text, mark.highlight.colour)
        })
    });
    marks.collect()
}

fn is(page: usize, text: &str, colour: Rgb) -> (usize, String, Rgb) {
    (page, text.into(), colour)
}

#[test]
fn a_colour_highlights_what_is_selected_and_ends_the_selection() {
    let mut viewer = with_text();
    assert_eq!(viewer.bar_at(), None);
    select(&mut viewer, (3, 5.0, 0.0), (3, 10.0, 0.0));
    assert!(viewer.bar_at().is_some());
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    // It is there at once, for the next frame.
    assert_eq!(words(&viewer), [is(3, "words", PINK)]);
    let inked = viewer.inked_in_view(viewer.tab());
    assert_eq!(inked.len(), 1);
    assert_eq!(inked[0].1, style::highlight(PINK, Reading::Light));
    assert!(viewer.tab().selection.is_none());
    assert_eq!(viewer.bar_at(), None);
    // The key takes the same colour.
    go_to(&mut viewer, 4);
    select(&mut viewer, (4, 0.0, 1.0), (4, 3.0, 1.0));
    press(&mut viewer, "h", keyboard::Modifiers::empty());
    assert_eq!(words(&viewer), [is(3, "words", PINK), is(4, "and", PINK)]);
    // With nothing selected it does nothing.
    press(&mut viewer, "h", keyboard::Modifiers::empty());
    assert_eq!(words(&viewer).len(), 2);
}

/// Somebody who only wants to copy must not be disturbed.
#[test]
fn the_bar_never_covers_the_selection_and_goes_with_it() {
    let mut viewer = with_text();
    for (from, to) in [
        ((3, 5.0, 0.0), (3, 10.0, 0.0)),
        ((3, 0.0, 0.0), (3, 14.0, 1.0)),
        ((3, 14.0, 1.0), (3, 0.0, 0.0)),
    ] {
        select(&mut viewer, from, to);
        let bar = viewer.bar_bounds().expect("there is room");
        let corner = viewer.corner_of(viewer.active);
        for place in viewer.tab().selection_in_view() {
            let at = corner + Vector::new(place.left as f32, place.top as f32);
            let size = Size::new(place.width as f32, place.height as f32);
            assert!(bar.intersection(&Rectangle::new(at, size)).is_none());
        }
        // Not while it is still being made.
        send(&mut viewer, Message::SelectTo((200.0, 200.0)));
        assert_eq!(viewer.bar_at(), None);
        send(&mut viewer, Message::SelectEnd);
    }
    select(&mut viewer, (3, 5.0, 0.0), (3, 10.0, 0.0));
    press(&mut viewer, "c", keyboard::Modifiers::CTRL);
    assert!(viewer.tab().selection.is_some() && viewer.bar_at().is_some());
    // Out of view it is out of the way.
    send(&mut viewer, Message::ScrollTo(0.0));
    assert_eq!(viewer.bar_at(), None);
    go_to(&mut viewer, 3);
    assert!(viewer.bar_at().is_some());
    send(&mut viewer, Message::Escape);
    assert!(viewer.tab().selection.is_none() && viewer.bar_at().is_none());
    // The text fills the space for the pages: there is no room beside it.
    select(&mut viewer, (3, 0.0, 0.0), (3, 14.0, 1.0));
    viewer.pane.bounds.height = 40;
    assert_eq!(viewer.bar_at(), None);
}

#[test]
fn a_click_on_a_highlight_opens_the_bar_for_it() {
    let mut viewer = with_text();
    select(&mut viewer, (3, 0.0, 0.0), (3, 10.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    click(&mut viewer, 3, 12.0, 0.0);
    assert_eq!(viewer.pane.picked, None, "beside it");
    click(&mut viewer, 3, 6.0, 0.0);
    assert_eq!(viewer.pane.picked, Some((3, 0)));
    assert!(viewer.bar_at().is_some());
    send(&mut viewer, Message::InBar(InBar::Colour(YELLOW)));
    assert_eq!(words(&viewer), [is(3, "some words", YELLOW)]);
    assert_eq!(viewer.bar_at(), None);
    click(&mut viewer, 3, 6.0, 0.0);
    send(&mut viewer, Message::Escape);
    assert_eq!(viewer.pane.picked, None);
    // Dragging from it selects text.
    select(&mut viewer, (3, 6.0, 0.0), (3, 10.0, 0.0));
    assert_eq!(viewer.pane.picked, None);
    assert!(viewer.tab().selection.is_some());
    click(&mut viewer, 3, 6.0, 0.0);
    send(&mut viewer, Message::InBar(InBar::Remove));
    assert_eq!(words(&viewer), []);
}

#[test]
fn over_a_page_break_it_is_one_highlight() {
    let mut viewer = with_text();
    // So that both pages are in view.
    send(&mut viewer, Message::Fit(Fit::Page));
    send(&mut viewer, Message::ZoomBy(0.4, (0.0, 0.0)));
    select(&mut viewer, (3, 9.0, 1.0), (4, 4.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    let both = |colour| [is(3, "below", colour), is(4, "some", colour)];
    assert_eq!(words(&viewer), both(PINK));
    click(&mut viewer, 4, 1.0, 0.0);
    send(&mut viewer, Message::InBar(InBar::Colour(YELLOW)));
    assert_eq!(words(&viewer), both(YELLOW));
    send(&mut viewer, Message::Undo(false));
    assert_eq!(words(&viewer), both(PINK), "in one step");
    click(&mut viewer, 3, 10.0, 1.0);
    send(&mut viewer, Message::InBar(InBar::Remove));
    assert_eq!(words(&viewer), []);
}

#[test]
fn a_long_selection_waits_for_its_pages() {
    let mut viewer = viewer(3, None);
    read(&mut viewer, 3);
    viewer.active_book().read(3, Vec::new());
    let at = letter(&viewer, 3, 5.0, 0.0);
    let start = Message::SelectFrom {
        at,
        clicks: 1,
        extend: false,
    };
    send(&mut viewer, start);
    let mut selection = viewer.tab().selection.unwrap();
    selection.extend(&layer(), 9, frakreader_model::Point { x: 66.0, y: 104.0 });
    viewer.tab_mut().selection = Some(selection);
    viewer.highlight(YELLOW);
    let making = viewer.pane.making.as_ref().unwrap();
    assert_eq!(making.missing().collect::<Vec<_>>(), [4, 5, 6, 7, 8, 9]);
    let wants = viewer.wants_of_making(viewer.tab(), &viewer.pane);
    assert_eq!(wants[..2], [Want::Highlights(4), Want::Text(4)]);
    assert!(viewer.book(viewer.tab()).unwrap().on_page(3).is_empty());
    for page in 4..10 {
        let id = viewer.tab().id;
        let book = viewer.books.get_mut(&id).unwrap();
        // The text alone is not enough: there could be others on the page.
        let making = viewer.pane.making.as_mut().unwrap();
        making.add(page, &layer(), book);
        assert!(making.missing().any(|missing| missing == page));
        book.read(page, Vec::new());
        making.add(page, &layer(), book);
    }
    viewer.finish_making();
    assert!(viewer.pane.making.is_none());
    let book = viewer.book(viewer.tab()).unwrap();
    assert!((3..10).all(|page| book.on_page(page).len() == 1));
    send(&mut viewer, Message::Undo(false));
    let book = viewer.book(viewer.tab()).unwrap();
    assert!((3..10).all(|page| book.on_page(page).is_empty()));
}

#[test]
fn two_tabs_with_the_same_paper_share_them_also_from_two_files() {
    let mut viewer = with_text();
    send(&mut viewer, Message::SplitTwice);
    select(&mut viewer, (3, 0.0, 0.0), (3, 4.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    let count = |viewer: &Viewer| -> Vec<usize> {
        let tabs = viewer.tabs.iter();
        let count = |tab| viewer.book(tab).map_or(0, |book| book.list(None).len());
        tabs.map(count).collect()
    };
    assert_eq!(count(&viewer), [1, 1]);
    // A copy of the file is opened, and it is found out that it is the same paper.
    let known = |id| {
        let highlights = Highlights::default();
        Message::Saved(Saved::Place(
            DocumentId(id),
            HASH,
            None,
            Vec::new(),
            highlights,
            Vec::new(),
            None,
        ))
    };
    send(&mut viewer, known(1));
    send(&mut viewer, Message::OpenFile("/papers/copy.pdf".into()));
    let copy = viewer.tab().id.0;
    open(&mut viewer, copy);
    assert_eq!(count(&viewer), [1, 1, 0]);
    send(&mut viewer, known(copy));
    assert_eq!(count(&viewer), [1, 1, 1]);
    // Undone in one, it is undone in all.
    send(&mut viewer, Message::Undo(false));
    assert_eq!(count(&viewer), [0, 0, 0]);
}

#[test]
fn each_side_of_a_split_view_has_its_own_paper() {
    let mut viewer = split();
    let ids: Vec<DocumentId> = viewer.tabs.iter().map(|tab| tab.id).collect();
    let page = viewer.tab().view.as_ref().unwrap().current_page();
    read(&mut viewer, page);
    viewer.active_book().read(page, Vec::new());
    select(&mut viewer, (page, 0.0, 0.0), (page, 4.0, 0.0));
    let bar = viewer.bar_bounds().expect("there is room");
    let corner = viewer.corner_of(viewer.active);
    let width = viewer.pane.bounds.width as f32;
    assert!(bar.x >= corner.x && bar.x + bar.width <= corner.x + width);
    let side = if viewer.split().unwrap().0 == viewer.active {
        Side::First
    } else {
        Side::Second
    };
    on(&mut viewer, side, Message::InBar(InBar::Colour(PINK)));
    let count = |id| viewer.books.get(id).map_or(0, |book| book.list(None).len());
    let mine = viewer.tab().id;
    for id in &ids {
        assert_eq!(count(id), usize::from(*id == mine));
    }
}

fn lost(text: &str, before: &str, after: &str, in_file: bool) -> Lost {
    Lost {
        page: 8,
        colour: PINK,
        in_file,
        note: Some("mine".into()),
        words: Some(Words {
            text: text.into(),
            before: before.into(),
            after: after.into(),
        }),
    }
}

/// Lets the render thread answer everything for the search for lost ones.
fn answer_for_lost(viewer: &mut Viewer) {
    let id = viewer.tab().id;
    for page in 0..30 {
        viewer.active_book().read(page, Vec::new());
    }
    let shared = |pages: Vec<(usize, String)>| Arc::new(Mutex::new(pages));
    let texts = (3..6).map(|page| {
        (
            page,
            if page == 4 {
                layer().searchable()
            } else {
                String::new()
            },
        )
    });
    let texts = super::super::lost::Read::Texts(shared(texts.collect()));
    let _ = viewer.look_on_for_lost();
    send(viewer, Message::Lost(id, texts));
    let layers = Arc::new(Mutex::new(vec![(4, layer())]));
    send(
        viewer,
        Message::Lost(id, super::super::lost::Read::Layers(layers)),
    );
}

#[test]
fn those_of_an_earlier_version_are_found_again_or_listed_as_missing() {
    let mut viewer = viewer(3, None);
    let highlights = Highlights {
        lost: vec![
            lost("words", "some", "here and more below", false),
            lost("theorem", "this", "is false", false),
        ],
        ..Highlights::default()
    };
    let known = Saved::Place(
        DocumentId(1),
        HASH,
        None,
        Vec::new(),
        highlights,
        Vec::new(),
        None,
    );
    send(&mut viewer, Message::Saved(known));
    answer_for_lost(&mut viewer);
    let book = viewer.book(viewer.tab()).unwrap();
    assert_eq!(book.on_page(4).len(), 1);
    assert_eq!(book.on_page(4)[0].highlight.note, "mine");
    assert_eq!(words(&viewer), [is(4, "words", PINK)]);
    let book = viewer.book(viewer.tab()).unwrap();
    assert_eq!(book.lost().len(), 1);
    assert_eq!(viewer.rows(), [Ok((4, 0)), Err(0)]);
    assert!(!viewer.looks_for_lost(viewer.tab().id), "once is enough");
    // Until the user has seen it.
    send(&mut viewer, Message::InList(InList::Forget(1)));
    assert_eq!(viewer.rows(), [Ok((4, 0))]);
}

#[test]
fn the_list_jumps_removes_and_shows_one_colour() {
    let mut viewer = with_text();
    select(&mut viewer, (3, 0.0, 0.0), (3, 4.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    go_to(&mut viewer, 5);
    select(&mut viewer, (5, 0.0, 1.0), (5, 3.0, 1.0));
    send(&mut viewer, Message::InBar(InBar::Colour(YELLOW)));
    let press_f8 = |viewer: &mut Viewer| {
        let key = keyboard::Key::Named(keyboard::key::Named::F8);
        press_key(viewer, key, keyboard::Modifiers::SHIFT);
    };
    press_f8(&mut viewer);
    assert!(viewer.panel.shown && viewer.panel.kind == Kind::Highlights);
    assert_eq!(viewer.rows(), [Ok((3, 0)), Ok((5, 0))]);
    send(&mut viewer, Message::InList(InList::Only(Some(YELLOW))));
    assert_eq!(viewer.rows(), [Ok((5, 0))]);
    send(&mut viewer, Message::InList(InList::Only(None)));
    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    let before = page(&viewer);
    send(&mut viewer, Message::InList(InList::Go(3, 0)));
    assert_eq!(page(&viewer), 3);
    send(&mut viewer, Message::Back);
    assert_eq!(page(&viewer), before);
    send(&mut viewer, Message::InList(InList::Remove(3, 0)));
    assert_eq!(viewer.rows(), [Ok((5, 0))]);
    // Gone a moment ago.
    send(&mut viewer, Message::InList(InList::Go(3, 0)));
    send(&mut viewer, Message::InList(InList::Remove(3, 0)));
    assert_eq!(page(&viewer), before);
    press_f8(&mut viewer);
    assert!(viewer.panel.kind == Kind::Usages);
    press_f8(&mut viewer);
    assert!(viewer.panel.kind == Kind::Needs);
    press_f8(&mut viewer);
    assert!(viewer.panel.kind == Kind::Corrections);
    press_f8(&mut viewer);
    assert!(viewer.panel.kind == Kind::Pinned);
}

#[test]
fn a_changed_paper_begins_without_highlights() {
    let mut viewer = with_text();
    select(&mut viewer, (3, 0.0, 0.0), (3, 4.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    let known = Saved::Place(
        DocumentId(1),
        HASH,
        None,
        Vec::new(),
        Highlights::default(),
        Vec::new(),
        None,
    );
    send(&mut viewer, Message::Saved(known));
    assert_eq!(viewer.book(viewer.tab()).unwrap().list(None).len(), 1);
    viewer.tab_mut().load = Load::Opening;
    let opened = frakreader_render::Opened {
        pages: 30,
        first_page: frakreader_model::Size {
            width: 595.0,
            height: 842.0,
        },
        file: Some(frakreader_model::FileStamp {
            bytes: 99,
            modified: 0,
        }),
        writable: frakreader_pdf::Writable::Yes,
    };
    send(&mut viewer, Message::Opened(DocumentId(1), Ok(opened)));
    assert!(viewer.book(viewer.tab()).unwrap().list(None).is_empty());
}

#[test]
fn the_list_is_used_without_the_mouse() {
    let mut viewer = with_text();
    viewer.window_width = 1300.0;
    select(&mut viewer, (3, 0.0, 0.0), (3, 4.0, 0.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    go_to(&mut viewer, 5);
    select(&mut viewer, (5, 0.0, 1.0), (5, 3.0, 1.0));
    send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    send(&mut viewer, Message::TogglePanel);
    send(&mut viewer, Message::ShowInPanel(Kind::Highlights));
    let named = |viewer: &mut Viewer, key| {
        press_key(
            viewer,
            keyboard::Key::Named(key),
            keyboard::Modifiers::default(),
        );
    };
    use keyboard::key::Named;
    named(&mut viewer, Named::F6);
    named(&mut viewer, Named::Enter);
    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    assert_eq!(page(&viewer), 3);
    named(&mut viewer, Named::ArrowDown);
    press(&mut viewer, "1", keyboard::Modifiers::default());
    let colours = |viewer: &Viewer| {
        words(viewer)
            .into_iter()
            .map(|own| own.2)
            .collect::<Vec<_>>()
    };
    assert_eq!(colours(&viewer), [PINK, YELLOW]);
    // There is no sixth colour, and the pages stay as they are.
    press(&mut viewer, "6", keyboard::Modifiers::default());
    assert_eq!(colours(&viewer), [PINK, YELLOW]);
    named(&mut viewer, Named::Home);
    named(&mut viewer, Named::Delete);
    assert_eq!(viewer.rows(), [Ok((5, 0))]);
}

/// Of a long list as much is scrolled as the row with the keyboard needs.
#[test]
fn the_row_with_the_keyboard_comes_into_view() {
    use keyboard::key::Named;
    let mut viewer = with_text();
    viewer.window_width = 1300.0;
    for page in 3..23 {
        go_to(&mut viewer, page);
        viewer.active_book().read(page, Vec::new());
        select(&mut viewer, (page, 0.0, 0.0), (page, 4.0, 0.0));
        send(&mut viewer, Message::InBar(InBar::Colour(PINK)));
    }
    send(&mut viewer, Message::TogglePanel);
    send(&mut viewer, Message::ShowInPanel(Kind::Highlights));
    let named = |viewer: &mut Viewer, key| {
        press_key(
            viewer,
            keyboard::Key::Named(key),
            keyboard::Modifiers::default(),
        );
    };
    named(&mut viewer, Named::F6);
    let style = viewer.style();
    let (each, height) = (
        highlight_list::row_height(&style),
        viewer.rows_height(&style),
    );
    let fits = (height / each) as usize;
    assert!(fits < 19, "or this says nothing: {fits}");
    assert_eq!(viewer.count_listed(), 20);
    for _ in 1..fits {
        named(&mut viewer, Named::ArrowDown);
    }
    assert_eq!(viewer.tab().list_offset, 0.0, "all these are in view");
    named(&mut viewer, Named::ArrowDown);
    let offset = viewer.tab().list_offset;
    assert!(
        (offset - ((fits + 1) as f32 * each - height)).abs() < 0.1,
        "{offset}"
    );
    named(&mut viewer, Named::Home);
    assert_eq!(viewer.tab().list_offset, 0.0);
}
