//! Title and authors of the papers in the bibliography, to look for them. In doubt there is no
//! title: a search for something else is worse than none.

use super::flow::Letter;
use super::mentions::is_year;
use crate::passage::rows::Style;

/// The paper that an entry names. If it names several, this is the first one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cited {
    pub authors: String,
    pub title: String,
}

/// Longer ones are no titles, in letters.
const LONGEST: usize = 260;
/// A title in italics goes on after so many other letters, such as those of a formula.
const BETWEEN: usize = 14;

/// Words of names that are written small.
const PARTICLES: [&str; 28] = [
    "i", "vos", "de", "la", "le", "du", "des", "del", "della", "di", "da", "dal", "dos", "do",
    "van", "von", "der", "den", "ter", "ten", "zu", "zur", "vom", "el", "al", "bin", "ibn", "af",
];
/// What joins names.
const JOIN: [&str; 8] = ["and", "&", "et", "und", "y", "with", "avec", "mit"];
/// What may stand behind names.
const EDITORS: [&str; 7] = ["ed", "eds", "editor", "editors", "jr", "sr", "hrsg"];
/// What follows a title and is written small.
const AFTER: [&str; 21] = [
    "in",
    "preprint",
    "submitted",
    "to",
    "available",
    "arxiv",
    "http",
    "https",
    "vol",
    "volume",
    "ph",
    "phd",
    "thesis",
    "unpublished",
    "electronic",
    "translated",
    "edited",
    "second",
    "third",
    "pp",
    "dans",
];
/// What stands where a title would, and is none.
const NO_TITLES: [&str; 12] = [
    "private communication",
    "personal communication",
    "preprint",
    "in preparation",
    "in progress",
    "to appear",
    "unpublished",
    "work in progress",
    "submitted",
    "ph.d",
    "phd",
    "arxiv",
];

type Letters = [(char, Style)];

/// The letters of an entry with one space between two words, and without its label.
fn letters(entry: &[Letter], label: &str) -> Vec<(char, Style)> {
    let mut all: Vec<(char, Style)> = Vec::with_capacity(entry.len());
    for letter in entry {
        let c = if letter.c == '\n' { ' ' } else { letter.c };
        if c != ' ' {
            // "Smith,J." where a space is missing.
            if c.is_uppercase() && all.last().is_some_and(|(c, _)| *c == ',') {
                all.push((' ', Style::None));
            }
            all.push((c, letter.style));
        } else if all.last().is_some_and(|(c, _)| *c != ' ') {
            all.push((' ', Style::None));
        }
    }
    let mut at = 0;
    if !label.is_empty() {
        let skip = |at: usize, signs: &str| {
            let signs = all[at..]
                .iter()
                .take_while(|(c, _)| signs.contains(*c))
                .count();
            at + signs
        };
        at = skip(0, "[( ");
        let shown = |c: &char| !c.is_whitespace();
        let wanted = label.chars().filter(shown).count();
        let here = |at: usize| all[at..].iter().map(|(c, _)| *c).filter(shown).take(wanted);
        if here(at).eq(label.chars().filter(shown)) {
            let mut left = wanted;
            while left > 0 {
                left -= usize::from(all[at].0 != ' ');
                at += 1;
            }
            at = skip(at, "]). ");
        } else {
            at = 0;
        }
    }
    all.drain(..at);
    while all.last().is_some_and(|(c, _)| *c == ' ') {
        all.pop();
    }
    all
}

fn string(letters: &Letters) -> String {
    letters.iter().map(|(c, _)| *c).collect()
}

/// A word with the signs around it.
struct Word {
    start: usize,
    end: usize,
    text: String,
}

fn words(text: &Letters, from: usize) -> Vec<Word> {
    let mut words = Vec::new();
    let mut start = from;
    for at in from..=text.len() {
        if text.get(at).is_none_or(|(c, _)| *c == ' ') {
            if at > start {
                words.push(Word {
                    start,
                    end: at,
                    text: string(&text[start..at]),
                });
            }
            start = at + 1;
        }
    }
    words
}

/// What a word is without the signs behind it, in small letters.
fn bare(word: &str) -> String {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    word.to_lowercase()
}

/// First letters of names that are written with two.
const TWO: [&str; 20] = [
    "Yu", "Ya", "Ch", "Th", "Ph", "Kh", "Sh", "Zh", "Ju", "Ja", "Je", "Ts", "Ye", "Dž", "Gy", "St",
    "Jo", "Wm", "Cz", "Sz",
];

