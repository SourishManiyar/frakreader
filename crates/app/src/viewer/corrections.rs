//! What the viewer does with what the user has put right. It belongs to a paper, like its
//! highlights, and is kept with them in the [`Book`](crate::highlights::Book). Here it is applied to the
//! index, and everything that shows something of that follows.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use frakreader_analysis::correct::{Corrected, Why, correct, find, is_needless};
use frakreader_model::{Aim, Anchor, Change, Correction, Destination, Index, Place, Point, Target};
use iced::time::Instant;
use iced::widget::operation;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Element, Task};

use super::{DocumentId, Message, Overlay, Viewer};
use crate::corrections::{self, InCorrections};
use crate::highlights::Stepped;
use crate::inferred::Allowed;
use crate::page::Origin;
use crate::panel::Kind;
use crate::preview::rules::WholeLink;
use crate::reach::Part;
use crate::style::Style;
use crate::tab::{Indexed, Tab};
use crate::usages::Topic;

/// How long the words about what was done stay.
const SAID: Duration = Duration::from_secs(5);

/// The index of a paper as the rules made it, and what came of the corrections.
pub struct Kept {
    pub base: Arc<Index>,
    pub corrected: Corrected,
}

/// Now, or a little later, so that no two corrections of a paper have the same time.
fn now(known: &[Correction]) -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = i64::try_from(now.unwrap_or_default().as_nanos()).unwrap_or(0);
    known.last().map_or(now, |last| now.max(last.made + 1))
}

impl Tab {
    /// Something else is corrected in the index, which else is the same: its results have the same
    /// numbers. What is open stays open.
    fn renew_index(&mut self, base: &Arc<Index>, index: Arc<Index>) {
        let topic = |link: Option<WholeLink>| link.and_then(|link| self.topic(&link));
        let used = topic(self.usages.as_ref().map(|asked| asked.link));
        let needed = topic(self.needs.as_ref().map(|asked| asked.link));
        let shown = self.popup.as_ref().map(|popup| match &popup.next {
            Some(next) => next.link,
            None => popup.link,
        });
        let at = shown.and_then(|link| {
            let bounds = self.link(link.parts().next()?)?.bounds;
            let point = Point {
                x: (bounds.left + bounds.right) / 2.0,
                y: (bounds.top + bounds.bottom) / 2.0,
            };
            Some((link.page, point))
        });
        self.use_corrected(base, Arc::clone(&index));
        // References have other numbers now, so the lists hold on to what was asked for itself.
        let own = |topic: Option<Topic>| topic.and_then(|topic| self.own_link(topic));
        let (used, needed) = (own(used), own(needed));
        if let (Some(asked), Some(link)) = (&mut self.usages, used) {
            asked.link = link;
        }
        if let (Some(asked), Some(link)) = (&mut self.needs, needed) {
            asked.link = link;
        }
        self.renew_usages();
        if let Some(asked) = &mut self.needs {
            asked.renew(&index);
        }
        let Some(shown) = shown else { return };
        let new = match (shown.origin, at) {
            (Origin::Own, _) => shown.topic.and_then(|topic| self.own_link(topic)),
            (_, Some((page, point))) => self
                .link_on(page, point, Allowed::ALL)
                .and_then(|link| self.whole_link(link)),
            _ => None,
        };
        match (&mut self.popup, new) {
            (Some(popup), Some(new)) if (new.target, new.end) == (shown.target, shown.end) => {
                match &mut popup.next {
                    Some(next) => next.link = new,
                    None => popup.link = new,
                }
            }
            (Some(popup), Some(new)) => popup.replace(new, popup.scale, Instant::now(), true),
            // It is no reference any more.
            _ => self.popup = None,
        }
    }
}

