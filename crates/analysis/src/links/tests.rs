use frakreader_model::{Entry, Point, Proof, Thing};

use super::*;

fn area(left: f32, top: f32, width: f32) -> Rect {
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + 10.0,
    }
}

fn place(page: usize, left: f32, top: f32, width: f32) -> Place {
    Place {
        page,
        column: 0,
        area: area(left, top, width),
    }
}

fn thing(kind: ThingKind, label: &str, page: usize, top: f32) -> Thing {
    let start = place(page, 50.0, top, 300.0);
    Thing {
        kind,
        name: String::new(),
        label: label.into(),
        title: String::new(),
        start,
        free: f32::INFINITY,
        end: start,
        also: Vec::new(),
        inside: None,
    }
}

fn mention(page: usize, top: f32, aim: Option<Aim>, confidence: u8) -> Mention {
    Mention {
        places: vec![place(page, 100.0, top, 40.0)],
        text: String::new(),
        part: String::new(),
        aim,
        confidence,
        source: Source::Inferred,
        sentence: String::new(),
        at: 0..0,
    }
}

/// Things at 300 and 500 on page 2, a figure at 400, an entry at 250 on page 3, and mentions
/// of them on page 0, 20 below each other from 100 on.
fn paper() -> Index {
    let start = place(3, 50.0, 250.0, 300.0);
    let entry = Entry {
        label: "1".into(),
        text: String::new(),
        arxiv: None,
        doi: None,
        authors: String::new(),
        title: String::new(),
        start,
        free: f32::INFINITY,
        end: start,
    };
    Index {
        notes: Vec::new(),
        things: vec![
            thing(ThingKind::Result, "1", 2, 300.0),
            thing(ThingKind::Figure, "1", 2, 400.0),
            thing(ThingKind::Equation, "1", 2, 500.0),
        ],
        entries: vec![entry],
        mentions: vec![
            mention(0, 100.0, Some(Aim::Thing(0)), 95),
            mention(0, 120.0, Some(Aim::Thing(2)), 75),
            mention(0, 140.0, Some(Aim::Entry(0)), 95),
            mention(0, 160.0, Some(Aim::Thing(1)), 95),
            mention(0, 180.0, Some(Aim::Thing(0)), 40),
        ],
        proofs: Vec::new(),
        high_links: false,
        has_text: true,
        outline: Vec::new(),
        by_hand: Default::default(),
    }
}

/// A link over the number at this height on page 0.
fn link(top: f32, page: usize, y: f32) -> (usize, Link) {
    let to = Destination {
        page,
        point: Some(Point { x: 0.0, y }),
        zoom: None,
    };
    let bounds = area(120.0, top, 15.0);
    (
        0,
        Link {
            bounds,
            target: Target::Page(to),
        },
    )
}

/// The height to which each link leads now, if that is another one.
fn heights(index: &Index, links: &[(usize, Link)]) -> Vec<Option<f32>> {
    let new = links
        .iter()
        .map(|(page, link)| corrected(index, *page, link));
    new.map(|to| to.and_then(|to| Some(to.point?.y))).collect()
}

#[test]
fn links_that_are_all_too_high_get_the_right_height() {
    let mut index = paper();
    let links = [
        link(100.0, 2, 100.0),
        link(120.0, 2, 301.0),
        // It would begin above the page, and is cut off there.
        link(140.0, 3, 1.0),
        link(160.0, 2, 213.0),
        // It is not known what is meant.
        link(180.0, 2, 100.0),
        // It leads there already.
        link(100.0, 2, 285.0),
    ];
    // Most of them have to be too high.
    compare(&mut index, &links);
    assert!(!index.high_links);
    let mut index = paper();
    let many = links[..4].iter().cycle().take(40).chain(&links).cloned();
    compare(&mut index, &many.collect::<Vec<_>>());
    assert!(index.high_links);
    let right = [Some(298.0), Some(498.0), Some(248.0), Some(398.0)];
    let expected = [&right[..], &[None, None]].concat();
    assert_eq!(heights(&index, &links), expected);
    assert_eq!(index.mentions[0].source, Source::Link);
    assert_eq!(index.mentions[4].source, Source::Inferred);
}

