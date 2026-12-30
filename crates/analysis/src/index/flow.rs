//! The text of a page in the order of reading, each letter with its place, so that a
//! reference can be followed over formulas, lines, columns and pages.

use frakreader_model::{Place, Rect};

use crate::lines::union;
use crate::passage::Layout;
use crate::passage::rows::{Row, Style};
use crate::text::TextLayer;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Letter {
    /// `'\n'` where something else begins, `' '` between words and lines.
    pub c: char,
    pub style: Style,
    /// Above or below the line.
    pub small: bool,
    /// Part of a heading, or the number of a formula: it refers to nothing.
    pub taken: bool,
    /// The number of its row on the page.
    pub row: u32,
    pub page: usize,
    pub column: u8,
    pub area: Rect,
}

impl Letter {
    pub const BREAK: Self = Self {
        c: '\n',
        style: Style::None,
        small: false,
        taken: false,
        row: u32::MAX,
        page: 0,
        column: 0,
        area: Rect {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        },
    };

    pub fn is_ink(&self) -> bool {
        self.area.right > self.area.left
    }
}

/// What a row is, as far as it matters for the text around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    #[default]
    Text,
    /// A caption or a footnote, which stands between the lines of the text.
    Aside,
    /// The top or the bottom of the page, which says what page this is.
    Edge,
    /// An entry of the bibliography.
    Listed,
}

/// The rows of a page one after the other, with their columns.
pub struct Rows<'a> {
    pub all: Vec<(u8, usize, &'a Row)>,
    pub roles: Vec<Role>,
    /// The letters of each row that belong to a heading or a number.
    pub taken: Vec<std::ops::Range<usize>>,
}

impl<'a> Rows<'a> {
    pub fn new(layout: &'a Layout) -> Self {
        let columns = layout.columns.iter().enumerate();
        let all: Vec<_> = columns
            .flat_map(|(number, column)| {
                let number = if layout.columns.len() > 1 { number } else { 0 };
                let rows = column.rows.iter().enumerate();
                rows.map(move |(index, row)| (number as u8, index, row))
            })
            .collect();
        let notes = |column: u8, index: usize| index >= layout.columns[usize::from(column)].notes;
        let roles = all.iter().map(|(column, index, _)| {
            if notes(*column, *index) {
                Role::Aside
            } else {
                Role::Text
            }
        });
        Self {
            roles: roles.collect(),
            taken: vec![0..0; all.len()],
            all,
        }
    }

    pub fn place(&self, row: usize, page: usize) -> Place {
        Place {
            page,
            column: self.all[row].0,
            area: self.all[row].2.bounds,
        }
    }

    /// Where something begins, and how far that is below the line before it: see [`Self::free`]. A
    /// high sign in the row may reach into that line, but a link to it has to lead below it.
    pub fn start(&self, row: usize, page: usize, is_formula: bool) -> (Place, f32) {
        /// A link leads 2 points above the place: see [`Place::point`].
        const LEAST: f32 = 2.5;
        let mut place = self.place(row, page);
        let free = self.free(row, is_formula);
        place.area.top += (LEAST - free).max(0.0);
        (place, free.max(LEAST))
    }

    /// How far above a row the line before it is, up to the middle of that: a link that leads further
    /// up shows that line first. Infinite if there is none. Of a formula, all rows belong together.
    fn free(&self, row: usize, is_formula: bool) -> f32 {
        let (column, _, own) = self.all[row];
        let mut first = row;
        while is_formula
            && let Some(before) = first.checked_sub(1)
            && let (side, _, upper) = self.all[before]
            && side == column
            && upper.display
            && upper.number.is_none()
            && self.all[first].2.bounds.top - upper.bounds.bottom < 1.6 * own.size
        {
            first = before;
        }
        let middle = self.all[first].2.middle();
        // What goes over both columns stands above each of them.
        let above = self.all.iter().filter(|(side, _, line)| {
            (*side == column || *side == 0 || column == 0) && line.middle() < middle
        });
        let nearest = above.map(|(.., line)| line.middle());
        own.bounds.top - nearest.fold(f32::NEG_INFINITY, f32::max)
    }
}

