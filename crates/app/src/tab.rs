//! One open document and where the reader is in it.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use frakreader_analysis::{Layout, TextLayer, line_at, links, usages};
use frakreader_model::{
    Destination, FileStamp, Index, Link, OutlineItem, PageText, Password, PixelSize, Point, Rect,
    Rgb, Target,
};
use frakreader_render::{Arrangement, DocumentId, Fit, Opened, Place, Spot, Spread, Turn, View};
use frakreader_store::FileHash;
use iced::time::Instant;

use crate::chosen::{Chosen, Way};
use crate::draft::Draft;
use crate::history::History;
use crate::indexer::Attempt;
use crate::inferred::{self, About, Allowed, Reference, Sure};
use crate::needs;
use crate::opened;
use crate::outline::{Outline, on_pages};
use crate::page::{LinkId, Origin};
use crate::preview::Popup;
use crate::preview::pins::Pinned;
use crate::preview::rules::WholeLink;
use crate::search::{Match, Search};
use crate::selection::Selection;
use crate::split::Split;
use crate::usages::{Asked, Topic};

/// How long the mark at the target of a jump stays, and how much of that it fades.
const MARK: Duration = Duration::from_millis(1400);
const FADE: Duration = Duration::from_millis(600);
/// How many pages are kept laid out for previews.
const LAID_OUT: usize = 24;
/// The space between the text and the edge of the mark, in points.
const MARK_SPACE: (f32, f32) = (2.0, 1.5);

/// Shows where a jump has led to.
struct Mark {
    page: usize,
    part: Rect,
    /// When it was first drawn.
    since: Option<Instant>,
}

/// Whether the render thread has the document.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    /// Not yet, or not any more. It is opened when the tab is selected.
    Closed,
    Opening,
    Open,
    Failed(String),
    /// It cannot be opened without a password. One that was tried is wrong.
    Locked {
        tried: bool,
    },
}

/// What is known of what the paper contains, and of where its references point.
#[derive(Clone, Debug, Default)]
pub enum Indexed {
    /// The database has not answered yet.
    #[default]
    Unknown,
    /// It is built once there is nothing else to do.
    Missing,
    Building(Attempt),
    Ready(Arc<Index>),
}

/// Where to go once the document is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    Page {
        page: usize,
        /// Physical pixels per point, instead of fitting the width.
        scale: Option<f64>,
    },
    Spot(Spot),
}

pub struct Tab {
    /// Two tabs with the same document have the same.
    pub id: DocumentId,
    /// Nothing for an empty tab.
    pub path: Option<PathBuf>,
    pub load: Load,
    /// It is taking long to open, which the user is told.
    pub slow: bool,
    /// Seen together with the next tab.
    pub split: Option<Split>,
    /// Opens the document. It is kept until the tab is closed, to open it again after it was
    /// closed to save memory, and never saved.
    pub password: Option<Password>,
    /// What is being typed.
    pub typed_password: Password,
    /// The file as it was when it was opened.
    pub file: Option<FileStamp>,
    /// The file itself, which stays readable if another one takes its place.
    pub source: Option<Arc<File>>,
    /// Identifies the contents. Known a moment after the file was first opened.
    pub hash: Option<FileHash>,
    /// Counts up, to tell which tab was used last.
    pub used: u64,
    pub start: Option<Start>,
    /// Nothing until the document has been open. Stays when it is closed to save memory.
    pub view: Option<View>,
    pub index: Indexed,
    /// Counts how often that was given another one.
    pub index_number: u64,
    /// The index as the rules made it, if the user has put something right in it. `index` is the
    /// corrected one.
    base: Option<Arc<Index>>,
    /// The links of the pages seen so far. Those that lead to a wrong height are corrected
    /// as soon as the index is there.
    links: HashMap<usize, Vec<Link>>,
    /// Links of the document whose page was wrong as well, by page and position. Where they
    /// lead now is inferred.
    moved: HashSet<(usize, usize)>,
    /// Links of the document that do nothing, because the user has said something else about them,
    /// by page and position.
    hidden: HashSet<(usize, usize)>,
    /// On the same pages, the references without a link.
    inferred: HashMap<usize, Vec<Reference>>,
    /// On the same pages, the results, formulas and entries themselves.
    own: HashMap<usize, Vec<(Topic, Link)>>,
    /// Where something is used, as it was last asked for.
    pub usages: Option<Asked>,
    /// What a result depends on, as it was last asked for.
    pub needs: Option<needs::Asked>,
    /// The text of the pages in view and beside them.
    text: HashMap<usize, TextLayer>,
    /// The rows of pages that previews have to do with.
    pub layouts: HashMap<usize, Layout>,
    /// Where the links that are known lead on each page.
    pub stops: HashMap<usize, Vec<Point>>,
    /// The box that shows what a link leads to.
    pub popup: Option<Popup>,
    /// What is pinned in this document, and how far the list of it is scrolled, in logical
    /// pixels.
    pub pins: Vec<Pinned>,
    pub pins_offset: f32,
    /// The colour of the highlights that are listed, if not all are, and how far that list
    /// is scrolled, in logical pixels.
    pub only: Option<Rgb>,
    pub list_offset: f32,
    /// The same for the list of what was put right.
    pub corrections_offset: f32,
    pub selection: Option<Selection>,
    pub search: Option<Search>,
    /// Pages that could not be rendered.
    pub broken: HashSet<usize>,
    mark: Option<Mark>,
    /// Where a jump has led to, until the text there is known and can be marked.
    to_mark: Option<(usize, Point)>,
    pub history: History<Spot>,
    /// The reference that has the keyboard, if `chosen()` still finds it.
    pub chosen: Option<Chosen>,
    /// The keyboard goes on this way once it is known what is on the next page.
    pub choosing: Option<Way>,
    /// What is open, for Esc.
    pub opened: opened::Opened,
    /// Nothing until it has been read, which happens when the sidebar is first shown. Where the
    /// document brings none, it is empty until the index is there.
    pub outline: Option<Outline>,
    /// The outline as the user is changing it, until that is applied.
    pub draft: Option<Draft>,
    /// How far the outline is scrolled, in logical pixels.
    pub outline_offset: f32,
    /// The same for the small pages.
    pub thumbnails_offset: f32,
}

