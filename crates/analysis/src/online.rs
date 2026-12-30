//! Where a cited paper can be read or found on the internet. This only writes addresses:
//! nothing is looked up. A search holds the title and the authors, or the title alone, and
//! nothing else.

use frakreader_model::{Entry, WebAddress};

use crate::index::cited::surnames;
use crate::index::web::What;

/// More of a title does not make a search better, in letters.
const TITLE: usize = 200;
/// So many authors are looked for.
const AUTHORS: usize = 3;

/// Where papers are looked for that have no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    Arxiv,
    Scholar,
    ZbMath,
}

impl Site {
    /// In the order in which they are offered: first where the paper itself can be read.
    pub const ALL: [Self; 3] = [Self::Arxiv, Self::Scholar, Self::ZbMath];

    pub fn name(self) -> &'static str {
        match self {
            Self::Scholar => "Google Scholar",
            Self::ZbMath => "zbMATH Open",
            Self::Arxiv => "arXiv",
        }
    }

    /// Where there is little space.
    pub fn short(self) -> &'static str {
        match self {
            Self::Scholar => "Scholar",
            Self::ZbMath => "zbMATH",
            Self::Arxiv => "arXiv",
        }
    }

    /// Whether it finds a paper by words of its title and names of its authors together. The
    /// search of arXiv finds nothing then, even if all are right.
    fn takes_authors(self) -> bool {
        self != Self::Arxiv
    }

    fn search(self, words: &str) -> Option<WebAddress> {
        let words = escaped(words);
        WebAddress::new(&match self {
            Self::Scholar => format!("https://scholar.google.com/scholar?q={words}"),
            Self::ZbMath => format!("https://zbmath.org/?q={words}"),
            Self::Arxiv => format!("https://arxiv.org/search/?query={words}&searchtype=all"),
        })
    }
}

/// The sites that the user wants to search, in any combination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sites([bool; Site::ALL.len()]);

impl Sites {
    pub const NONE: Self = Self([false; Site::ALL.len()]);

    pub fn has(self, site: Site) -> bool {
        self.0[site as usize]
    }

    #[must_use]
    pub fn with(mut self, site: Site, on: bool) -> Self {
        self.0[site as usize] = on;
        self
    }
}

impl Default for Sites {
    fn default() -> Self {
        Self::NONE.with(Site::Scholar, true)
    }
}

/// What an address leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leads {
    Arxiv,
    Doi,
    Search(Site),
}

impl Leads {
    /// What the button says that opens it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Arxiv => "Open on arXiv",
            Self::Doi => "Open the DOI",
            Self::Search(Site::Scholar) => "Search on Google Scholar",
            Self::Search(Site::ZbMath) => "Search on zbMATH Open",
            Self::Search(Site::Arxiv) => "Search on arXiv",
        }
    }
}

impl Leads {
    /// The same where there is little space.
    pub fn short(self) -> &'static str {
        match self {
            Self::Arxiv => "arXiv",
            Self::Doi => "DOI",
            Self::Search(site) => site.short(),
        }
    }
}

