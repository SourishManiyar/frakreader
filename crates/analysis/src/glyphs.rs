//! What characters mean: signs that PDFium reports wrongly, accents that TeX draws apart
//! from their letters, and how letters are compared in a search.

use frakreader_model::{Char, PageText};

use crate::lines::without_subset_prefix;
use crate::shapes::{self, SMALLEST};

/// Stands for a character that has become part of another one, or has no meaning.
pub const NOTHING: char = '\0';
/// What PDFium reports for a hyphen that divides a word at the end of a line.
pub const DIVIDED: char = '\u{2}';

/// Letters with an accent: each group is an accent, then pairs of a plain and an accented
/// letter.
const ACCENTED: [(&str, &str); 13] = [
    (
        "´\u{301}",
        "AÁEÉIÍOÓUÚYÝCĆNŃSŚZŹLĹRŔaáeéiíoóuúyýcćnńsśzźlĺrŕıí",
    ),
    ("`\u{300}", "AÀEÈIÌOÒUÙaàeèiìoòuùıì"),
    (
        "ˆ^\u{302}",
        "AÂEÊIÎOÔUÛCĈGĜHĤJĴSŜWŴYŶaâeêiîoôuûcĉgĝhĥjĵsŝwŵyŷıî",
    ),
    ("¨\u{308}", "AÄEËIÏOÖUÜYŸaäeëiïoöuüyÿıï"),
    ("˜~\u{303}", "AÃNÑOÕIĨUŨaãnñoõiĩuũıĩ"),
    ("˚\u{30A}", "AÅUŮaåuů"),
    ("˝\u{30B}", "OŐUŰoőuű"),
    ("ˇ\u{30C}", "CČDĎEĚNŇRŘSŠTŤZŽGǦcčdďeěnňrřsštťzžgǧ"),
    ("˘\u{306}", "AĂGĞUŬEĔIĬOŎaăgğuŭeĕiĭoŏ"),
    ("¯\u{304}", "AĀEĒIĪOŌUŪaāeēiīoōuū"),
    ("˙\u{307}", "ZŻEĖIİCĊGĠzżeėcċgġ"),
    ("¸\u{327}", "CÇSŞTŢGĢKĶLĻNŅcçsştţgģkķlļnņ"),
    ("˛\u{328}", "AĄEĘIĮUŲaąeęiįuų"),
];

fn pairs(letters: &str) -> impl Iterator<Item = (char, char)> {
    let mut letters = letters.chars();
    std::iter::from_fn(move || letters.next().zip(letters.next()))
}

/// The letter with this accent on it.
fn accented(letter: char, accent: char) -> Option<char> {
    let (_, letters) = ACCENTED.iter().find(|(a, _)| a.contains(accent))?;
    pairs(letters).find(|(plain, _)| *plain == letter)?.1.into()
}

fn is_accent(c: char) -> bool {
    !c.is_ascii() && ACCENTED.iter().any(|(accents, _)| accents.contains(c)) || c == '`'
}

/// Whether something is drawn there, so that it can be selected.
pub fn is_ink(c: &Char) -> bool {
    !c.value.is_whitespace()
        && c.value != NOTHING
        && c.bounds.right > c.bounds.left
        && c.bounds.bottom > c.bounds.top
}

