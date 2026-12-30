//! Runs a document backend on one dedicated thread, and keeps what it renders.
//!
//! PDFium is not thread-safe, so its documents never leave the thread that opened them.
//! There is one such thread for all of them.

mod arrange;
mod cache;
mod queue;
mod strip;
mod tile;
mod view;

use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use frakreader_model::{Area, FileStamp, Highlight, Image, PageText, Password, PixelSize, Size};
use frakreader_pdf::{Backend, Document, Error, Result, Saving, Writable};

pub use arrange::{Arrangement, Spread, Turn};
pub use cache::{Share, TileCache};
pub use queue::{Done, PageContent, SaveJob, Want};
use queue::{Job, Queue, Reading, Request};
pub use strip::{Slice, Strip};
pub use tile::{BORDER, Tile};
pub use view::{Fit, Place, Plan, Spot, View};

/// Called on the render thread with the result, so it must return quickly.
pub type Reply<T> = Box<dyn FnOnce(Result<T>) + Send>;

/// Names a document on the thread. The caller chooses it, and must not use one again for
/// another document: then a late result can never reach the wrong one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DocumentId(pub u64);

/// What is known about a document as soon as it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub pages: usize,
    pub first_page: Size,
    /// The file as it was just before it was opened.
    pub file: Option<FileStamp>,
    /// Whether highlights can be saved into it.
    pub writable: Writable,
}

