//! What to show for a target: a theorem from its heading to the end of the statement, a
//! formula with its number, an entry of the bibliography, a figure with its caption.
//!
//! Works from how the text is set alone. Links help where they are there: nothing goes on
//! past the target of another one. Where the end is in doubt, a little too much is shown.

pub(crate) mod headings;
pub(crate) mod rows;

use frakreader_model::{Point, Rect};

use headings::{Caption, caption, entry, is_item, is_proof, result, section, starts_list};
pub use rows::Layout;
use rows::{Column, Row};

use crate::lines::union;

/// How far below a target its text may begin, in sizes of the text.
const BELOW: f32 = 6.0;
/// Rows of the text shown below the title of a section.
const SECTION_ROWS: usize = 8;
/// Nothing is longer than this many rows. The reader can go on from there.
const MOST_ROWS: usize = 120;
/// The space around the text, in points.
const SPACE: f32 = 3.0;
/// The same above and below, where there is room. Large brackets are higher than PDFium says.
const SPACE_BELOW: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A theorem, a lemma, a definition or the like.
    Result,
    Equation,
    Reference,
    Figure,
    Table,
    Section,
    Footnote,
    /// None of these: the page from the target on.
    Page,
}

/// A part of a page, over the width of the text or less.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub page: usize,
    pub area: Rect,
}

/// What to show for a target, in the order in which it is read.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub kind: Kind,
    /// "Theorem 2.1", "(3.1)", "\[12\]", as it is written there.
    pub title: Option<String>,
    /// Never empty.
    pub parts: Vec<Part>,
}

/// This page has to be read before the passage can be found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Needs(pub usize);

/// The pages of a document, as far as they are known.
pub trait Pages {
    fn count(&self) -> usize;
    fn layout(&self, page: usize) -> Option<&Layout>;
    /// Where other links on known pages lead on this one, if it has any.
    fn stops(&self, _page: usize) -> &[Point] {
        &[]
    }
}

/// Finds what to show for a target. Asks for the page after it only if the passage may go
/// on there.
pub fn passage(pages: &impl Pages, page: usize, point: Option<Point>) -> Result<Passage, Needs> {
    let layout = pages.layout(page).ok_or(Needs(page))?;
    let finder = Finder { pages };
    let point = point.filter(|p| p.x.is_finite() && p.y.is_finite());
    let found = match point {
        Some(point) => finder.at(layout, page, point)?,
        None => None,
    };
    Ok(found.unwrap_or_else(|| rest_of_page(layout, page, point)))
}

/// The same, up to a line that is known to be the last one.
pub fn passage_until(
    pages: &impl Pages,
    page: usize,
    point: Option<Point>,
    end: &frakreader_model::Place,
) -> Result<Passage, Needs> {
    let mut found = passage(pages, page, point)?;
    let layout = pages.layout(page).ok_or(Needs(page))?;
    let two = |layout: &Layout| layout.columns.len() == 3;
    let top = found.parts.first().map(|part| part.area.top);
    let from = point.and_then(|point| column_at(layout, point)).zip(top);
    let Some((first, top)) = from else {
        return Ok(found);
    };
    let mut parts = Vec::new();
    for page in page..=end.page {
        let layout = pages.layout(page).ok_or(Needs(page))?;
        let last = if two(layout) {
            usize::from(end.column)
        } else {
            0
        };
        for (number, column) in layout.columns.iter().enumerate() {
            let (is_first, is_last) = (page == found.parts[0].page, page == end.page);
            let over_both = two(layout) && number == 0;
            let before = is_first && number < first;
            let after = is_last && number > last;
            // What goes over both columns is most often a figure.
            let beside = over_both && !(is_first && first == 0) && !(is_last && last == 0);
            if before || after || beside {
                continue;
            }
            let rows = column.rows[..column.notes.min(column.rows.len())].iter();
            let rows = rows.filter(|row| {
                !(is_first && number == first && row.bounds.bottom <= top + SPACE)
                    && !(is_last && number == last && row.middle() > end.area.bottom)
            });
            if let Some(area) = rows.map(|row| row.bounds).reduce(union) {
                let area = with_space(area, layout.page);
                parts.push(Part { page, area });
            }
        }
    }
    if !parts.is_empty() {
        found.parts = parts;
    }
    Ok(found)
}

/// The same part of a page over the whole width of its column, as it is read on the page.
pub fn in_column(pages: &impl Pages, part: &Part) -> Part {
    let Some(layout) = pages.layout(part.page) else {
        return *part;
    };
    let middle = (part.area.left + part.area.right) / 2.0;
    let bounds = match layout.columns.as_slice() {
        [_, left, right] if !is_wide(&part.area, left, right) => {
            if middle > right.bounds.left {
                Some(right.bounds)
            } else {
                Some(left.bounds)
            }
        }
        _ => whole(layout),
    };
    let Some(bounds) = bounds else { return *part };
    let bounds = with_space(bounds, layout.page);
    Part {
        area: Rect {
            left: bounds.left.min(part.area.left),
            right: bounds.right.max(part.area.right),
            ..part.area
        },
        ..*part
    }
}

/// Whether something goes over both columns.
fn is_wide(area: &Rect, left: &Column, right: &Column) -> bool {
    area.right - area.left >= 0.7 * (right.bounds.right - left.bounds.left)
}