/// Large signs in the font CMEX, by their number there. PDFium has no names for them.
fn large_sign(number: char) -> Option<char> {
    Some(match number as u32 {
        0x00 | 0x10 | 0x12 | 0x20 => '(',
        0x01 | 0x11 | 0x13 | 0x21 => ')',
        0x02 | 0x14 | 0x22 | 0x68 => '[',
        0x03 | 0x15 | 0x23 | 0x69 => ']',
        0x04 | 0x16 | 0x24 | 0x6A => '⌊',
        0x05 | 0x17 | 0x25 | 0x6B => '⌋',
        0x06 | 0x18 | 0x26 | 0x6C => '⌈',
        0x07 | 0x19 | 0x27 | 0x6D => '⌉',
        0x08 | 0x1A | 0x28 | 0x6E => '{',
        0x09 | 0x1B | 0x29 | 0x6F => '}',
        0x0A | 0x1C | 0x2A | 0x44 => '⟨',
        0x0B | 0x1D | 0x2B | 0x45 => '⟩',
        0x0C => '|',
        0x0D => '∥',
        0x0E | 0x1E | 0x2C | 0x2E => '/',
        0x0F | 0x1F | 0x2D | 0x2F => '\\',
        0x46 | 0x47 => '⨆',
        0x48 | 0x49 => '∮',
        0x4A | 0x4B => '⨀',
        0x4C | 0x4D => '⨁',
        0x4E | 0x4F => '⨂',
        0x50 | 0x58 => '∑',
        0x51 | 0x59 => '∏',
        0x52 | 0x5A => '∫',
        0x53 | 0x5B => '⋃',
        0x54 | 0x5C => '⋂',
        0x55 | 0x5D => '⨄',
        0x56 | 0x5E => '⋀',
        0x57 | 0x5F => '⋁',
        0x60 | 0x61 => '∐',
        0x62..=0x64 => 'ˆ',
        0x65..=0x67 => '˜',
        0x70..=0x74 => '√',
        // Arrows are longer by pieces without a head.
        0x78 => '↑',
        0x79 => '↓',
        0x7E => '⇑',
        0x7F => '⇓',
        0x3F | 0x77 => NOTHING,
        // A bracket put together from pieces: its top stands for all of it.
        0xF8EB => '(',
        0xF8F6 => ')',
        0xF8EE => '[',
        0xF8F9 => ']',
        0xF8F1 => '{',
        0xF8FC => '}',
        0xF8E6..=0xF8FE => NOTHING,
        _ => return None,
    })
}

fn negated(sign: char) -> Option<char> {
    Some(match sign {
        '=' => '≠',
        '∈' => '∉',
        '∋' => '∌',
        '⊂' => '⊄',
        '⊆' => '⊈',
        '≤' => '≰',
        '≥' => '≱',
        '<' => '≮',
        '>' => '≯',
        '∼' => '≁',
        '≡' => '≢',
        '|' => '∤',
        '∥' => '∦',
        '∃' => '∄',
        '→' => '↛',
        '≈' => '≉',
        _ => return None,
    })
}

/// Gives signs their meaning and puts accents onto their letters. The characters keep their
/// number and their place.
pub fn repair(page: &mut PageText) {
    // Letters that are drawn upside down in a page that is upside down itself.
    for c in page.chars.iter_mut().filter(|c| c.size <= -SMALLEST) {
        c.size = -c.size;
    }
    shapes::recover(page);
    repair_sizes(page);
    let fonts: Vec<&str> = page
        .fonts
        .iter()
        .map(|f| without_subset_prefix(f))
        .collect();
    let mut slash: Option<usize> = None;
    let mut accents = Vec::new();
    for i in 0..page.chars.len() {
        let c = page.chars[i];
        let drawn = c.bounds.right > c.bounds.left && c.bounds.bottom > c.bounds.top;
        if !drawn {
            continue;
        }
        let font = fonts.get(usize::from(c.font)).copied().unwrap_or("");
        let value = match c.value {
            sign if font.starts_with("CMEX") => large_sign(sign).unwrap_or(sign),
            '`' if font.starts_with("CMMI") => 'ℓ',
            '\u{F}' if font.starts_with("CMMI") => 'ϵ',
            '6' if font.starts_with("CMSY") => '\u{338}',
            other => other,
        };
        page.chars[i].value = value;
        // The stroke through a sign is drawn before it.
        if let Some(stroke) = slash.take()
            && let Some(sign) = negated(value)
        {
            page.chars[stroke].value = NOTHING;
            page.chars[i].value = sign;
        } else if value == '\u{338}' {
            slash = Some(i);
        } else if is_accent(value) {
            accents.push(i);
        }
    }
    for accent in accents {
        put_on_letter(page, accent);
    }
}