#[test]
fn a_few_links_that_lead_higher_are_no_reason() {
    // To a picture, and to the beginning of a large formula.
    let mut index = paper();
    let links = [
        link(100.0, 2, 295.0),
        link(120.0, 2, 380.0),
        link(120.0, 2, 380.0),
        link(120.0, 2, 380.0),
        link(140.0, 3, 246.0),
        link(160.0, 2, 210.0),
        link(160.0, 2, 210.0),
    ];
    compare(&mut index, &links);
    assert!(!index.high_links);
    assert_eq!(heights(&index, &links), [None; 7]);
    // Neither are two alone.
    let mut index = paper();
    compare(&mut index, &links[1..3]);
    assert!(!index.high_links);
}

#[test]
fn a_link_of_the_document_comes_before_what_was_inferred() {
    let mut index = paper();
    let links = [
        link(100.0, 2, 495.0),
        link(180.0, 3, 246.0),
        link(140.0, 1, 50.0),
    ];
    compare(&mut index, &links);
    let found = |n: usize| {
        let mention = &index.mentions[n];
        (mention.aim.clone(), mention.confidence, mention.source)
    };
    assert_eq!(found(0), (Some(Aim::Thing(2)), 100, Source::Link));
    assert_eq!(found(4), (Some(Aim::Entry(0)), 100, Source::Link));
    // It leads to something that the index does not know.
    assert_eq!(found(2), (Some(Aim::Entry(0)), 95, Source::Inferred));
}

#[test]
fn broken_numbers_do_no_harm() {
    let mut index = paper();
    let odd = [f32::NAN, f32::INFINITY, -1e30, 1e30];
    let links: Vec<_> = odd.iter().map(|y| link(100.0, 2, *y)).collect();
    compare(&mut index, &links);
    heights(&index, &links);
    let far = [link(f32::NAN, 2, 1.0), link(100.0, usize::MAX, 1.0)];
    compare(&mut index, &far);
    corrected(&index, usize::MAX, &far[0].1);
}

#[test]
fn a_link_shows_what_most_of_it_covers() {
    let index = paper();
    // The mentions are 40 wide, from 100 on, and 10 high.
    let shown = |left: f32, top: f32, width: f32| {
        let bounds = area(left, top, width);
        shown_by(&index, 0, &bounds).collect::<Vec<_>>()
    };
    assert_eq!(shown(90.0, 100.0, 60.0), [0]);
    assert_eq!(shown(120.0, 102.0, 15.0), [0]);
    // More than half of it is beside the mention, or in the line above.
    assert!(shown(130.0, 100.0, 30.0).is_empty());
    assert!(shown(120.0, 92.0, 15.0).is_empty());
    assert!(shown(300.0, 100.0, 40.0).is_empty());
}

#[test]
fn a_link_over_two_numbers_is_clear_only_if_they_lead_to_the_same_place() {
    let mut index = paper();
    let over_both = area(95.0, 100.0, 60.0);
    index.mentions.insert(1, index.mentions[0].clone());
    let first = index.things[0].start;
    assert_eq!(meant(&index, 0, &over_both), Some(first));
    index.mentions[1].aim = Some(Aim::Thing(2));
    assert_eq!(meant(&index, 0, &over_both), None);
}

/// Where a link to page 1 leads now, in a paper whose links are too high or not.
fn from_page_1(index: &mut Index, top: f32, high: bool) -> Option<(usize, f32)> {
    index.high_links = high;
    let (page, link) = link(top, 1, 100.0);
    corrected(index, page, &link).and_then(|to| Some((to.page, to.point?.y)))
}

