//! Highlights in a PDF, read and written with PDFium's own functions, and the names of the
//! places that its links lead to.
//!
//! `pdfium-render` can neither tell the colour of a highlight that has an appearance, nor
//! add changes to the end of a file. But it hands out PDFium's functions, so nothing else is
//! needed. **This is the only unsafe code of the project.** It works on documents of its own,
//! never on those that are shown, and only on the thread that uses PDFium.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_long, c_uchar, c_uint, c_ulong, c_void};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use frakreader_model::{Highlight, OutlineItem, Rect, Rgb, Target};
use pdfium_render::prelude as p;

use crate::append::{ENTRY, MULTIPLY, Section};
use crate::pdfium::PageTransform;
use crate::{Error, PageHighlights, Result};

// From `fpdf_annot.h` and `fpdf_save.h`.
const LINK: c_int = 2;
const HIGHLIGHT: c_int = 9;
const POPUP: c_int = 16;
const COLOUR_OF_ANNOTATION: c_uint = 0;
const APPEARANCE_NORMAL: c_int = 0;
const FLAG_HIDDEN: c_int = 1 << 1;
const FLAG_PRINT: c_int = 1 << 2;
const FLAG_NO_VIEW: c_int = 1 << 5;
const INCREMENTAL: c_ulong = 1;
/// What a highlight that takes the place of another one keeps of it: what is written there,
/// by whom, when, and its name.
const KEPT: [&str; 6] = ["Contents", "T", "Subj", "CreationDate", "M", "NM"];

type Handle = *mut c_void;

/// `FS_QUADPOINTSF`: upper left, upper right, lower left and lower right, as the text runs.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Quad([[f32; 2]; 4]);

/// `FS_RECTF`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Bounds {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

/// `FPDF_FILEACCESS`.
#[repr(C)]
struct FileAccess {
    length: c_ulong,
    read: unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_uchar, c_ulong) -> c_int,
    source: *mut c_void,
}

/// `FPDF_FILEWRITE`, and what this code needs behind it.
#[repr(C)]
struct FileWrite<'a> {
    version: c_int,
    write: unsafe extern "C" fn(*mut FileWrite<'_>, *const c_void, c_ulong) -> c_int,
    out: &'a mut Added,
}

unsafe extern "C" fn read_block(
    source: *mut c_void,
    position: c_ulong,
    to: *mut c_uchar,
    size: c_ulong,
) -> c_int {
    // SAFETY: `RawDocument` keeps the file until after the document is closed, and PDFium
    // gives a buffer of this size.
    let (mut file, to) = unsafe {
        let file = &*source.cast::<File>().cast_const();
        (file, std::slice::from_raw_parts_mut(to, size as usize))
    };
    #[allow(clippy::unnecessary_cast)] // not everywhere is it an `u64`
    let found = file.seek(SeekFrom::Start(position as u64));
    c_int::from(found.and_then(|_| file.read_exact(to)).is_ok())
}

unsafe extern "C" fn write_block(
    this: *mut FileWrite<'_>,
    from: *const c_void,
    size: c_ulong,
) -> c_int {
    // SAFETY: PDFium passes back the pointer it was given, during `RawDocument::changes`
    // only, and a buffer of this size.
    let (this, from) = unsafe {
        let from = std::slice::from_raw_parts(from.cast::<u8>(), size as usize);
        (&mut *this, from)
    };
    this.out.take(from);
    1
}

/// A document that is opened only to read or write highlights.
pub struct RawDocument {
    pdfium: &'static dyn p::PdfiumLibraryBindings,
    handle: Handle,
    /// PDFium reads from it as needed. It must not move while the document is open.
    source: *mut File,
}

impl Drop for RawDocument {
    fn drop(&mut self) {
        // SAFETY: Both are valid until here and are not used again. The document goes first.
        unsafe {
            self.pdfium.FPDF_CloseDocument(self.handle.cast());
            drop(Box::from_raw(self.source));
        }
    }
}