/// Fonts made of pictures, as in many old papers, often have the size 1, and are drawn larger.
/// The highest letters of such a font are about as high as its size.
fn repair_sizes(page: &mut PageText) {
    if !page.chars.iter().any(|c| c.size < SMALLEST) {
        return;
    }
    let mut heights = vec![Vec::new(); page.fonts.len()];
    for c in page.chars.iter().filter(|c| c.size < SMALLEST) {
        let height = c.bounds.bottom - c.bounds.top;
        if let Some(own) = heights.get_mut(usize::from(c.font))
            && height.is_finite()
            && height > 0.0
        {
            own.push(height);
        }
    }
    let sizes = heights.into_iter().map(|mut own| {
        own.sort_by(f32::total_cmp);
        // Not the very highest, which may be a bracket.
        own.get(own.len() * 9 / 10).copied()
    });
    let sizes: Vec<Option<f32>> = sizes.collect();
    for c in &mut page.chars {
        if let Some(size) = sizes.get(usize::from(c.font)).copied().flatten()
            && c.size < SMALLEST
            && size > 2.0 * c.size
        {
            c.size = size;
        }
    }
}

/// An accent comes before its letter, after it, or at the end of the line.
fn put_on_letter(page: &mut PageText, accent: usize) {
    /// How many characters away the letter may be. A line has about 80.
    const FAR: usize = 200;

    let Char { value, bounds, .. } = page.chars[accent];
    let centre = (bounds.left + bounds.right) / 2.0;
    let near = accent.saturating_sub(FAR)..(accent + FAR).min(page.chars.len());
    let on_it = |i: &usize| {
        let b = &page.chars[*i].bounds;
        let shared = b.bottom.min(bounds.bottom) - b.top.max(bounds.top);
        let height = (b.bottom - b.top).min(bounds.bottom - bounds.top);
        *i != accent && (b.left..b.right).contains(&centre) && shared > 0.4 * height
    };
    let letter = near
        .filter(on_it)
        .find_map(|i| Some((i, accented(page.chars[i].value, value)?)));
    if let Some((letter, whole)) = letter {
        page.chars[letter].value = whole;
        page.chars[accent].value = NOTHING;
    }
}

/// How a letter is written in a search, where case, accents and ligatures do not count.
pub fn plain(c: char, mut emit: impl FnMut(char)) {
    if c.is_ascii() {
        return emit(c.to_ascii_lowercase());
    }
    let parts = match c {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        'æ' | 'Æ' => "ae",
        'œ' | 'Œ' => "oe",
        'ß' | 'ẞ' => "ss",
        'ø' | 'Ø' => "o",
        'ł' | 'Ł' => "l",
        'đ' | 'Đ' | 'ð' | 'Ð' => "d",
        'ı' => "i",
        '‐'..='―' | '−' => "-",
        '‘' | '’' | '′' => "'",
        '“' | '”' => "\"",
        _ => "",
    };
    if !parts.is_empty() {
        return parts.chars().for_each(emit);
    }
    if is_accent(c) {
        return;
    }
    let letter = ACCENTED
        .iter()
        .find_map(|(_, letters)| pairs(letters).find(|(_, whole)| *whole == c));
    match letter {
        Some(('ı', _)) => emit('i'),
        Some((letter, _)) => emit(letter.to_ascii_lowercase()),
        None => c.to_lowercase().for_each(emit),
    }
}

