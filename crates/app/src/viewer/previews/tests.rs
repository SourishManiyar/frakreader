//! The rules of previews in the viewer, without a window. Text and tiles are handed to it as
//! the render thread would. That one is never asked for results here: it has only errors.

use frakreader_analysis::TextLayer;
use frakreader_model::{
    Aim, Char, Destination, Image, Index, Link, Mention, PageText, PixelFormat, PixelSize, Place,
    Point as PagePoint, Rect, Source, Thing, ThingKind, WebAddress,
};
use frakreader_render::DocumentId;
use iced::{Point as WindowPoint, keyboard};

use super::super::tests::{on, open, press, send, split, to_other_side, viewer};
use super::*;
use crate::page::Picture;
use crate::preview::rules::DELAY;

const DOCUMENT: DocumentId = DocumentId(1);

/// Lines of text, 12 points apart, the first word of some in bold: (left, top, bold, text).
fn text(lines: &[(f32, f32, bool, &str)]) -> TextLayer {
    let mut chars = Vec::new();
    for (left, top, bold, line) in lines {
        let mut is_bold = *bold;
        for (i, value) in line.chars().enumerate() {
            let left = left + 5.0 * i as f32;
            let empty = value == ' ';
            chars.push(Char {
                value,
                font: u16::from(is_bold),
                size: 10.0,
                bounds: Rect {
                    left,
                    top: *top,
                    right: if empty { left } else { left + 5.0 },
                    bottom: if empty { *top } else { top + 9.0 },
                },
            });
            // The heading ends with its number.
            is_bold &= value != '.';
        }
    }
    TextLayer::new(PageText {
        squares: Vec::new(),
        fonts: vec!["CMR10".into(), "CMBX10".into()],
        chars,
    })
}

/// A theorem of two lines at 300 points, text above it and a proof below it.
pub fn theorem(number: usize) -> TextLayer {
    let heading = format!("Theorem {number}. Every page of a paper has a number at its foot, and");
    text(&[
        (
            80.0,
            200.0,
            false,
            "Some text that is not part of the theorem, but above of it here",
        ),
        (
            80.0,
            212.0,
            false,
            "and it goes on for a second line, so that the usual space is set",
        ),
        (80.0, 300.0, true, &heading),
        (80.0, 312.0, false, "no two of these are the same."),
        (
            80.0,
            334.0,
            false,
            "Proof. Count them from the first one to the last, and write down",
        ),
        (
            80.0,
            346.0,
            false,
            "each of the numbers as you go along, until there are none left.",
        ),
    ])
}

fn link(left: f32, top: f32, right: f32, page: usize) -> Link {
    Link {
        bounds: Rect {
            left,
            top,
            right,
            bottom: top + 10.0,
        },
        target: Target::Page(Destination {
            page,
            point: Some(PagePoint { x: 79.0, y: 296.0 }),
            zoom: None,
        }),
    }
}

/// On page 3: a link, one over two lines, one to a page without text, and one to the web.
pub fn with_links() -> Viewer {
    let mut viewer = viewer(3, None);
    prepare(&mut viewer);
    viewer
}

pub fn prepare(viewer: &mut Viewer) {
    let web = Link {
        target: Target::Web(WebAddress::new("https://a.org").unwrap()),
        ..link(80.0, 200.0, 120.0, 0)
    };
    let links = vec![
        link(100.0, 100.0, 140.0, 20),
        link(400.0, 100.0, 500.0, 21),
        link(80.0, 112.0, 110.0, 21),
        link(300.0, 150.0, 340.0, 22),
        web,
    ];
    let tab = viewer.tab_mut();
    tab.set_links(3, links);
    // Known, as the app would ask for it at once.
    for page in 2..6 {
        tab.set_text(page, text(&[(80.0, 90.0, false, "Text")]));
    }
}

fn id(index: usize) -> LinkId {
    LinkId {
        document: DOCUMENT,
        origin: crate::page::Origin::Document,
        page: 3,
        index,
    }
}

fn hover(viewer: &mut Viewer, link: Option<usize>) {
    send(viewer, Message::Hover(link.map(id)));
}