impl Viewer {
    /// Applies the corrections of a paper to its index. `new` says that the index itself is.
    pub(super) fn correct(&mut self, id: DocumentId, new: Option<&Arc<Index>>) {
        let base = new.or_else(|| self.indexes.get(&id).map(|kept| &kept.base));
        let Some(base) = base.map(Arc::clone) else {
            return;
        };
        let corrections = self
            .books
            .get(&id)
            .map_or(&[][..], |book| book.corrections());
        let start = Instant::now();
        let corrected = correct(&base, corrections);
        if self.timings && !corrections.is_empty() {
            println!(
                "corrections: {:.1?}, of {}",
                start.elapsed(),
                corrections.len()
            );
        }
        for tab in self.tabs.iter_mut().filter(|tab| tab.id == id) {
            let index = Arc::clone(&corrected.index);
            if new.is_some() {
                tab.set_index(&base, index);
            } else if matches!(tab.index, Indexed::Ready(_)) {
                tab.renew_index(&base, index);
            }
        }
        self.indexes.insert(id, Kept { base, corrected });
        self.appeared += 1;
        self.on_both(|viewer| {
            let tab = &viewer.tabs[viewer.active];
            let new = |link: &WholeLink| tab.whole_link(link.parts().next()?);
            viewer.pane.hover.renew(new);
        });
    }

    /// Something was put right in the active paper. Whatever it takes the place of goes, in the same
    /// step, and if nothing else is needed, that is all. `instead` is one that it is to replace in any
    /// case.
    pub(super) fn put_right(&mut self, change: Change, instead: Option<i64>) {
        let id = self.tab().id;
        let Some(kept) = self.indexes.get(&id) else {
            return;
        };
        let known = self.books.get(&id);
        let known = known.map_or(&[][..], |book| book.corrections());
        let made = now(known);
        let mut all: Vec<Correction> = known.to_vec();
        all.retain(|own| Some(own.made) != instead);
        let new = Correction { made, change };
        all.push(new.clone());
        let tried = correct(&kept.base, &all);
        if let Some((_, why)) = tried.failed.iter().find(|(own, _)| *own == made) {
            let why = corrections::why(*why);
            self.notice = Some(format!("This could not be corrected: {why}."));
            return;
        }
        let old: Vec<i64> = tried.replaced.into_iter().chain(instead).collect();
        all.retain(|own| own.made != made && !old.contains(&own.made));
        let without = correct(&kept.base, &all).index;
        let is_needed = !old.contains(&made) && !is_needless(&without, &new.change);
        let new = is_needed.then_some(new).into_iter().collect();
        self.active_book().put_right(new, &old);
        self.corrections_changed();
    }

    /// Takes corrections back, by when they were made.
    pub(super) fn take_back(&mut self, made: &[i64]) {
        self.active_book().put_right(Vec::new(), made);
        self.corrections_changed();
    }

    /// The active paper has other corrections now.
    pub(super) fn corrections_changed(&mut self) {
        let id = self.tab().id;
        self.share(id);
        self.correct(id, None);
    }

    /// Takes back the last change of the active paper, or does it again.
    pub(super) fn undo(&mut self, again: bool) -> Task<Message> {
        self.menu = None;
        if self.draft_has_keys() {
            return self.step_draft(again);
        }
        let id = self.tab().id;
        let words = match self.active_book().step(again) {
            None => return Task::none(),
            Some(Stepped::Page(page)) => {
                self.pane.picked = None;
                self.other.picked = None;
                self.share(id);
                let done = if again { "Done again" } else { "Taken back" };
                let words = format!("{done}: a change of the highlights on page {}", page + 1);
                (!self.sees(page)).then_some(words)
            }
            Some(Stepped::Outline(edit)) => {
                let task = self.outline_changed(&edit);
                let done = if again { "Done again" } else { "Taken back" };
                let words = format!("{done}: a change of the outline, at “{}”", edit.title());
                // Another one took its place as a whole, or it is seen.
                let is_seen =
                    edit.title().is_empty() || !self.sees_draft() && self.sees_entry(edit.about());
                let said = if is_seen {
                    Task::none()
                } else {
                    self.say(words)
                };
                return Task::batch([task, said]);
            }
            Some(Stepped::Corrections { gone, back }) => {
                self.corrections_changed();
                // One that took the place of another is what the reader thinks of.
                let is_back = gone.is_empty() || again && !back.is_empty();
                let all = if is_back { back } else { gone };
                // What was taken back and is there again was not taken back in the end.
                let done = if is_back {
                    "Corrected again"
                } else {
                    "Taken back"
                };
                match all.as_slice() {
                    [own] if self.shows(&own.change) => None,
                    [own] => self.tab().ready_index().map(|index| {
                        format!("{done}: {}", corrections::sentence(index, &own.change))
                    }),
                    all => Some(format!("{done}: {} corrections", all.len())),
                }
            }
        };
        match words {
            Some(words) => self.say(words),
            None => Task::none(),
        }
    }

