//! Plain data shared by the other crates. Nothing here knows about PDF or the interface.

mod correction;
mod index;

pub use correction::{Anchor, Change, Correction, Identity, Quote, Was};
pub use index::{
    Aim, ByHand, Entry, Index, Mention, NeedByHand, Note, Place, Proof, Source, Thing, ThingKind,
};

/// Tells whether a file has changed, without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub bytes: u64,
    /// Nanoseconds since 1970.
    pub modified: i64,
}

impl FileStamp {
    /// Nothing if the file cannot be found.
    pub fn of(path: &std::path::Path) -> Option<Self> {
        let metadata = std::fs::metadata(path).ok()?;
        let modified = metadata.modified().ok()?;
        let since = modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self {
            bytes: metadata.len(),
            modified: i64::try_from(since.as_nanos()).ok()?,
        })
    }
}

/// A size in points (1/72 inch).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

/// A rectangle in points, measured from the top-left corner of the page, y downwards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// A point in points (1/72 inch), measured like [`Rect`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A clickable part of a page. A link that runs over two lines is two of these.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub bounds: Rect,
    pub target: Target,
}

/// A colour: red, green and blue, sRGB-encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub [u8; 3]);

/// Marked text on a page, as a document holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    /// One for each part of a line.
    pub areas: Vec<Rect>,
    pub colour: Rgb,
    /// What another reader has noted there. Empty for most.
    pub note: String,
}

/// Two sides of an area that differ by less than this are the same, in points. Writing an
/// area into a document and reading it again moves it a little.
const SAME: f32 = 0.3;

impl Rect {
    /// Whether this is the other one, but for what rounding does.
    pub fn is_close_to(&self, other: &Self) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < SAME;
        near(self.left, other.left)
            && near(self.top, other.top)
            && near(self.right, other.right)
            && near(self.bottom, other.bottom)
    }
}

impl Highlight {
    /// Whether both cover the same, whatever their colours.
    pub fn covers_the_same(&self, other: &Self) -> bool {
        let mut areas = self.areas.iter().zip(&other.areas);
        self.areas.len() == other.areas.len() && areas.all(|(a, b)| a.is_close_to(b))
    }

    /// Whether this may be what was left of the other one, or that in another colour.
    pub fn comes_from(&self, other: &Self) -> bool {
        let inside = |area: &Rect| {
            other.areas.iter().any(|o| {
                let (x, y) = (
                    (area.left + area.right) / 2.0,
                    (area.top + area.bottom) / 2.0,
                );
                (o.left..=o.right).contains(&x) && (o.top..=o.bottom).contains(&y)
            })
        };
        self.note == other.note && self.areas.iter().all(inside)
    }

    /// Whether nobody could tell them apart.
    pub fn is_same(&self, other: &Self) -> bool {
        self.colour == other.colour && self.note == other.note && self.covers_the_same(other)
    }
}

/// An entry of the document's own table of contents. Entries come in reading order, each
/// directly followed by those below it.
#[derive(Clone, Debug, PartialEq)]
pub struct OutlineItem {
    /// One line of text, never empty.
    pub title: String,
    /// 0 for the top level. At most one more than that of the entry before.
    pub level: u16,
    pub target: Option<Target>,
}

impl OutlineItem {
    /// Limits for the outline of a document. It may be damaged or made to exhaust memory. The longest
    /// outlines of real books have some thousand entries.
    pub const MOST: usize = 5000;
    pub const DEEPEST: u16 = 15;
    pub const LONGEST: usize = 300;

    /// A title as one line of text without control characters, and not endless. It may be empty.
    pub fn one_line(title: &str) -> String {
        let clean = |c: char| if c.is_control() { ' ' } else { c };
        let words: String = title.chars().take(Self::LONGEST).map(clean).collect();
        words.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Where a link or an entry of the outline leads.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Page(Destination),
    Web(WebAddress),
}

/// A place in the same document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination {
    /// Exists in the document, whatever the file says.
    pub page: usize,
    /// The whole page if there is none. It may lie off the page.
    pub point: Option<Point>,
    /// The zoom the document asks for, where 1 is the actual size.
    pub zoom: Option<f32>,
}

/// An address that is safe to hand to the web browser or mail program: only `http`,
/// `https` and `mailto`, never a file or a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAddress(String);

impl WebAddress {
    const SCHEMES: [&str; 3] = ["http", "https", "mailto"];
    /// Longer than any browser accepts.
    const MAX_BYTES: usize = 8192;

