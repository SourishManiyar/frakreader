//! How many lines some words take, before they are laid out: a list must know how high its rows are,
//! also those that are not in view. The width of each letter is measured once.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use iced::advanced::graphics::text::Paragraph;
use iced::advanced::text::{self as advanced, Paragraph as _};
use iced::{Font, Size};

/// The size at which letters are measured.
const MEASURED: f32 = 100.0;

/// The widths of the letters of a font, for the size 1.
struct Letters {
    font: Font,
    /// The most common ones.
    ascii: [f32; 128],
    others: RefCell<HashMap<char, f32>>,
}

fn measure(font: Font, content: &str) -> f32 {
    let text = advanced::Text {
        content,
        bounds: Size::INFINITE,
        size: MEASURED.into(),
        line_height: advanced::LineHeight::default(),
        font,
        align_x: advanced::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: advanced::Shaping::Auto,
        wrapping: advanced::Wrapping::None,
    };
    Paragraph::with_text(text).min_width() / MEASURED
}

impl Letters {
    fn new(font: Font) -> Self {
        let mut ascii = [0.0; 128];
        for code in b'!'..=b'~' {
            ascii[usize::from(code)] = measure(font, char::from(code).encode_utf8(&mut [0; 4]));
        }
        // A space alone at an end has no width.
        ascii[usize::from(b' ')] = measure(font, "n n") - measure(font, "nn");
        Self {
            font,
            ascii,
            others: RefCell::default(),
        }
    }

    fn width(&self, letter: char) -> f32 {
        if let Some(width) = self.ascii.get(letter as usize) {
            return *width;
        }
        let mut others = self.others.borrow_mut();
        let known = others.entry(letter);
        *known.or_insert_with(|| measure(self.font, letter.encode_utf8(&mut [0; 4])))
    }
}

fn letters(font: Font) -> Rc<Letters> {
    thread_local! {
        static KNOWN: RefCell<HashMap<Font, Rc<Letters>>> = RefCell::default();
    }
    KNOWN.with_borrow_mut(|known| {
        let own = known
            .entry(font)
            .or_insert_with(|| Rc::new(Letters::new(font)));
        Rc::clone(own)
    })
}

/// How wide some words are on one line, in letters of the size 1.
pub fn width(font: Font, words: &str) -> f32 {
    let letters = letters(font);
    words.chars().map(|letter| letters.width(letter)).sum()
}

/// How many lines some words take in a space of this width, in letters of this size. Rather one too
/// many than one too few.
pub fn count(font: Font, words: &str, size: f32, room: f32) -> usize {
    let mut lines = 1;
    let end = walk(font, words, size, room, |_| {
        lines += 1;
        true
    });
    debug_assert_eq!(end, words.len());
    lines
}

/// So much of some words as has room on this many lines, with "…" if that is not all.
pub fn first(font: Font, words: &str, size: f32, room: f32, lines: usize) -> String {
    let mut left = lines.max(1);
    // Room for the dots.
    let own = letters(font);
    let dots = own.width('…') * size;
    let end = walk(font, words, size, room, |_| {
        left -= 1;
        left > 0
    });
    if end == words.len() {
        return words.to_owned();
    }
    let mut kept = words[..end].trim_end();
    // The last word may have to go for them.
    let mut over = dots;
    while over > 0.0 {
        let Some((rest, last)) = kept.rsplit_once(' ') else {
            break;
        };
        let word: f32 = last.chars().map(|letter| own.width(letter) * size).sum();
        over -= word;
        kept = rest;
    }
    format!("{}…", kept.trim_end_matches(|c: char| ",;: ".contains(c)))
}

/// Goes through words as they are laid out. `new_line` gets where a line begins, and says whether to go
/// on. Returns where it ended.
fn walk(
    font: Font,
    words: &str,
    size: f32,
    room: f32,
    mut new_line: impl FnMut(usize) -> bool,
) -> usize {
    let letters = letters(font);
    // Pairs of letters may be a little wider than both of them.
    let room = room * 0.99 / size;
    let space = letters.width(' ');
    let mut used = 0.0;
    let mut at = 0;
    for word in words.split_inclusive(char::is_whitespace) {
        let own: f32 = word.trim_end().chars().map(|c| letters.width(c)).sum();
        if used > 0.0 && used + own > room {
            if !new_line(at) {
                return at;
            }
            used = 0.0;
        }
        used += own + space;
        at += word.len();
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "Together with Lemma 2.1 and the estimate (3.4), which holds for all \
                         walkers, Theorem 3.16 yields that every lantern — also a broken one — \
                         is lit with probability at least one half, as was claimed in [12].";

    fn laid_out(font: Font, words: &str, size: f32, room: f32) -> usize {
        let text = advanced::Text {
            content: words,
            bounds: Size::new(room, f32::INFINITY),
            size: size.into(),
            line_height: advanced::LineHeight::Relative(1.0),
            font,
            align_x: advanced::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: advanced::Shaping::Auto,
            wrapping: advanced::Wrapping::Word,
        };
        (Paragraph::with_text(text).min_height() / size).round() as usize
    }

    #[test]
    fn as_many_lines_are_counted_as_there_are() {
        let mut more = 0;
        let mut all = 0;
        for name in ["Inter", "Noto Serif"] {
            let font = Font::with_name(name);
            for size in [11.0, 13.0, 18.6] {
                for room in (120..700).step_by(13) {
                    let room = room as f32;
                    let counted = count(font, WORDS, size, room);
                    let real = laid_out(font, WORDS, size, room);
                    assert!(
                        counted >= real,
                        "{name} {size} {room}: {counted} for {real}"
                    );
                    assert!(counted <= real + 1, "{name} {size} {room}");
                    more += counted - real;
                    all += 1;
                }
            }
        }
        // It is hardly ever one too many.
        assert!(more * 12 < all, "{more} of {all}");
        assert_eq!(count(Font::DEFAULT, "", 13.0, 100.0), 1);
    }

    #[test]
    fn what_has_no_room_ends_in_dots() {
        let font = Font::with_name("Inter");
        for room in [150.0, 260.0, 400.0] {
            for lines in 1..8 {
                let kept = first(font, WORDS, 13.0, room, lines);
                assert!(
                    count(font, &kept, 13.0, room) <= lines,
                    "{room} {lines}: {kept}"
                );
                let is_whole = count(font, WORDS, 13.0, room) <= lines;
                assert_eq!(kept == WORDS, is_whole, "{room} {lines}: {kept}");
                assert_eq!(kept.ends_with('…'), !is_whole);
            }
        }
    }
}
