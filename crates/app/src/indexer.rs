//! Builds the index of papers on a thread of its own. The render thread gives it one page
//! after the other, whenever that has nothing else to do.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvError, Sender, TryRecvError};
use std::thread;

use frakreader_analysis::{Builder, TextLayer, links};
use frakreader_model::{Index, Link, Target};
use frakreader_render::{DocumentId, PageContent, Reader};

/// Tells apart the attempts to build an index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt(pub u64);

#[derive(Clone, Copy)]
struct Job {
    document: DocumentId,
    attempt: Attempt,
    pages: usize,
}

/// Dropping it stops the thread after the page it is at.
pub struct Indexer {
    jobs: Sender<Job>,
}

impl Indexer {
    /// `done` is called on the thread with every index that is finished. Nothing is said
    /// about the ones that are not, because the document was closed.
    pub fn start(
        reader: Reader,
        done: impl Fn(DocumentId, Attempt, Arc<Index>) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, waiting) = mpsc::channel();
        thread::Builder::new()
            .name("index".into())
            .spawn(move || work(&reader, &waiting, &done))?;
        Ok(Self { jobs })
    }

    /// Builds the index of an open document. It goes before those asked for earlier.
    pub fn build(&self, document: DocumentId, attempt: Attempt, pages: usize) {
        let job = Job {
            document,
            attempt,
            pages,
        };
        // Without the thread there is no index, and links stay as they are.
        let _ = self.jobs.send(job);
    }
}

/// A paper that has been begun.
struct Paper {
    job: Job,
    builder: Builder,
    links: Vec<(usize, Link)>,
}

fn work(reader: &Reader, jobs: &Receiver<Job>, done: &impl Fn(DocumentId, Attempt, Arc<Index>)) {
    let mut papers: Vec<Box<Paper>> = Vec::new();
    loop {
        let job = if papers.is_empty() {
            jobs.recv().map_err(|RecvError| TryRecvError::Disconnected)
        } else {
            jobs.try_recv()
        };
        match job {
            Ok(job) if job.pages > 0 => {
                // The document was opened anew, and may be another one.
                papers.retain(|paper| paper.job.document != job.document);
                papers.push(Box::new(Paper {
                    job,
                    builder: Builder::new(),
                    links: Vec::new(),
                }));
                continue;
            }
            Ok(_) => continue,
            Err(TryRecvError::Disconnected) => return,
            Err(TryRecvError::Empty) => {}
        }
        // The newest one is most likely in view.
        let Some(mut paper) = papers.pop() else {
            continue;
        };
        let Job {
            document,
            attempt,
            pages,
        } = paper.job;
        let page = paper.builder.next_page();
        let (send, content) = mpsc::channel();
        let reply = Box::new(move |content| {
            let _ = send.send(content);
        });
        reader.read(document, page, page + 1 >= pages, reply);
        let Ok(content) = content.recv() else {
            // It was closed.
            continue;
        };
        // A mistake in the rules must not cost more than the index of one paper.
        let step = catch_unwind(AssertUnwindSafe(move || {
            paper.read(content);
            if page + 1 < pages {
                Err(paper)
            } else {
                Ok(paper.finish())
            }
        }));
        match step {
            Ok(Err(paper)) => papers.push(paper),
            Ok(Ok(index)) => done(document, attempt, Arc::new(index)),
            Err(_) => eprintln!("page {} could not be read for the index", page + 1),
        }
    }
}

impl Paper {
    fn read(&mut self, content: PageContent) {
        let page = self.builder.next_page();
        let PageContent { size, text, links } = content;
        let inner = links.into_iter();
        let inner = inner.filter(|link| matches!(link.target, Target::Page(_)));
        self.links.extend(inner.map(|link| (page, link)));
        self.builder.add(TextLayer::new(text), size);
    }

    fn finish(self) -> Index {
        let mut index = self.builder.finish();
        links::compare(&mut index, &self.links);
        index
    }
}
