//! The rows of a page, as they are needed to tell where a statement ends: whole lines with
//! their fonts, divided into the columns of the page, without its header and footer.

use frakreader_model::{Rect, Size};

use crate::fonts::{is_bold, is_italic, is_small_caps};
use crate::glyphs::DIVIDED;
use crate::index::names::is_formula_name;
use crate::lines::{union, without_subset_prefix};
use crate::text::TextLayer;

/// Smaller than this, in sizes of the text around it, a sign is above or below a line.
const SCRIPT: f32 = 0.8;
/// The spaces beside the number of a formula, and between cells of a table, are wider than
/// this many sizes of the font.
const CELL: f32 = 0.9;
/// Signs that are higher than this many sizes of the font are made for what stands between
/// them.
const TALL: f32 = 1.5;
/// Words that are part of formulas.
pub const OPERATORS: [&str; 24] = [
    "exp", "log", "ln", "lim", "limsup", "liminf", "sup", "inf", "max", "min", "sin", "cos", "tan",
    "arg", "det", "dim", "ker", "deg", "diam", "Var", "Cov", "tr", "sgn", "mod",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Roman,
    Italic,
    Bold,
    Caps,
    /// Letters and signs of formulas.
    Math,
    /// A space.
    None,
}

impl Style {
    pub fn of(font: &str) -> Self {
        let font = without_subset_prefix(font);
        let upper = font.to_ascii_uppercase();
        let starts = |names: &[&str]| names.iter().any(|name| upper.starts_with(name));
        let maths = [
            "CMMI",
            "CMSY",
            "CMEX",
            "CMBSY",
            "MSAM",
            "MSBM",
            "EUFM",
            "EUSM",
            "EURM",
            "EUEX",
            "EUFB",
            "EURB",
            "EUSB",
            "RSFS",
            "TXSY",
            "TXMI",
            "TXEX",
            "PXSY",
            "PXMI",
            "PXEX",
            "LMMATH",
            "LCIRCLE",
            "LINE10",
            "WASY",
            "STMARY",
            "BBM",
            "DSROM",
            "STANDARDSYM",
        ];
        if starts(&maths) || upper.contains("MATH") || upper.contains("SYMBOL") {
            Self::Math
        } else if is_bold(font) {
            Self::Bold
        } else if is_small_caps(font) {
            Self::Caps
        } else if is_italic(font) {
            Self::Italic
        } else {
            Self::Roman
        }
    }
}

/// How many letters of words are set in which style. Single letters are more often maths.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Letters {
    pub roman: usize,
    pub italic: usize,
    /// Bold or small capitals.
    pub strong: usize,
}

impl Letters {
    pub fn all(self) -> usize {
        self.roman + self.italic + self.strong
    }
}

/// A line of text, or of a formula with what stands above and below its signs.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Everything that is drawn.
    pub bounds: Rect,
    /// Only the characters of ordinary size.
    pub body: Rect,
    pub size: f32,
    /// What it says, with the style of each letter. One space at most between words.
    pub text: Vec<(char, Style)>,
    /// The number of each of them in the [`TextLayer`]. A space has that of the sign after it.
    pub at: Vec<u32>,
    pub letters: Letters,
    /// Where the parts with wide spaces between them begin and end.
    pub cells: Vec<(f32, f32)>,
    /// The number of a formula, at one end of the row.
    pub number: Option<String>,
    /// It starts with a small raised sign, as a footnote does.
    pub raised: bool,
    /// It is a formula set apart from the text, or part of one.
    pub display: bool,
    /// Its last word goes on in the next row.
    pub divided: bool,
}

impl Row {
    pub fn string(&self) -> String {
        self.text.iter().map(|(c, _)| c).collect()
    }

    /// The share of its signs that belong to words.
    pub fn wordy(&self) -> f32 {
        let number = self.number.as_ref().map_or(0, |n| n.chars().count());
        let ink = self.text.iter().filter(|(c, _)| *c != ' ').count();
        self.letters.all() as f32 / ink.saturating_sub(number).max(1) as f32
    }

    pub fn middle(&self) -> f32 {
        (self.body.top + self.body.bottom) / 2.0
    }
}

