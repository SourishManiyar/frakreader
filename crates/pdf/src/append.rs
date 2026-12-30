//! What is added to the end of a PDF when its highlights or its outline are saved.
//!
//! PDFium can add changes to the end of a file, but writes everything again that it has
//! looked at, such as the fonts of the page: 340 KB for one highlight in a paper of 31 pages. This keeps
//! only the objects that differ from what PDFium writes without any change. It also says in
//! the appearance of a highlight that it is multiplied with the page: PDFium leaves that out,
//! and then some readers paint the colour over the words.
//!
//! PDFium cannot write an outline. But it writes any text into an annotation that it makes, encoded
//! and in a file with a password also encrypted, as an object with a number of its own. So the entries
//! are made as annotations, and here each becomes an entry of the outline with the same number. The page
//! they were made on stays as it is.
//!
//! Nothing here reads PDF in general. It reads what PDFium has just written, and gives up
//! at anything else. The result is opened and compared before it is used (`check.rs`).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Seek};
use std::ops::Range;

use crate::unpack::unpack;

/// Named in the appearance of our highlights, see `raw::appearance`.
pub const MULTIPLY: &str = "frakreaderMultiply";

#[derive(Clone, Debug, PartialEq)]
struct Object {
    number: u32,
    generation: u32,
    /// From its number to the next object.
    bytes: Range<usize>,
}

/// How the places of the objects are listed. It has to stay the way of the old file.
#[derive(Clone, Debug, PartialEq)]
enum Listed {
    /// A table, and the dictionary after it.
    Table(Range<usize>),
    /// A stream with this number, and its dictionary.
    Stream(u32, Range<usize>),
}

/// What PDFium has added to a file.
pub struct Section {
    /// How long the old file is.
    start: u64,
    bytes: Vec<u8>,
    objects: Vec<Object>,
    /// Numbers that are no longer used, with their generation.
    free: Vec<(u32, u32)>,
    listed: Listed,
}

/// Where an object is in the new file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    /// It is not used.
    Free,
    At(u64),
    /// In the object with this number, which holds several, and there the one with this number.
    Packed(u32, u16),
}

/// The number of each object, its generation, and where it is.
type Places = Vec<(u32, u32, Place)>;

/// What has to be known of a file before something is added to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Old {
    /// It packs objects together, as papers made by LaTeX do. What is changed has to be packed as well
    /// then: MuPDF, when it has to repair a file that is damaged somewhere, takes what is packed for
    /// newer than what is not, and would show the page as it was before.
    pub packs: bool,
    /// Each object in it can be read. If one cannot, programs that go through the file from its
    /// beginning, to repair it, leave out all that follows, and with it what is added.
    pub is_whole: bool,
    /// The highest number of an object that is not packed. What is new needs a higher one: a damaged file
    /// may have more than it says.
    highest: u32,
}

/// Larger files are not looked at in this way, as they are held in memory for it. Scanned books are so
/// large, and seldom pack anything.
const MOST: u64 = 1 << 28;

/// Whether each object is where the lists of the file say, from the last list to the first one. A program
/// that finds another one there makes a list of its own, and may take an old object for the latest.
fn are_places_right(bytes: &[u8]) -> bool {
    // Some files have something in front of them, and count from where they begin.
    let start = find(&bytes[..bytes.len().min(1024)], b"%PDF-").unwrap_or(0);
    let bytes = &bytes[start..];
    let is_there = |number: u32, generation: u32, at: usize| {
        let mut words = Words(bytes, at);
        words.number() == Some(number)
            && words.number() == Some(generation)
            && words.next().is_some_and(|word| word.starts_with(b"obj"))
    };
    let last = b"startxref";
    let Some(end) = bytes.windows(last.len()).rposition(|own| own == last) else {
        return false;
    };
    let mut next: Option<usize> = Words(bytes, end + last.len()).number();
    let mut seen = HashSet::new();
    if next.is_none() {
        return false;
    }
    while let Some(list) = next {
        // One that leads to itself.
        if !seen.insert(list) {
            return false;
        }
        let places = if bytes
            .get(list..)
            .is_some_and(|own| own.starts_with(b"xref"))
        {
            table(bytes, list)
        } else {
            let is_own =
                |own: &Places| own.contains(&(number_at(bytes, list), 0, Place::At(list as u64)));
            stream(bytes, list).filter(|(places, _)| is_own(places))
        };
        let Some((places, before)) = places else {
            return false;
        };
        let is_right = |(number, generation, place): &(u32, u32, Place)| match place {
            Place::At(at) => {
                usize::try_from(*at).is_ok_and(|at| is_there(*number, *generation, at))
            }
            Place::Free | Place::Packed(..) => true,
        };
        if !places.iter().all(is_right) {
            return false;
        }
        next = before;
    }
    true
}

fn number_at(bytes: &[u8], at: usize) -> u32 {
    Words(bytes, at).number().unwrap_or(u32::MAX)
}

/// The value of an entry of the dictionary that begins at or after this place, and the end of it.
type Dictionary<'a> = (Vec<(&'a [u8], Range<usize>)>, usize);

fn dictionary_after(bytes: &[u8], at: usize) -> Option<Dictionary<'_>> {
    let open = at + find(bytes.get(at..)?, b"<<")?;
    let end = end_of_value(bytes, open)?;
    Some((entries_of(bytes, open..end)?, end))
}

/// What a table of places says, and where the one before it is.
fn table(bytes: &[u8], list: usize) -> Option<(Places, Option<usize>)> {
    let mut words = Words(bytes, list + 4);
    let mut places = Vec::new();
    loop {
        let word = words.next()?;
        if word.starts_with(b"trailer") {
            let (names, _) = dictionary_after(bytes, words.1 - word.len())?;
            let before = names.iter().find(|(name, _)| *name == b"/Prev");
            let before =
                before.map(|(name, own)| Words(&bytes[..own.end], own.start + name.len()).number());
            // Nothing is missing if it is not there, but if it is there it has to be a number.
            return match before {
                Some(None) => None,
                before => Some((places, before.flatten())),
            };
        }
        let first: u32 = std::str::from_utf8(word).ok()?.parse().ok()?;
        for number in 0..words.number::<u32>()? {
            let (at, generation) = (words.number()?, words.number()?);
            let place = match words.next()? {
                // Some programs write this for one that is not used.
                b"n" if at == 0 => Place::Free,
                b"n" => Place::At(at),
                b"f" => Place::Free,
                _ => return None,
            };
            places.push((first.checked_add(number)?, generation, place));
        }
    }
}

/// Whether this names ways to pack that exist, but for the one that is known here. Another name is a damaged
/// one, and a program that comes across it makes a list of its own.
fn is_other_packing(filter: &[u8]) -> bool {
    const OTHERS: [&[u8]; 9] = [
        b"ASCIIHexDecode",
        b"AHx",
        b"ASCII85Decode",
        b"A85",
        b"LZWDecode",
        b"LZW",
        b"RunLengthDecode",
        b"FlateDecode",
        b"Crypt",
    ];
    let names = filter.trim_ascii();
    let names = names.strip_prefix(b"[").unwrap_or(names);
    let names = names.strip_suffix(b"]").unwrap_or(names);
    let mut names = names.split(|byte| *byte == b'/');
    names.next().is_some_and(|own| own.trim_ascii().is_empty())
        && names.all(|own| OTHERS.contains(&own.trim_ascii()))
}