/// Corrects the links of a page. `moved` gets those that lead to another page now.
fn correct(index: &Index, page: usize, links: &mut [Link], moved: &mut HashSet<(usize, usize)>) {
    let elsewhere = links::correct(index, page, links).into_iter();
    moved.extend(elsewhere.map(|number| (page, number)));
}

/// What a page holds itself, as links that lead to it.
fn own_on(index: &Index, page: usize) -> Vec<(Topic, Link)> {
    let found = usages::on_page(index, page).into_iter();
    let links = found.filter_map(|(aim, bounds)| {
        let point = Point {
            x: bounds.left,
            y: bounds.top - 2.0,
        };
        let target = Destination {
            page,
            point: Some(point),
            zoom: None,
        };
        let target = Target::Page(target);
        Some((Topic::of(&aim)?, Link { bounds, target }))
    });
    links.collect()
}

impl Tab {
    pub fn new(id: DocumentId, path: Option<PathBuf>, start: Option<Start>) -> Self {
        Self {
            id,
            path,
            load: Load::Closed,
            slow: false,
            split: None,
            password: None,
            typed_password: Password::default(),
            file: None,
            source: None,
            hash: None,
            used: 0,
            start,
            view: None,
            index: Indexed::default(),
            index_number: 0,
            base: None,
            links: HashMap::new(),
            moved: HashSet::new(),
            hidden: HashSet::new(),
            inferred: HashMap::new(),
            own: HashMap::new(),
            usages: None,
            needs: None,
            text: HashMap::new(),
            layouts: HashMap::new(),
            stops: HashMap::new(),
            popup: None,
            pins: Vec::new(),
            pins_offset: 0.0,
            only: None,
            list_offset: 0.0,
            corrections_offset: 0.0,
            selection: None,
            search: None,
            broken: HashSet::new(),
            mark: None,
            to_mark: None,
            history: History::default(),
            chosen: None,
            choosing: None,
            opened: opened::Opened::default(),
            outline: None,
            draft: None,
            outline_offset: 0.0,
            thumbnails_offset: 0.0,
        }
    }

    /// Another tab with the same document, at the same place.
    pub fn twin(&self) -> Self {
        Self {
            load: self.load.clone(),
            slow: self.slow,
            password: self.password.clone(),
            file: self.file,
            source: self.source.clone(),
            hash: self.hash,
            view: self.view.clone(),
            index: self.index.clone(),
            base: self.base.clone(),
            broken: self.broken.clone(),
            pins: self.pins.clone(),
            ..Self::new(self.id, self.path.clone(), self.start)
        }
    }

