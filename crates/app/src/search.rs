//! A search in one document: what is looked for, which pages have been read, and which match
//! is the current one. Where matches are on a page is found out by `frakreader-analysis`.
//!
//! The text of all pages is kept while the search is open, in the short form in which it is
//! compared. That is about 3 kB for a page.

use std::collections::HashMap;

use frakreader_analysis::{Query, TextLayer};
use frakreader_model::Rect;

/// Pages read at a time, so that rendering can go in between.
const AT_ONCE: usize = 64;

/// One match: the page, and its number among those on that page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub page: usize,
    pub number: usize,
}

/// Which match to go to, once the pages up to it have been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// This one, or the first after it. It lies just below the place where the search began.
    First(Match),
    Next,
    Previous,
}

pub struct Search {
    pub typed: String,
    query: Query,
    /// The text of each page once it has been read.
    texts: Vec<Option<Box<str>>>,
    /// The matches on each page, 0 for those not read yet.
    counts: Vec<usize>,
    /// The page on which the search began.
    start: usize,
    /// How far down that page the window began, in points.
    pub top: f32,
    /// All pages from the start up to this many have been asked for.
    asked: usize,
    step: Option<Step>,
    current: Option<Match>,
    /// The current match has to be brought into view.
    pub to_show: bool,
    /// Going back leads to where the reader was before the first match. More matches do not
    /// add to the history.
    pub can_go_back: bool,
    /// Where the matches are on the pages in view.
    areas: HashMap<usize, Vec<Vec<Rect>>>,
}

/// What to tell the user beside the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Nothing,
    /// Nothing found so far.
    Reading,
    /// The number of the current match, from 1, and of all so far.
    Found(Option<usize>, usize),
    NotFound,
    /// The document has no text at all.
    Scan,
}

impl Search {
    pub fn new(pages: usize, start: usize) -> Self {
        Self {
            typed: String::new(),
            query: Query::default(),
            texts: vec![None; pages],
            counts: vec![0; pages],
            start: start.min(pages.saturating_sub(1)),
            top: 0.0,
            asked: 0,
            step: None,
            current: None,
            to_show: false,
            can_go_back: false,
            areas: HashMap::new(),
        }
    }

    /// The page on which the search began, and what is looked for.
    pub fn start(&self) -> (usize, &Query) {
        (self.start, &self.query)
    }

    /// Looks for something else. `first` says which match is the first one below the place
    /// where the reader was.
    pub fn look_for(&mut self, typed: String, first: impl FnOnce(&Query) -> Match) {
        self.typed = typed;
        let query = Query::new(&self.typed);
        if query == self.query {
            return; // only a space more
        }
        self.query = query;
        for (count, text) in self.counts.iter_mut().zip(&self.texts) {
            *count = text.as_ref().map_or(0, |text| self.query.count(text));
        }
        self.areas.clear();
        self.current = None;
        self.step = (!self.query.is_empty()).then(|| Step::First(first(&self.query)));
        self.take_step();
    }

    pub fn has_read(&self, page: usize) -> bool {
        self.texts.get(page).is_none_or(Option::is_some)
    }

    /// The text of a page, see [`TextLayer::searchable`].
    pub fn add(&mut self, page: usize, text: String) {
        if let Some(place) = self.texts.get_mut(page)
            && place.is_none()
        {
            self.counts[page] = self.query.count(&text);
            *place = Some(text.into());
            self.take_step();
        }
    }

    /// The pages to read next, starting where the search began.
    pub fn next_pages(&mut self) -> Vec<usize> {
        let pages = self.texts.len();
        let mut next = Vec::new();
        while self.asked < pages && next.len() < AT_ONCE {
            let page = (self.start + self.asked) % pages;
            self.asked += 1;
            if !self.has_read(page) {
                next.push(page);
            }
        }
        next
    }

    /// Some that were asked for never came, as when the document was closed meanwhile.
    pub fn ask_again(&mut self) {
        self.asked = 0;
    }

    pub fn is_complete(&self) -> bool {
        self.texts.iter().all(Option::is_some)
    }

