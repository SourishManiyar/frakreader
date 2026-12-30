//! Saves the highlights and the outline into the PDF, or into a copy of it, when the user asks. How a file is
//! replaced without risk is in `replace.rs`, and how a PDF is written and checked in
//! `frakreader-pdf`. All of that happens on other threads.
//!
//! In the end the paper in the window is the new file. It looks the same, so nothing that is
//! on the screen has to be done again.

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use frakreader_model::{FileStamp, Password};
use frakreader_pdf::{Changes, NewOutline, Writable};
use frakreader_render::{SaveJob, Writer};
use frakreader_store::{Copy, FileHash, SaveTarget, hash_file};
use iced::futures::channel::oneshot;
use iced::widget::{button, center, column, container, opaque, row, space};
use iced::{Center, Element, Fill, Task, window};

use super::{DocumentId, Load, Message, Viewer};
use crate::desktop;
use crate::highlights::Book;
use crate::outline::Outline;
use crate::replace::{Problem, Unfinished, real_path, replace};
use crate::saver::{Succession, Successions};
use crate::style::{Icon, Style};
use crate::tab::Tab;

/// Why the paper itself cannot be written, if it cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnlyCopy {
    Signed,
    ReadOnly,
    Changed,
}

impl OnlyCopy {
    fn reason(self) -> &'static str {
        match self {
            Self::Signed => {
                "This paper is signed. If it were changed, other programs would warn that it is \
                 no longer what was signed. What you have added can go into a copy. It holds the \
                 signed paper unchanged, with the additions after it."
            }
            Self::ReadOnly => {
                "This file is read-only, or belongs to somebody else. What you have added can go \
                 into a copy."
            }
            Self::Changed => {
                "Another program has changed this file since it was opened, so it is not \
                 overwritten. The paper as you see it can be saved as a copy with what you have \
                 added."
            }
        }
    }
}

/// What is going on.
#[derive(Debug)]
pub enum Saving {
    /// The user is asked where to.
    Asking(DocumentId, Option<OnlyCopy>),
    /// The desktop asks for a name.
    Naming(DocumentId),
    Running(DocumentId),
}

/// A step of it.
#[derive(Clone, Debug)]
pub enum InSaving {
    /// Asks again where to, also if that is known.
    Ask,
    IntoFile,
    IntoCopy,
    Cancel,
    /// Whether the outline goes along with the highlights.
    WithOutline(bool),
    /// Nothing if no dialog could be shown, and nothing in it if the user cancelled.
    Named(Option<Option<PathBuf>>),
    Done(DocumentId, Result<Finished, (Problem, bool)>),
    Reopened(Result<(), String>),
}

/// What was written.
#[derive(Clone, Debug)]
pub struct Finished {
    changes: Changes,
    fingerprint: u64,
    path: PathBuf,
    stamp: FileStamp,
    /// Nothing for a copy.
    hash: Option<FileHash>,
}

/// Everything the other thread needs.
struct Work {
    /// The paper as it was opened, also if there is another file at its path now.
    source: File,
    source_stamp: FileStamp,
    path: PathBuf,
    /// Nothing until the file has been read. Then it cannot be told what belongs to it.
    hash: Option<FileHash>,
    password: Option<Password>,
    changes: Changes,
    fingerprint: u64,
    /// Nothing for the paper itself. The stamp is that of a copy that was saved before.
    copy: Option<(PathBuf, Option<FileStamp>)>,
    writer: Writer,
    successions: Option<Successions>,
    highlights: frakreader_store::Highlights,
}

impl Work {
    fn write(&self, from: &Path, to: &Path, out: File) -> Result<(), Problem> {
        let (done, answer) = mpsc::channel();
        let job = SaveJob {
            from: from.to_owned(),
            password: self.password.clone(),
            changes: self.changes.clone(),
            to: to.to_owned(),
            out,
        };
        let reply = move |result: Result<(), frakreader_pdf::Error>| {
            let _ = done.send(result.map_err(|error| match error {
                frakreader_pdf::Error::Write(error) => error.into(),
                other => Problem::Other(other.to_string()),
            }));
        };
        self.writer.save(job, Box::new(reply));
        let stopped = || Err(Problem::Other("the render thread stopped".into()));
        answer.recv().unwrap_or_else(|_| stopped())
    }

