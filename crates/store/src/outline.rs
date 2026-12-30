//! The outline of a document as the user has changed it, by the hash of its contents.
//!
//! It is one piece, as each change may touch the levels of all others: of two windows that change that of
//! the same document at the same time, the last one wins.
//!
//! Like a correction it cannot be made anew, so whatever was once written must stay readable: what
//! changes gets another number for its [`FORMAT`], and the old one is still read.

use frakreader_model::{Destination, OutlineItem, Point, Target, WebAddress};
use rusqlite::{OptionalExtension, params};

use crate::index::{Bytes, Reader};
use crate::{FileHash, Result, Store};

const FORMAT: u8 = 1;

fn to_bytes(items: &[OutlineItem]) -> Vec<u8> {
    let mut bytes = Bytes::default();
    bytes.byte(FORMAT);
    bytes.number(items.len());
    for item in items {
        bytes.text(&item.title);
        bytes.number(item.level.into());
        match &item.target {
            None => bytes.byte(0),
            Some(Target::Web(address)) => {
                bytes.byte(1);
                bytes.text(address.as_str());
            }
            Some(Target::Page(Destination { page, point, zoom })) => {
                bytes.byte(2);
                bytes.number(*page);
                let mut sides = |sides: Option<&[f32]>| {
                    bytes.byte(sides.is_some().into());
                    for side in sides.unwrap_or_default() {
                        bytes.0.extend(side.to_le_bytes());
                    }
                };
                sides(
                    point
                        .map(|point| [point.x, point.y])
                        .as_ref()
                        .map(|own| &own[..]),
                );
                sides(zoom.as_ref().map(std::slice::from_ref));
            }
        }
    }
    bytes.0
}

fn item(reader: &mut Reader<'_>) -> Option<OutlineItem> {
    Some(OutlineItem {
        title: reader.text()?,
        level: reader.number()?.try_into().ok()?,
        target: match reader.byte()? {
            0 => None,
            1 => Some(Target::Web(WebAddress::new(&reader.text()?)?)),
            2 => Some(Target::Page(Destination {
                page: reader.number()?,
                point: match reader.byte()? {
                    0 => None,
                    _ => Some(Point {
                        x: reader.side()?,
                        y: reader.side()?,
                    }),
                },
                zoom: match reader.byte()? {
                    0 => None,
                    _ => Some(reader.side()?),
                },
            })),
            _ => return None,
        },
    })
}

fn from_bytes(bytes: &[u8]) -> Option<Vec<OutlineItem>> {
    let mut reader = Reader(bytes);
    if reader.byte()? != FORMAT {
        return None;
    }
    let items = reader.list(item)?;
    reader.0.is_empty().then_some(items)
}

impl Store {
    /// The outline of a document, if the user has changed it. One that cannot be read stays where it
    /// is.
    pub fn outline(&self, hash: FileHash) -> Result<Option<Vec<OutlineItem>>> {
        let select = "SELECT content FROM outline WHERE hash = ?";
        let mut select = self.connection.prepare(select)?;
        let content = select.query_row([hash.0], |row| row.get::<_, Vec<u8>>(0));
        Ok(content.optional()?.and_then(|bytes| from_bytes(&bytes)))
    }

    /// The user has changed it to this, or gone back to that of the document itself.
    pub fn set_outline(&mut self, hash: FileHash, items: Option<&[OutlineItem]>) -> Result<()> {
        match items {
            Some(items) => {
                let set = "INSERT OR REPLACE INTO outline (hash, content) VALUES (?, ?)";
                self.connection
                    .execute(set, params![hash.0, to_bytes(items)])?
            }
            None => {
                let remove = "DELETE FROM outline WHERE hash = ?";
                self.connection.execute(remove, [hash.0])?
            }
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use frakreader_model::FileStamp;

    use super::*;
    use crate::{Highlights, open};

    fn all() -> Vec<OutlineItem> {
        let page = |page, point: Option<(f32, f32)>, zoom| {
            Some(Target::Page(Destination {
                page,
                point: point.map(|(x, y)| Point { x, y }),
                zoom,
            }))
        };
        let web = WebAddress::new("https://example.org/a").map(Target::Web);
        assert!(web.is_some());
        let made = [
            ("1 Einführung", 0, page(0, None, None)),
            (
                "1.1 Über ∇ und \\alpha",
                1,
                page(300, Some((1.5, -2.25)), None),
            ),
            ("nowhere", 2, None),
            ("web", 1, web),
            ("near", 0, page(3, Some((0.0, 700.0)), Some(1.25))),
        ];
        let made = made.map(|(title, level, target)| OutlineItem {
            title: title.into(),
            level,
            target,
        });
        made.into()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let name = format!("frakreader-outline-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn it_comes_back_as_it_was_and_damage_does_no_harm() {
        for items in [all(), Vec::new()] {
            let bytes = to_bytes(&items);
            assert_eq!(from_bytes(&bytes), Some(items));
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
            1, 2, 1, b'A', 0, 2, 3, 1, 0, 0, 192, 63, 0, 0, 0, 192, 1, 0, 0, 192, 63, 1, b'B', 1, 0,
        ];
        let first = Destination {
            page: 3,
            point: Some(Point { x: 1.5, y: -2.0 }),
            zoom: Some(1.5),
        };
        let item = |title: &str, level, target| OutlineItem {
            title: title.into(),
            level,
            target,
        };
        let wanted = vec![item("A", 0, Some(Target::Page(first))), item("B", 1, None)];
        assert_eq!(from_bytes(&bytes), Some(wanted));
    }

    #[test]
    fn it_belongs_to_one_paper_and_goes_along_when_the_app_writes_that_anew() {
        let folder = folder("store");
        let mut store = open(&folder).store.unwrap();
        let (old, new) = (FileHash([1; 32]), FileHash([2; 32]));
        assert_eq!(store.outline(old).unwrap(), None);
        store.set_outline(old, Some(&all()[..2])).unwrap();
        store.set_outline(old, Some(&all())).unwrap();
        assert_eq!(store.outline(new).unwrap(), None);
        let stamp = FileStamp {
            bytes: 1,
            modified: 1,
        };
        let path = std::path::Path::new("/papers/a.pdf");
        let none = Highlights::default();
        store
            .succeed((old, new), path, stamp, &none, false)
            .unwrap();
        drop(store);
        let mut store = open(&folder).store.unwrap();
        assert_eq!(store.outline(new).unwrap(), Some(all()));
        // An outline without entries is one as well.
        store.set_outline(new, Some(&[])).unwrap();
        assert_eq!(store.outline(new).unwrap(), Some(Vec::new()));
        store.set_outline(new, None).unwrap();
        assert_eq!(store.outline(new).unwrap(), None);
        assert_eq!(store.outline(old).unwrap(), Some(all()));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
