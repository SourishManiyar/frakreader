//! The text of a page as a reader sees it: lines and columns, what the cursor is on, and
//! the text itself, without the marks of its layout, for copying and for searching.
//!
//! Characters are numbered as the backend reports them, which for TeX is the order of
//! reading: one column after the other. A selection is a range of these numbers, so it
//! stays in its column until the cursor is in another one.

use std::ops::Range;

use frakreader_model::{Char, PageText, Point, Rect};

use crate::glyphs::{self, DIVIDED, NOTHING, is_ink};
use crate::lines::union;

/// Characters this much smaller than the largest of a line are above or below it.
const SCRIPT: f32 = 0.85;
/// A wider space than this, in sizes of the font, separates columns, cells of a table and
/// the number of a formula.
const WIDE: f32 = 2.0;
/// How far the cursor may leave a column before another one that is closer counts, in points.
const LOYALTY: f32 = 12.0;

/// Part of a line of text: characters beside each other. A line of a formula or a table
/// may have several.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    /// The first character that can be seen, up to that of the next piece.
    chars: Range<usize>,
    /// Everything that is drawn.
    bounds: Rect,
    /// Only the characters of ordinary size.
    body: Rect,
    /// The size of those.
    size: f32,
    column: usize,
}

/// Pieces below each other, with no others between them.
#[derive(Clone, Debug, PartialEq)]
struct Column {
    bounds: Rect,
    /// Where most lines end.
    edge: f32,
    /// The usual space between two lines, in points.
    space: f32,
}

/// The text of a page, ready to be selected, copied and searched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextLayer {
    page: PageText,
    pieces: Vec<Piece>,
    columns: Vec<Column>,
}

/// What comes between two pieces when they are copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Between {
    Nothing,
    Space,
    NewLine,
}

fn height(r: &Rect) -> f32 {
    r.bottom - r.top
}

/// The share of the lower one's height at which both are.
fn beside(a: &Rect, b: &Rect) -> f32 {
    (a.bottom.min(b.bottom) - a.top.max(b.top)) / height(a).min(height(b)).max(0.1)
}

/// How far a point is from a rectangle, across and down.
fn away(r: &Rect, p: Point) -> (f32, f32) {
    let side = |from: f32, to: f32, at: f32| (from - at).max(at - to).max(0.0);
    (side(r.left, r.right, p.x), side(r.top, r.bottom, p.y))
}

impl TextLayer {
    pub fn new(mut page: PageText) -> Self {
        glyphs::repair(&mut page);
        let mut pieces = pieces(&page.chars);
        let columns = columns(&mut pieces);
        Self {
            page,
            pieces,
            columns,
        }
    }

    /// The characters it was made from, with their signs put right.
    pub fn page(&self) -> &PageText {
        &self.page
    }