/// "J.", "J.-P.", "Yu.", "J.W.", and "JW" or "J.W" without points.
fn is_initial(word: &str) -> bool {
    let word = word.trim_end_matches([',', ';', ':']);
    let mut parts = word.split(['.', '-']).filter(|part| !part.is_empty());
    let one = |part: &str| {
        let mut letters = part.chars();
        letters.next().is_some_and(char::is_uppercase) && letters.next().is_none()
    };
    let point = word.contains('.');
    let capitals = (1..=2).contains(&word.chars().count()) && word.chars().all(char::is_uppercase);
    word.starts_with(char::is_uppercase)
        && (!point && capitals || point && parts.all(|part| one(part) || TWO.contains(&part)))
}

/// Whether this may be a part of a name.
fn is_name(word: &str) -> bool {
    let inner = word.trim_matches(|c: char| !c.is_alphanumeric());
    let small = inner.to_lowercase();
    inner.starts_with(char::is_uppercase) && !inner.contains(|c: char| c.is_ascii_digit())
        || PARTICLES.contains(&small.as_str())
        || inner.starts_with("d'") || inner.starts_with("d’")
        // An accent may stand beside its letter, or on its own.
        || word.contains(['¸', '´', '`', '¨', '˙', '˘', 'ˇ', '˜'])
        || inner.is_empty() && !word.is_empty()
}

/// The words up to a comma, a point or a colon.
struct Segment {
    words: std::ops::Range<usize>,
    /// "J. Smith", "John Smith", "Smith"
    names: bool,
    initials: bool,
    /// "and J. Smith"
    joined: bool,
    /// "J. and Jones", "J., and Jones"
    first_initial: bool,
    comma: bool,
}

/// Whether something ends with this word: "Smith," or "theory.", but not "J." or "St.".
fn ends(word: &str, next: Option<&Word>) -> bool {
    match word.chars().last() {
        Some(',' | ';' | ':' | '?' | '!') => true,
        Some('.') => {
            let letters = word.chars().filter(|c| c.is_alphabetic()).count();
            let abbreviated = matches!(bare(word).as_str(), "st" | "al" | "jr" | "sr" | "ste");
            let goes_on = next.is_some_and(|next| next.text.starts_with(char::is_lowercase));
            !is_initial(word) && !(abbreviated && next.is_some()) && !(goes_on && letters < 5)
        }
        _ => false,
    }
}

fn segments(words: &[Word]) -> Vec<Segment> {
    let mut all = Vec::new();
    let mut start = 0;
    for (at, word) in words.iter().enumerate() {
        let next = words.get(at + 1);
        // "Smith, J. (1990)", "Smith, J. On the"
        let year = next.is_some_and(|next| year(&next.text));
        if !ends(&word.text, next) && next.is_some() && !year {
            continue;
        }
        let own = &words[start..=at];
        let small = |word: &Word| bare(&word.text);
        let joins = |word: &Word| JOIN.contains(&small(word).as_str()) || word.text == "&";
        let editor = |word: &Word| EDITORS.contains(&small(word).as_str());
        let initial = |word: &Word| is_initial(&word.text);
        all.push(Segment {
            words: start..at + 1,
            names: own
                .iter()
                .all(|w| joins(w) || editor(w) || initial(w) || is_name(&w.text)),
            // The point of "Smith BC." ends the names.
            initials: own
                .iter()
                .any(|w| initial(w) || is_initial(w.text.trim_end_matches('.')))
                || own.iter().any(editor),
            joined: own.iter().any(joins),
            first_initial: own.first().is_some_and(initial),
            comma: word.text.ends_with([',', ';']),
        });
        start = at + 1;
    }
    all
}

/// "(1990)", "1990a.", "[1990],"
fn year(word: &str) -> bool {
    let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
    let digits = bare.trim_end_matches(|c: char| c.is_ascii_lowercase());
    is_year(digits) && bare.len() < digits.len() + 2
}

/// The word after the names of the authors.
fn after_names(words: &[Word]) -> usize {
    let segments = segments(words);
    let mut at = 0;
    // If the first one has initials, all have.
    let initials = segments.first().is_some_and(|first| {
        first.initials
            || segments
                .get(1)
                .is_some_and(|next| next.names && next.first_initial)
    });
    while let Some(segment) = segments.get(at) {
        // Whole names, "John Smith, Jane Doe, and Max Lee", are told from a title by the
        // last one.
        let listed = || {
            let rest = segments[at + 1..].iter();
            let mut rest = rest.take_while(|next| next.names);
            segment.comma && segment.words.len() <= 4 && rest.any(|next| next.joined)
        };
        let next = segments.get(at + 1);
        let next = next.is_some_and(|next| next.names && next.first_initial);
        let alone = segment.words.len() <= 5 && next && segment.comma;
        let person = segment.names
            && segment.words.len() <= 14
            && (at == 0 || segment.initials || alone || !initials && (segment.joined || listed()));
        if !person {
            break;
        }
        at += 1;
    }
    let mut word = segments.get(at).map_or(words.len(), |s| s.words.start);
    if at == 0 {
        // "J. Smith On the theory": nothing tells where the names end.
        return 0;
    }
    // "Smith, J. (1990)."
    while words
        .get(word)
        .is_some_and(|w| year(&w.text) || EDITORS.contains(&bare(&w.text).as_str()))
    {
        word += 1;
    }
    word
}