/// An index of links that lead too high. One mention, on the first page, is of a theorem at
/// this height.
pub fn index_with(mention: &Rect, page: usize, top: f32) -> Index {
    let place = |page, area| Place {
        page,
        column: 0,
        area,
    };
    let start = Rect {
        left: 80.0,
        top,
        right: 300.0,
        bottom: top + 10.0,
    };
    let start = place(page, start);
    Index {
        outline: Vec::new(),
        things: vec![Thing {
            kind: ThingKind::Result,
            name: "Theorem".into(),
            label: "1".into(),
            title: String::new(),
            start,
            free: f32::INFINITY,
            end: start,
            also: Vec::new(),
            inside: None,
        }],
        entries: Vec::new(),
        mentions: vec![Mention {
            places: vec![place(0, *mention)],
            text: "Theorem 1".into(),
            part: String::new(),
            aim: Some(Aim::Thing(0)),
            confidence: 100,
            source: Source::Link,
            sentence: String::new(),
            at: 0..0,
        }],
        proofs: Vec::new(),
        high_links: true,
        has_text: true,
        notes: Vec::new(),
        by_hand: Default::default(),
    }
}

pub fn right_click(viewer: &mut Viewer, link: usize) {
    send(viewer, Message::OpenBox(id(link)));
    send(viewer, Message::Pressed(mouse::Button::Right));
}

/// Answers what the active side asks for, until it asks for nothing more. A page has the
/// theorem with its number.
pub fn answer(viewer: &mut Viewer) {
    answer_with(viewer, theorem);
}

/// The same with other text on the pages.
fn answer_with(viewer: &mut Viewer, text_of: impl Fn(usize) -> TextLayer) {
    for _ in 0..20 {
        let needed = viewer.pane.needed.clone();
        let id = viewer.tab().id;
        let missing = |tile: &Tile| viewer.cache.get(id, tile).is_none();
        let tiles: Vec<Tile> = needed.tiles.iter().copied().filter(missing).collect();
        if needed.texts.is_empty() && needed.links.is_empty() && tiles.is_empty() {
            return;
        }
        for page in needed.texts {
            viewer.tab_mut().set_text(page, text_of(page));
        }
        for page in needed.links {
            viewer.tab_mut().set_links(page, Vec::new());
        }
        for tile in tiles {
            let area = tile.with_border();
            let image = Image {
                width: area.width,
                height: area.height,
                format: PixelFormat::Grey,
                pixels: Vec::new(),
            };
            let picture = Arc::new(Picture::new(&tile, image));
            viewer.cache.insert(id, tile, picture, PixelFormat::Grey);
        }
        send(viewer, Message::PreviewDue);
    }
    panic!("it never has enough: {:?}", viewer.pane.needed);
}

/// The delay is over.
fn wait(viewer: &mut Viewer) {
    std::thread::sleep(DELAY + Duration::from_millis(5));
    send(viewer, Message::PreviewDue);
}

/// The title of the hover preview, if one is open.
fn hovering(viewer: &Viewer) -> Option<String> {
    let card = viewer.hover_card(viewer.active, &viewer.pane)?;
    Some(card.title)
}

/// The title of the box, if one is open.
pub fn boxed(viewer: &Viewer) -> Option<String> {
    Some(viewer.popup_card(viewer.active)?.title)
}

pub fn some(title: &str) -> Option<String> {
    Some(title.into())
}

#[test]
fn a_right_click_that_does_nothing_else_closes_the_box() {
    use iced::event::Status;

    let press = |status| super::super::pressed(mouse::Button::Right, status);
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    send(&mut viewer, press(Status::Captured));
    assert_eq!(boxed(&viewer), some("Theorem 20"), "it opened just now");
    send(&mut viewer, press(Status::Ignored));
    assert_eq!(boxed(&viewer), None);
    // Only that button.
    right_click(&mut viewer, 0);
    let left = super::super::pressed(mouse::Button::Left, Status::Ignored);
    send(&mut viewer, left);
    assert!(boxed(&viewer).is_some());
}

/// A link to the web has nothing to show.
#[test]
fn a_right_click_on_a_link_without_a_preview_closes_the_box() {
    let mut viewer = with_links();
    right_click(&mut viewer, 4);
    assert_eq!(boxed(&viewer), None);
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    assert!(boxed(&viewer).is_some());
    right_click(&mut viewer, 4);
    assert_eq!(boxed(&viewer), None);
    // Also on one in the box itself.
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    assert!(boxed(&viewer).is_some());
    send(&mut viewer, Message::InBox(InBox::Show(id(4))));
    assert_eq!(boxed(&viewer), None);
}