/// Rows below each other. A page has one of these, or three if it has two columns: what
/// goes over both, and each of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    /// Where its text begins and ends.
    pub bounds: Rect,
    pub rows: Vec<Row>,
    /// The number of rows before the footnotes.
    pub notes: usize,
    /// Where most lines end. Some may go too far.
    pub edge: f32,
}

impl Column {
    /// Tells formulas on rows of their own from text.
    fn find_displays(&mut self, em: f32, space: f32) {
        for index in 0..self.rows.len() {
            let row = &self.rows[index];
            let inset = row.bounds.left - self.bounds.left;
            let free = self.edge - row.bounds.right;
            let wordy = row.wordy();
            // The last signs of a paragraph, after a line that is full.
            let goes_on = index.checked_sub(1).is_some_and(|before| {
                let before = &self.rows[before];
                !before.display
                    && self.edge - before.bounds.right < 2.0 * em
                    && row.body.top - before.body.bottom < space + 0.4 * em
            });
            let display = if row.number.is_some() {
                wordy < 0.8
            } else if inset > 1.2 * em && wordy < 0.5 {
                inset > 2.5 * em || free > 2.5 * em
            } else if inset > 4.0 * em && free > 4.0 * em {
                wordy < 0.7
            } else {
                wordy < 0.1 && !goes_on
            };
            self.rows[index].display = display;
        }
    }
}

/// Where most rows end.
fn usual_end(rows: &[Row]) -> Option<f32> {
    let ends = || rows.iter().map(|row| row.bounds.right);
    let together = |end: f32| ends().filter(|e| (e - end).abs() < 1.5).count();
    let common = ends().max_by_key(|end| together(*end))?;
    (together(common) >= 3).then_some(common)
}

/// A page, ready to be asked where something ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub page: Rect,
    /// The size of most of its text.
    pub em: f32,
    /// Most of its words are in italics, so that they say nothing.
    pub italic: bool,
    /// It is a scan with hidden text, of which fonts and sizes say little.
    pub scan: bool,
    /// The usual space between two lines of a paragraph.
    pub space: f32,
    /// One, or three: over both columns, the left one and the right one.
    pub columns: Vec<Column>,
    /// The lower end of the running head that was left out, or 0.
    pub head: f32,
}

/// One part of a line, as [`TextLayer`] gives it.
struct Part {
    bounds: Rect,
    body: Rect,
    size: f32,
    signs: Vec<Sign>,
}

#[derive(Clone, Copy)]
struct Sign {
    /// Its number in the [`TextLayer`].
    index: u32,
    value: char,
    style: Style,
    size: f32,
    bounds: Rect,
}

fn height(r: &Rect) -> f32 {
    r.bottom - r.top
}

/// The share of the lower one's height at which both are.
fn beside(a: &Rect, b: &Rect) -> f32 {
    (a.bottom.min(b.bottom) - a.top.max(b.top)) / height(a).min(height(b)).max(0.1)
}

impl Layout {
    pub fn new(layer: &TextLayer, page: Size) -> Self {
        Self::with_size(layer, page, None)
    }