/// The first words in italics, with the formulas between them.
fn italics(text: &Letters, from: usize) -> Option<(usize, usize)> {
    let is = |at: &usize| text[*at].1 == Style::Italic && text[*at].0.is_alphabetic();
    let start = (from..text.len()).find(is)?;
    let mut last = start;
    for at in start + 1..text.len() {
        if is(&at) {
            // Between the parts of a title there may be a formula, but no new sentence.
            let gap = string(&text[last + 1..at]);
            let roman = text[last + 1..at]
                .iter()
                .any(|(c, style)| c.is_alphabetic() && *style == Style::Roman);
            if gap.chars().count() > BETWEEN && roman || gap.chars().count() > 3 * BETWEEN {
                break;
            }
            last = at;
        }
    }
    let letters = (start..=last).filter(is).count();
    (letters > 3).then_some((start, last + 1))
}

/// Where a title in italics ends that goes on with a formula or a number: "operators on Γ(m),".
/// Nothing if it seems to go on in other letters.
fn formula_end(text: &Letters, end: usize) -> Option<usize> {
    let rest = text[end..].iter().take(BETWEEN + 1);
    let stop = rest.into_iter().position(|(c, _)| ",.;:?!".contains(*c));
    let is_end = text.len() <= end + BETWEEN;
    stop.map(|stop| end + stop).or(is_end.then_some(end))
}

/// Where a title in the letters of everything else ends that begins here.
///
/// With `commas` a comma ends it as well, as it does in entries that have one behind the names.
fn title_end(text: &Letters, words: &[Word], commas: bool) -> usize {
    let mut end = words.last().map_or(0, |word| word.end);
    for (at, word) in words.iter().enumerate() {
        let Some(next) = words.get(at + 1) else { break };
        // "Graphs I. Math. Ann." and "of X. Math. Ann.", but not "by J. Smith".
        let point = word.text.ends_with('.')
            && !(is_initial(&word.text)
                && word.text.len() == 2
                && !word.text.starts_with(['I', 'V', 'X']));
        let stops = point || word.text.ends_with(['?', '!', ',', ';']);
        if !stops {
            continue;
        }
        let small = bare(&next.text);
        let first = next.text.chars().next().unwrap_or(' ');
        let journal = text[next.start..next.end]
            .iter()
            .any(|(c, style)| c.is_alphabetic() && *style == Style::Italic);
        let new = if word.text.ends_with(['.', '?', '!']) {
            !first.is_lowercase() || AFTER.contains(&small.as_str())
        } else {
            journal
                || commas
                    && (first.is_uppercase()
                        || first.is_ascii_digit()
                        || "([".contains(first)
                        || AFTER.contains(&small.as_str()))
        };
        if new {
            end = word.end;
            break;
        }
    }
    end
}

/// The words between two quotation marks.
/// The names before them end at `from`, unless nothing tells where they do.
fn quoted(text: &Letters, from: usize) -> Option<(usize, usize)> {
    let c = |at: usize| text.get(at).map(|(c, _)| *c);
    let opens = |at: &usize| {
        matches!(c(*at), Some('“' | '«' | '„' | '"'))
            || c(*at) == Some('”') && *at == from
            // In old fonts.
            || c(*at) == Some('\\') && c(at + 1).is_some_and(char::is_alphabetic)
            || c(*at) == Some('`') && c(at + 1) == Some('`')
            // Two that are drawn as one letter each.
            || c(*at) == Some('‘') && c(at + 1) == Some('‘')
    };
    let start = (0..text.len()).find(opens)?;
    // Others are a part of the title: "The so-called “graph” of".
    let before = text[..start].iter().rev().find(|(c, _)| *c != ' ');
    let begins = before.is_none_or(|(c, _)| ",.:;—)".contains(*c));
    if !(start == from || from == 0 && begins) {
        return None;
    }
    let first = (start + 1..text.len()).find(|at| c(*at).is_some_and(char::is_alphanumeric))?;
    let closes = |at: &usize| {
        matches!(c(*at), Some('”' | '»' | '"'))
            || c(*at) == Some('“') && c(start) == Some('„')
            || matches!(c(*at), Some('’' | '\'')) && c(at + 1) == c(*at)
    };
    let end = (first..text.len()).find(closes)?;
    let words = string(&text[first..end]);
    let mut words = words.split(|c: char| !c.is_alphabetic());
    words
        .any(|word| word.chars().count() > 3)
        .then_some((first, end))
}