#[test]
fn both_sides_of_a_split_view_close_their_boxes() {
    let mut viewer = split();
    for tab in &mut viewer.tabs {
        tab.set_links(3, vec![link(100.0, 100.0, 140.0, 20)]);
    }
    for (index, side) in [(1, Side::First), (2, Side::Second)] {
        let link = LinkId {
            document: viewer.tabs[index].id,
            ..id(0)
        };
        on(&mut viewer, side, Message::GoToPage(3));
        on(&mut viewer, side, Message::OpenBox(link));
    }
    let open = |viewer: &Viewer| viewer.tabs.iter().filter(|tab| tab.popup.is_some()).count();
    assert_eq!(open(&viewer), 2);
    send(&mut viewer, Message::RightBeside);
    assert_eq!(open(&viewer), 0);
}

#[test]
fn a_preview_is_prepared_at_once_and_shown_after_the_delay() {
    let mut viewer = with_links();
    hover(&mut viewer, Some(0));
    assert_eq!(viewer.pane.needed.texts, [20], "asked for at once");
    assert!(viewer.preview_due.is_some());
    answer(&mut viewer);
    assert_eq!(hovering(&viewer), None, "not before it is time");
    wait(&mut viewer);
    assert_eq!(hovering(&viewer), some("Theorem 20"));
    let card = viewer.hover_card(0, &viewer.pane).unwrap();
    let header = viewer.frame_of(&card).header;
    assert!(!card.is_cut);
    assert!(
        card.paper
            .unwrap()
            .pieces
            .iter()
            .any(|p| p.picture.is_some())
    );
    // The two lines of the statement and not the proof.
    let height = f64::from(card.bounds.height - header);
    let scale = viewer.tab().view.as_ref().unwrap().scale();
    assert!((18.0..45.0).contains(&(height / scale)), "{height}");

    hover(&mut viewer, None);
    assert_eq!(hovering(&viewer), None);
    assert_eq!(viewer.pane.needed, Needed::default(), "the work is dropped");
}

#[test]
fn a_preview_covers_no_part_of_its_link_and_stays_in_the_window() {
    let mut viewer = with_links();
    hover(&mut viewer, Some(2));
    answer(&mut viewer);
    wait(&mut viewer);
    let card = viewer.hover_card(0, &viewer.pane).unwrap();
    let link = viewer.pane.hover.link().copied().unwrap();
    let parts = viewer.link_in_window(0, &link);
    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| !part.intersects(&card.bounds)));
    assert!(card.bounds.is_within(&viewer.room()));
    // From one line to the other it stays.
    hover(&mut viewer, Some(1));
    assert_eq!(hovering(&viewer), some("Theorem 21"));
}

#[test]
fn hover_previews_close_for_every_reason_there_is() {
    let reasons: [(&str, Message); 8] = [
        ("scroll", Message::ScrollTo(3000.0)),
        ("zoom", Message::ZoomBy(1.15, (10.0, 10.0))),
        ("button", Message::Pressed(mouse::Button::Left)),
        ("other button", Message::Pressed(mouse::Button::Middle)),
        ("menu", Message::ToggleMoreMenu),
        ("settings", Message::ToggleSettings),
        ("left", Message::Hover(None)),
        ("Esc", Message::Escape),
    ];
    for (reason, message) in reasons {
        let mut viewer = with_links();
        hover(&mut viewer, Some(0));
        answer(&mut viewer);
        wait(&mut viewer);
        assert!(hovering(&viewer).is_some());
        send(&mut viewer, message);
        send(&mut viewer, Message::PreviewDue);
        assert_eq!(hovering(&viewer), None, "{reason}");
    }
}

#[test]
fn nothing_opens_while_a_button_is_held_or_if_it_is_turned_off() {
    let mut viewer = with_links();
    send(&mut viewer, Message::Pressed(mouse::Button::Left));
    hover(&mut viewer, Some(0));
    assert!(viewer.pane.needed.texts.is_empty());
    send(&mut viewer, Message::LetGo);
    hover(&mut viewer, None);
    hover(&mut viewer, Some(0));
    assert_eq!(viewer.pane.needed.texts, [20]);

    send(&mut viewer, Message::HoverPreviews(false));
    hover(&mut viewer, None);
    hover(&mut viewer, Some(0));
    assert!(viewer.pane.needed.texts.is_empty());
    // The box works either way.
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 20"));
}

