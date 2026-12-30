//! Highlights, by the hash of the document they are in.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use frakreader_model::{FileStamp, Rect, Rgb};
use rusqlite::{Connection, Row, TransactionBehavior, params};

use crate::{FileHash, Result, Store, page, path_bytes, path_from};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub text: String,
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub areas: Vec<Rect>,
    pub colour: Rgb,
    /// Nothing if there is one that must not be saved, because the document has a password.
    pub note: Option<String>,
    /// Nothing if they are not known, or must not be saved.
    pub words: Option<Words>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageOfHighlights {
    /// These take the place of what the document has itself.
    pub changed: bool,
    pub highlights: Vec<Highlight>,
}

/// One that was in an earlier version of the document.
#[derive(Clone, Debug, PartialEq)]
pub struct Lost {
    /// Where it was.
    pub page: usize,
    pub colour: Rgb,
    /// The earlier version held it itself.
    pub in_file: bool,
    pub note: Option<String>,
    pub words: Option<Words>,
}

/// Everything that is known about the highlights of a document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highlights {
    pub pages: BTreeMap<usize, PageOfHighlights>,
    pub lost: Vec<Lost>,
    pub target: Option<SaveTarget>,
}

/// Where the user wants the highlights of a document to be saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    File,
    Copy(Copy),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub path: PathBuf,
    /// The copy as it was written.
    pub stamp: FileStamp,
    /// Tells apart what was saved into it.
    pub saved: u64,
}

/// SQLite has only signed numbers. Every bit is kept.
fn signed(number: u64) -> i64 {
    number.cast_signed()
}

fn number(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(0)
}

fn colour_number(Rgb([red, green, blue]): Rgb) -> u32 {
    u32::from_be_bytes([0, red, green, blue])
}

fn colour(row: &Row<'_>, column: usize) -> rusqlite::Result<Rgb> {
    let number: i64 = row.get(column)?;
    let [_, red, green, blue] = (number as u32).to_be_bytes();
    Ok(Rgb([red, green, blue]))
}

fn area_bytes(areas: &[Rect]) -> Vec<u8> {
    let sides = areas
        .iter()
        .flat_map(|area| [area.left, area.top, area.right, area.bottom]);
    sides.flat_map(f32::to_le_bytes).collect()
}

/// Leaves out what is no area.
fn areas_from(bytes: &[u8]) -> Vec<Rect> {
    let areas = bytes.as_chunks::<16>().0.iter().map(|area| {
        let side = |index: usize| {
            let bytes = area.as_chunks::<4>().0[index];
            f32::from_le_bytes(bytes)
        };
        Rect {
            left: side(0),
            top: side(1),
            right: side(2),
            bottom: side(3),
        }
    });
    let sane = |a: &Rect| {
        [a.left, a.top, a.right, a.bottom]
            .iter()
            .all(|s| s.is_finite())
    };
    areas.filter(sane).collect()
}

/// Of one whose colour cannot be read.
const UNKNOWN: Rgb = Rgb([255, 255, 0]);

/// Nothing also if it is no text.
fn maybe_text(row: &Row<'_>, column: usize) -> Option<String> {
    row.get(column).ok().flatten()
}

/// Reads three columns, from this one on.
fn words(row: &Row<'_>, first: usize) -> Option<Words> {
    Some(Words {
        text: maybe_text(row, first)?,
        before: maybe_text(row, first + 1).unwrap_or_default(),
        after: maybe_text(row, first + 2).unwrap_or_default(),
    })
}

fn add_lost(connection: &Connection, hash: FileHash, lost: &Lost) -> rusqlite::Result<()> {
    let add = "INSERT INTO lost_highlight \
               (hash, page, colour, in_file, note, words, before, after) \
               VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
    let words = lost.words.as_ref();
    connection.prepare(add)?.execute(params![
        hash.0,
        number(lost.page),
        colour_number(lost.colour),
        lost.in_file,
        lost.note,
        words.map(|words| &words.text),
        words.map(|words| &words.before),
        words.map(|words| &words.after),
    ])?;
    Ok(())
}

fn set_page(
    connection: &Connection,
    hash: FileHash,
    page: usize,
    content: Option<&PageOfHighlights>,
) -> rusqlite::Result<()> {
    let old = "DELETE FROM highlighted_page WHERE hash = ? AND page = ?";
    connection
        .prepare(old)?
        .execute(params![hash.0, number(page)])?;
    let Some(content) = content else {
        return Ok(());
    };
    let add = "INSERT INTO highlighted_page (hash, page, changed) VALUES (?, ?, ?)";
    let row = params![hash.0, number(page), content.changed];
    connection.prepare(add)?.execute(row)?;
    for (position, highlight) in content.highlights.iter().enumerate() {
        let add = "INSERT INTO highlight \
                   (hash, page, position, colour, areas, note, words, before, after) \
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)";
        let words = highlight.words.as_ref();
        connection.prepare(add)?.execute(params![
            hash.0,
            number(page),
            number(position),
            colour_number(highlight.colour),
            area_bytes(&highlight.areas),
            highlight.note,
            words.map(|words| &words.text),
            words.map(|words| &words.before),
            words.map(|words| &words.after),
        ])?;
    }
    Ok(())
}

