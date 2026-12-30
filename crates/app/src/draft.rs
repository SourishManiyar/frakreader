//! The outline while the user changes it. Nothing of it is in the paper before it is applied, and then
//! all of it is one step. Until then it has an order of undo of its own. What each change makes of the
//! levels is decided in `frakreader_analysis::outline`.

use frakreader_analysis::outline::{Edit, end};
use frakreader_model::OutlineItem;

/// What can be typed into an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    /// The number of the page where it leads.
    Page,
    /// How far that is below the top of the page, in points.
    Height,
}

impl Field {
    pub fn next(self) -> Self {
        match self {
            Self::Title => Self::Page,
            Self::Page => Self::Height,
            Self::Height => Self::Title,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Draft {
    /// The outline that there was.
    start: Vec<OutlineItem>,
    items: Vec<OutlineItem>,
    done: Vec<Edit>,
    undone: Vec<Edit>,
    /// The entry that the buttons are about.
    at: usize,
    /// How far the entries are scrolled, in logical pixels.
    pub offset: f32,
    /// The user has asked for the outline that is made from the headings.
    pub is_inferred: bool,
    /// The user was told that the changes are not applied, and has done nothing since.
    pub is_warned: bool,
    /// The keyboard was at the pages before.
    pub from_pages: bool,
}

impl Draft {
    pub fn new(items: &[OutlineItem], at: usize) -> Self {
        Self {
            start: items.to_vec(),
            items: items.to_vec(),
            done: Vec::new(),
            undone: Vec::new(),
            at,
            offset: 0.0,
            is_inferred: false,
            is_warned: false,
            from_pages: false,
        }
    }

    pub fn items(&self) -> &[OutlineItem] {
        &self.items
    }

    /// The entry that is chosen, if there is any.
    pub fn at(&self) -> Option<usize> {
        let last = self.items.len().checked_sub(1)?;
        Some(self.at.min(last))
    }

    pub fn choose(&mut self, item: usize) {
        self.at = item;
    }

    pub fn has_children(&self, item: usize) -> bool {
        end(&self.items, item) > item + 1
    }

    /// Whether applying it would change something.
    pub fn is_changed(&self) -> bool {
        self.items != self.start
    }

    /// Changes it in one step, and chooses the entry that this is about.
    pub fn change(&mut self, edit: Edit) {
        edit.apply(&mut self.items);
        self.at = edit.about();
        self.done.push(edit);
        self.undone.clear();
        self.is_warned = false;
    }

    /// Puts another outline in its place, in one step. Returns whether that is another one.
    pub fn replace(&mut self, items: &[OutlineItem]) -> bool {
        let Some(edit) = Edit::between(&self.items, items) else {
            return false;
        };
        let at = self.at().and_then(|at| edit.moved(at));
        self.change(edit);
        self.at = at.unwrap_or(0);
        true
    }

    /// The outline that there was, in one step.
    pub fn reload(&mut self) {
        let start = self.start.clone();
        self.replace(&start);
        self.is_inferred = false;
    }

    pub fn can_step(&self, again: bool) -> bool {
        !if again { &self.undone } else { &self.done }.is_empty()
    }

    /// Takes the last change back, or with `again` does it once more. Returns whether there was one.
    pub fn step(&mut self, again: bool) -> bool {
        let edit = if again {
            self.undone.pop()
        } else {
            self.done.pop()
        };
        let Some(edit) = edit else {
            return false;
        };
        let way = if again { edit.clone() } else { edit.inverse() };
        way.apply(&mut self.items);
        self.at = way.about();
        self.is_warned = false;
        let other = if again {
            &mut self.done
        } else {
            &mut self.undone
        };
        other.push(edit);
        true
    }

    /// All changes as one, of the outline that is `shown` now. That may have become another one
    /// meanwhile, in another tab.
    pub fn edit(&self, shown: &[OutlineItem]) -> Option<Edit> {
        if shown == self.start {
            Edit::of_steps(&self.start, &self.items, &self.done)
        } else {
            Edit::between(shown, &self.items)
        }
    }
}

#[cfg(test)]
mod tests;