    pub fn name(&self) -> Cow<'_, str> {
        match self.path.as_ref().and_then(|path| path.file_stem()) {
            Some(name) => name.to_string_lossy(),
            None => "New tab".into(),
        }
    }

    /// The document is open, for the first time or again. Returns whether the page sizes
    /// have to be read.
    pub fn opened(&mut self, opened: &Opened, window: PixelSize, density: f64) -> bool {
        self.load = Load::Open;
        // That has stopped when the document was closed.
        if matches!(self.index, Indexed::Building(_)) {
            self.index = Indexed::Missing;
        }
        self.broken.clear();
        let same_file = self.file.is_some() && self.file == opened.file;
        self.file = opened.file;
        let old = self.view.take();
        if same_file && let Some(old) = old {
            self.view = Some(old);
            return false;
        }
        if old.is_some() {
            self.hash = None;
            self.index = Indexed::Unknown;
            self.base = None;
            // They may be somewhere else now.
            self.pins.clear();
        }
        // Changed on disk, for example by running LaTeX again: stay at the same place.
        let start = old.map(|old| Start::Spot(old.spot())).or(self.start.take());
        let mut view = View::new(opened.pages, opened.first_page, window);
        view.set_density(density);
        match start {
            Some(Start::Spot(spot)) => view.restore(spot),
            Some(Start::Page { page, scale }) => {
                if let Some(scale) = scale {
                    view.zoom_to(scale, 0.0, 0.0);
                }
                view.go_to(page);
            }
            None => {}
        }
        self.view = Some(view);
        self.links.clear();
        self.moved.clear();
        self.hidden.clear();
        self.inferred.clear();
        self.own.clear();
        self.usages = None;
        self.needs = None;
        self.text.clear();
        self.layouts.clear();
        self.stops.clear();
        self.popup = None;
        self.selection = None;
        self.search = None;
        self.outline = None;
        self.unmark();
        true
    }

    /// Where the reader is, or was when the document was last open.
    pub fn spot(&self) -> Option<Spot> {
        match (&self.view, &self.start) {
            (Some(view), _) => Some(view.spot()),
            (None, Some(Start::Spot(spot))) => Some(*spot),
            (None, _) => None,
        }
    }

    /// The contents are known, and with them the place where the reader was last time. Goes
    /// there, unless the reader has moved already or asked for another place.
    pub fn identified(&mut self, hash: FileHash, place: Option<Spot>) {
        self.hash = Some(hash);
        let Some(place) = place else { return };
        match &mut self.view {
            Some(view) if !view.has_moved() => view.restore(place),
            None if self.start.is_none() => self.start = Some(Start::Spot(place)),
            _ => {}
        }
    }

    pub fn set_links(&mut self, page: usize, mut links: Vec<Link>) {
        if let Indexed::Ready(index) = &self.index {
            // What the user has said about a link changes nothing about the document.
            let base = self.base.as_ref().unwrap_or(index);
            correct(base, page, &mut links, &mut self.moved);
            let hidden = inferred::hidden(index, page, &links);
            self.hidden.extend(hidden.into_iter().map(|at| (page, at)));
            let references = inferred::on_page(index, page, &links);
            self.inferred.insert(page, references);
            self.own.insert(page, own_on(index, page));
        }
        for link in &links {
            links::add_stop(&mut self.stops, link);
        }
        self.links.insert(page, links);
    }

    /// The index is there. From now on links lead to where they should.
    /// `base` is the one that the rules made, and `index` the same as the user has put it right.
    pub fn set_index(&mut self, base: &Arc<Index>, index: Arc<Index>) {
        self.stops.clear();
        for (page, own) in &mut self.links {
            correct(base, *page, own, &mut self.moved);
            own.iter()
                .for_each(|link| links::add_stop(&mut self.stops, link));
        }
        self.use_corrected(base, index);
        self.renew_usages();
        self.renew_needs();
        self.infer_outline();
    }

    /// Takes the headings of the index for an outline, if it is known that the document brings none.
    /// One that is shown already stays, with all that the reader has folded in it.
    pub fn infer_outline(&mut self) {
        let pages = self.view.as_ref().map_or(0, View::pages);
        if let Some(outline) = &mut self.outline
            && outline.is_missing()
            && let Indexed::Ready(index) = &self.index
        {
            outline.infer(&index.outline, pages);
        }
    }

    /// How far the entries of the outline are scrolled, as it is shown now.
    pub fn list_of_outline(&self) -> f32 {
        let draft = self.draft.as_ref().map(|draft| draft.offset);
        draft.unwrap_or(self.outline_offset)
    }

    pub fn list_of_outline_mut(&mut self) -> &mut f32 {
        match &mut self.draft {
            Some(draft) => &mut draft.offset,
            None => &mut self.outline_offset,
        }
    }

    /// The outline that is made from the headings, if they were found.
    pub fn headings_as_outline(&self) -> Option<Vec<OutlineItem>> {
        let Indexed::Ready(index) = &self.index else {
            return None;
        };
        let pages = self.view.as_ref().map_or(0, View::pages);
        Some(on_pages(&index.outline, pages)).filter(|items| !items.is_empty())
    }

    pub(crate) fn use_corrected(&mut self, base: &Arc<Index>, index: Arc<Index>) {
        self.base = (!Arc::ptr_eq(base, &index)).then(|| Arc::clone(base));
        let pages = self.links.iter();
        let pages = pages.map(|(page, links)| (*page, inferred::on_page(&index, *page, links)));
        self.inferred = pages.collect();
        let pages = self.links.iter();
        let hidden = pages.flat_map(|(page, links)| {
            let hidden = inferred::hidden(&index, *page, links).into_iter();
            hidden.map(move |at| (*page, at))
        });
        self.hidden = hidden.collect();
        let pages = self.links.keys();
        self.own = pages.map(|page| (*page, own_on(&index, *page))).collect();
        self.index = Indexed::Ready(index);
        self.index_number += 1;
    }

    /// The link on top at a point of a page.
    pub fn link_on(&self, page: usize, point: Point, allowed: Allowed) -> Option<LinkId> {
        let contains = |area: &Rect| {
            (area.left..area.right).contains(&point.x) && (area.top..area.bottom).contains(&point.y)
        };
        let links = self.links_of(page, allowed);
        let links = links.filter(|(_, link)| contains(&link.bounds));
        links.last().map(|(id, _)| id)
    }

    pub fn has_links(&self, page: usize) -> bool {
        self.links.contains_key(&page)
    }

    /// All links of a page, as far as they are known, and the inferred ones of which anything
    /// is allowed. Those of the document come after these, and what the user has said last, which is
    /// on top.
    pub fn links_of(&self, page: usize, allowed: Allowed) -> impl Iterator<Item = (LinkId, &Link)> {
        let document = self.id;
        let id = move |origin, index| LinkId {
            document,
            origin,
            page,
            index,
        };
        let all = move || self.inferred.get(&page).into_iter().flatten().enumerate();
        let references = all().filter(|(_, own)| !own.by_hand);
        let references = references.map(move |(at, own)| (id(Origin::Index, at), &own.link));
        let references = references.filter(move |(_, link)| allowed.any(&link.target));
        let by_hand = all().filter(|(_, own)| own.by_hand);
        let by_hand = by_hand.map(move |(at, own)| (id(Origin::ByHand, at), &own.link));
        let links = self.links.get(&page).into_iter().flatten().enumerate();
        let links = links.filter(move |(index, _)| !self.hidden.contains(&(page, *index)));
        let links = links.map(move |(index, link)| (id(Origin::Document, index), link));
        references.chain(links).chain(by_hand)
    }

    /// A link with all of its parts, if it leads to a page.
    pub fn whole_link(&self, id: LinkId) -> Option<WholeLink> {
        let link = self.link(id)?;
        let whole = match id.origin {
            Origin::Document => WholeLink::new(id, self.links.get(&id.page)?),
            Origin::Index | Origin::ByHand => WholeLink::inferred(id, self.inferred.get(&id.page)?),
            Origin::Own => WholeLink::alone(id, link),
        };
        let mut whole = whole?;
        whole.topic = self.topic(&whole);
        whole.end = self.end_of(whole.topic);
        Some(whole)
    }

    /// Where a result ends, if the user has said so.
    fn end_of(&self, topic: Option<Topic>) -> Option<frakreader_model::Place> {
        let (Indexed::Ready(index), Some(Topic::Thing(thing))) = (&self.index, topic) else {
            return None;
        };
        let is_moved = index.by_hand.ends.contains(&thing);
        is_moved.then(|| index.things.get(thing).map(|own| own.end))?
    }

    /// A result, a formula or an entry itself, as a link to where it is.
    pub fn own_link(&self, topic: Topic) -> Option<WholeLink> {
        let Indexed::Ready(index) = &self.index else {
            return None;
        };
        let page = match topic {
            Topic::Thing(number) => index.things.get(number)?.start.page,
            Topic::Entry(number) => index.entries.get(number)?.start.page,
        };
        let own = own_on(index, page);
        let at = own.iter().position(|(other, _)| *other == topic)?;
        let id = LinkId {
            document: self.id,
            origin: Origin::Own,
            page,
            index: at,
        };
        let mut link = WholeLink::alone(id, &own[at].1)?;
        link.topic = Some(topic);
        link.end = self.end_of(link.topic);
        Some(link)
    }

    /// What a link leads to, if the index is there and knows it.
    pub fn topic(&self, link: &WholeLink) -> Option<Topic> {
        let Indexed::Ready(index) = &self.index else {
            return None;
        };
        let aim = match link.origin {
            // The page may never have been in view, if this was asked for from a list.
            Origin::Own => {
                let known = self.own.get(&link.page).and_then(|own| own.get(link.first));
                let topic = known.map(|(topic, _)| *topic);
                return topic.or_else(|| Some(own_on(index, link.page).get(link.first)?.0));
            }
            Origin::Document => {
                let own = self.links.get(&link.page)?.get(link.first)?;
                links::leads_to(index, link.page, own)?
            }
            Origin::Index | Origin::ByHand => {
                let own = self.inferred.get(&link.page)?.get(link.first)?;
                index.mentions.get(own.mention)?.aim.clone()?
            }
        };
        Topic::of(&aim)
    }

    /// The number of the mention in the index that a reference is.
    pub fn mention_of(&self, link: &WholeLink) -> Option<usize> {
        let own = self.inferred.get(&link.page)?.get(link.first)?;
        Some(own.mention)
    }

    /// What there is to say about where a link leads.
    pub fn about(&self, link: &WholeLink) -> About {
        let first = (link.page, link.first);
        if link.origin == Origin::Own {
            return About {
                by_hand: link.end.is_some(),
                ..About::default()
            };
        }
        if link.origin == Origin::Document {
            let moved = (link.first..=link.last).any(|at| self.moved.contains(&(link.page, at)));
            return About {
                inferred: moved.then_some(Sure::Yes),
                ..About::default()
            };
        }
        let Indexed::Ready(index) = &self.index else {
            return About::default();
        };
        let reference = self.inferred.get(&first.0).and_then(|all| all.get(first.1));
        let mention = reference.and_then(|own| index.mentions.get(own.mention));
        mention.map_or_else(About::default, |mention| About {
            inferred: (link.origin == Origin::Index).then(|| Sure::of(mention.confidence)),
            part: mention.part.clone(),
            by_hand: link.origin == Origin::ByHand,
        })
    }

    /// Lays a page out for previews. Returns whether its text is there for that.
    pub fn lay_out(&mut self, page: usize) -> bool {
        let size = self.view.as_ref().and_then(|view| view.known_size(page));
        let (Some(text), Some(size)) = (self.text.get(&page), size) else {
            return false;
        };
        if self.layouts.len() >= LAID_OUT {
            self.layouts.clear();
        }
        self.layouts.insert(page, Layout::new(text, size));
        true
    }

    pub fn link(&self, id: LinkId) -> Option<&Link> {
        // It may have been noted before another tab was selected.
        (id.document == self.id).then_some(())?;
        match id.origin {
            Origin::Document => self.links.get(&id.page)?.get(id.index),
            Origin::Index | Origin::ByHand => {
                let references = self.inferred.get(&id.page)?;
                references.get(id.index).map(|own| &own.link)
            }
            Origin::Own => Some(&self.own.get(&id.page)?.get(id.index)?.1),
        }
    }

    /// Of the pages in view, and of the ones beside them, those for which this holds.
    pub fn pages_that(&self, need: impl Fn(&usize) -> bool) -> (Vec<usize>, Vec<usize>) {
        let Some(view) = &self.view else {
            return Default::default();
        };
        let seen = view.pages_in_view();
        let before = seen.start.checked_sub(1);
        let after = Some(seen.end).filter(|page| *page < view.pages());
        (
            seen.filter(&need).collect(),
            after.into_iter().chain(before).filter(&need).collect(),
        )
    }

    /// The pages whose links are not known yet: those in view, and the ones beside them.
    pub fn pages_without_links(&self) -> (Vec<usize>, Vec<usize>) {
        self.pages_that(|page| !self.links.contains_key(page))
    }

    /// The same for the text.
    pub fn pages_without_text(&self) -> (Vec<usize>, Vec<usize>) {
        self.pages_that(|page| !self.text.contains_key(page))
    }

    /// Drops the text of pages that are far from the ones in view.
    pub fn forget_far_text(&mut self) {
        let Some(view) = &self.view else { return };
        let seen = view.pages_in_view();
        let near = |page: usize| (seen.start..=seen.end).contains(&page) || page + 1 == seen.start;
        // Typing more starts the search again from this page.
        let start = self.search.as_ref().map(|search| search.start().0);
        self.text.retain(|page, _| {
            near(*page) || start.is_some_and(|start| view.row_from(start).contains(page))
        });
        if let Some(search) = &mut self.search {
            search.keep_only(near);
        }
    }

    /// The document will not be shown for a while.
    pub fn rest(&mut self) {
        self.text.clear();
        self.layouts.clear();
    }

    pub fn text(&self, page: usize) -> Option<&TextLayer> {
        self.text.get(&page)
    }

    /// Something on the pages in view, by the text of each, placed in the window.
    fn on_the_text(&self, areas: impl Fn(usize, &TextLayer) -> Vec<Rect>) -> Vec<Place> {
        let Some(view) = &self.view else {
            return Vec::new();
        };
        let pages = view.pages_in_view();
        let pages = pages.filter_map(|page| Some((page, self.text.get(&page)?)));
        let places = pages.flat_map(|(page, layer)| {
            let areas = areas(page, layer).into_iter();
            areas.filter_map(move |area| view.place_of(page, &area))
        });
        places.collect()
    }

    /// Where there is text in view.
    pub fn text_in_view(&self) -> Vec<Place> {
        self.on_the_text(|_, layer| layer.boxes().collect())
    }

    /// Where the selected text is in view.
    pub fn selection_in_view(&self) -> Vec<Place> {
        let Some(selection) = &self.selection else {
            return Vec::new();
        };
        self.on_the_text(|page, layer| layer.areas(selection.on_page(page)))
    }

    /// The pages in view that could not be rendered, and where they are in the window.
    pub fn broken_in_view(&self) -> Vec<Place> {
        let Some(view) = &self.view else {
            return Vec::new();
        };
        let broken = view
            .pages_in_view()
            .filter(|page| self.broken.contains(page));
        broken.filter_map(|page| view.place_of_page(page)).collect()
    }

    /// The links in view and where they are in the window.
    pub fn links_in_view(&self, allowed: Allowed) -> Vec<(LinkId, Place)> {
        let Some(view) = &self.view else {
            return Vec::new();
        };
        let pages = view.pages_in_view();
        let links = pages.flat_map(|page| self.links_of(page, allowed));
        let places =
            links.filter_map(|(id, link)| Some((id, view.place_of(id.page, &link.bounds)?)));
        places.collect()
    }

    /// The results, formulas and entries in view, and where they are in the window.
    pub fn own_in_view(&self) -> Vec<(LinkId, Place)> {
        let Some(view) = &self.view else {
            return Vec::new();
        };
        let pages = view.pages_in_view();
        let own = pages.flat_map(|page| self.things_on(page));
        own.filter_map(|(id, link)| Some((id, view.place_of(id.page, &link.bounds)?)))
            .collect()
    }

    /// The results, formulas and entries of a page, as far as they are known.
    pub fn things_on(&self, page: usize) -> impl Iterator<Item = (LinkId, &Link)> {
        let own = self.own.get(&page).into_iter().flatten().enumerate();
        own.map(move |(index, (_, link))| {
            let id = LinkId {
                document: self.id,
                origin: Origin::Own,
                page,
                index,
            };
            (id, link)
        })
    }

    /// Moves the view in a way that can be undone by going back.
    pub fn jump(&mut self, go: impl FnOnce(&mut View)) {
        let Some(view) = &mut self.view else { return };
        let exactly = |view: &View| (view.x(), view.y(), view.scale());
        let (spot, before) = (view.spot(), exactly(view));
        go(view);
        // The target may be in view already, at the end of the document.
        if exactly(view) != before {
            self.history.leave(spot);
        }
        self.unmark();
        // From here, the next match is a new jump.
        if let Some(search) = &mut self.search {
            search.can_go_back = false;
        }
    }

    fn unmark(&mut self) {
        self.mark = None;
        self.to_mark = None;
    }

    pub fn back(&mut self) {
        self.retrace(History::back);
    }

    pub fn forward(&mut self) {
        self.retrace(History::forward);
    }

    fn retrace(&mut self, step: fn(&mut History<Spot>, Spot) -> Option<Spot>) {
        if let Some(view) = &mut self.view
            && let Some(spot) = step(&mut self.history, view.spot())
        {
            view.go_to_spot(spot);
            self.unmark();
            if let Some(search) = &mut self.search {
                search.can_go_back = false;
            }
        }
    }

    /// The screen now has `ratio` times as many pixels.
    pub fn change_density(&mut self, ratio: f64) {
        if let Some(view) = &mut self.view {
            view.change_density(ratio);
        }
        match &mut self.start {
            Some(Start::Spot(spot)) => *spot = spot.at_density(ratio),
            Some(Start::Page { scale, .. }) => *scale = scale.map(|scale| scale * ratio),
            None => {}
        }
        for spot in self.history.iter_mut() {
            *spot = spot.at_density(ratio);
        }
        if let Some(popup) = &mut self.popup {
            popup.scale *= ratio;
            popup.from *= ratio;
            popup.glide = None;
            if let Some(next) = &mut popup.next {
                next.scale *= ratio;
            }
        }
    }

    /// Jumps to a target and marks it. `space` is what is left free above it, in pixels.
    pub fn go_to(&mut self, target: Destination, space: f64) {
        self.jump(|view| view.go_to_point(target.page, target.point, space));
        // A page without a point is in plain view as a whole.
        self.to_mark = target.point.map(|point| (target.page, point));
        // Its text may be known, as when the target was in view already.
        if let Some((page, point)) = self.to_mark
            && let Some(layer) = self.text.get(&page)
        {
            self.mark = Self::mark_line(page, layer.page(), point);
            self.to_mark = None;
        }
    }

    /// The page whose text is needed to mark the target of a jump.
    pub fn page_to_mark(&self) -> Option<usize> {
        self.to_mark.map(|(page, _)| page)
    }

    /// The text of a page is known. Marks the line that the last jump has led to, if there
    /// is one: a scan or a figure has none.
    pub fn set_text(&mut self, page: usize, layer: TextLayer) {
        let target = self.to_mark.take_if(|(wanted, _)| *wanted == page);
        if let Some((_, point)) = target {
            self.mark = Self::mark_line(page, layer.page(), point);
        }
        if let Some(search) = self.search.as_mut().filter(|s| !s.has_read(page)) {
            search.add(page, layer.searchable());
        }
        self.text.insert(page, layer);
    }

    /// What is selected, if that is a few words on one line of a page in view.
    pub fn selected_words(&self) -> Option<String> {
        let selection = self.selection.as_ref().filter(|s| !s.is_empty())?;
        let page = *selection.pages().start();
        let text = self.text.get(&page)?.text(selection.on_page(page));
        let few = selection.pages().count() == 1 && text.len() < 100 && !text.contains('\n');
        few.then_some(text)
    }

    // Searching.

    /// Begins at the page at the top of the window.
    pub fn start_search(&mut self) {
        let Some(view) = &self.view else { return };
        let (page, top) = view.at_the_top();
        let mut search = Search::new(view.pages(), page);
        search.top = top;
        for (page, layer) in &self.text {
            search.add(*page, layer.searchable());
        }
        self.search = Some(search);
    }

    pub fn look_for(&mut self, typed: String) {
        let Some(search) = &mut self.search else {
            return;
        };
        let Some(view) = &self.view else { return };
        let ((start, _), top) = (search.start(), search.top);
        search.look_for(typed, |query| {
            let is_above = |page, areas: &[Rect]| {
                let first = areas.first();
                first.is_none_or(|area| view.as_seen(page, area).top < top)
            };
            // Those above what the reader sees are skipped, on both pages of a pair.
            let mut from = Match {
                page: start,
                number: 0,
            };
            for page in view.row_from(start) {
                let Some(layer) = self.text.get(&page) else {
                    break;
                };
                let matches = layer.find(query);
                let areas = matches.iter().map(|range| layer.areas(range.clone()));
                let number = areas.take_while(|areas| is_above(page, areas)).count();
                from = Match { page, number };
                if number < matches.len() {
                    break;
                }
            }
            from
        });
    }

    /// The page whose text is needed to go to the current match.
    pub fn page_to_show(&self) -> Option<usize> {
        let search = self.search.as_ref().filter(|search| search.to_show)?;
        let page = search.current()?.page;
        (!self.text.contains_key(&page)).then_some(page)
    }

    /// Goes to the current match if it is new and not in view, as soon as its place is
    /// known. Returns whether the page has moved.
    pub fn show_match(&mut self) -> bool {
        let Some(search) = self.search.as_mut().filter(|search| search.to_show) else {
            return false;
        };
        let Some(current) = search.current() else {
            return false;
        };
        let Some(layer) = self.text.get(&current.page) else {
            return false;
        };
        search.to_show = false;
        search.locate(current.page, layer);
        let areas = search.on_page(current.page).get(current.number);
        let (Some(view), Some(area)) = (&mut self.view, areas.and_then(|a| a.first())) else {
            return false;
        };
        let (width, height) = (
            f64::from(view.window().width),
            f64::from(view.window().height),
        );
        let in_view = view.place_of(current.page, area).is_some_and(|place| {
            place.left >= 0.0
                && place.left + place.width <= width
                && place.top >= 0.0
                && place.top + place.height <= height
        });
        if in_view {
            return false;
        }
        // The corner of the page that is nearest to where reading starts.
        let area = area.to_owned();
        let is_known = search.can_go_back;
        let go = |view: &mut View| view.go_to_area(current.page, &area, height * 0.3);
        if is_known {
            go(view);
        } else {
            self.jump(go);
        }
        if let Some(search) = &mut self.search {
            search.can_go_back = true;
        }
        true
    }

    /// Finds the matches on the pages in view.
    pub fn locate_matches(&mut self) {
        let (Some(view), Some(search)) = (&self.view, &mut self.search) else {
            return;
        };
        for page in view.pages_in_view() {
            if let Some(layer) = self.text.get(&page) {
                search.locate(page, layer);
            }
        }
    }

    /// Where the matches in view are, and which of them is the current one.
    pub fn matches_in_view(&self) -> Vec<(Place, bool)> {
        let (Some(view), Some(search)) = (&self.view, &self.search) else {
            return Vec::new();
        };
        let places = view.pages_in_view().flat_map(|page| {
            let current = search.current().filter(|m| m.page == page);
            let matches = search.on_page(page).iter().enumerate();
            matches.flat_map(move |(number, areas)| {
                let is_current = current.is_some_and(|current| current.number == number);
                let places = areas.iter().filter_map(move |a| view.place_of(page, a));
                places.map(move |place| (place, is_current))
            })
        });
        places.collect()
    }

    fn mark_line(page: usize, text: &PageText, point: Point) -> Option<Mark> {
        let (x, y) = MARK_SPACE;
        line_at(text, point).map(|line| Mark {
            page,
            part: Rect {
                left: line.left - x,
                top: line.top - y,
                right: line.right + x,
                bottom: line.bottom + y,
            },
            since: None,
        })
    }

    pub fn is_marked(&self) -> bool {
        self.mark.is_some()
    }

    /// Where the mark is and how strong, from 0 to 1.
    pub fn mark(&self, now: Option<Instant>) -> Option<(Place, f32)> {
        let mark = self.mark.as_ref()?;
        let age = match (mark.since, now) {
            (Some(since), Some(now)) => now.saturating_duration_since(since),
            _ => Duration::ZERO,
        };
        let left = MARK.saturating_sub(age).as_secs_f32() / FADE.as_secs_f32();
        let place = self.view.as_ref()?.place_of(mark.page, &mark.part)?;
        Some((place, left.min(1.0)))
    }

    /// The row of the outline for the section being read. `space` is what jumps leave free
    /// above their target.
    pub fn current_row(&self, space: f64) -> Option<usize> {
        let (page, y) = self.view.as_ref()?.reading_point(space);
        self.outline.as_ref()?.current_row(page, y)
    }

    /// Lets the mark grow old. Called for each frame.
    pub fn age_mark(&mut self, now: Instant) {
        if let Some(mark) = &mut self.mark {
            let since = *mark.since.get_or_insert(now);
            if now.saturating_duration_since(since) >= MARK {
                self.mark = None;
            }
        }
    }
}

