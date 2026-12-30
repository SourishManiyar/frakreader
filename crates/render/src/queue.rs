use std::collections::VecDeque;
use std::fs::File;
use std::path::PathBuf;

use frakreader_model::{
    Area, Highlight, Image, Link, OutlineItem, PageText, Password, PixelSize, Size,
};
use frakreader_pdf::{Changes, Result};

use crate::{DocumentId, Opened, Reply, Tile};

/// Something for the view, which is dropped when the view no longer needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Tile(Tile),
    /// The links of a page.
    Links(usize),
    /// The text of a page, for something in view.
    Text(usize),
    /// The highlights that a page has in the document itself.
    Highlights(usize),
    Outline,
}

/// The answer to a [`Want`].
pub enum Done {
    Tile(Tile, Result<Image>),
    Links(usize, Result<Vec<Link>>),
    Text(usize, Result<PageText>),
    Highlights(usize, Result<Vec<Highlight>>),
    Outline(Result<Vec<OutlineItem>>),
}

impl Done {
    fn answers(&self, want: &Want) -> bool {
        match (self, want) {
            (Self::Tile(done, _), Want::Tile(tile)) => done == tile,
            (Self::Links(done, _), Want::Links(page))
            | (Self::Text(done, _), Want::Text(page))
            | (Self::Highlights(done, _), Want::Highlights(page)) => done == page,
            (Self::Outline(_), Want::Outline) => true,
            _ => false,
        }
    }
}

/// See [`frakreader_pdf::Backend::save`].
pub struct SaveJob {
    pub from: PathBuf,
    pub password: Option<Password>,
    pub changes: Changes,
    pub to: PathBuf,
    pub out: File,
}

/// What there is to know about a page to build the index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageContent {
    pub size: Size,
    /// Both are empty if they cannot be read.
    pub text: PageText,
    pub links: Vec<Link>,
}

/// A page that is read for the index, bit by bit.
pub struct Reading {
    pub page: usize,
    /// No other page will be asked for.
    pub last: bool,
    /// What has been read so far. The links come after it.
    pub begun: Option<PageContent>,
    pub reply: Box<dyn FnOnce(PageContent) + Send>,
}

pub enum Request {
    Open(PathBuf, Option<Password>, Reply<Opened>),
    PageSizes(std::ops::Range<usize>, Reply<Vec<Size>>),
    Render {
        page: usize,
        full: PixelSize,
        area: Area,
        reply: Reply<Image>,
    },
    Text(usize, Reply<PageText>),
    Highlights(usize, Reply<Vec<Highlight>>),
    Save(SaveJob, Reply<()>),
    Read(Reading),
    /// Free what can be made again.
    Rest,
    Close,
}

pub enum Job {
    Request(DocumentId, Request),
    Want(DocumentId, Want),
}

/// What the render thread does next. Requests come first, in order, then what is listed in
/// the newest call of [`Queue::want`], then text for a search, and at last pages for the
/// index.
///
/// Everything belongs to a document. The list is for all that are in view.
#[derive(Default)]
pub struct Queue {
    requests: VecDeque<(DocumentId, Request)>,
    wanted: VecDeque<(DocumentId, Want)>,
    text: VecDeque<(DocumentId, Request)>,
    later: VecDeque<(DocumentId, Reading)>,
    working: Option<(DocumentId, Want)>,
    finished: Vec<(DocumentId, Done)>,
    /// No more work is accepted, and what was waiting has been dropped.
    pub closed: bool,
}

impl Queue {
    /// Adds a request. If the queue is closed its reply is dropped, unanswered.
    pub fn push(&mut self, document: DocumentId, request: Request) {
        if self.closed {
            return;
        }
        match request {
            Request::Close => {
                self.forget(document);
                self.requests.push_back((document, request));
            }
            Request::Read(reading) => self.later.push_back((document, reading)),
            Request::Text(..) | Request::Highlights(..) => self.text.push_back((document, request)),
            _ => self.requests.push_back((document, request)),
        }
    }

    /// Drops all that has to do with a document, also what is being done for it.
    fn forget(&mut self, document: DocumentId) {
        self.requests.retain(|(owner, _)| *owner != document);
        self.text.retain(|(owner, _)| *owner != document);
        self.later.retain(|(owner, _)| *owner != document);
        self.finished.retain(|(owner, _)| *owner != document);
        self.working = self.working.filter(|(owner, _)| *owner != document);
        self.wanted.retain(|(owner, _)| *owner != document);
    }

    /// Replaces what is wanted, most urgent first. What is no longer listed is not done.
    /// Tiles being rendered and results waiting to be taken are not done again.
    pub fn want(&mut self, list: impl IntoIterator<Item = (DocumentId, Want)>) {
        self.wanted.clear();
        if self.closed {
            return;
        }
        let Self {
            wanted,
            working,
            finished,
            ..
        } = self;
        wanted.extend(list.into_iter().filter(|(document, want)| {
            // The others may take several steps, and stay in the list until they are done.
            let being_rendered =
                matches!(want, Want::Tile(_)) && *working == Some((*document, *want));
            let mut finished = finished.iter();
            !being_rendered
                && !finished.any(|(owner, done)| owner == document && done.answers(want))
        }));
    }

    pub fn next(&mut self) -> Option<Job> {
        if let Some((document, request)) = self.requests.pop_front() {
            return Some(Job::Request(document, request));
        }
        if let Some((document, want)) = self.wanted.front().copied() {
            if matches!(want, Want::Tile(_)) {
                self.wanted.pop_front();
            }
            self.working = Some((document, want));
            return Some(Job::Want(document, want));
        }
        let (document, request) = self.text.pop_front()?;
        Some(Job::Request(document, request))
    }

    /// What there is to do when there is nothing else, not even something to be saved.
    pub fn next_for_index(&mut self) -> Option<Job> {
        let (document, reading) = self.later.pop_front()?;
        Some(Job::Request(document, Request::Read(reading)))
    }

    /// Goes on with this page before the others.
    pub fn read_on(&mut self, document: DocumentId, reading: Reading) {
        if !self.closed {
            self.later.push_front((document, reading));
        }
    }

    /// Whether pages are still to be read, for a search.
    pub fn has_text(&self) -> bool {
        !self.text.is_empty()
    }

    /// Stores a result. Returns whether it is the first one waiting to be taken.
    pub fn finish(&mut self, document: DocumentId, done: Done) -> bool {
        // If the document was closed meanwhile, nobody waits for this.
        let working = self.working.take();
        let current = working.is_some_and(|(owner, want)| owner == document && done.answers(&want));
        if self.closed || !current {
            return false;
        }
        let answered = |(owner, want): &(_, _)| *owner == document && done.answers(want);
        self.wanted.retain(|wanted| !answered(wanted));
        self.finished.push((document, done));
        self.finished.len() == 1
    }

    pub fn take_finished(&mut self) -> Vec<(DocumentId, Done)> {
        std::mem::take(&mut self.finished)
    }

    pub fn close(&mut self) {
        *self = Self {
            closed: true,
            ..Self::default()
        };
    }
}