#[test]
fn a_link_to_the_wrong_page_leads_to_the_only_place_with_its_number() {
    let mut index = paper();
    assert_eq!(from_page_1(&mut index, 100.0, true), Some((2, 298.0)));
    assert_eq!(from_page_1(&mut index, 120.0, true), Some((2, 498.0)));
    assert_eq!(from_page_1(&mut index, 140.0, true), Some((3, 248.0)));
    assert_eq!(from_page_1(&mut index, 160.0, true), Some((2, 398.0)));
    // It is not sure what is meant, or the links of this paper are sound.
    assert_eq!(from_page_1(&mut index, 180.0, true), None);
    assert_eq!(from_page_1(&mut index, 100.0, false), None);
}

#[test]
fn a_number_that_is_there_twice_does_not_change_the_page_of_a_link() {
    let mut twice = paper();
    twice.things.push(thing(ThingKind::Result, "1", 5, 300.0));
    twice.entries.push(twice.entries[0].clone());
    assert_eq!(from_page_1(&mut twice, 100.0, true), None);
    assert_eq!(from_page_1(&mut twice, 140.0, true), None);
    // The formula (1) is still the only one.
    assert_eq!(from_page_1(&mut twice, 120.0, true), Some((2, 498.0)));
    // It is stated on the page of the link as well.
    let mut again = paper();
    again.things[0].also = vec![place(1, 50.0, 200.0, 300.0)];
    assert_eq!(from_page_1(&mut again, 100.0, true), None);
    // Without a number it is not known whether there is another one.
    let mut bare = paper();
    bare.things[0].label.clear();
    bare.entries[0].label.clear();
    assert_eq!(from_page_1(&mut bare, 100.0, true), None);
    assert_eq!(from_page_1(&mut bare, 140.0, true), None);
}

/// Theorem 1 and Remark 1, where each kind has numbers of its own.
#[test]
fn a_remark_with_the_number_of_a_theorem_is_something_else() {
    let mut index = paper();
    index.things[0].name = "Theorem".into();
    let mut remark = thing(ThingKind::Result, "1", 5, 300.0);
    remark.name = "Remark".into();
    index.things.push(remark);
    assert_eq!(from_page_1(&mut index, 100.0, true), Some((2, 298.0)));
    // It may be what the link means, if it is on that page.
    index.things[3].start.page = 1;
    assert_eq!(from_page_1(&mut index, 100.0, true), None);
}

/// "Proof of Theorem 1": where the heading has a link, that says what is proved.
#[test]
fn a_link_in_the_heading_of_a_proof_says_what_it_proves() {
    let proof = |of: Vec<usize>, confidence, named| Proof {
        of,
        confidence,
        start: place(0, 60.0, 180.0, 85.0),
        end: place(1, 50.0, 100.0, 300.0),
        named,
    };
    let mut index = paper();
    index.proofs = vec![proof(Vec::new(), 0, true), proof(vec![2], 75, false)];
    // The mention in the heading is doubtful without the link.
    compare(&mut index, &[]);
    assert_eq!(
        (&index.proofs[0].of, index.proofs[0].confidence),
        (&vec![], 0)
    );
    compare(&mut index, &[link(180.0, 2, 290.0)]);
    assert_eq!(index.proofs[0].of, [0]);
    assert!(index.proofs[0].confidence >= SHOWN);
    // One without a name is known by where it stands, whatever links are near.
    assert_eq!(
        (&index.proofs[1].of, index.proofs[1].confidence),
        (&vec![2], 75)
    );
}