/// What comes after a passage: the rest of its column, the next one, and then page after
/// page, by columns unless something goes over both. Nothing at the end of the document, or if that page is not known.
pub fn after(pages: &impl Pages, last: &Part) -> Option<Part> {
    let layout = pages.layout(last.page)?;
    let middle = (last.area.left + last.area.right) / 2.0;
    let columns = &layout.columns;
    let below = |column: &Column| {
        let area = Rect {
            top: last.area.bottom,
            ..with_space(column.bounds, layout.page)
        };
        (area.bottom - area.top > layout.em).then_some(Part {
            page: last.page,
            area,
        })
    };
    if let [_, left, right] = columns.as_slice()
        && !is_wide(&last.area, left, right)
    {
        if middle > right.bounds.left {
            if let Some(part) = below(right) {
                return Some(part);
            }
        } else {
            return below(left).or_else(|| {
                Some(Part {
                    page: last.page,
                    area: with_space(right.bounds, layout.page),
                })
            });
        }
    } else if let Some(bounds) = whole(layout) {
        let rest = Column {
            bounds,
            ..Column::default()
        };
        if let Some(part) = below(&rest) {
            return Some(part);
        }
    }
    let page = last.page + 1;
    let layout = pages.layout(page).filter(|_| page < pages.count())?;
    let first = match layout.columns.as_slice() {
        [wide, left, _] if wide.rows.is_empty() => Some(left.bounds),
        _ => whole(layout),
    };
    let area = first.map_or(layout.page, |bounds| with_space(bounds, layout.page));
    Some(Part { page, area })
}

/// The number of a column as places have it: 0 for what goes over the whole page.
pub fn column_of(layout: &Layout, area: &Rect) -> u8 {
    let [_, one, two] = layout.columns.as_slice() else {
        return 0;
    };
    let middle = (one.bounds.right + two.bounds.left) / 2.0;
    if area.right < middle + 5.0 {
        1
    } else if area.left > middle - 5.0 {
        2
    } else {
        0
    }
}

/// The line of the text that is nearest to a point, in the column of that. Footnotes are none, as
/// nothing ends there.
pub fn line_near(layout: &Layout, page: usize, point: Point) -> Option<frakreader_model::Place> {
    let columns = layout.columns.iter().enumerate();
    let rows = columns.flat_map(|(number, column)| {
        let number = if layout.columns.len() == 3 { number } else { 0 };
        let rows = column.rows.iter().take(column.notes);
        rows.map(move |row| (number as u8, column, row))
    });
    let far = |area: &Rect, column: &Column| {
        let left = column.bounds.left - layout.em;
        let right = column.bounds.right + layout.em;
        let beside = (left - point.x).max(point.x - right).max(0.0);
        let above = (area.top - point.y).max(point.y - area.bottom).max(0.0);
        beside + above
    };
    let near = rows.map(|(number, column, row)| (far(&row.bounds, column), number, row));
    let near = near.filter(|(far, ..)| *far < 2.0 * layout.em);
    let (_, column, row) = near.min_by(|a, b| {
        let middle = |row: &Row| (row.middle() - point.y).abs();
        a.0.total_cmp(&b.0)
            .then(middle(a.2).total_cmp(&middle(b.2)))
    })?;
    Some(frakreader_model::Place {
        page,
        column,
        area: row.bounds,
    })
}

/// All lines of a page but its footnotes, in the order of reading. See [`line_near`].
pub fn lines(layout: &Layout, page: usize) -> Vec<frakreader_model::Place> {
    let several = layout.columns.len() == 3;
    let narrow = layout.columns.iter().skip(usize::from(several));
    let first = narrow.filter_map(|column| Some(column.rows.first()?.bounds.top));
    let first = first.fold(f32::INFINITY, f32::min);
    let mut lines = Vec::new();
    for (number, column) in layout.columns.iter().enumerate() {
        for row in column.rows.iter().take(column.notes) {
            // What goes over both columns stands above them or below.
            let turn = match number {
                0 if several && row.bounds.top > first => layout.columns.len(),
                number => number,
            };
            let place = frakreader_model::Place {
                page,
                column: if several { number as u8 } else { 0 },
                area: row.bounds,
            };
            lines.push((turn, place));
        }
    }
    let top = |own: &frakreader_model::Place| own.area.top;
    lines.sort_by(|(a, one), (b, other)| a.cmp(b).then(top(one).total_cmp(&top(other))));
    lines.into_iter().map(|(_, place)| place).collect()
}

fn whole(layout: &Layout) -> Option<Rect> {
    let filled = layout.columns.iter().filter(|c| !c.rows.is_empty());
    filled.map(|column| column.bounds).reduce(union)
}

fn with_space(area: Rect, page: Rect) -> Rect {
    Rect {
        left: (area.left - SPACE).max(page.left),
        top: (area.top - SPACE).max(page.top),
        right: (area.right + SPACE).min(page.right),
        bottom: (area.bottom + SPACE).min(page.bottom),
    }
}

