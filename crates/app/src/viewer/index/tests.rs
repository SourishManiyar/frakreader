//! The index in the viewer: without a window, and with papers that a made-up backend has.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use frakreader_model::{
    Area, Destination, Highlight, Image, Link, OutlineItem, PageText, Password, PixelSize, Point,
    Rect, Size, Target,
};
use frakreader_pdf::{Backend, Document, Error, Pdfium, Saving, Writable};

use super::super::saving::tests::one_at_a_time;
use super::super::tests::{open, send, viewer};
use super::*;
use crate::inferred::Allowed;

/// Only the links of the document.
const NONE: Allowed = Allowed {
    links: false,
    previews: false,
};
use crate::page::LinkId;
use crate::saver::{Saved, Saver};
use crate::selection::tests::page as text;

const WAIT: Duration = Duration::from_secs(20);
const ID: DocumentId = DocumentId(1);

/// Papers by their names.
struct Papers;

struct Paper {
    pages: usize,
    damaged: bool,
    empty: bool,
    steps: Cell<u32>,
}

impl Backend for Papers {
    fn open(&self, path: &Path, _: Option<&str>) -> frakreader_pdf::Result<Box<dyn Document>> {
        let is = |name: &str| path.ends_with(name);
        Ok(Box::new(Paper {
            pages: if is("long.pdf") { 1000 } else { 30 },
            damaged: is("damaged.pdf"),
            empty: is("scan.pdf"),
            steps: Cell::new(0),
        }))
    }
    fn save(
        &self,
        _: &Path,
        _: Option<Password>,
        _: frakreader_pdf::Changes,
        _: &Path,
        _: fs::File,
    ) -> frakreader_pdf::Result<Box<dyn Saving>> {
        Err(Error::Password)
    }
}

impl Document for Paper {
    fn page_count(&self) -> usize {
        self.pages
    }
    fn page_size(&self, page: usize) -> frakreader_pdf::Result<Size> {
        if self.damaged && page > 0 {
            return Err(Error::NoSuchPage(page));
        }
        Ok(Size {
            width: 595.0,
            height: 842.0,
        })
    }
    fn render(&self, page: usize, _: PixelSize, _: Area) -> frakreader_pdf::Result<Image> {
        Err(Error::NoSuchPage(page))
    }
    fn text(&self, page: usize) -> frakreader_pdf::Result<PageText> {
        if self.damaged {
            return Err(Error::NoSuchPage(page));
        }
        if self.empty {
            return Ok(PageText::default());
        }
        let title = format!("Theorem {}. Every page has a number at its foot.", page + 1);
        let before = format!("We use Theorem {page} once more, as it was shown in [3].");
        Ok(text(&[
            "Some text begins here.",
            &before,
            "It goes on here.",
            &title,
            "It is never the same.",
        ]))
    }
    /// Takes two steps.
    fn links(&self, page: usize) -> frakreader_pdf::Result<Option<Vec<Link>>> {
        if self.damaged {
            return Err(Error::NoSuchPage(page));
        }
        self.steps.set(self.steps.get() + 1);
        Ok(self.steps.get().is_multiple_of(2).then(Vec::new))
    }
    fn highlights(&self, _: usize) -> frakreader_pdf::Result<Vec<Highlight>> {
        Ok(Vec::new())
    }
    fn writable(&self) -> Writable {
        Writable::Yes
    }
    fn outline(&self) -> frakreader_pdf::Result<Option<Vec<OutlineItem>>> {
        Ok(Some(Vec::new()))
    }
}

type Done = (DocumentId, Attempt, Arc<Index>);

/// A viewer with one tab, and what comes from its other threads.
struct Test {
    viewer: Viewer,
    built: Receiver<Done>,
}

