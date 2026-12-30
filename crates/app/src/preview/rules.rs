//! When a hover preview opens and closes, and which link is which. Knows nothing of windows,
//! and is told the time.

use std::time::Duration;

use frakreader_model::{Destination, Link, Place, Rect, Target};
use frakreader_render::DocumentId;
use iced::time::Instant;

use crate::inferred::Reference;
use crate::page::{LinkId, Origin};
use crate::usages::Topic;

/// How long the cursor must rest on a link.
pub const DELAY: Duration = Duration::from_millis(300);
/// What is not ready by then is announced, instead of nothing being seen.
pub const SLOW: Duration = Duration::from_millis(500);

/// A link as the reader sees it. One that runs over two lines is two of them in the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WholeLink {
    pub document: DocumentId,
    pub origin: Origin,
    pub page: usize,
    /// Its parts, in the list of that page.
    pub first: usize,
    pub last: usize,
    pub target: Destination,
    /// What that is, if it was known when the link was looked at.
    pub topic: Option<Topic>,
    /// Where that ends, if the user has said so.
    pub end: Option<Place>,
}

impl WholeLink {
    /// The link with this part. Nothing if it leads to the web.
    pub fn new(id: LinkId, links: &[Link]) -> Option<Self> {
        let Target::Page(target) = links.get(id.index)?.target else {
            return None;
        };
        let joined = |i: usize| {
            links
                .get(i)
                .zip(links.get(i + 1))
                .is_some_and(|(a, b)| a.target == b.target && goes_on(&a.bounds, &b.bounds))
        };
        let (mut first, mut last) = (id.index, id.index);
        while first > 0 && joined(first - 1) {
            first -= 1;
        }
        while joined(last) {
            last += 1;
        }
        Some(Self {
            document: id.document,
            origin: id.origin,
            page: id.page,
            first,
            last,
            target,
            topic: None,
            end: None,
        })
    }

    /// The same for something that has one part.
    pub fn alone(id: LinkId, link: &Link) -> Option<Self> {
        let Target::Page(target) = link.target else {
            return None;
        };
        Some(Self {
            document: id.document,
            origin: id.origin,
            page: id.page,
            first: id.index,
            last: id.index,
            target,
            topic: None,
            end: None,
        })
    }

    /// The same for a reference that was inferred, of which it is known which parts belong
    /// together.
    pub fn inferred(id: LinkId, references: &[Reference]) -> Option<Self> {
        let own = references.get(id.index)?;
        let Target::Page(target) = own.link.target else {
            return None;
        };
        let same = |other: &&Reference| other.mention == own.mention;
        let before = references[..id.index].iter().rev().take_while(same);
        let after = references[id.index..].iter().take_while(same);
        Some(Self {
            document: id.document,
            origin: id.origin,
            page: id.page,
            first: id.index - before.count(),
            last: id.index + after.count() - 1,
            target,
            topic: None,
            end: None,
        })
    }

    /// Whether it is the same one, though it may lead to a better place now.
    pub fn is_same(&self, other: &Self) -> bool {
        let place = |link: &Self| {
            let place = (link.page, link.first, link.last);
            (link.document, link.origin, place)
        };
        place(self) == place(other)
    }

    pub fn parts(&self) -> impl Iterator<Item = LinkId> + use<> {
        let (document, origin, page) = (self.document, self.origin, self.page);
        (self.first..=self.last).map(move |index| LinkId {
            document,
            origin,
            page,
            index,
        })
    }
}

/// Whether a link goes on in the next line: further left, and right below.
fn goes_on(a: &Rect, b: &Rect) -> bool {
    let height = (a.bottom - a.top).max(b.bottom - b.top);
    let space = b.top - a.bottom;
    b.left < a.left && space > -0.5 * height && space < 1.5 * height
}

/// The hover preview of one side.
#[derive(Debug, Default)]
pub struct Hover {
    on: Option<On>,
}

