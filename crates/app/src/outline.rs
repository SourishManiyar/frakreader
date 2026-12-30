//! The outline of a document as a tree that folds. Only decides what is listed. The window
//! draws it. How the user can change it is in `frakreader_analysis::outline`.

use std::collections::HashSet;

use frakreader_analysis::outline::{self, Edit};
use frakreader_model::{OutlineItem, Target};

/// Longer outlines start with only their top level open.
const OPEN_AT_FIRST: usize = 60;

/// By what an entry is known again that was gone for a while.
type Key = (String, Option<(usize, Option<u32>)>);

fn key(item: &OutlineItem) -> Key {
    let place = match &item.target {
        Some(Target::Page(to)) => Some((to.page, to.point.map(|point| point.y.to_bits()))),
        _ => None,
    };
    (item.title.clone(), place)
}

/// What an index has found, but only places on the pages that there are.
pub fn on_pages(items: &[OutlineItem], pages: usize) -> Vec<OutlineItem> {
    let there = |item: &&OutlineItem| match &item.target {
        Some(Target::Page(to)) => to.page < pages,
        _ => false,
    };
    items.iter().filter(there).cloned().collect()
}

pub struct Outline {
    /// What is shown.
    items: Vec<OutlineItem>,
    /// That of the paper itself, if the user has changed it.
    own: Option<Vec<OutlineItem>>,
    /// That was made from the headings, as the document brings none.
    is_inferred: bool,
    folded: HashSet<usize>,
    /// Entries that were folded when they were deleted. They may come back.
    folded_before: HashSet<Key>,
    /// The entries that are not inside a folded one.
    rows: Vec<usize>,
}

impl Outline {
    pub fn new(items: Vec<OutlineItem>) -> Self {
        let mut outline = Self {
            items,
            own: None,
            is_inferred: false,
            folded: HashSet::new(),
            folded_before: HashSet::new(),
            rows: Vec::new(),
        };
        outline.fold_at_first();
        outline
    }

    fn fold_at_first(&mut self) {
        self.folded.clear();
        if self.items.len() > OPEN_AT_FIRST {
            let all = 0..self.items.len();
            self.folded = all.filter(|item| self.has_children(*item)).collect();
        }
        self.list_rows();
    }

    /// The paper brings no outline, and this one was made from its headings. Only places on its
    /// `pages` count. What the user has made of it meanwhile stays.
    pub fn infer(&mut self, items: &[OutlineItem], pages: usize) {
        let items = on_pages(items, pages);
        self.is_inferred = true;
        match &mut self.own {
            Some(own) => *own = items,
            None => {
                self.items = items;
                self.fold_at_first();
            }
        }
    }

    /// The PDF has this one now.
    pub fn written(&mut self, items: Vec<OutlineItem>) {
        self.is_inferred = false;
        self.own = (self.items != items).then_some(items);
    }

    /// The entries that are folded now, by their number.
    pub fn folded(&self) -> Vec<usize> {
        let all = (0..self.items.len()).filter(|item| self.is_folded(*item));
        all.filter(|item| self.has_children(*item)).collect()
    }

    /// Whether the document brings none.
    pub fn is_missing(&self) -> bool {
        self.own().is_empty()
    }

    /// The outline of the paper itself, before the user changed anything.
    pub fn own(&self) -> &[OutlineItem] {
        self.own.as_ref().unwrap_or(&self.items)
    }

    pub fn items(&self) -> &[OutlineItem] {
        &self.items
    }

    /// Whether the user has changed it.
    pub fn is_edited(&self) -> bool {
        self.own.is_some()
    }

    /// Whether that of the paper itself was made from its headings.
    pub fn is_inferred(&self) -> bool {
        self.is_inferred
    }