    /// Copies the paper as it was opened, if it is still there, for writing from it.
    fn old_content(&self, copy: &Path) -> Result<Unfinished, Problem> {
        let old = Unfinished::new(&real_path(copy)?, "source")?;
        let mut source = &self.source;
        source.rewind()?;
        let mut file = old.file()?;
        io::copy(&mut source.take(self.source_stamp.bytes), &mut file)?;
        file.flush()?;
        let is_same = match self.hash {
            Some(hash) => hash_file(&old.path, || true)?.is_some_and(|(now, _)| now == hash),
            None => false,
        };
        is_same.then_some(old).ok_or_else(|| {
            Problem::Other(
                "another program has changed it, and what it was like before is gone. Open it \
                 again to see the new version: the highlights are kept, and are looked for in \
                 it"
                .into(),
            )
        })
    }

    fn run(&self) -> Result<Finished, Problem> {
        let is_old = FileStamp::of(&self.path) == Some(self.source_stamp);
        let (path, stamp, hash) = match &self.copy {
            None => {
                let expected = Some(self.source_stamp);
                let write = |to: &Path, out: File| self.write(&self.path, to, out);
                let finish = |to: &Path, stamp| self.succeed(to, stamp);
                replace(&self.path, expected, &self.path, write, finish)?
            }
            Some((copy, expected)) => {
                let write = |to: &Path, out: File| {
                    if is_old {
                        return self.write(&self.path, to, out);
                    }
                    let old = self.old_content(copy)?;
                    self.write(&old.path, to, out)
                };
                replace(copy, *expected, &self.path, write, |_, _| Ok(None))?
            }
        };
        Ok(Finished {
            changes: self.changes.clone(),
            fingerprint: self.fingerprint,
            path,
            stamp,
            hash,
        })
    }

    /// The new file has another hash. What belongs to the paper is there under that one
    /// before the file is: then nothing is lost, wherever this is interrupted.
    fn succeed(&self, new: &Path, stamp: FileStamp) -> Result<Option<FileHash>, Problem> {
        let known = hash_file(new, || true)?;
        let (hash, _) = known.ok_or_else(|| Problem::Other("it changes all the time".into()))?;
        if let (Some(old), Some(successions)) = (self.hash, &self.successions) {
            let succession = Succession {
                old,
                new: hash,
                path: self.path.clone(),
                stamp,
                highlights: self.highlights.clone(),
                has_outline: self.changes.outline.is_some(),
            };
            successions.announce(succession).map_err(Problem::Other)?;
        }
        Ok(Some(hash))
    }
}

impl Viewer {
    /// Saves to where it was saved before. The first time the user is asked.
    pub(super) fn start_saving(&mut self) -> Task<Message> {
        self.overlay = super::Overlay::None;
        // Whoever saves wants what is seen to be saved.
        let applied = self.apply_draft();
        Task::batch([applied, self.save_where_before()])
    }

    fn save_where_before(&mut self) -> Task<Message> {
        let is_unsaved = self.book(self.tab()).is_some_and(|book| book.is_unsaved());
        if !is_unsaved || !self.may_save() {
            return Task::none();
        }
        let book = self.book(self.tab());
        let target = book.and_then(|book| book.target.clone());
        // Where the highlights go is known, but not yet that the outline is to go there as well.
        let is_new = |book: &Book| book.outline().is_some() && book.outline_goes.is_none();
        if book.is_some_and(is_new) {
            self.ask_where();
            return Task::none();
        }
        match target {
            Some(SaveTarget::Copy(copy)) => {
                self.run_saving(Some((copy.path.clone(), Some(copy.stamp))))
            }
            Some(SaveTarget::File) if self.only_copy().is_none() => self.run_saving(None),
            _ => {
                self.ask_where();
                Task::none()
            }
        }
    }

    /// Whether anything can be saved into the active paper at all, now.
    fn may_save(&mut self) -> bool {
        let tab = self.tab();
        let idle = !matches!(self.saving, Some(Saving::Running(_) | Saving::Naming(_)));
        if !idle || tab.load != Load::Open || tab.path.is_none() {
            return false;
        }
        let writable = self.book(tab).map(|book| book.writable);
        if writable == Some(Writable::Forbidden) {
            self.notice = Some(
                "The author of this paper does not allow changes, so nothing is saved into it or \
                 into a copy. frakreader keeps what you have added."
                    .into(),
            );
            return false;
        }
        true
    }

    /// Why the paper itself cannot be written.
    fn only_copy(&self) -> Option<OnlyCopy> {
        let tab = self.tab();
        let path = tab.path.as_ref()?;
        if FileStamp::of(path) != tab.file {
            return Some(OnlyCopy::Changed);
        }
        if self.book(tab)?.writable == Writable::Signed {
            return Some(OnlyCopy::Signed);
        }
        let can_write = File::options().write(true).open(path).is_ok();
        (!can_write).then_some(OnlyCopy::ReadOnly)
    }