#[test]
fn web_links_have_no_preview_and_no_box() {
    let mut viewer = with_links();
    hover(&mut viewer, Some(4));
    assert!(viewer.pane.hover.link().is_none());
    assert_eq!(viewer.pane.hovered, Some(id(4)), "its address is shown");
    right_click(&mut viewer, 4);
    assert!(viewer.tab().popup.is_none());
}

#[test]
fn what_arrives_late_for_another_link_is_not_shown() {
    let mut viewer = with_links();
    hover(&mut viewer, Some(0));
    hover(&mut viewer, Some(3));
    viewer.tab_mut().set_text(20, theorem(20));
    send(&mut viewer, Message::PreviewDue);
    wait(&mut viewer);
    assert_eq!(hovering(&viewer), None);
    answer(&mut viewer);
    assert_eq!(hovering(&viewer), some("Theorem 22"));
}

#[test]
fn what_takes_long_is_announced() {
    let mut viewer = with_links();
    hover(&mut viewer, Some(0));
    wait(&mut viewer);
    assert!(viewer.hover_card(0, &viewer.pane).is_none());
    std::thread::sleep(SLOW);
    send(&mut viewer, Message::PreviewDue);
    let card = viewer.hover_card(0, &viewer.pane).unwrap();
    assert!(card.paper.is_none());
}

#[test]
fn a_right_click_opens_the_box_replaces_what_it_shows_and_closes_it() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    assert_eq!(boxed(&viewer), None, "nothing empty is shown");
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 20"));
    // It stays while the page scrolls, and other links can be looked at.
    let before = viewer.popup_card(0).unwrap().bounds;
    let y = viewer.tab().view.as_ref().unwrap().y();
    send(&mut viewer, Message::ScrollTo(y + 5.0));
    assert_eq!(viewer.popup_card(0).unwrap().bounds, before);
    hover(&mut viewer, Some(3));
    answer(&mut viewer);
    wait(&mut viewer);
    assert_eq!(hovering(&viewer), some("Theorem 22"));
    assert_eq!(boxed(&viewer), some("Theorem 20"));

    right_click(&mut viewer, 1);
    assert_eq!(
        boxed(&viewer),
        some("Theorem 20"),
        "until the other is ready"
    );
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 21"));
    // The other half of the same link.
    right_click(&mut viewer, 2);
    assert!(viewer.tab().popup.is_none());
    right_click(&mut viewer, 0);
    send(&mut viewer, Message::InBox(InBox::Close));
    assert!(viewer.tab().popup.is_none());
}

#[test]
fn scrolling_the_box_reads_on_and_never_moves_the_page() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    let y = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().y();
    let from = |viewer: &Viewer| viewer.tab().popup.as_ref().unwrap().from;
    let page = y(&viewer);
    let scroll = |by: f32| {
        let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: by };
        Message::InBox(InBox::Scroll(delta))
    };
    send(&mut viewer, scroll(50.0));
    assert_eq!(from(&viewer), 0.0, "it is at its start");
    let mut farthest = 0.0;
    for _ in 0..60 {
        send(&mut viewer, scroll(-40.0));
        answer(&mut viewer);
        assert!(from(&viewer) > farthest, "past the end of the statement");
        farthest = from(&viewer);
    }
    let popup = viewer.tab().popup.as_ref().unwrap();
    let last = popup.excerpt.parts.last().unwrap();
    assert!(last.page > 21, "over several pages: {last:?}");
    assert_eq!(y(&viewer), page);
    // The end of the paper is the end.
    for _ in 0..400 {
        send(&mut viewer, scroll(-900.0));
        answer(&mut viewer);
    }
    let end = from(&viewer);
    send(&mut viewer, scroll(-900.0));
    assert_eq!((from(&viewer), y(&viewer)), (end, page));
    assert_eq!(
        viewer
            .tab()
            .popup
            .as_ref()
            .unwrap()
            .excerpt
            .parts
            .last()
            .unwrap()
            .page,
        29
    );
    // A wheel moves it smoothly, frame by frame.
    let notch = mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
    send(&mut viewer, Message::InBox(InBox::Scroll(notch)));
    assert!(viewer.animating());
    let start = Instant::now();
    for frame in 0..60 {
        let now = start + Duration::from_millis(16 * frame);
        send(&mut viewer, Message::Frame(now));
    }
    assert_eq!(from(&viewer), end - 100.0);
    assert!(!viewer.animating());
}

