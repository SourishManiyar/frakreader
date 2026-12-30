use std::cell::{Ref, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use frakreader_model::{
    Area, Char, Highlight, Image, Link, OutlineItem, PageText, Password, PixelSize, Rect, Size,
};
use pdfium_render::prelude as p;
use pdfium_render::prelude::{PdfPageObjectCommon, PdfPageObjectsCommon, PdfPathSegments};

use crate::append::{Entry, Old};
use crate::check::WriteAndCheck;
use crate::navigation::{Budget, NotYet, RawOutline};
use crate::raw::RawDocument;
use crate::squares;
use crate::{Backend, Changes, Document, Error, PageHighlights, Result, Saving, Writable, pixels};

/// Refuse images above this many pixels: a hostile page size must not exhaust memory.
const MAX_PIXELS: u64 = 64_000_000;
/// The widest or tallest page at any zoom. PDFium counts pixels in 32 bits.
const MAX_SIDE: u32 = 400_000;

/// PDFium's own smoothing leaves small text soft and slightly too heavy. Pages are drawn
/// this many times larger and averaged down, up to about this many pixels across.
const MAX_OVERSAMPLING: u32 = 3;
const OVERSAMPLED_WIDTH: u32 = 4000;

/// Rows drawn above and below each band and thrown away. Without them the faint edge of
/// letters is missing where a band ends just before the letter itself.
const SPARE_ROWS: u32 = 1;

/// Rows of the final image drawn at a time, so that the larger drawing stays small in
/// memory. This is also a little faster than drawing a whole tile at once.
const BAND_ROWS: u32 = 64;

/// PDFium puts a letter that starts left of the image up to a pixel away from where it
/// would be in a wider image, so a tile's left edge would show. Tiles are drawn this many
/// points further to the left, enough for a letter, and the extra is thrown away. The
/// other edges do not need it.
const LEFT_MARGIN: f32 = 24.0;

/// How long reading links may take before tiles get a turn. A tile takes about as long.
const LINKS_AT_ONCE: Duration = Duration::from_millis(8);

/// How long a tile may take. Even large scans and drawings need less than a second, but a damaged page
/// may take minutes, and meanwhile nothing else is drawn. PDFium cannot be stopped within a band.
const DRAWN_WITHIN: Duration = Duration::from_secs(10);

fn oversampling(width: u32) -> u32 {
    (OVERSAMPLED_WIDTH / width).clamp(1, MAX_OVERSAMPLING)
}

/// The PDFium library, loaded once per process and never unloaded.
#[derive(Clone)]
pub struct Pdfium {
    library: &'static p::Pdfium,
    /// PDFium draws here, for all documents. It is several megabytes, and allocating it for
    /// every tile would cost time and leave the memory in pieces.
    canvas: Rc<RefCell<Vec<u8>>>,
}

impl Pdfium {
    /// Loads PDFium from `FRAKREADER_PDFIUM`, from the program's folder, or from `../lib/frakreader`
    /// beside it, in that order.
    pub fn load() -> Result<Self> {
        static LIBRARY: OnceLock<p::Pdfium> = OnceLock::new();
        if LIBRARY.get().is_none() {
            let path = library_path()?;
            let bindings = p::Pdfium::bind_to_library(&path)
                .map_err(|e| Error::Library(format!("{}: {e}", path.display())))?;
            // If another thread won the race, its copy is the same library.
            let _ = LIBRARY.set(p::Pdfium::new(bindings));
        }
        let library = LIBRARY.get().expect("the library was loaded above");
        Ok(Self {
            library,
            canvas: Rc::default(),
        })
    }
}

fn library_path() -> Result<PathBuf> {
    let name = p::Pdfium::pdfium_platform_library_name();
    let from_env = std::env::var_os("FRAKREADER_PDFIUM").map(PathBuf::from);
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.to_owned()));
    let beside = folder
        .iter()
        .flat_map(|dir| [dir.join(&name), dir.join("../lib/frakreader").join(&name)]);
    from_env
        .into_iter()
        .chain(beside)
        .find(|path| path.is_file())
        .ok_or_else(|| {
            Error::Library(format!(
                "{} not found; set FRAKREADER_PDFIUM to its path",
                name.display()
            ))
        })
}

/// Looks at a file before something is added to it, and refuses one in which that might not be seen.
fn whole(file: &File) -> Result<Old> {
    let old = Old::read(file).map_err(Error::Write)?;
    if !old.is_whole {
        return Err(Error::Document("a part of it is damaged".into()));
    }
    Ok(old)
}