    /// Whether there is no text, as on a scan.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn len(&self) -> usize {
        self.page.chars.len()
    }

    /// Where there is text, for the shape of the cursor.
    pub fn boxes(&self) -> impl Iterator<Item = Rect> {
        self.pieces.iter().map(|piece| piece.bounds)
    }

    /// The parts of lines, each with its characters and everything that is drawn there.
    pub(crate) fn parts(&self) -> impl Iterator<Item = (Range<usize>, Rect)> {
        let pieces = self.pieces.iter();
        pieces.map(|piece| (piece.chars.clone(), piece.bounds))
    }

    pub(crate) fn ink(
        &self,
        range: Range<usize>,
    ) -> impl DoubleEndedIterator<Item = (usize, &Char)> {
        let chars = self.page.chars[range.clone()].iter();
        range.zip(chars).filter(|(_, c)| is_ink(c))
    }

    /// The column a point belongs to. `near` is a character that was close a moment ago,
    /// whose column is not left too easily.
    fn column_at(&self, p: Point, near: Option<usize>) -> Option<usize> {
        let distance = |column: &Column| {
            let (x, y) = away(&column.bounds, p);
            x.hypot(y)
        };
        let area = |column: &Column| {
            height(&column.bounds) * (column.bounds.right - column.bounds.left).max(0.0)
        };
        let closest = self.columns.iter().enumerate().min_by(|(_, a), (_, b)| {
            let by_distance = distance(a).total_cmp(&distance(b));
            by_distance.then_with(|| area(a).total_cmp(&area(b)))
        });
        let (closest, column) = closest?;
        let closest_distance = distance(column);
        let before = near.and_then(|near| self.piece_of(near));
        let before = before.map(|piece| self.pieces[piece].column);
        let stays = before.filter(|before| {
            closest_distance > 0.0 && distance(&self.columns[*before]) < closest_distance + LOYALTY
        });
        Some(stays.unwrap_or(closest))
    }

    /// The number of the piece with this character, or the one before it.
    fn piece_of(&self, char: usize) -> Option<usize> {
        let after = self
            .pieces
            .partition_point(|piece| piece.chars.start <= char);
        (!self.pieces.is_empty()).then(|| after.saturating_sub(1))
    }

    /// The character closest to a point.
    pub fn char_at(&self, p: Point, near: Option<usize>) -> Option<usize> {
        if !(p.x.is_finite() && p.y.is_finite()) {
            return None;
        }
        let column = self.column_at(p, near)?;
        let pieces = self.pieces.iter().filter(|piece| piece.column == column);
        // First the height, or the end of a short line would belong to the one above.
        let closest =
            |a: &(f32, f32), b: &(f32, f32)| a.1.total_cmp(&b.1).then_with(|| a.0.total_cmp(&b.0));
        let piece = pieces.min_by(|a, b| closest(&away(&a.bounds, p), &away(&b.bounds, p)))?;
        let chars = self.ink(piece.chars.clone());
        // Here first the side, as letters of a line differ in height.
        let nearest = chars.min_by(|(_, a), (_, b)| {
            let (a, b) = (away(&a.bounds, p), away(&b.bounds, p));
            a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1))
        });
        nearest.map(|(index, _)| index)
    }

    /// The place between two characters that is closest to a point: the number of the one
    /// after it.
    pub fn caret_at(&self, p: Point, near: Option<usize>) -> Option<usize> {
        let index = self.char_at(p, near)?;
        let bounds = &self.page.chars[index].bounds;
        let turned = self.piece_of(index).is_some_and(|piece| {
            let bounds = &self.pieces[piece].bounds;
            height(bounds) > 3.0 * (bounds.right - bounds.left)
        });
        let after = if turned {
            p.y < (bounds.top + bounds.bottom) / 2.0
        } else {
            p.x > (bounds.left + bounds.right) / 2.0
        };
        Some(index + usize::from(after))
    }

    /// The word with this character, also if it is divided over two lines. A sign that is
    /// not part of a word stands for itself.
    pub fn word(&self, char: usize) -> Range<usize> {
        let chars = &self.page.chars;
        let in_word = |i: usize| {
            let letter = |i: Option<&Char>| i.is_some_and(|c| c.value.is_alphanumeric());
            match chars.get(i).map(|c| c.value) {
                Some('\'' | '’') => letter(chars.get(i + 1)) && i > 0 && letter(chars.get(i - 1)),
                Some(NOTHING) => true,
                Some(value) if value.is_alphanumeric() => true,
                _ => self.divides(i),
            }
        };
        // The end of a line that divides a word is part of it.
        let joined = |i: usize| {
            in_word(i)
                || chars.get(i).is_some_and(|c| c.value.is_whitespace())
                    && self.before(i).is_some_and(|before| self.divides(before))
        };
        // Letters of one word are beside each other, also where a space is missing.
        let apart = |i: usize| {
            let starts = self.pieces.binary_search_by_key(&i, |p| p.chars.start);
            starts.is_ok() && !self.before(i).is_some_and(|before| self.divides(before))
        };
        let (mut start, mut end) = (char, (char + 1).min(chars.len()));
        if !in_word(char) {
            return start..end;
        }
        while start > 0 && joined(start - 1) && !apart(start) {
            start -= 1;
        }
        while end < chars.len() && joined(end) && !apart(end) {
            end += 1;
        }
        start..end
    }

    /// The line with this character, from its first to its last piece.
    pub fn line(&self, char: usize) -> Range<usize> {
        let Some(piece) = self.piece_of(char) else {
            return char..char;
        };
        let same = |a: &Piece, b: &Piece| a.column == b.column && beside(&a.body, &b.body) > 0.4;
        let (mut first, mut last) = (piece, piece);
        while first > 0 && same(&self.pieces[first - 1], &self.pieces[first]) {
            first -= 1;
        }
        while last + 1 < self.pieces.len() && same(&self.pieces[last], &self.pieces[last + 1]) {
            last += 1;
        }
        self.pieces[first].chars.start..self.end_of(&self.pieces[last])
    }

    /// The number after the last character that can be seen.
    fn end_of(&self, piece: &Piece) -> usize {
        let last = self.ink(piece.chars.clone()).next_back();
        last.map_or(piece.chars.end, |(index, _)| index + 1)
    }

    /// What to mark for a range of characters: a rectangle for each piece.
    pub fn areas(&self, range: Range<usize>) -> Vec<Rect> {
        let range = range.start.min(self.len())..range.end.min(self.len());
        let first = self
            .pieces
            .partition_point(|piece| piece.chars.end <= range.start);
        let pieces = self.pieces[first..].iter();
        let pieces = pieces.take_while(|piece| piece.chars.start < range.end);
        let areas = pieces.filter_map(|piece| {
            let start = piece.chars.start.max(range.start);
            let end = piece.chars.end.min(range.end);
            let chars = self.ink(start..end.max(start)).map(|(_, c)| c.bounds);
            let ink = chars.reduce(union)?;
            // As high as the line, so that the edge does not go up and down.
            Some(Rect {
                top: ink.top.min(piece.body.top),
                bottom: ink.bottom.max(piece.body.bottom),
                ..ink
            })
        });
        areas.collect()
    }

    /// The last character before this one that is drawn.
    fn before(&self, char: usize) -> Option<usize> {
        self.ink(0..char.min(self.len()))
            .next_back()
            .map(|(i, _)| i)
    }

    /// Whether this is a hyphen at the end of a line, with a word that goes on in the next.
    fn divides(&self, index: usize) -> bool {
        let chars = &self.page.chars;
        let Some(hyphen) = chars.get(index) else {
            return false;
        };
        if !matches!(hyphen.value, DIVIDED | '-' | '\u{AD}' | '‐') {
            return false;
        }
        let Some(piece) = self.piece_of(index) else {
            return false;
        };
        let Some(next) = self.pieces.get(piece + 1) else {
            return false;
        };
        let letter = |c: &Char| c.value.is_alphabetic();
        let first = &chars[next.chars.start];
        // The letters themselves, as an index in the line may reach far down.
        let below = |last: &Char| beside(&last.bounds, &first.bounds) < 0.4;
        self.end_of(&self.pieces[piece]) == index + 1
            && self
                .before(index)
                .is_some_and(|i| letter(&chars[i]) && below(&chars[i]))
            && letter(first)
    }

    /// Whether the hyphen belongs to the word, as in "Addario-Berry", instead of only
    /// dividing it.
    fn keeps_hyphen(&self, index: usize) -> bool {
        let chars = &self.page.chars;
        let after = self.piece_of(index).and_then(|p| self.pieces.get(p + 1));
        let Some(start) = after.map(|piece| piece.chars.start) else {
            return true;
        };
        if chars[start].value.is_uppercase() {
            return true;
        }
        let letters = |c: &&Char| c.value.is_alphabetic();
        let first: Vec<char> = {
            let part = chars[..index]
                .iter()
                .rev()
                .filter(|c| c.value != NOTHING)
                .take_while(letters);
            let mut part: Vec<char> = part.map(|c| c.value).collect();
            part.reverse();
            part
        };
        // No word is divided after its first letter: "k-close".
        if first.len() < 2 {
            return true;
        }
        // It is written with a hyphen elsewhere on the page.
        let second = chars[start..].iter().take_while(letters).map(|c| c.value);
        let whole: Vec<char> = first.into_iter().chain(['-']).chain(second).collect();
        chars
            .windows(whole.len())
            .any(|part| part.iter().map(|c| c.value).eq(whole.iter().copied()))
    }

    /// What comes between a piece and the one before it.
    fn between(&self, piece: usize) -> Between {
        use Between::{NewLine, Space};

        let (a, b) = (&self.pieces[piece - 1], &self.pieces[piece]);
        if beside(&a.body, &b.body) > 0.4 {
            return Space;
        }
        let column = &self.columns[a.column];
        let size = a.size.max(b.size);
        let space = (b.body.top - a.body.bottom).max(a.body.top - b.body.bottom);
        let over = a.bounds.right.min(b.bounds.right) > a.bounds.left.max(b.bounds.left);
        let indented =
            |piece: &Piece| piece.bounds.left - self.columns[piece.column].bounds.left > 2.0 * size;
        if a.column == b.column {
            // The limits of a sum, or the parts of a fraction.
            let small = a.size.min(b.size) < SCRIPT * size;
            if (small || indented(a) && indented(b)) && space < 0.5 * size && over {
                return Space;
            }
            if small || space > (0.9 * size).max(1.6 * column.space) {
                return NewLine;
            }
        }
        // The number of a formula, or a cell of a table, ends its line.
        let before = piece.checked_sub(2).map(|i| &self.pieces[i]);
        if before.is_some_and(|before| {
            beside(&before.body, &a.body) > 0.4 && a.bounds.left - before.bounds.right > WIDE * size
        }) {
            return NewLine;
        }
        // The first word would have gone into the line before, so that one ends early.
        let word = self.ink(b.chars.clone()).map(|(_, c)| c.bounds);
        let word = word
            .take(40)
            .scan(b.bounds.left, |end, c| {
                let near = c.left - *end < 0.2 * b.size;
                *end = c.right;
                near.then_some(c.right - b.bounds.left)
            })
            .last()
            .unwrap_or(0.0);
        if a.bounds.right + 0.6 * size + word < column.edge {
            return NewLine;
        }
        // The first line of a paragraph is further right than the next one. In a list the
        // lines after the first are.
        let left = |piece: &Piece| piece.bounds.left;
        let indent = 0.8 * size;
        let next = self.pieces[piece + 1..].iter();
        let next = next
            .take_while(|next| next.column == b.column)
            .find(|next| next.size >= SCRIPT * b.size && beside(&next.body, &b.body) < 0.4);
        let same = a.column == b.column;
        let starts_further_right = if same {
            left(b) > left(a) + indent
        } else {
            left(b) > self.columns[b.column].bounds.left + indent
        };
        let hangs = same && self.starts_item(a);
        if starts_further_right && !hangs && next.is_none_or(|next| left(next) < left(b) - indent) {
            return NewLine;
        }
        if same && left(b) < left(a) - indent && self.starts_item(b) {
            return NewLine;
        }
        Space
    }

    /// Whether a piece starts with the mark of a list or of a reference: "[12]", "(3)",
    /// "4." or a bullet.
    fn starts_item(&self, piece: &Piece) -> bool {
        let start: Vec<char> = self.page.chars[piece.chars.clone()]
            .iter()
            .take(12)
            .map(|c| c.value)
            .collect();
        match start.as_slice() {
            ['[' | '(' | '•' | '–' | '∗', ..] => true,
            [first, rest @ ..] if first.is_ascii_digit() => {
                let end = rest.iter().find(|c| !c.is_ascii_digit());
                matches!(end, Some('.' | ')'))
            }
            _ => false,
        }
    }

    /// Goes through the text as it reads, each character with its number. Lines of a
    /// paragraph are joined, and words divided over two of them.
    pub(crate) fn read(&self, range: Range<usize>, mut emit: impl FnMut(char, usize)) {
        let chars = &self.page.chars;
        let range = range.start.min(chars.len())..range.end.min(chars.len());
        let mut piece = self
            .pieces
            .partition_point(|piece| piece.chars.start < range.start);
        let mut between = Between::Nothing;
        let mut last: Option<usize> = None;
        let mut divided = false;
        // A space that the backend has put in, beside an accent that has moved.
        let mut doubtful = false;
        for index in range {
            let c = &chars[index];
            let starts = self
                .pieces
                .get(piece)
                .is_some_and(|p| p.chars.start == index);
            if starts {
                if last.is_some() && !divided && piece > 0 {
                    between = self.between(piece);
                }
                piece += 1;
            }
            if c.value == NOTHING {
                doubtful = true;
                continue;
            }
            if c.value.is_whitespace() {
                // Within a line, '\n' only means that a letter is higher or lower.
                if !starts && c.value != '\n' && !divided {
                    between = between.max(Between::Space);
                }
                continue;
            }
            if c.value.is_control() && !self.divides(index) {
                continue;
            }
            if let Some(last) = last
                && !starts
                && !divided
                && between != Between::NewLine
            {
                let gap = c.bounds.left - chars[last].bounds.right;
                let size = c.size.max(chars[last].size);
                if doubtful && gap < 0.15 * size {
                    between = Between::Nothing;
                } else if gap > 0.25 * size {
                    between = Between::Space;
                }
            }
            if last.is_some() {
                match between {
                    Between::Nothing => {}
                    Between::Space => emit(' ', index),
                    Between::NewLine => emit('\n', index),
                }
            }
            (between, divided, doubtful) = (Between::Nothing, false, false);
            last = Some(index);
            if self.divides(index) {
                divided = true;
                if self.keeps_hyphen(index) {
                    emit('-', index);
                }
            } else if let Some(letters) = glyphs::ligature(c.value) {
                letters.chars().for_each(|c| emit(c, index));
            } else {
                emit(c.value, index);
            }
        }
    }

    /// The text to copy for a range of characters.
    pub fn text(&self, range: Range<usize>) -> String {
        let mut text = String::new();
        self.read(range, |c, _| text.push(c));
        text
    }

    /// The whole text as it is searched, see [`Query`].
    pub fn searchable(&self) -> String {
        self.search_form().0
    }

    /// Also gives the number of the character for each byte.
    fn search_form(&self) -> (String, Vec<u32>) {
        let mut form = SearchForm::default();
        let mut from = Vec::new();
        self.read(0..self.len(), |c, index| {
            form.push(c);
            from.resize(form.text.len(), index as u32);
        });
        form.finish();
        from.resize(form.text.len(), self.len().saturating_sub(1) as u32);
        (form.text, from)
    }

    /// The characters for a range of bytes of [`Self::searchable`].
    pub fn chars_of(&self, bytes: Range<usize>) -> Range<usize> {
        let (_, from) = self.search_form();
        match (from.get(bytes.start), from.get(bytes.end.wrapping_sub(1))) {
            (Some(start), Some(last)) if start <= last => *start as usize..*last as usize + 1,
            _ => 0..0,
        }
    }

    /// The matches on this page, as ranges of characters, in the same order as
    /// [`Query::count`] counts them.
    pub fn find(&self, query: &Query) -> Vec<Range<usize>> {
        let (text, from) = self.search_form();
        let matches = query.matches(&text);
        let range = |start: usize| {
            let end = start + query.0.len() - 1;
            from[start] as usize..from[end] as usize + 1
        };
        matches.map(range).collect()
    }
}