/// A ligature as the letters it stands for, or nothing.
pub fn ligature(c: char) -> Option<&'static str> {
    Some(match c {
        'ﬀ' => "ff",
        'ﬁ' => "fi",
        'ﬂ' => "fl",
        'ﬃ' => "ffi",
        'ﬄ' => "ffl",
        'ﬅ' | 'ﬆ' => "st",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_form(text: &str) -> String {
        let mut out = String::new();
        text.chars().for_each(|c| plain(c, |c| out.push(c)));
        out
    }

    #[test]
    fn case_accents_and_ligatures_do_not_count() {
        assert_eq!(search_form("Erdős–Rényi"), "erdos-renyi");
        assert_eq!(search_form("ﬁnite Oﬃce Æther"), "finite office aether");
        assert_eq!(search_form("Łukasz ÎÏ"), "lukasz ii");
        assert_eq!(search_form("ΔΣ x−y"), "δσ x-y");
    }

    #[test]
    fn letters_and_signs_have_a_plain_form() {
        for (typed, plain) in [
            ("ﬀ ﬁ ﬂ ﬃ ﬄ ﬅ ﬆ", "ff fi fl ffi ffl st st"),
            ("æ Æ œ Œ ß ẞ", "ae ae oe oe ss ss"),
            ("ø Ø ł Ł đ Đ ð Ð ı", "o o l l d d d d i"),
            ("‐ ‑ – — ― −", "- - - - - -"),
            ("‘ ’ ′ “ ”", "' ' ' \" \""),
            // An accent that has found no letter.
            ("a\u{301}´˝b", "ab"),
        ] {
            assert_eq!(search_form(typed), plain);
        }
        let ligatures = ["ﬀ", "ﬁ", "ﬂ", "ﬃ", "ﬄ", "ﬅ", "ﬆ"];
        let letters = ligatures.map(|c| ligature(c.chars().next().unwrap()));
        let expected = ["ff", "fi", "fl", "ffi", "ffl", "st", "st"];
        assert_eq!(letters, expected.map(Some));
        assert_eq!(ligature('f'), None);
    }

    /// The numbers are those of the font CMEX10, see the TeXbook, appendix F. The fixture
    /// `large-signs.pdf` has some of them, as TeX sets them.
    #[test]
    fn the_large_signs_of_tex_are_known() {
        for (first, signs) in [
            (0x00, "()[]⌊⌋⌈⌉{}⟨⟩|∥/\\"),
            (0x10, "()()[]⌊⌋⌈⌉{}⟨⟩/\\"),
            (0x20, "()[]⌊⌋⌈⌉{}⟨⟩/\\/\\"),
            (0x44, "⟨⟩⨆⨆∮∮⨀⨀⨁⨁⨂⨂"),
            (0x50, "∑∏∫⋃⋂⨄⋀⋁∑∏∫⋃⋂⨄⋀⋁"),
            (0x60, "∐∐ˆˆˆ˜˜˜[]⌊⌋⌈⌉{}"),
            (0x70, "√√√√√"),
            (0x78, "↑↓"),
            (0x7E, "⇑⇓"),
        ] {
            for (number, sign) in (first..).zip(signs.chars()) {
                let found = large_sign(char::from_u32(number).unwrap());
                assert_eq!(found, Some(sign), "{number:#x}");
            }
        }
        // Tall brackets are made of pieces, of which one stands for all.
        let pieces = "\u{F8EB}\u{F8EC}\u{F8ED}\u{F8F6}\u{F8F7}\u{F8F8}\u{F8EE}\u{F8EF}\
                      \u{F8F9}\u{F8FA}\u{F8F1}\u{F8F2}\u{F8FC}\u{F8FD}";
        let whole = pieces.chars().filter_map(large_sign);
        assert_eq!(
            whole.filter(|c| *c != NOTHING).collect::<String>(),
            "()[]{}"
        );
        assert_eq!(large_sign('\u{F8FF}'), None);
        assert_eq!(large_sign('α'), None);
    }

    #[test]
    fn a_stroke_negates_the_sign_after_it() {
        let signs = "=∈∋⊂⊆≤≥<>∼≡|∥∃→≈".chars();
        let negations = signs.map(|sign| negated(sign).unwrap());
        assert_eq!(negations.collect::<String>(), "≠∉∌⊄⊈≰≱≮≯≁≢∤∦∄↛≉");
        assert_eq!(negated('a'), None);
    }

    /// Characters with their font and their bounds: left, top, right, bottom.
    fn repaired(chars: &[(char, &str, [f32; 4])]) -> String {
        let mut page = PageText::default();
        for (value, font, [left, top, right, bottom]) in chars.iter().copied() {
            page.chars.push(Char {
                value,
                font: page.fonts.len() as u16,
                size: 10.0,
                bounds: frakreader_model::Rect {
                    left,
                    top,
                    right,
                    bottom,
                },
            });
            page.fonts.push(font.into());
        }
        repair(&mut page);
        page.chars.iter().map(|c| c.value).collect()
    }

    #[test]
    fn signs_are_only_changed_in_the_fonts_that_need_it() {
        let place = [10.0, 10.0, 20.0, 20.0];
        let one = |value, font| repaired(&[(value, font, place)]);
        assert_eq!(one('`', "CMMI10"), "ℓ");
        assert_eq!(one('`', "CMR10"), "`");
        assert_eq!(one('\u{F}', "ABCDEF+CMMI7"), "ϵ");
        assert_eq!(one('\u{F}', "CMR10"), "\u{F}");
        assert_eq!(one('6', "CMSY10"), "\u{338}");
        assert_eq!(one('6', "CMMI10"), "6");
        assert_eq!(one('M', "CMEX10"), "⨁");
        assert_eq!(one('M', "CMSY10"), "M");
        // What takes no room is not drawn, and stands for itself.
        for empty in [[10.0, 10.0, 10.0, 20.0], [10.0, 10.0, 20.0, 10.0]] {
            assert_eq!(repaired(&[('M', "CMEX10", empty)]), "M");
        }
    }

    #[test]
    fn an_accent_goes_onto_the_letter_under_its_middle() {
        let accent = |left: f32, top: f32| ('´', "CMR10", [left, top, left + 4.0, top + 8.0]);
        let letter = |c, left: f32| (c, "CMR10", [left, 10.0, left + 6.0, 20.0]);
        let word = |accent| repaired(&[letter('a', 30.0), letter('e', 36.0), accent]);
        assert_eq!(word(accent(31.0, 8.0)), "áe\0");
        assert_eq!(word(accent(37.0, 8.0)), "aé\0");
        // As the first character, before its letter.
        let before = repaired(&[accent(31.0, 8.0), letter('a', 30.0)]);
        assert_eq!(before, "\0á");
        // More over one than over the other.
        assert_eq!(word(accent(33.0, 8.0)), "áe\0");
        assert_eq!(word(accent(34.5, 8.0)), "aé\0");
        // On the line above or below, and beside the word.
        for far in [accent(31.0, 2.0), accent(31.0, 17.0), accent(50.0, 8.0)] {
            assert_eq!(word(far), "ae´");
        }
        // No such letter exists.
        assert_eq!(repaired(&[letter('q', 30.0), accent(31.0, 8.0)]), "q´");
    }

    #[test]
    fn only_what_is_drawn_can_be_selected() {
        let ink = |value, [left, top, right, bottom]: [f32; 4]| {
            is_ink(&Char {
                value,
                font: 0,
                size: 10.0,
                bounds: frakreader_model::Rect {
                    left,
                    top,
                    right,
                    bottom,
                },
            })
        };
        assert!(ink('a', [1.0, 1.0, 2.0, 2.0]));
        assert!(!ink(' ', [1.0, 1.0, 2.0, 2.0]));
        assert!(!ink(NOTHING, [1.0, 1.0, 2.0, 2.0]));
        assert!(!ink('a', [1.0, 1.0, 1.0, 2.0]));
        assert!(!ink('a', [1.0, 1.0, 2.0, 1.0]));
    }

    #[test]
    fn every_accented_letter_is_in_its_group_once() {
        for (accents, letters) in ACCENTED {
            assert_eq!(letters.chars().count() % 2, 0, "{letters}");
            for (plain, whole) in pairs(letters) {
                assert!(plain.is_ascii_alphabetic() || plain == 'ı', "{plain}");
                assert!(!whole.is_ascii(), "{whole}");
                let accent = accents.chars().next().unwrap();
                assert_eq!(accented(plain, accent), Some(whole));
            }
        }
    }

    /// As in files of `dvips`, whose pages are upside down.
    #[test]
    fn a_size_below_zero_is_that_of_letters_upside_down() {
        let letter = |size: f32| Char {
            value: 'a',
            font: 0,
            size,
            bounds: frakreader_model::Rect {
                left: 0.0,
                top: 0.0,
                right: 5.0,
                bottom: 7.0,
            },
        };
        let mut page = PageText {
            fonts: vec!["CMR10".into()],
            chars: vec![letter(-9.96), letter(9.96)],
            ..PageText::default()
        };
        repair(&mut page);
        assert!(page.chars.iter().all(|c| c.size == 9.96), "{page:?}");
    }
}
