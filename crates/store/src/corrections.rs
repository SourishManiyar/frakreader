//! What the user has put right about a document, by the hash of its contents.
//!
//! Each is saved by itself: two windows may have the same document, and must not wipe out what
//! the other one has done.
//!
//! Unlike the index, this cannot be made anew. So whatever was once written must stay readable:
//! what changes gets another number for its [`FORMAT`], and the old one is still read.

use std::collections::BTreeMap;

use frakreader_model::{Anchor, Change, Correction, Identity, Quote, Was};
use rusqlite::{TransactionBehavior, params};

use crate::index::{Bytes, KINDS, Reader};
use crate::{FileHash, Result, Store};

const FORMAT: u8 = 1;

fn put_anchor(bytes: &mut Bytes, anchor: &Anchor) {
    bytes.place(&anchor.place);
    let Some(what) = &anchor.what else {
        bytes.byte(0);
        return;
    };
    let kind = KINDS.iter().position(|kind| Some(*kind) == what.kind);
    // 1 is an entry.
    bytes.number(kind.map_or(1, |kind| kind + 2));
    bytes.text(&what.name);
    bytes.text(&what.label);
}

fn put_anchors(bytes: &mut Bytes, anchors: &[Anchor]) {
    bytes.number(anchors.len());
    anchors.iter().for_each(|anchor| put_anchor(bytes, anchor));
}

fn to_bytes(change: &Change) -> Vec<u8> {
    let mut bytes = Bytes::default();
    bytes.byte(FORMAT);
    match change {
        Change::Proof { at, of } => {
            bytes.byte(0);
            bytes.place(at);
            put_anchors(&mut bytes, of);
        }
        Change::ProofEnd { at, end } => {
            bytes.byte(1);
            bytes.place(at);
            bytes.place(end);
        }
        Change::NewProof { at, of, end } => {
            bytes.byte(2);
            bytes.place(at);
            put_anchors(&mut bytes, of);
            bytes.place(end);
        }
        Change::StatementEnd { of, end } => {
            bytes.byte(3);
            put_anchor(&mut bytes, of);
            bytes.place(end);
        }
        Change::Need {
            of,
            on,
            part,
            needed,
        } => {
            bytes.byte(4);
            put_anchor(&mut bytes, of);
            put_anchor(&mut bytes, on);
            bytes.byte(part.is_some().into());
            bytes.text(part.as_deref().unwrap_or_default());
            bytes.byte((*needed).into());
        }
        Change::Reference {
            places,
            was,
            to,
            part,
            quote,
        } => {
            bytes.byte(5);
            bytes.places(places);
            match was {
                Was::Words => bytes.byte(0),
                Was::Reference(text) => {
                    bytes.byte(1);
                    bytes.text(text);
                }
                Was::Secret => bytes.byte(2),
            }
            put_anchors(&mut bytes, to.as_slice());
            bytes.text(part);
            bytes.byte(quote.is_some().into());
            if let Some(quote) = quote {
                bytes.text(&quote.before);
                bytes.text(&quote.words);
                bytes.text(&quote.after);
            }
        }
    }
    bytes.0
}

fn anchor(reader: &mut Reader<'_>) -> Option<Anchor> {
    let place = reader.place()?;
    let kind = match reader.number()? {
        0 => return Some(Anchor { place, what: None }),
        1 => None,
        kind => Some(*KINDS.get(kind - 2)?),
    };
    let what = Identity {
        kind,
        name: reader.text()?,
        label: reader.text()?,
    };
    let what = Some(what);
    Some(Anchor { place, what })
}

fn from_bytes(bytes: &[u8]) -> Option<Change> {
    let mut reader = Reader(bytes);
    if reader.byte()? != FORMAT {
        return None;
    }
    let change = match reader.byte()? {
        0 => Change::Proof {
            at: reader.place()?,
            of: reader.list(anchor)?,
        },
        1 => Change::ProofEnd {
            at: reader.place()?,
            end: reader.place()?,
        },
        2 => Change::NewProof {
            at: reader.place()?,
            of: reader.list(anchor)?,
            end: reader.place()?,
        },
        3 => Change::StatementEnd {
            of: anchor(&mut reader)?,
            end: reader.place()?,
        },
        4 => {
            let (of, on) = (anchor(&mut reader)?, anchor(&mut reader)?);
            let is_known = reader.byte()? == 1;
            let part = reader.text()?;
            let part = is_known.then_some(part);
            let needed = reader.byte()? == 1;
            Change::Need {
                of,
                on,
                part,
                needed,
            }
        }
        5 => {
            let places = reader.list(Reader::place)?;
            let was = match reader.byte()? {
                0 => Was::Words,
                1 => Was::Reference(reader.text()?),
                2 => Was::Secret,
                _ => return None,
            };
            let to = reader.list(anchor)?.pop();
            let part = reader.text()?;
            let quote = if reader.byte()? == 1 {
                Some(Quote {
                    before: reader.text()?,
                    words: reader.text()?,
                    after: reader.text()?,
                })
            } else {
                None
            };
            Change::Reference {
                places,
                was,
                to,
                part,
                quote,
            }
        }
        _ => return None,
    };
    reader.0.is_empty().then_some(change)
}