/// An open page. It cannot outlive its document.
struct RawPage<'d> {
    document: &'d RawDocument,
    handle: Handle,
    to_top_left: PageTransform,
}

impl Drop for RawPage<'_> {
    fn drop(&mut self) {
        // SAFETY: It is open, and not used again.
        unsafe { self.document.pdfium.FPDF_ClosePage(self.handle.cast()) }
    }
}

/// An annotation. It cannot outlive its page.
struct Annotation<'p> {
    pdfium: &'static dyn p::PdfiumLibraryBindings,
    handle: Handle,
    _page: &'p RawPage<'p>,
}

impl Drop for Annotation<'_> {
    fn drop(&mut self) {
        // SAFETY: It is open, and not used again.
        unsafe { self.pdfium.FPDFPage_CloseAnnot(self.handle.cast()) }
    }
}

fn refused(what: &str) -> Error {
    Error::Document(format!("PDFium could not {what}"))
}

impl RawDocument {
    pub fn open(library: &'static p::Pdfium, file: File, password: Option<&str>) -> Result<Self> {
        use p::PdfiumLibraryBindingsAccessor;

        let pdfium = library.bindings();
        let length = file
            .metadata()
            .map_err(|e| Error::Document(e.to_string()))?;
        let source = Box::into_raw(Box::new(file));
        let mut access = FileAccess {
            length: length.len() as c_ulong,
            read: read_block,
            source: source.cast(),
        };
        // SAFETY: The structure is laid out as PDFium wants it and has to live only during
        // the call. The file lives as long as the document.
        let handle = unsafe { pdfium.FPDF_LoadCustomDocument((&raw mut access).cast(), password) };
        if handle.is_null() {
            // SAFETY: Nothing uses it.
            drop(unsafe { Box::from_raw(source) });
            return Err(refused("open the document"));
        }
        Ok(Self {
            pdfium,
            handle: handle.cast(),
            source,
        })
    }

    /// Whether the author lets everybody add notes. Whoever knows the password of the owner
    /// may do anything.
    pub fn allows_notes(&self) -> bool {
        const NOTES: c_ulong = 1 << 5;
        // SAFETY: The document is open.
        let allowed = unsafe { self.pdfium.FPDF_GetDocPermissions(self.handle.cast()) };
        allowed & NOTES != 0
    }