#[test]
fn a_link_in_the_box_jumps_or_replaces_what_is_shown() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    viewer
        .tab_mut()
        .set_links(20, vec![link(100.0, 312.0, 140.0, 25)]);
    answer(&mut viewer);
    let card = viewer.popup_card(0).unwrap();
    let links = card.paper.unwrap().links;
    assert_eq!(links.len(), 1);
    let inner = links[0].0;
    assert_eq!((inner.page, inner.index), (20, 0));
    let at = viewer.popup_card(0).unwrap().bounds.position();

    send(&mut viewer, Message::InBox(InBox::Show(inner)));
    answer(&mut viewer);
    assert_eq!(boxed(&viewer), some("Theorem 25"));
    assert_eq!(viewer.popup_card(0).unwrap().bounds.position(), at);

    let page = |viewer: &Viewer| viewer.tab().view.as_ref().unwrap().current_page();
    send(&mut viewer, Message::Follow(inner));
    assert_eq!(page(&viewer), 25);
    assert!(viewer.tab().popup.is_some(), "it stays");
    send(&mut viewer, Message::Back);
    assert_eq!(page(&viewer), 3);
    send(&mut viewer, Message::InBox(InBox::Go));
    assert_eq!(page(&viewer), 25);
}

#[test]
fn the_box_can_be_moved_and_made_wider_but_not_lost() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    let bounds = |viewer: &Viewer| viewer.popup_card(0).unwrap().bounds;
    let start = bounds(&viewer);
    let drag = |viewer: &mut Viewer, grip, by: Vector| {
        send(viewer, Message::InBox(InBox::Hold(grip)));
        let from = WindowPoint::new(500.0, 500.0);
        for step in 0..=10 {
            let part = step as f32 / 10.0;
            send(viewer, Message::HeldAt(from + by * part));
        }
        send(viewer, Message::LetGo);
    };
    drag(&mut viewer, Grip::Top, Vector::new(40.0, 60.0));
    let moved = bounds(&viewer);
    assert!((moved.x - start.x - 40.0).abs() < 0.1 && (moved.y - start.y - 60.0).abs() < 0.1);
    drag(&mut viewer, Grip::Right, Vector::new(-150.0, 0.0));
    let narrow = bounds(&viewer);
    assert_eq!(narrow.x, moved.x);
    assert!(
        (narrow.width - moved.width + 150.0).abs() < 1.5,
        "{narrow:?} {moved:?}"
    );
    assert!(
        (viewer.prefs.preview_width - narrow.width).abs() < 1.5,
        "remembered"
    );
    drag(&mut viewer, Grip::Left, Vector::new(-60.0, 0.0));
    let wider = bounds(&viewer);
    let right = |r: Rectangle| r.x + r.width;
    assert!(
        (right(wider) - right(narrow)).abs() < 1.5,
        "the other side stays"
    );
    assert!((wider.width - narrow.width - 60.0).abs() < 1.5);
    // Far out of the window.
    drag(&mut viewer, Grip::Top, Vector::new(9000.0, -9000.0));
    assert!(bounds(&viewer).is_within(&viewer.room()));
    send(&mut viewer, Message::HeldAt(WindowPoint::ORIGIN));
    let still = bounds(&viewer);
    send(&mut viewer, Message::HeldAt(WindowPoint::new(300.0, 300.0)));
    assert_eq!(bounds(&viewer), still, "it was let go");
    // A box that was moved stays where it is when another link is chosen.
    right_click(&mut viewer, 3);
    answer(&mut viewer);
    assert_eq!(bounds(&viewer).position(), still.position());
}

#[test]
fn esc_closes_one_thing_at_a_time_from_the_top() {
    let mut viewer = with_links();
    send(&mut viewer, Message::OpenSearch);
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    hover(&mut viewer, None);
    hover(&mut viewer, Some(3));
    answer(&mut viewer);
    wait(&mut viewer);
    let open = |viewer: &Viewer| {
        (
            viewer.overlay != Overlay::None,
            hovering(viewer).is_some(),
            viewer.tab().popup.is_some(),
            viewer.tab().search.is_some(),
        )
    };
    assert_eq!(open(&viewer), (false, true, true, true));
    for left in [
        (false, false, true, true),
        (false, false, false, true),
        (false, false, false, false),
    ] {
        press(
            &mut viewer,
            keyboard::key::Named::Escape,
            keyboard::Modifiers::empty(),
        );
        send(&mut viewer, Message::Escape);
        assert_eq!(open(&viewer), left);
    }
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    send(&mut viewer, Message::ToggleMoreMenu);
    send(&mut viewer, Message::Escape);
    assert_eq!(open(&viewer), (false, false, true, false), "the menu first");
}