fn set_lost(connection: &Connection, hash: FileHash, lost: &[Lost]) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM lost_highlight WHERE hash = ?", [hash.0])?;
    lost.iter()
        .try_for_each(|lost| add_lost(connection, hash, lost))
}

fn set_target(
    connection: &Connection,
    hash: FileHash,
    target: Option<&SaveTarget>,
) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM save_target WHERE hash = ?", [hash.0])?;
    let copy = match target {
        None => return Ok(()),
        Some(SaveTarget::File) => None,
        Some(SaveTarget::Copy(copy)) => Some(copy),
    };
    let add = "INSERT INTO save_target (hash, copy, bytes, modified, saved) \
               VALUES (?, ?, ?, ?, ?)";
    let row = params![
        hash.0,
        copy.map(|copy| path_bytes(&copy.path)),
        copy.map(|copy| signed(copy.stamp.bytes)),
        copy.map(|copy| copy.stamp.modified),
        copy.map(|copy| signed(copy.saved)),
    ];
    connection.execute(add, row)?;
    Ok(())
}

/// Everything about the highlights of a document. A value that makes no sense costs only itself: what
/// is not shown would be taken for not there, and be gone with the next change of its page.
fn read(connection: &Connection, hash: FileHash) -> Result<Highlights> {
    let mut found = Highlights::default();
    let pages = "SELECT page, changed FROM highlighted_page WHERE hash = ?";
    let mut pages = connection.prepare(pages)?;
    let mut rows = pages.query([hash.0])?;
    while let Some(row) = rows.next()? {
        let content = PageOfHighlights {
            changed: row.get(1).unwrap_or(true),
            highlights: Vec::new(),
        };
        if let Ok(page) = page(row, 0) {
            found.pages.insert(page, content);
        }
    }
    let highlights = "SELECT page, colour, areas, note, words, before, after FROM highlight \
                      WHERE hash = ? ORDER BY page, position";
    let mut highlights = connection.prepare(highlights)?;
    let mut rows = highlights.query([hash.0])?;
    while let Some(row) = rows.next()? {
        let areas = row.get::<_, Vec<u8>>(2).unwrap_or_default();
        let areas = areas_from(&areas);
        let (page, colour) = (page(row, 0), colour(row, 1).unwrap_or(UNKNOWN));
        let (note, words) = (maybe_text(row, 3), words(row, 4));
        match page {
            Ok(page) if !areas.is_empty() => {
                let new = PageOfHighlights {
                    changed: true,
                    highlights: Vec::new(),
                };
                let content = found.pages.entry(page).or_insert(new);
                content.highlights.push(Highlight {
                    areas,
                    colour,
                    note,
                    words,
                });
            }
            // It cannot be drawn, so it is looked for by its words, or listed as not found.
            page => found.lost.push(Lost {
                page: page.unwrap_or(0),
                colour,
                in_file: false,
                note,
                words,
            }),
        }
    }
    let lost = "SELECT page, colour, in_file, note, words, before, after FROM lost_highlight \
                WHERE hash = ? ORDER BY id";
    let mut lost = connection.prepare(lost)?;
    let lost = lost.query_map([hash.0], |row| {
        Ok(Lost {
            page: page(row, 0).unwrap_or(0),
            colour: colour(row, 1).unwrap_or(UNKNOWN),
            in_file: row.get(2).unwrap_or(false),
            note: maybe_text(row, 3),
            words: words(row, 4),
        })
    })?;
    for lost in lost {
        found.lost.push(lost?);
    }
    let target = "SELECT copy, bytes, modified, saved FROM save_target WHERE hash = ?";
    let target = connection.query_row(target, [hash.0], |row| {
        let copy: Option<Vec<u8>> = row.get(0)?;
        Ok(match copy {
            None => SaveTarget::File,
            Some(copy) => SaveTarget::Copy(Copy {
                path: path_from(copy),
                stamp: FileStamp {
                    bytes: row.get::<_, i64>(1)?.cast_unsigned(),
                    modified: row.get(2)?,
                },
                saved: row.get::<_, i64>(3)?.cast_unsigned(),
            }),
        })
    });
    // Without it the user is asked again.
    found.target = target.ok();
    Ok(found)
}

