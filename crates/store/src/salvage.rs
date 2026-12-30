//! Takes over what the user has made from a database that is damaged: highlights, corrections, outlines
//! and pins. All else can be made anew, such as an index, or is soon as it was, such as the open tabs.
//!
//! Each row is copied by itself, so that one that cannot be read costs no other.

use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, params_from_iter};

/// Those with rows that belong to others come after these. `file` says which paper a file was, so that
/// the highlights of a paper that is made anew are still looked for.
const TABLES: [&str; 9] = [
    "highlighted_page",
    "highlight",
    "lost_highlight",
    "save_target",
    "correction",
    "outline",
    "pin",
    "pin_part",
    "file",
];

fn columns(connection: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut names = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    names.query_map([], |row| row.get(1))?.collect()
}

/// Copies what can be read of a table, in this direction. After a row that cannot be read there is
/// nothing more, so what lies behind it is reached from the other end.
fn copy(from: &Connection, to: &Connection, table: &str, order: &str) -> rusqlite::Result<usize> {
    let known = columns(to, table)?;
    // An older version may not have all of them.
    let mut shared = columns(from, table)?;
    shared.retain(|name| known.contains(name));
    if shared.is_empty() {
        return Ok(0);
    }
    let names = shared.join(", ");
    let places = vec!["?"; shared.len()].join(", ");
    // Not through another index, which may be what is damaged.
    let mut all = from.prepare(&format!(
        "SELECT {names} FROM {table} NOT INDEXED ORDER BY {order}"
    ))?;
    let mut add = to.prepare(&format!(
        "INSERT OR IGNORE INTO {table} ({names}) VALUES ({places})"
    ))?;
    let mut rows = all.query([])?;
    let mut copied = 0;
    while let Ok(Some(row)) = rows.next() {
        let values = (0..shared.len()).map(|column| row.get::<_, Value>(column));
        if let Ok(values) = values.collect::<rusqlite::Result<Vec<_>>>() {
            copied += add.execute(params_from_iter(values)).unwrap_or(0);
        }
    }
    Ok(copied)
}

/// Adds to a new database what can be read of a damaged one, which is only read. Returns how many rows
/// that were, without those that say only where a file is.
pub fn salvage(damaged: &Path, new: &mut Connection) -> rusqlite::Result<usize> {
    let from = Connection::open_with_flags(damaged, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    // While rows are missing that others belong to.
    new.pragma_update(None, "foreign_keys", false)?;
    let change = new.transaction()?;
    let mut copied = 0;
    for table in TABLES {
        let key = match table {
            "highlight" | "lost_highlight" | "outline" => ["rowid", "rowid DESC"],
            "highlighted_page" => ["hash, page", "hash DESC, page DESC"],
            "correction" => ["hash, made", "hash DESC, made DESC"],
            "pin" => ["hash, position", "hash DESC, position DESC"],
            "pin_part" => [
                "hash, position, part",
                "hash DESC, position DESC, part DESC",
            ],
            "file" => ["path", "path DESC"],
            _ => ["hash", "hash DESC"],
        };
        for order in key {
            // One that cannot be read at all costs no other.
            let rows = copy(&from, &change, table, order).unwrap_or(0);
            copied += if table == "file" { 0 } else { rows };
        }
    }
    change.execute_batch(
        "INSERT OR IGNORE INTO highlighted_page (hash, page, changed)
             SELECT DISTINCT hash, page, 1 FROM highlight;
         DELETE FROM pin_part WHERE NOT EXISTS (SELECT 1 FROM pin
             WHERE pin.hash = pin_part.hash AND pin.position = pin_part.position);",
    )?;
    change.commit()?;
    new.pragma_update(None, "foreign_keys", true)?;
    Ok(copied)
}