/// The same for one that is a stream.
fn stream(bytes: &[u8], list: usize) -> Option<(Places, Option<usize>)> {
    const LONGEST: usize = 1 << 26;
    let (names, end) = dictionary_after(bytes, list)?;
    let value = |wanted: &[u8]| {
        let (name, range) = names.iter().find(|(name, _)| *name == wanted)?;
        Some(&bytes[range.start + name.len()..range.end])
    };
    let numbers = |name| -> Option<Vec<usize>> {
        let list = std::str::from_utf8(value(name)?).ok()?.trim();
        let list = list.strip_prefix('[')?.strip_suffix(']')?;
        list.split_whitespace()
            .map(|own| own.parse().ok())
            .collect()
    };
    let before = match value(b"/Prev") {
        Some(own) => Some(Words(own, 0).number()?),
        None => None,
    };
    let data = end + find(bytes.get(end..)?, b"stream")? + 6;
    let data = &bytes[data..data + find(&bytes[data..], b"endstream")?];
    let data = data.strip_prefix(b"\r").unwrap_or(data);
    let data = data.strip_prefix(b"\n").unwrap_or(data);
    let unpacked = match value(b"/Filter").map(<[u8]>::trim_ascii) {
        Some(b"/FlateDecode" | b"[/FlateDecode]") => unpack(data, LONGEST)?,
        None => data.to_vec(),
        Some(other) => {
            if !is_other_packing(other) {
                return None;
            }
            return Some((
                vec![(number_at(bytes, list), 0, Place::At(list as u64))],
                before,
            ));
        }
    };
    let [kind, first, second] = numbers(b"/W")?[..] else {
        return None;
    };
    let wide = kind.checked_add(first)?.checked_add(second)?;
    let size: usize = Words(value(b"/Size")?, 0).number()?;
    let index = numbers(b"/Index").unwrap_or_else(|| vec![0, size]);
    // Each row may be told as the difference to the one before.
    let rows = match value(b"/DecodeParms") {
        Some(parameters) => {
            let open = find(parameters, b"<<")?;
            let own = entries_of(parameters, open..end_of_value(parameters, open)?)?;
            let number = |wanted: &[u8]| {
                let (name, range) = own.iter().find(|(name, _)| *name == wanted)?;
                Words(&parameters[..range.end], range.start + name.len()).number::<usize>()
            };
            match number(b"/Predictor").unwrap_or(1) {
                1 => unpacked,
                12 if number(b"/Columns") == Some(wide) => summed(&unpacked, wide)?,
                _ => {
                    return Some((
                        vec![(number_at(bytes, list), 0, Place::At(list as u64))],
                        before,
                    ));
                }
            }
        }
        None => unpacked,
    };
    if wide == 0 {
        return None;
    }
    let mut rows = rows.chunks_exact(wide);
    let mut places = Vec::new();
    for part in index.as_chunks::<2>().0 {
        for number in part[0]..part[0].checked_add(part[1])? {
            let row = rows.next()?;
            let value = |from: usize, long: usize| {
                let own = &row[from..from + long];
                own.iter()
                    .fold(0u64, |sum, byte| sum << 8 | u64::from(*byte))
            };
            let (at, more) = (value(kind, first), value(kind + first, second));
            let place = match if kind == 0 { 1 } else { value(0, kind) } {
                0 => Place::Free,
                1 => Place::At(at),
                2 => Place::Packed(u32::try_from(at).ok()?, u16::try_from(more).ok()?),
                _ => return None,
            };
            let generation = if matches!(place, Place::At(_)) {
                more
            } else {
                0
            };
            places.push((
                u32::try_from(number).ok()?,
                u32::try_from(generation).ok()?,
                place,
            ));
        }
    }
    Some((places, before))
}

/// Rows of which each byte is the difference to the one above it. The first byte of a row says so.
fn summed(bytes: &[u8], wide: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    for row in bytes.chunks_exact(wide + 1) {
        let (2, above) = (row[0], out.len().checked_sub(wide)) else {
            return None;
        };
        for (at, byte) in row[1..].iter().enumerate() {
            let before = above.map_or(0, |above| out[above + at]);
            out.push(byte.wrapping_add(before));
        }
    }
    Some(out)
}

/// The first of the two numbers at the end of this, as in "7 0".
fn number_before(bytes: &[u8]) -> Option<u32> {
    let tail = &bytes[bytes.len().saturating_sub(24)..];
    let mut words = tail
        .rsplit(|byte| is_space(*byte))
        .filter(|word| !word.is_empty());
    let digits = words.nth(1)?;
    let start = digits.iter().rposition(|byte| !byte.is_ascii_digit());
    let digits = &digits[start.map_or(0, |at| at + 1)..];
    std::str::from_utf8(digits).ok()?.parse().ok()
}

/// Whether objects that are packed together can be unpacked. With a wrong byte in them, the numbers of the
/// objects may be wrong as well, and stand for those that are added.
fn is_sound(dictionary: &[u8], stream: &[u8]) -> bool {
    /// They are some kilobytes long.
    const LONGEST: usize = 1 << 26;
    let start = find(dictionary, b"<<").unwrap_or(0);
    let Some(names) = entries_of(dictionary, start..dictionary.len()) else {
        return false;
    };
    let filter = names.iter().find(|(name, _)| *name == b"/Filter");
    let filter = filter.map(|(name, range)| &dictionary[range.start + name.len()..range.end]);
    let filter = filter.map(|own| own.trim_ascii());
    // Other ways to pack are rare, and not known here.
    if !matches!(
        filter,
        Some(b"/FlateDecode" | b"[/FlateDecode]" | b"[ /FlateDecode ]")
    ) {
        return filter.is_none_or(is_other_packing);
    }
    let data = find(stream, b"stream").map_or(&[][..], |at| &stream[at + 6..]);
    let data = data.strip_prefix(b"\r").unwrap_or(data);
    unpack(data.strip_prefix(b"\n").unwrap_or(data), LONGEST).is_some()
}

impl Old {
    pub fn read(mut file: &File) -> io::Result<Self> {
        let mut bytes = Vec::new();
        file.rewind()?;
        if file.metadata()?.len() <= MOST {
            file.read_to_end(&mut bytes)?;
        }
        Ok(Self::of(&bytes))
    }

    fn of(bytes: &[u8]) -> Self {
        let mut old = Self::looked_through(bytes);
        old.is_whole &= bytes.is_empty() || are_places_right(bytes);
        old
    }

    fn looked_through(bytes: &[u8]) -> Self {
        let mut old = Self {
            packs: false,
            is_whole: true,
            highest: 0,
        };
        let mut packed = Vec::new();
        let mut at = 0;
        // Each begins with "7 0 obj".
        while let Some(found) = find(&bytes[at..], b" obj") {
            let start = at + found + 4;
            at = start;
            let is_object = bytes[..start - 4].last().is_some_and(u8::is_ascii_digit);
            let goes_on = bytes
                .get(start)
                .is_some_and(|own| own.is_ascii_alphanumeric());
            if !is_object || goes_on {
                continue;
            }
            old.highest = old
                .highest
                .max(number_before(&bytes[..start - 4]).unwrap_or(0));
            let end = end_of_value(bytes, start);
            let next = end.and_then(|end| Words(bytes, end).next());
            let Some((end, next)) = end.zip(next) else {
                old.is_whole = false;
                return old;
            };
            // Without its end it is still read, if the next one begins there.
            let is_end = next.starts_with(b"endobj") || next[0].is_ascii_digit() || next[0] == b'%';
            let is_stream = next.starts_with(b"stream");
            old.is_whole &= is_end || is_stream;
            at = end;
            if !is_stream {
                continue;
            }
            // What is in there may look like anything.
            let Some(long) = find(&bytes[end..], b"endstream") else {
                old.is_whole = false;
                return old;
            };
            at += long;
            if find(&bytes[start..end], b"/ObjStm").is_some() {
                old.packs = true;
                packed.push((start..end, end..at));
            }
        }
        // In a file with a password they are encrypted as well.
        if find(bytes, b"/Encrypt").is_none() {
            let mut packed = packed.into_iter();
            old.is_whole &=
                packed.all(|(dictionary, stream)| is_sound(&bytes[dictionary], &bytes[stream]));
        }
        old
    }
}