    /// The same, if the size of the text in the rest of the document is known. A page with
    /// long footnotes or entries of a bibliography may have more letters of another size.
    pub fn with_size(layer: &TextLayer, page: Size, usual: Option<f32>) -> Self {
        let page = Rect {
            left: 0.0,
            top: 0.0,
            right: page.width,
            bottom: page.height,
        };
        let styles: Vec<Style> = layer.page().fonts.iter().map(|f| Style::of(f)).collect();
        let parts = layer.parts().filter_map(|(range, bounds)| {
            let signs = layer.ink(range).map(|(index, c)| Sign {
                index: index as u32,
                value: c.value,
                style: styles
                    .get(usize::from(c.font))
                    .copied()
                    .unwrap_or(Style::Roman),
                size: c.size.max(1.0),
                bounds: c.bounds,
            });
            let signs: Vec<Sign> = signs.collect();
            // Text turned on its side, as in the margin of papers from arXiv: each letter is
            // above the one before it.
            let above = |pair: &[Sign]| {
                let (a, b) = (&pair[0].bounds, &pair[1].bounds);
                let shared = a.right.min(b.right) - a.left.max(b.left);
                b.bottom < a.bottom - 0.2 * pair[0].size
                    && shared > 0.6 * (a.right - a.left).min(b.right - b.left)
            };
            let turned = signs.len() > 3 && height(&bounds) > 3.0 * (bounds.right - bounds.left)
                || signs.len() > 1 && signs.windows(2).all(above);
            let size = signs.iter().map(|s| s.size).fold(0.0, f32::max);
            let large = || signs.iter().filter(|s| s.size > SCRIPT * size);
            // Brackets around a matrix reach into the lines above and below.
            let usual = large().filter(|s| height(&s.bounds) < TALL * s.size);
            let body = usual.map(|s| s.bounds).reduce(union);
            let body = body.or_else(|| large().map(|s| s.bounds).reduce(union))?;
            (!turned).then_some(Part {
                bounds,
                body,
                size,
                signs,
            })
        });
        let mut parts: Vec<Part> = parts.collect();
        drop_page_number(&mut parts, page);
        let em = usual_size(&parts, usual);
        let whole = rows(parts.iter().collect(), em);
        let (top, bottom) = without_edges(&whole, page, em.max(usual.unwrap_or(em)));
        parts.retain(|part| {
            let middle = (part.body.top + part.body.bottom) / 2.0;
            middle > top && middle < bottom
        });

        let columns: Vec<Vec<&Part>> = match gutter(&parts) {
            None => vec![parts.iter().collect()],
            Some(x) => {
                let mut columns = vec![Vec::new(), Vec::new(), Vec::new()];
                for part in &parts {
                    let column = if part.bounds.right <= x + 1.0 {
                        1
                    } else if part.bounds.left >= x - 1.0 {
                        2
                    } else {
                        0
                    };
                    columns[column].push(part);
                }
                columns
            }
        };
        let columns = columns.into_iter().map(|parts| {
            let rows = rows(parts, em);
            let bounds = rows.iter().map(|r| r.bounds).reduce(union);
            let bounds = bounds.unwrap_or_default();
            Column {
                bounds,
                edge: usual_end(&rows).unwrap_or(bounds.right),
                rows,
                notes: 0,
            }
        });
        let mut layout = Self {
            page,
            em,
            italic: false,
            scan: is_scan(layer),
            space: 0.0,
            columns: columns.collect(),
            head: top.max(0.0),
        };
        let rows = || layout.columns.iter().flat_map(|column| &column.rows);
        let (roman, italic) = rows().fold((0, 0), |(roman, italic), row| {
            (roman + row.letters.roman, italic + row.letters.italic)
        });
        layout.italic = italic > 3 * roman;
        layout.space = layout.usual_space();
        for column in &mut layout.columns {
            find_numbers(column);
            column.notes = first_note(&column.rows, layout.em);
            column.find_displays(layout.em, layout.space);
        }
        layout
    }

    /// The rows as text, to look at: column, top, bottom, left, right, size, what it was
    /// taken for, and what it says.
    pub fn describe(&self) -> String {
        let mut text = format!("text {:.1}, space {:.1}\n", self.em, self.space);
        for (number, column) in self.columns.iter().enumerate() {
            for (index, row) in column.rows.iter().enumerate() {
                let kind = if index >= column.notes {
                    "note"
                } else if row.display {
                    "formula"
                } else {
                    "text"
                };
                let Rect { left, right, .. } = row.bounds;
                text += &format!(
                    "{number} {:6.1} {:6.1} {left:6.1} {right:6.1} {:4.1} {kind:8}{}\n",
                    row.body.top,
                    row.body.bottom,
                    row.size,
                    row.string(),
                );
            }
        }
        text
    }

    /// Every row with its column, its place and what it says.
    pub fn texts(&self) -> impl Iterator<Item = (usize, Rect, String)> {
        let columns = self.columns.iter().enumerate();
        columns.flat_map(|(number, column)| {
            let rows = column.rows.iter();
            rows.map(move |row| (number, row.bounds, row.string()))
        })
    }