fn tidy(letters: &Letters) -> String {
    let text = string(letters);
    let ends = |c: char| c.is_whitespace() || ",.;:-–—“”\"'’‘`\\".contains(c);
    let text = text.trim_matches(ends);
    // "Moduli of curves (2001)"
    let bare = text.rsplit_once(" (").filter(|(_, last)| year(last));
    bare.map_or(text, |(title, _)| title.trim_matches(ends))
        .to_owned()
}

/// Reads an entry. `before` are the authors of the one before it, which a line stands for.
pub fn cited(entry: &[Letter], label: &str, before: &str) -> Cited {
    let text = letters(entry, label);
    // "———, On the"
    let line = text
        .iter()
        .take_while(|(c, _)| "-–—_−⸺⸻ ,.:".contains(*c))
        .count();
    let same = line > 0;
    let words = words(&text, line);
    let after = if same { 0 } else { after_names(&words) };
    let from = words.get(after).map_or(text.len(), |word| word.start);
    let italic = italics(&text, line);
    // Names in italics, or all of it.
    let italic = italic.filter(|(start, end)| *start > line || same || *end < from);
    let (start, end) = if let Some(found) = quoted(&text, if same { line } else { from }) {
        found
    } else if let Some((start, end)) = italic
        .filter(|(start, _)| *start <= from + 1)
        .and_then(|(start, end)| Some((start, formula_end(&text, end)?)))
    {
        (start, end)
    } else {
        // "J. Smith, On", "J. Smith (1990) On", "J. Smith. — On"
        let last = after.checked_sub(1).map(|last| words[last].text.as_str());
        let commas = last
            .is_some_and(|last| last.ends_with(',') || year(last) && last.ends_with(')'))
            || same && string(&text[..line]).contains(',')
            || words
                .get(after)
                .is_some_and(|word| word.text == "—" || word.text == "–");
        (from, title_end(&text, &words[after..], commas))
    };
    // "J. Smith and _Title_" was cut in a name.
    if start >= end {
        return Cited::default();
    }
    let title = tidy(&text[start..end]);
    let small = title.to_lowercase();
    let long_words = title.split(|c: char| !c.is_alphabetic());
    // Without names it may be anything, such as the address of the author.
    let known = same || start > from || after > 0;
    let sane = known
        && title.chars().count() <= LONGEST
        && long_words.into_iter().any(|word| word.chars().count() > 3)
        && !NO_TITLES.iter().any(|none| small.starts_with(none))
        && !small.contains("in preparation")
        && !small.contains("://");
    let authors = if same {
        before.to_owned()
    } else {
        let names = string(&text[line.min(start)..start]);
        let names = names.trim_matches(|c: char| " ,:;-–—“”„\"«‘`\\".contains(c));
        // A year behind them.
        let words = names.split(' ').filter(|word| !year(word));
        words.collect::<Vec<_>>().join(" ")
    };
    let authors = authors.trim_end_matches([',', ' ', ':', ';', '—']);
    let last = authors.rsplit(' ').next().unwrap_or_default();
    let authors = if is_initial(last) {
        authors
    } else {
        authors.trim_end_matches('.')
    };
    Cited {
        authors: authors.to_owned(),
        title: if sane { title } else { String::new() },
    }
}

/// The last names, at most so many: "Smith" and "Jones" for "J. Smith and A. B. Jones".
pub fn surnames(authors: &str, most: usize) -> Vec<&str> {
    let mut names = Vec::new();
    let mut last = None;
    for word in authors.split_whitespace() {
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let small = bare.to_lowercase();
        let joins = JOIN.contains(&small.as_str()) || word == "&";
        if joins {
            names.extend(last.take());
            continue;
        }
        let long = bare.chars().count() > 1 && !is_initial(word);
        if long && bare.starts_with(char::is_uppercase) && !EDITORS.contains(&small.as_str()) {
            // "J.Smith"
            last = Some(bare.rsplit('.').next().unwrap_or(bare));
        }
        if word.ends_with([',', ';']) {
            names.extend(last.take());
        }
    }
    names.extend(last);
    names.truncate(most);
    names
}

#[cfg(test)]
mod tests;
