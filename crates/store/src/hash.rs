use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use frakreader_model::FileStamp;

/// Identifies a file by its contents, wherever it is and whatever it is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileHash(pub [u8; 32]);

const CHUNK: usize = 256 * 1024;

/// Reads a whole file. That takes about a millisecond for each megabyte, more if the disk
/// is slow, so it must not hold anything up. Gives nothing if the file changed meanwhile,
/// or if `go_on` said to stop.
pub fn hash_file(
    path: &Path,
    go_on: impl Fn() -> bool,
) -> io::Result<Option<(FileHash, FileStamp)>> {
    let before = FileStamp::of(path);
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        if !go_on() {
            return Ok(None);
        }
        match file.read(&mut chunk)? {
            0 => break,
            length => hasher.update(&chunk[..length]),
        };
    }
    let hash = FileHash(*hasher.finalize().as_bytes());
    let unchanged = before.filter(|_| before == FileStamp::of(path));
    Ok(unchanged.map(|stamp| (hash, stamp)))
}
