//! Addresses that are printed in the text: arXiv numbers, DOIs and web addresses, also when
//! they go on in the next line.

use frakreader_model::WebAddress;

use super::flow::Letter;

/// Longer ones are not followed further.
const MOST: usize = 300;

/// An address, and the letters it is printed with.
#[derive(Clone, Debug, PartialEq)]
pub struct Printed {
    pub letters: std::ops::Range<usize>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// "math/9508203", "1810.03802v2"
    Arxiv(String),
    Doi(String),
    Page(String),
}

impl What {
    pub fn address(&self) -> Option<WebAddress> {
        WebAddress::new(&match self {
            Self::Arxiv(number) => format!("https://arxiv.org/abs/{number}"),
            Self::Doi(doi) => format!("https://doi.org/{}", escaped(doi)),
            Self::Page(address) => address.clone(),
        })
    }
}

/// A DOI may have signs that mean something else in an address.
fn escaped(doi: &str) -> String {
    let mut address = String::with_capacity(doi.len());
    for c in doi.chars() {
        match c {
            '<' | '>' | '#' | '%' | '?' | '"' | ' ' => {
                address.push_str(&format!("%{:02X}", c as u32));
            }
            c => address.push(c),
        }
    }
    address
}

/// The parts of arXiv before 2007.
const ARCHIVES: [&str; 26] = [
    "math", "math-ph", "alg-geom", "funct-an", "dg-ga", "q-alg", "hep-th", "hep-ph", "hep-lat",
    "hep-ex", "gr-qc", "quant-ph", "cond-mat", "astro-ph", "nlin", "physics", "cs", "solv-int",
    "chao-dyn", "patt-sol", "adap-org", "comp-gas", "nucl-th", "nucl-ex", "cmp-lg", "q-bio",
];

/// The text without breaks, as far as an address goes on: from one letter to the next that is
/// drawn, and over the end of a line if the address cannot have ended there.
fn follow(text: &[Letter], start: usize) -> (String, Vec<usize>) {
    let mut word = String::new();
    let mut at = Vec::new();
    let mut index = start;
    while index < text.len() && at.len() < MOST {
        let letter = &text[index];
        if letter.is_ink() {
            if !letter.c.is_ascii_graphic() && !letter.c.is_alphanumeric() {
                break;
            }
            word.push(letter.c);
            at.push(index);
            index += 1;
            continue;
        }
        // Over the end of a line: after a sign that joins, or before one.
        let Some(next) = text[index..].iter().take(3).position(Letter::is_ink) else {
            break;
        };
        let next = index + next;
        let new_line =
            text[next].row != text[index - 1].row || text[next].page != text[index - 1].page;
        let joins = |c: char| "/-_=&?:~+%".contains(c);
        // "doi: 10.", "arXiv: math"
        let after_colon = matches!(word.to_lowercase().as_str(), "doi:" | "arxiv:");
        let dot =
            word.ends_with('.') && text[next].c.is_ascii_alphanumeric() && has_more(text, next);
        if after_colon || new_line && (word.ends_with(joins) || joins(text[next].c) || dot) {
            index = next;
        } else {
            break;
        }
    }
    (word, at)
}

/// Whether what follows looks like the rest of an address and not like a sentence.
fn has_more(text: &[Letter], from: usize) -> bool {
    let word = text[from..]
        .iter()
        .take(40)
        .take_while(|letter| letter.is_ink());
    let word: String = word.map(|letter| letter.c).collect();
    let inner = word.trim_end_matches(['.', ',', ';', ')', ']']);
    inner.contains(['/', '_', '=', '~']) || inner.contains('.') && !inner.ends_with('.')
}

fn starts_word(text: &[Letter], at: usize) -> bool {
    at == 0 || !text[at - 1].c.is_alphanumeric()
}

/// How many bytes of the word are a number of arXiv.
fn arxiv(word: &str) -> Option<usize> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let version = |text: &str| {
        let number = text.strip_prefix('v').map_or(0, digits);
        if (1..3).contains(&number) {
            number + 1
        } else {
            0
        }
    };
    // 1810.03802
    let first = digits(word);
    if first == 4 && word[4..].starts_with('.') {
        let second = digits(&word[5..]);
        let month = word[2..4]
            .parse::<u8>()
            .is_ok_and(|month| (1..=12).contains(&month));
        if (4..=5).contains(&second) && month {
            let end = 5 + second;
            return Some(end + version(&word[end..]));
        }
        return None;
    }
    // math/0309285, math.AG/9903044
    let slash = word.find('/')?;
    let archive = word[..slash].split('.').next()?;
    let known = ARCHIVES.iter().any(|a| a.eq_ignore_ascii_case(archive));
    let number = digits(&word[slash + 1..]);
    let end = slash + 1 + number;
    (known && slash - archive.len() < 4 && number == 7).then(|| end + version(&word[end..]))
}