/// What PDFium writes although nothing has changed.
pub struct Unchanged {
    /// The contents of objects, by their number.
    objects: HashMap<u32, u64>,
    /// New objects have this number or a higher one.
    first_new: u32,
}

/// Marks what is to become an entry, or the outline itself. Names are never encrypted.
pub const ENTRY: &str = "frakreaderEntry";

/// An entry of an outline that is written. Its title is known already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub level: u16,
    pub is_folded: bool,
    pub to: To,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    Nowhere,
    /// The address was given to PDFium.
    Web,
    /// A page, and the place on it in its own coordinates with the zoom, if there is one.
    Page(usize, Option<((f32, f32), Option<f32>)>),
}

/// The objects of an outline that belong together: its parent, those beside it, and those below.
#[derive(Clone, Debug, Default, PartialEq)]
struct Family {
    parent: usize,
    previous: Option<usize>,
    next: Option<usize>,
    first: Option<usize>,
    last: Option<usize>,
    /// How many entries are seen below it once it is unfolded.
    seen: usize,
}

/// The outline itself is number 0, and the entries follow. Each is at most one level deeper than the
/// one before.
fn families(entries: &[Entry]) -> Vec<Family> {
    let mut all = vec![Family::default(); entries.len() + 1];
    // The last one on each level, down to the one before this.
    let mut above = vec![0];
    for (at, entry) in entries.iter().enumerate() {
        let (own, level) = (at + 1, usize::from(entry.level));
        let before = above.get(level + 1).copied();
        above.truncate(level + 1);
        let parent = above.last().copied().unwrap_or(0);
        all[own].parent = parent;
        all[own].previous = before;
        match before {
            Some(before) => all[before].next = Some(own),
            None => all[parent].first = Some(own),
        }
        all[parent].last = Some(own);
        above.push(own);
    }
    // From the last one on, so that those below are known before.
    for own in (1..all.len()).rev() {
        let hidden = entries[own - 1].is_folded;
        let seen = 1 + if hidden { 0 } else { all[own].seen };
        let parent = all[own].parent;
        all[parent].seen += seen;
    }
    all
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|part| part == what)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\r' | b'\n' | b'\t' | 0 | 12)
}

/// Takes numbers and words apart that have spaces between them.
struct Words<'a>(&'a [u8], usize);

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a [u8]> {
        let rest = &self.0[self.1.min(self.0.len())..];
        let start = rest.iter().position(|byte| !is_space(*byte))?;
        let word = &rest[start..];
        let end = word.iter().position(|byte| is_space(*byte));
        let word = &word[..end.unwrap_or(word.len())];
        self.1 += start + word.len();
        Some(word)
    }

    fn number<T: std::str::FromStr>(&mut self) -> Option<T> {
        std::str::from_utf8(self.next()?).ok()?.parse().ok()
    }
}

/// The end of the value that starts here: of a number, name, text, list or dictionary. For
/// two numbers and an `R`, that of the first number.
fn end_of_value(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;
    // What is open: lists and dictionaries, each closed by its own kind.
    let mut inside: Vec<u8> = Vec::new();
    loop {
        at += bytes.get(at..)?.iter().position(|byte| !is_space(*byte))?;
        match bytes[at] {
            b'(' => {
                let mut open = 0u32;
                loop {
                    match bytes.get(at)? {
                        b'\\' => at += 1,
                        b'(' => open += 1,
                        b')' => open -= 1,
                        _ => {}
                    }
                    at += 1;
                    if open == 0 {
                        break;
                    }
                }
            }
            b'<' if bytes.get(at + 1) == Some(&b'<') => {
                inside.push(b'<');
                at += 2;
            }
            b'>' if bytes.get(at + 1) == Some(&b'>') => {
                (inside.pop()? == b'<').then_some(())?;
                at += 2;
            }
            b'<' => at += bytes[at..].iter().position(|byte| *byte == b'>')? + 1,
            b'[' => {
                inside.push(b'[');
                at += 1;
            }
            b']' => {
                (inside.pop()? == b'[').then_some(())?;
                at += 1;
            }
            _ => {
                let ends = |byte: &u8| is_space(*byte) || b"()<>[]/".contains(byte);
                let length = bytes[at + 1..].iter().position(ends);
                at += 1 + length.unwrap_or(bytes.len() - at - 1);
            }
        }
        if inside.is_empty() {
            return Some(at);
        }
    }
}

/// The names in a dictionary, without those of dictionaries in it, each with the place of
/// the name and its value.
fn entries_of(bytes: &[u8], dictionary: Range<usize>) -> Option<Vec<(&[u8], Range<usize>)>> {
    let inside = dictionary.start + 2..dictionary.end.checked_sub(2)?;
    let mut entries: Vec<(&[u8], Range<usize>)> = Vec::new();
    let mut at = inside.start;
    // What is damaged may go on behind the end.
    while let Some(space) = bytes
        .get(at..inside.end)?
        .iter()
        .position(|b| !is_space(*b))
    {
        at += space;
        if bytes[at] != b'/' {
            return None;
        }
        let name = at..end_of_value(bytes, at)?;
        at = name.end;
        // A value goes on until the next name, as in "7 0 R".
        loop {
            at = end_of_value(bytes, at)?;
            let rest = bytes.get(at..inside.end)?.iter();
            let next = rest.copied().find(|byte| !is_space(*byte));
            if next.is_none_or(|next| next == b'/') {
                break;
            }
        }
        entries.push((&bytes[name.clone()], name.start..at));
    }
    Some(entries)
}

