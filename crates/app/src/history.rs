//! Where the reader came from, as in a web browser.

use std::collections::VecDeque;

/// Older places are forgotten.
const LIMIT: usize = 200;

/// `T` is a place. The place the reader is at now is not in here: it changes with every
/// scroll, and is handed over when it is left.
#[derive(Debug)]
pub struct History<T> {
    back: VecDeque<T>,
    forward: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            back: VecDeque::new(),
            forward: Vec::new(),
        }
    }
}

impl<T> History<T> {
    /// A jump leads away from here. There is nothing to go forward to any more.
    pub fn leave(&mut self, here: T) {
        self.forward.clear();
        self.push_back(here);
    }

    fn push_back(&mut self, place: T) {
        if self.back.len() == LIMIT {
            self.back.pop_front();
        }
        self.back.push_back(place);
    }

    pub fn back(&mut self, here: T) -> Option<T> {
        let place = self.back.pop_back()?;
        self.forward.push(here);
        Some(place)
    }

    pub fn forward(&mut self, here: T) -> Option<T> {
        let place = self.forward.pop()?;
        self.push_back(here);
        Some(place)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.back.iter_mut().chain(&mut self.forward)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader who is at a numbered place.
    #[derive(Default)]
    struct Reader {
        history: History<usize>,
        at: usize,
    }

    impl Reader {
        fn jump(&mut self, to: usize) {
            self.history.leave(self.at);
            self.at = to;
        }
        fn back(&mut self) -> bool {
            let place = self.history.back(self.at);
            self.at = place.unwrap_or(self.at);
            place.is_some()
        }
        fn forward(&mut self) -> bool {
            let place = self.history.forward(self.at);
            self.at = place.unwrap_or(self.at);
            place.is_some()
        }
    }

    #[test]
    fn back_and_forward_retrace_the_jumps() {
        let mut reader = Reader::default();
        assert!(!reader.back() && !reader.forward());
        for to in 1..=3 {
            reader.jump(to);
        }
        for expected in [2, 1, 0] {
            assert!(reader.back());
            assert_eq!(reader.at, expected);
        }
        assert!(!reader.back() && !reader.history.can_go_back());
        for expected in [1, 2, 3] {
            assert!(reader.forward());
            assert_eq!(reader.at, expected);
        }
        assert!(!reader.forward() && !reader.history.can_go_forward());
    }

    #[test]
    fn scrolling_after_a_jump_changes_the_place_to_come_forward_to() {
        let mut reader = Reader::default();
        reader.jump(10);
        reader.at = 11; // scrolls
        reader.back();
        reader.at = 5; // scrolls
        reader.forward();
        assert_eq!(reader.at, 11);
        reader.back();
        assert_eq!(reader.at, 5);
    }

    #[test]
    fn a_new_jump_ends_the_way_forward() {
        let mut reader = Reader::default();
        reader.jump(1);
        reader.jump(2);
        reader.back();
        reader.jump(7);
        assert!(!reader.forward());
        reader.back();
        assert_eq!(reader.at, 1);
    }

    #[test]
    fn only_so_many_places_are_kept() {
        let mut reader = Reader::default();
        for to in 1..=5 * LIMIT {
            reader.jump(to);
        }
        let mut steps = 0;
        while reader.back() {
            steps += 1;
        }
        assert_eq!((steps, reader.at), (LIMIT, 4 * LIMIT));
        while reader.forward() {}
        assert_eq!(reader.at, 5 * LIMIT);
    }
}