/// Without what belongs to the sentence around it.
fn trimmed(word: &str) -> &str {
    let mut word = word;
    loop {
        let before = word;
        word = word.trim_end_matches(['.', ',', ';', ':', '\'', '"', '”', '’', '>', '}']);
        for (open, close) in [('(', ')'), ('[', ']')] {
            let count = |sign: char| word.chars().filter(|c| *c == sign).count();
            if word.ends_with(close) && count(close) > count(open) {
                word = &word[..word.len() - 1];
            }
        }
        if word == before {
            return word;
        }
    }
}

/// All addresses in a text.
pub fn find(text: &[Letter]) -> Vec<Printed> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let c = text[at].c.to_ascii_lowercase();
        let may_start = c.is_ascii_alphabetic() || c.is_ascii_digit();
        if !may_start || !starts_word(text, at) {
            at += 1;
            continue;
        }
        match printed(text, at) {
            Some(address) => {
                at = address.letters.end;
                found.push(address);
            }
            // On to the next word.
            None => {
                while at < text.len() && text[at].c.is_alphanumeric() {
                    at += 1;
                }
            }
        }
    }
    found
}

fn printed(text: &[Letter], start: usize) -> Option<Printed> {
    // Look at the first letters before following it: most words are no address.
    let first = text[start..].iter().take(10).map(|letter| letter.c);
    let begin: String = first.collect::<String>().to_lowercase();
    let is_web = ["http://", "https://", "www.", "ftp."]
        .iter()
        .any(|s| begin.starts_with(s));
    let is_doi = begin.starts_with("doi") || begin.starts_with("10.");
    let is_arxiv = begin.starts_with("arxiv")
        || begin.starts_with(|c: char| c.is_ascii_digit())
        || ARCHIVES.iter().any(|archive| {
            let length = archive.len().min(10);
            begin.is_char_boundary(length) && begin.starts_with(&archive[..length])
        });
    if !is_web && !is_doi && !is_arxiv {
        return None;
    }
    let (word, at) = follow(text, start);
    let end = |bytes: usize| at[word[..bytes].chars().count() - 1] + 1;
    let small = word.to_lowercase();
    if is_web {
        let address = trimmed(&word);
        let host = address.split("//").last().unwrap_or_default();
        let host = host.split('/').next().unwrap_or_default();
        let host = host.trim_start_matches("www.");
        if !host.contains('.') || host.len() < 4 {
            return None;
        }
        let whole = if small.starts_with("http") {
            address.to_owned()
        } else {
            format!("http://{address}")
        };
        return Some(Printed {
            letters: start..end(address.len()),
            what: What::Page(whole),
        });
    }
    let skipped = |prefix: &str| {
        let rest = small.strip_prefix(prefix)?;
        Some(word.len() - rest.trim_start_matches([':', '.']).len())
    };
    if is_doi {
        let from = skipped("doi").unwrap_or(0);
        let doi = trimmed(word.get(from..)?);
        let (prefix, rest) = doi.split_once('/')?;
        let number = prefix.strip_prefix("10.")?;
        let fits = (4..=9).contains(&number.len())
            && number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && rest.len() > 1;
        return fits.then(|| Printed {
            letters: start..end(from + doi.len()),
            what: What::Doi(doi.into()),
        });
    }
    let from = skipped("arxiv").unwrap_or(0);
    let number = word.get(from..)?;
    let length = arxiv(number)?;
    // "1810.03802" alone may be a number like any other.
    if from == 0 && number.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let after = number[length..].chars().next();
    (!after.is_some_and(char::is_alphanumeric)).then(|| Printed {
        letters: start..end(from + length),
        what: What::Arxiv(number[..length].into()),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::passage::rows::Style;
    use frakreader_model::Rect;

    /// Letters 5 wide, 100 to a line. `|` begins a new line, as the text reads: a space.
    pub fn letters(text: &str) -> Vec<Letter> {
        let mut row = 0;
        let mut x = 0.0;
        let all = text.chars().map(|c| {
            if c == '|' || c == '\n' {
                row += 1;
                x = 0.0;
            }
            x += 5.0;
            let space = c.is_whitespace() || c == '|';
            Letter {
                c: if c == '|' { ' ' } else { c },
                style: if space { Style::None } else { Style::Roman },
                small: false,
                taken: false,
                row,
                page: 0,
                column: 0,
                area: if space {
                    Rect::default()
                } else {
                    Rect {
                        left: x,
                        top: 12.0 * row as f32,
                        right: x + 5.0,
                        bottom: 12.0 * row as f32 + 10.0,
                    }
                },
            }
        });
        all.collect()
    }

    fn addresses(text: &str) -> Vec<String> {
        let found = find(&letters(text)).into_iter();
        found
            .filter_map(|p| Some(p.what.address()?.as_str().to_owned()))
            .collect()
    }

    #[test]
    fn numbers_of_arxiv_are_found() {
        for (text, number) in [
            ("see arXiv:1810.03802.", "1810.03802"),
            ("(arXiv:math/0309285v2)", "math/0309285v2"),
            ("arXiv: math.AG/9903044, 1999", "math.AG/9903044"),
            ("preprint hep-th/9711200", "hep-th/9711200"),
            ("Preprint, alg-geom/9503025.", "alg-geom/9503025"),
            ("arXiv:math/|0309285", "math/0309285"),
        ] {
            assert_eq!(
                addresses(text),
                [format!("https://arxiv.org/abs/{number}")],
                "{text}"
            );
        }
        for text in [
            "1810.03802",
            "math/03",
            "arXiv:1899.03802",
            "either/9903044",
            "arXiv",
        ] {
            assert!(addresses(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn dois_and_web_addresses_are_found_without_the_sentence_around_them() {
        for (text, address) in [
            (
                "doi:10.1214/aop/1024404421.",
                "https://doi.org/10.1214/aop/1024404421",
            ),
            ("DOI 10.1000/x(1)2, and", "https://doi.org/10.1000/x(1)2"),
            ("(see http://www.a.org/b_c).", "http://www.a.org/b_c"),
            ("at www.a.org/x, too", "http://www.a.org/x"),
            (
                "https://a.org/one/|two.html is",
                "https://a.org/one/two.html",
            ),
            ("https://a.org/one.|Then it", "https://a.org/one"),
        ] {
            assert_eq!(addresses(text), [address], "{text}");
        }
        for text in ["10.5/2", "http://", "www.x", "doi", "10.1214"] {
            assert!(addresses(text).is_empty(), "{text}");
        }
    }

    #[test]
    fn an_address_ends_where_the_text_goes_on() {
        for (text, address) in [
            ("see https://a.org/x now", "https://a.org/x"),
            ("(https://a.org/x_(y)) is", "https://a.org/x_(y)"),
            ("[https://a.org/x]; and", "https://a.org/x"),
            ("https://a.org/x|and then", "https://a.org/x"),
            ("https://a.org/x-|y/z then", "https://a.org/x-y/z"),
            ("https://a.org/x|/y then", "https://a.org/x/y"),
            ("https://a.org.|b.org is", "https://a.org.b.org"),
            ("https://a.org.|It is so", "https://a.org"),
            ("https://a.org.|it. Then", "https://a.org"),
            ("ftp.a.org/x is", "http://ftp.a.org/x"),
            ("https://a.bc is", "https://a.bc"),
            ("arXiv:1810.0380 is", "https://arxiv.org/abs/1810.0380"),
            (
                "arXiv:1810.03802v12 is",
                "https://arxiv.org/abs/1810.03802v12",
            ),
            (
                "math.AG/9903044v1 is",
                "https://arxiv.org/abs/math.AG/9903044v1",
            ),
            ("doi 10.1000.10/ab is", "https://doi.org/10.1000.10/ab"),
        ] {
            assert_eq!(addresses(text), [address], "{text}");
        }
        for text in [
            "aftermath/9903044",
            "arXiv:1810.03802v123",
            "arXiv:1800.03802",
            "arXiv:1813.03802",
            "arXiv:1810.038",
            "math.ABCD/9903044",
            "math/99030441",
            "10.12/ab",
            "10.1000/a",
            "10.10x0/ab",
            "https://a/b.c",
            "https://a.",
        ] {
            assert!(addresses(text).is_empty(), "{text}: {:?}", addresses(text));
        }
    }
}