    /// The space between lines of one paragraph: after a line that is full, and before one
    /// that starts at the edge.
    fn usual_space(&self) -> f32 {
        let spaces = self.columns.iter().flat_map(|column| {
            let pairs = column.rows.windows(2).filter(|pair| {
                column.edge - pair[0].bounds.right < self.em
                    && pair[1].bounds.left - column.bounds.left < self.em
                    && pair.iter().all(|row| row.wordy() > 0.5)
            });
            pairs.map(|pair| pair[1].body.top - pair[0].body.bottom)
        });
        let mut spaces: Vec<f32> = spaces.filter(|space| *space < self.em).collect();
        spaces.sort_by(f32::total_cmp);
        let middle = spaces.get(spaces.len() / 2).copied();
        middle.unwrap_or(0.25 * self.em).max(0.0)
    }
}

/// Whether the text was read from a picture: one font in many sizes.
fn is_scan(layer: &TextLayer) -> bool {
    let mut sizes: Vec<i32> = Vec::new();
    for c in &layer.page().chars {
        let size = (c.size * 2.0).round() as i32;
        if c.value.is_alphabetic() && !sizes.contains(&size) {
            sizes.push(size);
            if sizes.len() > 7 {
                break;
            }
        }
    }
    // Fonts made of pictures have no names, so that they cannot be told apart.
    let fonts = &layer.page().fonts;
    sizes.len() > 7 && fonts.len() < 3 && !fonts.iter().any(String::is_empty)
}

/// The size in which most letters are set, or the one that is usual in the document, if there
/// are enough of those.
fn usual_size(parts: &[Part], usual: Option<f32>) -> f32 {
    let signs = parts.iter().flat_map(|part| &part.signs);
    let mut sizes: Vec<f32> = signs
        .filter(|s| s.style != Style::Math && s.value.is_alphabetic())
        .map(|s| s.size)
        .collect();
    sizes.sort_by(f32::total_cmp);
    // Sizes of one font differ in the last digits, and by more on a scan.
    let near = |size: f32| {
        let from = sizes.partition_point(|s| *s < size - 0.2);
        sizes.partition_point(|s| *s <= size + 0.2) - from
    };
    if let Some(usual) = usual.filter(|usual| near(*usual) * 5 > sizes.len()) {
        return usual;
    }
    let mut best = (0, 10.0);
    for (i, size) in sizes.iter().enumerate() {
        if i == 0 || *size != sizes[i - 1] {
            let count = near(*size);
            if count > best.0 {
                best = (count, *size);
            }
        }
    }
    best.1
}

/// The space between two columns, if the page has them: hardly anything goes over it, and
/// there are several lines on its left.
fn gutter(parts: &[Part]) -> Option<f32> {
    let block = parts.iter().map(|part| part.bounds).reduce(union)?;
    let width = block.right - block.left;
    let long = |part: &&Part| part.bounds.right - part.bounds.left > 0.2 * width;
    let mut best: Option<(usize, f32, f32)> = None;
    let steps = 60;
    for step in 0..=steps {
        let x = block.left + width * (0.35 + 0.3 * step as f32 / steps as f32);
        let across = |part: &&Part| part.bounds.left < x - 2.0 && part.bounds.right > x + 2.0;
        let over = parts.iter().filter(across).count();
        let left = parts
            .iter()
            .filter(long)
            .filter(|p| p.bounds.right <= x + 2.0);
        let right = parts
            .iter()
            .filter(long)
            .filter(|p| p.bounds.left >= x - 2.0);
        let (left, right) = (left.count(), right.count());
        if left < 5 || right < 1 || over * 3 > left {
            continue;
        }
        match &mut best {
            Some((least, _, to)) if *least == over => *to = x,
            Some((least, ..)) if *least < over => {}
            _ => best = Some((over, x, x)),
        }
    }
    best.map(|(_, from, to)| (from + to) / 2.0)
}

