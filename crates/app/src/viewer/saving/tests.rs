//! Saving, without a window but with real papers, PDFium and a database. Every test works on
//! copies in a folder of its own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use frakreader_model::{Highlight, Rect, Rgb};
use frakreader_pdf::Pdfium;
use frakreader_render::{Done, RenderThread, Want};

use super::super::tests::{send, viewer};
use super::*;
use crate::draft::Field;
use crate::menu::{Act, InMenu};
use crate::saver::{Saved, Saver};
use crate::style::INKS;
use crate::viewer::InOutline;

const YELLOW: Rgb = INKS[0].on_white;
const WAIT: Duration = Duration::from_secs(30);

/// PDFium may be used by one thread at a time only.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    static PDFIUM: Mutex<()> = Mutex::new(());
    PDFIUM.lock().unwrap_or_else(PoisonError::into_inner)
}

fn highlight(top: f32) -> Highlight {
    let area = Rect {
        left: 150.0,
        top,
        right: 260.0,
        bottom: top + 10.0,
    };
    Highlight {
        areas: vec![area],
        colour: YELLOW,
        note: String::new(),
    }
}

/// The app with a copy of a paper open, as far as saving has to do with it.
struct Test {
    viewer: Viewer,
    folder: PathBuf,
    paper: PathBuf,
    saved: Receiver<Saved>,
    /// Dropped last.
    _alone: MutexGuard<'static, ()>,
}