    /// The user has made this of it, or has gone back to that of the paper itself. What is folded
    /// stays so. `edit` is how it has changed, if that is known.
    pub fn show(&mut self, edited: Option<&[OutlineItem]>, edit: Option<&Edit>) {
        let new = edited.unwrap_or_else(|| self.own()).to_vec();
        let found = match edit {
            Some(_) => None,
            None => Edit::between(&self.items, &new),
        };
        let old = std::mem::replace(&mut self.items, new);
        match (edited, &self.own) {
            (None, _) => self.own = None,
            (Some(_), None) => self.own = Some(old.clone()),
            _ => {}
        }
        if let Some(edit) = edit.or(found.as_ref()) {
            self.follow(&old, edit);
        }
    }

    fn follow(&mut self, old: &[OutlineItem], edit: &Edit) {
        let went: Vec<Option<usize>> = (0..old.len()).map(|item| edit.moved(item)).collect();
        if !old.is_empty() && went.iter().all(Option::is_none) {
            self.fold_at_first();
            return;
        }
        for item in std::mem::take(&mut self.folded) {
            match went.get(item).copied().flatten() {
                Some(to) => drop(self.folded.insert(to)),
                None => drop(self.folded_before.insert(key(&old[item]))),
            }
        }
        if !self.folded_before.is_empty() {
            let mut is_new = vec![true; self.items.len()];
            went.iter().flatten().for_each(|to| is_new[*to] = false);
            for (item, own) in self.items.iter().enumerate() {
                if is_new[item] && self.folded_before.remove(&key(own)) {
                    self.folded.insert(item);
                }
            }
        }
        self.list_rows();
    }

    /// The row of an entry, or of the folded one that hides it.
    pub fn row_of(&self, item: usize) -> Option<usize> {
        self.rows.partition_point(|row| *row <= item).checked_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn item(&self, item: usize) -> Option<&OutlineItem> {
        self.items.get(item)
    }

    /// The listed entries, from top to bottom.
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    pub fn has_children(&self, item: usize) -> bool {
        match (self.items.get(item), self.items.get(item + 1)) {
            (Some(item), Some(next)) => next.level > item.level,
            _ => false,
        }
    }

    pub fn is_folded(&self, item: usize) -> bool {
        self.folded.contains(&item)
    }

    pub fn toggle(&mut self, item: usize) {
        if self.has_children(item) && !self.folded.remove(&item) {
            self.folded.insert(item);
        }
        self.list_rows();
    }

    /// Whether there is anything to unfold, or with `fold` to fold.
    pub fn can_fold_all(&self, fold: bool) -> bool {
        let mut all = 0..self.items.len();
        all.any(|item| self.has_children(item) && self.is_folded(item) != fold)
    }

    /// Folds every entry, or unfolds it.
    pub fn fold_all(&mut self, fold: bool) {
        let all = 0..self.items.len();
        self.folded = all
            .filter(|item| fold && self.has_children(*item))
            .collect();
        self.folded_before.clear();
        self.list_rows();
    }

    fn list_rows(&mut self) {
        self.rows.clear();
        // The level of the folded entry we are inside of.
        let mut hidden_below = None;
        for (index, item) in self.items.iter().enumerate() {
            if hidden_below.is_some_and(|level| item.level > level) {
                continue;
            }
            self.rows.push(index);
            hidden_below = self.folded.contains(&index).then_some(item.level);
        }
    }

    /// The row of the section at this height of a page: the last one that starts at or
    /// before it, or the folded entry that hides it.
    pub fn current_row(&self, page: usize, y: f64) -> Option<usize> {
        self.row_of(outline::last_begun(&self.items, page, y)?)
    }
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Destination, Point};

    use super::*;

    /// Entries given by level, page and height. The title is the number.
    fn outline(entries: &[(u16, usize, f32)]) -> Outline {
        let item = |(index, (level, page, y)): (usize, &(u16, usize, f32))| OutlineItem {
            title: index.to_string(),
            level: *level,
            target: Some(Target::Page(Destination {
                page: *page,
                point: Some(Point { x: 0.0, y: *y }),
                zoom: None,
            })),
        };
        Outline::new(entries.iter().enumerate().map(item).collect())
    }