/// The page from the target on, or all of it.
fn rest_of_page(layout: &Layout, page: usize, point: Option<Point>) -> Passage {
    let height = layout.page.bottom;
    let top = point.map_or(0.0, |p| p.y);
    let column = point.and_then(|point| {
        let index = column_at(layout, point)?;
        let column = &layout.columns[index];
        if column.rows.is_empty() {
            return None;
        }
        // The highest row that is not above the target.
        let first = column.rows.iter().find(|row| row.middle() > point.y);
        let top = first.map_or(top, |row| row.bounds.top.min(top.max(0.0)));
        // Below what goes over both columns, both of them follow.
        let over_both = index == 0 && layout.columns.len() == 3;
        let bounds = whole(layout).filter(|_| over_both);
        let bounds = with_space(bounds.unwrap_or(column.bounds), layout.page);
        Some(Rect { top, ..bounds })
    });
    let area = column.unwrap_or(Rect { top, ..layout.page });
    // A target near the end of the page, or off it.
    let area = if area.top >= 0.0 && area.bottom - area.top > 0.05 * height {
        area
    } else if top > 0.5 * height {
        Rect {
            top: 0.8 * height,
            ..layout.page
        }
    } else {
        layout.page
    };
    Passage {
        kind: Kind::Page,
        title: None,
        parts: vec![Part { page, area }],
    }
}

/// The column that a target belongs to. It is a little to the left of its text.
fn column_at(layout: &Layout, point: Point) -> Option<usize> {
    let [wide, left, right] = layout.columns.as_slice() else {
        return (!layout.columns.is_empty()).then_some(0);
    };
    let side = if point.x > (left.bounds.right + right.bounds.left) / 2.0 - layout.em {
        2
    } else {
        1
    };
    let next = |column: &Column| {
        let mut rows = column.rows.iter().map(Row::middle);
        rows.find(|middle| *middle > point.y)
    };
    // A title or a figure over both columns.
    match (next(wide), next(&layout.columns[side])) {
        (Some(over), Some(beside)) if over < beside => Some(0),
        (Some(_), None) => Some(0),
        _ => Some(side),
    }
}

/// Where a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    page: usize,
    column: usize,
    row: usize,
}

/// How the statement of a result is set.
struct Statement {
    italic: bool,
    /// It is an example, which may have many paragraphs.
    example: bool,
    /// The space above its heading, if there is text above it.
    above: Option<f32>,
}

struct Finder<'a, P> {
    pages: &'a P,
}