#[test]
fn a_box_stays_with_its_tab() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    send(&mut viewer, Message::OpenFile("/papers/b.pdf".into()));
    open(&mut viewer, 2);
    assert_eq!(boxed(&viewer), None);
    send(&mut viewer, Message::SelectTab(0));
    assert_eq!(boxed(&viewer), some("Theorem 20"));
    // The file has changed, and the page may say something else now.
    let tab = viewer.tab_mut();
    let opened = frakreader_render::Opened {
        pages: 30,
        first_page: frakreader_model::Size {
            width: 595.0,
            height: 842.0,
        },
        file: None,
        writable: frakreader_pdf::Writable::Yes,
    };
    let window = PixelSize {
        width: 900,
        height: 900,
    };
    tab.opened(&opened, window, 1.0);
    assert!(tab.popup.is_none());
}

#[test]
fn each_side_of_a_split_view_can_have_a_box() {
    let mut viewer = split();
    prepare(&mut viewer);
    let document = viewer.tab().id;
    let id = |index| LinkId {
        document,
        origin: crate::page::Origin::Document,
        page: 3,
        index,
    };
    let view = viewer.tab_mut().view.as_mut().unwrap();
    view.go_to(3);
    let active = viewer.active;
    let side = |tab: usize| if tab == 0 { Side::First } else { Side::Second };
    on(&mut viewer, side(active), Message::OpenBox(id(0)));
    answer(&mut viewer);
    let card = viewer.popup_card(active).unwrap();
    assert_eq!(card.title, "Theorem 20");
    assert!(card.bounds.is_within(&viewer.room()));
    let other = viewer.partner().unwrap();
    assert!(viewer.popup_card(other).is_none());
    // The wheel over it does not take the keyboard to that side.
    to_other_side(&mut viewer);
    assert_eq!(viewer.active, other);
    let delta = mouse::ScrollDelta::Pixels { x: 0.0, y: -9.0 };
    on(
        &mut viewer,
        side(active),
        Message::InBox(InBox::Scroll(delta)),
    );
    assert_eq!(viewer.active, other);
    assert_eq!(viewer.tabs[active].popup.as_ref().unwrap().from, 9.0);
    on(&mut viewer, side(active), Message::InBox(InBox::Close));
    assert!(viewer.tabs[active].popup.is_none());
}

/// Lines run from top to bottom then, so a box as high as before would show little of them.
#[test]
fn an_open_box_grows_when_the_pages_are_turned() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer(&mut viewer);
    let before = viewer.popup_card(0).unwrap().bounds;
    send(&mut viewer, Message::TurnRight);
    answer(&mut viewer);
    let turned = viewer.popup_card(0).unwrap().bounds;
    assert!(turned.height > 2.0 * before.height, "{before:?} {turned:?}");
    assert!(turned.is_within(&viewer.room()));
    send(&mut viewer, Message::TurnLeft);
    answer(&mut viewer);
    let back = viewer.popup_card(0).unwrap().bounds;
    assert!((back.height - before.height).abs() < 1.0);
}

/// A theorem of so many lines, which begins at this height.
fn long_theorem(top: f32, lines: usize) -> TextLayer {
    let line = "that goes on for quite a while without ever coming to a point";
    let mut all = vec![(
        80.0,
        top,
        true,
        "Theorem 7. There is a statement of many lines",
    )];
    all.extend((1..lines).map(|i| (80.0, top + 12.0 * i as f32, false, line)));
    text(&all)
}

/// Page 22 has a long theorem, the others a short one.
fn long_on_22(page: usize) -> TextLayer {
    if page == 22 {
        long_theorem(300.0, 30)
    } else {
        theorem(page)
    }
}