impl Section {
    /// Reads what PDFium has added to a file of `start` bytes. Nothing if it does not look
    /// as expected.
    pub fn read(start: u64, bytes: Vec<u8>) -> Option<Self> {
        let place = |at: u64| usize::try_from(at.checked_sub(start)?).ok();
        let tail = bytes.len().saturating_sub(64);
        let last = tail + find(&bytes[tail..], b"startxref")?;
        let list = place(Words(&bytes, last + 9).number()?)?;
        let mut objects = Vec::new();
        let mut free = Vec::new();
        let listed = if bytes.get(list..)?.starts_with(b"xref") {
            let mut words = Words(&bytes, list + 4);
            loop {
                let word = words.next()?;
                if word == b"trailer" {
                    break;
                }
                let first: u32 = std::str::from_utf8(word).ok()?.parse().ok()?;
                let count: u32 = words.number()?;
                for number in first..first.checked_add(count)? {
                    let (at, generation) = (words.number()?, words.number()?);
                    match words.next()? {
                        b"n" => objects.push((number, generation, place(at)?)),
                        b"f" => free.push((number, generation)),
                        _ => return None,
                    }
                }
            }
            let open = words.1 + find(&bytes[words.1..], b"<<")?;
            Listed::Table(open..end_of_value(&bytes, open)?)
        } else {
            let mut words = Words(&bytes, list);
            let number = words.number()?;
            let open = list + find(&bytes[list..], b"<<")?;
            let dictionary = open..end_of_value(&bytes, open)?;
            let names = entries_of(&bytes, dictionary.clone())?;
            let value = |name: &[u8]| {
                let (_, range) = names.iter().find(|(known, _)| *known == name)?;
                Some(&bytes[range.start + name.len()..range.end])
            };
            let numbers = |name| -> Option<Vec<u32>> {
                let list = std::str::from_utf8(value(name)?).ok()?.trim();
                let list = list.strip_prefix('[')?.strip_suffix(']')?;
                list.split_whitespace().map(|n| n.parse().ok()).collect()
            };
            if numbers(b"/W")? != [0, 4, 1] || value(b"/Filter").is_some() {
                return None;
            }
            let data = dictionary.end + find(&bytes[dictionary.end..], b"stream")? + 6;
            let line = bytes[data..].iter().position(|byte| *byte == b'\n')?;
            let mut places = bytes[data + line + 1..last].as_chunks::<5>().0.iter();
            for part in numbers(b"/Index")?.as_chunks::<2>().0 {
                for object in part[0]..part[0].checked_add(part[1])? {
                    let [a, b, c, d, generation] = *places.next()?;
                    let at = u32::from_be_bytes([a, b, c, d]);
                    if object != number {
                        objects.push((object, generation.into(), place(at.into())?));
                    }
                }
            }
            Listed::Stream(number, dictionary)
        };
        objects.sort_by_key(|(_, _, at)| *at);
        let ends = objects.iter().skip(1).map(|(_, _, at)| *at).chain([list]);
        let ends: Vec<usize> = ends.collect();
        let objects = objects.iter().zip(ends).map(|(object, end)| {
            let (number, generation, at) = *object;
            // Each says itself which one it is.
            let named = bytes
                .get(at..end)?
                .starts_with(format!("{number} ").as_bytes());
            named.then_some(Object {
                number,
                generation,
                bytes: at..end,
            })
        });
        let objects: Option<Vec<Object>> = objects.collect();
        Some(Self {
            start,
            objects: objects?,
            free,
            listed,
            bytes,
        })
    }

    /// Nothing if it does not say how many objects there are.
    pub fn unchanged(&self) -> Option<Unchanged> {
        let objects = self.objects.iter();
        let each = objects.map(|o| (o.number, fingerprint(&self.bytes[o.bytes.clone()])));
        let first_new = match &self.listed {
            // It is the only new one.
            Listed::Stream(number, _) => *number,
            Listed::Table(trailer) => Words(self.value(trailer.clone(), b"/Size")?, 0).number()?,
        };
        Some(Unchanged {
            objects: each.collect(),
            first_new,
        })
    }

    /// Whether an object is new, but the old file has one with this number, although it does not say so.
    fn is_taken(&self, number: u32, before: &Unchanged, old: Old) -> bool {
        (before.first_new..=old.highest).contains(&number)
    }

    /// The same without the objects that were written like this `before`. Nothing if one of
    /// them is not understood.
    pub fn without(&self, before: &Unchanged, old: Old) -> Option<Vec<u8>> {
        // The old file may not end with a new line.
        let mut out = b"\n".to_vec();
        let mut places: Places = Vec::new();
        let mut packed: Vec<(u32, &[u8])> = Vec::new();
        // PDFium may have given this a number, which the old file does not know.
        let encryption = self.value(self.trailer(), b"/Encrypt").and_then(reference);
        for object in &self.objects {
            let bytes = &self.bytes[object.bytes.clone()];
            let is_same = before.objects.get(&object.number) == Some(&fingerprint(bytes));
            if is_same && encryption != Some(object.number) {
                continue;
            }
            let is_old = before.objects.contains_key(&object.number);
            if let (true, true, Some(value)) = (old.packs, is_old, self.packable(object)) {
                packed.push((object.number, value));
                continue;
            }
            if self.is_taken(object.number, before, old) {
                return None;
            }
            let at = self.start + out.len() as u64;
            places.push((object.number, object.generation, Place::At(at)));
            if is_old {
                out.extend_from_slice(bytes);
            } else {
                out.extend(multiplied(bytes)?);
            }
        }
        let size = self.pack(&mut out, &mut places, &packed)?;
        self.list(&mut out, places, size)?;
        Some(out)
    }

    /// What an object is, if it may be packed: no stream, and in a file without a password, as what is
    /// packed is encrypted together.
    fn packable(&self, object: &Object) -> Option<&[u8]> {
        let Listed::Stream(_, trailer) = &self.listed else {
            return None;
        };
        if object.generation != 0 || self.named(trailer.clone(), b"/Encrypt").is_some() {
            return None;
        }
        let bytes = &self.bytes[object.bytes.clone()];
        let start = find(bytes, b"obj")? + 3;
        let end = end_of_value(bytes, start)?;
        Words(bytes, end)
            .next()?
            .starts_with(b"endobj")
            .then_some(&bytes[start..end])
    }

    /// Writes these objects together as a new one. Its number is higher than all others, so that a
    /// program that unpacks one after the other takes this one last. Returns the number after it, if
    /// there is anything to write.
    fn pack(
        &self,
        out: &mut Vec<u8>,
        places: &mut Places,
        packed: &[(u32, &[u8])],
    ) -> Option<Option<u32>> {
        let Listed::Stream(_, trailer) = &self.listed else {
            return Some(None);
        };
        if packed.is_empty() {
            return Some(None);
        }
        let own: u32 = Words(self.value(trailer.clone(), b"/Size")?, 0).number()?;
        let (mut list, mut content) = (String::new(), Vec::new());
        for (index, (number, value)) in packed.iter().enumerate() {
            list += &format!("{number} {} ", content.len());
            content.extend_from_slice(value);
            content.push(b'\n');
            places.push((*number, 0, Place::Packed(own, u16::try_from(index).ok()?)));
        }
        places.push((own, 0, Place::At(self.start + out.len() as u64)));
        let (count, first, length) = (packed.len(), list.len(), list.len() + content.len());
        let head = format!(
            "{own} 0 obj\r\n<</Type/ObjStm/N {count}/First {first}/Length {length}>>stream\r\n{list}"
        );
        out.extend(head.bytes());
        out.extend(content);
        out.extend(b"\r\nendstream\r\nendobj\r\n");
        Some(Some(own.checked_add(1)?))
    }