/// A handle to the thread. Dropping it drops all waiting work and ends the thread.
pub struct RenderThread {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

enum Next {
    Job(Job),
    Nothing,
    Quit,
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for work, unless there is something else to do.
    fn next(&self, busy: bool) -> Next {
        let mut queue = self.queue();
        loop {
            if queue.closed {
                return Next::Quit;
            }
            if let Some(job) = queue.next() {
                return Next::Job(job);
            }
            if busy {
                return Next::Nothing;
            }
            if let Some(job) = queue.next_for_index() {
                return Next::Job(job);
            }
            queue = self
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl RenderThread {
    /// Starts the thread and creates the backend on it. If `create` fails, every request
    /// is answered with that error.
    ///
    /// `ready` is called on the thread when there are results to be taken with
    /// [`RenderThread::take_finished`], once until they are taken.
    pub fn start<B, F, R>(create: F, ready: R) -> std::io::Result<Self>
    where
        B: Backend + 'static,
        F: FnOnce() -> Result<B> + Send + 'static,
        R: Fn() + Send + 'static,
    {
        let shared = Arc::new(Shared::default());
        let worker = CloseOnDrop(Arc::clone(&shared));
        thread::Builder::new()
            .name("render".into())
            .spawn(move || run(create, ready, &worker.0))?;
        Ok(Self { shared })
    }

    /// Opens a document, again if it has been closed. Without a password, or with a wrong
    /// one, the answer is [`Error::Password`] if it needs one.
    pub fn open(
        &self,
        document: DocumentId,
        path: PathBuf,
        password: Option<Password>,
        reply: Reply<Opened>,
    ) {
        self.push(document, Request::Open(path, password, reply));
    }

    /// Closes a document. Drops all waiting work and results for it.
    pub fn close(&self, document: DocumentId) {
        self.push(document, Request::Close);
    }

    /// Frees memory of a document that stays open but is not in view.
    pub fn rest(&self, document: DocumentId) {
        self.push(document, Request::Rest);
    }

    /// A page whose size cannot be read is given that of the first page. Rendering it will
    /// then fail, without spoiling the other pages.
    pub fn page_sizes(
        &self,
        document: DocumentId,
        pages: std::ops::Range<usize>,
        reply: Reply<Vec<Size>>,
    ) {
        self.push(document, Request::PageSizes(pages, reply));
    }

    /// Renders the `area` of a page that is `full` pixels large, before any tiles.
    pub fn render(
        &self,
        document: DocumentId,
        page: usize,
        full: PixelSize,
        area: Area,
        reply: Reply<Image>,
    ) {
        let request = Request::Render {
            page,
            full,
            area,
            reply,
        };
        self.push(document, request);
    }

    /// Extracts the text of a page, once nothing is wanted for the view. Ask for many pages
    /// at a time: they are read from a copy of the document that is closed when none is
    /// left, because a backend may keep something of every page it has opened.
    pub fn text(&self, document: DocumentId, page: usize, reply: Reply<PageText>) {
        self.push(document, Request::Text(page, reply));
    }

    /// The same for the highlights that a page has in the document itself.
    pub fn highlights(&self, document: DocumentId, page: usize, reply: Reply<Vec<Highlight>>) {
        self.push(document, Request::Highlights(page, reply));
    }

    /// Something that another thread can use to save documents.
    pub fn writer(&self) -> Writer {
        Writer(Arc::clone(&self.shared))
    }

    /// Something that another thread can use to read whole documents.
    pub fn reader(&self) -> Reader {
        Reader(Arc::clone(&self.shared))
    }

    /// Says what is wanted for the documents in view, most urgent first. This replaces the
    /// previous list: what is no longer listed is not done.
    pub fn want(&self, list: Vec<(DocumentId, Want)>) {
        self.shared.queue().want(list);
        self.shared.changed.notify_one();
    }

    /// What was finished since the last call. The image of a tile has a [`BORDER`].
    pub fn take_finished(&self) -> Vec<(DocumentId, Done)> {
        self.shared.queue().take_finished()
    }

    fn push(&self, document: DocumentId, request: Request) {
        self.shared.queue().push(document, request);
        self.shared.changed.notify_one();
    }
}

/// Reads documents page by page on the render thread.
#[derive(Clone)]
pub struct Reader(Arc<Shared>);

impl Reader {
    /// Reads a page once there is nothing else to do at all. The pages come from a copy of the
    /// document, which stays open until the one that is said to be the last. There is no
    /// answer if the document is not open any more.
    pub fn read(
        &self,
        document: DocumentId,
        page: usize,
        last: bool,
        reply: Box<dyn FnOnce(PageContent) + Send>,
    ) {
        let reading = Reading {
            page,
            last,
            begun: None,
            reply,
        };
        self.0.queue().push(document, Request::Read(reading));
        self.0.changed.notify_one();
    }
}

/// Saves documents on the render thread.
#[derive(Clone)]
pub struct Writer(Arc<Shared>);

impl Writer {
    /// Writes a document with other highlights and compares it with the old one. That is
    /// done bit by bit, whenever nothing is wanted for the view. It goes on also when the
    /// document is closed.
    pub fn save(&self, job: SaveJob, reply: Reply<()>) {
        let nobody = DocumentId::default();
        self.0.queue().push(nobody, Request::Save(job, reply));
        self.0.changed.notify_one();
    }
}

impl Drop for RenderThread {
    fn drop(&mut self) {
        self.shared.queue().close();
        self.shared.changed.notify_one();
    }
}

/// Held by the thread. If it panics, waiting and later requests are dropped unanswered,
/// which the receiving ends see as closed channels.
struct CloseOnDrop(Arc<Shared>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.queue().close();
    }
}

/// So many pages are read for the index before the copy is opened anew: a backend may keep
/// something of every page.
const FROM_ONE_COPY: usize = 32;

fn run<B: Backend>(create: impl FnOnce() -> Result<B>, ready: impl Fn(), shared: &Shared) {
    let backend = create().map_err(|e| e.to_string());
    let mut documents: HashMap<DocumentId, OpenDocument> = HashMap::new();
    let mut copy: Option<(DocumentId, Box<dyn Document>)> = None;
    // The document that is read for the index, which needs its copy again and again.
    let mut indexed: Option<DocumentId> = None;
    let mut pages_indexed = 0;
    let mut saving: VecDeque<(Box<dyn Saving>, Reply<()>)> = VecDeque::new();
    loop {
        let job = match shared.next(!saving.is_empty()) {
            Next::Job(job) => job,
            Next::Nothing => {
                save_on(&mut saving);
                continue;
            }
            Next::Quit => return,
        };
        match job {
            Job::Request(id, request) => match request {
                Request::Open(path, password, reply) => {
                    // Two copies of one document are never in memory.
                    documents.remove(&id);
                    copy = copy.filter(|(owner, _)| *owner != id);
                    reply(
                        open(&backend, &path, password.as_ref()).map(|(opened, document)| {
                            let file = opened.file;
                            let new = OpenDocument {
                                document,
                                path,
                                password,
                                file,
                            };
                            documents.insert(id, new);
                            opened
                        }),
                    );
                }
                Request::Close => {
                    drop(documents.remove(&id));
                    copy = copy.filter(|(owner, _)| *owner != id);
                }
                Request::Rest => {
                    if let Ok(document) = find(&documents, id) {
                        document.rest();
                    }
                }
                Request::PageSizes(pages, reply) => {
                    reply(find(&documents, id).and_then(|d| {
                        let first = d.page_size(0)?;
                        Ok(pages.map(|p| d.page_size(p).unwrap_or(first)).collect())
                    }));
                }
                Request::Render {
                    page,
                    full,
                    area,
                    reply,
                } => reply(find(&documents, id).and_then(|d| d.render(page, full, area))),
                request @ (Request::Text(..) | Request::Highlights(..)) => {
                    take_copy(&mut copy, &documents, id, &backend);
                    let document = match &copy {
                        Some((_, copy)) => Ok(&**copy),
                        None => find(&documents, id),
                    };
                    match request {
                        Request::Text(page, reply) => reply(document.and_then(|d| d.text(page))),
                        Request::Highlights(page, reply) => {
                            reply(document.and_then(|d| d.highlights(page)));
                        }
                        _ => {}
                    }
                    let owner = copy.as_ref().map(|(owner, _)| *owner);
                    if !shared.queue().has_text() && owner != indexed {
                        copy = None;
                    }
                }
                Request::Read(mut reading) => {
                    if !documents.contains_key(&id) {
                        // Nobody is told, as for everything else about a closed document.
                        continue;
                    }
                    take_copy(&mut copy, &documents, id, &backend);
                    indexed = Some(id);
                    let document = match &copy {
                        Some((_, copy)) => Ok(&**copy),
                        None => find(&documents, id),
                    };
                    if let Some(content) = read_on(document, &mut reading) {
                        pages_indexed += 1;
                        if reading.last {
                            indexed = None;
                        }
                        if reading.last || pages_indexed >= FROM_ONE_COPY {
                            // Opened again for the next page.
                            (copy, pages_indexed) = (None, 0);
                        }
                        (reading.reply)(content);
                    } else {
                        shared.queue().read_on(id, reading);
                    }
                }
                Request::Save(job, reply) => {
                    let SaveJob {
                        from,
                        password,
                        changes,
                        to,
                        out,
                    } = job;
                    let library = backend.as_ref().map_err(|e| Error::Library(e.clone()));
                    match library.and_then(|b| b.save(&from, password, changes, &to, out)) {
                        Ok(new) => saving.push_back((new, reply)),
                        Err(error) => reply(Err(error)),
                    }
                }
            },
            Job::Want(id, want) => {
                let document = find(&documents, id);
                let done = match want {
                    Want::Tile(tile) => {
                        let image = document
                            .and_then(|d| d.render(tile.page, tile.full, tile.with_border()));
                        Done::Tile(tile, image)
                    }
                    // Unfinished, these stay in the list, behind anything more urgent that
                    // is added meanwhile.
                    Want::Links(page) => match document.and_then(|d| d.links(page)).transpose() {
                        Some(links) => Done::Links(page, links),
                        None => continue,
                    },
                    Want::Text(page) => Done::Text(page, document.and_then(|d| d.text(page))),
                    Want::Highlights(page) => {
                        Done::Highlights(page, document.and_then(|d| d.highlights(page)))
                    }
                    Want::Outline => match document.and_then(|d| d.outline()).transpose() {
                        Some(outline) => Done::Outline(outline),
                        None => continue,
                    },
                };
                if shared.queue().finish(id, done) {
                    ready();
                }
            }
        }
    }
}

/// Makes sure that the copy to read from is one of this document, if there can be one.
fn take_copy<B: Backend>(
    copy: &mut Option<(DocumentId, Box<dyn Document>)>,
    documents: &HashMap<DocumentId, OpenDocument>,
    id: DocumentId,
    backend: &std::result::Result<B, String>,
) {
    if copy.as_ref().is_none_or(|(owner, _)| *owner != id) {
        // The old one is closed first.
        *copy = None;
        let document = documents.get(&id);
        *copy = document.and_then(|document| Some((id, document.copy(backend)?)));
    }
}

/// Goes on with a page for the index: first its text, then its links. Returns what there is
/// once that is all.
fn read_on(document: Result<&dyn Document>, reading: &mut Reading) -> Option<PageContent> {
    let page = reading.page;
    let Ok(document) = document else {
        return Some(PageContent::default());
    };
    let Some(begun) = &mut reading.begun else {
        let size = document.page_size(page).or_else(|_| document.page_size(0));
        reading.begun = Some(PageContent {
            size: size.unwrap_or_default(),
            text: document.text(page).unwrap_or_default(),
            links: Vec::new(),
        });
        return None;
    };
    begun.links = document.links(page).transpose()?.unwrap_or_default();
    reading.begun.take()
}

/// Goes on for a moment with what is being saved.
fn save_on(saving: &mut VecDeque<(Box<dyn Saving>, Reply<()>)>) {
    let Some((first, _)) = saving.front_mut() else {
        return;
    };
    // A mistake with one damaged paper must not cost more than its save: all papers are drawn here. What
    // was written is thrown away, as after any other error.
    let gone_on = catch_unwind(AssertUnwindSafe(|| first.go_on()));
    let ended = |_| Err(Error::Document("saving it ended unexpectedly".into()));
    let result = match gone_on.unwrap_or_else(ended) {
        Ok(false) => return,
        Ok(true) => Ok(()),
        Err(error) => Err(error),
    };
    if let Some((finished, reply)) = saving.pop_front() {
        // Its files are closed first.
        drop(finished);
        reply(result);
    }
}

struct OpenDocument {
    document: Box<dyn Document>,
    path: PathBuf,
    password: Option<Password>,
    file: Option<FileStamp>,
}

impl OpenDocument {
    /// Opens it once more, unless the file has changed since.
    fn copy<B: Backend>(
        &self,
        backend: &std::result::Result<B, String>,
    ) -> Option<Box<dyn Document>> {
        let backend = backend.as_ref().ok()?;
        let same = FileStamp::of(&self.path) == self.file;
        let password = self.password.as_ref().map(Password::reveal);
        same.then(|| backend.open(&self.path, password).ok())
            .flatten()
    }
}

fn open<B: Backend>(
    backend: &std::result::Result<B, String>,
    path: &std::path::Path,
    password: Option<&Password>,
) -> Result<(Opened, Box<dyn Document>)> {
    let backend = backend.as_ref().map_err(|e| Error::Library(e.clone()))?;
    let file = FileStamp::of(path);
    let document = backend.open(path, password.map(Password::reveal))?;
    let opened = Opened {
        file,
        pages: document.page_count(),
        first_page: document.page_size(0)?,
        writable: document.writable(),
    };
    Ok((opened, document))
}

fn find(documents: &HashMap<DocumentId, OpenDocument>, id: DocumentId) -> Result<&dyn Document> {
    let document = documents.get(&id).map(|open| &*open.document);
    document.ok_or_else(|| Error::Document("it is not open".into()))
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::time::Duration;

    use frakreader_model::{Link, OutlineItem, PixelFormat};

    use super::*;

    /// Renders a page only when the test says so, and records what it did. Not `Sync`,
    /// like PDFium's documents.
    struct Fake {
        log: Sender<String>,
        proceed: Arc<Mutex<Receiver<()>>>,
    }

    struct FakeDocument {
        name: String,
        log: Sender<String>,
        proceed: Arc<Mutex<Receiver<()>>>,
        link_steps: std::cell::Cell<usize>,
    }

    impl Backend for Fake {
        fn open(&self, path: &Path, _: Option<&str>) -> Result<Box<dyn Document>> {
            let name = path.display().to_string();
            if name == "bad" {
                return Err(Error::Document(name));
            }
            self.log.send(format!("open {name}")).unwrap();
            Ok(Box::new(FakeDocument {
                name,
                log: self.log.clone(),
                proceed: Arc::clone(&self.proceed),
                link_steps: Default::default(),
            }))
        }
        fn save(
            &self,
            from: &Path,
            _: Option<Password>,
            _: frakreader_pdf::Changes,
            _: &Path,
            _: std::fs::File,
        ) -> Result<Box<dyn Saving>> {
            if from == Path::new("bad") {
                return Err(Error::Password);
            }
            Ok(Box::new(FakeSaving {
                log: self.log.clone(),
                proceed: Arc::clone(&self.proceed),
                breaks: from == Path::new("breaks"),
                steps: 0,
            }))
        }
    }

    /// Takes three steps, each when the test says so.
    struct FakeSaving {
        log: Sender<String>,
        proceed: Arc<Mutex<Receiver<()>>>,
        breaks: bool,
        steps: usize,
    }

    impl Saving for FakeSaving {
        fn go_on(&mut self) -> Result<bool> {
            self.log.send("save".into()).unwrap();
            // Let go of before it breaks.
            let went_on = self.proceed.lock().unwrap().recv();
            went_on.unwrap();
            assert!(!self.breaks, "a mistake in the program");
            self.steps += 1;
            Ok(self.steps == 3)
        }
    }

    impl Document for FakeDocument {
        fn page_count(&self) -> usize {
            100
        }
        fn page_size(&self, page: usize) -> Result<Size> {
            if page == 50 {
                return Err(Error::NoSuchPage(page));
            }
            Ok(Size {
                width: 1.0,
                height: page as f32 + 1.0,
            })
        }
        fn render(&self, page: usize, _: PixelSize, area: Area) -> Result<Image> {
            self.log.send(format!("{} {page}", self.name)).unwrap();
            self.proceed.lock().unwrap().recv().unwrap();
            assert!(page != 13, "unlucky");
            Ok(Image {
                width: area.width,
                height: area.height,
                format: PixelFormat::Grey,
                pixels: vec![0; (area.width * area.height) as usize],
            })
        }
        fn text(&self, page: usize) -> Result<PageText> {
            self.log.send(format!("text {page}")).unwrap();
            Ok(PageText::default())
        }
        fn rest(&self) {
            self.log.send(format!("rest {}", self.name)).unwrap();
        }
        /// Takes three steps.
        fn links(&self, page: usize) -> Result<Option<Vec<Link>>> {
            self.log.send(format!("links {page}")).unwrap();
            self.proceed.lock().unwrap().recv().unwrap();
            let steps = self.link_steps.get() + 1;
            self.link_steps.set(steps % 3);
            Ok((steps == 3).then(Vec::new))
        }
        fn outline(&self) -> Result<Option<Vec<OutlineItem>>> {
            Ok(Some(Vec::new()))
        }
        fn highlights(&self, page: usize) -> Result<Vec<Highlight>> {
            self.log.send(format!("highlights {page}")).unwrap();
            Ok(Vec::new())
        }
        fn writable(&self) -> Writable {
            Writable::Yes
        }
    }

    const A: DocumentId = DocumentId(1);
    const B: DocumentId = DocumentId(2);
    const WAIT: Duration = Duration::from_secs(10);

    struct Test {
        thread: RenderThread,
        log: Receiver<String>,
        proceed: Sender<()>,
        ready: Receiver<()>,
    }

    impl Test {
        fn new() -> Self {
            let (log_in, log) = mpsc::channel();
            let (proceed, gate) = mpsc::channel();
            let (ready_in, ready) = mpsc::channel();
            let fake = Fake {
                log: log_in,
                proceed: Arc::new(Mutex::new(gate)),
            };
            let thread = RenderThread::start(
                move || Ok(fake),
                move || {
                    let _ = ready_in.send(());
                },
            );
            let test = Self {
                thread: thread.expect("thread starts"),
                log,
                proceed,
                ready,
            };
            test.thread.open(A, "a".into(), None, Box::new(|_| ()));
            assert_eq!(test.next(), "open a");
            test
        }

        /// What the backend does next.
        fn next(&self) -> String {
            self.log.recv_timeout(WAIT).expect("the backend does more")
        }

        /// Lets the current render finish.
        fn finish(&self) {
            self.proceed.send(()).unwrap();
        }

        fn want(&self, pages: &[usize]) {
            let tiles = pages.iter().map(|p| Want::Tile(tile(*p)));
            self.want_for(A, tiles.collect());
        }

        fn want_for(&self, document: DocumentId, list: Vec<Want>) {
            let list = list.into_iter().map(|want| (document, want));
            self.thread.want(list.collect());
        }

        /// Expects these pages to be read, from a copy that is closed afterwards.
        fn reads(&self, pages: &[usize]) {
            assert_eq!(self.next(), "open a");
            for page in pages {
                assert_eq!(self.next(), format!("text {page}"));
            }
            assert_eq!(self.next(), "close a");
        }

        fn taken(&self) -> Vec<usize> {
            let page = |(_, done)| match done {
                Done::Tile(tile, _) => tile.page,
                Done::Links(page, _) => 1000 + page,
                Done::Text(page, _) => 2000 + page,
                Done::Highlights(page, _) => 3000 + page,
                Done::Outline(_) => 9999,
            };
            self.thread.take_finished().into_iter().map(page).collect()
        }
    }

    fn tile(page: usize) -> Tile {
        Tile::overview(
            page,
            Size {
                width: 612.0,
                height: 792.0,
            },
        )
    }

    fn channel<T: Send + 'static>() -> (Reply<T>, Receiver<Result<T>>) {
        let (send, receive) = mpsc::channel();
        let reply = Box::new(move |result| {
            let _ = send.send(result);
        });
        (reply, receive)
    }

    #[test]
    fn tiles_come_in_the_order_of_the_newest_list_and_the_rest_are_dropped() {
        let test = Test::new();
        test.want(&[1, 2, 3, 4]);
        assert_eq!(test.next(), "a 1");
        // The user scrolls on while page 1 is being drawn. It is not started again.
        test.want(&[9, 1, 3]);
        test.finish();
        assert_eq!(test.next(), "a 9");
        test.finish();
        assert_eq!(test.next(), "a 3");
        test.finish();
        test.ready.recv_timeout(WAIT).expect("told once");
        // Text waits for all tiles, so this shows that 2 and 4 are gone.
        let (reply, text) = channel();
        test.thread.text(A, 5, reply);
        test.reads(&[5]);
        text.recv_timeout(WAIT).unwrap().unwrap();
        assert!(
            test.ready.try_recv().is_err(),
            "one call until they are taken"
        );
        assert_eq!(test.taken(), [1, 9, 3]);
    }

    #[test]
    fn a_tile_waiting_to_be_taken_is_not_rendered_again() {
        let test = Test::new();
        test.want(&[1]);
        assert_eq!(test.next(), "a 1");
        test.finish();
        test.ready.recv_timeout(WAIT).unwrap();
        test.want(&[1, 2]);
        assert_eq!(test.next(), "a 2");
        test.finish();
        // Once taken it may be asked for again, since the cache may have dropped it.
        assert!(test.taken().contains(&1));
        test.want(&[1]);
        assert_eq!(test.next(), "a 1");
        test.finish();
    }

    /// Links of a page that leads to many others take several steps. A tile that comes
    /// into view meanwhile must not wait for all of them.
    #[test]
    fn links_take_their_turn_and_let_urgent_tiles_go_first() {
        let test = Test::new();
        let links = Want::Links(7);
        let tile = |page| Want::Tile(tile(page));
        test.want_for(A, vec![tile(1), links, tile(2)]);
        assert_eq!(test.next(), "a 1");
        test.finish();
        assert_eq!(test.next(), "links 7");
        test.finish();
        assert_eq!(test.next(), "links 7");
        test.want_for(A, vec![tile(3), links]);
        test.finish();
        assert_eq!(test.next(), "a 3");
        test.finish();
        assert_eq!(test.next(), "links 7");
        // It is being done, and asked for once more before the answer is taken.
        test.want_for(A, vec![links, tile(4)]);
        test.finish();
        assert_eq!(test.next(), "a 4");
        test.finish();
        // Page 9 is asked for and then no longer needed.
        test.want_for(A, vec![Want::Links(9)]);
        assert_eq!(test.next(), "links 9");
        test.want_for(A, vec![tile(5)]);
        test.finish();
        assert_eq!(test.next(), "a 5");
        test.finish();
        let (reply, text) = channel();
        test.thread.text(A, 5, reply);
        test.reads(&[5]);
        text.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(test.taken(), [1, 3, 1007, 4, 5]);
    }

    #[test]
    fn requests_go_before_tiles_and_text_after() {
        let test = Test::new();
        test.want(&[1, 2]);
        assert_eq!(test.next(), "a 1");
        let (text, _keep) = channel();
        test.thread.text(A, 7, text);
        let (sizes, sizes_result) = channel();
        test.thread.page_sizes(A, 3..5, sizes);
        test.finish();
        assert_eq!(test.next(), "a 2");
        // Answered although page 2 is still being drawn.
        let sizes = sizes_result.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(
            sizes.iter().map(|s| s.height).collect::<Vec<_>>(),
            [4.0, 5.0]
        );
        test.finish();
        test.reads(&[7]);
    }

    /// PDFium keeps something of every page it has opened. For a book that is much.
    #[test]
    fn many_pages_are_read_from_one_copy_that_is_closed_in_the_end() {
        let test = Test::new();
        test.want(&[1]);
        assert_eq!(test.next(), "a 1");
        let texts: Vec<_> = (5..9)
            .map(|page| {
                let (reply, text) = channel();
                test.thread.text(A, page, reply);
                text
            })
            .collect();
        test.finish();
        test.reads(&[5, 6, 7, 8]);
        for text in texts {
            text.recv_timeout(WAIT).unwrap().unwrap();
        }
        // The document in view is still open.
        test.want(&[2]);
        assert_eq!(test.next(), "a 2");
        test.finish();
    }

    #[test]
    fn one_unreadable_page_size_does_not_spoil_the_others() {
        let test = Test::new();
        let (reply, sizes) = channel();
        test.thread.page_sizes(A, 49..52, reply);
        let sizes = sizes.recv_timeout(WAIT).unwrap().unwrap();
        let heights: Vec<f32> = sizes.iter().map(|s| s.height).collect();
        assert_eq!(heights, [50.0, 1.0, 52.0]);
    }

    impl Drop for FakeDocument {
        fn drop(&mut self) {
            let _ = self.log.send(format!("close {}", self.name));
        }
    }

    #[test]
    fn nothing_from_a_closed_document_reaches_another() {
        let test = Test::new();
        test.want(&[3]);
        assert_eq!(test.next(), "a 3");
        test.finish();
        test.ready.recv_timeout(WAIT).unwrap();
        // One tile is finished, the next is being rendered, and more is waiting.
        test.want(&[1, 2]);
        assert_eq!(test.next(), "a 1");
        let (text, text_result) = channel();
        test.thread.text(A, 5, text);
        let (sizes, sizes_result) = channel();
        test.thread.page_sizes(A, 0..1, sizes);
        test.thread.close(A);
        let (reply, opened) = channel();
        test.thread.open(B, "b".into(), None, reply);
        // The other document wants the very same tiles.
        test.want_for(B, vec![Want::Tile(tile(1))]);
        test.finish();
        assert_eq!(test.next(), "close a");
        assert_eq!(test.next(), "open b");
        assert_eq!(opened.recv_timeout(WAIT).unwrap().unwrap().pages, 100);
        assert_eq!(test.next(), "b 1");
        test.finish();
        test.ready.recv_timeout(WAIT).unwrap();
        let finished = test.thread.take_finished();
        assert!(matches!(finished[..], [(B, Done::Tile(..))]));
        assert!(text_result.recv_timeout(WAIT).is_err(), "never answered");
        assert!(sizes_result.recv_timeout(WAIT).is_err(), "never answered");
    }

    /// Switching to another tab and back while a tile is being rendered.
    #[test]
    fn documents_stay_open_side_by_side_and_results_say_whose_they_are() {
        let test = Test::new();
        test.want(&[1, 2]);
        assert_eq!(test.next(), "a 1");
        let (reply, opened) = channel();
        test.thread.open(B, "b".into(), None, reply);
        test.thread.rest(A);
        test.want_for(B, vec![Want::Tile(tile(1))]);
        test.finish();
        assert_eq!(test.next(), "open b");
        opened.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(test.next(), "rest a");
        assert_eq!(test.next(), "b 1");
        test.finish();
        test.want(&[2]);
        // Not opened again.
        assert_eq!(test.next(), "a 2");
        test.finish();
        let (reply, text) = channel();
        test.thread.text(B, 5, reply);
        text.recv_timeout(WAIT).unwrap().unwrap();
        let owners = test.thread.take_finished().into_iter().map(|(id, _)| id.0);
        assert_eq!(owners.collect::<Vec<_>>(), [1, 2, 1]);
    }

    /// Both sides of a split view, with the same page of two documents.
    #[test]
    fn two_documents_are_drawn_in_one_order() {
        let test = Test::new();
        test.thread.open(B, "b".into(), None, Box::new(|_| ()));
        assert_eq!(test.next(), "open b");
        let (one, two) = (Want::Tile(tile(1)), Want::Tile(tile(2)));
        test.thread
            .want(vec![(A, one), (B, one), (A, two), (B, two)]);
        for expected in ["a 1", "b 1", "a 2", "b 2"] {
            assert_eq!(test.next(), expected);
            if expected == "a 2" {
                // One is closed while the other one is still wanted.
                test.thread.close(A);
            }
            test.finish();
            if expected == "a 2" {
                assert_eq!(test.next(), "close a");
            }
        }
    }

    fn read(test: &Test, page: usize, last: bool) -> Receiver<PageContent> {
        let (send, content) = mpsc::channel();
        let reply = Box::new(move |found| {
            let _ = send.send(found);
        });
        test.thread.reader().read(A, page, last, reply);
        content
    }

    /// The index is built for a long time, and everything else goes first.
    #[test]
    fn pages_for_the_index_come_after_everything_else_from_one_copy() {
        let test = Test::new();
        test.want(&[1]);
        assert_eq!(test.next(), "a 1");
        let first = read(&test, 7, false);
        let job = SaveJob {
            from: "a".into(),
            password: None,
            changes: Default::default(),
            to: "new".into(),
            out: std::fs::File::open("/dev/null").unwrap(),
        };
        let (reply, saved) = channel();
        test.thread.writer().save(job, reply);
        let (reply, _text) = channel();
        test.thread.text(A, 5, reply);
        test.finish();
        test.reads(&[5]);
        for _ in 0..3 {
            assert_eq!(test.next(), "save");
            test.finish();
        }
        saved.recv_timeout(WAIT).unwrap().unwrap();
        assert_eq!(test.next(), "open a");
        assert_eq!(test.next(), "text 7");
        assert_eq!(test.next(), "links 7");
        // Something comes into view between two steps.
        test.want(&[2]);
        test.finish();
        assert_eq!(test.next(), "a 2");
        // The copy that a search needs meanwhile is the same one.
        let (reply, _text) = channel();
        test.thread.text(A, 6, reply);
        test.finish();
        assert_eq!(test.next(), "text 6");
        for _ in 0..2 {
            assert_eq!(test.next(), "links 7");
            assert!(first.try_recv().is_err());
            test.finish();
        }
        assert_eq!(first.recv_timeout(WAIT).unwrap().size.height, 8.0);
        // Page 50 is damaged. It has the size of the first one.
        let last = read(&test, 50, true);
        assert_eq!(test.next(), "text 50");
        for _ in 0..3 {
            assert_eq!(test.next(), "links 50");
            test.finish();
        }
        assert_eq!(test.next(), "close a");
        assert_eq!(last.recv_timeout(WAIT).unwrap().size.height, 1.0);
    }

    /// PDFium would keep 130 KB of each of a thousand pages.
    #[test]
    fn a_long_document_is_read_from_several_copies() {
        let test = Test::new();
        for page in 0..FROM_ONE_COPY + 1 {
            let content = read(&test, page, page == FROM_ONE_COPY);
            if page % FROM_ONE_COPY == 0 {
                assert_eq!(test.next(), "open a");
            }
            assert_eq!(test.next(), format!("text {page}"));
            for _ in 0..3 {
                assert_eq!(test.next(), format!("links {page}"));
                test.finish();
            }
            content.recv_timeout(WAIT).unwrap();
            if page + 1 == FROM_ONE_COPY || page == FROM_ONE_COPY {
                assert_eq!(test.next(), "close a");
            }
        }
    }

    #[test]
    fn a_closed_document_is_not_read_any_further() {
        let test = Test::new();
        let content = read(&test, 7, false);
        assert_eq!(test.next(), "open a");
        assert_eq!(test.next(), "text 7");
        assert_eq!(test.next(), "links 7");
        test.thread.close(A);
        test.finish();
        // Itself and the copy.
        assert_eq!(test.next(), "close a");
        assert_eq!(test.next(), "close a");
        assert!(content.recv_timeout(WAIT).is_err(), "never answered");
        assert!(read(&test, 8, false).recv_timeout(WAIT).is_err());
        assert!(test.log.try_recv().is_err());
    }

    /// Saving takes long, and what is in view must not wait for it.
    #[test]
    fn saving_goes_on_only_when_nothing_else_is_to_be_done() {
        let test = Test::new();
        let job = |from: &str| SaveJob {
            from: from.into(),
            password: None,
            changes: Default::default(),
            to: "new".into(),
            out: std::fs::File::open("/dev/null").unwrap(),
        };
        let (reply, saved) = channel();
        test.thread.writer().save(job("a"), reply);
        assert_eq!(test.next(), "save");
        test.want_for(A, vec![Want::Highlights(3), Want::Tile(tile(1))]);
        test.finish();
        assert_eq!(test.next(), "highlights 3");
        assert_eq!(test.next(), "a 1");
        // The document is closed meanwhile.
        test.thread.close(A);
        test.finish();
        assert_eq!(test.next(), "close a");
        for _ in 0..2 {
            assert_eq!(test.next(), "save");
            assert!(saved.try_recv().is_err());
            test.finish();
        }
        saved.recv_timeout(WAIT).unwrap().unwrap();
        let (reply, saved) = channel();
        test.thread.writer().save(job("bad"), reply);
        assert!(saved.recv_timeout(WAIT).unwrap().is_err());
        // Not even a mistake in the program ends the thread.
        let (reply, saved) = channel();
        test.thread.writer().save(job("breaks"), reply);
        assert_eq!(test.next(), "save");
        test.finish();
        assert!(saved.recv_timeout(WAIT).unwrap().is_err());
        test.thread.open(A, "a".into(), None, Box::new(|_| ()));
        assert_eq!(test.next(), "open a");
    }

    #[test]
    fn a_failed_open_leaves_no_document() {
        let test = Test::new();
        let (bad, bad_result) = channel();
        let (sizes, sizes_result) = channel();
        test.thread.open(A, "bad".into(), None, bad);
        test.thread.page_sizes(A, 0..1, sizes);
        assert!(bad_result.recv_timeout(WAIT).unwrap().is_err());
        assert!(sizes_result.recv_timeout(WAIT).unwrap().is_err());
    }

    #[test]
    fn a_missing_backend_answers_with_its_error() {
        let thread = RenderThread::start(|| Err::<Fake, _>(Error::Library("gone".into())), || ())
            .expect("starts");
        let (reply, result) = channel();
        thread.open(A, "a".into(), None, reply);
        let error = result.recv_timeout(WAIT).unwrap().unwrap_err().to_string();
        assert!(error.contains("gone"), "{error}");
    }

    #[test]
    fn a_crashed_backend_leaves_no_request_waiting() {
        let test = Test::new();
        test.want(&[13]);
        assert_eq!(test.next(), "a 13");
        let (before, before_result) = channel::<PageText>();
        test.thread.text(A, 1, before);
        test.finish();
        assert_eq!(
            before_result.recv_timeout(WAIT).unwrap_err(),
            mpsc::RecvTimeoutError::Disconnected
        );
        let (after, after_result) = channel::<PageText>();
        test.thread.text(A, 1, after);
        assert_eq!(
            after_result.recv_timeout(WAIT).unwrap_err(),
            mpsc::RecvTimeoutError::Disconnected
        );
    }
}
