//! The style and the size of words in fonts that say neither. The fonts of old papers are often made
//! of pictures (Type 3): they have no name, and PDFium does not know their size. What is left is the
//! box of each letter. Its height is not reliable there, but its width is exact, and that is enough:
//! a bold "e" is wider than those of the text, and in italics "t" is narrow and "e" is not.
//!
//! Nearly all such papers are set in Computer Modern, whose widths are known. Of other fonts only
//! bold words can be told, as those that are wider than the same letters elsewhere on the page.
//!
//! Nothing is done for fonts with a name.

use std::collections::HashMap;
use std::ops::Range;

use frakreader_model::{Char, PageText};

/// Nobody can read what is smaller than this, so it is no size.
pub const SMALLEST: f32 = 3.0;
/// A page has to show so many letters of its text before others are compared with them.
const ENOUGH: usize = 60;
/// How far the width of a letter may be off, in sizes of its own: it is rounded to the dots of a
/// printer.
const ROUNDING: f32 = 0.012;

/// A font of Computer Modern, as far as the widths of its letters tell it from others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    Roman,
    Bold,
    Italic,
    Caps,
    /// Bold, without serifs.
    Sans,
}

/// The widths of "a" to "z", "A" to "Z" and the digits in thousandths of the size, from the metrics
/// of cmr10, cmbx10, cmti10, cmcsc10 and cmssbx10.
const FACES: [(Face, [u16; 53]); 5] = [
    (
        Face::Roman,
        [
            500, 556, 444, 556, 444, 306, 500, 556, 278, 306, 528, 278, 833, 556, 500, 556, 528,
            392, 394, 389, 556, 528, 722, 528, 528, 444, 750, 708, 722, 764, 681, 653, 785, 750,
            361, 514, 778, 625, 917, 750, 778, 681, 778, 736, 556, 722, 750, 750, 1028, 750, 750,
            611, 500,
        ],
    ),
    (
        Face::Bold,
        [
            559, 639, 511, 639, 527, 351, 575, 639, 319, 351, 607, 319, 958, 639, 575, 639, 607,
            474, 454, 447, 639, 607, 831, 607, 607, 511, 869, 818, 831, 882, 756, 724, 904, 900,
            436, 594, 901, 692, 1092, 900, 864, 786, 864, 862, 639, 800, 885, 869, 1189, 869, 869,
            703, 575,
        ],
    ),
    (
        Face::Italic,
        [
            511, 460, 460, 511, 460, 307, 460, 511, 307, 307, 460, 256, 818, 562, 511, 511, 460,
            422, 409, 332, 537, 460, 664, 464, 486, 409, 743, 704, 716, 755, 678, 653, 774, 743,
            386, 525, 769, 627, 897, 743, 767, 678, 767, 729, 562, 716, 743, 743, 999, 743, 743,
            613, 511,
        ],
    ),
    (
        Face::Caps,
        [
            613, 580, 591, 624, 558, 536, 641, 613, 302, 424, 636, 513, 747, 613, 636, 558, 636,
            602, 458, 591, 613, 613, 836, 613, 613, 502, 814, 771, 786, 829, 742, 712, 851, 814,
            406, 567, 843, 683, 989, 814, 844, 742, 844, 800, 611, 786, 814, 814, 1106, 814, 814,
            669, 553,
        ],
    ),
    (
        Face::Sans,
        [
            525, 561, 489, 561, 511, 336, 550, 561, 256, 286, 531, 256, 867, 561, 550, 561, 561,
            372, 422, 404, 561, 500, 744, 500, 500, 476, 733, 733, 703, 794, 642, 611, 733, 794,
            331, 519, 764, 581, 978, 794, 794, 703, 794, 703, 611, 733, 764, 733, 1039, 733, 733,
            672, 550,
        ],
    ),
];

impl Face {
    /// How wide a letter is in sizes of the font.
    fn width(self, c: char) -> Option<f32> {
        let at = match c {
            // It leans out of its width, by more in some fonts than in others.
            'f' => return None,
            'a'..='z' => c as usize - 'a' as usize,
            'A'..='Z' => c as usize - 'A' as usize + 26,
            '0'..='9' => 52,
            _ => return None,
        };
        let (_, widths) = FACES.iter().find(|(face, _)| *face == self)?;
        Some(f32::from(widths[at]) / 1000.0)
    }