    /// An outline for the end of the file instead of the one it has. `before` is what PDFium writes
    /// without any change, and `pages` how many there are. Nothing if something is not understood.
    pub fn with_outline(
        &self,
        before: &Unchanged,
        entries: &[Entry],
        pages: usize,
        old: Old,
    ) -> Option<Vec<u8>> {
        let is_marked = |object: &&Object| {
            let mark = format!("/{ENTRY}");
            find(&self.bytes[object.bytes.clone()], mark.as_bytes()).is_some()
        };
        let mut made: Vec<&Object> = self.objects.iter().filter(is_marked).collect();
        made.sort_by_key(|object| object.number);
        let mut numbers = made.iter().map(|own| own.number);
        let is_taken = numbers.any(|own| self.is_taken(own, before, old));
        if made.len() != entries.len() + 1 || is_taken {
            return None;
        }
        let root = reference(self.value(self.trailer(), b"/Root")?)?;
        let leaves = self.leaves(root, pages)?;
        let names: Vec<String> = made
            .iter()
            .map(|object| format!("{} {} R", object.number, object.generation))
            .collect();
        let families = families(entries);
        let mut out = b"\n".to_vec();
        let mut places: Places = Vec::new();
        let mut catalogue = None;
        let mut write = |object: &Object, content: &[u8]| {
            let at = self.start + out.len() as u64;
            places.push((object.number, object.generation, Place::At(at)));
            out.extend(format!("{} {} obj\r\n<<", object.number, object.generation).bytes());
            out.extend_from_slice(content);
            out.extend(b">>\r\nendobj\r\n");
        };
        for object in &self.objects {
            let bytes = &self.bytes[object.bytes.clone()];
            if object.number == root {
                let own = self.dictionary(object)?;
                let mut content = Vec::new();
                for (name, entry) in entries_of(&self.bytes, own)? {
                    if name != b"/Outlines" {
                        content.extend_from_slice(&self.bytes[entry]);
                    }
                }
                if !entries.is_empty() {
                    content.extend(format!("/Outlines {}", names[0]).bytes());
                }
                if old.packs && self.packable(object).is_some() {
                    catalogue = Some([b"<<", &content[..], b">>"].concat());
                } else {
                    write(object, &content);
                }
            } else if let Some(own) = made.iter().position(|made| made.number == object.number) {
                if entries.is_empty() {
                    continue;
                }
                write(
                    object,
                    &self.entry(object, own, entries, &families, &names, &leaves)?,
                );
            } else if !before.objects.contains_key(&object.number) {
                // Such as the one that says how the file is encrypted, if it had no number.
                let content = self.dictionary(object)?;
                if self.bytes[content.end..object.bytes.end]
                    .windows(6)
                    .any(|part| part == b"stream")
                {
                    return None;
                }
                write(object, &self.bytes[content.start + 2..content.end - 2]);
            } else {
                // It is as it was, or it is the page that the entries were made on.
                debug_assert!(!bytes.is_empty());
            }
        }
        let packed: Vec<(u32, &[u8])> = catalogue.iter().map(|own| (root, &own[..])).collect();
        let size = self.pack(&mut out, &mut places, &packed)?;
        self.list(&mut out, places, size)?;
        Some(out)
    }

    /// What is in an object of the outline.
    fn entry(
        &self,
        object: &Object,
        own: usize,
        entries: &[Entry],
        families: &[Family],
        names: &[String],
        leaves: &[u32],
    ) -> Option<Vec<u8>> {
        let family = &families[own];
        let mut content = Vec::new();
        let mut links = String::new();
        let mut link = |name: &str, to: Option<usize>| {
            if let Some(to) = to {
                links += &format!("/{name} {}", names[to]);
            }
        };
        link("First", family.first);
        link("Last", family.last);
        let Some(entry) = own.checked_sub(1).map(|own| entries[own]) else {
            content.extend(b"/Type/Outlines");
            content.extend(format!("{links}/Count {}", family.seen).bytes());
            return Some(content);
        };
        link("Parent", Some(family.parent));
        link("Prev", family.previous);
        link("Next", family.next);
        let wanted: &[&[u8]] = match entry.to {
            To::Web => &[b"/Title", b"/A"],
            _ => &[b"/Title"],
        };
        for wanted in wanted {
            content.extend_from_slice(&self.bytes[self.named(self.dictionary(object)?, wanted)?]);
        }
        content.extend(links.bytes());
        if family.first.is_some() {
            let sign = if entry.is_folded { "-" } else { "" };
            content.extend(format!("/Count {sign}{}", family.seen).bytes());
        }
        if let To::Page(page, place) = entry.to {
            let place = match place {
                Some(((x, y), zoom)) => {
                    let zoom = zoom.map_or("null".into(), |zoom| short(zoom, 4));
                    format!("/XYZ {} {} {zoom}", short(x, 3), short(y, 3))
                }
                None => "/Fit".into(),
            };
            content.extend(format!("/Dest[{} 0 R{place}]", leaves.get(page)?).bytes());
        }
        Some(content)
    }

    /// The dictionary with what belongs to the whole file.
    fn trailer(&self) -> Range<usize> {
        match &self.listed {
            Listed::Table(trailer) | Listed::Stream(_, trailer) => trailer.clone(),
        }
    }

    /// The dictionary that an object is.
    fn dictionary(&self, object: &Object) -> Option<Range<usize>> {
        let open = object.bytes.start + find(&self.bytes[object.bytes.clone()], b"<<")?;
        Some(open..end_of_value(&self.bytes, open)?)
    }

    /// An entry of a dictionary, with its name.
    fn named(&self, dictionary: Range<usize>, name: &[u8]) -> Option<Range<usize>> {
        let mut all = entries_of(&self.bytes, dictionary)?.into_iter();
        all.find(|(known, _)| *known == name)
            .map(|(_, range)| range)
    }

    fn value(&self, dictionary: Range<usize>, name: &[u8]) -> Option<&[u8]> {
        let range = self.named(dictionary, name)?;
        Some(&self.bytes[range.start + name.len()..range.end])
    }

    /// The numbers of the objects of all pages, in their order.
    fn leaves(&self, root: u32, pages: usize) -> Option<Vec<u32>> {
        let by_number: HashMap<u32, &Object> =
            self.objects.iter().map(|own| (own.number, own)).collect();
        let dictionary = |number: u32| self.dictionary(by_number.get(&number)?);
        let top = reference(self.value(dictionary(root)?, b"/Pages")?)?;
        let mut leaves = Vec::with_capacity(pages);
        let mut seen = HashSet::new();
        let mut waiting = vec![top];
        while let Some(number) = waiting.pop() {
            // Damaged ones contain themselves.
            if !seen.insert(number) || leaves.len() > pages {
                return None;
            }
            match self.value(dictionary(number)?, b"/Kids") {
                Some(kids) => {
                    let kids = std::str::from_utf8(kids).ok()?.trim();
                    let kids = kids.strip_prefix('[')?.strip_suffix(']')?;
                    let kids: Vec<&str> = kids.split_whitespace().collect();
                    let (kids, rest) = kids.as_chunks::<3>();
                    if !rest.is_empty() {
                        return None;
                    }
                    for [number, generation, kind] in kids.iter().rev() {
                        let is_known = *generation == "0" && *kind == "R";
                        waiting.push(number.parse().ok().filter(|_| is_known)?);
                    }
                }
                None => leaves.push(number),
            }
        }
        (leaves.len() == pages).then_some(leaves)
    }