impl Pdfium {
    pub(crate) fn open_document(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<PdfiumDocument> {
        // PDFium takes it as text that ends with this character.
        if password.is_some_and(|password| password.contains('\0')) {
            return Err(Error::Password);
        }
        // Reads the file on demand instead of holding all of it in memory.
        let document = self
            .library
            .load_pdf_from_file(path, password)
            .map_err(from_pdfium)?;
        Ok(PdfiumDocument {
            open_page: RefCell::new(None),
            document,
            library: self.library,
            file: File::open(path).map_err(|e| Error::Document(e.to_string()))?,
            password: password.map(|password| Password::new(password.into())),
            for_highlights: RefCell::default(),
            highlights: RefCell::default(),
            canvas: Rc::clone(&self.canvas),
            transforms: RefCell::default(),
            outline: RefCell::default(),
            links_at_once: LINKS_AT_ONCE,
            drawn_within: DRAWN_WITHIN,
            too_slow: RefCell::default(),
        })
    }

    pub(crate) fn open_raw(&self, file: File, password: Option<&str>) -> Result<RawDocument> {
        RawDocument::open(self.library, file, password)
    }

    /// Copies a document, with these highlights on these pages. No byte of the old file
    /// changes, and what is new comes after it.
    pub(crate) fn write(
        &self,
        from: File,
        password: Option<&str>,
        pages: &[PageHighlights],
        to: &mut dyn Write,
    ) -> Result<()> {
        let start = from.metadata().map_err(Error::Write)?.len();
        let copy = |to: &mut dyn Write| {
            let mut from = &from;
            from.rewind().map_err(Error::Write)?;
            let copied = io::copy(&mut from.take(start), to).map_err(Error::Write)?;
            let is_all = copied == start;
            is_all
                .then_some(())
                .ok_or_else(|| Error::Write(io::ErrorKind::UnexpectedEof.into()))
        };
        if pages.is_empty() {
            return copy(to);
        }
        let old = whole(&from)?;
        let open = || self.open_raw(from.try_clone().map_err(Error::Write)?, password);
        // What PDFium writes although nothing has changed.
        let unchanged = {
            let document = open()?;
            for page in pages {
                document.visit(page.page)?;
            }
            document.changes(start)?.unchanged()
        };
        let unusual = || Error::Document("it is written in an unusual way".into());
        let unchanged = unchanged.ok_or_else(unusual)?;
        // Reading spoils a document for saving, so this is another one.
        let read = open()?;
        let changed = open()?;
        for page in pages {
            changed.change(page, &read.highlights(page.page)?)?;
        }
        drop(read);
        let changes = changed.changes(start)?.without(&unchanged, old);
        let changes = changes.ok_or_else(unusual)?;
        copy(to)?;
        to.write_all(&changes).map_err(Error::Write)
    }

    /// What has to be added to the end of a document for it to have this outline. `entries` says of
    /// each item where it leads in the coordinates of the file.
    pub(crate) fn outline_for(
        &self,
        document: File,
        password: Option<&str>,
        items: &[OutlineItem],
        entries: &[Entry],
        pages: usize,
    ) -> Result<Vec<u8>> {
        let start = document.metadata().map_err(Error::Write)?.len();
        let old = whole(&document)?;
        let open = || self.open_raw(document.try_clone().map_err(Error::Write)?, password);
        let unchanged = {
            let document = open()?;
            document.look_at_pages();
            document.visit(0)?;
            document.changes(start)?.unchanged()
        };
        let unusual = || Error::Document("it is written in an unusual way".into());
        let unchanged = unchanged.ok_or_else(unusual)?;
        let changed = open()?;
        changed.look_at_pages();
        changed.make_entries(items)?;
        let added = changed.changes(start)?;
        let added = added.with_outline(&unchanged, entries, pages, old);
        added.ok_or_else(unusual)
    }
}

impl Backend for Pdfium {
    fn open(&self, path: &Path, password: Option<&str>) -> Result<Box<dyn Document>> {
        Ok(Box::new(self.open_document(path, password)?))
    }