    fn page(&self, number: usize) -> Result<RawPage<'_>> {
        const SCALE: f32 = PageTransform::SCALE;
        let index = c_int::try_from(number).map_err(|_| Error::NoSuchPage(number))?;
        // SAFETY: The document is open.
        let handle: Handle = unsafe { self.pdfium.FPDF_LoadPage(self.handle.cast(), index) }.cast();
        if handle.is_null() {
            return Err(Error::NoSuchPage(number));
        }
        // SAFETY: The page is open.
        let (width, height) = unsafe {
            (
                self.pdfium.FPDF_GetPageWidthF(handle.cast()),
                self.pdfium.FPDF_GetPageHeightF(handle.cast()),
            )
        };
        let (wide, high) = ((width * SCALE) as c_int, (height * SCALE) as c_int);
        let to_top_left = PageTransform::from_map(|x, y| {
            let (mut across, mut down) = (0, 0);
            // SAFETY: The page is open, and both numbers live during the call.
            let done = unsafe {
                self.pdfium.FPDF_PageToDevice(
                    handle.cast(),
                    0,
                    0,
                    wide,
                    high,
                    0,
                    x.into(),
                    y.into(),
                    &raw mut across,
                    &raw mut down,
                )
            };
            if done == 0 {
                return Err(refused("measure the page"));
            }
            Ok((across as f32 / SCALE, down as f32 / SCALE))
        });
        match to_top_left {
            Ok(to_top_left) => Ok(RawPage {
                document: self,
                handle,
                to_top_left,
            }),
            Err(error) => {
                // SAFETY: It is open, and not used again.
                unsafe { self.pdfium.FPDF_ClosePage(handle.cast()) };
                Err(error)
            }
        }
    }

    /// The highlights of a page, each with its place in the list of annotations. **What was
    /// read is spoilt by this,** so a document that has been read must not be saved.
    pub fn highlights(&self, page: usize) -> Result<Vec<(usize, Highlight)>> {
        let page = self.page(page)?;
        let found = (0..page.count()).filter_map(|index| {
            let annotation = page.annotation(index)?;
            Some((index, annotation.highlight(&page.to_top_left)?))
        });
        Ok(found.collect())
    }

    /// What else was added to a page: the kind and the place of each. Windows with notes are
    /// left out, as those of highlights go with them.
    pub fn other_annotations(&self, page: usize) -> Result<Vec<(c_int, [f32; 4])>> {
        let page = self.page(page)?;
        let found = (0..page.count()).filter_map(|index| {
            let annotation = page.annotation(index)?;
            let handle: Handle = annotation.handle;
            // SAFETY: The annotation is open.
            let kind = unsafe { self.pdfium.FPDFAnnot_GetSubtype(handle.cast()) };
            let Bounds {
                left,
                top,
                right,
                bottom,
            } = annotation.bounds().unwrap_or_default();
            (![HIGHLIGHT, POPUP].contains(&kind)).then_some((kind, [left, top, right, bottom]))
        });
        Ok(found.collect())
    }

    /// Makes these the highlights of their pages. `before` is what [`Self::highlights`] says
    /// about the page. Those that stay as they are are not touched.
    pub fn change(&self, now: &PageHighlights, before: &[(usize, Highlight)]) -> Result<()> {
        let page = self.page(now.page)?;
        let mut new: Vec<&Highlight> = now.highlights.iter().collect();
        let mut old: Vec<(usize, &Highlight)> = Vec::new();
        for (index, before) in before {
            match new.iter().position(|now| now.is_same(before)) {
                Some(same) => drop(new.remove(same)),
                None => old.push((*index, before)),
            }
        }
        let mut named: Vec<usize> = Vec::new();
        for now in new {
            // One that has only another colour, or lost a part, keeps what belongs to it. Of
            // several parts only one can keep its name.
            let origin = old.iter().find(|(_, old)| now.comes_from(old));
            let origin = origin.and_then(|(index, _)| {
                let is_first = !named.contains(index);
                named.push(*index);
                Some((page.annotation(*index)?, is_first))
            });
            page.add(now, origin.as_ref().map(|(origin, first)| (origin, *first)))?;
        }
        // From the last on, so that the numbers of the others stay right.
        old.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
        for (index, _) in old {
            page.remove(index)?;
        }
        Ok(())
    }

    /// Looks at every page, without opening it. What PDFium has looked at is written by
    /// [`Self::changes`], and there the numbers of the pages are found.
    pub fn look_at_pages(&self) {
        for index in 0..c_int::MAX {
            let mut size = [0.0f32; 2];
            // SAFETY: The document is open, and PDFium writes two numbers.
            let is_there = unsafe {
                let size = size.as_mut_ptr().cast();
                self.pdfium
                    .FPDF_GetPageSizeByIndexF(self.handle.cast(), index, size)
            };
            if is_there == 0 {
                break;
            }
        }
    }

    /// Makes an object for the outline and for each entry of it, in this order, as an annotation of
    /// the first page. `append.rs` turns them into what they are to be.
    pub fn make_entries(&self, items: &[OutlineItem]) -> Result<()> {
        let page = self.page(0)?;
        let make = |title: &str, address: Option<&str>| {
            // SAFETY: The page is open.
            let new = unsafe {
                self.pdfium
                    .FPDFPage_CreateAnnot(page.handle.cast(), LINK)
                    .cast()
            };
            let new = page.wrap(new).ok_or_else(|| refused("add an entry"))?;
            let text = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
            let mut done = new.set_string(ENTRY, &text("1"));
            done &= new.set_string("Title", &text(title));
            if let Some(address) = address {
                // SAFETY: The annotation is open.
                done &= unsafe { self.pdfium.FPDFAnnot_SetURI(new.handle.cast(), address) } != 0;
            }
            done.then_some(()).ok_or_else(|| refused("write an entry"))
        };
        make("-", None)?;
        for item in items {
            let address = match &item.target {
                Some(Target::Web(address)) => Some(address.as_str()),
                _ => None,
            };
            make(&item.title, address)?;
        }
        Ok(())
    }

    /// What has to be added to the end of the file, whose length is `start`, for all
    /// changes to be in it.
    pub fn changes(&self, start: u64) -> Result<Section> {
        let mut added = Added {
            skip: start,
            bytes: Vec::new(),
        };
        let mut writer = FileWrite {
            version: 1,
            write: write_block,
            out: &mut added,
        };
        // SAFETY: The structure starts as PDFium wants it, and lives during the call.
        let done = unsafe {
            let writer = (&raw mut writer).cast();
            self.pdfium
                .FPDF_SaveAsCopy(self.handle.cast(), writer, INCREMENTAL)
        };
        if done == 0 || added.skip > 0 {
            return Err(refused("write the document"));
        }
        Section::read(start, added.bytes).ok_or_else(|| refused("add to this document"))
    }

    /// The named places of the document: name, page, and the position on it in the
    /// coordinates of the file, as far as it is given.
    pub fn named_places(&self) -> Vec<(String, usize, Option<f32>, Option<f32>)> {
        let (pdfium, handle) = (self.pdfium, self.handle);
        // SAFETY: The document is open.
        let count = unsafe { pdfium.FPDF_CountNamedDests(handle.cast()) };
        let place = |index: c_int| {
            let mut name = vec![0u16; 512];
            let mut bytes = (name.len() * 2) as c_long;
            // SAFETY: The buffer has as many bytes as it says.
            let place: Handle = unsafe {
                let to = name.as_mut_ptr().cast();
                pdfium.FPDF_GetNamedDest(handle.cast(), index, to, &raw mut bytes)
            }
            .cast();
            if place.is_null() || bytes < 2 {
                return None;
            }
            name.truncate((bytes as usize / 2).saturating_sub(1));
            let (mut has_x, mut has_y, mut has_zoom) = (0, 0, 0);
            let (mut x, mut y, mut zoom) = (0.0, 0.0, 0.0);
            // SAFETY: The place belongs to the open document, and the numbers live during
            // the calls.
            let page = unsafe {
                pdfium.FPDFDest_GetLocationInPage(
                    place.cast(),
                    &raw mut has_x,
                    &raw mut has_y,
                    &raw mut has_zoom,
                    &raw mut x,
                    &raw mut y,
                    &raw mut zoom,
                );
                pdfium.FPDFDest_GetDestPageIndex(handle.cast(), place.cast())
            };
            let name = String::from_utf16_lossy(&name);
            let known = |has: c_int, value: f32| (has != 0).then_some(value);
            Some((
                name,
                usize::try_from(page).ok()?,
                known(has_x, x),
                known(has_y, y),
            ))
        };
        (0..c_int::try_from(count).unwrap_or(0))
            .filter_map(place)
            .collect()
    }

    /// Opens a page and closes it again.
    pub fn visit(&self, page: usize) -> Result<()> {
        self.page(page).map(drop)
    }
}

