//! Saves the state of the window on a thread of its own, so that the interface never waits
//! for the disk.
//!
//! A change is written once nothing has changed for a moment, and at the latest after
//! [`LONGEST`]. That is the most a crash can lose. Highlights are written at once.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use frakreader_analysis::RULES;
use frakreader_model::{Correction, FileStamp, Index, OutlineItem};
use frakreader_render::DocumentId;
use frakreader_store::{
    FileHash, Highlights, Lost, PageOfHighlights, Pin, SaveTarget, State, Store, View, hash_file,
};

const QUIET: Duration = Duration::from_millis(400);
const LONGEST: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug)]
pub enum Saved {
    /// What the last session left. Always the first answer. The text is for the user.
    State(State, Option<String>),
    /// The contents of a file are known, where the reader last was in it, if ever, and what
    /// is pinned, highlighted and corrected in it, and its outline if that was changed.
    Place(
        DocumentId,
        FileHash,
        Option<View>,
        Vec<Pin>,
        Highlights,
        Vec<Correction>,
        Option<Vec<OutlineItem>>,
    ),
    /// The index of a document, or that there is none yet. Comes after its place, and also
    /// if nothing can be known about it.
    Index(DocumentId, Option<Arc<Index>>),
    /// Something could not be saved.
    Failed(String),
}

/// What has changed about the highlights of a document, what was put right in it, and its outline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    /// What there is on these pages now. Nothing if nothing is known any more.
    pub pages: BTreeMap<usize, Option<PageOfHighlights>>,
    pub lost: Option<Vec<Lost>>,
    pub target: Option<SaveTarget>,
    /// New corrections, and those that are taken back, by when they were made. Each is saved by
    /// itself, as another window may have the same paper.
    pub corrections: BTreeMap<i64, Option<Correction>>,
    /// The outline as it is now, or that it is that of the paper itself again.
    pub outline: Option<Option<Vec<OutlineItem>>>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn add(&mut self, newer: Self) {
        self.pages.extend(newer.pages);
        self.lost = newer.lost.or(self.lost.take());
        self.target = newer.target.or(self.target.take());
        self.corrections.extend(newer.corrections);
        self.outline = newer.outline.or(self.outline.take());
    }
}

/// A document was written anew by the app.
pub struct Succession {
    pub old: FileHash,
    pub new: FileHash,
    pub path: PathBuf,
    /// The new file as it will be.
    pub stamp: FileStamp,
    pub highlights: Highlights,
    /// The new file has the outline that the user has made, so nothing is kept of it beside.
    pub has_outline: bool,
}

/// An index that was built from a file.
pub struct Built {
    pub path: PathBuf,
    /// Of the document that was open.
    pub hash: FileHash,
    pub index: Arc<Index>,
}

enum Job {
    Save(State),
    Pins(FileHash, Vec<Pin>),
    Highlights(FileHash, Changes),
    Index(Built),
    Succeed(Box<Succession>, Sender<Result<(), String>>),
    Identify(DocumentId, PathBuf),
    Hashed(DocumentId, PathBuf, FileStamp, FileHash),
    /// The file could not be read.
    Unknown(DocumentId),
    Quit,
}

/// Dropping it writes what is not written yet, and waits for that.
pub struct Saver {
    jobs: Sender<Job>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    /// `answer` is called on other threads.
    pub fn start(
        folder: PathBuf,
        answer: impl Fn(Saved) + Clone + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, waiting) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let hasher = Hasher {
            jobs: jobs.clone(),
            running: Arc::clone(&running),
        };
        let thread = thread::Builder::new().name("store".into()).spawn(move || {
            let opening = frakreader_store::open(&folder);
            answer(Saved::State(opening.state, opening.notice));
            match opening.store {
                Some(store) => work(store, &waiting, &hasher, &answer),
                None => know_nothing(&waiting, &answer),
            }
        })?;
        Ok(Self {
            jobs,
            running,
            thread: Some(thread),
        })
    }

    pub fn save(&self, state: State) {
        // It fails if nothing can be saved, which the user has been told.
        let _ = self.jobs.send(Job::Save(state));
    }

    /// Everything that is pinned in a document now.
    pub fn save_pins(&self, hash: FileHash, pins: Vec<Pin>) {
        let _ = self.jobs.send(Job::Pins(hash, pins));
    }

    pub fn save_highlights(&self, hash: FileHash, changes: Changes) {
        let _ = self.jobs.send(Job::Highlights(hash, changes));
    }

    /// Never for a document with a password: the index holds much of its text.
    pub fn save_index(&self, built: Built) {
        let _ = self.jobs.send(Job::Index(built));
    }

    /// Something that another thread can use to say that a document has a new hash.
    pub fn successions(&self) -> Successions {
        Successions(self.jobs.clone())
    }

    /// Asks for the hash of a file and the place in it, answered by [`Saved::Place`]: at
    /// once if the file was read before, or else as soon as it has been read. Then comes
    /// [`Saved::Index`].
    pub fn identify(&self, document: DocumentId, path: PathBuf) {
        let _ = self.jobs.send(Job::Identify(document, path));
    }
}