    fn ask_where(&mut self) {
        // As the user has answered before, if so.
        let goes = self.book(self.tab()).and_then(|book| book.outline_goes);
        self.editing.goes = goes.unwrap_or(true);
        self.saving = Some(Saving::Asking(self.tab().id, self.only_copy()));
    }

    /// The user has said where to, and with it whether the outline goes along.
    fn take_answer(&mut self) {
        let goes = self.editing.goes;
        let book = self.active_book();
        if book.outline().is_some() {
            // Without highlights there is nothing else to save.
            book.outline_goes = Some(goes || !book.has_marks_to_write());
        }
    }

    /// Esc was pressed. Returns whether the user was being asked.
    pub(super) fn stop_asking(&mut self) -> bool {
        let asking = |saving: &mut Saving| matches!(saving, Saving::Asking(..));
        self.saving.take_if(asking).is_some()
    }

    /// Collects what the other thread needs. Nothing if the paper is not open.
    fn prepare_saving(&self, copy: Option<(PathBuf, Option<FileStamp>)>) -> Option<Work> {
        let tab = self.tab();
        let book = self.book(tab)?;
        let outline = book.outline_to_write().map(|items| NewOutline {
            items: items.to_vec(),
            folded: tab.outline.as_ref().map_or_else(Vec::new, Outline::folded),
        });
        let changes = Changes {
            pages: book.to_write(),
            outline,
        };
        Some(Work {
            source: tab.source.as_ref()?.try_clone().ok()?,
            source_stamp: tab.file?,
            path: tab.path.clone()?,
            hash: tab.hash,
            password: tab.password.clone(),
            changes,
            fingerprint: book.fingerprint(),
            copy,
            writer: self.thread.as_ref()?.writer(),
            successions: self.saver.as_ref().map(|saver| saver.successions()),
            highlights: book.as_saved(tab.password.is_some()),
        })
    }

    fn run_saving(&mut self, copy: Option<(PathBuf, Option<FileStamp>)>) -> Task<Message> {
        let id = self.tab().id;
        let Some(work) = self.prepare_saving(copy) else {
            return Task::none();
        };
        let (done, answer) = oneshot::channel();
        let was_copy = work.copy.as_ref().is_some_and(|(_, known)| known.is_some());
        let run = move || {
            let _ = done.send(work.run().map_err(|problem| (problem, was_copy)));
        };
        if let Err(error) = std::thread::Builder::new().name("save".into()).spawn(run) {
            self.notice = Some(format!("The PDF could not be saved: {error}."));
            return Task::none();
        }
        self.saving = Some(Saving::Running(id));
        Task::perform(answer, move |result| {
            let stopped = || Err((Problem::Other("it ended unexpectedly".into()), false));
            Message::InSaving(InSaving::Done(id, result.unwrap_or_else(|_| stopped())))
        })
    }

    fn ask_for_name(&mut self) -> Task<Message> {
        let Some(path) = self.tab().path.clone() else {
            return Task::none();
        };
        self.saving = Some(Saving::Naming(self.tab().id));
        let named = |name| Message::InSaving(InSaving::Named(name));
        Task::perform(desktop::name_copy(path), named)
    }

    pub(super) fn go_on_saving(&mut self, step: InSaving) -> Task<Message> {
        match step {
            InSaving::Ask => {
                self.overlay = super::Overlay::None;
                let applied = self.apply_draft();
                if self.may_save() {
                    self.ask_where();
                }
                return applied;
            }
            InSaving::Cancel => drop(self.stop_asking()),
            InSaving::WithOutline(goes) => self.editing.goes = goes,
            InSaving::IntoFile if self.stop_asking() => {
                self.take_answer();
                return self.run_saving(None);
            }
            InSaving::IntoCopy if self.stop_asking() => {
                self.take_answer();
                return self.ask_for_name();
            }
            InSaving::IntoFile | InSaving::IntoCopy => {}
            InSaving::Named(name) => {
                let Some(Saving::Naming(id)) = self.saving.take() else {
                    return Task::none();
                };
                let Some(name) = name else {
                    self.notice = Some(
                        "No file dialog could be shown. It needs xdg-desktop-portal or zenity."
                            .into(),
                    );
                    return Task::none();
                };
                // Another tab may have been selected meanwhile.
                let (Some(name), true) = (name, self.tab().id == id) else {
                    // Nothing was decided after all.
                    if let Some(book) = self.books.get_mut(&id) {
                        book.outline_goes = None;
                    }
                    return Task::none();
                };
                let own = self
                    .tab()
                    .path
                    .as_ref()
                    .and_then(|path| real_path(path).ok());
                if real_path(&name).ok() == own {
                    // The name of the paper itself is no copy.
                    if self.only_copy().is_some() {
                        self.ask_where();
                        return Task::none();
                    }
                    return self.run_saving(None);
                }
                return self.run_saving(Some((name, None)));
            }
            InSaving::Done(id, result) => return self.saved_highlights(id, result),
            InSaving::Reopened(Ok(())) => {}
            InSaving::Reopened(Err(why)) => {
                self.notice = Some(format!("The saved paper could not be opened again: {why}"));
            }
        }
        Task::none()
    }