    /// Adds the list of the places of all objects that were written, and the end of the file. `size` is
    /// how many numbers there are now, if PDFium does not know it.
    fn list(&self, out: &mut Vec<u8>, mut places: Places, size: Option<u32>) -> Option<()> {
        let free = self.free.iter();
        places.extend(free.map(|(number, generation)| (*number, *generation, Place::Free)));
        let list = self.start + out.len() as u64;
        match &self.listed {
            Listed::Table(trailer) => {
                places.sort_unstable();
                out.extend(b"xref\r\n");
                for run in places.chunk_by(|a, b| a.0 + 1 == b.0) {
                    out.extend(format!("{} {}\r\n", run[0].0, run.len()).bytes());
                    for (_, generation, at) in run {
                        let (at, kind) = match at {
                            Place::Free => (0, 'f'),
                            Place::At(at) => (*at, 'n'),
                            // Such a list cannot say that.
                            Place::Packed(..) => return None,
                        };
                        out.extend(format!("{at:010} {generation:05} {kind}\r\n").bytes());
                    }
                }
                out.extend(b"trailer\r\n");
                out.extend_from_slice(&self.bytes[trailer.clone()]);
            }
            Listed::Stream(number, dictionary) => {
                places.push((*number, 0, Place::At(list)));
                places.sort_unstable();
                out.extend(format!("{number} 0 obj\r\n<<").bytes());
                for (name, entry) in entries_of(&self.bytes, dictionary.clone())? {
                    match (name, size) {
                        (b"/Index" | b"/Length" | b"/W", _) => {}
                        (b"/Size", Some(size)) => out.extend(format!("/Size {size}").bytes()),
                        _ => out.extend_from_slice(&self.bytes[entry]),
                    }
                }
                let index = places.chunk_by(|a, b| a.0 + 1 == b.0);
                let index: Vec<String> = index
                    .map(|run| format!("{} {}", run[0].0, run.len()))
                    .collect();
                let (index, length) = (index.join(" "), 7 * places.len());
                let end = format!("/W[1 4 2]/Index[{index}]/Length {length}>>stream\r\n");
                out.extend(end.bytes());
                for (_, generation, at) in &places {
                    let generation = u16::try_from(*generation).ok()?;
                    let (kind, first, second) = match at {
                        Place::Free => (0, 0, generation),
                        Place::At(at) => (1, u32::try_from(*at).ok()?, generation),
                        Place::Packed(object, index) => (2, *object, *index),
                    };
                    out.push(kind);
                    out.extend(first.to_be_bytes());
                    out.extend(second.to_be_bytes());
                }
                out.extend(b"\r\nendstream\r\nendobj");
            }
        }
        out.extend(format!("\r\nstartxref\r\n{list}\r\n%%EOF\r\n").bytes());
        Some(())
    }
}

/// The number of the object in "7 0 R".
fn reference(value: &[u8]) -> Option<u32> {
    let mut words = Words(value, 0);
    let (number, generation) = (words.number()?, words.number::<u32>()?);
    (generation == 0 && words.next()? == b"R").then_some(number)
}

/// A number with so many digits behind the point at most.
fn short(number: f32, digits: usize) -> String {
    let long = format!("{number:.digits$}");
    let short = long.trim_end_matches('0').trim_end_matches('.');
    if short == "-0" {
        "0".into()
    } else {
        short.into()
    }
}