/// The link may be on the page too, in plain view: that is where a table in the box is from.
#[test]
fn the_box_stays_in_its_place_when_a_link_in_it_is_right_clicked() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer_with(&mut viewer, long_on_22);
    let bounds = |viewer: &Viewer| viewer.popup_card(0).unwrap().bounds;
    let first = bounds(&viewer);
    for (link, title) in [(1, "Theorem 21"), (3, "Theorem 7"), (0, "Theorem 20")] {
        assert!(
            !viewer
                .link_in_window(0, &viewer.tab().whole_link(id(link)).unwrap())
                .is_empty()
        );
        send(&mut viewer, Message::InBox(InBox::Show(id(link))));
        answer_with(&mut viewer, long_on_22);
        assert!(boxed(&viewer).unwrap().starts_with(title), "{title}");
        assert_eq!(bounds(&viewer).position(), first.position(), "{title}");
    }
    assert_eq!(bounds(&viewer), first);
    // A link on the page still has the box next to it.
    right_click(&mut viewer, 3);
    answer_with(&mut viewer, long_on_22);
    assert_ne!(bounds(&viewer).position(), first.position());
}

/// Something high fits below the corner of a box that is low, and can be scrolled. Only if
/// there is hardly any space does the box move, and then it comes back.
#[test]
fn a_low_box_gets_less_height_rather_than_another_place() {
    let mut viewer = with_links();
    right_click(&mut viewer, 0);
    answer_with(&mut viewer, long_on_22);
    let bounds = |viewer: &Viewer| viewer.popup_card(0).unwrap().bounds;
    let room = viewer.room();
    let show = |viewer: &mut Viewer, link| {
        send(viewer, Message::InBox(InBox::Show(id(link))));
        answer_with(viewer, long_on_22);
    };
    let mut put = |y: f32| {
        let popup = viewer.tab_mut().popup.as_mut().unwrap();
        popup.at = Some(WindowPoint::new(100.0, y));
        show(&mut viewer, 1);
        let small = bounds(&viewer);
        show(&mut viewer, 3);
        let high = bounds(&viewer);
        assert!(high.is_within(&room));
        show(&mut viewer, 1);
        assert_eq!(bounds(&viewer), small);
        (small, high)
    };
    let (small, high) = put(room.y + 0.55 * room.height);
    assert_eq!(high.position(), small.position());
    assert!(high.height > 2.0 * small.height);
    let (small, high) = put(room.y + 0.85 * room.height);
    assert!(high.y < small.y, "too little space");
    assert!(high.height > 0.25 * room.height);
}

#[test]
fn a_hover_preview_and_the_box_have_the_same_size_and_place() {
    for (lines, link) in [(1, 0), (2, 1), (9, 2), (40, 3), (40, 0)] {
        for y in [0.0, 60.0, -400.0, -600.0] {
            let mut viewer = with_links();
            let pages = |_| long_theorem(300.0, lines);
            let at = viewer.tab().view.as_ref().unwrap().y();
            send(&mut viewer, Message::ScrollTo(at + y));
            hover(&mut viewer, Some(link));
            answer_with(&mut viewer, pages);
            wait(&mut viewer);
            let hovered = viewer.hover_card(0, &viewer.pane).unwrap();
            right_click(&mut viewer, link);
            answer_with(&mut viewer, pages);
            let boxed = viewer.popup_card(0).unwrap();
            assert_eq!(hovered.bounds, boxed.bounds, "{lines} lines, {y}");
            // And the words are at the same place in both.
            let first = |card: Card| card.paper.unwrap().pieces[0].place;
            let (one, other) = (first(hovered), first(boxed));
            assert_eq!(
                (one.left, one.top, one.width),
                (other.left, other.top, other.width)
            );
        }
    }
}

/// Pages differ in width, and in a paper with two columns a page may be read on as a whole.
#[test]
fn what_follows_in_the_box_does_not_change_its_size() {
    let wide = "Words over the whole width of the page, much wider than the statement on the page before it, so";
    let bounds = |next: TextLayer| {
        let mut viewer = with_links();
        right_click(&mut viewer, 0);
        answer_with(&mut viewer, |page| match page {
            20 => theorem(20),
            _ => next.clone(),
        });
        let popup = viewer.tab().popup.as_ref().unwrap();
        let found = popup.excerpt.passage().unwrap();
        assert!(found.parts.iter().all(|part| part.page == 20));
        assert!(popup.excerpt.parts.iter().any(|part| part.page == 21));
        viewer.popup_card(0).unwrap().bounds
    };
    let usual = bounds(long_theorem(100.0, 40));
    let lines: Vec<_> = (0..40)
        .map(|i| (60.0, 100.0 + 12.0 * i as f32, false, wide))
        .collect();
    assert_eq!(bounds(text(&lines)), usual);
}