/// The cursor is on a link.
#[derive(Clone, Copy, Debug)]
struct On {
    link: WholeLink,
    since: Instant,
    state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Resting,
    Open,
    /// Not until the cursor has left the link.
    Dismissed,
}

impl Hover {
    /// The cursor is on this link now, or on none. Returns whether anything has changed.
    pub fn point(&mut self, link: Option<WholeLink>, now: Instant) -> bool {
        // From one line to the next it is still the same link.
        let same = |(on, link): (On, &WholeLink)| on.link.is_same(link);
        let stays = match (self.on, &link) {
            (None, None) => true,
            (on, link) => on.zip(link.as_ref()).is_some_and(same),
        };
        if stays {
            return false;
        }
        self.on = link.map(|link| On {
            link,
            since: now,
            state: State::Resting,
        });
        true
    }

    /// It is known better where links lead. What is shown stays as it is.
    pub fn renew(&mut self, link: impl FnOnce(&WholeLink) -> Option<WholeLink>) {
        if let Some(on) = self.on.as_mut().filter(|on| on.state != State::Open)
            && let Some(new) = link(&on.link).filter(|new| new.is_same(&on.link))
        {
            on.link = new;
        }
    }

    /// The page has moved below the cursor. If the link is still there, it starts again.
    pub fn restart(&mut self, now: Instant) {
        if let Some(on) = &mut self.on
            && on.state != State::Dismissed
        {
            (on.since, on.state) = (now, State::Resting);
        }
    }

    /// A button went down, a menu opened or something is dragged.
    pub fn dismiss(&mut self) {
        if let Some(on) = &mut self.on {
            on.state = State::Dismissed;
        }
    }

    /// The link to prepare a preview for, or to show one for.
    pub fn link(&self) -> Option<&WholeLink> {
        let on = self.on.as_ref();
        on.filter(|on| on.state != State::Dismissed)
            .map(|on| &on.link)
    }

    pub fn is_open(&self) -> bool {
        self.on.is_some_and(|on| on.state == State::Open)
    }

    /// How long until this has to be asked again.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let on = self.on.filter(|on| on.state == State::Resting)?;
        let rested = now.saturating_duration_since(on.since);
        let next = if rested < DELAY { DELAY } else { DELAY + SLOW };
        next.checked_sub(rested).filter(|wait| !wait.is_zero())
    }

    /// Opens it if it is time and there is something to show. Later on it opens in any case.
    /// Returns whether it is open.
    pub fn open(&mut self, now: Instant, ready: bool) -> bool {
        let Some(on) = &mut self.on else { return false };
        if on.state == State::Resting {
            let rested = now.saturating_duration_since(on.since);
            if rested >= DELAY && ready || rested >= DELAY + SLOW {
                on.state = State::Open;
            }
        }
        on.state == State::Open
    }
}

#[cfg(test)]
pub mod tests {
    use frakreader_model::{Point, WebAddress};

    use super::*;

    pub fn target(page: usize) -> Destination {
        Destination {
            page,
            point: Some(Point { x: 50.0, y: 100.0 }),
            zoom: None,
        }
    }

    pub fn link(left: f32, top: f32, right: f32, to: usize) -> Link {
        Link {
            bounds: Rect {
                left,
                top,
                right,
                bottom: top + 10.0,
            },
            target: Target::Page(target(to)),
        }
    }

    fn id(index: usize) -> LinkId {
        LinkId {
            document: DocumentId(1),
            origin: crate::page::Origin::Document,
            page: 0,
            index,
        }
    }

    fn links() -> Vec<Link> {
        vec![
            link(50.0, 100.0, 90.0, 7),
            // Over two lines.
            link(400.0, 100.0, 500.0, 8),
            link(50.0, 112.0, 80.0, 8),
            // The same target again, further on in that line.
            link(200.0, 112.0, 240.0, 8),
            // And in the next one, but further down.
            link(50.0, 200.0, 90.0, 8),
        ]
    }