impl<P: Pages> Finder<'_, P> {
    fn layout(&self, page: usize) -> Result<&Layout, Needs> {
        self.pages.layout(page).ok_or(Needs(page))
    }

    fn row(&self, at: Place) -> &Row {
        let layout = self.pages.layout(at.page).expect("it was read before");
        &layout.columns[at.column].rows[at.row]
    }

    fn column(&self, at: Place) -> &Column {
        let layout = self.pages.layout(at.page).expect("it was read before");
        &layout.columns[at.column]
    }

    fn em(&self, at: Place) -> f32 {
        self.pages.layout(at.page).map_or(10.0, |layout| layout.em)
    }

    /// The row after this one, in the next column or on the next page if need be. Footnotes
    /// and figures at the top of a column are passed over.
    fn next(&self, at: Place) -> Result<Option<Place>, Needs> {
        let column = self.column(at);
        if at.row + 1 < column.notes {
            let row = at.row + 1;
            return Ok(Some(Place { row, ..at }));
        }
        let (mut page, mut column) = (at.page, at.column);
        // An empty page may be between.
        for _ in 0..3 {
            if column == 1 && self.layout(page)?.columns.len() == 3 {
                column = 2;
            } else {
                page += 1;
                if page >= self.pages.count() {
                    return Ok(None);
                }
                column = usize::from(self.layout(page)?.columns.len() == 3);
            }
            let layout = self.layout(page)?;
            let Some(next) = layout.columns.get(column) else {
                continue;
            };
            let row = after_figure(layout, next);
            if row < next.notes {
                return Ok(Some(Place { page, column, row }));
            }
        }
        Ok(None)
    }

    fn at(&self, layout: &Layout, page: usize, point: Point) -> Result<Option<Passage>, Needs> {
        let Some(index) = column_at(layout, point) else {
            return Ok(None);
        };
        let column = &layout.columns[index];
        let em = layout.em;
        let Some(first) = column.rows.iter().position(|row| row.middle() > point.y) else {
            return self.on_next_page(page, index, point);
        };
        let first = next_entry(layout, column, first, point).unwrap_or(first);
        let place = Place {
            page,
            column: index,
            row: first,
        };
        let row = &column.rows[first];
        let near = row.bounds.top - point.y < BELOW * em;
        if first >= column.notes {
            return Ok(near.then(|| self.footnote(place)));
        }
        self.starting_at(place, point, near)
    }

    /// TeX may leave the target at the end of a page when the text has moved to the next.
    fn on_next_page(
        &self,
        page: usize,
        column: usize,
        point: Point,
    ) -> Result<Option<Passage>, Needs> {
        let Some(last) = self.layout(page)?.columns[column].notes.checked_sub(1) else {
            return Ok(None);
        };
        let last = Place {
            page,
            column,
            row: last,
        };
        let Some(next) = self.next(last)? else {
            return Ok(None);
        };
        let top = Point {
            y: self.row(next).bounds.top,
            ..point
        };
        self.starting_at(next, top, true)
    }

    fn starting_at(
        &self,
        place: Place,
        point: Point,
        near: bool,
    ) -> Result<Option<Passage>, Needs> {
        let layout = self.layout(place.page)?;
        let (column, first) = (self.column(place), place.row);
        let (row, em) = (self.row(place), layout.em);
        // The target may be between "Table 1" and its title.
        let titled = first.checked_sub(1).is_some_and(|before| {
            let before = &column.rows[before];
            caption(before).is_some() && point.y - before.bounds.bottom < 1.5 * em
        });
        if !near || titled || caption(row).is_some() {
            return Ok(self.figure(layout, place, point));
        }
        // "1. A. Nobody" is no title.
        let labelled = has_label(row) && is_reference(column, first, em);
        if section(row, layout) && !labelled {
            return self.section(place).map(Some);
        }
        if let Some(title) = result(row, layout, false) {
            return self.result(place, title).map(Some);
        }
        if is_reference(column, first, em) {
            return self.reference(place).map(Some);
        }
        if row.number.is_none()
            && let Some(figure) = self.figure(layout, place, point)
        {
            return Ok(Some(figure));
        }
        if row.display {
            return Ok(Some(self.equation(place)));
        }
        Ok(None)
    }

    /// Goes on from a row until one that no longer belongs to it.
    fn until(
        &self,
        first: Place,
        ends: impl Fn(&[Place], Place) -> bool,
    ) -> Result<Vec<Place>, Needs> {
        let mut places = vec![first];
        while places.len() < MOST_ROWS {
            let last = places[places.len() - 1];
            match self.next(last)? {
                Some(next) if !ends(&places, next) => places.push(next),
                _ => break,
            }
        }
        Ok(places)
    }

    /// Whether another link leads to this row.
    fn is_target(&self, before: Place, at: Place) -> bool {
        let column = self.column(at);
        let row = self.row(at);
        let from = if (before.page, before.column) == (at.page, at.column) {
            self.row(before).middle()
        } else {
            f32::NEG_INFINITY
        };
        let em = self.em(at);
        let wide = column.bounds.left - 2.0 * em..column.bounds.right;
        let stops = self.pages.stops(at.page).iter();
        let mut near = stops.filter(|stop| wide.contains(&stop.x));
        near.any(|stop| stop.y > from && stop.y < row.middle())
    }

    /// The space between two rows, if they are in the same column.
    fn space(&self, a: Place, b: Place) -> Option<f32> {
        let same = (a.page, a.column) == (b.page, b.column);
        same.then(|| self.row(b).body.top - self.row(a).body.bottom)
    }

    fn result(&self, first: Place, title: String) -> Result<Passage, Needs> {
        let layout = self.layout(first.page)?;
        let column = self.column(first);
        let heading = title.chars().count();
        // The first two rows say how it is set, without the heading.
        let mut letters = rows::letters_after(self.row(first), heading);
        // One term in italics may fill most of the first.
        let goes_on = |row: &Row| {
            let own = self.row(first);
            column.bounds.right - own.bounds.right < 2.0 * layout.em
                && row.body.top - own.body.bottom < layout.space + 0.3 * layout.em
                && result(row, layout, true).is_none()
                && !is_proof(row)
        };
        if let Some(row) = column.rows.get(first.row + 1)
            && !row.display
            && (letters.all() < 25 || goes_on(row))
        {
            letters.roman += row.letters.roman;
            letters.italic += row.letters.italic;
        }
        let above = first.row.checked_sub(1).map(|row| Place { row, ..first });
        let above = above.filter(|above| {
            let row = self.row(*above);
            !row.display && !section(row, layout)
        });
        let statement = Statement {
            italic: letters.italic > letters.roman && !layout.italic,
            example: title.split(' ').any(|word| word == "Example"),
            above: above.and_then(|above| self.space(above, first)),
        };
        let places = self.until(first, |places, next| {
            self.ends_statement(&statement, places, next)
        })?;
        Ok(self.compose(Kind::Result, Some(title), &places))
    }

    fn ends_statement(&self, statement: &Statement, places: &[Place], next: Place) -> bool {
        let last = places[places.len() - 1];
        let layout = self.pages.layout(next.page).expect("it was read before");
        let (column, em) = (self.column(next), layout.em);
        let (before, row) = (self.row(last), self.row(next));
        if result(row, layout, true).is_some()
            || section(row, layout)
            || is_proof(row)
            || caption(row).is_some()
            || ends_with_box(before)
        {
            return true;
        }
        if row.display {
            return false;
        }
        // "(4) and (5) show" is not an entry of a list.
        let mut listed = places.iter().map(|place| self.row(*place));
        let item = is_item(row) && (starts_list(row) || listed.any(is_item));
        // The target of a formula may be higher than the text above that.
        let space = self.space(last, next);
        let close = before.display || space.is_none_or(|space| space < layout.space + 0.3 * em);
        let goes_on = statement.italic && close && row.letters.italic > row.letters.roman;
        if self.is_target(last, next) && !item && row.number.is_none() && !goes_on {
            return true;
        }
        if statement.italic {
            let (roman, italic) = (row.letters.roman, row.letters.italic);
            if italic > roman {
                return false;
            }
            if roman > 5 && roman > 2 * italic && !item {
                return true;
            }
        }
        let shown_before = before.display;
        let indented = row.bounds.left - column.bounds.left > 0.8 * em;
        let Some(space) = self.space(last, next) else {
            // At the top of a column nothing shows how far away it is. A paragraph that has
            // ended there may have been the last one, unless an example has had several already.
            let short = self.column(last).bounds.right - before.bounds.right > 2.0 * em;
            let ended = before.text.last().is_some_and(|(c, _)| *c == '.');
            let goes_on = || statement.example && self.has_paragraphs(places);
            return !statement.italic && (short || ended) && indented && !item && !goes_on();
        };
        // Paragraphs begin further right only where there is no space between them.
        let mut large = layout.space + if indented { 0.3 } else { 0.45 } * em;
        if let Some(above) = statement.above.filter(|above| *above > large && !indented) {
            large = large.max(0.7 * above.min(2.0 * em));
        }
        if shown_before {
            // The space below a formula is there in any case.
            return space > 2.5 * em || indented && !item && !statement.italic;
        }
        space > large && !item && (!statement.italic || space > 2.0 * em)
    }

    /// Whether another paragraph begins in these rows after the first one. Entries of a list are none.
    fn has_paragraphs(&self, places: &[Place]) -> bool {
        places.windows(2).any(|pair| {
            let (before, row) = (self.row(pair[0]), self.row(pair[1]));
            let inset = row.bounds.left - self.column(pair[1]).bounds.left;
            let begins = inset > 0.8 * self.em(pair[1]) && !row.display && !is_item(row);
            begins && !before.display
        })
    }

    fn section(&self, first: Place) -> Result<Passage, Needs> {
        let layout = self.layout(first.page)?;
        let title: String = self.row(first).string();
        let mut text = 0;
        let mut places = vec![first];
        while text < SECTION_ROWS {
            let last = places[places.len() - 1];
            // The beginning is enough. The next page is not worth waiting for.
            let next = Place {
                row: last.row + 1,
                ..last
            };
            if next.row >= self.column(first).notes {
                break;
            }
            let row = self.row(next);
            if section(row, layout) {
                if text > 0 {
                    break;
                }
            } else {
                text += 1;
            }
            places.push(next);
        }
        // Not only the first half of a formula.
        let column = self.column(first);
        while let Some(next) = column.rows[..column.notes].get(places[places.len() - 1].row + 1)
            && next.display
        {
            let row = places[places.len() - 1].row + 1;
            places.push(Place { row, ..first });
        }
        let title = (!title.is_empty()).then_some(title);
        Ok(self.compose(Kind::Section, title, &places))
    }

    fn footnote(&self, first: Place) -> Passage {
        let column = self.column(first);
        let next = column.rows[first.row + 1..].iter();
        let rows = next.take_while(|row| !row.raised).count();
        let places = (first.row..=first.row + rows).map(|row| Place { row, ..first });
        let places: Vec<Place> = places.collect();
        self.compose(Kind::Footnote, None, &places)
    }

    fn reference(&self, first: Place) -> Result<Passage, Needs> {
        let label = entry(self.row(first));
        let start = self.row(first).bounds.left - self.column(first).bounds.left;
        let column = self.column(first);
        let em = self.em(first);
        let hangs = hangs(column, em);
        let is_alike = |row: &Row| {
            let other = entry(row);
            other.zip(label.as_ref()).is_some_and(|(a, b)| a.is_like(b))
        };
        let indent = usual_indent(self.layout(first.page)?, column, is_alike);
        let begun = |places: &[Place]| {
            let last = places[places.len() - 1];
            let mut begun = Begun::new(column, self.row(first), indent, em);
            begun.add(self.column(last), self.row(last), em);
            begun
        };
        let ends = |places: &[Place], next: Place| {
            let last = places[places.len() - 1];
            let layout = self.pages.layout(next.page).expect("it was read before");
            let row = self.row(next);
            let inset = row.bounds.left - self.column(next).bounds.left;
            let space = self.space(last, next);
            if label.is_some() {
                // Labels end at the same place, so longer ones begin earlier.
                if is_alike(row) && (inset - start).abs() < 2.5 * em {
                    return true;
                }
                return !begun(places).goes_on(layout, self.column(next), row, space);
            }
            // Where the edge shows the entries, links say nothing more, and may lead onto the end of
            // the one before.
            if section(row, layout) || !hangs && self.is_target(last, next) {
                return true;
            }
            if hangs {
                // It may have begun in the middle of an entry with a label.
                return inset < start + 0.4 * em || entry(row).is_some_and(|l| l.is_bracketed());
            }
            entry(row).is_some_and(|label| label.is_bracketed())
                || space.is_some_and(|space| space > layout.space + 0.25 * em)
        };
        let mut places = self.until(first, ends)?;
        // A running head may stand between the parts of an entry.
        let last = places[places.len() - 1];
        if label.is_some()
            && let Some(head) = self.next(last)?
            && (head.page, head.row) == (last.page + 1, 0)
            && entry(self.row(head)).is_none()
            && let Some(row) = self.next(head)?.filter(|row| row.page == head.page)
            && !ends(&places, row)
        {
            places.extend(self.until(row, |own, next| ends(&[&places[..], own].concat(), next))?);
        }
        Ok(self.compose(Kind::Reference, label.map(|l| l.text), &places))
    }

    /// The whole formula, of which this is a row. Others that follow it at once, with
    /// numbers of their own, are left out.
    fn equation(&self, at: Place) -> Passage {
        let column = self.column(at);
        let em = self.em(at);
        let rows = &column.rows[..column.notes];
        let joined = |upper: usize, lower: usize| {
            rows[upper].display
                && rows[lower].display
                && rows[lower].bounds.top - rows[upper].bounds.bottom < 1.6 * em
        };
        let goes_on = |row: usize| {
            let inner = rows[row].text.iter().map(|(c, _)| *c);
            let mut signs = inner.filter(|c| *c != ' ');
            signs.next().is_some_and(is_relation)
        };
        let (mut first, mut last) = (at.row, at.row);
        while first > 0
            && joined(first - 1, first)
            && (goes_on(first) || rows[first - 1].number.is_none())
        {
            first -= 1;
        }
        let numbered =
            |first: usize, last: usize| rows[first..=last].iter().any(|r| r.number.is_some());
        while last + 1 < rows.len()
            && joined(last, last + 1)
            && (!numbered(at.row, last) || rows[last + 1].number.is_none())
        {
            last += 1;
        }
        let of_target = rows[at.row..=last].iter().chain(&rows[first..at.row]);
        let number = of_target.filter_map(|row| row.number.as_ref()).next();
        let title = number.cloned();
        let places: Vec<Place> = (first..=last).map(|row| Place { row, ..at }).collect();
        self.compose(Kind::Equation, title, &places)
    }

    /// A figure or a table with its caption, if there is one from this row on with nothing
    /// but the figure before it.
    fn figure(&self, layout: &Layout, first: Place, point: Point) -> Option<Passage> {
        let column = self.column(first);
        let rows = &column.rows[..column.notes];
        let is_text = |row: usize| is_running_text(column, row, layout);
        let before = first.row.checked_sub(1).filter(|before| {
            let row = &rows[*before];
            caption(row).is_some() && point.y - row.bounds.bottom < 1.5 * layout.em
        });
        let mut from = first.row..rows.len();
        let start =
            before.or_else(|| from.find(|r| caption(&rows[*r]).is_some() || is_text(*r)))?;
        let Caption { kind, title } = caption(&rows[start])?;
        let mut end = start;
        while end + 1 < rows.len() && goes_on_below(layout, &rows[end], &rows[end + 1]) {
            end += 1;
        }
        let apart = |row: usize| {
            is_text(row) || caption(&rows[row]).is_some() || section(&rows[row], layout)
        };
        let text_above = (0..start).rev().find(|row| apart(*row));
        let text_below = (end + 1..rows.len()).find(|row| apart(*row));
        let top = (0.05 * layout.page.bottom).max(layout.head + 1.0);
        let ceiling = text_above.map_or(top, |row| rows[row].bounds.bottom + 1.0);
        let floor = text_below.map_or(column.bounds.bottom, |row| rows[row].bounds.top - 1.0);
        let (above, below) = (
            rows[start].bounds.top - ceiling,
            floor - rows[end].bounds.bottom,
        );
        let table_below =
            kind == Kind::Table && end + 1 < rows.len() && text_below != Some(end + 1);
        // The target may be a little above the caption, or at the top of it all.
        let target_on_top = rows[start].bounds.top - point.y > 2.5 * layout.em;
        let mut area = column.bounds;
        if table_below && !target_on_top {
            area.top = rows[start].bounds.top - SPACE;
            area.bottom = floor;
        } else if target_on_top || above > 2.5 * layout.em || below < above {
            area.top = if target_on_top {
                point.y.max(ceiling)
            } else {
                ceiling
            };
            area.bottom = rows[end].bounds.bottom + SPACE;
        } else {
            area.top = rows[start].bounds.top - SPACE;
            area.bottom = floor;
        }
        area.left -= SPACE;
        area.right += SPACE;
        Some(Passage {
            kind,
            title: Some(title),
            parts: vec![Part {
                page: first.page,
                area,
            }],
        })
    }

    /// Joins rows to areas, one for each column, all as wide as the widest needs.
    fn compose(&self, kind: Kind, title: Option<String>, places: &[Place]) -> Passage {
        let mut parts: Vec<(Place, Place)> = Vec::new();
        for place in places {
            match parts.last_mut() {
                Some((_, last))
                    if (last.page, last.column, last.row + 1)
                        == (place.page, place.column, place.row) =>
                {
                    *last = *place;
                }
                _ => parts.push((*place, *place)),
            }
        }
        let inset = |place: &Place, side: fn(&Rect) -> f32| {
            side(&self.row(*place).bounds) - side(&self.column(*place).bounds)
        };
        let left = places.iter().map(|p| inset(p, |r| r.left));
        let left = left.fold(f32::INFINITY, f32::min);
        let right = places.iter().map(|p| inset(p, |r| r.right));
        let right = right.fold(f32::NEG_INFINITY, f32::max);
        let parts = parts.into_iter().map(|(first, last)| {
            let column = self.column(first);
            let rows = &column.rows[first.row..=last.row];
            let ink = rows.iter().map(|row| row.bounds).reduce(union);
            let mut ink = ink.expect("there is at least one row");
            // The boxes of large signs may reach into the next line, but not what is seen.
            if let Some(next) = column.rows.get(last.row + 1) {
                let own = rows[rows.len() - 1].body.bottom;
                ink.bottom = ink.bottom.min(next.body.top.max(own));
            }
            // Up to the middle between this and what is next to it.
            let above = first.row.checked_sub(1).map(|row| column.rows[row].bounds);
            let above = above.map_or(SPACE, |r| {
                ((ink.top - r.bottom) / 2.0).clamp(0.0, SPACE_BELOW)
            });
            let below = column.rows.get(last.row + 1).map(|row| row.bounds);
            let below = below.map_or(SPACE_BELOW, |r| {
                ((r.top - ink.bottom) / 2.0).clamp(0.0, SPACE_BELOW)
            });
            Part {
                page: first.page,
                area: Rect {
                    left: column.bounds.left + left - SPACE,
                    top: ink.top - above,
                    right: column.bounds.right + right + SPACE,
                    bottom: ink.bottom + below,
                },
            }
        });
        Passage {
            kind,
            title,
            parts: parts.collect(),
        }
    }
}