    /// A name that says so, for `Style::of`.
    fn name(self) -> &'static str {
        match self {
            Self::Roman => "",
            Self::Bold | Self::Sans => "Bold",
            Self::Italic => "Italic",
            Self::Caps => "SmallCaps",
        }
    }
}

/// How a word is set: its font, and how much larger than the text it is.
type Set = (Face, f32);

fn width(c: &Char) -> f32 {
    c.bounds.right - c.bounds.left
}

fn is_drawn(c: &Char) -> bool {
    width(c) > 0.0 && c.bounds.bottom > c.bounds.top
}

/// The value that most of these are close to, and the share of those.
fn most_common(mut values: Vec<f32>) -> (f32, f32) {
    values.sort_by(f32::total_cmp);
    let near = |value: f32| {
        let from = values.partition_point(|v| *v < value * 0.975);
        values.partition_point(|v| *v <= value * 1.025) - from
    };
    let best = values.iter().max_by_key(|value| near(**value)).copied();
    best.map_or((0.0, 0.0), |best| {
        (best, near(best) as f32 / values.len() as f32)
    })
}

/// The words of nameless fonts, line by line.
fn words(page: &PageText, own: &[bool]) -> Vec<Vec<Range<usize>>> {
    let mut lines: Vec<Vec<Range<usize>>> = vec![Vec::new()];
    let mut from: Option<usize> = None;
    for (at, own) in own.iter().chain([&false]).enumerate() {
        let c = page.chars.get(at);
        let inside = *own && c.is_some_and(|c| is_drawn(c) || !c.value.is_whitespace());
        // Another line, although nothing says so.
        let apart = |from: usize, c: &Char| {
            let first = &page.chars[from].bounds;
            c.bounds.top > first.bottom || c.bounds.bottom < first.top
        };
        if let Some(begin) = from
            && (!inside || c.is_some_and(|c| apart(begin, c)))
        {
            if let Some(line) = lines.last_mut() {
                line.push(begin..at);
            }
            from = None;
        }
        if inside && from.is_none() {
            from = Some(at);
        }
        if c.is_some_and(|c| c.value == '\n' && !is_drawn(c)) {
            lines.push(Vec::new());
        }
    }
    lines
}

/// How badly the widths of some letters fit a font, in parts of what rounding explains, and the size
/// that fits best.
fn misfit(letters: &[(char, f32)], face: Face) -> Option<(f32, f32)> {
    let known = letters.iter();
    let known = known.filter_map(|(c, width)| Some((face.width(*c)?, *width)));
    let known: Vec<(f32, f32)> = known.collect();
    let sum: f32 = known.iter().map(|(usual, _)| usual).sum();
    let size = known.iter().map(|(_, width)| width).sum::<f32>() / sum;
    let off = known.iter().map(|(usual, width)| {
        let off = (width / size - usual) / ROUNDING;
        off * off
    });
    let off = (off.sum::<f32>() / known.len() as f32).sqrt();
    (!known.is_empty()).then_some((off, size))
}

/// How a word of three letters or more is set. Nothing if it fits no font, as a formula.
fn set(letters: &[(char, f32)], text: f32, is_sized: bool) -> Option<Set> {
    let faces = FACES.iter().filter_map(|(face, _)| {
        let (off, size) = misfit(letters, *face)?;
        let scale = size / text;
        // Most words are set like the text, and large ones are bold.
        let usual = (scale - 1.0).abs() < 0.045;
        let odd = match (face, usual) {
            (Face::Roman, true) => 0.0,
            (Face::Bold | Face::Italic, true) => 0.5,
            (Face::Bold, false) => 0.8,
            (Face::Caps, true) => 1.0,
            (Face::Roman | Face::Caps, false) => 1.3,
            (Face::Italic, false) => 1.6,
            (Face::Sans, _) => 2.0,
        };
        // The letters of small fonts are a little wider, those of large ones narrower.
        let possible = !is_sized || (0.88..1.15).contains(&scale);
        possible.then_some((off + odd, off, *face, scale))
    });
    let best = faces.min_by(|(a, ..), (b, ..)| a.total_cmp(b));
    best.filter(|(_, off, ..)| *off < 2.5)
        .map(|(_, _, face, scale)| (face, scale))
}