/// The target of a theorem that begins a section may be above the title of that.
#[test]
fn a_link_above_a_title_means_what_its_number_shows() {
    let aim = |label: &str, y: f32| {
        let mut index = paper();
        index
            .things
            .push(thing(ThingKind::Section, label, 2, 270.0));
        let proof = Proof {
            of: vec![0],
            confidence: 95,
            start: place(0, 60.0, 100.0, 85.0),
            end: place(0, 50.0, 130.0, 300.0),
            named: true,
        };
        index.proofs = vec![proof];
        compare(&mut index, &[link(100.0, 2, y)]);
        (index.mentions[0].aim.clone(), index.proofs[0].of.clone())
    };
    let section = Some(Aim::Thing(3));
    // The theorem, 1, is at 300, and the title at 270.
    assert_eq!(aim("7", 267.0), (Some(Aim::Thing(0)), vec![0]));
    // The section has that number too, or the theorem is far below.
    assert_eq!(aim("1", 267.0), (section.clone(), vec![]));
    assert_eq!(aim("7", 238.0).0, Some(Aim::Thing(0)));
    let mut index = paper();
    index.things.push(thing(ThingKind::Section, "7", 2, 230.0));
    compare(&mut index, &[link(100.0, 2, 228.0)]);
    assert_eq!(index.mentions[0].aim, section);
}

/// A paper in which the line above everything ends 12 points higher.
fn close() -> Index {
    let mut index = paper();
    index.things.iter_mut().for_each(|thing| thing.free = 12.0);
    index.entries.iter_mut().for_each(|entry| entry.free = 12.0);
    index
}

#[test]
fn a_link_is_wrong_if_a_line_is_between_it_and_what_it_names() {
    let index = close();
    let entry = |above: f32| heights(&index, &[link(140.0, 3, 250.0 - above)])[0];
    for (above, wrong) in [
        (-9.0, false),
        (0.0, false),
        (12.0, false),
        (12.1, true),
        (60.0, true),
    ] {
        assert_eq!(entry(above), wrong.then_some(248.0), "{above}");
    }
    // Further up there may be a reason for it, as nothing else in this paper is so high.
    assert_eq!(entry(60.1), None);
    // The same goes for results and formulas, but a picture is above its name.
    let links = [
        link(100.0, 2, 280.0),
        link(120.0, 2, 480.0),
        link(160.0, 2, 380.0),
    ];
    assert_eq!(heights(&index, &links), [Some(298.0), Some(498.0), None]);
    // It is not sure what is meant, or it is on another page.
    let others = [link(180.0, 2, 280.0), link(140.0, 2, 235.0)];
    assert_eq!(heights(&index, &others), [None, None]);
}

/// Some give no height, and some programs write one that no page has.
#[test]
fn a_link_to_a_page_leads_to_what_it_names_there() {
    let index = close();
    let bare = |top: f32, page: usize| {
        let (on, mut link) = link(top, page, 0.0);
        if let Target::Page(to) = &mut link.target {
            to.point = None;
        }
        (on, link)
    };
    let links = [
        bare(140.0, 3),
        link(140.0, 3, 33_560.0),
        link(140.0, 3, -33_560.0),
    ];
    assert_eq!(heights(&index, &links), [Some(248.0); 3]);
    let others = [bare(140.0, 2), bare(160.0, 2), bare(180.0, 2)];
    assert_eq!(heights(&index, &others), [None; 3]);
    let mut index = index;
    compare(&mut index, &links[1..2]);
    assert_eq!(index.mentions[2].source, Source::Link);
}

#[test]
fn the_places_where_links_lead_are_noted_once() {
    let mut stops = HashMap::new();
    for (_, link) in [
        link(100.0, 2, 90.0),
        link(120.0, 2, 90.0),
        link(140.0, 3, 90.0),
    ] {
        add_stop(&mut stops, &link);
    }
    let at = |y| Point { x: 0.0, y };
    assert_eq!(stops.len(), 2);
    assert_eq!((&stops[&2], &stops[&3]), (&vec![at(90.0)], &vec![at(90.0)]));
    add_stop(&mut stops, &link(100.0, 2, 95.0).1);
    assert_eq!(stops[&2], [at(90.0), at(95.0)]);
}