/// Whether a row is part of a paragraph, and not of a figure or a table.
fn is_running_text(column: &Column, index: usize, layout: &Layout) -> bool {
    let em = layout.em;
    let row = &column.rows[index];
    let width = column.bounds.right - column.bounds.left;
    let mut gaps = row.cells.windows(2).map(|pair| pair[1].0 - pair[0].1);
    let fits = row.size > 0.95 * em
        && !gaps.any(|gap| gap > 4.0 * em)
        && row.wordy() > 0.35
        && row.cells.len() < 3
        && row.bounds.left - column.bounds.left < 4.0 * em
        && !row.display;
    // The last line of a paragraph may be short.
    fits && (row.bounds.right - row.bounds.left > 0.55 * width
        || index.checked_sub(1).is_some_and(|before| {
            row.body.top - column.rows[before].body.bottom < layout.space + 0.3 * em
                && row.bounds.left - column.bounds.left < 0.5 * em
                && is_running_text(column, before, layout)
        }))
}

/// Whether a caption goes on with this row.
fn goes_on_below(layout: &Layout, row: &Row, next: &Row) -> bool {
    let space = next.body.top - row.body.bottom;
    space < layout.space + 0.35 * layout.em
        && (next.size - row.size).abs() < 0.08 * row.size
        && caption(next).is_none()
        && next.cells.len() < 3
}