/// What to search for, without case, accents, ligatures and hyphens inside words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    pub fn new(typed: &str) -> Self {
        let mut form = SearchForm::default();
        typed.chars().for_each(|c| form.push(c));
        // Without a hyphen at the end, which may be about to become part of a word.
        let text = form.text.trim();
        if text.is_empty() {
            form.finish();
            return Self(form.text.trim().into());
        }
        Self(text.into())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn matches<'a>(&'a self, text: &'a str) -> impl Iterator<Item = usize> + 'a {
        let text = if self.is_empty() { "" } else { text };
        let matches = text.match_indices(self.0.as_str());
        matches.filter(|_| !self.is_empty()).map(|(start, _)| start)
    }

    /// How often it is in the text of a page, given by [`TextLayer::searchable`].
    pub fn count(&self, text: &str) -> usize {
        self.matches(text).count()
    }
}

/// Some text in the form of [`TextLayer::searchable`].
pub(crate) fn searchable(text: &str) -> String {
    let mut form = SearchForm::default();
    text.chars().for_each(|c| form.push(c));
    form.finish();
    form.text
}

/// Collects letters in the form in which they are compared.
#[derive(Default)]
struct SearchForm {
    text: String,
    /// A hyphen after a letter. It is left out if another letter follows, because the same
    /// word may be written with it or without.
    hyphen: bool,
}

impl SearchForm {
    fn push(&mut self, c: char) {
        glyphs::plain(c, |c| {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == '-' && !self.hyphen && self.text.ends_with(char::is_alphabetic) {
                self.hyphen = true;
                return;
            }
            if std::mem::take(&mut self.hyphen) && !c.is_alphabetic() {
                self.text.push('-');
            }
            if c != ' ' || !self.text.ends_with(' ') {
                self.text.push(c);
            }
        });
    }

    fn finish(&mut self) {
        if std::mem::take(&mut self.hyphen) {
            self.text.push('-');
        }
    }
}

/// Splits the characters into pieces of lines.
fn pieces(chars: &[Char]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut last: Option<Rect> = None;
    for (index, c) in chars.iter().enumerate().filter(|(_, c)| is_ink(c)) {
        let size = c.size.max(1.0);
        if let (Some(piece), Some(last)) = (pieces.last_mut(), last)
            && belongs(piece, &last, c, size)
        {
            if size > piece.size / SCRIPT {
                (piece.body, piece.size) = (c.bounds, size);
            } else if size >= piece.size * SCRIPT {
                piece.body = union(piece.body, c.bounds);
                piece.size = piece.size.max(size);
            }
            piece.bounds = union(piece.bounds, c.bounds);
        } else {
            if let Some(piece) = pieces.last_mut() {
                piece.chars.end = index;
            }
            pieces.push(Piece {
                chars: index..chars.len(),
                bounds: c.bounds,
                body: c.bounds,
                size,
                column: 0,
            });
        }
        last = Some(c.bounds);
    }
    pieces
}