    fn save(
        &self,
        from: &Path,
        password: Option<Password>,
        changes: Changes,
        to: &Path,
        out: File,
    ) -> Result<Box<dyn Saving>> {
        let (from, to) = (from.to_owned(), to.to_owned());
        let saving = WriteAndCheck::new(self.clone(), from, password, changes, to, out);
        Ok(Box::new(saving))
    }
}

fn from_pdfium(error: p::PdfiumError) -> Error {
    match error {
        p::PdfiumError::PdfiumLibraryInternalError(p::PdfiumInternalError::PasswordError) => {
            Error::Password
        }
        p::PdfiumError::PdfiumLibraryInternalError(p::PdfiumInternalError::FormatError) => {
            Error::Document("it is not a PDF file, or it is damaged".into())
        }
        p::PdfiumError::IoError(error) => Error::Document(error.to_string()),
        other => Error::Document(other.to_string()),
    }
}

pub struct PdfiumDocument {
    /// The page used last. Opening a page parses it, and PDFium keeps a scan's decoded
    /// image with it, so tiles of one page share that work. Declared before the document
    /// because pages must be closed first.
    open_page: RefCell<Option<(usize, p::PdfPage<'static>)>>,
    document: p::PdfDocument<'static>,
    library: &'static p::Pdfium,
    /// The file as it was opened, also if another one has taken its place, and its password.
    file: File,
    password: Option<Password>,
    /// Opened once more to read highlights, only if there are any.
    for_highlights: RefCell<Option<RawDocument>>,
    /// Those of the pages that have been opened so far. They are hidden from PDFium.
    highlights: RefCell<HashMap<usize, Vec<Highlight>>>,
    canvas: Rc<RefCell<Vec<u8>>>,
    /// For pages that something leads to. PDFium gives this only for an open page.
    transforms: RefCell<HashMap<usize, Option<PageTransform>>>,
    /// The outline while its targets are being worked out.
    outline: RefCell<Option<RawOutline>>,
    links_at_once: Duration,
    drawn_within: Duration,
    /// Pages that took longer.
    too_slow: RefCell<HashSet<usize>>,
}

/// The small squares that are drawn on a page. In files that Ghostscript has made, each line
/// is an image of one dot, and so is a black square.
fn squares_on(page: &p::PdfPage<'_>, to_top_left: &PageTransform) -> Vec<Rect> {
    /// A page with more objects than this has a drawing on it. The rest is not looked at.
    const MOST: usize = 20_000;
    let mut shapes = Vec::new();
    for object in page.objects().iter().take(MOST) {
        let is_path = object.object_type() == p::PdfPageObjectType::Path;
        if !is_path && object.object_type() != p::PdfPageObjectType::Image {
            continue;
        }
        let Ok(bounds) = object.bounds() else {
            continue;
        };
        let area = to_top_left.rect(&bounds.to_rect());
        if !squares::is_small(&area) {
            continue;
        }
        // The dots of a diagram are round. An image with two sides may show anything, unless it
        // is a single dot.
        let is_bar = squares::is_bar(&area);
        let is_straight = || {
            let path = object.as_path_object();
            path.is_some_and(|path| {
                let segments = path.segments();
                let mut parts = segments.iter();
                !parts.any(|part| part.segment_type() == p::PdfPathSegmentType::BezierTo)
            })
        };
        let is_dot = || {
            let image = object.as_image_object();
            image.is_some_and(|image| matches!((image.width(), image.height()), (Ok(1), Ok(1))))
        };
        if is_bar || is_path && is_straight() || !is_path && is_dot() {
            shapes.push(area);
        }
    }
    squares::squares(&shapes)
}

fn page_index(page: usize) -> Result<p::PdfPageIndex> {
    p::PdfPageIndex::try_from(page).map_err(|_| Error::NoSuchPage(page))
}

impl PdfiumDocument {
    fn page(&self, page: usize) -> Result<Ref<'_, p::PdfPage<'static>>> {
        let is_open = matches!(&*self.open_page.borrow(), Some((open, _)) if *open == page);
        if !is_open {
            // Close the old page first, so that two are never in memory.
            *self.open_page.borrow_mut() = None;
            let opened = self.open_apart(page)?;
            *self.open_page.borrow_mut() = Some((page, opened));
        }
        Ok(Ref::map(self.open_page.borrow(), |open| {
            &open.as_ref().expect("the page was opened above").1
        }))
    }

    /// Opens a page without closing the one that is open. That would cost a scan its
    /// decoded image, while opening one more page takes about a millisecond.
    pub(crate) fn open_apart(&self, page: usize) -> Result<p::PdfPage<'static>> {
        let opened = self.document.pages().get(page_index(page)?);
        let mut opened = opened.map_err(|e| page_error(e, page))?;
        if !self.highlights.borrow().contains_key(&page) {
            let found = self.take_highlights(page, &mut opened);
            self.highlights.borrow_mut().insert(page, found);
        }
        Ok(opened)
    }