/// The first row of a column that is not part of a figure at its top.
fn after_figure(layout: &Layout, column: &Column) -> usize {
    let rows = &column.rows[..column.notes];
    let is_text = |row: usize| is_running_text(column, row, layout);
    let start = (0..rows.len()).find(|row| caption(&rows[*row]).is_some() || is_text(*row));
    let Some(start) = start.filter(|row| caption(&rows[*row]).is_some()) else {
        return 0;
    };
    let mut end = start;
    while end + 1 < rows.len() && goes_on_below(layout, &rows[end], &rows[end + 1]) {
        end += 1;
    }
    // What is below the caption of a table.
    let table = rows[end + 1..].iter().take_while(|row| row.cells.len() > 2);
    end + 1 + table.count()
}

/// How far right of its label an entry goes on, as most do in this column. Nothing if all of them
/// have one line.
pub(crate) fn usual_indent(
    layout: &Layout,
    column: &Column,
    is_labelled: impl Fn(&Row) -> bool,
) -> Option<f32> {
    let rows = &column.rows[..column.notes.min(column.rows.len())];
    let pairs = rows.windows(2).filter(|pair| {
        let space = pair[1].body.top - pair[0].body.bottom;
        let close = space < layout.space + 0.3 * layout.em;
        close && is_labelled(&pair[0]) && !is_labelled(&pair[1])
    });
    let indents = pairs.map(|pair| pair[1].bounds.left - pair[0].bounds.left);
    let mut indents: Vec<f32> = indents.collect();
    indents.sort_by(f32::total_cmp);
    indents.get(indents.len() / 2).copied()
}

