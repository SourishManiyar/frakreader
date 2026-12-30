//! Whether a PDF that was written has everything the old one had. Both are opened, and
//! compared page by page as the app sees them.

use std::fs::File;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;

use frakreader_model::{Area, Highlight, OutlineItem, Password, PixelSize, Target};

use crate::append::{Entry, To};
use crate::pdfium::{Pdfium, PdfiumDocument};
use crate::raw::RawDocument;
use crate::{Changes, Document, Error, Result, Saving};

/// PDFium keeps something of every page it has opened, so both are closed now and then.
const PAGES_AT_ONCE: usize = 8;
/// How wide pages are drawn to compare them, in pixels: all pages, and those that were
/// changed. The latter in parts of this height.
const WIDTH: f32 = 240.0;
const WIDTH_OF_CHANGED: f32 = 900.0;
const PART: u32 = 224;

struct Pair {
    old: PdfiumDocument,
    new: PdfiumDocument,
    /// Only for the annotations.
    old_raw: RawDocument,
    new_raw: RawDocument,
}

enum Next {
    Write,
    /// Where the entry with this number leads.
    Place(usize),
    WriteOutline,
    Bytes,
    Outline,
    Page(usize),
    /// The part of a changed page that begins at this height.
    Part(usize, u32),
    Done,
}

/// Writes a document and then compares it with the old one.
pub struct WriteAndCheck {
    pub pdfium: Pdfium,
    pub from: PathBuf,
    pub to: PathBuf,
    pub password: Option<Password>,
    pub changes: Changes,
    /// Where the entries of the new outline lead in the coordinates of the file.
    entries: Vec<Entry>,
    out: Option<File>,
    open: Option<Pair>,
    next: Next,
}

/// Says what is wrong.
fn differs(what: &str) -> Error {
    Error::Document(format!("{what} would not be the same"))
}

fn whole(size: frakreader_model::Size, width: f32) -> PixelSize {
    let scale = width / size.width.max(1.0);
    let side = |length: f32| (length * scale).clamp(1.0, 8.0 * width) as u32;
    PixelSize {
        width: side(size.width),
        height: side(size.height),
    }
}

/// In any order, because a changed one goes to the end.
fn same_highlights(mut a: Vec<Highlight>, b: &[Highlight]) -> bool {
    a.len() == b.len()
        && b.iter().all(|b| {
            let same = a.iter().position(|a| a.is_same(b));
            same.map(|same| a.swap_remove(same)).is_some()
        })
}

/// Whether an outline was read as it was to be written. Numbers in a file have some digits only.
fn is_outline(found: &[OutlineItem], wanted: &[OutlineItem], entries: &[Entry]) -> bool {
    let is_near = |a: f32, b: f32| (a - b).abs() <= 0.5;
    let same = |((found, wanted), entry): ((&OutlineItem, &OutlineItem), &Entry)| {
        let to = match (&found.target, &wanted.target) {
            (Some(Target::Page(found)), Some(Target::Page(wanted))) => {
                // A page that cannot be opened has no places.
                let wanted_point = wanted
                    .point
                    .filter(|_| matches!(entry.to, To::Page(_, Some(_))));
                let point = match (found.point, wanted_point) {
                    (Some(a), Some(b)) => is_near(a.x, b.x) && is_near(a.y, b.y),
                    (None, None) => true,
                    _ => false,
                };
                let zoom = match (found.zoom, wanted.zoom.filter(|_| wanted_point.is_some())) {
                    (Some(a), Some(b)) => (a - b).abs() < 0.001,
                    (None, None) => true,
                    _ => false,
                };
                found.page == wanted.page && point && zoom
            }
            (found, wanted) => found == wanted,
        };
        to && found.level == wanted.level && found.title == wanted.title
    };
    let mut all = found.iter().zip(wanted).zip(entries);
    found.len() == wanted.len() && entries.len() == wanted.len() && all.all(same)
}

/// Asks again until it is finished.
fn finished<T>(mut ask: impl FnMut() -> Result<Option<T>>) -> Result<T> {
    loop {
        if let Some(answer) = ask()? {
            return Ok(answer);
        }
    }
}