/// Gives the words of nameless fonts a size, if theirs is not known, and those that are not set like
/// the text a font that says so.
pub fn recover(page: &mut PageText) {
    let nameless = |c: &Char| {
        let name = page.fonts.get(usize::from(c.font));
        name.is_some_and(String::is_empty)
    };
    let own: Vec<bool> = page.chars.iter().map(nameless).collect();
    let letters: Vec<Char> = page
        .chars
        .iter()
        .zip(&own)
        .filter(|(c, own)| **own && is_drawn(c))
        .map(|(c, _)| *c)
        .collect();
    let letters: Vec<Char> = letters
        .into_iter()
        .filter(|c| c.value.is_ascii_alphanumeric())
        .collect();
    if letters.len() < ENOUGH {
        return;
    }
    let is_sized = letters.iter().filter(|c| c.size >= SMALLEST).count() * 2 > letters.len();
    // Where the size is known, a letter is measured in sizes of its font.
    let unit = |c: &Char| if is_sized { c.size.max(1.0) } else { 1.0 };
    let sizes = letters
        .iter()
        .filter_map(|c| Some(width(c) / unit(c) / Face::Roman.width(c.value)?));
    let (text, share) = most_common(sizes.collect());
    let lines = words(page, &own);
    if share < 0.4 {
        if is_sized {
            wider_words(page, &letters, &lines);
        }
        return;
    }
    let text_size = if is_sized {
        most_common(letters.iter().map(|c| c.size).collect()).0
    } else {
        text
    };
    if text_size < SMALLEST {
        return;
    }
    let mut fonts: HashMap<&str, u16> = HashMap::from([("", 0)]);
    let first = page.fonts.iter().position(String::is_empty).unwrap_or(0);
    fonts.insert("", first as u16);
    for line in lines {
        let of = |word: &Range<usize>| -> Vec<(char, f32)> {
            let chars = page.chars[word.clone()].iter().filter(|c| is_drawn(c));
            chars
                .filter(|c| Face::Roman.width(c.value).is_some())
                .map(|c| (c.value, width(c) / unit(c)))
                .collect()
        };
        let known: Vec<Vec<(char, f32)>> = line.iter().map(of).collect();
        let sets: Vec<Option<Set>> = known
            .iter()
            .map(|letters| set(letters, text, is_sized).filter(|_| letters.len() > 2))
            .collect();
        for (at, word) in line.iter().enumerate() {
            // "2" and "of" say little alone: they are set like a word beside them, or like the text.
            let own = sets[at].or_else(|| {
                let letters = &known[at];
                let near = (1..=3).flat_map(|by| [at.checked_sub(by), Some(at + by)]);
                let near = near.flatten().filter_map(|other| *sets.get(other)?);
                let near = near.chain([(Face::Roman, 1.0)]);
                let off = |(face, scale): &Set| {
                    let usual: f32 = letters.iter().filter_map(|(c, _)| face.width(*c)).sum();
                    let sum: f32 = letters.iter().map(|(_, width)| width).sum();
                    (sum / (usual * scale * text) - 1.0).abs()
                };
                let best = near.min_by(|a, b| off(a).total_cmp(&off(b)));
                best.filter(|set| letters.is_empty() || off(set) < 0.04)
            });
            let (face, scale) = own.unwrap_or((Face::Roman, 1.0));
            let scale = if (scale - 1.0).abs() < 0.045 {
                1.0
            } else {
                scale
            };
            let chars = word.clone();
            let is_letter = |at: usize| {
                page.chars
                    .get(at)
                    .is_some_and(|c| c.value.is_ascii_lowercase())
            };
            // The first signs of the fonts of TeX are no letters elsewhere.
            let joined: Vec<(usize, char)> = chars
                .clone()
                .filter(|at| {
                    is_letter(at + 1) && at + 1 < word.end || *at > word.start && is_letter(at - 1)
                })
                .filter_map(|at| {
                    let c = &page.chars[at];
                    let joined = match c.value {
                        '\u{b}' => 'ﬀ',
                        '\u{c}' => 'ﬁ',
                        '\r' => 'ﬂ',
                        '\u{e}' => 'ﬃ',
                        '\u{f}' => 'ﬄ',
                        _ => return None,
                    };
                    is_drawn(c).then_some((at, joined))
                })
                .collect();
            for (at, joined) in joined {
                page.chars[at].value = joined;
            }
            let count = page.fonts.len() as u16;
            let small = is_sized && page.chars[word.start].size < 0.85 * text_size;
            let name = if small { "" } else { face.name() };
            let font = *fonts.entry(name).or_insert(count);
            if font == count {
                page.fonts.push(name.into());
            }
            for c in &mut page.chars[chars] {
                if !name.is_empty() {
                    c.font = font;
                }
                if c.size < SMALLEST {
                    // Letters above and below the line.
                    let usual = face.width(c.value).filter(|_| is_drawn(c));
                    let part = usual.map(|usual| width(c) / (usual * text));
                    let scale = part.filter(|part| *part < 0.84 * scale).unwrap_or(scale);
                    c.size = text_size * scale;
                }
            }
        }
    }
}