/// Puts parts of lines that are beside each other together, from top to bottom.
fn rows(mut parts: Vec<&Part>, em: f32) -> Vec<Row> {
    parts.sort_by(|a, b| a.body.top.total_cmp(&b.body.top));
    let mut groups: Vec<(Rect, Vec<&Part>)> = Vec::new();
    // First whole lines, and then the small signs between them.
    let is_word = |s: &Sign| s.style != Style::Math && s.value.is_alphabetic();
    let is_small = |part: &&Part| {
        let letters = part.signs.iter().filter(|s| is_word(s)).count();
        // "TABLE I" stands for itself.
        part.size < SCRIPT * em && part.signs.len() < 12 && letters < 5
    };
    let (small, large): (Vec<_>, Vec<_>) = parts.into_iter().partition(is_small);
    for part in large {
        let recent = groups.iter_mut().rev().take(4);
        let best = recent
            .map(|group| (beside(&group.0, &part.body), group))
            .max_by(|(a, _), (b, _)| a.total_cmp(b));
        match best {
            Some((share, group)) if share > 0.5 => {
                group.0 = union(group.0, part.body);
                group.1.push(part);
            }
            _ => groups.push((part.body, vec![part])),
        }
    }
    let is_formula = |group: &[&Part]| {
        let signs = || group.iter().flat_map(|part| &part.signs);
        let maths = signs().filter(|s| s.style == Style::Math || !s.value.is_alphabetic());
        maths.count() * 2 > signs().count()
    };
    // The parts of a fraction stand a little higher and lower.
    let mut joined: Vec<(Rect, Vec<&Part>)> = Vec::new();
    for (bounds, group) in groups {
        match joined.last_mut() {
            Some((last, parts))
                if beside(last, &bounds) > 0.1 && (is_formula(parts) || is_formula(&group)) =>
            {
                *last = union(*last, bounds);
                parts.extend(group);
            }
            _ => joined.push((bounds, group)),
        }
    }
    for part in small {
        let distance =
            |bounds: &Rect| (bounds.top - part.bounds.bottom).max(part.bounds.top - bounds.bottom);
        let nearest = joined
            .iter_mut()
            .map(|group| (distance(&group.0), group))
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        // "514." below an entry in small print is a line of its own.
        let is_line = |(own, parts): &(Rect, Vec<&Part>)| {
            let size = parts.iter().map(|part| part.size).fold(0.0, f32::max);
            part.size > 0.95 * size && beside(own, &part.body) < 0.1
        };
        match nearest {
            Some((distance, group)) if distance < 0.5 * em && !is_line(group) => {
                group.1.push(part);
            }
            _ => joined.push((part.body, vec![part])),
        }
    }
    let mut rows: Vec<Row> = joined
        .into_iter()
        .filter_map(|(_, parts)| row(parts))
        .collect();
    rows.sort_by(|a, b| a.middle().total_cmp(&b.middle()));
    rows
}

fn row(mut parts: Vec<&Part>) -> Option<Row> {
    parts.sort_by(|a, b| a.bounds.left.total_cmp(&b.bounds.left));
    let size = parts.iter().map(|part| part.size).fold(0.0, f32::max);
    let bounds = parts.iter().map(|part| part.bounds).reduce(union)?;
    let large = parts.iter().filter(|part| part.size > SCRIPT * size);
    let body = large.map(|part| part.body).reduce(union)?;
    let mut text: Vec<(char, Style)> = Vec::new();
    let mut at: Vec<u32> = Vec::new();
    let mut end: Option<f32> = None;
    let mut cells: Vec<(f32, f32)> = Vec::new();
    for sign in parts.iter().flat_map(|part| &part.signs) {
        let Rect { left, right, .. } = sign.bounds;
        if end.is_some_and(|end| left - end > 0.18 * size) {
            text.push((' ', Style::None));
            at.push(sign.index);
        }
        end = Some(end.map_or(right, |end| end.max(right)));
        match cells.last_mut() {
            Some((_, to)) if left - *to < CELL * size => *to = to.max(right),
            _ => cells.push((left, right)),
        }
        if !sign.value.is_control() {
            text.push((sign.value, sign.style));
            at.push(sign.index);
        }
    }
    let first = parts.first()?.signs.first()?;
    let divided = parts.last()?.signs.last()?.value == DIVIDED;
    let raised = first.size < SCRIPT * size && first.bounds.top < body.top + 0.25 * size
        || matches!(first.value, '*' | '∗' | '†' | '‡');
    Some(Row {
        bounds,
        body,
        size,
        letters: letters(&text),
        text,
        at,
        cells,
        number: None,
        raised,
        display: false,
        divided,
    })
}