/// Only those that lead to another page now were not told by the document.
#[test]
fn links_that_change_their_page_are_named() {
    let mut index = paper();
    index.high_links = true;
    let mut links = [
        link(100.0, 2, 100.0).1,
        link(120.0, 1, 100.0).1,
        link(180.0, 2, 1.0).1,
    ];
    assert_eq!(correct(&index, 0, &mut links), [1]);
    let pages = links.map(|link| match link.target {
        Target::Page(to) => (to.page, to.point.unwrap().y),
        Target::Web(_) => panic!("{link:?}"),
    });
    assert_eq!(pages, [(2, 298.0), (2, 498.0), (2, 1.0)]);
}

/// What begins at a height on page 2, for links that show no number.
fn beginning(index: &Index, x: f32, y: f32, usual: Usual) -> Option<Aim> {
    let to = Destination {
        page: 2,
        point: Some(Point { x, y }),
        zoom: None,
    };
    at(index, &to, usual)
}

#[test]
fn what_is_in_the_other_column_is_not_meant() {
    let mut index = paper();
    index.things[0].start.column = 1;
    index.things[0].start.area = area(50.0, 300.0, 100.0);
    index.things[2].start.column = 2;
    index.things[2].start.area = area(200.0, 310.0, 100.0);
    let found = |x: f32| beginning(&index, x, 298.0, Usual::default());
    assert_eq!(found(45.0), Some(Aim::Thing(0)));
    assert_eq!(found(195.0), Some(Aim::Thing(2)));
    // Many links say nothing about it.
    assert_eq!(found(0.0), Some(Aim::Thing(0)));
    // What goes over the whole page is in both.
    index.things[0].start.column = 0;
    let found = |x: f32| beginning(&index, x, 298.0, Usual::default());
    assert_eq!(found(195.0), Some(Aim::Thing(0)));
}

#[test]
fn a_point_within_the_first_line_means_what_begins_there() {
    let mut index = paper();
    index.things[2].start.area = area(50.0, 316.0, 300.0);
    // The first one is from 300 to 310.
    let found = |y: f32| beginning(&index, 0.0, y, Usual::default());
    assert_eq!(found(304.0), Some(Aim::Thing(0)));
    assert_eq!(found(306.0), Some(Aim::Thing(2)));
    // Nothing is near, or only what is further up.
    assert_eq!(found(330.0), Some(Aim::Thing(2)));
    assert_eq!((found(269.0), found(342.0)), (None, None));
}

#[test]
fn results_and_entries_have_a_usual_distance_each() {
    let mut index = paper();
    index.high_links = false;
    let to_result = |y: f32| link(100.0, 2, y);
    let usual = |index: &Index, links: &[(usize, Link)]| {
        let usual = Usual::of(index, links);
        (usual.entries, usual.results)
    };
    // The middle one of 4, 14 and 20. The formula says nothing about results.
    let mut links = vec![to_result(296.0), to_result(286.0), link(120.0, 2, 495.0)];
    assert_eq!(usual(&index, &links), (None, None), "two are too few");
    links.push(to_result(280.0));
    assert_eq!(usual(&index, &links), (None, Some(14.0)));
    // What is far off is no habit.
    links.extend([to_result(100.0), to_result(400.0)]);
    assert_eq!(usual(&index, &links), (None, Some(14.0)));
    links.extend([240.0, 241.0, 242.0].map(|y| link(140.0, 3, y)));
    assert_eq!(usual(&index, &links), (Some(9.0), Some(14.0)));
    // A result 14 below is nearer to what is usual than a formula 5 below, which has no habit.
    index.things[2].start.area = area(50.0, 291.0, 300.0);
    let usual = Usual::of(&index, &links);
    assert_eq!(beginning(&index, 0.0, 286.0, usual), Some(Aim::Thing(0)));
    assert_eq!(
        beginning(&index, 0.0, 286.0, Usual::default()),
        Some(Aim::Thing(2))
    );
}