/// Bold words in other fonts: no letter is narrower than elsewhere on the page, and most are wider.
fn wider_words(page: &mut PageText, letters: &[Char], lines: &[Vec<Range<usize>>]) {
    let mut widths: HashMap<char, Vec<f32>> = HashMap::new();
    for c in letters {
        widths.entry(c.value).or_default().push(width(c) / c.size);
    }
    let usual = widths.into_iter().filter(|(_, widths)| widths.len() > 2);
    let usual: HashMap<char, f32> = usual
        .map(|(c, widths)| (c, most_common(widths).0))
        .collect();
    let bold = page.fonts.len() as u16;
    let mut any = false;
    for word in lines.iter().flatten() {
        let known = page.chars[word.clone()].iter();
        let known: Vec<f32> = known
            .filter_map(|c| Some(width(c) / c.size / usual.get(&c.value)?))
            .collect();
        let average = known.iter().sum::<f32>() / known.len() as f32;
        if known.len() > 2 && average > 1.04 && known.iter().all(|ratio| *ratio > 0.985) {
            any = true;
            for c in &mut page.chars[word.clone()] {
                c.font = bold;
            }
        }
    }
    if any {
        page.fonts.push(Face::Bold.name().into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frakreader_model::Rect;

    const TEXT: &str = "the old kites land on tall roads and lakes near here then rest";

    /// Lines of text with their size. A word begins with `*` if it is bold, with `_` in italics, and
    /// with `^` in small capitals. Widths are rounded to 600 dots in an inch.
    fn page(lines: &[(&str, f32)], size: impl Fn(f32) -> f32) -> PageText {
        let mut page = PageText {
            fonts: vec![String::new()],
            ..PageText::default()
        };
        let space = |value: char| Char {
            value,
            font: 0,
            size: 1.0,
            bounds: Rect::default(),
        };
        let mut base = 100.0;
        for (text, own) in lines {
            let mut x = 50.0;
            for word in text.split(' ') {
                let face = match word.chars().next() {
                    Some('*') => Face::Bold,
                    Some('_') => Face::Italic,
                    Some('^') => Face::Caps,
                    _ => Face::Roman,
                };
                for c in word.trim_start_matches(['*', '_', '^']).chars() {
                    let usual = match c {
                        '\u{c}' => 0.556,
                        // Far out of its width.
                        'f' => 0.42,
                        _ => face.width(c).expect("a letter"),
                    };
                    let width = (own * usual / 0.12).round() * 0.12;
                    page.chars.push(Char {
                        value: c,
                        font: 0,
                        size: size(*own),
                        bounds: Rect {
                            left: x,
                            top: base - 0.6 * own,
                            right: x + width,
                            bottom: base,
                        },
                    });
                    x += width;
                }
                page.chars.push(space(' '));
                x += 0.33 * own;
            }
            page.chars.push(space('\n'));
            base += 1.2 * own;
        }
        page
    }

    /// Each word with its font and its size.
    fn words(page: &PageText) -> Vec<String> {
        let words = page.chars.split(|c| c.value.is_whitespace());
        let words = words.filter(|word| !word.is_empty()).map(|word| {
            let font = &page.fonts[usize::from(word[0].font)];
            let text: String = word.iter().map(|c| c.value).collect();
            format!("{font}{text} {:.0}", word[0].size)
        });
        words.collect()
    }

    #[test]
    fn words_are_known_by_the_widths_of_their_letters() {
        let lines = [
            ("*2 *Rest *of *kites *on *a *test", 14.4),
            (TEXT, 10.0),
            (TEXT, 10.0),
            ("a *kite _rests _there ^Theorem 5", 10.0),
        ];
        // Without sizes, and with sizes that are known.
        for known in [false, true] {
            let mut page = page(&lines, |size| if known { size } else { -0.12 });
            recover(&mut page);
            let words = words(&page);
            let expected = [
                "Bold2 14",
                "BoldRest 14",
                "Boldof 14",
                "Boldkites 14",
                "Boldon 14",
                "Bolda 14",
                "Boldtest 14",
            ];
            assert_eq!(words[..7], expected, "{known}");
            let text = TEXT.split(' ').map(|word| format!("{word} 10"));
            assert!(text.eq(words[7..20].iter().cloned()), "{words:?}");
            let expected = [
                "a 10",
                "Boldkite 10",
                "Italicrests 10",
                "Italicthere 10",
                "SmallCapsTheorem 10",
                "5 10",
            ];
            assert_eq!(words[words.len() - 6..], expected);
        }
    }

    #[test]
    fn joined_letters_and_small_ones_are_known() {
        let lines = [(TEXT, 10.0), (TEXT, 10.0), ("de\u{c}nition", 10.0)];
        let mut page = page(&lines, |_| -0.12);
        recover(&mut page);
        assert_eq!(
            words(&page).last().map(String::as_str),
            Some("deﬁnition 10")
        );
    }

    /// Some files have nothing between the last word of a line and the first one of the next.
    #[test]
    fn a_word_ends_with_its_line_also_if_nothing_says_so() {
        for lines in [
            [("*kites", 14.4), (TEXT, 10.0), (TEXT, 10.0)],
            [(TEXT, 10.0), (TEXT, 10.0), ("*kites", 14.4)],
        ] {
            let mut page = page(&lines, |_| -0.12);
            page.chars.retain(|c| c.value != '\n');
            let ends = |c: &Char, next: &Char| c.bounds.bottom + 1.0 < next.bounds.bottom;
            // The space at the end of each line goes as well.
            let drawn: Vec<Char> = page.chars.iter().copied().filter(is_drawn).collect();
            let last = |c: &Char| {
                let at = drawn.iter().position(|own| own == c);
                at.and_then(|at| drawn.get(at + 1))
                    .is_some_and(|next| ends(c, next))
            };
            let mut kept: Vec<Char> = Vec::new();
            for c in &page.chars {
                if is_drawn(c) || !kept.last().is_some_and(last) {
                    kept.push(*c);
                }
            }
            page.chars = kept;
            recover(&mut page);
            let bold = page
                .chars
                .iter()
                .filter(|c| page.fonts[usize::from(c.font)] == "Bold");
            let bold: String = bold.map(|c| c.value).collect();
            assert_eq!(bold, "kites");
        }
    }

    /// Only the nameless ones are looked at, however many others there are.
    #[test]
    fn letters_with_a_named_font_beside_them_keep_it_and_say_nothing() {
        let lines = [
            ("*Rest", 14.4),
            (TEXT, 10.0),
            (TEXT, 10.0),
            (TEXT, 25.0),
            (TEXT, 25.0),
            (TEXT, 25.0),
        ];
        let mut page = page(&lines, |size| if size > 20.0 { size } else { -0.12 });
        page.fonts.push("Other".into());
        for c in page.chars.iter_mut().filter(|c| c.size > 20.0) {
            c.font = 1;
        }
        let before = page.clone();
        recover(&mut page);
        assert_eq!(words(&page)[..2], ["BoldRest 14", "the 10"]);
        for (now, before) in page.chars.iter().zip(&before.chars) {
            assert!(before.font == 0 || now == before);
        }
    }

    /// Where no size is that of the text, nothing can be told from the widths.
    #[test]
    fn a_page_in_many_sizes_stays_as_it_is() {
        let lines = [
            (TEXT, 8.0),
            (TEXT, 10.0),
            (TEXT, 12.0),
            (TEXT, 14.4),
            (TEXT, 17.0),
            (TEXT, 20.0),
        ];
        let mut page = page(&lines, |_| -0.12);
        let before = page.clone();
        recover(&mut page);
        assert_eq!(page, before);
    }

    #[test]
    fn fonts_with_a_name_and_short_pages_stay_as_they_are() {
        let lines = [("*Rest", 14.4), (TEXT, 10.0), (TEXT, 10.0)];
        let mut named = page(&lines, |size| size);
        named.fonts = vec!["CMR10".into()];
        let before = named.clone();
        recover(&mut named);
        assert_eq!(named, before);
        let mut short = page(&lines[..1], |_| -0.12);
        let before = short.clone();
        recover(&mut short);
        assert_eq!(short, before);
    }
}