#[derive(Clone)]
pub struct Successions(Sender<Job>);

impl Successions {
    /// Takes everything along that belongs to a document, and waits until that is written.
    pub fn announce(&self, succession: Succession) -> Result<(), String> {
        let (done, answer) = mpsc::channel();
        let gone = "tabs and places are not being saved";
        let job = Job::Succeed(Box::new(succession), done);
        self.0.send(job).map_err(|_| gone.to_owned())?;
        answer.recv().unwrap_or_else(|_| Err(gone.into()))
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.jobs.send(Job::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Reads files on threads that end when they are done, as large ones take a while.
struct Hasher {
    jobs: Sender<Job>,
    running: Arc<AtomicBool>,
}

impl Hasher {
    fn start(&self, document: DocumentId, path: PathBuf) {
        let (jobs, running) = (self.jobs.clone(), Arc::clone(&self.running));
        let go_on = move || running.load(Ordering::Relaxed);
        // Without a thread or a hash, the place is still saved with the tab.
        let _ = thread::Builder::new().name("hash".into()).spawn(move || {
            let _ = jobs.send(match hash_file(&path, go_on) {
                Ok(Some((hash, stamp))) => Job::Hashed(document, path, stamp, hash),
                _ => Job::Unknown(document),
            });
        });
    }
}

/// There is no database. What is asked still gets an answer.
fn know_nothing(jobs: &Receiver<Job>, answer: &impl Fn(Saved)) {
    for job in jobs {
        match job {
            Job::Identify(document, _) => answer(Saved::Index(document, None)),
            Job::Quit => return,
            _ => {}
        }
    }
}

/// Says what is known of a document from before.
fn tell(
    store: &Store,
    unsaved: &Unsaved,
    document: DocumentId,
    hash: FileHash,
    answer: &impl Fn(Saved),
) {
    answer(known(store, unsaved, document, hash));
    // It takes a little longer to read, and can be built anew.
    let index = store.index(hash, RULES).ok().flatten();
    answer(Saved::Index(document, index.map(Arc::new)));
}

fn known(store: &Store, unsaved: &Unsaved, document: DocumentId, hash: FileHash) -> Saved {
    let place = store.place(hash).ok().flatten();
    // The paper may have been closed a moment ago.
    let pins = unsaved.pins.get(&hash).cloned();
    let pins = pins.unwrap_or_else(|| store.pins(hash).unwrap_or_default());
    let highlights = store.highlights(hash).unwrap_or_default();
    let corrections = store.corrections(hash).unwrap_or_default();
    let outline = store.outline(hash).unwrap_or_default();
    Saved::Place(
        document,
        hash,
        place,
        pins,
        highlights,
        corrections,
        outline,
    )
}

/// What is not written yet.
#[derive(Default)]
struct Unsaved {
    state: Option<State>,
    /// Places in documents of tabs that were closed before they were written.
    closed: HashMap<FileHash, View>,
    pins: HashMap<FileHash, Vec<Pin>>,
    highlights: HashMap<FileHash, Changes>,
    /// When to write.
    due: Option<Instant>,
    latest: Option<Instant>,
}

impl Unsaved {
    fn add(&mut self, state: State, now: Instant) {
        if let Some(old) = self.state.replace(state) {
            let places = old.tabs.iter().filter_map(|tab| tab.hash.zip(tab.view));
            self.closed.extend(places);
        }
        self.wait(now);
    }

    /// Until nothing changes for a moment, but not for ever.
    fn wait(&mut self, now: Instant) {
        let latest = *self.latest.get_or_insert(now + LONGEST);
        self.due = Some(latest.min(now + QUIET));
    }

    fn write(&mut self, store: &mut Store) -> Result<(), frakreader_store::Error> {
        (self.due, self.latest) = (None, None);
        for (hash, pins) in &self.pins {
            store.set_pins(*hash, pins)?;
        }
        self.pins.clear();
        self.write_highlights(store)?;
        let Some(state) = &self.state else {
            return Ok(());
        };
        // The places of open tabs are in the state, and newer.
        let closed: Vec<_> = self
            .closed
            .iter()
            .map(|(hash, view)| (*hash, *view))
            .collect();
        store.save(state, &closed)?;
        // Kept if it failed, to be tried again with the next change.
        self.state = None;
        self.closed.clear();
        Ok(())
    }
}

impl Unsaved {
    fn write_highlights(&mut self, store: &mut Store) -> Result<(), frakreader_store::Error> {
        for (hash, changes) in &self.highlights {
            let Changes {
                pages,
                lost,
                target,
                corrections,
                outline,
            } = changes;
            if !corrections.is_empty() {
                store.change_corrections(*hash, corrections)?;
            }
            if let Some(outline) = outline {
                store.set_outline(*hash, outline.as_deref())?;
            }
            store.set_highlights(*hash, pages, lost.as_deref(), target.as_ref())?;
        }
        self.highlights.clear();
        Ok(())
    }
}

fn work(mut store: Store, jobs: &Receiver<Job>, hasher: &Hasher, answer: &impl Fn(Saved)) {
    let mut unsaved = Unsaved::default();
    let mut has_failed = false;
    loop {
        let job = match unsaved.due {
            Some(due) => jobs.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match job {
            Ok(Job::Save(state)) => {
                unsaved.add(state, Instant::now());
                continue;
            }
            Ok(Job::Pins(hash, pins)) => {
                unsaved.pins.insert(hash, pins);
                unsaved.wait(Instant::now());
                continue;
            }
            Ok(Job::Highlights(hash, changes)) => {
                unsaved.highlights.entry(hash).or_default().add(changes);
                // They are the reader's work. If it fails, it is tried again and reported.
                if unsaved.write_highlights(&mut store).is_err() {
                    unsaved.wait(Instant::now());
                }
                continue;
            }
            Ok(Job::Index(Built { path, hash, index })) => {
                // The file may have been written over while it was read.
                let stamp = FileStamp::of(&path);
                let now = stamp.and_then(|stamp| store.known(&path, stamp).ok().flatten());
                if now == Some(hash) {
                    // If this fails, it is built again next time.
                    let _ = store.set_index(hash, RULES, &index);
                }
                continue;
            }
            Ok(Job::Succeed(succession, done)) => {
                let Succession {
                    old,
                    new,
                    path,
                    stamp,
                    highlights,
                    has_outline,
                } = *succession;
                let written = unsaved.write(&mut store).and_then(|()| {
                    store.succeed((old, new), &path, stamp, &highlights, has_outline)
                });
                let _ = done.send(written.map_err(|error| error.to_string()));
                continue;
            }
            Ok(Job::Identify(document, path)) => {
                // What is not written yet belongs to it as well.
                let _ = unsaved.write_highlights(&mut store);
                let hash =
                    FileStamp::of(&path).and_then(|stamp| store.known(&path, stamp).ok().flatten());
                match hash {
                    Some(hash) => tell(&store, &unsaved, document, hash, answer),
                    None => hasher.start(document, path),
                }
                continue;
            }
            Ok(Job::Hashed(document, path, stamp, hash)) => {
                // If this fails, the file is read again next time.
                let _ = unsaved.write_highlights(&mut store);
                let _ = store.remember_version(&path, stamp, hash);
                tell(&store, &unsaved, document, hash, answer);
                continue;
            }
            Ok(Job::Unknown(document)) => {
                answer(Saved::Index(document, None));
                continue;
            }
            Err(RecvTimeoutError::Timeout) | Ok(Job::Quit) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let quit = matches!(job, Ok(Job::Quit));
        match unsaved.write(&mut store) {
            Ok(()) => has_failed = false,
            Err(error) => {
                if quit {
                    eprintln!("could not save the tabs and places: {error}");
                } else if !std::mem::replace(&mut has_failed, true) {
                    answer(Saved::Failed(format!(
                        "Tabs and places could not be saved: {error}"
                    )));
                }
            }
        }
        if quit {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use frakreader_store::{Fit, Tab};

    use super::*;

    const WAIT: Duration = Duration::from_secs(10);

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("frakreader-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    struct Test {
        saver: Saver,
        answers: Receiver<Saved>,
    }

    fn start(folder: &Path) -> (Test, State) {
        let (send, answers) = mpsc::channel();
        let answer = move |saved| {
            let _ = send.send(saved);
        };
        let saver = Saver::start(folder.into(), answer).unwrap();
        let test = Test { saver, answers };
        match test.answers.recv_timeout(WAIT).unwrap() {
            Saved::State(state, None) => (test, state),
            other => panic!("{other:?}"),
        }
    }

    impl Test {
        fn identify(&self, path: &Path) -> (FileHash, Option<usize>) {
            let (hash, page, _) = self.identify_with_pins(path);
            (hash, page)
        }

        fn identify_with_pins(&self, path: &Path) -> (FileHash, Option<usize>, Vec<Pin>) {
            self.saver.identify(DocumentId(7), path.into());
            let found = match self.answers.recv_timeout(WAIT).unwrap() {
                Saved::Place(DocumentId(7), hash, place, pins, ..) => {
                    (hash, place.map(|p| p.page), pins)
                }
                other => panic!("{other:?}"),
            };
            self.index();
            found
        }

        /// The answer about the index, which comes last.
        fn index(&self) -> Option<Arc<Index>> {
            match self.answers.recv_timeout(WAIT).unwrap() {
                Saved::Index(DocumentId(7), index) => index,
                other => panic!("{other:?}"),
            }
        }
    }

    fn state(tabs: &[(&Path, Option<FileHash>, usize)]) -> State {
        let tab = |(path, hash, page): &(&Path, Option<FileHash>, usize)| Tab {
            path: path.to_path_buf(),
            hash: *hash,
            view: Some(View {
                page: *page,
                x: 0.0,
                y: 0.0,
                below: 0.0,
                scale: 1.0,
                fit: Fit::Width,
                window: (1, 1),
                density: 1.0,
                turn: 0,
                spread: frakreader_store::Spread::Single,
            }),
            split: None,
        };
        State {
            tabs: tabs.iter().map(tab).collect(),
            ..State::default()
        }
    }

    #[test]
    fn the_last_change_is_written_when_the_app_quits() {
        let folder = folder("quit");
        let (test, _) = start(&folder);
        for page in 0..100 {
            test.saver.save(state(&[(Path::new("/a.pdf"), None, page)]));
        }
        drop(test);
        let (_, state) = start(&folder);
        assert_eq!(state.tabs[0].view.unwrap().page, 99);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Without quitting: another program looks at the database while this one goes on, as
    /// after a crash.
    #[test]
    fn a_change_is_written_soon_even_if_changes_never_stop() {
        let folder = folder("soon");
        let (test, _) = start(&folder);
        let start = Instant::now();
        let path = Path::new("/a.pdf");
        let mut saved = false;
        let file = folder.join("state.db");
        let before = FileStamp::of(&file);
        for page in 0.. {
            test.saver.save(state(&[(path, None, page)]));
            thread::sleep(Duration::from_millis(20));
            saved = FileStamp::of(&file) != before;
            if saved || start.elapsed() > 4 * LONGEST {
                break;
            }
        }
        assert!(saved, "after {:?}", start.elapsed());
        assert!(start.elapsed() > QUIET, "not at every change");
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_index_is_kept_for_the_file_it_was_built_from() {
        let folder = folder("index");
        let (test, _) = start(&folder);
        let path = folder.join("a.pdf");
        std::fs::write(&path, "one").unwrap();
        let (hash, _) = test.identify(&path);
        let index = Arc::new(Index {
            proofs: Vec::new(),
            high_links: true,
            ..Index::default()
        });
        let build = |hash| {
            test.saver.save_index(Built {
                path: path.clone(),
                hash,
                index: Arc::clone(&index),
            });
            test.saver.identify(DocumentId(7), path.clone());
            assert!(matches!(
                test.answers.recv_timeout(WAIT),
                Ok(Saved::Place(..))
            ));
            test.index()
        };
        assert_eq!(build(hash).as_ref(), Some(&index));
        // Another paper was written to the same place while the first one was read.
        std::fs::write(&path, "another").unwrap();
        assert_eq!(build(hash), None);
        let (new, _) = test.identify(&path);
        assert_ne!(new, hash);
        assert_eq!(build(new).as_ref(), Some(&index));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Or else the paper would wait for ever, and its links would never be corrected.
    #[test]
    fn there_is_an_answer_about_the_index_whatever_happens() {
        let folder = folder("no-index");
        let (test, _) = start(&folder);
        test.saver
            .identify(DocumentId(7), folder.join("missing.pdf"));
        assert_eq!(test.index(), None);
        drop(test);
        // A file is where the folder should be, so there is no database at all.
        let file = folder.join("file");
        std::fs::write(&file, "x").unwrap();
        let (send, answers) = mpsc::channel();
        let saver = Saver::start(file, move |saved| drop(send.send(saved))).unwrap();
        assert!(matches!(answers.recv_timeout(WAIT), Ok(Saved::State(..))));
        saver.identify(DocumentId(7), folder.join("missing.pdf"));
        let test = Test { saver, answers };
        assert_eq!(test.index(), None);
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// They are the work of the reader, so a crash must not take the last ones along.
    #[test]
    fn highlights_are_written_at_once() {
        let folder = folder("highlights-at-once");
        let (test, _) = start(&folder);
        let file = folder.join("state.db");
        let before = FileStamp::of(&file);
        let changes = Changes {
            target: Some(SaveTarget::File),
            ..Changes::default()
        };
        let start = Instant::now();
        test.saver.save_highlights(FileHash([7; 32]), changes);
        while FileStamp::of(&file) == before && start.elapsed() < WAIT {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(start.elapsed() < QUIET, "after {:?}", start.elapsed());
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_place_in_a_closed_document_is_kept_even_if_it_was_not_written_yet() {
        let folder = folder("closed");
        let file = folder.join("a.pdf");
        std::fs::write(&file, "a paper").unwrap();
        let (test, _) = start(&folder);
        let (hash, place) = test.identify(&file);
        assert_eq!(place, None);
        test.saver.save(state(&[(&file, Some(hash), 4)]));
        test.saver.save(state(&[(&file, Some(hash), 5)]));
        test.saver.save(state(&[])); // the tab is closed
        drop(test);
        let (test, state) = start(&folder);
        assert!(state.tabs.is_empty());
        assert_eq!(test.identify(&file), (hash, Some(5)));
        // The same paper somewhere else.
        let copy = folder.join("copy.pdf");
        std::fs::copy(&file, &copy).unwrap();
        assert_eq!(test.identify(&copy), (hash, Some(5)));
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn pins_are_known_before_they_are_written_and_after_a_restart() {
        let folder = folder("pins");
        let file = folder.join("a.pdf");
        std::fs::write(&file, "a paper").unwrap();
        let pins = |pages: &[usize]| -> Vec<Pin> {
            let pin = |page: &usize| Pin {
                inferred: None,
                page: *page,
                point: None,
                parts: Vec::new(),
            };
            pages.iter().map(pin).collect()
        };
        let (test, _) = start(&folder);
        let (hash, _, none) = test.identify_with_pins(&file);
        assert_eq!(none, []);
        test.saver.save_pins(hash, pins(&[3]));
        test.saver.save_pins(hash, pins(&[3, 1]));
        assert_eq!(test.identify_with_pins(&file).2, pins(&[3, 1]));
        drop(test);
        let (test, _) = start(&folder);
        assert_eq!(test.identify_with_pins(&file).2, pins(&[3, 1]));
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_missing_file_has_no_place_and_does_no_harm() {
        let folder = folder("missing");
        let (test, _) = start(&folder);
        test.saver.identify(DocumentId(7), folder.join("none.pdf"));
        assert_eq!(test.index(), None);
        let file = folder.join("a.pdf");
        std::fs::write(&file, "a paper").unwrap();
        test.identify(&file);
        drop(test);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