impl Store {
    pub fn highlights(&self, hash: FileHash) -> Result<Highlights> {
        read(&self.connection, hash)
    }

    /// Saves what these pages have now, or that nothing is known about them. The lost ones
    /// and the target are replaced if they are given.
    pub fn set_highlights(
        &mut self,
        hash: FileHash,
        pages: &BTreeMap<usize, Option<PageOfHighlights>>,
        lost: Option<&[Lost]>,
        target: Option<&SaveTarget>,
    ) -> Result<()> {
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        for (page, content) in pages {
            set_page(&change, hash, *page, content.as_ref())?;
        }
        if let Some(lost) = lost {
            set_lost(&change, hash, lost)?;
        }
        if target.is_some() {
            set_target(&change, hash, target)?;
        }
        Ok(change.commit()?)
    }

    /// Notes which document a file is now. If it was another one before, and nothing is
    /// known about the highlights of this one, those of the earlier one are to be looked
    /// for in it: they are added as lost ones, at once and in one step, so that none of them
    /// can get out of sight.
    pub fn remember_version(
        &mut self,
        path: &Path,
        stamp: FileStamp,
        hash: FileHash,
    ) -> Result<()> {
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        let before = "SELECT hash FROM file WHERE path = ?";
        let before = change.query_row(before, [path_bytes(path)], |row| row.get(0));
        // One that cannot be read is no earlier version.
        let before = before.ok().map(FileHash).filter(|old| *old != hash);
        if let Some(before) = before {
            let known = read(&change, hash)?;
            if known.pages.is_empty() && known.lost.is_empty() {
                let earlier = read(&change, before)?;
                let mut lost = earlier.lost;
                for (page, content) in earlier.pages {
                    lost.extend(content.highlights.into_iter().map(|highlight| Lost {
                        page,
                        colour: highlight.colour,
                        in_file: !content.changed,
                        note: highlight.note,
                        words: highlight.words,
                    }));
                }
                set_lost(&change, hash, &lost)?;
            }
        }
        remember(&change, path, stamp, hash)?;
        Ok(change.commit()?)
    }

    /// A document was written anew by this app, and `new` takes the place of `old` at this
    /// path. The place in it, what is pinned, the index, corrections and where to save go along. `highlights` is what
    /// it holds now. What is known about the old one stays, as there may be a copy of it.
    pub fn succeed(
        &mut self,
        (old, new): (FileHash, FileHash),
        path: &Path,
        stamp: FileStamp,
        highlights: &Highlights,
        has_outline: bool,
    ) -> Result<()> {
        let pins = self.pins(old)?;
        self.set_pins(new, &pins)?;
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        let place = "INSERT OR REPLACE INTO document (hash, view) \
                     SELECT ?, view FROM document WHERE hash = ?";
        change.execute(place, params![new.0, old.0])?;
        // The text is the same.
        let index = "INSERT OR REPLACE INTO paper_index (hash, rules, content) \
                     SELECT ?, rules, content FROM paper_index WHERE hash = ?";
        change.execute(index, params![new.0, old.0])?;
        // Nothing has moved, so they fit as they are.
        let corrections = "INSERT OR REPLACE INTO correction (hash, made, content) \
                           SELECT ?, made, content FROM correction WHERE hash = ?";
        change.execute(corrections, params![new.0, old.0])?;
        let outline = "INSERT OR REPLACE INTO outline (hash, content) \
                       SELECT ?, content FROM outline WHERE hash = ?";
        if has_outline {
            change.execute("DELETE FROM outline WHERE hash = ?", [new.0])?;
        } else {
            change.execute(outline, params![new.0, old.0])?;
        }
        change.execute("DELETE FROM highlighted_page WHERE hash = ?", [new.0])?;
        for (page, content) in &highlights.pages {
            set_page(&change, new, *page, Some(content))?;
        }
        set_lost(&change, new, &highlights.lost)?;
        set_target(&change, new, highlights.target.as_ref())?;
        remember(&change, path, stamp, new)?;
        Ok(change.commit()?)
    }
}

pub fn remember(
    connection: &Connection,
    path: &Path,
    stamp: FileStamp,
    hash: FileHash,
) -> rusqlite::Result<()> {
    let set = "INSERT OR REPLACE INTO file (path, bytes, modified, hash) VALUES (?, ?, ?, ?)";
    let bytes = i64::try_from(stamp.bytes).unwrap_or(i64::MAX);
    connection.execute(
        set,
        params![path_bytes(path), bytes, stamp.modified, hash.0],
    )?;
    Ok(())
}