impl Test {
    fn new(name: &str, fixture: &str) -> Self {
        let alone = one_at_a_time();
        let folder =
            std::env::temp_dir().join(format!("frakreader-save-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let folder = fs::canonicalize(folder).unwrap();
        let paper = folder.join("paper.pdf");
        let fixtures = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/");
        fs::copy(format!("{fixtures}{fixture}"), &paper).unwrap();
        let mut viewer = viewer(0, None);
        // The real thing instead of one that answers with errors.
        viewer.thread = Some(RenderThread::start(Pdfium::load, || ()).unwrap());
        let (send, saved) = mpsc::channel();
        let answer = move |saved| {
            let _ = send.send(saved);
        };
        let saver = Saver::start(folder.join("data"), answer).unwrap();
        viewer.saver = Some(saver);
        let mut test = Self {
            viewer,
            folder,
            paper,
            saved,
            _alone: alone,
        };
        assert!(matches!(test.hear(), Saved::State(..)));
        test.open(None);
        test
    }

    /// The next answer, but for those about the index.
    fn hear(&self) -> Saved {
        loop {
            match self.saved.recv_timeout(WAIT).expect("the saver answers") {
                Saved::Index(..) => {}
                saved => return saved,
            }
        }
    }

    /// Opens the paper as if the app had been started again.
    fn open(&mut self, password: Option<&str>) {
        let id = DocumentId(1);
        let password = password.map(|password| Password::new(password.into()));
        let (done, opened) = mpsc::channel();
        let thread = self.viewer.thread.as_ref().unwrap();
        let reply = Box::new(move |result| done.send(result).unwrap());
        thread.open(id, self.paper.clone(), password.clone(), reply);
        let Ok(opened) = opened.recv_timeout(WAIT).unwrap() else {
            return;
        };
        let tab = self.viewer.tab_mut();
        (tab.path, tab.password) = (Some(self.paper.clone()), password);
        tab.load = Load::Opening;
        tab.hash = None;
        self.viewer.books.clear();
        send(&mut self.viewer, Message::Opened(id, Ok(opened)));
        let saver = self.viewer.saver.as_ref().unwrap();
        saver.identify(id, self.paper.clone());
        let known = self.hear();
        assert!(matches!(known, Saved::Place(..)), "{known:?}");
        send(&mut self.viewer, Message::Saved(known));
        self.read();
    }

    /// Reads what the PDF has on its first page.
    fn read(&mut self) {
        let end = Instant::now() + WAIT;
        let id = self.viewer.tab().id;
        let thread = self.viewer.thread.as_ref().unwrap();
        thread.want(vec![(id, Want::Highlights(0))]);
        loop {
            for (_, done) in thread.take_finished() {
                if let Done::Highlights(0, found) = done {
                    let book = self.viewer.books.entry(id).or_default();
                    book.read(0, found.unwrap());
                    return;
                }
            }
            assert!(Instant::now() < end, "it never ends");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn mark(&mut self, tops: &[f32]) {
        let marks = tops.iter().map(|top| highlight(*top).into()).collect();
        self.viewer.change_pages(vec![(0, marks)]);
        self.viewer.save_highlights();
    }

    fn marks(&self) -> usize {
        let book = self.viewer.book(self.viewer.tab()).unwrap();
        book.on_page(0).len()
    }

    fn is_unsaved(&self) -> bool {
        self.viewer.is_unsaved(self.viewer.tab())
    }

    fn files(&self) -> Vec<String> {
        let files = fs::read_dir(&self.folder).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.filter(|name| name != "data").collect();
        names.sort();
        names
    }

    /// Runs what the app does on a thread of its own.
    fn save(&mut self, copy: Option<&str>) -> Result<(), (Problem, bool)> {
        let known = self.viewer.book(self.viewer.tab()).unwrap().target.clone();
        let copy = copy.map(|name| {
            let known = match &known {
                Some(SaveTarget::Copy(copy)) => Some(copy.stamp),
                _ => None,
            };
            (self.folder.join(name), known)
        });
        let was_copy = copy.as_ref().is_some_and(|(_, known)| known.is_some());
        let work = self
            .viewer
            .prepare_saving(copy)
            .expect("everything is there");
        let result = work.run().map_err(|problem| (problem, was_copy));
        let id = self.viewer.tab().id;
        let answer = result.as_ref().map(|_| ()).map_err(Clone::clone);
        self.viewer.saving = Some(Saving::Running(id));
        send(
            &mut self.viewer,
            Message::InSaving(InSaving::Done(id, result)),
        );
        answer
    }

    /// The highlights that a file holds itself.
    fn held_by(&self, name: &str, password: Option<&str>) -> usize {
        let (done, found) = mpsc::channel();
        let thread = self.viewer.thread.as_ref().unwrap();
        let id = DocumentId(99);
        let password = password.map(|password| Password::new(password.into()));
        thread.open(id, self.folder.join(name), password, Box::new(|_| ()));
        thread.highlights(id, 0, Box::new(move |marks| done.send(marks).unwrap()));
        let found = found.recv_timeout(WAIT).unwrap().unwrap();
        thread.close(id);
        found.len()
    }
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn a_paper_is_not_touched_until_it_is_saved_and_then_holds_them_once() {
    let mut test = Test::new("once", "links-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    test.mark(&[100.0, 200.0]);
    test.mark(&[200.0]);
    test.mark(&[200.0, 300.0, 400.0]);
    let _ = test.viewer.undo(false);
    let _ = test.viewer.undo(true);
    assert_eq!(fs::read(&test.paper).unwrap(), before);
    assert!(test.is_unsaved());
    // They are there again after a restart, with the file as it was.
    test.open(None);
    assert_eq!((test.marks(), test.is_unsaved()), (3, true));
    let place = test.viewer.tab().spot();
    let old_hash = test.viewer.tab().hash;

    test.save(None).unwrap();
    assert_eq!((test.marks(), test.is_unsaved()), (3, false));
    assert_ne!(test.viewer.tab().hash, old_hash);
    assert_eq!(test.viewer.tab().spot(), place, "the reader stays there");
    assert_eq!(test.viewer.tab().load, Load::Open);
    assert_eq!(test.held_by("paper.pdf", None), 3);
    let after = fs::read(&test.paper).unwrap();
    assert!(after.starts_with(&before));
    assert_eq!(test.files(), ["paper.pdf"]);
    // Again: nothing to do, and nothing is done.
    let _ = test.viewer.start_saving();
    assert!(test.viewer.saving.is_none());
    test.open(None);
    assert_eq!((test.marks(), test.is_unsaved()), (3, false));
    let book = test.viewer.book(test.viewer.tab()).unwrap();
    assert!(
        book.lost().is_empty(),
        "it is no other version of the paper"
    );
    assert_eq!(book.target, Some(SaveTarget::File), "that is remembered");

    // One is removed, and saved again.
    test.mark(&[200.0, 300.0]);
    test.save(None).unwrap();
    assert_eq!(test.held_by("paper.pdf", None), 2);
    // Undo works over the saving, also of one that is in the PDF.
    let _ = test.viewer.undo(false);
    assert_eq!((test.marks(), test.is_unsaved()), (3, true));
    test.save(None).unwrap();
    assert_eq!(test.held_by("paper.pdf", None), 3);
}

#[test]
fn a_copy_is_remembered_and_written_again_but_not_over_something_else() {
    let mut test = Test::new("copy", "links-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    test.mark(&[100.0]);
    test.save(Some("copy.pdf")).unwrap();
    assert!(!test.is_unsaved());
    test.mark(&[100.0, 200.0]);
    assert!(test.is_unsaved());
    test.save(Some("copy.pdf")).unwrap();
    assert_eq!(test.held_by("copy.pdf", None), 2);
    assert_eq!(fs::read(&test.paper).unwrap(), before);
    test.viewer.save_highlights();
    test.open(None);
    assert_eq!((test.marks(), test.is_unsaved()), (2, false));
    // Somebody has worked on the copy.
    fs::write(test.folder.join("copy.pdf"), "something else").unwrap();
    test.mark(&[300.0]);
    assert_eq!(test.save(Some("copy.pdf")), Err((Problem::Changed, true)));
    assert!(matches!(test.viewer.saving, Some(Saving::Asking(_, None))));
    let copy = fs::read(test.folder.join("copy.pdf")).unwrap();
    assert_eq!(copy, b"something else");
    assert_eq!(test.files(), ["copy.pdf", "paper.pdf"]);
}

#[test]
fn a_paper_with_a_password_keeps_it_also_in_a_copy() {
    let mut test = Test::new("password", "password-aes.pdf");
    test.open(Some("Erdős 42"));
    test.mark(&[100.0]);
    test.save(Some("copy.pdf")).unwrap();
    test.save(None).unwrap();
    for name in ["copy.pdf", "paper.pdf"] {
        assert_eq!(test.held_by(name, Some("Erdős 42")), 1, "{name}");
        let (done, opened) = mpsc::channel();
        let thread = test.viewer.thread.as_ref().unwrap();
        let reply = Box::new(move |result: Result<_, _>| done.send(result.is_ok()).unwrap());
        thread.open(DocumentId(98), test.folder.join(name), None, reply);
        assert!(!opened.recv_timeout(WAIT).unwrap(), "{name} opens for all");
    }
}

#[test]
fn a_file_that_another_program_has_changed_is_left_alone() {
    let mut test = Test::new("changed", "links-linked.pdf");
    let other = fs::read(&test.paper).unwrap();
    test.mark(&[100.0]);
    // As LaTeX does it: into the same file.
    fs::write(&test.paper, "a new version").unwrap();
    assert_eq!(test.save(None), Err((Problem::Changed, false)));
    let asked = &test.viewer.saving;
    assert!(matches!(
        asked,
        Some(Saving::Asking(_, Some(OnlyCopy::Changed)))
    ));
    assert_eq!(fs::read(&test.paper).unwrap(), b"a new version");
    // What it was like is gone, so there is nothing to make a copy of.
    let error = test.save(Some("copy.pdf")).unwrap_err();
    assert!(error.0.to_string().contains("is gone"), "{error:?}");
    assert_eq!(test.files(), ["paper.pdf"]);

    // Other programs put a new file in its place. Then the old one can still be read.
    let mut test = {
        drop(test);
        Test::new("changed", "links-linked.pdf")
    };
    test.mark(&[100.0]);
    fs::write(test.folder.join("new"), "a new version").unwrap();
    fs::rename(test.folder.join("new"), &test.paper).unwrap();
    test.save(Some("copy.pdf")).unwrap();
    assert_eq!(test.held_by("copy.pdf", None), 1);
    let copy = fs::read(test.folder.join("copy.pdf")).unwrap();
    assert!(copy.starts_with(&other));
    assert_eq!(fs::read(&test.paper).unwrap(), b"a new version");
    assert_eq!(test.files(), ["copy.pdf", "paper.pdf"]);
}

#[test]
fn where_the_paper_must_not_be_written_only_a_copy_is_offered() {
    let mut test = Test::new("read-only", "links-linked.pdf");
    test.mark(&[100.0]);
    fs::set_permissions(&test.paper, fs::Permissions::from_mode(0o444)).unwrap();
    let _ = test.viewer.start_saving();
    let asked = &test.viewer.saving;
    assert!(matches!(
        asked,
        Some(Saving::Asking(_, Some(OnlyCopy::ReadOnly)))
    ));
    assert!(test.viewer.stop_asking());
    test.viewer.active_book().writable = Writable::Forbidden;
    let _ = test.viewer.start_saving();
    assert!(test.viewer.saving.is_none() && test.viewer.notice.is_some());
    fs::set_permissions(&test.paper, fs::Permissions::from_mode(0o644)).unwrap();
    test.viewer.active_book().writable = Writable::Signed;
    let _ = test.viewer.start_saving();
    let asked = &test.viewer.saving;
    assert!(matches!(
        asked,
        Some(Saving::Asking(_, Some(OnlyCopy::Signed)))
    ));
}

#[test]
fn the_window_waits_until_the_paper_is_saved() {
    let mut test = Test::new("closing", "links-linked.pdf");
    let id = test.viewer.tab().id;
    test.viewer.saving = Some(Saving::Running(id));
    send(&mut test.viewer, Message::CloseWindow);
    assert!(test.viewer.closing);
    // Nothing else is saved at the same time.
    test.mark(&[100.0]);
    let _ = test.viewer.start_saving();
    assert!(matches!(test.viewer.saving, Some(Saving::Running(_))));
}

/// Changes the outline of the paper in this one way, and applies that.
fn change(test: &mut Test, act: Act) {
    for act in [Act::EditOutline(None), act] {
        send(&mut test.viewer, Message::InMenu(InMenu::Choose(act)));
    }
    send(&mut test.viewer, Message::InOutline(InOutline::Apply));
}

/// The outline of the PDF, with one entry less.
fn edit_outline(test: &mut Test) -> Vec<String> {
    let id = test.viewer.tab().id;
    let thread = test.viewer.thread.as_ref().unwrap();
    thread.want(vec![(id, Want::Outline)]);
    let end = Instant::now() + WAIT;
    let items = loop {
        let mut done = thread.take_finished().into_iter();
        if let Some(items) = done.find_map(|(_, done)| match done {
            Done::Outline(items) => Some(items),
            _ => None,
        }) {
            break items.unwrap_or_default();
        }
        assert!(Instant::now() < end, "it never ends");
        std::thread::sleep(Duration::from_millis(2));
    };
    test.viewer.heard_of_outline(id, &items);
    let before = titles(test);
    change(test, Act::Delete(1));
    let after = titles(test);
    assert_eq!(after.len() + 1, before.len());
    after
}

fn titles(test: &Test) -> Vec<String> {
    let outline = test.viewer.tab().outline.as_ref().unwrap();
    let items = outline.items().iter();
    items.map(|item| item.title.clone()).collect()
}

#[test]
fn an_outline_that_was_changed_is_there_again_and_goes_along_with_the_paper() {
    let mut test = Test::new("outline", "outline-article-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    let mine = edit_outline(&mut test);
    let own = test.viewer.tab().outline.as_ref().unwrap().own().to_vec();
    test.viewer.save_highlights();
    assert_eq!(
        fs::read(&test.paper).unwrap(),
        before,
        "the paper is as it was"
    );
    test.open(None);
    let id = test.viewer.tab().id;
    test.viewer.heard_of_outline(id, &own);
    assert_eq!(titles(&test), mine);
    // The highlights are saved into the paper, which is another file then.
    test.mark(&[100.0]);
    test.save(None).unwrap();
    test.viewer.save_highlights();
    test.open(None);
    test.viewer.heard_of_outline(id, &own);
    assert_eq!(titles(&test), mine);
    change(&mut test, Act::BackToPdf);
    test.viewer.save_highlights();
    test.open(None);
    test.viewer.heard_of_outline(id, &own);
    assert_eq!(titles(&test).len(), mine.len() + 1);
}

/// Every file of the database is looked through for the words, not only what is read from it.
#[test]
fn of_a_paper_with_a_password_no_title_is_on_the_disk() {
    let mut on_disk = Vec::new();
    for password in [None, Some("walk")] {
        let mut test = Test::new("outline-secret", "outline-article-linked.pdf");
        test.viewer.tab_mut().password = password.map(|own| Password::new(own.into()));
        edit_outline(&mut test);
        let edit = InMenu::Choose(Act::EditOutline(Some(0)));
        send(&mut test.viewer, Message::InMenu(edit));
        for step in [
            InOutline::Type(0, Field::Title),
            InOutline::Typed("Verysecretwords".into()),
        ] {
            send(&mut test.viewer, Message::InOutline(step));
        }
        // Closing the window leaves nothing behind that was typed.
        test.viewer.notice = None;
        let _ = test.viewer.close_window();
        assert!(test.viewer.notice.is_some());
        send(&mut test.viewer, Message::InOutline(InOutline::Apply));
        assert_eq!(titles(&test)[0], "Verysecretwords");
        test.viewer.save_highlights();
        test.viewer.saver = None;
        let files = fs::read_dir(test.folder.join("data")).unwrap();
        let mut files = files.map(|file| fs::read(file.unwrap().path()).unwrap_or_default());
        on_disk.push(files.any(|bytes| bytes.windows(15).any(|own| own == b"Verysecretwords")));
    }
    assert_eq!(
        on_disk,
        [true, false],
        "without a password it would be seen"
    );
}

fn is_edited(test: &Test) -> bool {
    test.viewer.tab().outline.as_ref().unwrap().is_edited()
}

/// The outline that a file holds itself.
fn outline_of(test: &Test, name: &str) -> Vec<String> {
    let id = DocumentId(97);
    let thread = test.viewer.thread.as_ref().unwrap();
    thread.open(id, test.folder.join(name), None, Box::new(|_| ()));
    thread.want(vec![(id, Want::Outline)]);
    let end = Instant::now() + WAIT;
    loop {
        for (of, done) in thread.take_finished() {
            if let Done::Outline(items) = done
                && of == id
            {
                thread.close(id);
                let items = items.unwrap_or_default().into_iter();
                return items.map(|item| item.title).collect();
            }
        }
        assert!(Instant::now() < end, "it never ends");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_outline_goes_into_the_paper_on_request_and_is_its_own_then() {
    let mut test = Test::new("outline-file", "outline-article-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    let mine = edit_outline(&mut test);
    assert!(test.is_unsaved() && is_edited(&test));
    let _ = test.viewer.start_saving();
    assert!(matches!(test.viewer.saving, Some(Saving::Asking(_, None))));
    test.viewer.take_answer();
    test.viewer.saving = None;
    test.save(None).unwrap();
    assert!(!test.is_unsaved() && !is_edited(&test));
    assert_eq!(
        (titles(&test), outline_of(&test, "paper.pdf")),
        (mine.clone(), mine.clone())
    );
    let after = fs::read(&test.paper).unwrap();
    assert!(after.starts_with(&before) && after.len() < before.len() + 5000);
    // After a restart it is that of the PDF, with nothing beside.
    test.viewer.save_highlights();
    test.open(None);
    assert_eq!(test.viewer.books[&DocumentId(1)].outline(), None);

    // What was done before can still be undone, as a change of the new one.
    let mut test = {
        drop(test);
        Test::new("outline-file", "outline-article-linked.pdf")
    };
    let mine = edit_outline(&mut test);
    change(&mut test, Act::Delete(1));
    let last = titles(&test);
    test.viewer.editing.goes = true;
    test.viewer.take_answer();
    test.save(None).unwrap();
    assert!(!is_edited(&test));
    let _ = test.viewer.undo(false);
    assert_eq!((titles(&test), is_edited(&test)), (mine.clone(), true));
    assert!(test.is_unsaved());
    let _ = test.viewer.undo(false);
    assert_eq!(
        (titles(&test).len(), is_edited(&test)),
        (mine.len() + 1, true)
    );
    let _ = test.viewer.undo(true);
    let _ = test.viewer.undo(true);
    assert_eq!((titles(&test), is_edited(&test)), (last.clone(), false));
    // Back to that of the PDF is back to the new one.
    let _ = test.viewer.undo(false);
    change(&mut test, Act::BackToPdf);
    assert_eq!((titles(&test), is_edited(&test)), (last, false));
}

#[test]
fn highlights_and_the_outline_go_together_unless_the_user_keeps_it_out() {
    let mut test = Test::new("outline-both", "outline-article-linked.pdf");
    let brought = outline_of(&test, "paper.pdf");
    let mine = edit_outline(&mut test);
    test.mark(&[100.0]);
    let ask = |test: &mut Test, goes: bool| {
        let _ = test.viewer.go_on_saving(InSaving::Ask);
        assert!(matches!(test.viewer.saving, Some(Saving::Asking(..))));
        let _ = test.viewer.go_on_saving(InSaving::WithOutline(goes));
        test.viewer.take_answer();
        test.viewer.saving = None;
    };
    ask(&mut test, false);
    test.save(None).unwrap();
    assert_eq!(test.held_by("paper.pdf", None), 1);
    assert_eq!(outline_of(&test, "paper.pdf"), brought);
    // It is not forgotten, but the user does not want to be reminded.
    assert!(is_edited(&test) && !test.is_unsaved());
    test.viewer.save_highlights();
    // Where the highlights go is known now, and they go there without a question.
    test.mark(&[100.0, 200.0]);
    assert!(test.is_unsaved());
    ask(&mut test, true);
    test.save(None).unwrap();
    assert_eq!(test.held_by("paper.pdf", None), 2);
    assert_eq!(outline_of(&test, "paper.pdf"), mine);
    assert!(!is_edited(&test) && !test.is_unsaved());
}

#[test]
fn a_copy_gets_the_outline_and_the_paper_keeps_its_own() {
    let mut test = Test::new("outline-copy", "outline-article-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    let brought = outline_of(&test, "paper.pdf");
    let mine = edit_outline(&mut test);
    let _ = test.viewer.go_on_saving(InSaving::Ask);
    let _ = test.viewer.go_on_saving(InSaving::IntoCopy);
    // The user thinks again, and is asked again.
    let _ = test.viewer.go_on_saving(InSaving::Named(Some(None)));
    let _ = test.viewer.start_saving();
    assert!(matches!(test.viewer.saving, Some(Saving::Asking(..))));
    test.viewer.take_answer();
    test.viewer.saving = None;
    test.save(Some("copy.pdf")).unwrap();
    assert_eq!(fs::read(&test.paper).unwrap(), before);
    assert_eq!(outline_of(&test, "copy.pdf"), mine);
    assert_eq!(outline_of(&test, "paper.pdf"), brought);
    assert!(is_edited(&test) && !test.is_unsaved(), "it is in the copy");
    change(&mut test, Act::Delete(0));
    assert!(test.is_unsaved());
    test.save(Some("copy.pdf")).unwrap();
    assert_eq!(outline_of(&test, "copy.pdf"), titles(&test));
}

/// An inferred outline can go into the PDF as it is.
#[test]
fn an_inferred_outline_becomes_one_of_the_paper() {
    let mut test = Test::new("outline-inferred", "outline-article-plain.pdf");
    assert!(outline_of(&test, "paper.pdf").is_empty());
    let id = test.viewer.tab().id;
    test.viewer.heard_of_outline(id, &[]);
    let found = frakreader_model::OutlineItem {
        title: "1 Found".into(),
        level: 0,
        target: Some(frakreader_model::Target::Page(
            frakreader_model::Destination {
                page: 0,
                point: None,
                zoom: None,
            },
        )),
    };
    let outline = test.viewer.tab_mut().outline.as_mut().unwrap();
    outline.infer(&[found], 1);
    assert!(!test.is_unsaved(), "nobody has asked for it");
    for act in [Act::EditOutline(None), Act::SaveOutline] {
        send(&mut test.viewer, Message::InMenu(InMenu::Choose(act)));
    }
    assert!(matches!(test.viewer.saving, Some(Saving::Asking(_, None))));
    test.viewer.take_answer();
    test.viewer.saving = None;
    test.save(None).unwrap();
    assert_eq!(outline_of(&test, "paper.pdf"), ["1 Found"]);
    let shown = test.viewer.tab().outline.as_ref().unwrap();
    assert!(!shown.is_inferred() && !shown.is_edited());
}

/// Wherever saving is broken off, the paper is as it was, and what the user has made is kept.
#[test]
fn a_failure_leaves_the_paper_and_the_outline_as_they_were() {
    let mut test = Test::new("outline-fails", "outline-article-linked.pdf");
    let before = fs::read(&test.paper).unwrap();
    let mine = edit_outline(&mut test);
    test.viewer.editing.goes = true;
    test.viewer.take_answer();
    // Nothing can be made in the folder of the paper.
    fs::set_permissions(&test.folder, fs::Permissions::from_mode(0o555)).unwrap();
    let failed = test.save(None);
    fs::set_permissions(&test.folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(failed.is_err());
    assert!(is_edited(&test) && test.is_unsaved());
    assert_eq!(
        (fs::read(&test.paper).unwrap(), titles(&test)),
        (before.clone(), mine.clone())
    );
    assert_eq!(test.files(), ["paper.pdf"]);
    test.viewer.notice = None;
    test.viewer.saving = None;
    test.save(None).unwrap();
    assert!(fs::read(&test.paper).unwrap().starts_with(&before));
}