/// Takes what is added to a file and leaves out the file, which PDFium writes first.
struct Added {
    skip: u64,
    bytes: Vec<u8>,
}

impl Added {
    fn take(&mut self, bytes: &[u8]) {
        let skipped = bytes
            .len()
            .min(usize::try_from(self.skip).unwrap_or(usize::MAX));
        self.skip -= skipped as u64;
        self.bytes.extend_from_slice(&bytes[skipped..]);
    }
}

impl RawPage<'_> {
    fn count(&self) -> usize {
        // SAFETY: The page is open.
        let count = unsafe {
            let pdfium = self.document.pdfium;
            pdfium.FPDFPage_GetAnnotCount(self.handle.cast())
        };
        usize::try_from(count).unwrap_or(0)
    }

    fn wrap(&self, handle: Handle) -> Option<Annotation<'_>> {
        (!handle.is_null()).then_some(Annotation {
            pdfium: self.document.pdfium,
            handle,
            _page: self,
        })
    }

    fn annotation(&self, index: usize) -> Option<Annotation<'_>> {
        let index = c_int::try_from(index).ok()?;
        // SAFETY: The page is open. PDFium checks the number.
        self.wrap(unsafe {
            let pdfium = self.document.pdfium;
            pdfium.FPDFPage_GetAnnot(self.handle.cast(), index).cast()
        })
    }

    fn remove(&self, index: usize) -> Result<()> {
        let popup = self.annotation(index).and_then(|annotation| {
            // SAFETY: The annotation and its page are open.
            unsafe {
                let popup = annotation
                    .pdfium
                    .FPDFAnnot_GetLinkedAnnot(annotation.handle.cast(), "Popup");
                let popup = self.wrap(popup.cast())?;
                let index = annotation
                    .pdfium
                    .FPDFPage_GetAnnotIndex(self.handle.cast(), popup.handle.cast());
                Some(index)
            }
        });
        let index = c_int::try_from(index).unwrap_or(-1);
        // The window with its note goes as well, or it would be left behind alone.
        let mut gone = vec![index];
        gone.extend(popup.filter(|popup| *popup >= 0 && *popup != index));
        gone.sort_unstable_by_key(|index| std::cmp::Reverse(*index));
        for index in gone {
            // SAFETY: The page is open. PDFium checks the number.
            let done = unsafe {
                let pdfium = self.document.pdfium;
                pdfium.FPDFPage_RemoveAnnot(self.handle.cast(), index)
            };
            if done == 0 {
                return Err(refused("remove a highlight"));
            }
        }
        Ok(())
    }

    /// Adds a highlight, with what it keeps of the one it comes from, and whether that
    /// includes its name.
    fn add(&self, highlight: &Highlight, origin: Option<(&Annotation<'_>, bool)>) -> Result<()> {
        let quad = |area: &Rect| {
            let corner = |x, y| self.to_top_left.back((x, y)).map(|(x, y)| [x, y]);
            Some(Quad([
                corner(area.left, area.top)?,
                corner(area.right, area.top)?,
                corner(area.left, area.bottom)?,
                corner(area.right, area.bottom)?,
            ]))
        };
        let quads: Option<Vec<Quad>> = highlight.areas.iter().map(quad).collect();
        let quads = quads.filter(|quads| !quads.is_empty());
        let quads = quads.ok_or_else(|| refused("place a highlight"))?;
        let bounds = quads.iter().map(Quad::bounds).reduce(|a, b| Bounds {
            left: a.left.min(b.left),
            top: a.top.max(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.min(b.bottom),
        });
        let bounds = bounds.unwrap_or_default();
        let [red, green, blue] = highlight.colour.0;
        let pdfium = self.document.pdfium;
        // SAFETY: The page is open.
        let new = unsafe { pdfium.FPDFPage_CreateAnnot(self.handle.cast(), HIGHLIGHT) };
        let new = self.wrap(new.cast());
        let new = new.ok_or_else(|| refused("add a highlight"))?;
        let annotation = new.handle;
        let mut done = true;
        // SAFETY: The annotation is open. What the pointers lead to lives during the calls
        // and is laid out as PDFium wants it.
        unsafe {
            done &= pdfium.FPDFAnnot_SetColor(
                annotation.cast(),
                COLOUR_OF_ANNOTATION as _,
                red.into(),
                green.into(),
                blue.into(),
                255,
            ) != 0;
            for quad in &quads {
                let quad: *const Quad = quad;
                done &=
                    pdfium.FPDFAnnot_AppendAttachmentPoints(annotation.cast(), quad.cast()) != 0;
            }
            let bounds: *const Bounds = &raw const bounds;
            done &= pdfium.FPDFAnnot_SetRect(annotation.cast(), bounds.cast()) != 0;
            done &= pdfium.FPDFAnnot_SetFlags(annotation.cast(), FLAG_PRINT) != 0;
        }
        for key in KEPT {
            let origin = origin.filter(|(_, is_first)| *is_first || key != "NM");
            if let Some(value) = origin.and_then(|(origin, _)| origin.string(key)) {
                done &= new.set_string(key, &value);
            }
        }
        if origin.is_none() && !highlight.note.is_empty() {
            let note: Vec<u16> = highlight.note.encode_utf16().chain([0]).collect();
            done &= new.set_string("Contents", &note);
        }
        // SAFETY: The annotation is open.
        done &= unsafe {
            let drawing = appearance(highlight.colour, &quads);
            pdfium.FPDFAnnot_SetAP_str(annotation.cast(), APPEARANCE_NORMAL as _, &drawing) != 0
        };
        done.then_some(())
            .ok_or_else(|| refused("write a highlight"))
    }
}

/// How a highlight is drawn: all of its areas at once, so that none is darker where two
/// overlap. The name of how it is mixed with the page is explained in `append.rs`.
fn appearance(Rgb(colour): Rgb, quads: &[Quad]) -> String {
    use std::fmt::Write;

    let [red, green, blue] = colour.map(|part| f32::from(part) / 255.0);
    let mut drawing = format!("/{MULTIPLY} gs {red:.4} {green:.4} {blue:.4} rg\n");
    for quad in quads {
        let [a, b, c, d] = quad.0;
        for (corner, step) in [(a, "m"), (b, "l"), (d, "l"), (c, "l")] {
            let _ = write!(drawing, "{:.3} {:.3} {step} ", corner[0], corner[1]);
        }
        drawing.push_str("h\n");
    }
    drawing.push('f');
    drawing
}

impl Quad {
    fn bounds(&self) -> Bounds {
        let of = |axis: usize, pick: fn(f32, f32) -> f32| {
            let corners = self.0.iter().map(|corner| corner[axis]);
            corners.reduce(pick).unwrap_or(0.0)
        };
        Bounds {
            left: of(0, f32::min),
            top: of(1, f32::max),
            right: of(0, f32::max),
            bottom: of(1, f32::min),
        }
    }

    /// Whether its sides go along those of the page, as nearly all do.
    fn is_upright(&self) -> bool {
        let Bounds {
            left,
            top,
            right,
            bottom,
        } = self.bounds();
        let slack = 0.15 * (right - left).min(top - bottom) + 0.5;
        let near = |[x, y]: &[f32; 2], (across, down): (f32, f32)| {
            (x - across).abs() <= slack && (y - down).abs() <= slack
        };
        // In any order, as programs do not agree on it.
        let corners = [(left, top), (right, top), (left, bottom), (right, bottom)];
        let mut corners = corners.iter();
        corners.all(|corner| self.0.iter().any(|at| near(at, *corner)))
    }
}

impl Annotation<'_> {
    /// Nothing if it is no highlight, or none that the app could draw as well as PDFium.
    fn highlight(&self, to_top_left: &PageTransform) -> Option<Highlight> {
        let (pdfium, handle) = (self.pdfium, self.handle);
        // SAFETY: The annotation is open.
        let (kind, flags) = unsafe {
            (
                pdfium.FPDFAnnot_GetSubtype(handle.cast()),
                pdfium.FPDFAnnot_GetFlags(handle.cast()),
            )
        };
        if kind != HIGHLIGHT || flags & (FLAG_HIDDEN | FLAG_NO_VIEW) != 0 {
            return None;
        }
        let quads = self.quads();
        if !quads.iter().all(Quad::is_upright) {
            return None;
        }
        let area = |bounds: Bounds| {
            let a = to_top_left.point(bounds.left, bounds.bottom);
            let b = to_top_left.point(bounds.right, bounds.top);
            Rect {
                left: a.0.min(b.0),
                top: a.1.min(b.1),
                right: a.0.max(b.0),
                bottom: a.1.max(b.1),
            }
        };
        let mut areas: Vec<Rect> = quads.iter().map(|quad| area(quad.bounds())).collect();
        if areas.is_empty() {
            areas.extend(self.bounds().map(area));
        }
        areas.retain(|a| a.right > a.left && a.bottom > a.top);
        if areas.is_empty() {
            return None;
        }
        let note = self.string("Contents").map(|text| {
            let end = text.iter().position(|unit| *unit == 0);
            String::from_utf16_lossy(&text[..end.unwrap_or(text.len())])
        });
        Some(Highlight {
            areas,
            colour: self.colour(),
            note: note.unwrap_or_default(),
        })
    }

    fn bounds(&self) -> Option<Bounds> {
        let mut bounds = Bounds::default();
        // SAFETY: The annotation is open, and `bounds` is laid out as PDFium wants it.
        let known = unsafe {
            let bounds: *mut Bounds = &raw mut bounds;
            self.pdfium
                .FPDFAnnot_GetRect(self.handle.cast(), bounds.cast())
        };
        (known != 0).then_some(bounds)
    }

    fn quads(&self) -> Vec<Quad> {
        let (pdfium, handle) = (self.pdfium, self.handle);
        // SAFETY: The annotation is open.
        let count = unsafe { pdfium.FPDFAnnot_CountAttachmentPoints(handle.cast()) };
        let quads = (0..count).filter_map(|index| {
            let mut quad = Quad::default();
            // SAFETY: The annotation is open, and `quad` is laid out as PDFium wants it.
            let known = unsafe {
                let quad: *mut Quad = &raw mut quad;
                pdfium.FPDFAnnot_GetAttachmentPoints(handle.cast(), index, quad.cast())
            };
            (known != 0).then_some(quad)
        });
        quads.collect()
    }

    /// Its colour as it is on white paper. PDFium tells it only if there is no appearance,
    /// so that is removed first.
    fn colour(&self) -> Rgb {
        let (mut red, mut green, mut blue, mut opacity) = (255, 255, 0, 255);
        let (pdfium, handle) = (self.pdfium, self.handle);
        // SAFETY: The annotation is open, and the numbers live during the call.
        unsafe {
            pdfium.FPDFAnnot_SetAP(handle.cast(), APPEARANCE_NORMAL as _, std::ptr::null());
            pdfium.FPDFAnnot_GetColor(
                handle.cast(),
                COLOUR_OF_ANNOTATION as _,
                &raw mut red,
                &raw mut green,
                &raw mut blue,
                &raw mut opacity,
            );
        }
        let on_paper = |part: c_uint| {
            let taken = 255 - part.min(255);
            (255 - taken * opacity.min(255) / 255) as u8
        };
        Rgb([red, green, blue].map(on_paper))
    }

    /// A text, as PDFium gives it: UTF-16 with a zero at the end. Nothing if it is empty.
    fn string(&self, key: &str) -> Option<Vec<u16>> {
        let (pdfium, handle) = (self.pdfium, self.handle);
        // SAFETY: The annotation is open. Without a buffer PDFium only says how many bytes
        // it needs.
        let bytes =
            unsafe { pdfium.FPDFAnnot_GetStringValue(handle.cast(), key, std::ptr::null_mut(), 0) };
        let mut text = vec![0u16; (bytes as usize).div_ceil(2)];
        if text.len() <= 1 {
            return None;
        }
        // SAFETY: The buffer has as many bytes as it says.
        unsafe {
            let size = (text.len() * 2) as c_ulong;
            pdfium.FPDFAnnot_GetStringValue(handle.cast(), key, text.as_mut_ptr().cast(), size);
        }
        Some(text)
    }

    /// `text` is UTF-16 with a zero at the end.
    fn set_string(&self, key: &str, text: &[u16]) -> bool {
        debug_assert_eq!(text.last(), Some(&0));
        // SAFETY: The annotation is open, and the text ends with a zero.
        unsafe {
            let (handle, text) = (self.handle.cast(), text.as_ptr().cast());
            self.pdfium.FPDFAnnot_SetStringValue(handle, key, text) != 0
        }
    }
}
