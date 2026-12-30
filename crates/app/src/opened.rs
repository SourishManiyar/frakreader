//! What Esc closes first: what was opened last. Menus, questions and the settings are not here, as they
//! cover everything else and always come first.

/// Something that can be open over the pages or beside them, or that has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Open {
    Selection,
    Search,
    /// The graph covers the pages.
    LargeGraph,
    /// The sentences of an arrow of the graph.
    Arrow,
    /// The keyboard is in a part of the window beside the pages, such as a list.
    Part,
    /// The outline is being changed.
    Editing,
    /// The keyboard is at a reference.
    Reference,
    Box,
}

impl Open {
    /// In this order, if several are opened at once.
    const ALL: [Self; 8] = [
        Self::Selection,
        Self::Search,
        Self::LargeGraph,
        Self::Arrow,
        Self::Part,
        Self::Editing,
        Self::Reference,
        Self::Box,
    ];
}

/// What is open in a tab, in the order in which it was opened.
#[derive(Clone, Debug, Default)]
pub struct Opened(Vec<Open>);

impl Opened {
    /// Called whenever something may have been opened or closed.
    pub fn note(&mut self, is_open: impl Fn(Open) -> bool) {
        self.0.retain(|open| is_open(*open));
        let new = Open::ALL.into_iter().filter(|open| is_open(*open));
        for open in new {
            if !self.0.contains(&open) {
                self.0.push(open);
            }
        }
    }

    pub fn last(&self) -> Option<Open> {
        self.0.last().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_opened_last_closes_first() {
        let mut opened = Opened::default();
        let mut now = vec![Open::Box];
        opened.note(|open| now.contains(&open));
        now.push(Open::Search);
        opened.note(|open| now.contains(&open));
        assert_eq!(
            opened.last(),
            Some(Open::Search),
            "though the box is above it"
        );
        now.retain(|open| *open != Open::Search);
        opened.note(|open| now.contains(&open));
        assert_eq!(opened.last(), Some(Open::Box));
        opened.note(|_| false);
        assert_eq!(opened.last(), None);
    }

    #[test]
    fn what_opens_at_once_closes_from_the_front() {
        let mut opened = Opened::default();
        opened.note(|open| matches!(open, Open::Box | Open::Search));
        assert_eq!(opened.last(), Some(Open::Box));
    }
}