/// Words for an address: letters and digits stay, everything else is written in numbers.
fn escaped(words: &str) -> String {
    let mut address = String::with_capacity(words.len());
    for byte in words.bytes() {
        match byte {
            b' ' => address.push('+'),
            b'-' | b'.' => address.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => address.push(byte.into()),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address
}

/// Only words: other signs mean something of their own in a search.
fn words(text: &str) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '-';
    let text = text.replace(|c| !word(c), " ");
    let parts = text.split(' ').map(|part| part.trim_matches('-'));
    let parts: Vec<&str> = parts.filter(|part| !part.is_empty()).collect();
    parts.join(" ")
}

/// How the paper of an entry can be opened, the best way first. What the entry prints comes
/// before a search. With a DOI alone the paper is still looked for on arXiv, if the user
/// searches there, as a DOI often leads to a page that asks for money. Nothing if the entry
/// neither has an address nor a title that can be told from the rest.
pub fn ways(entry: &Entry, sites: Sites) -> Vec<(Leads, WebAddress)> {
    let arxiv = entry.arxiv.clone().map(What::Arxiv);
    let doi = entry.doi.clone().map(What::Doi);
    let known = [(Leads::Arxiv, arxiv), (Leads::Doi, doi)];
    let known = known.into_iter();
    let known = known.filter_map(|(leads, what)| Some((leads, what?.address()?)));
    let mut ways: Vec<_> = known.collect();
    if entry.title.is_empty() {
        return ways;
    }
    let printed = !ways.is_empty();
    let on_arxiv = ways.iter().any(|(leads, _)| *leads == Leads::Arxiv);
    let wanted = Site::ALL.into_iter().filter(|site| {
        let helps = !printed || *site == Site::Arxiv && !on_arxiv;
        sites.has(*site) && helps
    });
    let mut title = words(&entry.title);
    if let Some((end, _)) = title.char_indices().nth(TITLE) {
        title.truncate(end);
    }
    let authors = words(&surnames(&entry.authors, AUTHORS).join(" "));
    let both = format!("{title} {authors}");
    ways.extend(wanted.filter_map(|site| {
        let words = if site.takes_authors() { &both } else { &title };
        Some((Leads::Search(site), site.search(words.trim())?))
    }));
    ways
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Place, Rect};

    use super::*;

    fn entry(authors: &str, title: &str) -> Entry {
        let place = Place {
            page: 0,
            column: 0,
            area: Rect {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
        };
        Entry {
            label: "1".into(),
            text: "A secret note about someone, Ann. Kites 12 (1990), 1–20".into(),
            arxiv: None,
            doi: None,
            authors: authors.into(),
            title: title.into(),
            start: place,
            free: f32::INFINITY,
            end: place,
        }
    }

    fn only(site: Site) -> Sites {
        Sites::NONE.with(site, true)
    }

    fn all() -> Sites {
        Site::ALL
            .into_iter()
            .fold(Sites::NONE, |sites, site| sites.with(site, true))
    }

    fn labels(entry: &Entry, sites: Sites) -> Vec<&'static str> {
        let ways = ways(entry, sites).into_iter();
        ways.map(|(leads, _)| leads.label()).collect()
    }

    fn addresses(entry: &Entry, site: Site) -> Vec<String> {
        let ways = ways(entry, only(site)).into_iter();
        ways.map(|(leads, address)| format!("{}: {}", leads.label(), address.as_str()))
            .collect()
    }

    #[test]
    fn an_address_that_is_printed_comes_first_and_nothing_is_searched_for() {
        let mut both = entry("A. Adler", "Kites");
        both.arxiv = Some("math/0309285".into());
        both.doi = Some("10.1000/a<b>#1".into());
        assert_eq!(
            addresses(&both, Site::Scholar),
            [
                "Open on arXiv: https://arxiv.org/abs/math/0309285",
                "Open the DOI: https://doi.org/10.1000/a%3Cb%3E%231",
            ]
        );
        assert_eq!(labels(&both, all()), ["Open on arXiv", "Open the DOI"]);
        both.doi = None;
        assert_eq!(labels(&both, all()), ["Open on arXiv"]);
    }

    #[test]
    fn with_a_doi_alone_the_paper_is_still_looked_for_on_arxiv() {
        let mut entry = entry("A. Adler", "Kites");
        entry.doi = Some("10.1000/1".into());
        assert_eq!(labels(&entry, all()), ["Open the DOI", "Search on arXiv"]);
        for site in [Site::Scholar, Site::ZbMath] {
            assert_eq!(labels(&entry, only(site)), ["Open the DOI"]);
        }
        entry.title.clear();
        assert_eq!(labels(&entry, all()), ["Open the DOI"]);
    }

    #[test]
    fn any_combination_of_sites_can_be_searched_and_arxiv_comes_first() {
        let entry = entry("A. Adler", "Kites");
        for chosen in 0..8_u8 {
            let is_chosen = |site: &Site| chosen & (1 << *site as u8) != 0;
            let sites = Site::ALL.into_iter().filter(is_chosen);
            let expected: Vec<Leads> = sites.clone().map(Leads::Search).collect();
            let sites = sites.fold(Sites::NONE, |sites, site| sites.with(site, true));
            let ways = ways(&entry, sites).into_iter();
            let found: Vec<Leads> = ways.map(|(leads, _)| leads).collect();
            assert_eq!(found, expected);
        }
        assert_eq!(labels(&entry, all())[0], "Search on arXiv");
        assert_eq!(
            labels(&entry, Sites::default()),
            ["Search on Google Scholar"]
        );
    }

    #[test]
    fn a_search_holds_the_title_and_the_last_names_but_on_arxiv_the_title_alone() {
        let entry = entry(
            "A. Adler, É. Bird and C. Cole",
            "Kites & strings: a “new” p-map?",
        );
        assert_eq!(
            addresses(&entry, Site::Scholar),
            [
                "Search on Google Scholar: https://scholar.google.com/scholar\
              ?q=Kites+strings+a+new+p-map+Adler+Bird+Cole"
            ]
        );
        assert_eq!(
            addresses(&entry, Site::ZbMath),
            [
                "Search on zbMATH Open: https://zbmath.org/?q=Kites+strings+a+new+p-map+Adler+Bird+Cole"
            ]
        );
        assert_eq!(
            addresses(&entry, Site::Arxiv),
            ["Search on arXiv: https://arxiv.org/search/\
              ?query=Kites+strings+a+new+p-map&searchtype=all"],
            "it finds nothing if there are names among the words of a title"
        );
    }

    #[test]
    fn letters_with_accents_are_written_so_that_every_browser_reads_them() {
        let address = &addresses(&entry("É. Żak", "Über Drachen"), Site::ZbMath)[0];
        assert!(
            address.ends_with("?q=%C3%9Cber+Drachen+%C5%BBak"),
            "{address}"
        );
        assert!(address.is_ascii());
    }

    #[test]
    fn a_long_title_is_cut_and_without_a_title_there_is_no_search() {
        let long = entry("", &"kite ".repeat(100));
        assert!(addresses(&long, Site::Scholar)[0].len() < 300);
        assert!(ways(&entry("A. Adler", ""), all()).is_empty());
    }
}