impl Test {
    fn new<B: Backend + 'static>(
        create: impl FnOnce() -> frakreader_pdf::Result<B> + Send + 'static,
        path: &Path,
    ) -> Self {
        let mut viewer = viewer(0, None);
        let thread = RenderThread::start(create, || ()).unwrap();
        let (send, built) = mpsc::channel();
        let done = move |id, attempt, index| {
            let _ = send.send((id, attempt, index));
        };
        viewer.indexer = Some(Indexer::start(thread.reader(), done).unwrap());
        viewer.thread = Some(thread);
        viewer.tab_mut().path = Some(path.into());
        let mut test = Self { viewer, built };
        test.open(None);
        test
    }

    /// Opens the document of the tab, as if for the first time.
    fn open(&mut self, password: Option<&str>) {
        let password = password.map(|password| Password::new(password.into()));
        let tab = self.viewer.tab_mut();
        tab.password.clone_from(&password);
        (tab.load, tab.index) = (Load::Opening, Indexed::Unknown);
        let path = tab.path.clone().unwrap();
        let (done, opened) = mpsc::channel();
        let reply = Box::new(move |result| drop(done.send(result)));
        let thread = self.viewer.thread.as_ref().unwrap();
        thread.open(ID, path, password, reply);
        let opened = opened.recv_timeout(WAIT).unwrap().unwrap();
        let pages = opened.pages;
        send(&mut self.viewer, Message::Opened(ID, Ok(opened)));
        assert_eq!(self.viewer.tab().view.as_ref().unwrap().pages(), pages);
    }

    /// Everything in view is there.
    fn is_idle(&mut self) {
        self.viewer.idle = true;
        self.viewer.start_indexing();
    }

    fn is_building(&self) -> bool {
        matches!(self.viewer.tab().index, Indexed::Building(_))
    }

    /// Waits for the index, and hands it to the viewer.
    fn finish(&mut self) -> Arc<Index> {
        let (id, attempt, index) = self.built.recv_timeout(WAIT).expect("it is built");
        send(
            &mut self.viewer,
            Message::Built(id, attempt, Arc::clone(&index)),
        );
        assert!(matches!(self.viewer.tab().index, Indexed::Ready(_)));
        index
    }
}

#[test]
fn an_index_is_built_when_nothing_else_is_to_be_done_and_only_once() {
    let mut test = Test::new(|| Ok(Papers), Path::new("/a.pdf"));
    test.viewer.idle = false;
    test.viewer.start_indexing();
    assert!(!test.is_building(), "tiles are still missing");
    test.viewer.first_shown.1 = false;
    test.is_idle();
    assert!(!test.is_building(), "the first page is not shown yet");
    test.viewer.first_shown.1 = true;
    test.is_idle();
    assert!(test.is_building());
    let index = test.finish();
    assert_eq!(index.things.len(), 30);
    assert!(index.mentions.len() >= 29);
    test.is_idle();
    assert!(!test.is_building(), "it has one");
}

#[test]
fn long_papers_damaged_ones_and_scans_cause_no_trouble() {
    // A number of four digits is taken for a year.
    for (name, pages) in [("long.pdf", 999), ("damaged.pdf", 0), ("scan.pdf", 0)] {
        let path = Path::new("/").join(name);
        let mut test = Test::new(|| Ok(Papers), &path);
        test.is_idle();
        assert_eq!(test.finish().things.len(), pages, "{name}");
    }
}

#[test]
fn a_closed_paper_is_not_read_any_further_and_another_one_is() {
    let mut test = Test::new(|| Ok(Papers), Path::new("/long.pdf"));
    test.is_idle();
    assert!(test.is_building());
    // Closed to save memory, and opened again: it starts anew.
    test.viewer.thread.as_ref().unwrap().close(ID);
    test.viewer.tab_mut().load = Load::Closed;
    test.open(None);
    assert!(!test.is_building());
    test.is_idle();
    let index = test.finish();
    assert_eq!(index.things.len(), 999);
    assert!(test.built.try_recv().is_err(), "only the second attempt");
    // An answer for a tab that is gone, and one that comes too late.
    let late = |id, attempt| Message::Built(id, Attempt(attempt), Arc::default());
    send(&mut test.viewer, late(DocumentId(9), 1));
    send(&mut test.viewer, late(ID, 1));
    let Indexed::Ready(kept) = &test.viewer.tab().index else {
        panic!("it was there");
    };
    assert_eq!(*kept, index);
}

/// A copy of a fixture in a folder of its own, with a database.
struct Real {
    test: Test,
    folder: PathBuf,
    saved: Receiver<Saved>,
    _alone: std::sync::MutexGuard<'static, ()>,
}