    pub fn next(&mut self, forward: bool) {
        if self.query.is_empty() {
            return;
        }
        self.step = Some(match (self.current, forward) {
            (None, _) => Step::First(Match {
                page: self.start,
                number: 0,
            }),
            (_, true) => Step::Next,
            (_, false) => Step::Previous,
        });
        self.take_step();
    }

    /// Goes on to the match that was asked for, unless pages before it are still to be read.
    fn take_step(&mut self) {
        let Some(step) = self.step else { return };
        let pages = self.counts.len();
        if pages == 0 {
            return;
        }
        let at = match (step, self.current) {
            (Step::First(from), _) | (_, Some(from)) => from,
            (_, None) => return,
        };
        let count = |page: usize| self.counts[page];
        // On the page where it starts, only some of the matches come after it.
        let here = match step {
            Step::First(_) => Some(at.number).filter(|number| *number < count(at.page)),
            Step::Next => Some(at.number + 1).filter(|number| *number < count(at.page)),
            Step::Previous => at.number.checked_sub(1),
        };
        if !self.has_read(at.page) {
            return;
        }
        let mut found = here.map(|number| (at.page, number));
        // Once around, back to where it started, where the others are.
        for distance in 1..=pages {
            if found.is_some() {
                break;
            }
            let back = step == Step::Previous;
            let page = (at.page + if back { pages - distance } else { distance }) % pages;
            if !self.has_read(page) {
                return;
            }
            let number = if back {
                count(page).checked_sub(1)
            } else {
                Some(0)
            };
            found = number.filter(|_| count(page) > 0).map(|n| (page, n));
        }
        self.step = None;
        if let Some((page, number)) = found {
            self.current = Some(Match { page, number });
            self.to_show = true;
        }
    }

    pub fn current(&self) -> Option<Match> {
        self.current
    }

    pub fn status(&self) -> Status {
        let total: usize = self.counts.iter().sum();
        let is_complete = self.is_complete();
        // Also before anything is typed, which would be in vain.
        if is_complete
            && self
                .texts
                .iter()
                .flatten()
                .all(|text| text.trim().is_empty())
        {
            return Status::Scan;
        }
        if self.query.is_empty() {
            return Status::Nothing;
        }
        if total > 0 {
            let number = |current: Match| {
                self.counts[..current.page].iter().sum::<usize>() + current.number + 1
            };
            return Status::Found(self.current.map(number), total);
        }
        if is_complete {
            Status::NotFound
        } else {
            Status::Reading
        }
    }

    /// Finds the matches on a page that is in view, unless they are known.
    pub fn locate(&mut self, page: usize, layer: &TextLayer) {
        if !self.areas.contains_key(&page) {
            let matches = layer.find(&self.query).into_iter();
            let areas = matches.map(|range| layer.areas(range)).collect();
            self.areas.insert(page, areas);
        }
    }

    /// Forgets where the matches are on other pages.
    pub fn keep_only(&mut self, keep: impl Fn(usize) -> bool) {
        self.areas.retain(|page, _| keep(*page));
    }

    /// Where the matches are on a page, if that is known. One divided over two lines has two
    /// areas.
    pub fn on_page(&self, page: usize) -> &[Vec<Rect>] {
        self.areas.get(&page).map_or(&[], Vec::as_slice)
    }