/// The text of a page.
#[derive(Default)]
pub struct Flow {
    pub text: Vec<Letter>,
    /// Captions and footnotes, each after the other.
    pub asides: Vec<Letter>,
    pub listed: Vec<Letter>,
}

impl Flow {
    pub fn new(layer: &TextLayer, rows: &Rows<'_>, page: usize) -> Self {
        let chars = &layer.page().chars;
        let fonts = &layer.page().fonts;
        let styles: Vec<Style> = fonts.iter().map(|font| Style::of(font)).collect();
        // The row and the place in it for each character, or nothing if it was left out.
        let mut owners: Vec<(u32, u32)> = vec![(u32::MAX, 0); chars.len()];
        for (number, (_, _, row)) in rows.all.iter().enumerate() {
            for (place, (index, (c, _))) in row.at.iter().zip(&row.text).enumerate() {
                if *c != ' ' {
                    owners[*index as usize] = (number as u32, place as u32);
                }
            }
        }
        let mut flow = Self::default();
        let mut before = Role::Edge;
        layer.read(0..chars.len(), |c, index| {
            let (row, place) = owners[index];
            let Some(role) = rows.roles.get(row as usize) else {
                return;
            };
            if *role == Role::Edge {
                return;
            }
            let into = match role {
                Role::Aside => &mut flow.asides,
                Role::Listed => &mut flow.listed,
                _ => &mut flow.text,
            };
            if *role != before && *role != Role::Text {
                into.push(Letter::BREAK);
            }
            before = *role;
            let (column, _, of) = rows.all[row as usize];
            let char = &chars[index];
            let space = c.is_whitespace();
            into.push(Letter {
                c,
                style: if space {
                    Style::None
                } else {
                    let font = usize::from(char.font);
                    styles.get(font).copied().unwrap_or(Style::Roman)
                },
                small: char.size < 0.8 * of.size,
                taken: rows.taken[row as usize].contains(&(place as usize)),
                row,
                page,
                column,
                area: if space { Rect::default() } else { char.bounds },
            });
        });
        flow
    }
}

/// The areas of some letters, one for each part of a row.
pub fn places(letters: &[Letter]) -> Vec<Place> {
    let mut places: Vec<(u32, Place)> = Vec::new();
    for letter in letters.iter().filter(|letter| letter.is_ink()) {
        match places.last_mut() {
            Some((row, place)) if (*row, place.page) == (letter.row, letter.page) => {
                place.area = union(place.area, letter.area);
            }
            _ => places.push((
                letter.row,
                Place {
                    page: letter.page,
                    column: letter.column,
                    area: letter.area,
                },
            )),
        }
    }
    places.into_iter().map(|(_, place)| place).collect()
}

pub fn string(letters: &[Letter]) -> String {
    let text = letters.iter().map(|letter| letter.c);
    text.map(|c| if c == '\n' { ' ' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::tests::{PAGE, page};

    const FULL: &str = "We have a word here, and now more of them for a full line.";

    /// How far above a formula with its number the line before it is, if a row of the formula stands
    /// so far above that one.
    fn above_formula(space: f32, upper: &str, is_formula: bool) -> f32 {
        let layer = page(&[
            (FULL, 50.0, 60.0),
            (FULL, 50.0, 72.0),
            (FULL, 50.0, 84.0),
            (upper, 150.0, 190.0 - space),
            ("$x = y + z|", 150.0, 200.0),
            ("(1)", 325.0, 200.0),
        ]);
        let layout = Layout::new(&layer, PAGE);
        let rows = Rows::new(&layout);
        assert_eq!(rows.all.len(), 5);
        rows.free(4, is_formula)
    }

    #[test]
    fn a_formula_begins_with_its_first_row() {
        let formula = "$a = b + c|";
        // The text ends with a line from 84 to 94.
        assert_eq!(above_formula(5.0, formula, true), 111.0);
        assert_eq!(above_formula(15.5, formula, true), 111.0);
        // Another formula, too far above.
        assert_eq!(above_formula(16.5, formula, true), 21.5);
        assert_eq!(above_formula(5.0, "and so we have now", true), 10.0);
        assert_eq!(above_formula(5.0, formula, false), 10.0);
    }
}