impl Store {
    /// What was put right in a document, the first one first. One that cannot be read stays
    /// where it is.
    pub fn corrections(&self, hash: FileHash) -> Result<Vec<Correction>> {
        let select = "SELECT made, content FROM correction WHERE hash = ? ORDER BY made";
        let mut select = self.connection.prepare(select)?;
        let mut rows = select.query([hash.0])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let (Ok(made), Ok(change)) = (row.get(0), row.get::<_, Vec<u8>>(1)) else {
                continue;
            };
            let change = from_bytes(&change);
            found.extend(change.map(|change| Correction { made, change }));
        }
        Ok(found)
    }

    /// Adds corrections, and takes others away, by when they were made. All others stay.
    pub fn change_corrections(
        &mut self,
        hash: FileHash,
        changes: &BTreeMap<i64, Option<Correction>>,
    ) -> Result<()> {
        let behaviour = TransactionBehavior::Immediate;
        let change = self.connection.transaction_with_behavior(behaviour)?;
        for (made, correction) in changes {
            match correction {
                Some(own) => {
                    let add = "INSERT OR REPLACE INTO correction (hash, made, content) \
                               VALUES (?, ?, ?)";
                    let row = params![hash.0, made, to_bytes(&own.change)];
                    change.prepare(add)?.execute(row)?;
                }
                None => {
                    let remove = "DELETE FROM correction WHERE hash = ? AND made = ?";
                    change.prepare(remove)?.execute(params![hash.0, made])?;
                }
            }
        }
        Ok(change.commit()?)
    }
}

#[cfg(test)]
mod tests {
    use frakreader_model::{FileStamp, Place, Rect, ThingKind};

    use super::*;
    use crate::{Highlights, open};

    fn place(page: usize) -> Place {
        Place {
            page,
            column: 1,
            area: Rect {
                left: 1.5,
                top: -2.0,
                right: 300.25,
                bottom: 9.0,
            },
        }
    }

    fn anchor(kind: Option<ThingKind>) -> Anchor {
        Anchor {
            place: place(3),
            what: Some(Identity {
                kind,
                name: "Secretlemma".into(),
                label: "Secret3.2".into(),
            }),
        }
    }