    /// Asks something of the copy of the document that is only for highlights.
    fn apart<R>(&self, ask: impl FnOnce(&RawDocument) -> R) -> Result<R> {
        let mut apart = self.for_highlights.borrow_mut();
        let document = match apart.take() {
            Some(document) => document,
            None => {
                let file = self.file.try_clone().map_err(Error::Write)?;
                let password = self.password.as_ref().map(Password::reveal);
                RawDocument::open(self.library, file, password)?
            }
        };
        Ok(ask(apart.insert(document)))
    }

    /// Reads the highlights of a page and hides them, in memory only. What cannot be read is
    /// left to PDFium. The page remembers it when it is opened again.
    fn take_highlights(&self, number: usize, page: &mut p::PdfPage<'static>) -> Vec<Highlight> {
        use p::PdfPageAnnotationCommon;

        let is_highlight = |annotation: &p::PdfPageAnnotation<'_>| {
            annotation.annotation_type() == p::PdfPageAnnotationType::Highlight
        };
        if !page.annotations().iter().any(|a| is_highlight(&a)) {
            return Vec::new();
        }
        let found = self.apart(|document| document.highlights(number));
        let found = found
            .and_then(|found| found)
            .unwrap_or_default()
            .into_iter();
        let hidden = found.filter_map(|(index, highlight)| {
            let annotation = page.annotations_mut().get(index);
            annotation.ok()?.set_is_hidden(true).ok()?;
            Some(highlight)
        });
        hidden.collect()
    }

    pub fn pages(&self) -> usize {
        usize::try_from(self.document.pages().len()).unwrap_or(0)
    }

    /// Nothing if the page cannot be opened.
    pub fn transform_of(&self, page: usize) -> Option<PageTransform> {
        self.open_apart(page)
            .and_then(|p| PageTransform::new(&p))
            .ok()
    }

    pub fn budget(&self) -> Budget {
        Budget::new(self.links_at_once)
    }

    /// Nothing if the page cannot be opened.
    pub fn transform(
        &self,
        page: usize,
        budget: &Budget,
    ) -> std::result::Result<Option<PageTransform>, NotYet> {
        if let Some(known) = self.transforms.borrow().get(&page) {
            return Ok(*known);
        }
        let transform = match &*self.open_page.borrow() {
            Some((open, current)) if *open == page => PageTransform::new(current),
            _ if !budget.may_open_a_page() => return Err(NotYet),
            _ => self.open_apart(page).and_then(|p| PageTransform::new(&p)),
        };
        let transform = transform.ok();
        self.transforms.borrow_mut().insert(page, transform);
        Ok(transform)
    }
}

fn page_error(error: p::PdfiumError, page: usize) -> Error {
    match error {
        p::PdfiumError::PageIndexOutOfBounds => Error::NoSuchPage(page),
        other => from_pdfium(other),
    }
}

impl Document for PdfiumDocument {
    fn page_count(&self) -> usize {
        self.pages()
    }

    fn page_size(&self, page: usize) -> Result<Size> {
        // Does not open the page.
        let size = self.document.pages().page_size(page_index(page)?);
        let size = size.map_err(|e| page_error(e, page))?;
        Ok(Size {
            width: size.width().value,
            height: size.height().value,
        })
    }