impl Real {
    fn new(name: &str, fixture: &str) -> Self {
        let alone = one_at_a_time();
        let folder = format!("frakreader-index-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let paper = folder.join("paper.pdf");
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
        fs::copy(format!("{fixtures}{fixture}"), &paper).unwrap();
        let mut test = Test::new(Pdfium::load, &paper);
        let (send, saved) = mpsc::channel();
        let answer = move |saved| drop(send.send(saved));
        test.viewer.saver = Some(Saver::start(folder.join("data"), answer).unwrap());
        assert!(matches!(saved.recv_timeout(WAIT), Ok(Saved::State(..))));
        Self {
            test,
            folder,
            saved,
            _alone: alone,
        }
    }

    /// Asks the database, as when a paper is opened.
    fn identify(&mut self) {
        let path = self.test.viewer.tab().path.clone().unwrap();
        self.test.viewer.saver.as_ref().unwrap().identify(ID, path);
        for _ in 0..2 {
            let saved = self.saved.recv_timeout(WAIT).unwrap();
            send(&mut self.test.viewer, Message::Saved(saved));
        }
    }

    /// The links of the first page, as the render thread reads them.
    fn read_links(&mut self) {
        let (done, content) = mpsc::channel();
        let reply = Box::new(move |content| drop(done.send(content)));
        let thread = self.test.viewer.thread.as_ref().unwrap();
        thread.reader().read(ID, 0, true, reply);
        let content = content.recv_timeout(WAIT).unwrap();
        self.test.viewer.tab_mut().set_links(0, content.links);
    }

    /// The page and the height to which each link of the first page leads.
    fn targets(&self) -> Vec<(usize, i32)> {
        let links = self.test.viewer.tab().links_of(0, NONE);
        links.map(|(_, link)| height(link)).collect()
    }
}

impl Drop for Real {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn height(link: &Link) -> (usize, i32) {
    let Target::Page(target) = &link.target else {
        panic!("all links of this paper lead to a page");
    };
    (target.page + 1, target.point.unwrap().y.round() as i32)
}

/// As in the file: `[9]`, Theorem 2.2, (2), Lemma 2.1, and one without a number.
const AS_IN_THE_FILE: [(usize, i32); 5] = [(3, 30), (2, 74), (2, 137), (2, 0), (2, 0)];
const RIGHT: [(usize, i32); 5] = [(3, 232), (2, 276), (2, 351), (2, 188), (2, 0)];

#[test]
fn links_that_lead_too_high_lead_to_the_right_place_once_the_index_is_there() {
    let mut real = Real::new("high", "high-links.pdf");
    real.identify();
    real.read_links();
    assert_eq!(real.targets(), AS_IN_THE_FILE);
    real.test.is_idle();
    let index = real.test.finish();
    assert!(index.high_links);
    assert_eq!(real.targets(), RIGHT);
    let stops = &real.test.viewer.tab().stops;
    let stops: Vec<i32> = stops[&2].iter().map(|stop| stop.y.round() as i32).collect();
    assert_eq!(stops, [232], "no preview ends at a wrong one");
    // The next time it is there from the beginning, and nothing is built.
    real.test.open(None);
    real.identify();
    assert!(matches!(real.test.viewer.tab().index, Indexed::Ready(_)));
    real.read_links();
    assert_eq!(real.targets(), RIGHT);
}

/// Six entries, of which the links lead onto the last line of the one before, and a theorem. The links
/// are not 200 points too high, so each is judged on its own.
#[test]
fn links_one_line_too_high_lead_to_what_they_name() {
    let mut real = Real::new("line", "line-high.pdf");
    real.identify();
    real.read_links();
    let as_in_the_file = real.targets();
    real.test.is_idle();
    assert!(!real.test.finish().high_links);
    let now = real.targets();
    // The first entry and the first one of the next page have nothing above them.
    let same = as_in_the_file.iter().zip(&now).map(|(a, b)| a == b);
    let expected = [true, false, false, false, true, false, false, false];
    assert_eq!(same.collect::<Vec<_>>(), expected);
    let right = [
        (2, 58),
        (2, 116),
        (2, 148),
        (2, 168),
        (3, 36),
        (3, 70),
        (3, 102),
        (1, 152),
    ];
    assert_eq!(now, right);
    let tab = real.test.viewer.tab();
    // Nothing is a guess: the document names the page and the number.
    let ids = tab.links_of(0, NONE).map(|(id, _)| id);
    let links = ids.map(|id| tab.whole_link(id).unwrap());
    assert!(
        links
            .into_iter()
            .all(|link| tab.about(&link).inferred.is_none())
    );
    let stops = tab.stops.values().flatten().count();
    assert_eq!(stops, 8, "no preview ends at a wrong one");
}

#[test]
fn links_that_are_right_stay_as_they_are() {
    let mut real = Real::new("right", "references-linked.pdf");
    real.identify();
    real.read_links();
    let before = real.targets();
    real.test.is_idle();
    assert!(!real.test.finish().high_links);
    assert_eq!(real.targets(), before);
}

#[test]
fn nothing_is_saved_of_a_paper_with_a_password() {
    let mut real = Real::new("password", "references-linked.pdf");
    real.identify();
    // The same paper with and without one: only the tab knows.
    real.test.viewer.tab_mut().password = Some(Password::new("walk".into()));
    real.test.is_idle();
    assert!(!real.test.finish().mentions.is_empty());
    real.test.viewer.tab_mut().index = Indexed::Unknown;
    real.identify();
    assert!(matches!(real.test.viewer.tab().index, Indexed::Missing));
}

/// What is open when the index arrives stays, and what is opened next is right.
#[test]
fn nothing_on_the_screen_moves_when_the_index_arrives() {
    let mut viewer = viewer(0, None);
    open(&mut viewer, 1);
    let area = Rect {
        left: 100.0,
        top: 100.0,
        right: 140.0,
        bottom: 110.0,
    };
    let link = Link {
        bounds: area,
        target: Target::Page(Destination {
            page: 20,
            point: Some(Point { x: 0.0, y: 90.0 }),
            zoom: None,
        }),
    };
    let index = Arc::new(super::super::previews::tests::index_with(&area, 20, 300.0));
    let id = LinkId {
        document: ID,
        origin: crate::page::Origin::Document,
        page: 0,
        index: 0,
    };
    let heard = Message::Saved(Saved::Index(ID, Some(Arc::clone(&index))));
    let leads = |viewer: &Viewer| viewer.tab().whole_link(id).unwrap().target.point.unwrap().y;

    // The box is open.
    viewer.tab_mut().set_links(0, vec![link.clone()]);
    send(&mut viewer, Message::OpenBox(id));
    let before = viewer.tab().popup.as_ref().unwrap().link;
    send(&mut viewer, heard.clone());
    assert_eq!(leads(&viewer), 298.0);
    let popup = viewer.tab().popup.as_ref().unwrap();
    assert_eq!(popup.link, before);
    // The same link closes it, as ever, and opens it at the right place.
    send(&mut viewer, Message::OpenBox(id));
    assert!(viewer.tab().popup.is_none());
    send(&mut viewer, Message::OpenBox(id));
    let point = viewer.tab().popup.as_ref().unwrap().link.target.point;
    assert_eq!(point.unwrap().y, 298.0);
    send(&mut viewer, Message::OpenBox(id));

    // The cursor rests on the link, and nothing is shown yet: it will be the right place.
    viewer.tab_mut().index = Indexed::Unknown;
    viewer.tab_mut().set_links(0, vec![link.clone()]);
    send(&mut viewer, Message::Hover(Some(id)));
    send(&mut viewer, heard.clone());
    let shown = |viewer: &Viewer| viewer.pane.hover.link().unwrap().target.point.unwrap().y;
    assert_eq!(shown(&viewer), 298.0);
    send(&mut viewer, Message::Hover(None));

    // It is shown already, and stays while the cursor is there.
    viewer.tab_mut().index = Indexed::Unknown;
    viewer.tab_mut().set_links(0, vec![link]);
    send(&mut viewer, Message::Hover(Some(id)));
    let end = Instant::now() + WAIT;
    while !viewer.pane.hover.is_open() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(20));
        send(&mut viewer, Message::PreviewDue);
    }
    send(&mut viewer, heard);
    send(&mut viewer, Message::Hover(Some(id)));
    assert!(viewer.pane.hover.is_open());
    assert_eq!(shown(&viewer), 90.0);
    send(&mut viewer, Message::Hover(None));
    send(&mut viewer, Message::Hover(Some(id)));
    assert_eq!(shown(&viewer), 298.0);
}