/// An entry with a label, as far as it has been read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Begun {
    /// Where its label is on the page, and in its column.
    pub left: f32,
    pub inset: f32,
    /// How far right of that it goes on: see [`usual_indent`].
    pub indent: Option<f32>,
    /// Its last line is short and ends with a point.
    pub is_complete: bool,
}

impl Begun {
    pub fn new(column: &Column, row: &Row, indent: Option<f32>, em: f32) -> Self {
        let mut new = Self {
            left: row.bounds.left,
            inset: row.bounds.left - column.bounds.left,
            indent,
            is_complete: false,
        };
        new.add(column, row, em);
        new
    }

    pub fn add(&mut self, column: &Column, row: &Row, em: f32) {
        let short = column.edge - row.bounds.right > 2.0 * em;
        self.is_complete = short && row.text.last().is_some_and(|(c, _)| *c == '.');
    }

    /// Whether this row belongs to it, which has no label. `space` is what is above the row, or
    /// nothing at the top of a column. The addresses of the authors often come after the last entry.
    pub fn goes_on(&self, layout: &Layout, column: &Column, row: &Row, space: Option<f32>) -> bool {
        let em = layout.em;
        let further = row.bounds.left - self.left;
        // Large signs in a line of the entry make no title of it.
        let fits = |indent: f32| indent > em && (further - indent).abs() < 0.6 * em;
        let close = space.is_some_and(|space| space < 0.6 * em);
        if section(row, layout) && !(close && self.indent.is_some_and(fits)) {
            return false;
        }
        match (space, self.indent) {
            (Some(space), _) if space > layout.space + 1.2 * em => false,
            (Some(space), Some(indent)) => {
                space < layout.space + 0.3 * em || (further - indent).abs() < 0.6 * em
            }
            (Some(_), None) => true,
            // The margin may be another one on the next page.
            (None, Some(indent)) => {
                let inset = row.bounds.left - column.bounds.left - self.inset;
                (further - indent).abs() < em || (inset - indent).abs() < em
            }
            (None, None) => !self.is_complete,
        }
    }
}