    fn saved_highlights(
        &mut self,
        id: DocumentId,
        result: Result<Finished, (Problem, bool)>,
    ) -> Task<Message> {
        self.saving = None;
        let mut task = Task::none();
        match result {
            Ok(finished) if finished.hash.is_some() => task = self.renew(id, finished),
            Ok(finished) => {
                if let Some(book) = self.books.get_mut(&id) {
                    book.set_target(SaveTarget::Copy(Copy {
                        path: finished.path,
                        stamp: finished.stamp,
                        saved: finished.fingerprint,
                    }));
                }
            }
            // The copy is not what was written there. It gets a new name, or the user says
            // that it may be replaced.
            Err((Problem::Changed, true)) => {
                self.notice = Some(
                    "The copy was changed or removed since something was last saved into it, so it \
                     was left alone. Choose where to save now."
                        .into(),
                );
                if self.tab().id == id {
                    self.ask_where();
                }
            }
            Err((Problem::Changed | Problem::ReadOnly | Problem::Owner, false))
                if self.tab().id == id && self.only_copy().is_some() =>
            {
                self.ask_where();
            }
            Err((problem, _)) => {
                self.notice = Some(format!(
                    "Nothing could be saved into the PDF: {problem}. The file is as it was, and \
                     frakreader keeps what you have added."
                ));
            }
        }
        if self.closing {
            return Task::batch([task, self.with_window(window::close)]);
        }
        task
    }

    /// The paper in the window is the new file from now on.
    fn renew(&mut self, id: DocumentId, finished: Finished) -> Task<Message> {
        let source = File::open(&finished.path).ok().map(std::sync::Arc::new);
        let mut open = None;
        let Changes { pages, outline } = finished.changes;
        let outline = outline.map(|outline| outline.items);
        let shown = self.of(id).find_map(|tab| tab.outline.as_ref());
        let own = shown.map(|outline| outline.own().to_vec());
        for tab in self.of(id) {
            tab.hash = finished.hash;
            tab.file = Some(finished.stamp);
            tab.source.clone_from(&source);
            if tab.load == Load::Open {
                open = Some((finished.path.clone(), tab.password.clone()));
            }
            if let (Some(shown), Some(written)) = (&mut tab.outline, &outline) {
                shown.written(written.clone());
            }
        }
        if let Some(book) = self.books.get_mut(&id) {
            if let Some(written) = outline {
                let own = own.unwrap_or_else(|| written.clone());
                book.outline_written(&own, written);
            }
            book.written(pages);
        }
        // What is on the screen stays: the render thread only changes files.
        let (Some((path, password)), Some(thread)) = (open, &self.thread) else {
            return Task::none();
        };
        super::ask(
            |reply| thread.open(id, path, password, reply),
            |opened| Message::InSaving(InSaving::Reopened(opened.map(drop))),
        )
    }

    /// The window is to be closed. What is being saved is finished first.
    pub(super) fn close_window(&mut self) -> Task<Message> {
        // What was typed is not lost. Nothing is scrolled any more.
        drop(self.take_typed());
        if let Some(tab) = (0..self.tabs.len()).find(|tab| self.keeps_draft(*tab)) {
            return self.select(tab);
        }
        if self.is_saving() {
            self.closing = true;
            return Task::none();
        }
        self.with_window(window::close)
    }

    // What is shown.

    /// Whether a tab has highlights or an outline that are not in a PDF.
    pub(crate) fn is_unsaved(&self, tab: &Tab) -> bool {
        self.book(tab).is_some_and(|book| book.is_unsaved())
    }

    /// Whether there is anything that the paper itself does not hold.
    pub(crate) fn has_something_to_save(&self) -> bool {
        let book = self.book(self.tab());
        book.is_some_and(|book| book.has_marks_to_write() || book.outline().is_some())
    }