    fn render(&self, page: usize, full: PixelSize, area: Area) -> Result<Image> {
        let inside = |start: u32, length: u32, side: u32| {
            length > 0 && side <= MAX_SIDE && start.checked_add(length).is_some_and(|e| e <= side)
        };
        if !inside(area.left, area.width, full.width)
            || !inside(area.top, area.height, full.height)
            || u64::from(area.width) * u64::from(area.height) > MAX_PIXELS
        {
            return Err(Error::ImageSize(area));
        }
        let too_long = || Error::Document("it takes too long to draw".into());
        if self.too_slow.borrow().contains(&page) {
            return Err(too_long());
        }
        let (number, start) = (page, Instant::now());
        let page = self.page(number)?;
        // Taken from the whole page, so that all its tiles look the same.
        let factor = oversampling(full.width);
        let scaled = |pixels: u32| (pixels * factor) as p::Pixels;
        let mut config = p::PdfRenderConfig::new()
            .set_fixed_size(scaled(full.width), scaled(full.height))
            .set_format(p::PdfBitmapFormat::BGRx)
            .set_reverse_byte_order(true) // red first
            .set_clear_color(p::PdfColor::WHITE);
        // Equal bands, so that no pass over the page is spent on a few rows.
        let band = area.height.div_ceil(area.height.div_ceil(BAND_ROWS));
        let margin = LEFT_MARGIN * full.width as f32 / page.width().value.max(1.0);
        let margin = (margin.ceil() as u32).min(area.left);
        let (wide, high) = (scaled(margin + area.width), scaled(band + 2 * SPARE_ROWS));
        let format = p::PdfBitmapFormat::BGRx;
        let bytes = p::PdfBitmap::bytes_required_for_size_and_format(wide, high, format);
        let mut canvas = self.canvas.borrow_mut();
        canvas.resize(bytes, 0);
        let mut averager = pixels::Averager::new(area.width, area.height, factor);
        for top in (0..area.height).step_by(band as usize) {
            // Above the page's top edge there is nothing, so this may be negative there.
            let above = scaled(SPARE_ROWS) - scaled(area.top + top);
            config = config.set_origin(-scaled(area.left - margin), above);
            let mut bitmap =
                p::PdfBitmap::from_bytes(wide, high, format, &mut canvas).map_err(from_pdfium)?;
            page.render_into_bitmap_with_config(&mut bitmap, &config)
                .map_err(from_pdfium)?;
            drop(bitmap);
            let stride = bytes / high as usize;
            let spare = scaled(SPARE_ROWS) as usize * stride;
            let rows = &canvas[spare..bytes - spare];
            averager.add(rows, stride, scaled(margin) as usize);
            if start.elapsed() > self.drawn_within {
                self.too_slow.borrow_mut().insert(number);
                return Err(too_long());
            }
        }
        Ok(averager.finish())
    }

    fn text(&self, page: usize) -> Result<PageText> {
        let open = self.open_page.borrow();
        let apart;
        let page = match &*open {
            Some((number, current)) if *number == page => current,
            _ => {
                apart = self.open_apart(page)?;
                &apart
            }
        };
        let to_top_left = PageTransform::new(page)?;
        let text = page.text().map_err(from_pdfium)?;
        let mut out = PageText::default();
        for char in text.chars().iter() {
            let value = char.unicode_char().unwrap_or(char::REPLACEMENT_CHARACTER);
            if value == '\r' {
                continue; // PDFium ends lines with "\r\n".
            }
            let name = char.font_name();
            let font = match out.fonts.iter().rposition(|known| *known == name) {
                Some(index) => index,
                None => {
                    out.fonts.push(name);
                    out.fonts.len() - 1
                }
            };
            let bounds = char.loose_bounds().map(|b| to_top_left.rect(&b));
            out.chars.push(Char {
                value,
                font: font as u16,
                size: char.scaled_font_size().value,
                bounds: bounds.unwrap_or_default(),
            });
        }
        out.squares = squares_on(page, &to_top_left);
        Ok(out)
    }

    fn rest(&self) {
        *self.open_page.borrow_mut() = None;
        *self.for_highlights.borrow_mut() = None;
    }

    fn highlights(&self, page: usize) -> Result<Vec<Highlight>> {
        if let Some(known) = self.highlights.borrow().get(&page) {
            return Ok(known.clone());
        }
        // They are read when a page is opened.
        drop(self.open_apart(page)?);
        let known = self.highlights.borrow().get(&page).cloned();
        Ok(known.unwrap_or_default())
    }

    fn links(&self, page: usize) -> Result<Option<Vec<Link>>> {
        let open = self.open_page.borrow();
        let apart;
        let page = match &*open {
            Some((number, current)) if *number == page => current,
            _ => {
                apart = self.open_apart(page)?;
                &apart
            }
        };
        self.read_links(page, &PageTransform::new(page)?)
    }

    fn writable(&self) -> Writable {
        // A field for a signature may still be empty.
        let signatures = self.document.signatures();
        if signatures
            .iter()
            .any(|s| s.bytes().iter().any(|byte| *byte != 0))
        {
            return Writable::Signed;
        }
        // `pdfium-render` does not know the permissions of all kinds of encryption.
        match self.apart(RawDocument::allows_notes) {
            Ok(false) => Writable::Forbidden,
            _ => Writable::Yes,
        }
    }