    pub fn new(address: &str) -> Option<Self> {
        let address = address.trim();
        let (scheme, _) = address.split_once(':')?;
        let known = Self::SCHEMES.iter().any(|s| scheme.eq_ignore_ascii_case(s));
        let sane = address.len() <= Self::MAX_BYTES && !address.contains(char::is_control);
        (known && sane).then(|| Self(address.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The address as it may be shown, at most `length` characters long. Characters that
    /// are invisible or change the direction of writing could disguise it, so everything
    /// but plain ASCII is replaced.
    pub fn display(&self, length: usize) -> String {
        let plain = |c: char| if c.is_ascii_graphic() { c } else { '\u{FFFD}' };
        let mut shown: String = self.0.chars().take(length).map(plain).collect();
        if self.0.chars().nth(length).is_some() {
            shown.pop();
            shown.push('…');
        }
        shown
    }
}

/// The password of a document. It is kept in memory only, and never shown: printing it
/// gives dots, so that it cannot get into a log by mistake.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    pub fn new(typed: String) -> Self {
        Self(typed)
    }

    /// The password itself, for opening the document and for the field it is typed into.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Password(•••)")
    }
}

/// Overwrites it, so that it does not stay behind in memory that is used for something else.
impl Drop for Password {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

/// A size in whole pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

impl PixelSize {
    /// The area that covers all of it.
    pub const fn all(self) -> Area {
        Area {
            left: 0,
            top: 0,
            width: self.width,
            height: self.height,
        }
    }
}

/// A rectangle of whole pixels, measured from the top-left corner of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Area {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// This area with `border` more pixels on each side, except past the page's edges.
    pub fn with_border(self, border: u32, page: PixelSize) -> Self {
        let left = self.left.saturating_sub(border);
        let top = self.top.saturating_sub(border);
        Self {
            left,
            top,
            width: (self.left + self.width + border).min(page.width) - left,
            height: (self.top + self.height + border).min(page.height) - top,
        }
    }
}

/// One extracted character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Char {
    pub value: char,
    /// Index into [`PageText::fonts`].
    pub font: u16,
    /// Size as drawn, in points.
    pub size: f32,
    pub bounds: Rect,
}

/// The characters of one page, in the order the backend reports them.
///
/// Backends mark the end of a line with `'\n'` and may insert spaces between words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub fonts: Vec<String>,
    pub chars: Vec<Char>,
    /// Small squares that are drawn and not written, as at the end of a proof.
    pub squares: Vec<Rect>,
}

/// How the pixels of an [`Image`] are stored. Rows are tightly packed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// One byte per pixel, sRGB-encoded.
    Grey,
    /// Four bytes per pixel, sRGB-encoded, opaque.
    Rgba,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Grey => 1,
            Self::Rgba => 4,
        }
    }
}

/// A rendered page or tile.
#[derive(Clone, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub format: PixelFormat,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{} {:?})", self.width, self.height, self.format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_addresses_are_accepted() {
        for good in [
            "http://a.org",
            "HTTPS://a.org/x?y#z",
            " mailto:a@b.org",
            "https://a.org/ü",
        ] {
            assert!(WebAddress::new(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "a.org",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "--help",
            "httpx://a",
            "https://a.org/\nx",
            "data:text/html,x",
        ] {
            assert!(WebAddress::new(bad).is_none(), "{bad}");
        }
        assert!(WebAddress::new(&format!("http://{}", "a".repeat(9000))).is_none());
    }

    #[test]
    fn an_address_cannot_disguise_itself_or_fill_the_window() {
        let address = WebAddress::new("https://a.org/\u{202E}gro.knab").unwrap();
        assert_eq!(address.display(100), "https://a.org/\u{FFFD}gro.knab");
        assert_eq!(address.display(10), "https://a…");
    }

    #[test]
    fn a_password_is_never_printed() {
        let password = Password::new("walk".into());
        assert_eq!(password.reveal(), "walk");
        let printed = format!("{password:?} {:?}", Some((1, password.clone())));
        assert!(!printed.contains("walk"), "{printed}");
    }

    #[test]
    fn a_border_stops_at_the_edges_of_the_page() {
        let page = PixelSize {
            width: 100,
            height: 200,
        };
        let area = |left, top, width, height| Area {
            left,
            top,
            width,
            height,
        };
        assert_eq!(
            area(50, 60, 10, 20).with_border(2, page),
            area(48, 58, 14, 24)
        );
        assert_eq!(area(1, 0, 99, 200).with_border(2, page), page.all());
    }
}