    /// Says quietly under the list whether the highlights are in the PDF.
    pub(super) fn unsaved_note<'a>(&self, style: &Style) -> Option<Element<'a, Message>> {
        let tab = self.tab();
        let book = self.book(tab)?;
        let line = |content: Element<'a, Message>| {
            let line = container(content)
                .padding([0, 14])
                .center_y(style.height(38.0));
            Some(line.width(Fill).into())
        };
        if matches!(self.saving, Some(Saving::Running(id)) if id == tab.id) {
            return line(style.note("Saving…").into());
        }
        if !book.is_unsaved() {
            let Some(SaveTarget::Copy(copy)) = &book.target else {
                return None;
            };
            let name = copy.path.file_name().unwrap_or_default();
            let name = format!("Saved in {}", name.to_string_lossy());
            return line(
                style
                    .note(name)
                    .wrapping(iced::widget::text::Wrapping::None)
                    .into(),
            );
        }
        let save = row![style.icon(Icon::Save, 16.0), style.note("Save (Ctrl+S)")];
        let save = button(save.spacing(6).align_y(Center))
            .on_press(Message::Save)
            .padding(style.around_word(13.0, 8.0))
            .style(style.plain(false));
        let save = style.reached(save, true);
        let note = style.note("Not in the PDF yet").width(Fill);
        line(row![note, save].align_y(Center).into())
    }

    /// Asks where to save, over everything else.
    pub(super) fn is_saving(&self) -> bool {
        matches!(self.saving, Some(Saving::Running(_)))
    }

    /// Writes into the file without asking, but only into one that cannot be a user's paper.
    pub(super) fn save_for_bench(&mut self) -> Task<Message> {
        let path = self.tab().path.as_ref();
        let path = path.and_then(|path| real_path(path).ok());
        if path.is_some_and(|path| path.starts_with(std::env::temp_dir())) {
            return self.run_saving(None);
        }
        println!("not saved: the file is not in the folder for temporary files");
        Task::none()
    }

    pub(crate) fn saving_card<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let Some(Saving::Asking(id, only)) = &self.saving else {
            return space().into();
        };
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == *id) else {
            return space().into();
        };
        let step = |step: InSaving| Message::InSaving(step);
        let choice = |title: &'a str, note: String, message: Message| {
            let text = column![style.strong(title), style.note(note)].spacing(3);
            let colours = style.colours;
            let plain = style.plain(false);
            let choice = button(text)
                .on_press(message)
                .padding([11, 14])
                .width(Fill)
                .style(move |theme, status| button::Style {
                    border: iced::border::rounded(crate::style::CORNER)
                        .width(1)
                        .color(colours.edge),
                    ..plain(theme, status)
                });
            style.reached(choice, true)
        };
        let book = self.book(tab);
        let has_outline = book.is_some_and(|book| book.outline().is_some());
        let has_marks = book.is_some_and(Book::has_marks_to_write);
        let title = match (has_marks, has_outline) {
            (false, true) => "Save the outline into the PDF",
            (_, false) => "Save the highlights into the PDF",
            (true, true) => "Save the highlights and the outline into the PDF",
        };
        let intro = match only {
            Some(only) => only.reason().to_owned(),
            None if has_outline && !has_marks => format!(
                "Other PDF readers will show it instead of the one that is there now, if there is \
                 one. Nothing else in “{}” is changed.",
                tab.name()
            ),
            None => format!(
                "Other PDF readers will show them, and can change and remove them. Nothing else \
                 in “{}” is changed.",
                tab.name()
            ),
        };
        let with_outline = (has_outline && has_marks).then(|| {
            style.check("The outline as well", self.editing.goes, |goes| {
                Message::InSaving(InSaving::WithOutline(goes))
            })
        });
        let into_file = only.is_none().then(|| {
            let note = "It is replaced only after the new one has been checked.";
            choice("Into this file", note.into(), step(InSaving::IntoFile))
        });
        let copy = "This paper stays as it is. You are asked for a name.";
        let cancel = button(style.text("Cancel"))
            .on_press(step(InSaving::Cancel))
            .padding([8, 14])
            .style(style.plain(false));
        let cancel = style.reached(cancel, true);
        let card = column![style.strong(title), style.note(intro)]
            .push(with_outline)
            .push(into_file)
            .push(choice(
                "Into a copy…",
                copy.into(),
                step(InSaving::IntoCopy),
            ))
            .push(style.note("This is remembered for this paper. The menu can ask again."))
            .push(container(cancel).align_right(Fill));
        let card = container(card.spacing(12)).padding(20).max_width(470);
        let veil = style.fade(iced::Color::from_rgba(0.06, 0.07, 0.1, 0.35));
        let card = center(opaque(card.style(style.large_card()))).padding(16);
        opaque(card.style(style.filled(veil)))
    }
}

#[cfg(test)]
pub(super) mod tests;