    fn paper() -> Outline {
        outline(&[
            (0, 0, 100.0),
            (1, 0, 500.0),
            (2, 1, 50.0),
            (1, 1, 300.0),
            (0, 2, 100.0),
            (0, 2, 400.0),
        ])
    }

    #[test]
    fn folding_hides_everything_below() {
        let mut outline = paper();
        assert_eq!(outline.rows(), [0, 1, 2, 3, 4, 5]);
        outline.toggle(1);
        assert_eq!(outline.rows(), [0, 1, 3, 4, 5]);
        outline.toggle(0);
        assert_eq!(outline.rows(), [0, 4, 5]);
        outline.toggle(0);
        assert_eq!(outline.rows(), [0, 1, 3, 4, 5], "1 is still folded");
        // Nothing to fold.
        outline.toggle(5);
        outline.toggle(99);
        assert_eq!(outline.rows(), [0, 1, 3, 4, 5]);
        assert!(!outline.is_folded(5) && !outline.is_folded(99));
    }

    #[test]
    fn the_current_section_is_the_last_one_begun() {
        let outline = paper();
        for ((page, y), row) in [
            ((0, 0.0), None),
            ((0, 99.5), Some(0)),
            ((0, 499.0), Some(1)),
            ((0, 498.0), Some(0)),
            ((1, 0.0), Some(1)),
            ((1, 300.0), Some(3)),
            ((2, 399.0), Some(5)),
            ((9, 0.0), Some(5)),
        ] {
            assert_eq!(outline.current_row(page, y), row, "{page} {y}");
        }
    }

    #[test]
    fn a_folded_entry_stands_for_the_sections_inside() {
        let mut outline = paper();
        outline.toggle(0);
        assert_eq!(outline.current_row(1, 400.0), Some(0));
        assert_eq!(outline.current_row(2, 100.0), Some(1));
    }

    #[test]
    fn entries_in_any_order_or_without_a_target_do_no_harm() {
        let mut items = outline(&[(0, 5, 0.0), (0, 1, 0.0), (0, 3, 0.0)]).items;
        items.push(OutlineItem {
            title: "nowhere".into(),
            level: 0,
            target: None,
        });
        let outline = Outline::new(items);
        assert_eq!(outline.current_row(2, 0.0), Some(1));
        assert_eq!(outline.current_row(6, 0.0), Some(0));
        assert_eq!(Outline::new(Vec::new()).current_row(0, 0.0), None);
    }

    #[test]
    fn an_inferred_outline_leads_only_to_pages_that_there_are() {
        let items = outline(&[(0, 0, 0.0), (1, 4, 0.0), (0, 9, 0.0)]).items;
        let mut inferred = Outline::new(Vec::new());
        assert!(inferred.is_missing() && !inferred.is_inferred());
        inferred.infer(&items, 5);
        assert_eq!(
            (inferred.rows(), inferred.is_inferred()),
            (&[0, 1][..], true)
        );
        assert!(inferred.has_children(0) && !inferred.is_empty() && !inferred.is_edited());
        assert!(!Outline::new(items).is_inferred());
    }

    /// The titles of what is listed.
    fn listed(outline: &Outline) -> String {
        let titles = outline.rows().iter().map(|row| &*outline.items[*row].title);
        titles.collect()
    }

    fn change(outline: &mut Outline, edit: Option<Edit>) -> Edit {
        let edit = edit.unwrap();
        let mut items = outline.items().to_vec();
        edit.apply(&mut items);
        outline.show(Some(&items), Some(&edit));
        edit
    }

    #[test]
    fn what_is_folded_stays_so_through_every_change_and_back() {
        let mut own = paper();
        own.toggle(1);
        assert_eq!(listed(&own), "01345");
        let before = own.items().to_vec();
        // The second part goes first, and is still folded.
        let moved = change(&mut own, outline::down(&before, 1));
        assert_eq!((listed(&own), own.is_folded(2)), ("03145".into(), true));
        assert!(own.is_edited());
        let edit = outline::remove(own.items(), 2, true);
        let gone = change(&mut own, edit);
        assert_eq!(listed(&own), "0345");
        // Taken back, both.
        for edit in [gone, moved] {
            let mut items = own.items().to_vec();
            edit.inverse().apply(&mut items);
            let edited = (items != before).then_some(&items[..]);
            own.show(edited, Some(&edit.inverse()));
        }
        assert_eq!((listed(&own), own.is_folded(1)), ("01345".into(), true));
        assert!(!own.is_edited());
        assert_eq!(own.items(), before);
    }