/// An object that is new. If it is the appearance of a highlight, it is told how to mix with
/// the page. Names and numbers are never encrypted, so this holds for all papers.
fn multiplied(object: &[u8]) -> Option<Vec<u8>> {
    let mut out = object.to_vec();
    let open = find(object, b"<<")?;
    let dictionary = open..end_of_value(object, open)?;
    let names = entries_of(object, dictionary.clone())?;
    let is_form = names
        .iter()
        .any(|(name, entry)| *name == b"/Subtype" && object[entry.clone()].ends_with(b"/Form"));
    let has_resources = names.iter().any(|(name, _)| *name == b"/Resources");
    if is_form && !has_resources {
        let state =
            format!("/Resources<</ExtGState<</{MULTIPLY}<</Type/ExtGState/BM/Multiply>>>>>>");
        let end = dictionary.end - 2;
        out.splice(end..end, state.bytes());
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: u64 = 1000;
    const NOTHING: Old = Old {
        packs: false,
        is_whole: true,
        highest: 0,
    };

    /// What PDFium might add: objects, then a table of them.
    fn table(objects: &[(u32, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut places = String::new();
        for (number, content) in objects {
            places += &format!("{number} 1\r\n{:010} 00000 n\r\n", OLD + out.len() as u64);
            out.extend(format!("{number} 0 obj\r\n{content}\r\nendobj\r\n").bytes());
        }
        let list = OLD + out.len() as u64;
        out.extend(format!("xref\r\n{places}").bytes());
        out.extend(b"trailer\r\n<</Root 1 0 R /Size 9/Prev 900/ID[(a>>\\)[) <00>]>>");
        out.extend(format!("\r\nstartxref\r\n{list}\r\n%%EOF\r\n").bytes());
        out
    }

    fn stream(objects: &[(u32, &str)]) -> Vec<u8> {
        let (mut out, mut places, mut index) = (Vec::new(), Vec::new(), String::new());
        for (number, content) in objects {
            places.extend((OLD as u32 + out.len() as u32).to_be_bytes());
            places.push(0);
            index += &format!("{number} 1 ");
            out.extend(format!("{number} 0 obj\r\n{content}\r\nendobj\r\n").bytes());
        }
        let list = OLD + out.len() as u64;
        let length = places.len();
        let dictionary = format!(
            "8 0 obj <</Root 1 0 R /Size 9/Prev 900/W[0 4 1]/Index[{index}]/Length {length}\
             /Type/XRef>>stream\r\n"
        );
        out.extend(dictionary.bytes());
        out.extend(places);
        out.extend(format!("\r\nendstream\r\nstartxref\r\n{list}\r\n%%EOF\r\n").bytes());
        out
    }

    const FONT: (u32, &str) = (3, "<</Length 9>>stream\r\nendobj 4 \r\nendstream");
    const FORM: (u32, &str) = (
        7,
        "<</BBox[0 0 1 1]/Subtype/Form/Length 1>>stream\r\nf\r\nendstream",
    );

    #[test]
    fn only_what_has_changed_is_kept_and_every_place_is_right() {
        for made in [table, stream] {
            let before = made(&[(2, "<</Annots[]>>"), FONT, (5, "[1]")]);
            let after = made(&[
                (2, "<</Annots[6 0 R]>>"),
                FONT,
                (5, "[1]"),
                (6, "<<>>"),
                FORM,
            ]);
            let before = Section::read(OLD, before).unwrap().unchanged().unwrap();
            let out = Section::read(OLD, after)
                .unwrap()
                .without(&before, NOTHING)
                .unwrap();
            let text = String::from_utf8_lossy(&out);
            assert!(
                !text.contains("3 0 obj") && !text.contains("5 0 obj"),
                "{text}"
            );
            assert!(text.contains("2 0 obj\r\n<</Annots[6 0 R]>>"), "{text}");
            assert!(
                text.contains("/Root 1 0 R") && text.contains("/Size 9/Prev 900"),
                "{text}"
            );
            assert!(
                text.contains("/BM/Multiply>>>>>>>>stream\r\nf\r\n"),
                "{text}"
            );
            // Each place that is listed has the object of that number.
            let list = text.rfind("startxref\r\n").unwrap() + 11;
            let list: u64 = text[list..].lines().next().unwrap().parse().unwrap();
            let at = |place: u64| &out[(place - OLD) as usize..];
            if text.contains("trailer") {
                assert!(at(list).starts_with(b"xref\r\n2 1\r\n"));
                let entry = &text[(list - OLD) as usize + 11..];
                let place: u64 = entry[..10].parse().unwrap();
                assert!(at(place).starts_with(b"2 0 obj"));
                assert!(
                    text.contains("\r\n6 2\r\n"),
                    "neighbours are listed together"
                );
            } else {
                assert!(at(list).starts_with(b"8 0 obj"));
                assert!(text.contains("/Index[2 1 6 3]/Length 28>>"), "{text}");
                let data = find(&out, b"/Length 28>>stream\r\n").unwrap() + 20;
                let places = out[data..data + 28].as_chunks::<7>().0;
                for (entry, number) in places.iter().zip([2, 6, 7, 8]) {
                    let place = u32::from_be_bytes([entry[1], entry[2], entry[3], entry[4]]);
                    let expected = format!("{number} 0 obj");
                    assert!(at(place.into()).starts_with(expected.as_bytes()));
                }
            }
        }
    }

    /// "a", below it "b" with "c", then "d" and "e", of which "b" is folded.
    fn five() -> Vec<Entry> {
        let of = [(0, false), (1, true), (2, false), (1, false), (0, false)];
        let of = of.map(|(level, is_folded)| Entry {
            level,
            is_folded,
            to: To::Nowhere,
        });
        of.into()
    }

    #[test]
    fn entries_know_those_beside_above_and_below_them() {
        let all = families(&five());
        let of = |own: usize| {
            let family = &all[own];
            let Family {
                parent,
                previous,
                next,
                first,
                last,
                seen,
            } = family.clone();
            (parent, previous, next, first, last, seen)
        };
        // What is in "b" is not seen from above, but "b" says how many there would be.
        assert_eq!(of(0), (0, None, None, Some(1), Some(5), 4));
        assert_eq!(of(1), (0, None, Some(5), Some(2), Some(4), 2));
        assert_eq!(of(2), (1, None, Some(4), Some(3), Some(3), 1));
        assert_eq!(of(3), (2, None, None, None, None, 0));
        assert_eq!(of(4), (1, Some(2), None, None, None, 0));
        assert_eq!(of(5), (0, Some(1), None, None, None, 0));
        assert_eq!(families(&[]), [Family::default()]);
    }

    /// A paper of two pages, as PDFium writes it with these entries made on the first one.
    fn with_entries(count: u32) -> Vec<(u32, String)> {
        let mark = format!("/{ENTRY}(1)");
        let mut all = vec![
            (
                1,
                "<</Outlines 9 0 R /Pages 2 0 R /Type/Catalog>>".to_owned(),
            ),
            (2, "<</Kids[3 0 R 4 0 R]/Type/Pages>>".into()),
            (3, "<</Annots[]/Type/Page>>".into()),
            (4, "<</Type/Page>>".into()),
        ];
        for number in 0..count {
            let title = format!("<</A<</URI(u)>>{mark}/Title(t{number})/Type/Annot>>");
            all.push((20 + number, title));
        }
        all
    }

    fn outlined(objects: &[(u32, String)], entries: &[Entry], pages: usize) -> Option<String> {
        let borrowed = |objects: &[(u32, String)]| -> Vec<u8> {
            let all: Vec<(u32, &str)> = objects.iter().map(|(n, own)| (*n, &**own)).collect();
            table(&all)
        };
        let before = Section::read(OLD, borrowed(&with_entries(0)))?.unchanged()?;
        let after = Section::read(OLD, borrowed(objects))?;
        let out = after.with_outline(&before, entries, pages, NOTHING)?;
        Some(String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn an_outline_is_made_of_the_entries_and_nothing_else_is_written() {
        let mut entries = five();
        entries[0].to = To::Page(1, Some(((70.0, 700.123_5), None)));
        entries[1].to = To::Page(0, None);
        entries[2].to = To::Web;
        entries[3].to = To::Page(0, Some(((-0.0001, 5.0), Some(1.25))));
        let mut objects = with_entries(6);
        // Something that PDFium had to give a number.
        objects.push((30, "<</Filter/Standard>>".into()));
        let text = outlined(&objects, &entries, 2).unwrap();
        for wanted in [
            "1 0 obj\r\n<</Pages 2 0 R/Type/Catalog/Outlines 20 0 R>>\r\nendobj",
            "20 0 obj\r\n<</Type/Outlines/First 21 0 R/Last 25 0 R/Count 4>>",
            "21 0 obj\r\n<</Title(t1)/First 22 0 R/Last 24 0 R/Parent 20 0 R/Next 25 0 R\
             /Count 2/Dest[4 0 R/XYZ 70 700.123 null]>>",
            "22 0 obj\r\n<</Title(t2)/First 23 0 R/Last 23 0 R/Parent 21 0 R/Next 24 0 R\
             /Count -1/Dest[3 0 R/Fit]>>",
            "23 0 obj\r\n<</Title(t3)/A<</URI(u)>>/Parent 22 0 R>>",
            "24 0 obj\r\n<</Title(t4)/Parent 21 0 R/Prev 22 0 R/Dest[3 0 R/XYZ 0 5 1.25]>>",
            "25 0 obj\r\n<</Title(t5)/Parent 20 0 R/Prev 21 0 R>>",
            "30 0 obj\r\n<</Filter/Standard>>",
            "xref\r\n1 1\r\n",
            "\r\n20 6\r\n",
        ] {
            assert!(text.contains(wanted), "{wanted}\n\n{text}");
        }
        for page in ["2 0 obj", "3 0 obj", "4 0 obj", ENTRY] {
            assert!(!text.contains(&format!("\n{page}")), "{page}\n\n{text}");
        }
        // Without entries the catalogue has none.
        let text = outlined(&with_entries(1), &[], 2).unwrap();
        assert!(text.contains("<</Pages 2 0 R/Type/Catalog>>"), "{text}");
        assert!(!text.contains("20 0 obj"), "{text}");
    }

    #[test]
    fn an_outline_is_given_up_where_something_is_unexpected() {
        let entries = five();
        assert!(outlined(&with_entries(6), &entries, 2).is_some());
        // One entry less or more, or another number of pages.
        assert!(outlined(&with_entries(5), &entries, 2).is_none());
        assert!(outlined(&with_entries(7), &entries, 2).is_none());
        assert!(outlined(&with_entries(6), &entries, 1).is_none());
        assert!(outlined(&with_entries(6), &entries, 3).is_none());
        let with = |number: usize, content: &str| {
            let mut objects = with_entries(6);
            objects[number].1 = content.into();
            outlined(&objects, &entries, 2)
        };
        assert!(with(0, "<</Type/Catalog>>").is_none(), "no pages");
        assert!(with(1, "<</Kids[2 0 R 4 0 R]>>").is_none(), "in itself");
        assert!(with(1, "<</Kids[3 0 R 4 1 R]>>").is_none());
        assert!(with(1, "<</Kids[3 0 R 4 0]>>").is_none());
        assert!(with(1, "<</Kids[3 0 R 7 0 R]>>").is_none(), "not there");
        let mut objects = with_entries(6);
        objects.push((30, "<</Length 1>>stream\r\nx\r\nendstream".into()));
        assert!(
            outlined(&objects, &entries, 2).is_none(),
            "a stream is not copied"
        );
    }

    #[test]
    fn an_old_file_is_looked_through() {
        let of = |text: &str| {
            let Old {
                packs, is_whole, ..
            } = Old::looked_through(text.as_bytes());
            (packs, is_whole)
        };
        let page = "%PDF\n1 0 obj\n<</A[(a\\)b) <00>]>>\nendobj\n";
        assert_eq!(of(page), (false, true));
        let packed = "2 0 obj<</Type/ObjStm/N 1>>stream\n3 0 obj << (\nendstream endobj\n";
        assert_eq!(of(&format!("{page}{packed}{page}")), (true, true));
        // The name alone says nothing.
        assert_eq!(of("1 0 obj(a) endobj % /ObjStm"), (false, true));
        // One without its end can be read. One that never ends, or ends too early, cannot.
        assert_eq!(of(&format!("4 0 obj [1 2]\n{page}")), (false, true));
        for bad in [
            "4 0 obj <</A(b>>\nendobj\n",
            "4 0 obj <</A[>>\nendobj\n",
            "4 0 obj <</A[<</B 1>>>>]\nendobj\n",
            "4 0 obj <<>> >>\nendobj\n",
        ] {
            assert_eq!(of(&format!("{page}{bad}")), (false, false), "{bad}");
            assert!(
                !Old::looked_through(format!("{page}{bad}{page}").as_bytes()).is_whole,
                "{bad}"
            );
        }
        assert_eq!(of("4 0 obj"), (false, false));
        // As when a file ends with half of another one: all that is added would be in that stream.
        let cut = "5 0 obj <</Length 900>>\nstream\nabc";
        assert_eq!(of(&format!("{page}{cut}")), (false, false));
        assert_eq!(of("an obj, a 7 object and 7 objects"), (false, true));
    }

    #[test]
    fn the_places_that_a_file_lists_are_looked_at() {
        let read = |name: &str| {
            let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
            std::fs::read(folder.join(name)).unwrap()
        };
        // With a stream, and with a table.
        for (name, list) in [
            ("links-linked.pdf", None),
            ("outline-type3.pdf", Some("n \n")),
        ] {
            let good = read(name);
            assert!(are_places_right(&good), "{name}");
            assert!(
                are_places_right(&[b"junk\n", &good[..]].concat()),
                "{name}: from its beginning"
            );
            // Everything moves by some bytes.
            assert!(
                !are_places_right(&[&good[..300], b"three", &good[300..]].concat()),
                "{name}"
            );
            assert!(
                !are_places_right(&good[..good.len() - 400]),
                "{name}: no list"
            );
            if let Some(list) = list {
                let at = find(&good, list.as_bytes()).unwrap() - 9;
                let mut bad = good.clone();
                bad[at] = if bad[at] == b'1' { b'2' } else { b'1' };
                assert!(!are_places_right(&bad), "{name}: one place");
            }
        }
        // Packed in a way that is no way at all, and in one that is only not known here.
        let good = read("links-linked.pdf");
        let list = good.windows(5).rposition(|own| own == b"/XRef").unwrap();
        let at = list + find(&good[list..], b"/FlateDecode").unwrap();
        for (name, is_right) in [(b"/FlateDecpde", false), (b"/LZWDecode  ", true)] {
            let mut own = good.clone();
            own[at..at + name.len()].copy_from_slice(name);
            assert_eq!(are_places_right(&own), is_right, "{}", name.escape_ascii());
            let dictionary = [b"<</Filter", &name[..], b">>"].concat();
            assert_eq!(is_sound(&dictionary, b"stream\nabc"), is_right);
        }
        // As we write it ourselves: nothing between the number and the next name.
        let mut added = read("outline-type3.pdf");
        let before = find(&added, b"startxref").unwrap();
        let before: usize = Words(&added, before + 9).number().unwrap();
        let list = added.len();
        added.extend(b"xref\r\n0 0\r\ntrailer\r\n");
        added.extend(
            format!("<</Size 9/Prev {before}/ID[<00>]>>\r\nstartxref\r\n{list}\r\n").bytes(),
        );
        assert!(are_places_right(&added));
        assert_eq!(summed(&[2, 1, 2, 2, 1, 1], 2), Some(vec![1, 2, 2, 3]));
        assert_eq!(summed(&[1, 1, 2], 2), None);
    }

    #[test]
    fn what_is_new_has_a_number_that_the_old_file_does_not_know() {
        let highest = |text: &str| Old::looked_through(text.as_bytes()).highest;
        assert_eq!(
            highest("%PDF\n3 0 obj 1 endobj 12 0 obj 2 endobj\n7 0 obj 3 endobj"),
            12
        );
        assert_eq!(highest("endobj52 1 obj 1 endobj"), 52);
        assert_eq!(highest("no obj 1"), 0);
        let before = Section::read(OLD, table(&[(2, "<<>>")]))
            .unwrap()
            .unchanged()
            .unwrap();
        // The old one says that it ends with 8. An old object that was not looked at before is none of these.
        let after = Section::read(OLD, table(&[(2, "<<>>"), (6, "<<>>"), (9, "<<>>")])).unwrap();
        let of = |highest| after.without(&before, Old { highest, ..NOTHING });
        assert!(of(8).is_some() && of(9).is_none());
    }

    #[test]
    fn numbers_are_short() {
        for (number, wanted) in [(1.0, "1"), (-0.0001, "0"), (12.5, "12.5"), (100.0, "100")] {
            assert_eq!(short(number, 3), wanted);
        }
    }

    #[test]
    fn anything_unexpected_is_given_up() {
        let good = table(&[(2, "<<>>")]);
        assert!(Section::read(OLD, good.clone()).is_some());
        for cut in 0..good.len() {
            // Never a panic. Only the last line can be missing.
            let part = Section::read(OLD, good[..cut].to_vec());
            assert!(part.is_none() || cut + 9 >= good.len(), "{cut}");
        }
        assert!(Section::read(OLD + 5, good).is_none(), "wrong places");
        let good = stream(&[(2, "<<>>")]);
        for cut in 0..good.len() {
            drop(Section::read(OLD, good[..cut].to_vec()));
        }
    }

    /// Whatever is in a file, looking at it never ends in an error of the program.
    #[test]
    fn a_dictionary_that_makes_no_sense_is_given_up() {
        for text in [
            "<</A <00>>",
            "<</A(b>>",
            "<</A >>",
            "<<>",
            "<<",
            "<</A/",
            "<</A<>>>",
            "<</A (\\",
        ] {
            let whole = entries_of(text.as_bytes(), 0..text.len());
            assert!(whole.is_none_or(|own| own.len() < 2), "{text}");
            for number in 1..4 {
                let file = format!("%PDF-1.7\n{number} 0 obj {text} endobj\nstartxref\n9\n%%EOF");
                for end in 0..file.len() {
                    let _ = Old::of(&file.as_bytes()[..end]);
                }
                let list = format!(
                    "%PDF-1.7\nxref\n0 {number}\n0000000000 65535 f \ntrailer{text}startxref\n9\n"
                );
                assert!(!Old::of(list.as_bytes()).is_whole || number == 1, "{list}");
            }
        }
    }

    #[test]
    fn values_of_a_dictionary_are_told_apart() {
        let text = b"<</A 1/B[1<</C(\\)>>)>>]/D<ab>/E 7 0 R /F/G>>";
        let found = entries_of(text, 0..text.len()).unwrap();
        let found: Vec<_> = found
            .iter()
            .map(|(_, range)| std::str::from_utf8(&text[range.clone()]).unwrap())
            .collect();
        assert_eq!(
            found,
            ["/A 1", "/B[1<</C(\\)>>)>>]", "/D<ab>", "/E 7 0 R", "/F/G"]
        );
    }
}