impl WriteAndCheck {
    pub fn new(
        pdfium: Pdfium,
        from: PathBuf,
        password: Option<Password>,
        changes: Changes,
        to: PathBuf,
        out: File,
    ) -> Self {
        Self {
            pdfium,
            from,
            to,
            password,
            changes,
            entries: Vec::new(),
            out: Some(out),
            open: None,
            next: Next::Write,
        }
    }

    fn password(&self) -> Option<&str> {
        self.password.as_ref().map(Password::reveal)
    }

    fn pair(&mut self) -> Result<&Pair> {
        if self.open.is_none() {
            let raw = |path| {
                let file = File::open(path).map_err(Error::Write)?;
                self.pdfium.open_raw(file, self.password())
            };
            self.open = Some(Pair {
                old: self.pdfium.open_document(&self.from, self.password())?,
                new: self.pdfium.open_document(&self.to, self.password())?,
                old_raw: raw(&self.from)?,
                new_raw: raw(&self.to)?,
            });
        }
        Ok(self.open.as_ref().expect("it was opened above"))
    }

    /// Finds out where the entries of the outline lead, from this one on, as far as it gets in a few
    /// milliseconds.
    fn place(&mut self, first: usize) -> Result<Next> {
        let Some(outline) = self.changes.outline.take() else {
            return Ok(Next::Bytes);
        };
        let mut found = Vec::new();
        // The new file is only a copy up to now.
        let old = &self.pair()?.old;
        let budget = old.budget();
        for item in &outline.items[first..] {
            let to = match &item.target {
                None => To::Nowhere,
                Some(Target::Web(_)) => To::Web,
                Some(Target::Page(to)) => {
                    let Ok(transform) = old.transform(to.page, &budget) else {
                        break;
                    };
                    let place = to.point.zip(transform);
                    let place = place.and_then(|(at, transform)| transform.back((at.x, at.y)));
                    To::Page(to.page, place.map(|place| (place, to.zoom)))
                }
            };
            found.push(Entry {
                level: item.level,
                is_folded: false,
                to,
            });
        }
        self.entries.extend(found);
        let (known, all) = (self.entries.len(), outline.items.len());
        self.changes.outline = Some(outline);
        Ok(if known == all {
            Next::WriteOutline
        } else {
            Next::Place(known)
        })
    }

    fn write_outline(&mut self) -> Result<()> {
        let Some(outline) = &self.changes.outline else {
            return Ok(());
        };
        for item in &outline.folded {
            if let Some(entry) = self.entries.get_mut(*item) {
                entry.is_folded = true;
            }
        }
        let pages = self.pair()?.old.page_count();
        // It was opened before it is written on.
        self.open = None;
        let written = File::open(&self.to).map_err(Error::Write)?;
        let outline = self.changes.outline.as_ref();
        let items = outline.map_or(&[][..], |outline| &outline.items);
        let password = self.password.as_ref().map(Password::reveal);
        let added = self
            .pdfium
            .outline_for(written, password, items, &self.entries, pages)?;
        let mut out = self.out.take().ok_or_else(|| differs("the file"))?;
        out.write_all(&added).map_err(Error::Write)
    }

    /// The new file starts with the old one, byte for byte.
    fn compare_bytes(&self) -> Result<()> {
        let open = |path| File::open(path).map_err(Error::Write);
        let mut old = BufReader::new(open(&self.from)?);
        let mut new = BufReader::new(open(&self.to)?);
        let (mut a, mut b) = (vec![0; 1 << 16], vec![0; 1 << 16]);
        loop {
            let count = old.read(&mut a).map_err(Error::Write)?;
            if count == 0 {
                return Ok(());
            }
            match new.read_exact(&mut b[..count]) {
                Ok(()) if a[..count] == b[..count] => {}
                Err(error) if error.kind() != io::ErrorKind::UnexpectedEof => {
                    return Err(Error::Write(error));
                }
                _ => return Err(differs("the old content")),
            }
        }
    }