    #[test]
    fn both_parts_of_a_link_over_two_lines_are_one_link() {
        let links = links();
        let whole = |i| WholeLink::new(id(i), &links).unwrap();
        assert_eq!(whole(1), whole(2));
        assert_eq!((whole(1).first, whole(1).last), (1, 2));
        assert_eq!(whole(1).parts().count(), 2);
        for alone in [0, 3, 4] {
            assert_eq!((whole(alone).first, whole(alone).last), (alone, alone));
        }
        assert_eq!(WholeLink::new(id(9), &links), None);
        let web = Link {
            target: Target::Web(WebAddress::new("https://a.org").unwrap()),
            ..links[0].clone()
        };
        assert_eq!(WholeLink::new(id(0), &[web]), None, "no preview of the web");
    }

    struct Test {
        hover: Hover,
        now: Instant,
        links: Vec<Link>,
    }

    impl Test {
        fn new() -> Self {
            Self {
                hover: Hover::default(),
                now: Instant::now(),
                links: links(),
            }
        }

        fn point(&mut self, link: Option<usize>) {
            let link = link.and_then(|i| WholeLink::new(id(i), &self.links));
            self.hover.point(link, self.now);
        }

        /// Whether it is open after this many milliseconds, with something to show or not.
        fn open_after(&mut self, wait: u64, ready: bool) -> bool {
            self.now += Duration::from_millis(wait);
            self.hover.open(self.now, ready)
        }
    }

    #[test]
    fn it_opens_after_a_while_and_closes_when_the_cursor_leaves() {
        let mut test = Test::new();
        test.point(Some(0));
        assert!(test.hover.link().is_some(), "it is prepared at once");
        assert!(!test.open_after(299, true));
        assert_eq!(test.hover.wait(test.now), Some(Duration::from_millis(1)));
        assert!(test.open_after(1, true));
        assert_eq!(test.hover.wait(test.now), None);
        test.point(None);
        assert!(!test.open_after(1000, true));
        assert!(test.hover.link().is_none(), "the work is dropped");
    }

    #[test]
    fn another_link_begins_anew_and_the_second_line_of_the_same_does_not() {
        let mut test = Test::new();
        test.point(Some(0));
        test.now += Duration::from_millis(200);
        test.point(Some(1));
        assert!(!test.open_after(200, true));
        test.point(Some(2));
        assert!(test.open_after(100, true), "the same link");
        test.point(Some(1));
        assert!(test.hover.is_open());
        test.point(Some(3));
        assert!(!test.hover.is_open(), "the same target from another place");
    }

    #[test]
    fn nothing_empty_is_shown_unless_it_takes_long() {
        let mut test = Test::new();
        test.point(Some(0));
        assert!(!test.open_after(400, false));
        assert_eq!(test.hover.wait(test.now), Some(Duration::from_millis(400)));
        assert!(!test.open_after(399, false));
        assert!(test.open_after(1, false));
        // Once it is open it stays so.
        assert!(test.open_after(10, false));
    }

    #[test]
    fn a_press_closes_it_until_the_link_is_left_and_scrolling_only_delays_it() {
        let mut test = Test::new();
        test.point(Some(0));
        assert!(test.open_after(300, true));
        test.hover.restart(test.now);
        assert!(!test.hover.is_open());
        assert!(!test.open_after(299, true));
        assert!(test.open_after(1, true));

        test.hover.dismiss();
        assert!(!test.hover.is_open() && test.hover.link().is_none());
        test.hover.restart(test.now);
        test.point(Some(0));
        assert!(!test.open_after(9999, true), "it stays closed");
        assert_eq!(test.hover.wait(test.now), None);
        test.point(None);
        test.point(Some(0));
        assert!(test.open_after(300, true));
    }

    #[test]
    fn nothing_happens_without_a_link() {
        let mut hover = Hover::default();
        let now = Instant::now();
        hover.dismiss();
        hover.restart(now);
        assert!(!hover.open(now + SLOW * 9, true));
        assert!(!hover.point(None, now));
    }
}