    /// The bytes of all text that is kept.
    pub fn bytes(&self) -> usize {
        self.texts.iter().flatten().map(|text| text.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(page: usize, number: usize) -> Match {
        Match { page, number }
    }

    /// Six pages, with matches of "ab" as given. The search began on page 2.
    fn search(counts: [usize; 6], read: &[usize]) -> Search {
        let mut search = Search::new(6, 2);
        search.look_for("ab".into(), |_| from(2, 1));
        for page in read {
            search.add(*page, "ab ".repeat(counts[*page]));
        }
        search
    }

    fn at(search: &Search) -> Option<(usize, usize)> {
        search.current().map(|m| (m.page, m.number))
    }

    const ALL: [usize; 6] = [2, 3, 4, 5, 0, 1];
    const COUNTS: [usize; 6] = [0, 2, 3, 0, 1, 0];

    #[test]
    fn it_begins_after_the_place_of_the_reader_and_goes_around() {
        let mut search = search(COUNTS, &ALL);
        assert_eq!(
            search.status(),
            Status::Found(Some(4), 6),
            "one is above it"
        );
        let mut seen = vec![at(&search).unwrap()];
        for _ in 0..6 {
            search.next(true);
            seen.push(at(&search).unwrap());
        }
        assert_eq!(
            seen,
            [(2, 1), (2, 2), (4, 0), (1, 0), (1, 1), (2, 0), (2, 1)]
        );
        for expected in seen.iter().rev().skip(1) {
            search.next(false);
            assert_eq!(at(&search), Some(*expected));
        }
    }

    #[test]
    fn it_does_not_jump_over_pages_that_are_still_to_be_read() {
        let mut search = search(COUNTS, &[4]);
        assert_eq!(
            (at(&search), search.status()),
            (None, Status::Found(None, 1))
        );
        search.add(2, "nothing".into());
        assert_eq!(at(&search), None, "page 3 may have one");
        search.add(3, String::new());
        assert_eq!(at(&search), Some((4, 0)));
        search.next(false);
        assert_eq!(at(&search), Some((4, 0)), "pages before it are missing");
        search.add(0, String::new());
        search.add(1, "ab".into());
        assert_eq!(at(&search), Some((1, 0)));
    }

    #[test]
    fn the_only_match_is_also_the_next_one() {
        for skipped in [0, 1] {
            let mut search = Search::new(3, 1);
            search.look_for("ab".into(), |_| from(1, skipped));
            for (page, text) in [(1, "ab"), (2, ""), (0, "")] {
                search.add(page, text.into());
            }
            assert_eq!(at(&search), Some((1, 0)));
            search.to_show = false;
            search.next(true);
            assert_eq!(at(&search), Some((1, 0)));
            assert!(search.to_show, "the reader may have scrolled away");
        }
    }

    #[test]
    fn typing_more_starts_again_from_the_same_place() {
        let mut search = Search::new(2, 0);
        search.look_for("a".into(), |_| from(0, 0));
        search.add(0, "a b abc".into());
        search.add(1, "abd".into());
        assert_eq!(search.status(), Status::Found(Some(1), 3));
        search.look_for("ab".into(), |_| from(0, 0));
        assert_eq!(
            (at(&search), search.status()),
            (Some((0, 0)), Status::Found(Some(1), 2))
        );
        search.next(true);
        search.look_for("ab ".into(), |_| panic!("nothing else is looked for"));
        assert_eq!(at(&search), Some((1, 0)));
        search.look_for("abx".into(), |_| from(0, 0));
        assert_eq!((at(&search), search.status()), (None, Status::NotFound));
        search.look_for(String::new(), |_| from(0, 0));
        assert_eq!(search.status(), Status::Nothing);
        search.next(true);
        assert_eq!(at(&search), None);
    }

    #[test]
    fn every_page_is_read_once_beginning_where_the_reader_is() {
        let mut search = Search::new(150, 30);
        search.add(31, String::new());
        let mut pages = Vec::new();
        loop {
            let next = search.next_pages();
            if next.is_empty() {
                break;
            }
            assert!(next.len() <= AT_ONCE);
            pages.extend(next);
        }
        assert_eq!(pages[..3], [30, 32, 33]);
        pages.sort_unstable();
        let expected: Vec<usize> = (0..150).filter(|page| *page != 31).collect();
        assert_eq!(pages, expected);
    }

    #[test]
    fn a_scan_is_told_from_a_text_without_matches() {
        let mut search = Search::new(2, 0);
        search.look_for("ab".into(), |_| from(0, 0));
        search.add(0, String::new());
        assert_eq!(search.status(), Status::Reading);
        search.add(1, " ".into());
        assert_eq!(search.status(), Status::Scan);
        let mut empty = Search::new(0, 0);
        assert!(empty.next_pages().is_empty() && empty.is_complete());
        empty.look_for("ab".into(), |_| from(0, 0));
        empty.next(false);
        assert_eq!(empty.current(), None);
    }
}