/// The place as it is saved. `density` is the number of physical pixels for a logical one.
pub fn to_saved(spot: &Spot, density: f32) -> frakreader_store::View {
    frakreader_store::View {
        page: spot.page,
        x: spot.x,
        y: spot.y,
        below: spot.below,
        scale: spot.scale,
        fit: match spot.fit {
            Fit::None => frakreader_store::Fit::None,
            Fit::Width => frakreader_store::Fit::Width,
            Fit::Page => frakreader_store::Fit::Page,
        },
        window: (spot.window.width, spot.window.height),
        density: f64::from(density),
        turn: spot.arrangement.turn.quarters(),
        spread: match spot.arrangement.spread {
            Spread::Single => frakreader_store::Spread::Single,
            Spread::Pairs => frakreader_store::Spread::Pairs,
            Spread::PairsAfterFirst => frakreader_store::Spread::PairsAfterFirst,
        },
    }
}

/// The saved place on a screen that may have another density.
pub fn from_saved(view: &frakreader_store::View, density: f32) -> Spot {
    let spot = Spot {
        page: view.page,
        x: view.x,
        y: view.y,
        below: view.below,
        scale: view.scale,
        fit: match view.fit {
            frakreader_store::Fit::None => Fit::None,
            frakreader_store::Fit::Width => Fit::Width,
            frakreader_store::Fit::Page => Fit::Page,
        },
        window: PixelSize {
            width: view.window.0,
            height: view.window.1,
        },
        arrangement: Arrangement {
            turn: Turn::new(view.turn),
            spread: match view.spread {
                frakreader_store::Spread::Single => Spread::Single,
                frakreader_store::Spread::Pairs => Spread::Pairs,
                frakreader_store::Spread::PairsAfterFirst => Spread::PairsAfterFirst,
            },
        },
    };
    let ratio = f64::from(density) / view.density;
    if ratio.is_finite() && ratio > 0.0 {
        spot.at_density(ratio)
    } else {
        spot
    }
}