/// Whether a character goes on with a piece that ends in `last`.
fn belongs(piece: &Piece, last: &Rect, c: &Char, size: f32) -> bool {
    let large = piece.size.max(size);
    let gap = c.bounds.left - last.right;
    let small = size.min(piece.size) < SCRIPT * large;
    // Text turned on its side, as in the margin of papers from arXiv.
    let across = last.right.min(c.bounds.right) - last.left.max(c.bounds.left);
    let narrow = (last.right - last.left).max(c.bounds.right - c.bounds.left);
    let along = (last.top - c.bounds.bottom).abs();
    if across > 0.8 * narrow && along < 0.6 * size && beside(last, &c.bounds) < 0.3 {
        return true;
    }
    let share = if small {
        beside(&piece.bounds, &c.bounds)
    } else {
        beside(&piece.body, &c.bounds)
    };
    // Scripts above each other start at the same place. Nothing else goes back far.
    let back = if small {
        c.bounds.left > piece.bounds.left - 0.1 * large && -gap < 6.0 * large
    } else {
        -gap < 1.5 * large
    };
    share > if small { 0.25 } else { 0.4 } && back && gap < WIDE * large
}

/// Puts pieces that follow each other into columns, as long as nothing else is between
/// them.
fn columns(pieces: &mut [Piece]) -> Vec<Column> {
    let mut columns: Vec<Column> = Vec::new();
    let mut first = 0;
    for index in 0..pieces.len() {
        let joined = index > first && {
            let bounds = columns[columns.len() - 1].bounds;
            let (piece, before) = (&pieces[index], &pieces[index - 1]);
            let whole = union(bounds, piece.bounds);
            let across = bounds.right.min(piece.bounds.right) - bounds.left.max(piece.bounds.left);
            let below = piece.bounds.bottom > before.bounds.top - 1.5 * before.size;
            let between = |other: &Piece| {
                let inside = |from: f32, to: f32, a: f32, b: f32| b.min(to) - a.max(from) > 1.0;
                let o = &other.bounds;
                inside(whole.left, whole.right, o.left, o.right)
                    && inside(whole.top, whole.bottom, o.top, o.bottom)
            };
            let level = beside(&bounds, &piece.bounds) > 0.4;
            // What follows may stand anywhere in the same line. Another column starts
            // further up. Parts of a formula do not go up as far.
            let rest = &pieces[index..];
            let up =
                |pair: &[Piece]| pair[1].bounds.bottom < pair[0].bounds.top - 3.0 * pair[0].size;
            let next = rest.windows(2).position(up).map_or(rest.len(), |i| i + 1);
            (across > 0.0 || level)
                && below
                && !pieces[..first].iter().any(between)
                && !rest[next..].iter().any(between)
        };
        if joined {
            let column = columns.last_mut().expect("the piece before is in one");
            column.bounds = union(column.bounds, pieces[index].bounds);
        } else {
            first = index;
            columns.push(Column {
                bounds: pieces[index].bounds,
                edge: 0.0,
                space: 0.0,
            });
        }
        pieces[index].column = columns.len() - 1;
    }
    for (number, column) in columns.iter_mut().enumerate() {
        let lines: Vec<&Piece> = pieces.iter().filter(|p| p.column == number).collect();
        let spaces = lines.windows(2).map(|pair| {
            let (a, b) = (&pair[0].body, &pair[1].body);
            b.top - a.bottom
        });
        let mut spaces: Vec<f32> = spaces.filter(|space| *space > -1.0).collect();
        spaces.sort_by(f32::total_cmp);
        column.space = spaces.get(spaces.len() / 2).copied().unwrap_or(0.0);
        column.edge = edge(&lines).unwrap_or(column.bounds.right);
    }
    columns
}

