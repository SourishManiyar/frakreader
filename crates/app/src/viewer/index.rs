//! When the index of a paper is built, and what happens once it is there.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use frakreader_model::Index;
use frakreader_render::RenderThread;
use iced::Task;
use iced::futures::channel::mpsc;

use super::{DocumentId, Load, Message, Viewer};
use crate::indexer::{Attempt, Indexer};
use crate::saver::Built;
use crate::tab::Indexed;

impl Viewer {
    /// Starts the thread that builds indexes. Without it links stay as they are.
    pub(super) fn start_indexer(thread: &RenderThread) -> (Option<Indexer>, Task<Message>) {
        let (sender, built) = mpsc::unbounded();
        let done = move |id, attempt, index| {
            let _ = sender.unbounded_send((id, attempt, index));
        };
        let built = Task::run(built, |(id, attempt, index)| {
            Message::Built(id, attempt, index)
        });
        (Indexer::start(thread.reader(), done).ok(), built)
    }

    /// The database has been asked about a paper.
    pub(super) fn heard_of_index(&mut self, id: DocumentId, index: Option<Arc<Index>>) {
        let is_new = |tab: &&mut super::Tab| matches!(tab.index, Indexed::Unknown);
        for tab in self.of(id).filter(is_new) {
            tab.index = Indexed::Missing;
        }
        if let Some(index) = index {
            self.use_index(id, &index);
        }
    }

    /// Asks for the index of the papers in view that have none, once all that can be seen is
    /// there.
    pub(super) fn start_indexing(&mut self) {
        if !self.idle || !self.first_shown.1 {
            return;
        }
        for index in self.in_view().collect::<Vec<_>>() {
            let tab = &self.tabs[index];
            let is_missing = match tab.index {
                Indexed::Missing => true,
                // Nobody will answer.
                Indexed::Unknown => self.saver.is_none(),
                _ => false,
            };
            let pages = tab.view.as_ref().map(super::View::pages);
            let (Some(pages), Some(indexer)) = (pages, &self.indexer) else {
                continue;
            };
            if !is_missing || tab.load != Load::Open {
                continue;
            }
            self.attempts += 1;
            let (id, attempt) = (tab.id, Attempt(self.attempts));
            indexer.build(id, attempt, pages);
            for tab in self.of(id) {
                tab.index = Indexed::Building(attempt);
            }
        }
    }

    pub(super) fn built(&mut self, id: DocumentId, attempt: Attempt, index: Arc<Index>) {
        let waits =
            |tab: &&mut super::Tab| matches!(tab.index, Indexed::Building(now) if now == attempt);
        // The document may have been closed meanwhile, or be another one now.
        let Some(tab) = self.of(id).find(waits) else {
            return;
        };
        let path = tab.path.clone().filter(|_| tab.password.is_none());
        let known = path.zip(tab.hash);
        if let (Some((path, hash)), Some(saver)) = (known, &self.saver) {
            let index = Arc::clone(&index);
            saver.save_index(Built { path, hash, index });
        }
        self.use_index(id, &index);
        if self.timings {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            println!("index_ready_ns={}", now.unwrap_or_default().as_nanos());
        }
    }

    /// Links may lead to better places from now on. What is on the screen stays as it is.
    fn use_index(&mut self, id: DocumentId, index: &Arc<Index>) {
        self.correct(id, Some(index));
        self.show_first_graph(id);
    }
}

#[cfg(test)]
mod tests;