    fn outline(&self) -> Result<Option<Vec<OutlineItem>>> {
        let mut outline = self.outline.borrow_mut();
        let Some(items) = &mut *outline else {
            *outline = Some(self.read_outline(self.document.bookmarks()));
            return Ok(None);
        };
        let budget = self.budget();
        for (item, target) in items.iter_mut() {
            if let Some(raw) = target {
                match self.resolve(raw.clone(), &budget) {
                    Ok(resolved) => item.target = Some(resolved),
                    Err(NotYet) => return Ok(None),
                }
                *target = None;
            }
        }
        let items = outline.take().unwrap_or_default();
        Ok(Some(items.into_iter().map(|(item, _)| item).collect()))
    }
}

/// Maps PDF page coordinates to points from the visible page's top-left corner, taking
/// the crop box and page rotation into account.
#[derive(Clone, Copy)]
pub struct PageTransform {
    origin: (f32, f32),
    x_axis: (f32, f32),
    y_axis: (f32, f32),
}

impl PageTransform {
    /// PDFium converts to whole pixels, so ask for a very large image and scale down.
    pub const SCALE: f32 = 256.0;

    fn new(page: &p::PdfPage<'_>) -> Result<Self> {
        let config = p::PdfRenderConfig::new().set_fixed_size(
            (page.width().value * Self::SCALE) as p::Pixels,
            (page.height().value * Self::SCALE) as p::Pixels,
        );
        Self::from_map(|x, y| {
            page.points_to_pixels(p::PdfPoints::new(x), p::PdfPoints::new(y), &config)
                .map(|(x, y)| (x as f32 / Self::SCALE, y as f32 / Self::SCALE))
                .map_err(from_pdfium)
        })
    }

    /// From a function that maps some points.
    pub fn from_map(map: impl Fn(f32, f32) -> Result<(f32, f32)>) -> Result<Self> {
        const STEP: f32 = 256.0;
        let origin = map(0.0, 0.0)?;
        let axis = |end: (f32, f32)| ((end.0 - origin.0) / STEP, (end.1 - origin.1) / STEP);
        Ok(Self {
            origin,
            x_axis: axis(map(STEP, 0.0)?),
            y_axis: axis(map(0.0, STEP)?),
        })
    }

    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.origin.0 + x * self.x_axis.0 + y * self.y_axis.0,
            self.origin.1 + x * self.x_axis.1 + y * self.y_axis.1,
        )
    }

    /// The other way round. Nothing if the page is squeezed flat.
    pub fn back(&self, (x, y): (f32, f32)) -> Option<(f32, f32)> {
        let ((a, b), (c, d)) = (self.x_axis, self.y_axis);
        let size = a * d - b * c;
        if size.abs() < 1e-6 {
            return None;
        }
        let (x, y) = (x - self.origin.0, y - self.origin.1);
        Some(((x * d - y * c) / size, (y * a - x * b) / size))
    }

    pub fn rect(&self, rect: &p::PdfRect) -> Rect {
        let a = self.point(rect.left().value, rect.bottom().value);
        let b = self.point(rect.right().value, rect.top().value);
        Rect {
            left: a.0.min(b.0),
            top: a.1.min(b.1),
            right: a.0.max(b.0),
            bottom: a.1.max(b.1),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use frakreader_model::PixelSize;

    use super::{Pdfium, oversampling};
    use crate::Document;

    /// A damaged page may take minutes, and all other papers would wait for it.
    #[test]
    fn a_page_that_takes_too_long_is_given_up() {
        let paper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/links-linked.pdf");
        let mut document = Pdfium::load().unwrap().open_document(&paper, None).unwrap();
        let full = PixelSize {
            width: 600,
            height: 800,
        };
        assert!(document.render(0, full, full.all()).is_ok());
        document.drawn_within = Duration::ZERO;
        assert!(document.render(0, full, full.all()).is_err());
        // It is not begun again, but for the other pages nothing has changed.
        document.drawn_within = Duration::from_secs(60);
        assert!(document.render(0, full, full.all()).is_err());
        assert!(document.render(1, full, full.all()).is_ok());
    }

    #[test]
    fn a_page_as_wide_as_a_common_screen_is_still_oversampled() {
        assert_eq!(oversampling(986), 3);
        assert_eq!(oversampling(1906), 2);
        // Such widths mean a high-density screen, where strokes are several pixels wide.
        assert_eq!(oversampling(2600), 1);
        assert_eq!(oversampling(9000), 1);
    }
}