/// Whether the entry that begins with this row has a label: "\[12\]", or "12." before a name.
fn has_label(row: &Row) -> bool {
    entry(row).is_some_and(|label| {
        let text = row.string();
        label.is_bracketed() || headings::has_authors(text[label.text.len()..].trim_start())
    })
}

/// Whether an entry of the bibliography starts here.
fn is_reference(column: &Column, row: usize, em: f32) -> bool {
    let first = &column.rows[row];
    match entry(first) {
        Some(label) if label.is_bracketed() => true,
        Some(_) if has_neighbour(column, row) => true,
        Some(_) | None => {
            let title = column.rows[..row]
                .iter()
                .rev()
                .any(headings::is_bibliography);
            title
                || first.wordy() > 0.5
                    && hangs(column, em)
                    && first.number.is_none()
                    && first.bounds.left - column.bounds.left < 0.5 * em
                    && headings::looks_like_entry(first)
        }
    }
}

/// The entry that is meant by a target on the last lines of the one before. Many links lead a little too
/// high, and none to the end of an entry. Nothing if an entry begins at the target itself, however
/// short it is, or if this is no bibliography.
fn next_entry(layout: &Layout, column: &Column, first: usize, point: Point) -> Option<usize> {
    /// So many lines may end the entry before.
    const LINES: usize = 2;
    let em = layout.em;
    let rows = &column.rows[..column.notes.min(column.rows.len())];
    let title = |row: &Row| headings::is_bibliography(row) || section(row, layout);
    let inset = |row: usize| rows[row].bounds.left - column.bounds.left;
    let near = |row: &usize| rows[*row].bounds.top - point.y < 3.0 * em;
    // "9." stands further right than "10.", and "1999), 5-7." further still.
    let further = |next: usize| {
        let number = rows[first]
            .string()
            .starts_with(|c: char| c.is_ascii_digit() || c == '(');
        inset(first) > inset(next) + if number { em } else { 0.5 * em }
    };
    let mut next = (first + 1..rows.len().min(first + 1 + LINES)).take_while(near);
    if first >= rows.len() || title(&rows[first]) {
        return None;
    }
    if rows.iter().any(has_label) {
        // A label that is not understood is one as well.
        let begins = |row: &Row| has_label(row) || row.string().starts_with('[');
        return next.find(|row| begins(&rows[*row])).filter(|row| {
            !begins(&rows[first]) && is_reference(column, *row, em) && further(*row)
        });
    }
    let before = rows[..first].iter();
    if !before.clone().any(headings::is_bibliography) {
        return None;
    }
    // Labels such as "12." stand at the edge, too.
    let begins = |row: usize| {
        let above = row.checked_sub(1).map(|above| &rows[above]);
        let space = above.map_or(f32::INFINITY, |a| rows[row].body.top - a.body.bottom);
        if hangs(column, em) {
            inset(row) < 0.4 * em
        } else {
            entry(&rows[row]).is_some()
                || space > layout.space + 0.25 * em && headings::looks_like_entry(&rows[row])
        }
    };
    let hanging = hangs(column, em);
    next.find(|row| begins(*row))
        .filter(|row| !begins(first) && (!hanging || further(*row)))
}

/// Whether this is an entry of a list with numbers: the one before or after it is in the same column,
/// and names of authors follow after several of them. A few may begin with a line instead of a name.
fn has_neighbour(column: &Column, row: usize) -> bool {
    let number = |row: &Row| {
        let label = entry(row).filter(|label| !label.is_bracketed())?;
        label.text.trim_end_matches('.').parse::<usize>().ok()
    };
    let named = column.rows.iter().filter(|row| has_label(row));
    let named = named.filter_map(number).take(2).count();
    let Some(own) = number(&column.rows[row]) else {
        return false;
    };
    let mut others = column.rows.iter().filter_map(number);
    named == 2 && others.any(|other| other.abs_diff(own) == 1)
}

/// Whether the lines of paragraphs in this column start further right than the first one.
pub(crate) fn hangs(column: &Column, em: f32) -> bool {
    let inset = |row: &Row| row.bounds.left - column.bounds.left;
    let rows = column.rows[..column.notes].iter();
    let rows: Vec<&Row> = rows.filter(|row| row.wordy() > 0.4).collect();
    // After a full first line, one that starts further right goes on with the same entry.
    let full =
        |row: &Row| column.bounds.right - row.bounds.right < 2.0 * em && inset(row) < 0.4 * em;
    let pairs = rows.windows(2).filter(|pair| full(pair[0]));
    let further = |pair: &&[&Row]| inset(pair[1]) > 0.7 * em && inset(pair[1]) < 4.0 * em;
    let (all, hanging) = (pairs.clone().count(), pairs.filter(further).count());
    hanging >= 1 && hanging * 2 >= all
}

/// The square at the end of a proof, or of a result without one.
fn ends_with_box(row: &Row) -> bool {
    let last = row.text.last().map(|(c, _)| *c);
    last.is_some_and(|c| matches!(c, '□' | '■' | '∎' | '◻' | '◼' | '▪' | '▫' | '⊓' | '⊔'))
}

/// A formula goes on in the next row with one of these.
fn is_relation(c: char) -> bool {
    "=<>≤≥≪≫≲≳∼≃≈≡≅→⇒⟹⇔⟺⊂⊆⊃⊇∈+−-·×".contains(c)
}

#[cfg(test)]
mod tests;
