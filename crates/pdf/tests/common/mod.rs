//! Shared by the tests that use PDFium.
#![allow(dead_code)] // not every test uses all of it

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use frakreader_pdf::{Backend, Document, Pdfium};

/// The test runner uses several threads, but PDFium must only be used by one at a time.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    static PDFIUM: Mutex<()> = Mutex::new(());
    PDFIUM.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn fixture(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "../../fixtures", name]
        .iter()
        .collect()
}

pub fn open_path(path: &Path) -> Box<dyn Document> {
    let pdfium = Pdfium::load().expect("PDFium loads from vendor/ (see vendor.sha256)");
    pdfium.open(path, None).expect("the document opens")
}

pub fn open(name: &str) -> Box<dyn Document> {
    open_path(&fixture(name))
}

/// Writes a PDF with these objects, numbered from 1. The first is the catalogue.
pub fn made(name: &str, objects: &[String]) -> Box<dyn Document> {
    let mut bytes = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (number, object) in (1..).zip(objects) {
        offsets.push(bytes.len());
        bytes.extend(format!("{number} 0 obj\n{object}\nendobj\n").bytes());
    }
    let table = bytes.len();
    let count = objects.len() + 1;
    bytes.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    for offset in offsets {
        bytes.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    bytes.extend(
        format!("trailer\n<</Size {count}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n").bytes(),
    );
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).expect("the test folder is writable");
    open_path(&path)
}
