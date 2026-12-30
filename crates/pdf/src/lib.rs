//! The document backend: a small trait, and its PDFium implementation.
//!
//! The trait has no PDF-specific types, so that it can be implemented for other
//! formats as well. Implementations need not be thread-safe: `frakreader-render`
//! keeps the backend and its documents on one thread.

mod append;
mod check;
mod key;
mod navigation;
mod pdfium;
mod pixels;
mod raw;
mod squares;
mod unpack;

use std::fs::File;
use std::path::Path;

use frakreader_model::{
    Area, Highlight, Image, Link, OutlineItem, PageText, Password, PixelSize, Size,
};
pub use key::NamedLink;
pub use pdfium::Pdfium;

#[derive(Debug)]
pub enum Error {
    /// The rendering library could not be loaded.
    Library(String),
    /// The document is encrypted and the password is missing or wrong.
    Password,
    /// The document or page could not be read.
    Document(String),
    NoSuchPage(usize),
    /// The requested image is empty, unreasonably large or not inside the page.
    ImageSize(Area),
    /// A new document could not be written.
    Write(std::io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Library(why) => write!(f, "could not load the rendering library: {why}"),
            Self::Password => write!(f, "The paper needs a password"),
            Self::Document(why) => write!(f, "The paper cannot be read: {why}"),
            Self::NoSuchPage(page) => write!(f, "there is no page {}", page + 1),
            Self::ImageSize(area) => write!(f, "cannot render an image of {area:?}"),
            Self::Write(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// All highlights that a page is to have.
#[derive(Clone, Debug, PartialEq)]
pub struct PageHighlights {
    pub page: usize,
    pub highlights: Vec<Highlight>,
}

/// An outline that a document is to have.
#[derive(Clone, Debug, PartialEq)]
pub struct NewOutline {
    pub items: Vec<OutlineItem>,
    /// Entries that are to be folded, by their number.
    pub folded: Vec<usize>,
}

/// What is to be different in a document that is written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Changes {
    pub pages: Vec<PageHighlights>,
    /// Nothing if it keeps the one it has.
    pub outline: Option<NewOutline>,
}

pub trait Backend {
    fn open(&self, path: &Path, password: Option<&str>) -> Result<Box<dyn Document>>;

    /// Writes a document once more, with these changes, and compares it with the old one. Everything else stays as it is, and `from` is only read. `out` is
    /// the empty file `to`.
    ///
    /// This only prepares it. The work is done by [`Saving::go_on`].
    fn save(
        &self,
        from: &Path,
        password: Option<Password>,
        changes: Changes,
        to: &Path,
        out: File,
    ) -> Result<Box<dyn Saving>>;
}

/// A document that is being written and checked.
pub trait Saving {
    /// Goes on for some milliseconds, so that rendering can go in between. Returns whether
    /// it is finished. After an error what was written is of no use.
    fn go_on(&mut self) -> Result<bool>;
}

/// Whether highlights can be written into a document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writable {
    #[default]
    Yes,
    /// It is signed, and would no longer be what was signed.
    Signed,
    /// Its author does not allow it.
    Forbidden,
}

/// An open document. Pages are numbered from 0.
pub trait Document {
    fn page_count(&self) -> usize;

    /// Must be fast: it is asked for every page soon after a document is opened.
    fn page_size(&self, page: usize) -> Result<Size>;

    /// Renders the `area` of a page that is `full` pixels large as a whole. Areas put
    /// together give the whole page. One without colour comes back as
    /// [`frakreader_model::PixelFormat::Grey`].
    fn render(&self, page: usize, full: PixelSize, area: Area) -> Result<Image>;

    fn text(&self, page: usize) -> Result<PageText>;

    /// The document will not be used for a while. Frees what can be made again quickly.
    fn rest(&self) {}

    /// The links of a page that lead to a page of this document or to the web. All others
    /// are left out, such as those that start programs or open files.
    ///
    /// This may take several calls: `None` means that it is not finished and has to be
    /// asked again. A call takes a few milliseconds, so that rendering can go in between.
    fn links(&self, page: usize) -> Result<Option<Vec<Link>>>;

    /// The highlights of a page that the document has itself. [`Document::render`] leaves
    /// them out, so that they can be drawn like any others. Everything else that was added
    /// to a page is drawn.
    fn highlights(&self, page: usize) -> Result<Vec<Highlight>>;

    fn writable(&self) -> Writable;

    /// The document's own table of contents, empty if it has none. Very long or deep ones
    /// are cut. This may take several calls, like [`Document::links`].
    fn outline(&self) -> Result<Option<Vec<OutlineItem>>>;
}