/// The memory of this program, in MB.
fn memory() -> usize {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|line| line.starts_with("VmRSS:"));
    let kilobytes = line.and_then(|line| line.split_whitespace().nth(1));
    kilobytes.unwrap().parse::<usize>().unwrap() / 1024
}

/// Opens a paper, builds its index and closes it, again and again. `FRAKREADER_PAPER` names another
/// one, and `FRAKREADER_TIMES` says how often.
#[test]
fn indexes_leave_nothing_behind() {
    let mut real = Real::new("again", "references-linked.pdf");
    if let Some(paper) = std::env::var_os("FRAKREADER_PAPER") {
        real.test.viewer.tab_mut().path = Some(paper.into());
    }
    let times = std::env::var("FRAKREADER_TIMES").map_or(40, |times| times.parse().unwrap());
    let mut before = 0;
    for time in 1..=times {
        real.test.open(None);
        real.test.viewer.tab_mut().index = Indexed::Missing;
        real.test.is_idle();
        real.test.finish();
        real.test.viewer.thread.as_ref().unwrap().close(ID);
        if time % 10 == 0 {
            println!("after {time}: {} MB", memory());
        }
        if time == times / 2 {
            before = memory();
        }
    }
    let after = memory();
    // Other tests run in the same program.
    assert!(after < before + 40, "from {before} MB to {after} MB");
}