fn letters(text: &[(char, Style)]) -> Letters {
    let mut letters = Letters::default();
    let in_word = |(c, style): &(char, Style)| c.is_alphabetic() && *style != Style::Math;
    for word in text.split(|sign| !in_word(sign)).filter(|w| w.len() > 1) {
        for (_, style) in word {
            if OPERATORS
                .iter()
                .any(|o| o.chars().eq(word.iter().map(|w| w.0)))
            {
                break;
            }
            match style {
                Style::Italic => letters.italic += 1,
                Style::Bold | Style::Caps => letters.strong += 1,
                _ => letters.roman += 1,
            }
        }
    }
    letters
}

/// The letters of a row without the first so many signs.
pub fn letters_after(row: &Row, signs: usize) -> Letters {
    letters(row.text.get(signs..).unwrap_or_default())
}

/// Finds the numbers of formulas, "(3.1)", at the right or the left edge of the column. One
/// that found no space beside its formula stands below it, and is made part of that row.
fn find_numbers(column: &mut Column) {
    let (left, edges) = (column.bounds.left, [column.edge, column.bounds.right]);
    let at_edge = |right: f32, by: f32| edges.iter().any(|edge| (edge - right).abs() < by);
    let mut rows: Vec<Row> = Vec::with_capacity(column.rows.len());
    for mut row in std::mem::take(&mut column.rows) {
        let text = row.string();
        if let [only] = row.cells.as_slice()
            && is_number(&text)
            && (at_edge(only.1, row.size) || only.0 - left < row.size)
        {
            if let Some(formula) = rows.last_mut()
                && formula.number.is_none()
                && formula.wordy() < 0.4
                && row.body.top - formula.bounds.bottom < row.size
            {
                formula.number = Some(text);
                formula.bounds = union(formula.bounds, row.bounds);
                formula.body = union(formula.body, row.body);
                continue;
            }
            row.number = Some(text);
        } else if let [first, .., last] = row.cells.as_slice() {
            let words: Vec<&str> = text.split(' ').collect();
            let from = row.cells[1].0;
            if let Some(word) = words.last().filter(|word| is_number(word))
                && at_edge(last.1, 1.5 * row.size)
                && last.1 - last.0 < word.chars().count() as f32 * row.size
            {
                row.number = Some((*word).to_owned());
            } else if let Some(word) = words.first().filter(|word| is_number(word))
                && first.0 - left < 5.0 * row.size
                && from - first.1 > row.size
                && row.letters.all() * 2 < text.len()
            {
                row.number = Some((*word).to_owned());
            } else {
                row.number = name_of(&row, &words, left, at_edge(last.1, 0.5 * row.size));
            }
        }
        rows.push(row);
    }
    column.rows = rows;
}

/// "(SDE)" at one end of a row, where others have the number of the formula. As such words are
/// in sentences as well, the rest must be a formula and nothing else.
fn name_of(row: &Row, words: &[&str], left: f32, at_edge: bool) -> Option<String> {
    let is_name = |word: &str| {
        let inner = word.strip_prefix('(').and_then(|w| w.strip_suffix(')'));
        inner.is_some_and(is_formula_name)
    };
    let width = |cell: (f32, f32)| cell.1 - cell.0;
    let alone =
        |cell: (f32, f32), word: &str| width(cell) < (word.chars().count() + 1) as f32 * row.size;
    let formula = |word: &str| {
        let own = letters(&word.chars().map(|c| (c, Style::Roman)).collect::<Vec<_>>());
        let ink = row.text.iter().filter(|(c, _)| *c != ' ').count();
        let rest = ink.saturating_sub(word.chars().count());
        (row.letters.all().saturating_sub(own.all())) as f32 <= 0.4 * rest as f32 && rest > 2
    };
    let (first, last) = (*row.cells.first()?, *row.cells.last()?);
    let word = words
        .last()
        .filter(|word| at_edge && is_name(word) && alone(last, word) && formula(word));
    let word = word.or_else(|| {
        words.first().filter(|word| {
            first.0 - left < row.size && is_name(word) && alone(first, word) && formula(word)
        })
    });
    word.map(|word| (*word).to_owned())
}