/// Where most of these lines end. On a scan no two end at quite the same place, so there it
/// is where the longer ones do.
fn edge(lines: &[&Piece]) -> Option<f32> {
    let mut ends: Vec<f32> = lines.iter().map(|line| line.bounds.right).collect();
    ends.sort_by(f32::total_cmp);
    let together = |end: f32| ends.iter().filter(|e| (**e - end).abs() < 1.0).count();
    let common = ends.iter().copied().max_by_key(|end| together(*end))?;
    if together(common) >= 3 {
        Some(common)
    } else {
        ends.get(ends.len() * 3 / 4).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each part is a text, where it starts, and its size. Letters are half as wide as that,
    /// and a little less high.
    fn layer(parts: &[(&str, f32, f32, f32)]) -> TextLayer {
        let mut chars = Vec::new();
        for (text, left, top, size) in parts {
            let width = size / 2.0;
            for (i, value) in text.chars().enumerate() {
                let left = left + width * i as f32;
                let empty = value.is_whitespace();
                chars.push(Char {
                    value,
                    font: 0,
                    size: *size,
                    bounds: Rect {
                        left,
                        top: *top,
                        right: if empty { left } else { left + width },
                        bottom: if empty { *top } else { top + 0.9 * size },
                    },
                });
            }
        }
        TextLayer::new(PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars,
        })
    }

    /// Two columns with a title over both, in the order in which TeX writes them.
    fn two_columns() -> TextLayer {
        layer(&[
            ("A title over both columns here\n", 60.0, 20.0, 14.0),
            ("Left one is here and\n", 50.0, 60.0, 10.0),
            ("goes on in a second\n", 50.0, 72.0, 10.0),
            ("line and in a third,\n", 50.0, 84.0, 10.0),
            ("and even in a fourth\n", 50.0, 96.0, 10.0),
            ("one. It ends\n", 50.0, 108.0, 10.0),
            ("Here the next column\n", 170.0, 60.0, 10.0),
            ("starts and it is not\n", 170.0, 72.0, 10.0),
            ("shorter than another\n", 170.0, 84.0, 10.0),
            ("one.\n", 170.0, 96.0, 10.0),
        ])
    }

    fn between(layer: &TextLayer, from: (f32, f32), to: (f32, f32)) -> String {
        let at = |(x, y), near| layer.caret_at(Point { x, y }, near).unwrap();
        let start = at(from, None);
        let end = at(to, Some(start));
        layer.text(start.min(end)..start.max(end))
    }

    #[test]
    fn a_selection_stays_in_its_column_until_the_cursor_is_in_the_other() {
        let page = two_columns();
        let start = (75.0, 64.0);
        assert_eq!(
            between(&page, start, (109.0, 76.0)),
            "one is here and goes on in a"
        );
        // Right of the short last line, below the column, and a little into the gap.
        for to in [(140.0, 112.0), (140.0, 125.0), (155.0, 112.0)] {
            assert_eq!(
                between(&page, start, to),
                "one is here and goes on in a second line and in a third, and even in a \
                 fourth one. It ends",
                "{to:?}"
            );
        }
        let across = between(&page, start, (190.0, 64.0));
        assert!(across.ends_with("It ends\nHere"), "{across}");
        // Backwards, and up to the title.
        assert_eq!(
            between(&page, (200.0, 76.0), (170.0, 64.0)),
            "Here the next column starts"
        );
        assert!(between(&page, start, (60.0, 25.0)).starts_with("A title"));
    }

    #[test]
    fn a_word_and_a_line_are_found_around_a_character() {
        let page = layer(&[
            ("We don't use (cross\u{2}", 50.0, 60.0, 10.0),
            ("ings) here\n", 50.0, 72.0, 10.0),
        ]);
        let word = |x, y| {
            let char = page.char_at(Point { x, y }, None).unwrap();
            page.text(page.word(char))
        };
        assert_eq!(word(72.0, 64.0), "don't");
        assert_eq!(word(122.0, 64.0), "crossings");
        assert_eq!(word(60.0, 76.0), "crossings");
        assert_eq!(word(116.0, 64.0), "(");
        let char = page.char_at(Point { x: 60.0, y: 76.0 }, None).unwrap();
        assert_eq!(page.text(page.line(char)), "ings) here");
    }

    #[test]
    fn paragraphs_are_told_from_lines() {
        let page = layer(&[
            ("The first line is full of\n", 50.0, 20.0, 10.0),
            ("words and so is this one.\n", 50.0, 32.0, 10.0),
            ("An indented paragraph.\n", 65.0, 44.0, 10.0),
            ("It goes on in the second.\n", 50.0, 56.0, 10.0),
            ("Short line.\n", 50.0, 68.0, 10.0),
            ("[1] A. Nobody, Some words\n", 50.0, 95.0, 10.0),
            ("in the second lines.\n", 70.0, 107.0, 10.0),
            ("[2] B. Nobody, Some words\n", 50.0, 119.0, 10.0),
        ]);
        assert_eq!(
            page.text(0..page.len()),
            "The first line is full of words and so is this one.\n\
             An indented paragraph. It goes on in the second. Short line.\n\
             [1] A. Nobody, Some words in the second lines.\n\
             [2] B. Nobody, Some words"
        );
    }

    #[test]
    fn divided_words_are_joined_and_names_keep_their_hyphen() {
        let text = |first: &str, second: &str| {
            let page = layer(&[(first, 50.0, 20.0, 10.0), (second, 50.0, 32.0, 10.0)]);
            page.text(0..page.len())
        };
        assert_eq!(text("a uni\u{2}", "form law"), "a uniform law");
        assert_eq!(text("a uni-\n", "form law"), "a uniform law");
        assert_eq!(text("Addario\u{2}", "Berry"), "Addario-Berry");
        assert_eq!(text("k-core, a k\u{2}", "core"), "k-core, a k-core");
        assert_eq!(text("from 3-\n", "5 on"), "from 3- 5 on");
        // No word is divided after its first letter.
        assert_eq!(text("all k\u{2}", "close"), "all k-close");
        // An index of an index reaches down into the next line.
        let deep = layer(&[
            ("the space M", 50.0, 20.0, 10.0),
            ("t", 105.0, 24.0, 10.0),
            ("(s)", 110.0, 27.5, 10.0),
            (" is a uni\u{2}", 125.0, 20.0, 10.0),
            ("form law of it", 50.0, 32.0, 10.0),
        ]);
        let text = deep.text(0..deep.len());
        assert!(text.ends_with("a uniform law of it"), "{text}");
    }

    #[test]
    fn scripts_stay_in_the_line_and_take_no_space() {
        let page = layer(&[
            ("of order n\n", 50.0, 20.0, 10.0),
            ("1/3\n", 100.0, 18.0, 7.0),
            (". Then x\n", 110.5, 20.0, 10.0),
            ("i\n", 150.5, 24.0, 7.0),
            ("= 1\n", 158.0, 20.0, 10.0),
        ]);
        assert_eq!(page.text(0..page.len()), "of order n1/3. Then xi = 1");
        assert_eq!(page.areas(0..page.len()).len(), 1);
        let area = page.areas(10..14)[0];
        assert_eq!(
            (area.left, area.bottom),
            (100.0, 29.0),
            "as high as the line"
        );
    }

    #[test]
    fn signs_and_accents_are_put_right() {
        let mut page = PageText {
            squares: Vec::new(),
            fonts: vec![
                "ABCDEF+CMEX10".into(),
                "CMSY10".into(),
                "CMMI10".into(),
                "CMR10".into(),
            ],
            chars: Vec::new(),
        };
        let mut add = |value, font, left: f32| {
            page.chars.push(Char {
                value,
                font,
                size: 10.0,
                bounds: Rect {
                    left,
                    top: 20.0,
                    right: left + 5.0,
                    bottom: 29.0,
                },
            });
        };
        for (i, (value, font)) in [
            ('X', 0),
            ('\u{12}', 0),
            ('`', 2),
            ('6', 1),
            ('=', 3),
            ('6', 3),
            ('\t', 0),
        ]
        .into_iter()
        .enumerate()
        {
            // The stroke is drawn over the sign that follows.
            let column = if i > 3 { i - 1 } else { i };
            add(value, font, 50.0 + 5.0 * column as f32);
        }
        // An accent before its letter, and one that comes only at the end.
        for (value, left) in [
            ('˝', 100.0),
            ('o', 100.0),
            ('s', 105.0),
            ('e', 110.0),
            ('´', 110.2),
        ] {
            add(value, 3, left);
        }
        let layer = TextLayer::new(page);
        assert_eq!(layer.text(0..layer.len()), "∑(ℓ≠6} őśé".replace('ś', "s"));
    }

    fn count(page: &TextLayer, typed: &str) -> usize {
        let query = Query::new(typed);
        let ranges = page.find(&query);
        assert_eq!(query.count(&page.searchable()), ranges.len());
        ranges.len()
    }

    #[test]
    fn a_search_ignores_case_accents_ligatures_and_line_ends() {
        let page = layer(&[
            ("The ﬁrst Erdős–Rényi non\u{2}", 50.0, 20.0, 10.0),
            ("linear and non-linear ran\u{2}", 50.0, 32.0, 10.0),
            ("dom walk\n", 50.0, 44.0, 10.0),
        ]);
        for typed in [
            "first",
            "FIRST",
            "ﬁrst",
            "erdos-renyi",
            "Erdős",
            "random walk",
            "irs",
            "linear and",
        ] {
            assert_eq!(count(&page, typed), 1, "{typed}");
        }
        for typed in ["nonlinear", "non-linear", "Nonlin", "non-"] {
            assert_eq!(count(&page, typed), 2, "{typed}");
        }
        for typed in ["", "  ", "xyz"] {
            assert_eq!(count(&page, typed), 0, "{typed:?}");
        }
        let random = page.find(&Query::new("random")).remove(0);
        assert_eq!(page.areas(random.clone()).len(), 2, "one on each line");
        assert_eq!(page.text(random), "random");
        let first = page.find(&Query::new("irst")).remove(0);
        assert_eq!(page.text(first), "first", "a ligature cannot be cut");
    }

    #[test]
    fn a_page_without_text_does_no_harm() {
        let page = TextLayer::default();
        assert!(page.is_empty());
        assert_eq!(page.caret_at(Point { x: 1.0, y: 1.0 }, Some(7)), None);
        assert_eq!(page.word(0), 0..0);
        assert_eq!(page.line(3), 3..3);
        assert!(page.areas(0..99).is_empty() && page.text(5..99).is_empty());
        let page = two_columns();
        assert_eq!(
            page.char_at(
                Point {
                    x: f32::NAN,
                    y: 1.0
                },
                None
            ),
            None
        );
        assert_eq!(page.areas(5000..9000), []);
        assert_eq!(page.text(5000..9000), "");
    }

    // The thresholds, each with a value on either side.

    fn rect([left, top, right, bottom]: [f32; 4]) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn glyph(value: char, size: f32, bounds: [f32; 4]) -> Char {
        Char {
            value,
            font: 0,
            size,
            bounds: rect(bounds),
        }
    }

    fn of(chars: Vec<Char>) -> TextLayer {
        TextLayer::new(PageText {
            squares: Vec::new(),
            fonts: vec!["CMR10".into()],
            chars,
        })
    }

    fn whole(page: &TextLayer) -> String {
        page.text(0..page.len())
    }

    #[test]
    fn a_layer_says_what_it_has() {
        let page = layer(&[("ab", 50.0, 20.0, 10.0), ("c", 50.0, 40.0, 10.0)]);
        assert_eq!((page.is_empty(), page.len()), (false, 3));
        assert_eq!(page.page().chars[2].value, 'c');
        let boxes: Vec<Rect> = page.boxes().collect();
        assert_eq!(
            boxes,
            [
                rect([50.0, 20.0, 60.0, 29.0]),
                rect([50.0, 40.0, 55.0, 49.0])
            ]
        );
    }

    #[test]
    fn heights_are_compared_by_the_lower_one() {
        let (a, b) = (rect([0.0, 5.0, 1.0, 15.0]), rect([0.0, 10.0, 1.0, 50.0]));
        assert_eq!((height(&a), height(&b)), (10.0, 40.0));
        assert_eq!((beside(&a, &b), beside(&b, &a)), (0.5, 0.5));
        assert!(beside(&a, &rect([0.0, 20.0, 1.0, 30.0])) < 0.0);
    }

    fn in_columns(columns: &[[f32; 4]]) -> TextLayer {
        let columns = columns.iter().map(|bounds| Column {
            bounds: rect(*bounds),
            edge: 0.0,
            space: 0.0,
        });
        let columns: Vec<Column> = columns.collect();
        let pieces = columns.iter().enumerate().map(|(column, c)| Piece {
            chars: column..column + 1,
            bounds: c.bounds,
            body: c.bounds,
            size: 10.0,
            column,
        });
        TextLayer {
            page: PageText::default(),
            pieces: pieces.collect(),
            columns,
        }
    }

    #[test]
    fn a_column_is_not_left_too_easily() {
        let page = in_columns(&[[0.0, 0.0, 100.0, 90.0], [120.0, 0.0, 220.0, 90.0]]);
        let at = |x, near| page.column_at(Point { x, y: 40.0 }, near);
        // Without having been anywhere, the closer one.
        assert_eq!((at(108.0, None), at(112.0, None)), (Some(0), Some(1)));
        // From the left one: 112 is 12 away from it, and 8 from the other.
        assert_eq!((at(112.0, Some(0)), at(115.0, Some(0))), (Some(0), Some(0)));
        assert_eq!((at(117.0, Some(0)), at(121.0, Some(0))), (Some(1), Some(1)));
        assert_eq!((at(105.0, Some(1)), at(103.0, Some(1))), (Some(1), Some(0)));
        // One that has the cursor counts at once, however near the last one is.
        let page = in_columns(&[[0.0, 0.0, 100.0, 90.0], [105.0, 0.0, 220.0, 90.0]]);
        let inside = page.column_at(Point { x: 106.0, y: 40.0 }, Some(0));
        assert_eq!(inside, Some(1));
    }

    #[test]
    fn of_columns_on_top_of_each_other_the_smallest_counts() {
        let smallest = |a, b| in_columns(&[a, b]).column_at(Point { x: 92.0, y: 5.0 }, None);
        let large = [0.0, 0.0, 100.0, 100.0];
        assert_eq!(smallest(large, [90.0, 0.0, 95.0, 100.0]), Some(1));
        assert_eq!(smallest([90.0, 0.0, 95.0, 100.0], large), Some(0));
        // Long and flat, but with less area.
        let flat = [0.0, 0.0, 190.0, 10.0];
        assert_eq!(smallest([50.0, 0.0, 150.0, 20.0], flat), Some(1));
    }

    #[test]
    fn the_caret_goes_before_or_after_a_character() {
        let page = layer(&[("ab", 50.0, 20.0, 10.0)]);
        let caret = |page: &TextLayer, x, y| page.caret_at(Point { x, y }, None);
        let at = |x| caret(&page, x, 25.0);
        assert_eq!((at(52.0), at(53.0)), (Some(0), Some(1)));
        assert_eq!((at(57.0), at(58.0)), (Some(1), Some(2)));
        // Text on its side, as in the margin of papers from arXiv, reads upwards.
        let turned = "abcd".chars().zip([92.0, 84.0, 76.0, 68.0]);
        let turned = turned.map(|(c, top)| glyph(c, 10.0, [20.0, top, 28.0, top + 8.0]));
        let turned = of(turned.collect());
        assert_eq!((turned.pieces.len(), whole(&turned)), (1, "abcd".into()));
        assert_eq!(caret(&turned, 27.0, 90.0), Some(1));
        assert_eq!(caret(&turned, 21.0, 86.0), Some(2));
        // A single high letter is not on its side.
        let high = of(vec![glyph('S', 10.0, [50.0, 20.0, 55.0, 32.0])]);
        assert_eq!(caret(&high, 54.0, 30.0), Some(1));
    }

    #[test]
    fn quotes_and_accents_and_the_ends_of_words() {
        let page = layer(&[("We 'say' dogs' it's", 50.0, 20.0, 10.0)]);
        let word = |char| page.text(page.word(char));
        assert_eq!((word(0), word(1)), ("We".into(), "We".into()));
        assert_eq!(
            (word(4), word(6), word(12)),
            ("say".into(), "say".into(), "dogs".into())
        );
        assert_eq!((word(15), word(17)), ("it's".into(), "it's".into()));
        assert_eq!((word(3), word(7)), ("'".into(), "'".into()));
        assert_eq!(layer(&[("'x", 50.0, 20.0, 10.0)]).word(0), 0..1);
        // The accent has become part of the letter, but is still in between.
        let chars = [
            ('c', 50.0),
            ('a', 55.0),
            ('´', 60.5),
            ('e', 60.0),
            ('s', 65.0),
        ];
        let chars = chars.map(|(c, left)| glyph(c, 10.0, [left, 20.0, left + 5.0, 29.0]));
        let page = of(chars.into());
        assert_eq!(
            (page.text(page.word(0)), page.word(4)),
            ("caés".into(), 0..5)
        );
    }

    #[test]
    fn a_line_has_all_its_pieces_and_no_others() {
        let page = layer(&[
            ("Above it\n", 50.0, 20.0, 10.0),
            ("x = y\n", 80.0, 40.0, 10.0),
            ("(1)\n", 180.0, 40.0, 10.0),
            ("Below it\n", 50.0, 60.0, 10.0),
            ("and more\n", 50.0, 72.0, 10.0),
        ]);
        let line = |char| page.text(page.line(char));
        assert_eq!(
            (line(9), line(16)),
            ("x = y (1)".into(), "x = y (1)".into())
        );
        assert_eq!((line(0), line(21)), ("Above it".into(), "Below it".into()));
        assert_eq!(line(page.len() - 2), "and more");
    }

    #[test]
    fn what_is_marked_is_as_high_as_the_line() {
        let page = layer(&[("x", 50.0, 20.0, 10.0), ("i", 55.0, 24.0, 7.0)]);
        let area = page.areas(1..2)[0];
        assert_eq!((area.top, area.bottom), (20.0, 24.0 + 6.3));
        let page = layer(&[("x", 50.0, 20.0, 10.0), ("2", 55.0, 17.0, 7.0)]);
        let area = page.areas(1..2)[0];
        assert_eq!((area.top, area.bottom), (17.0, 29.0));
    }

    #[test]
    fn a_hyphen_divides_only_words_that_go_on_in_the_next_line() {
        let two = |first, second, left, top| {
            whole(&layer(&[
                (first, 50.0, 20.0, 10.0),
                (second, left, top, 10.0),
            ]))
        };
        assert_eq!(two("for x-\n", "form", 50.0, 32.0), "for x-form");
        assert_eq!(two("for xy-\n", "form", 50.0, 32.0), "for xyform");
        assert_eq!(two("for x-\n", "5 on", 50.0, 32.0), "for x- 5 on");
        assert_eq!(two("for 3-\n", "form", 50.0, 32.0), "for 3- form");
        assert_eq!(two("for x-\n", "form", 130.0, 20.0), "for x- form");
        // Only the whole word counts as written with a hyphen elsewhere.
        let page = layer(&[
            ("re-form a uni\u{2}", 50.0, 20.0, 10.0),
            ("form", 50.0, 32.0, 10.0),
        ]);
        assert_eq!(whole(&page), "re-form a uniform");
    }

    /// Lines that all end at 150, and then these.
    fn after_full_lines(parts: &[(&str, f32, f32, f32)]) -> String {
        let mut all = vec![
            ("abcdefghijklmnopqrst\n", 50.0, 20.0, 10.0),
            ("abcdefghijklmnopqrst\n", 50.0, 32.0, 10.0),
            ("abcdefghijklmnopqrst\n", 50.0, 44.0, 10.0),
        ];
        all.extend(parts);
        let page = layer(&all);
        assert_eq!(page.columns[0].edge, 150.0);
        page.text(63..page.len())
    }

    #[test]
    fn a_line_that_ends_early_ends_its_paragraph() {
        // It ends at 120. With a space, a word of 20 would still have gone into it.
        let next = |word| {
            after_full_lines(&[
                ("abcdefghijklmn\n", 50.0, 56.0, 10.0),
                (word, 50.0, 68.0, 10.0),
            ])
        };
        assert_eq!(next("four or more"), "abcdefghijklmn\nfour or more");
        assert_eq!(next("fives or more"), "abcdefghijklmn fives or more");
    }

    #[test]
    fn space_between_lines_divides_paragraphs() {
        let next = |top| {
            after_full_lines(&[
                ("abcdefghijklmnopqrst\n", 50.0, 56.0, 10.0),
                ("next", 50.0, top, 10.0),
            ])
        };
        let ends = |text: String| text.contains('\n');
        assert!(!ends(next(68.0)) && !ends(next(73.5)));
        assert!(ends(next(74.5)));
        // More of it is needed where the lines are further apart.
        let wide = |last: f32| {
            let line = "abcdefghijklmnopqrst\n";
            let mut parts: Vec<_> = (0..4)
                .map(|i| (line, 50.0, 20.0 + 20.0 * i as f32, 10.0))
                .collect();
            parts.push(("next", 50.0, last, 10.0));
            ends(whole(&layer(&parts)))
        };
        assert!(!wide(100.0) && !wide(106.0));
        assert!(wide(108.0));
    }

    #[test]
    fn the_first_line_of_a_paragraph_is_indented() {
        let next = |left, then| {
            let text = after_full_lines(&[
                ("abcdefghijklmnopqrst\n", 50.0, 56.0, 10.0),
                ("abcdefghijklmnopq\n", left, 68.0, 10.0),
                ("abcdefghijklmnopq\n", then, 80.0, 10.0),
            ]);
            text.find('\n')
        };
        assert_eq!(next(65.0, 50.0), Some(20));
        assert_eq!(next(59.0, 50.0), Some(20));
        assert_eq!(next(57.0, 50.0), None, "not far enough");
        assert_eq!(next(65.0, 65.0), None, "all of them are");
        assert_eq!(next(65.0, 58.0), None);
    }

    #[test]
    fn a_paragraph_may_go_on_in_the_next_column() {
        let next = |left: f32| {
            let line = "abcdefghijklmnopqrst\n";
            let page = layer(&[
                (line, 50.0, 60.0, 10.0),
                (line, 50.0, 72.0, 10.0),
                (line, 50.0, 84.0, 10.0),
                ("abcdefghijklmnop\n", left, 60.0, 10.0),
                (line, 170.0, 72.0, 10.0),
                (line, 170.0, 84.0, 10.0),
            ]);
            assert_eq!(page.columns.len(), 2);
            page.text(42..70).contains('\n')
        };
        assert!(!next(170.0) && !next(177.0));
        assert!(next(179.0) && next(190.0));
    }

    #[test]
    fn items_of_a_list_start_a_new_line() {
        let list = |mark: &str| {
            let first = format!("{mark} abcdefghijklmnop");
            let page = layer(&[
                ("(a) abcdefghijklmnop\n", 50.0, 20.0, 10.0),
                ("abcdefghijklmnop\n", 70.0, 32.0, 10.0),
                ("abcdefghijklmnop\n", 70.0, 44.0, 10.0),
                (&first, 50.0, 56.0, 10.0),
            ]);
            whole(&page).contains('\n')
        };
        for mark in ["[2]", "(3)", "4.", "12)", "•", "–", "∗"] {
            assert!(list(mark), "{mark}");
        }
        for mark in ["1995", "and", "3,", "a)"] {
            assert!(!list(mark), "{mark}");
        }
    }

    #[test]
    fn limits_and_fractions_go_on_and_numbers_of_formulas_do_not() {
        // The limits of a sum, or notes under a text.
        let under = |left, top| {
            let page = layer(&[
                ("abcdefghijklmnopqrst\n", 50.0, 8.0, 10.0),
                ("Sum\n", 50.0, 20.0, 10.0),
                ("i=1", left, top, 7.0),
            ]);
            page.text(21..page.len()).contains('\n')
        };
        assert!(!under(52.0, 30.0) && !under(52.0, 33.5));
        assert!(under(52.0, 34.5), "too far below");
        assert!(under(80.0, 30.0), "not below it");
        // A fraction has room to the left of both parts.
        let fraction = |upper: f32, lower: f32| {
            let page = layer(&[
                ("abcdefghijklmnopqrst\n", 50.0, 20.0, 10.0),
                ("x+y\n", upper, 40.0, 10.0),
                ("z\n", lower, 52.0, 10.0),
            ]);
            page.text(21..page.len())
        };
        assert_eq!(fraction(90.0, 95.0), "x+y z");
        assert_eq!(fraction(71.0, 72.0), "x+y z");
        assert_eq!(fraction(50.0, 50.0), "x+y\nz");
        assert_eq!(fraction(65.0, 65.0), "x+y\nz", "not far enough in");
        let page = layer(&[
            ("abcdefghijklmnopqrst\n", 50.0, 20.0, 10.0),
            ("x = abcdefg\n", 60.0, 32.0, 10.0),
            ("(1)\n", 136.0, 32.0, 10.0),
            ("abcdefghijklmnopqrst\n", 50.0, 44.0, 10.0),
        ]);
        assert_eq!(
            page.text(21..page.len()),
            "x = abcdefg (1)\nabcdefghijklmnopqrst"
        );
    }

    #[test]
    fn spaces_are_seen_where_none_is_written() {
        let apart = |gap: f32, extra: &[(char, f32)]| {
            let mut chars = vec![glyph('e', 10.0, [50.0, 20.0, 55.0, 29.0])];
            for (value, width) in extra {
                chars.push(glyph(*value, 10.0, [50.5, 20.0, 50.5 + width, 29.0]));
            }
            chars.push(glyph('x', 10.0, [55.0 + gap, 20.0, 60.0 + gap, 29.0]));
            whole(&of(chars))
        };
        assert_eq!(
            (apart(2.0, &[]), apart(3.0, &[])),
            ("ex".into(), "e x".into())
        );
        // The backend puts a space beside an accent. It only counts if there is room.
        let accent = [('´', 4.0), (' ', 0.0)];
        assert_eq!(apart(0.0, &accent), "éx");
        assert_eq!(apart(1.4, &accent), "éx");
        assert_eq!(apart(1.6, &accent), "é x");
    }

    #[test]
    fn hyphens_and_spaces_as_they_are_searched() {
        let form = |typed| Query::new(typed).0;
        assert_eq!(form("a-b"), "ab");
        assert_eq!(form("a-1"), "a-1");
        assert_eq!(form("1-a"), "1-a");
        assert_eq!(form("a--b"), "a--b");
        assert_eq!(form("a  \n b"), "a b");
        assert_eq!((form("a-"), form("-")), ("a".into(), "-".into()));
        assert_eq!(layer(&[("abc-", 50.0, 20.0, 10.0)]).searchable(), "abc-");
    }

    #[test]
    fn the_body_of_a_line_leaves_out_what_is_much_smaller() {
        let body = |sizes: &[f32]| {
            let chars = sizes.iter().enumerate().map(|(i, size)| {
                let left = 50.0 + 5.0 * i as f32;
                // The smaller, the higher.
                glyph(
                    'x',
                    *size,
                    [left, 10.0 + size, left + 5.0, 10.0 + 2.0 * size],
                )
            });
            let chars: Vec<Char> = chars.collect();
            let pieces = pieces(&chars);
            assert_eq!(pieces.len(), 1);
            (pieces[0].body.top, pieces[0].size)
        };
        assert_eq!(body(&[10.0, 7.0]), (20.0, 10.0));
        assert_eq!(body(&[10.0, 8.4]), (20.0, 10.0));
        assert_eq!(body(&[10.0, 8.6]), (18.6, 10.0));
        // It began with the smaller ones.
        assert_eq!(body(&[7.0, 10.0]), (20.0, 10.0));
        assert_eq!(body(&[8.6, 10.0]), (18.6, 10.0));
    }

    #[test]
    fn a_character_goes_on_with_a_line_or_does_not() {
        let line = |size: f32, left: f32, top: f32| Piece {
            chars: 0..1,
            bounds: rect([left, top, 90.0, 29.0]),
            body: rect([left, 20.0, 90.0, 29.0]),
            size,
            column: 0,
        };
        let on = |piece: &Piece, size: f32, left: f32, top: f32| {
            let last = rect([85.0, 20.0, 90.0, 29.0]);
            let c = glyph('x', size, [left, top, left + size / 2.0, top + 0.9 * size]);
            belongs(piece, &last, &c, size)
        };
        let piece = line(10.0, 50.0, 20.0);
        // Beside it, then lower and lower, and further back.
        assert!(on(&piece, 10.0, 109.0, 20.0) && !on(&piece, 10.0, 111.0, 20.0));
        assert!(on(&piece, 10.0, 90.0, 25.0) && !on(&piece, 10.0, 90.0, 26.0));
        assert!(on(&piece, 10.0, 76.0, 20.0) && !on(&piece, 10.0, 74.0, 20.0));
        // Scripts may be lower and further back, but not before the line.
        assert!(on(&piece, 7.0, 90.0, 27.3) && !on(&piece, 7.0, 90.0, 27.7));
        assert!(on(&piece, 7.0, 49.5, 27.0) && !on(&piece, 7.0, 48.5, 27.0));
        assert!(on(&piece, 8.4, 90.0, 26.5) && !on(&piece, 8.6, 90.0, 26.5));
        let long = line(10.0, 10.0, 20.0);
        assert!(on(&long, 7.0, 31.0, 27.0) && !on(&long, 7.0, 29.0, 27.0));
        // They count from everything that is drawn: here is one above another.
        assert!(on(&line(10.0, 50.0, 14.0), 7.0, 90.0, 11.0));
        assert!(!on(&piece, 7.0, 90.0, 11.0));
        // The larger one says how wide a space may be.
        let small = line(7.0, 50.0, 20.0);
        assert!(on(&small, 10.0, 109.0, 20.0) && !on(&small, 7.0, 105.0, 20.0));
    }

    #[test]
    fn text_on_its_side_goes_on_upwards() {
        let on = |last: [f32; 4], next: [f32; 4]| {
            let last = rect(last);
            let piece = Piece {
                chars: 0..1,
                bounds: last,
                body: last,
                size: 10.0,
                column: 0,
            };
            belongs(&piece, &last, &glyph('x', 10.0, next), 10.0)
        };
        let last = [20.0, 92.0, 28.0, 100.0];
        assert!(on(last, [20.0, 84.0, 28.0, 92.0]));
        // Further to the side, and further up.
        assert!(on(last, [21.5, 84.0, 29.5, 92.0]) && !on(last, [21.7, 84.0, 29.7, 92.0]));
        assert!(on(last, [20.0, 78.5, 28.0, 86.5]) && !on(last, [20.0, 77.5, 28.0, 85.5]));
        assert!(!on(last, [20.0, 84.0, 40.0, 92.0]), "much wider");
        // Two wide lines close above each other are not on their side.
        let wide = [20.0, 92.0, 60.0, 100.0];
        assert!(on(wide, [20.0, 86.0, 60.0, 94.0]) && !on(wide, [20.0, 88.0, 60.0, 96.0]));
    }

    #[test]
    fn columns_are_put_together_from_what_is_below_or_beside() {
        let together = |left, top| {
            let page = layer(&[("abcdefghij", 50.0, 100.0, 10.0), ("klm", left, top, 10.0)]);
            page.columns.len() == 1
        };
        assert!(together(60.0, 112.0) && together(200.0, 100.0));
        assert!(!together(200.0, 112.0), "neither below nor beside");
        assert!(together(98.0, 112.0) && !together(101.0, 112.0));
        // It may go up a little, as an upper limit does.
        assert!(together(60.0, 77.0) && !together(60.0, 75.0));
    }

    #[test]
    fn the_usual_space_and_end_of_the_lines_of_a_column() {
        let column = |tops: &[f32]| {
            let lines: Vec<_> = tops.iter().map(|top| ("abcd", 50.0, *top, 10.0)).collect();
            let page = layer(&lines);
            assert_eq!(page.columns.len(), 1);
            page.columns[0].space
        };
        assert_eq!(column(&[20.0, 32.0, 44.0, 74.0]), 3.0);
        assert_eq!(column(&[20.0, 50.0, 62.0, 74.0, 86.0, 98.0]), 3.0);
        assert_eq!(column(&[20.0, 29.5, 39.0]), 0.5, "set very tight");
        assert_eq!(column(&[20.0, 30.0, 41.0, 53.0, 66.0, 80.0]), 3.0);
        assert_eq!(column(&[20.0]), 0.0);

        let end = |ends: &[f32]| {
            let pieces = ends.iter().map(|right| Piece {
                chars: 0..1,
                bounds: rect([0.0, 0.0, *right, 10.0]),
                body: rect([0.0, 0.0, *right, 10.0]),
                size: 10.0,
                column: 0,
            });
            let pieces: Vec<Piece> = pieces.collect();
            edge(&pieces.iter().collect::<Vec<_>>())
        };
        assert_eq!(end(&[]), None);
        assert_eq!(end(&[100.0, 180.0, 100.0, 70.0, 100.0, 190.0]), Some(100.0));
        // Two are not enough, and neither are three a little apart: the longer ones count.
        assert_eq!(end(&[10.0, 10.0, 30.0, 40.0, 50.0]), Some(40.0));
        assert_eq!(end(&[10.0, 11.5, 13.0, 40.0]), Some(40.0));
        assert_eq!(end(&[60.0, 70.0]), Some(70.0));
    }
}