impl Real {
    /// What the sidebar asks for when it is shown.
    fn read_outline(&mut self) {
        let document =
            Pdfium::load().and_then(|pdf| pdf.open(&self.folder.join("paper.pdf"), None));
        let document = document.unwrap();
        let outline = loop {
            if let Some(outline) = document.outline().unwrap() {
                break outline;
            }
        };
        self.test.viewer.heard_of_outline(ID, &outline);
    }

    fn titles(&self) -> Vec<String> {
        let outline = self.test.viewer.tab().outline.as_ref().unwrap();
        let items = outline.rows().iter().map(|row| outline.item(*row).unwrap());
        items.map(|item| item.title.clone()).collect()
    }

    fn is_inferred(&self) -> bool {
        let outline = self.test.viewer.tab().outline.as_ref();
        outline.is_some_and(|outline| outline.is_inferred())
    }
}

/// Until the index is there nobody says that there is no outline. Then it is there, and stays as the
/// reader has folded it. The next time it comes from the database.
#[test]
fn a_paper_without_an_outline_gets_one_from_the_index() {
    let mut real = Real::new("inferred", "outline-article-plain.pdf");
    real.identify();
    real.read_outline();
    assert_eq!(real.titles(), Vec::<String>::new());
    assert!(real.test.viewer.outline_note().contains("still being read"));
    real.test.is_idle();
    let index = real.test.finish();
    assert!(real.is_inferred());
    let titles = real.titles();
    assert_eq!(
        (titles.len(), titles[1].as_str()),
        (12, "1.1 What is known")
    );

    // A click puts the heading near the top.
    send(&mut real.test.viewer, Message::GoToSection(6));
    let viewer = &real.test.viewer;
    let spot = viewer.tab().view.as_ref().unwrap().spot();
    assert_eq!(spot.page, 2, "3 Proof of Theorem 2.1");
    assert_eq!(viewer.tab().current_row(viewer.space_above()), Some(6));

    // Nothing that comes later changes what is folded.
    send(&mut real.test.viewer, Message::Fold(0));
    real.test.viewer.use_index(ID, &index);
    assert_eq!(real.titles().len(), 10);

    real.test.open(None);
    real.identify();
    real.read_outline();
    assert!(real.is_inferred());
    assert_eq!(real.titles(), titles);
}

/// The outline of the document is shown as it is, whether the index comes before it or after it.
#[test]
fn an_outline_of_the_document_is_never_replaced() {
    let mut real = Real::new("own", "outline-article-linked.pdf");
    real.identify();
    real.read_outline();
    let titles = real.titles();
    assert!(!real.is_inferred() && titles.len() == 10, "{titles:?}");
    real.test.is_idle();
    let index = real.test.finish();
    assert_eq!(index.outline.len(), 12);
    assert_eq!(real.titles(), titles);
    real.read_outline();
    assert!(!real.is_inferred());
    assert_eq!(real.titles(), titles);
}

#[test]
fn a_scan_says_why_it_has_no_outline() {
    let mut test = Test::new(|| Ok(Papers), Path::new("/scan.pdf"));
    test.viewer.heard_of_outline(ID, &[]);
    test.is_idle();
    test.finish();
    assert!(test.viewer.outline_note().contains("no text"));
    let mut test = Test::new(|| Ok(Papers), Path::new("/a.pdf"));
    test.is_idle();
    test.finish();
    test.viewer.heard_of_outline(ID, &[]);
    let note = test.viewer.outline_note();
    assert!(note.contains("could not be told"), "{note}");
}

/// It is shown, and nothing of it is written down.
#[test]
fn a_paper_with_a_password_gets_an_outline_that_is_not_kept() {
    let mut real = Real::new("secret", "outline-article-plain.pdf");
    real.identify();
    real.test.viewer.tab_mut().password = Some(Password::new("walk".into()));
    real.read_outline();
    real.test.is_idle();
    real.test.finish();
    assert_eq!(real.titles().len(), 12);
    real.test.open(None);
    real.identify();
    assert!(matches!(real.test.viewer.tab().index, Indexed::Missing));
}