    fn all() -> Vec<Change> {
        let quote = Quote {
            before: "Secret before".into(),
            words: "Secret words".into(),
            after: "Secret after".into(),
        };
        let lemma = anchor(Some(ThingKind::Result));
        let reference = |was, to, quote| Change::Reference {
            places: vec![place(1), place(2)],
            was,
            to,
            part: "Secret part".into(),
            quote,
        };
        let mut all = vec![
            Change::Proof {
                at: place(300),
                of: vec![lemma.clone(), lemma.clone()],
            },
            Change::Proof {
                at: place(0),
                of: Vec::new(),
            },
            Change::ProofEnd {
                at: place(1),
                end: place(2),
            },
            Change::NewProof {
                at: place(1),
                of: vec![lemma.clone()],
                end: place(2),
            },
            Change::StatementEnd {
                of: lemma.clone(),
                end: place(4),
            },
            Change::Need {
                of: lemma.clone(),
                on: anchor(None),
                part: Some("Secret theorem 5".into()),
                needed: false,
            },
            reference(Was::Words, Some(anchor(None)), Some(quote)),
            reference(Was::Reference("Secret text".into()), None, None),
        ];
        all.extend(KINDS.map(|kind| Change::StatementEnd {
            of: anchor(Some(kind)),
            end: place(4),
        }));
        let bare: Vec<Change> = all.iter().cloned().map(Change::without_text).collect();
        all.extend(bare);
        all
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let name = format!("frakreader-corrections-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn numbered(changes: Vec<Change>) -> BTreeMap<i64, Option<Correction>> {
        let all = changes.into_iter().enumerate();
        let all = all.map(|(made, change)| {
            let made = 1_800_000_000_000_000_000 + made as i64;
            (made, Some(Correction { made, change }))
        });
        all.collect()
    }

    #[test]
    fn every_kind_comes_back_as_it_was() {
        for change in all() {
            let bytes = to_bytes(&change);
            assert_eq!(from_bytes(&bytes), Some(change));
            // Whatever is damaged makes no sense, but does no harm.
            for end in 0..bytes.len() {
                assert_eq!(from_bytes(&bytes[..end]), None);
            }
            for at in 0..bytes.len() {
                let mut bytes = bytes.clone();
                bytes[at] ^= 0xff;
                let _ = from_bytes(&bytes);
            }
        }
    }

    /// What was once written has to be readable for ever: this was written by the first version.
    #[test]
    fn the_first_format_stays_readable() {
        let bytes = [
            1, 4, 3, 1, 0, 0, 192, 63, 0, 0, 0, 192, 0, 32, 150, 67, 0, 0, 16, 65, 2, 1, b'L', 1,
            b'2', 3, 1, 0, 0, 192, 63, 0, 0, 0, 192, 0, 32, 150, 67, 0, 0, 16, 65, 1, 0, 2, b'1',
            b'2', 1, 1, b'x', 1,
        ];
        let what = |kind, name: &str, label: &str| Anchor {
            place: place(3),
            what: Some(Identity {
                kind,
                name: name.into(),
                label: label.into(),
            }),
        };
        let need = Change::Need {
            of: what(Some(ThingKind::Result), "L", "2"),
            on: what(None, "", "12"),
            part: Some("x".into()),
            needed: true,
        };
        assert_eq!(from_bytes(&bytes), Some(need));
    }

    #[test]
    fn two_windows_keep_what_the_other_one_has_done() {
        let folder = folder("two");
        let (mut one, mut two) = (open(&folder).store.unwrap(), open(&folder).store.unwrap());
        let hash = FileHash([7; 32]);
        let changes: Vec<_> = numbered(all()).into_iter().collect();
        let part = |range: std::ops::Range<usize>| changes[range].iter().cloned().collect();
        one.change_corrections(hash, &part(0..2)).unwrap();
        two.change_corrections(hash, &part(2..4)).unwrap();
        // The first one takes one of its own back.
        let back = BTreeMap::from([(changes[0].0, None)]);
        one.change_corrections(hash, &back).unwrap();
        let found = two.corrections(hash).unwrap();
        let wanted: Vec<_> = changes[1..4]
            .iter()
            .map(|(_, own)| own.clone().unwrap())
            .collect();
        assert_eq!(found, wanted);
        assert_eq!(two.corrections(FileHash([8; 32])).unwrap(), []);
        drop((one, two));
        let again = open(&folder).store.unwrap();
        assert_eq!(again.corrections(hash).unwrap(), wanted);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn they_go_along_when_the_app_writes_the_paper_anew() {
        let folder = folder("succeed");
        let mut store = open(&folder).store.unwrap();
        let (old, new) = (FileHash([1; 32]), FileHash([2; 32]));
        store.change_corrections(old, &numbered(all())).unwrap();
        let stamp = FileStamp {
            bytes: 1,
            modified: 1,
        };
        let path = std::path::Path::new("/papers/a.pdf");
        let none = Highlights::default();
        store
            .succeed((old, new), path, stamp, &none, false)
            .unwrap();
        let (before, after) = (
            store.corrections(old).unwrap(),
            store.corrections(new).unwrap(),
        );
        assert_eq!((before.len(), &before), (all().len(), &after));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// The whole file is looked through, not only what is read from it.
    #[test]
    fn of_a_paper_with_a_password_nothing_that_is_written_there_is_on_the_disk() {
        let on_disk = |changes: Vec<Change>, name| {
            let folder = folder(name);
            let mut store = open(&folder).store.unwrap();
            let hash = FileHash([1; 32]);
            store.change_corrections(hash, &numbered(changes)).unwrap();
            drop(store);
            let mut found = false;
            for file in std::fs::read_dir(&folder).unwrap() {
                let bytes = std::fs::read(file.unwrap().path()).unwrap_or_default();
                found |= bytes
                    .windows(6)
                    .any(|part| part.eq_ignore_ascii_case(b"secret"));
            }
            std::fs::remove_dir_all(folder).unwrap();
            found
        };
        assert!(on_disk(all(), "open"), "the test would see it");
        let bare = all().into_iter().map(Change::without_text).collect();
        assert!(!on_disk(bare, "secret"));
    }
}
