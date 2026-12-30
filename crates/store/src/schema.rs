//! The tables, and how an older database becomes a current one.

use rusqlite::{Connection, TransactionBehavior};

/// Step `n` turns version `n` into `n + 1`. Steps that have been released never change:
/// there are databases out there that were made by them.
pub const STEPS: &[&str] = &[
    "
    -- What a running or closed window had open. A window that runs holds a lock file.
    CREATE TABLE window (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        active INTEGER NOT NULL
    );
    CREATE TABLE tab (
        window INTEGER NOT NULL REFERENCES window (id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        path BLOB NOT NULL,
        view INTEGER REFERENCES view (id),
        PRIMARY KEY (window, position)
    );
    -- A place in a document. Points, except that `below` and the window are in physical
    -- pixels and `scale` is physical pixels per point.
    CREATE TABLE view (
        id INTEGER PRIMARY KEY,
        page INTEGER NOT NULL,
        x REAL NOT NULL,
        y REAL NOT NULL,
        below REAL NOT NULL,
        scale REAL NOT NULL,
        fit INTEGER NOT NULL,
        width INTEGER NOT NULL,
        height INTEGER NOT NULL,
        density REAL NOT NULL
    );
    -- Where the reader was last in each document, by the hash of its contents.
    CREATE TABLE document (
        hash BLOB PRIMARY KEY,
        view INTEGER NOT NULL REFERENCES view (id)
    ) WITHOUT ROWID;
    -- Saves reading a file again to find its hash.
    CREATE TABLE file (
        path BLOB PRIMARY KEY,
        bytes INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        hash BLOB NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE setting (
        name TEXT PRIMARY KEY,
        value REAL NOT NULL
    ) WITHOUT ROWID;
",
    "
    -- Quarter turns clockwise. Pages alone, in pairs, or in pairs after the first one.
    ALTER TABLE view ADD COLUMN turn INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE view ADD COLUMN spread INTEGER NOT NULL DEFAULT 0;
",
    "
    -- How a tab is joined with the next one: not at all, beside it, or above it. The share of
    -- the space that is its own, from 0 to 1.
    ALTER TABLE tab ADD COLUMN split INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE tab ADD COLUMN share REAL NOT NULL DEFAULT 0.5;
",
    "
    -- Pinned results of each document, by the hash of its contents, and the parts of its
    -- pages that they show, in points. Never what is written there: the document may have a
    -- password.
    CREATE TABLE pin (
        hash BLOB NOT NULL,
        position INTEGER NOT NULL,
        page INTEGER NOT NULL,
        x REAL,
        y REAL,
        PRIMARY KEY (hash, position)
    ) WITHOUT ROWID;
    CREATE TABLE pin_part (
        hash BLOB NOT NULL,
        position INTEGER NOT NULL,
        part INTEGER NOT NULL,
        page INTEGER NOT NULL,
        left REAL NOT NULL,
        top REAL NOT NULL,
        right REAL NOT NULL,
        bottom REAL NOT NULL,
        PRIMARY KEY (hash, position, part),
        FOREIGN KEY (hash, position) REFERENCES pin (hash, position) ON DELETE CASCADE
    ) WITHOUT ROWID;
",
    "
    -- Pages with highlights, by the hash of the document. If `changed`, the page has these
    -- instead of the ones in the document, also if there are none. Else it is only noted
    -- what the document holds, to find them again when it has been made anew.
    CREATE TABLE highlighted_page (
        hash BLOB NOT NULL,
        page INTEGER NOT NULL,
        changed INTEGER NOT NULL,
        PRIMARY KEY (hash, page)
    ) WITHOUT ROWID;
    -- The areas are numbers of 4 bytes, little end first: left, top, right and bottom of
    -- each, in points. In a document with a password, nothing of its text is saved: neither
    -- the words nor the note, of which it is only said that there is one.
    CREATE TABLE highlight (
        id INTEGER PRIMARY KEY,
        hash BLOB NOT NULL,
        page INTEGER NOT NULL,
        position INTEGER NOT NULL,
        colour INTEGER NOT NULL,
        areas BLOB NOT NULL,
        note TEXT,
        words TEXT,
        before TEXT,
        after TEXT,
        FOREIGN KEY (hash, page) REFERENCES highlighted_page (hash, page) ON DELETE CASCADE
    );
    CREATE INDEX highlight_place ON highlight (hash, page);
    -- Highlights of an earlier version of a document that have not been found in this one.
    -- `in_file` says that the earlier one held them itself.
    CREATE TABLE lost_highlight (
        id INTEGER PRIMARY KEY,
        hash BLOB NOT NULL,
        page INTEGER NOT NULL,
        colour INTEGER NOT NULL,
        in_file INTEGER NOT NULL,
        note TEXT,
        words TEXT,
        before TEXT,
        after TEXT
    );
    CREATE INDEX lost_highlight_place ON lost_highlight (hash);
    -- Where the highlights of a document are saved: into its own file, or into a copy. Of a
    -- copy it is known what it was like, and a fingerprint of what was saved into it.
    CREATE TABLE save_target (
        hash BLOB PRIMARY KEY,
        copy BLOB,
        bytes INTEGER,
        modified INTEGER,
        saved INTEGER
    ) WITHOUT ROWID;
",
    "
    -- What each document contains and what its references point to, as it was inferred by
    -- rules of this version. It can be built anew at any time. Never for a document with a
    -- password, as it holds much of the text.
    CREATE TABLE paper_index (
        hash BLOB PRIMARY KEY,
        rules INTEGER NOT NULL,
        content BLOB NOT NULL
    );
",
    "
    -- How sure the app was that a pinned result is what was meant, from 1 to 100, if it had
    -- to work that out. 0 if the document has a link to it.
    ALTER TABLE pin ADD COLUMN inferred INTEGER NOT NULL DEFAULT 0;
",
    "
    -- What the user has put right about a document, each by the time at which that was done, in
    -- nanoseconds since 1970. It is the user's work and cannot be made anew, unlike the index. Of a
    -- document with a password only places are saved, never a name, a number or other text.
    CREATE TABLE correction (
        hash BLOB NOT NULL,
        made INTEGER NOT NULL,
        content BLOB NOT NULL,
        PRIMARY KEY (hash, made)
    ) WITHOUT ROWID;
",
    "
    -- The outline of a document as the user has changed it, all of it. It is the user's work, like
    -- the corrections. Never for a document with a password, as it is text of it.
    CREATE TABLE outline (
        hash BLOB PRIMARY KEY,
        content BLOB NOT NULL
    );
",
];

pub fn version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Brings the database to the newest version, all at once or not at all.
pub fn upgrade(connection: &mut Connection, steps: &[&str]) -> rusqlite::Result<()> {
    if version(connection)? >= steps.len() as i64 {
        return Ok(());
    }
    let change = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another window may have done it while this one waited for its turn.
    let from = usize::try_from(version(&change)?).unwrap_or(0);
    for step in steps.iter().skip(from) {
        change.execute_batch(step)?;
    }
    change.pragma_update(None, "user_version", steps.len().max(from) as i64)?;
    change.commit()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_database_is_upgraded_and_keeps_its_data() {
        let mut connection = Connection::open_in_memory().unwrap();
        upgrade(&mut connection, STEPS).unwrap();
        let add = "INSERT INTO setting VALUES ('dark', 1)";
        connection.execute(add, []).unwrap();
        // What the next versions might bring.
        let mut steps = STEPS.to_vec();
        steps.push("ALTER TABLE setting ADD COLUMN note TEXT NOT NULL DEFAULT 'none'");
        steps.push("UPDATE setting SET note = 'new'");
        upgrade(&mut connection, &steps).unwrap();
        assert_eq!(version(&connection).unwrap(), steps.len() as i64);
        let read = "SELECT value, note FROM setting WHERE name = 'dark'";
        let row = connection.query_row(read, [], |row| Ok((row.get(0)?, row.get(1)?)));
        assert_eq!(row.unwrap(), (1.0, "new".to_owned()));
        // Again changes nothing, and a newer one is left alone.
        upgrade(&mut connection, &steps).unwrap();
        upgrade(&mut connection, STEPS).unwrap();
        assert_eq!(version(&connection).unwrap(), steps.len() as i64);
    }

    /// A place saved before pages could be turned.
    #[test]
    fn places_of_the_first_version_are_kept() {
        let mut connection = Connection::open_in_memory().unwrap();
        upgrade(&mut connection, &STEPS[..1]).unwrap();
        let add = "INSERT INTO view VALUES (7, 3, 0, 12.5, 0, 1.5, 1, 900, 800, 1)";
        connection.execute(add, []).unwrap();
        upgrade(&mut connection, STEPS).unwrap();
        let read = "SELECT page, y, turn, spread FROM view WHERE id = 7";
        let row = connection.query_row(read, [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        });
        assert_eq!(row.unwrap(), (3, 12.5, 0, 0));
    }

    /// Everything that a database without corrections holds is still there afterwards.
    #[test]
    fn corrections_come_to_an_older_database_without_loss() {
        let mut connection = Connection::open_in_memory().unwrap();
        let before = &STEPS[..7];
        upgrade(&mut connection, before).unwrap();
        let fill = "INSERT INTO pin (hash, position, page) VALUES (x'01', 0, 4); \
                    INSERT INTO paper_index VALUES (x'01', 10, x'0302'); \
                    INSERT INTO highlighted_page VALUES (x'01', 2, 1); \
                    INSERT INTO setting VALUES ('dark', 1);";
        connection.execute_batch(fill).unwrap();
        assert!(connection.prepare("SELECT * FROM correction").is_err());
        upgrade(&mut connection, STEPS).unwrap();
        let count = |table: &str| -> i64 {
            let count = format!("SELECT count(*) FROM {table}");
            connection.query_row(&count, [], |row| row.get(0)).unwrap()
        };
        let tables = ["pin", "paper_index", "highlighted_page", "setting"];
        assert_eq!(tables.map(count), [1; 4]);
        assert_eq!(count("correction"), 0);
    }

    /// The same for one without outlines that the user has changed.
    #[test]
    fn outlines_come_to_an_older_database_without_loss() {
        let mut connection = Connection::open_in_memory().unwrap();
        upgrade(&mut connection, &STEPS[..8]).unwrap();
        let fill = "INSERT INTO pin (hash, position, page) VALUES (x'01', 0, 4); \
                    INSERT INTO paper_index VALUES (x'01', 10, x'0302'); \
                    INSERT INTO highlighted_page VALUES (x'01', 2, 1); \
                    INSERT INTO correction VALUES (x'01', 5, x'0102'); \
                    INSERT INTO setting VALUES ('dark', 1);";
        connection.execute_batch(fill).unwrap();
        assert!(connection.prepare("SELECT * FROM outline").is_err());
        upgrade(&mut connection, STEPS).unwrap();
        let count = |table: &str| -> i64 {
            let count = format!("SELECT count(*) FROM {table}");
            connection.query_row(&count, [], |row| row.get(0)).unwrap()
        };
        let tables = [
            "pin",
            "paper_index",
            "highlighted_page",
            "correction",
            "setting",
        ];
        assert_eq!(tables.map(count), [1; 5]);
        assert_eq!(count("outline"), 0);
    }

    #[test]
    fn a_failed_upgrade_changes_nothing() {
        let mut connection = Connection::open_in_memory().unwrap();
        upgrade(&mut connection, STEPS).unwrap();
        let mut steps = STEPS.to_vec();
        steps.push("CREATE TABLE extra (a); INSERT INTO nowhere VALUES (1)");
        assert!(upgrade(&mut connection, &steps).is_err());
        assert_eq!(version(&connection).unwrap(), STEPS.len() as i64);
        assert!(connection.prepare("SELECT * FROM extra").is_err());
    }
}