    fn sees(&self, page: usize) -> bool {
        let view = self.tab().view.as_ref();
        view.is_some_and(|view| view.pages_in_view().contains(&page))
    }

    /// Whether the reader sees what a correction has changed.
    fn shows(&self, change: &Change) -> bool {
        let result = |of: &Anchor| {
            let index = self.tab().ready_index();
            match index.map(|index| find(index, of, false)) {
                Some(Ok(Aim::Thing(thing))) => self.lists_needs_of(thing),
                _ => false,
            }
        };
        match change {
            Change::Proof { of, .. } | Change::NewProof { of, .. } => of.iter().any(result),
            Change::Need { of, .. } | Change::StatementEnd { of, .. } => result(of),
            Change::Reference { places, .. } => {
                places.first().is_some_and(|place| self.sees(place.page))
            }
            Change::ProofEnd { .. } => false,
        }
    }

    pub(super) fn wait_to_unsay(&mut self) -> Task<Message> {
        self.times_said += 1;
        super::after(SAID, Message::Unsay(self.times_said))
    }

    // The list.

    pub(super) fn show_corrections(&mut self) -> Task<Message> {
        self.overlay = Overlay::None;
        self.asks_for_all = false;
        self.panel.shown = true;
        self.panel.kind = Kind::Corrections;
        self.leave_needs();
        self.scroll_panel()
    }

    /// Goes to a place, in a way that can be undone by going back.
    pub(super) fn go_to_place(&mut self, place: Place) {
        self.go_to_target(Target::Page(Destination {
            page: place.page,
            point: Some(place.point()),
            zoom: None,
        }));
    }

    pub(super) fn in_corrections(&mut self, action: InCorrections) -> Task<Message> {
        let asked = std::mem::take(&mut self.asks_for_all);
        let book = self.books.get(&self.tab().id);
        let known = book.map_or(&[][..], |book| book.corrections());
        match action {
            InCorrections::Go(made) => {
                let own = known.iter().find(|own| own.made == made);
                if let Some(place) = own.and_then(|own| own.change.place()) {
                    self.go_to_place(place);
                }
            }
            InCorrections::TakeBack(made) => self.take_back(&[made]),
            InCorrections::Again(made) => return self.make_anew(made),
            InCorrections::All if asked => {
                let all: Vec<i64> = known.iter().map(|own| own.made).collect();
                self.take_back(&all);
            }
            InCorrections::All => self.asks_for_all = true,
            InCorrections::Keep => {}
        }
        Task::none()
    }

    /// The rows of the list: each correction, and why it could not be applied.
    pub(super) fn listed_corrections(&self) -> Vec<(&Correction, Option<Why>)> {
        let id = self.tab().id;
        let known = self.books.get(&id);
        let known = known.map_or(&[][..], |book| book.corrections());
        let corrected = self.indexes.get(&id).map(|kept| &kept.corrected);
        corrections::listed(known, corrected)
    }

    pub(super) fn correction_list(&self, style: &Style) -> Element<'_, Message> {
        let tab = self.tab();
        let rows = self.listed_corrections();
        let size = (self.side_widths().1, self.list_height(style));
        let (offset, asks) = (tab.corrections_offset, self.asks_for_all);
        let keyboard = self.row_at(Part::Panel);
        corrections::view(
            style,
            tab.ready_index(),
            &rows,
            offset,
            size,
            asks,
            keyboard,
        )
    }

    pub(super) fn scroll_corrections(&self) -> Task<Message> {
        let y = self.tab().corrections_offset;
        operation::scroll_to(corrections::ID, AbsoluteOffset { x: 0.0, y })
    }
}

#[cfg(test)]
pub(super) mod tests;