    fn compare_page(&mut self, page: usize) -> Result<()> {
        let wanted = self
            .changes
            .pages
            .iter()
            .find(|changed| changed.page == page);
        let wanted = wanted.map(|changed| changed.highlights.clone());
        let Pair {
            old,
            new,
            old_raw,
            new_raw,
        } = self.pair()?;
        // One that cannot be read is none of our business, as long as that stays so.
        let (size, now) = match (old.page_size(page), new.page_size(page)) {
            (Ok(size), Ok(now)) => (size, now),
            (Err(_), Err(_)) => return Ok(()),
            _ => return Err(differs("a page")),
        };
        if size != now {
            return Err(differs("the size of a page"));
        }
        if finished(|| old.links(page))? != finished(|| new.links(page))? {
            return Err(differs("the links"));
        }
        if old_raw.other_annotations(page)? != new_raw.other_annotations(page)? {
            return Err(differs("the notes and drawings of other programs"));
        }
        let wanted = match wanted {
            Some(wanted) => wanted,
            None => old.highlights(page)?,
        };
        if !same_highlights(new.highlights(page)?, &wanted) {
            return Err(differs("the highlights"));
        }
        let full = whole(size, WIDTH);
        if old.render(page, full, full.all())? != new.render(page, full, full.all())? {
            return Err(differs("the look of a page"));
        }
        Ok(())
    }

    /// Returns where the next part of the page begins, if there is one.
    fn compare_part(&mut self, page: usize, top: u32) -> Result<Option<u32>> {
        let Pair { old, new, .. } = self.pair()?;
        let Ok(size) = old.page_size(page) else {
            return Ok(None);
        };
        let full = whole(size, WIDTH_OF_CHANGED);
        let area = Area {
            top,
            height: PART.min(full.height - top),
            ..full.all()
        };
        if old.render(page, full, area)? != new.render(page, full, area)? {
            return Err(differs("the look of a page"));
        }
        let end = top + area.height;
        Ok((end < full.height).then_some(end))
    }
}

impl Saving for WriteAndCheck {
    fn go_on(&mut self) -> Result<bool> {
        self.next = match self.next {
            Next::Write => {
                let from = File::open(&self.from).map_err(Error::Write)?;
                let mut out = self.out.take().ok_or_else(|| differs("the file"))?;
                self.pdfium
                    .write(from, self.password(), &self.changes.pages, &mut out)?;
                self.out = Some(out);
                match self.changes.outline {
                    Some(_) => Next::Place(0),
                    None => Next::Bytes,
                }
            }
            Next::Place(item) => self.place(item)?,
            Next::WriteOutline => {
                self.write_outline()?;
                Next::Bytes
            }
            Next::Bytes => {
                self.compare_bytes()?;
                Next::Outline
            }
            Next::Outline => {
                self.pair()?;
                let Some(Pair { old, new, .. }) = &self.open else {
                    return Err(differs("the file"));
                };
                if old.page_count() != new.page_count() {
                    return Err(differs("the number of pages"));
                }
                let now = finished(|| new.outline())?;
                let is_same = match &self.changes.outline {
                    None => finished(|| old.outline())? == now,
                    Some(wanted) => is_outline(&now, &wanted.items, &self.entries),
                };
                if !is_same {
                    return Err(differs("the outline"));
                }
                Next::Page(0)
            }
            Next::Page(page) => {
                if page.is_multiple_of(PAGES_AT_ONCE) {
                    self.open = None;
                }
                if page >= self.pair()?.old.page_count() {
                    self.open = None;
                    Next::Done
                } else {
                    self.compare_page(page)?;
                    let changed = self
                        .changes
                        .pages
                        .iter()
                        .any(|changed| changed.page == page);
                    if changed {
                        Next::Part(page, 0)
                    } else {
                        Next::Page(page + 1)
                    }
                }
            }
            Next::Part(page, top) => match self.compare_part(page, top)? {
                Some(top) => Next::Part(page, top),
                None => Next::Page(page + 1),
            },
            Next::Done => Next::Done,
        };
        Ok(matches!(self.next, Next::Done))
    }
}