    /// Two entries may have the same words. Only the one that was folded comes back so.
    #[test]
    fn an_entry_comes_back_folded_only_if_it_was() {
        let twins = [
            (0, 0, 0.0),
            (0, 1, 0.0),
            (1, 2, 0.0),
            (0, 3, 0.0),
            (1, 4, 0.0),
        ];
        let mut items = outline(&twins).items;
        items[3].title = items[1].title.clone();
        let mut own = Outline::new(items.clone());
        own.toggle(1);
        assert_eq!(own.folded(), [1]);
        let first = change(&mut own, outline::remove(&items, 1, true));
        assert!(own.folded().is_empty());
        let rest = own.items().to_vec();
        let second = change(&mut own, outline::remove(&rest, 1, true));
        for (edit, folded) in [(second, &[][..]), (first, &[1][..])] {
            let mut items = own.items().to_vec();
            edit.inverse().apply(&mut items);
            own.show(Some(&items), Some(&edit.inverse()));
            assert_eq!(own.folded(), folded);
        }
        // An entry without others below it is not folded, whatever it was.
        let _ = change(&mut own, outline::remove(&items, 2, false));
        assert!(own.folded().is_empty());
        assert_eq!(own.rows().len(), 4);
    }

    #[test]
    fn what_the_user_has_made_stays_when_the_headings_are_found() {
        let mut own = Outline::new(Vec::new());
        let mine = outline(&[(0, 3, 0.0)]).items;
        own.show(Some(&mine), None);
        assert!(own.is_missing() && own.is_edited());
        let headings = outline(&[(0, 0, 0.0), (1, 1, 0.0)]).items;
        own.infer(&headings, 9);
        assert_eq!((own.items(), own.own()), (&mine[..], &headings[..]));
        assert!(own.is_edited() && own.is_inferred() && !own.is_missing());
        own.show(None, None);
        assert_eq!(own.items(), headings);
        assert!(!own.is_edited());
    }

    #[test]
    fn all_of_it_folds_and_opens_at_once() {
        let mut outline = paper();
        assert!(outline.can_fold_all(true) && !outline.can_fold_all(false));
        outline.fold_all(true);
        assert!(!outline.can_fold_all(true) && outline.can_fold_all(false));
        // What was inside is folded as well.
        assert_eq!(
            (listed(&outline), outline.row_of(2)),
            ("045".into(), Some(0))
        );
        outline.toggle(0);
        assert!(outline.can_fold_all(true) && outline.can_fold_all(false));
        outline.fold_all(false);
        assert_eq!(listed(&outline), "012345");
        let mut flat = Outline::new(Vec::new());
        assert!(!flat.can_fold_all(true) && !flat.can_fold_all(false));
        flat.fold_all(true);
        assert_eq!(flat.row_of(0), None);
    }

    /// Of another outline nothing is known, so it starts as any does.
    #[test]
    fn a_long_outline_that_takes_the_place_of_another_starts_folded() {
        let entries: Vec<_> = (0..200)
            .map(|i| (u16::from(i % 10 > 0), 9 + i, 0.0))
            .collect();
        let long = outline(&entries).items;
        let mut own = paper();
        own.show(Some(&long), None);
        assert_eq!(own.rows().len(), 20);
        own.show(None, None);
        assert_eq!(listed(&own), "012345");
    }

    #[test]
    fn a_long_outline_starts_folded() {
        let entries: Vec<_> = (0..200).map(|i| (u16::from(i % 10 > 0), i, 0.0)).collect();
        assert_eq!(outline(&entries).rows().len(), 20);
    }
}