/// "(3)", "(2.1a)", "(A.4)" or "(∗)".
fn is_number(word: &str) -> bool {
    let Some(inner) = word.strip_prefix('(').and_then(|w| w.strip_suffix(')')) else {
        return false;
    };
    let length = inner.chars().count();
    let known = |c: char| c.is_ascii_alphanumeric() || ".:-–′'*∗†‡".contains(c);
    let digit = inner.contains(|c: char| c.is_ascii_digit() || "*∗†‡".contains(c));
    (1..=9).contains(&length) && inner.chars().all(known) && (digit || length == 1)
}

/// Removes the number of the page where it stands alone, above or below everything else. It
/// may be close to the text.
fn drop_page_number(parts: &mut Vec<Part>, page: Rect) {
    let alone = |part: &Part| {
        let digit = |s: &Sign| s.value.is_ascii_digit() || "ivxl".contains(s.value);
        (1..5).contains(&part.signs.len()) && part.signs.iter().all(digit)
    };
    let full = height(&page);
    let middle = |part: &Part| (part.body.top + part.body.bottom) / 2.0;
    let order = |a: &(usize, &Part), b: &(usize, &Part)| middle(a.1).total_cmp(&middle(b.1));
    let lowest = parts.iter().enumerate().max_by(order);
    if let Some((index, part)) = lowest
        && alone(part)
        && part.body.top > 0.75 * full
        && parts
            .iter()
            .enumerate()
            .all(|(i, p)| i == index || p.body.bottom <= part.body.top + 1.0)
    {
        parts.remove(index);
    }
}

/// Between which heights the text of the page stands, without the lines above and below it
/// that say which page this is.
fn without_edges(rows: &[Row], page: Rect, em: f32) -> (f32, f32) {
    let (mut top, mut bottom) = (f32::NEG_INFINITY, f32::INFINITY);
    let has_page_number = |row: &Row| {
        let text = row.string();
        let number = |word: Option<&str>| {
            word.is_some_and(|w| w.len() < 5 && w.chars().all(|c| c.is_ascii_digit()))
        };
        number(text.split(' ').next()) || number(text.split(' ').next_back())
    };
    let full = height(&page);
    let far = |a: &Row, b: &Row| b.body.top - a.body.bottom > 0.8 * a.size.max(b.size);
    // Wide margins put it lower. Then its letters have to say what it is.
    let is_head = |row: &Row, next: &Row| {
        let letters = row.text.iter();
        let letters = letters.filter(|(c, style)| c.is_alphabetic() && *style != Style::Math);
        let small = letters.clone().filter(|(c, _)| c.is_lowercase()).count();
        let all = letters.count();
        row.size < 0.9 * next.size || all > 3 && small * 10 < all
    };
    if let [first, second, ..] = rows
        && far(first, second)
        && {
            let (bottom, usual) = (first.body.bottom, second.size.max(10.0));
            let (numbered, larger) = (has_page_number(first), first.size / usual);
            (numbered && bottom < 0.12 * full || bottom < 0.07 * full) && larger <= 1.05
                || numbered && bottom < 0.16 * full && larger <= 1.15 && is_head(first, second)
        }
        // "3 Results" starts with a number too, but is no smaller than the text of the paper.
        && (first.size < 0.95 * em && !super::headings::is_bibliography(first)
            || !first.text.iter().any(|(_, style)| *style == Style::Bold))
    {
        top = first.body.bottom;
    }
    if let [.., before, last] = rows
        && last.body.top > 0.86 * full
        && far(before, last)
        && has_page_number(last)
        && last.string().chars().count() < 90
    {
        bottom = last.body.top;
    }
    (top, bottom)
}

/// The number of the first row that belongs to a footnote: smaller than the text, with a
/// raised sign in front, and nothing but small rows after it.
fn first_note(rows: &[Row], em: f32) -> usize {
    let small = rows.iter().rev().take_while(|row| row.size < 0.95 * em);
    let from = rows.len() - small.count();
    let first = rows[from..].iter().position(|row| row.raised);
    first.map_or(rows.len(), |first| from + first)
}
