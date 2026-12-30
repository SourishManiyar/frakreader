//! What the window does: tabs with documents, and what the user does with them.
//!
//! Where pages are and which tiles they need is decided in `frakreader-render`, and what the
//! window looks like in `window.rs`. This file passes on what the user does, and what the
//! render thread answers.

mod choosing;
mod chosen;
mod corrections;
mod graph;
pub mod highlights;
mod index;
#[cfg(test)]
mod inferred_tests;
mod keys;
mod lost;
mod moves;
mod needs;
mod outline;
mod parts;
mod pins;
pub mod previews;
mod saving;
mod usages;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use frakreader_analysis::TextLayer;
use frakreader_analysis::online::Site;
use frakreader_model::{
    Destination, Index, OutlineItem, Password, PixelSize, Size as PageSize, Target, WebAddress,
};
use frakreader_pdf::{Error, Pdfium};
use frakreader_render::{
    Arrangement, DocumentId, Done, Fit, Opened, Plan, RenderThread, Reply, Spread, Tile, TileCache,
    Turn, View, Want,
};
use frakreader_store::{Settings, State};
use iced::futures::channel::{mpsc, oneshot};
use iced::keyboard::{self, key::Named};
use iced::time::Instant;
use iced::widget::operation;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Event, Point, Rectangle, Subscription, Task, Theme, event, mouse, window};

use crate::bench::{Action, Bench, Shown};
use crate::brand;
use crate::choosing::{Choosing, FIELD, InChoice};
use crate::corrections::InCorrections;
use crate::desktop;
use crate::drag::{self, Held, Step, Zone};
use crate::graph_view::InGraph;
use crate::highlight_bar::InBar;
use crate::highlight_list::InList;
use crate::highlights::Book;
use crate::indexer::{Attempt, Indexer};
use crate::look::Reading;
use crate::menu::{InMenu, Menu};
use crate::motion::Motion;
use crate::needs::InNeeds;
use crate::outline::Outline;
use crate::page::{LinkId, Picture};
use crate::panel::{self, InPanel, Panel};
use crate::prefs::{AppTheme, ControlSize, Overrides, Prefs, UiFont};
use crate::preview::cards::InBox;
use crate::reach::{self, To};
use crate::saver::{Saved, Saver};
use crate::selection::{self, Copying, Selection, Unit};
use crate::settings::Page;
use crate::sidebar::{self, Sidebar};
use crate::split::{Pane, Side, Split};
use crate::tab::{Indexed, Load, Start, Tab, from_saved, to_saved};
use crate::thumbnails;
use crate::trouble;
use crate::usages::InUsages;
use crate::window_size::WindowSize;

pub use choosing::acts_of_row;
use highlights::PagesOfHighlights;
use lost::LostSearch;
pub use outline::InOutline;
use pins::Beside;
pub use saving::InSaving;
use saving::Saving;

/// How many bytes of tiles to keep. More made nothing faster that could be measured. All tabs share them.
pub const CACHE_BYTES: usize = 16_000_000;
/// Documents of tabs not used for a while are closed, and opened again when needed.
const OPEN_DOCUMENTS: usize = 4;
/// Page sizes asked for at a time. This takes about 2 ms.
const SIZES_AT_ONCE: usize = 500;
/// Physical pixels per point at 100 % on a screen of ordinary density.
const ACTUAL_SIZE: f64 = 96.0 / 72.0;
/// A smooth scroll covers about two thirds of what is left in this time.
const GLIDE: Duration = Duration::from_millis(50);
/// Sharp tiles are rendered once the zoom has not changed for this long. Those for the
/// steps in between would be out of date before they are seen.
const ZOOM_PAUSE: Duration = Duration::from_millis(60);
/// The user is told that a document is being opened once it has taken this long. Most take
/// a tenth of a second, and the words would only flash.
const SLOW: Duration = Duration::from_millis(500);
/// How far the arrow keys scroll, in logical pixels.
const ARROW: f64 = 60.0;
/// What is left free above the target of a jump, in logical pixels.
const SPACE_ABOVE: f64 = 48.0;
/// How finely it is told apart what has to be rendered first.
const URGENCIES: usize = 5;
/// Pages asked for at a time while a long selection is copied.
const COPIED_AT_ONCE: usize = 16;

/// What is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Benched {
    Pages,
    Previews,
    Graph,
    /// What slides, fades and grows.
    Motion,
    /// This many of them. The file is changed.
    Highlights(usize),
}

#[derive(Clone)]
pub struct Options {
    /// Each gets a tab. The first one is shown.
    pub files: Vec<PathBuf>,
    /// The page of the first file to start at, instead of the one it was left at.
    pub page: Option<usize>,
    /// These win over what was saved.
    pub overrides: Overrides,
    /// Show this in the sidebar, whatever the last session says.
    pub sidebar: Option<sidebar::Kind>,
    /// The folder with what was saved. Nothing is restored or saved without it.
    pub data: Option<PathBuf>,
    /// Start at this zoom, where 1 is the actual size, instead of fitting the width.
    pub zoom: Option<f64>,
    /// Look for this once the first page is shown.
    pub search: Option<String>,
    /// Show what the result with this name depends on, as soon as that is known.
    pub graph: Option<String>,
    /// Show the first two tabs together, or the first one twice.
    pub split: bool,
    pub cache_bytes: usize,
    /// Write what the window shows to this PPM file, then quit.
    pub snapshot: Option<PathBuf>,
    /// Print the time at which the first page was shown.
    pub timings: bool,
    /// Do something with the document, print the timings, then quit.
    pub bench: Option<Benched>,
    /// The window at the start. As it was left, unless it is given.
    pub window: Option<WindowSize>,
    /// It has the title bar of the desktop.
    pub title_bar: bool,
}

pub struct Viewer {
    /// Nothing until a document is opened: an empty window needs no PDFium.
    thread: Option<RenderThread>,
    window: Option<window::Id>,
    pub scale_factor: f32,
    /// The space for the pages of a tab that is seen alone, in physical pixels.
    pub single: PixelSize,
    /// The width of the window, in logical pixels.
    pub window_width: f32,
    window_height: f32,
    /// What is remembered of it for the next start.
    pub window_size: WindowSize,
    /// There is always at least one, which may be empty.
    pub tabs: Vec<Tab>,
    /// The one with the keyboard.
    pub active: usize,
    /// What goes on in it, and in the tab seen together with it, if there is one.
    pub pane: Pane,
    pub other: Pane,
    /// Tabs that are joined next go below each other.
    split_below: bool,
    /// The documents in view, since a tab was last selected.
    seen: Vec<DocumentId>,
    /// The tab under the cursor.
    pub hovered_tab: Option<usize>,
    /// The tab that was taken hold of.
    pub held: Option<Held>,
    /// The box of the active tab is being moved or made wider.
    held_box: Option<previews::Held>,
    /// The left button is down, so nothing opens by itself.
    pressed: bool,
    /// When a preview may be due next.
    preview_due: Option<Instant>,
    /// How far the row of tabs is scrolled, in logical pixels.
    pub tabs_scrolled: f32,
    /// Never given to two documents, so that late results cannot reach the wrong one.
    next_id: u64,
    /// Counts the times a tab was selected.
    clock: u64,
    pub sidebar: Sidebar,
    /// The one with pinned results.
    pub panel: Panel,
    /// The highlights of the papers that are open.
    pub(crate) books: HashMap<DocumentId, Book>,
    /// The indexes of these, as the rules made them.
    indexes: HashMap<DocumentId, corrections::Kept>,
    /// Builds indexes, once a document has been opened.
    indexer: Option<Indexer>,
    /// How many indexes have been begun.
    attempts: u64,
    /// How many have been put to use. See [`crate::page::Pages::appeared`].
    pub appeared: u64,
    /// Papers whose pages are being looked through for highlights.
    looking_through: Vec<DocumentId>,
    /// Papers in which those of an earlier version are looked for.
    lost: HashMap<DocumentId, LostSearch>,
    /// What is being saved into a PDF, or asked about that.
    saving: Option<Saving>,
    /// The window is closed as soon as that is done.
    closing: bool,
    /// The row of the outline, or the page, that was last brought into view.
    current_row: Option<usize>,
    /// Pages are being read for a search, in these documents.
    reading_for: Vec<DocumentId>,
    /// Shift is held.
    shift: bool,
    /// What to look for from the command line, and since when that is being timed.
    search_for: Option<String>,
    /// The result whose graph is to be shown first, from the command line.
    graph_of: Option<String>,
    search_timer: Option<SearchTimer>,
    /// Tiles of the documents in view.
    pub cache: TileCache<Arc<Picture>>,
    /// Nothing is left to render or read.
    idle: bool,
    pub last_frame: Option<Instant>,
    /// What the frame drawn last showed.
    shown: Shown,
    /// Whether the first page has been shown: a sharp part of it, and all in view.
    first_shown: (bool, bool),
    /// What is being typed into the page field.
    pub page_input: Option<String>,
    /// The dialog for choosing files is open.
    choosing: bool,
    /// So is the one for printing.
    printing: bool,
    pub prefs: Prefs,
    /// The name of the desktop's font, once it was asked for.
    pub system_font: Option<&'static str>,
    pub overlay: Overlay,
    /// The small menu that is open beside a button.
    menu: Option<Menu>,
    /// What the user is doing to the outline.
    editing: outline::Editing,
    /// Where the cursor is over the pages of the active tab, if it was moved since the last key.
    pub(crate) pointed: crate::page::Pointed,
    /// What the graph shows beside results, and whether its signs are explained.
    graph_shown: frakreader_analysis::graph::Shown,
    graph_key: bool,
    /// Something is being chosen to put something right.
    choosing_now: Option<Choosing>,
    keyboard: parts::Keyboard,
    /// What is on its way to its place.
    pub(crate) motion: Motion,
    /// Whether the desktop lets things move. It is asked for as soon as something could.
    desktop_moves: Option<bool>,
    /// A few words about what was just done, and how often there were any.
    said: Option<String>,
    times_said: u64,
    /// Whether to take all corrections back is being asked.
    asks_for_all: bool,
    /// Where the slider for the size of texts is while it is dragged. The size changes when
    /// it is let go, or the slider would move away under the cursor.
    pub text_size: Option<f32>,
    /// Whether the desktop draws a title bar now.
    has_title_bar: bool,
    /// Something that went wrong but does not stop the app, until the user closes it.
    pub notice: Option<String>,
    /// The one that is waited for to go away, how many there were before it, and whether the cursor
    /// rests on it.
    noticed: Option<String>,
    times_noticed: u64,
    rests_on_notice: bool,
    saver: Option<Saver>,
    /// What was handed over to be saved last.
    saved: State,
    /// As the last session left them.
    settings: Settings,
    /// What the user asked for, until it is known what the last session left.
    starting: Option<Options>,
    snapshot: Option<PathBuf>,
    timings: bool,
    bench: Option<Bench>,
}

/// Measures a search, for `--timings`.
struct SearchTimer {
    begun: Instant,
    /// A match in view has been marked.
    shown: bool,
}

/// What lies over the rest of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    None,
    ReadingMenu,
    MoreMenu,
    Settings(Page),
}

#[derive(Clone, Debug)]
pub enum Message {
    /// From one side of two tabs that are seen together, or from the only one.
    On(Side, Box<Message>),
    /// Shows this document twice, or takes the two sides apart.
    SplitTwice,
    /// The same with another tab.
    SplitWithTab,
    /// Changes between below and beside each other.
    SplitBelow,
    /// The part of the space for the first side.
    ResizeSplit(f32),
    WindowOpened(window::Id, iced::Size),
    ScaleFactor(f32),
    WindowResized(iced::Size),
    /// The space for pages changed, in physical pixels.
    Bounds(PixelSize),
    /// A frame starts. Sent only while something is moving.
    Frame(Instant),
    /// Nothing instead of an error if it needs a password.
    Opened(DocumentId, Result<Opened, Option<String>>),
    /// Some time has passed since this document was asked for.
    Slow(DocumentId),
    PasswordInput(Password),
    PasswordEntered,
    /// The sizes of the pages from this one on.
    Sizes(DocumentId, usize, Result<Vec<PageSize>, String>),
    Saved(Saved),
    /// The render thread has something to be taken.
    Ready,
    /// The index of a document has been built.
    Built(DocumentId, Attempt, Arc<Index>),
    /// Asks which files to open.
    ChooseFiles,
    /// Nothing if the dialog could not be shown.
    FilesChosen(Option<Vec<PathBuf>>),
    OpenFile(PathBuf),
    /// Shows the print dialog of the desktop.
    Print,
    /// That dialog was closed, or something went wrong.
    Printed(Result<(), String>),
    SelectTab(usize),
    /// The button went down on a tab.
    HoldTab(usize),
    /// Sent while a tab is held.
    HeldAt(Point),
    /// The button was let go, anywhere.
    LetGo,
    TabEntered(usize),
    TabLeft(usize),
    TabsScrolled(f32),
    CloseTab(usize),
    Escape,
    /// By a distance in physical pixels.
    Scroll {
        x: f64,
        y: f64,
        smooth: bool,
    },
    ScrollTo(f64),
    /// The cursor is on this link now, or on none.
    Hover(Option<LinkId>),
    /// A link was clicked.
    Follow(LinkId),
    /// One was right-clicked.
    OpenBox(LinkId),
    /// Something was done with the box that this opens.
    InBox(InBox),
    /// It may be time to show a preview.
    PreviewDue,
    HoverPreviews(bool),
    PreviewWidth(f32),
    /// What works for references that the document has no link for.
    InferredLinks(bool),
    InferredPreviews(bool),
    /// Whether cited papers that have no address are looked for there.
    SearchSite(Site, bool),
    /// Lists where that is used what the box shows.
    Usages,
    InUsages(InUsages),
    /// Lists what the result depends on that the box shows.
    Needs,
    InNeeds(InNeeds),
    InGraph(InGraph),
    /// Shows them as a graph from now on, or as a list.
    NeedsAsGraph(bool),
    /// Opens the cited paper that a preview or the box shows in the browser.
    OpenCited,
    /// A button of the mouse went down, anywhere.
    Pressed(mouse::Button),
    /// The right button went down where that does nothing else.
    RightBeside,
    /// The button went down here, in the space for pages, after so many quick clicks.
    SelectFrom {
        at: (f64, f64),
        clicks: u8,
        /// Keep what is selected and move its end here.
        extend: bool,
    },
    /// The cursor has moved here with the button held.
    SelectTo((f64, f64)),
    SelectEnd,
    Copy,
    OpenSearch,
    CloseSearch,
    SearchInput(String),
    /// Enter was pressed in the field.
    SearchEntered,
    /// Goes to the next match, or to the one before.
    SearchNext(bool),
    /// The text of these pages, as far as it could be read.
    SearchTexts(DocumentId, Vec<usize>, PageTexts),
    Modifiers(keyboard::Modifiers),
    Back,
    Forward,
    ToggleSidebar,
    /// Its edge was dragged here.
    ResizeSidebar(f32),
    SidebarScrolled(sidebar::Kind, f32),
    ShowInSidebar(sidebar::Kind),
    /// The panel with pinned results.
    TogglePanel,
    ResizePanel(f32),
    PanelScrolled(f32),
    InPanel(InPanel),
    ShowInPanel(panel::Kind),
    /// Highlights what is selected with the colour used last.
    Highlight,
    /// Something in the bar with the colours was pressed.
    InBar(InBar),
    /// Shows the list of what the user has put right.
    ShowCorrections,
    InCorrections(InCorrections),
    InMenu(InMenu),
    InOutline(InOutline),
    /// Something is chosen on the pages, or with the keyboard.
    Choosing(InChoice),
    /// The words about what was done have been there long enough.
    Unsay(u64),
    /// The same for the strip at the bottom.
    NoticeOver(u64),
    RestOnNotice(bool),
    /// A page about the app, opened in the browser.
    Visit(&'static str),
    /// Puts the line for a report where Ctrl+V finds it.
    CopyReport,
    /// Something was done in the list of highlights.
    InList(InList),
    /// These pages were looked through for highlights, and this was found.
    LookedThrough(DocumentId, Vec<usize>, Arc<Mutex<PagesOfHighlights>>),
    /// Something for finding highlights of an earlier version again.
    Lost(DocumentId, lost::Read),
    /// The keys to take back a change, or to do it again. A text field keeps them.
    UndoKey(bool),
    Undo(bool),
    /// Saves the highlights into the PDF.
    Save,
    InSaving(InSaving),
    /// A small page was clicked.
    GoToPage(usize),
    /// Folds or unfolds an entry of the outline.
    Fold(usize),
    GoToSection(usize),
    CloseNotice,
    /// By a factor, about a point in the space for pages.
    ZoomBy(f64, (f64, f64)),
    ZoomActual((f64, f64)),
    Fit(Fit),
    TurnRight,
    TurnLeft,
    /// Lays the pages out like this, or if they are already, one below the other.
    Spread(Spread),
    PageInput(String),
    PageEntered,
    Reading(Reading),
    Gamma(f32),
    Sharpness(f32),
    HighlightLinks(bool),
    WheelSpeed(f32),
    Theme(AppTheme),
    Size(ControlSize),
    Font(UiFont),
    SystemFont(Option<String>),
    /// The slider for the size of texts is here now.
    TextSize(f32),
    /// It was let go.
    TextSizeChosen,
    SystemTitleBar(bool),
    /// Lets things slide and fade in.
    Motion(bool),
    /// What the desktop says about that.
    DesktopMoves(bool),
    ToggleReadingMenu,
    ToggleMoreMenu,
    ToggleSettings,
    ShowSettings(Page),
    CloseOverlay,
    MoveWindow,
    ResizeWindow(window::Direction),
    Minimize,
    ToggleMaximized,
    /// Whether the window is maximised that has this size.
    Maximized(iced::Size, bool),
    CloseWindow,
    Key(keyboard::Event),
    Snapshot(window::Screenshot),
}

/// Sends a request to the render thread and turns its answer into a message.
fn ask<T: Send + 'static>(
    send: impl FnOnce(Reply<T>),
    message: impl Fn(Result<T, String>) -> Message + Send + 'static,
) -> Task<Message> {
    let (sender, receiver) = oneshot::channel();
    send(Box::new(move |result| {
        let _ = sender.send(result.map_err(|e| e.to_string()));
    }));
    Task::perform(receiver, move |answer| {
        message(answer.unwrap_or_else(|_| Err("the render thread stopped".into())))
    })
}

/// How long some words stay that go away by themselves: time to see them, and to read them slowly.
fn time_to_read(words: &str) -> Duration {
    let letters = words.chars().count() as u32;
    Duration::from_secs(5) + letters * Duration::from_millis(60)
}

/// Sends a message after a while. Iced has no timer without another dependency.
fn after(pause: Duration, message: Message) -> Task<Message> {
    let wait = async move {
        let (sender, receiver) = oneshot::channel::<()>();
        let sleep = move || {
            std::thread::sleep(pause);
            drop(sender);
        };
        // Without a thread the message comes at once, which does no harm.
        let _ = std::thread::Builder::new().spawn(sleep);
        let _ = receiver.await;
    };
    Task::perform(wait, move |()| message.clone())
}

/// Pages by number, with their text as it is searched.
type PageTexts = ByPage<String>;

/// Collects something about some pages, such as their text. Once nothing holds it any more,
/// because every page has been read or will never be, it hands over what there is.
struct PagesRead<T> {
    found: Mutex<ByPage<T>>,
    done: Mutex<Option<oneshot::Sender<ByPage<T>>>>,
}

/// Pages by number, each with something that was read.
type ByPage<T> = Vec<(usize, T)>;

impl<T> PagesRead<T> {
    fn new() -> (Arc<Self>, oneshot::Receiver<ByPage<T>>) {
        let (sender, receiver) = oneshot::channel();
        let read = Self {
            found: Mutex::default(),
            done: Mutex::new(Some(sender)),
        };
        (Arc::new(read), receiver)
    }

    fn add(&self, page: usize, found: T) {
        let all = self.found.lock();
        all.unwrap_or_else(PoisonError::into_inner)
            .push((page, found));
    }
}

impl<T> Drop for PagesRead<T> {
    fn drop(&mut self) {
        let found = self.found.get_mut().unwrap_or_else(PoisonError::into_inner);
        let done = self.done.get_mut().unwrap_or_else(PoisonError::into_inner);
        if let Some(done) = done.take() {
            let _ = done.send(std::mem::take(found));
        }
    }
}

/// Reads pages for a search, after everything that is wanted for the view. The render thread
/// also brings the text into the form that is kept, which takes a tenth of the time.
fn read_pages(thread: &RenderThread, id: DocumentId, pages: Vec<usize>) -> Task<Message> {
    let (read, receiver) = PagesRead::new();
    for page in &pages {
        let (page, read) = (*page, Arc::clone(&read));
        thread.text(
            id,
            page,
            Box::new(move |text| {
                // A page that cannot be read has no matches.
                let text = TextLayer::new(text.unwrap_or_default()).searchable();
                read.add(page, text);
            }),
        );
    }
    drop(read);
    Task::perform(receiver, move |texts| {
        Message::SearchTexts(id, pages.clone(), texts.unwrap_or_default())
    })
}

/// One name for each file, so that it is recognised when it is opened twice.
fn full_path(path: &Path) -> PathBuf {
    let full = std::fs::canonicalize(path).or_else(|_| std::path::absolute(path));
    full.unwrap_or_else(|_| path.into())
}

/// While the zoom changes, old tiles are stretched, unless there are none.
fn waits(pane: &Pane) -> bool {
    pane.zoomed.is_some() && !pane.plan.blank
}

impl Message {
    /// Whether it only moves the page, or asks what is under the cursor.
    fn only_looks(&self) -> bool {
        matches!(
            self,
            Self::Bounds(_)
                | Self::Hover(_)
                | Self::Scroll { .. }
                | Self::ZoomBy(..)
                | Self::InBox(InBox::Scroll(_))
                | Self::InGraph(
                    InGraph::Space(_) | InGraph::Point(_) | InGraph::Move(_) | InGraph::Zoom(..)
                )
        )
    }
}

impl Viewer {
    pub fn new(options: &Options) -> (Self, Task<Message>) {
        let window_size = options.window.unwrap_or_default();
        let mut viewer = Self {
            thread: None,
            window: None,
            scale_factor: 1.0,
            single: PixelSize::default(),
            window_width: window_size.normal.width,
            window_height: window_size.normal.height,
            window_size,
            tabs: Vec::new(),
            active: 0,
            pane: Pane::default(),
            other: Pane::default(),
            split_below: false,
            seen: Vec::new(),
            hovered_tab: None,
            held: None,
            held_box: None,
            pressed: false,
            preview_due: None,
            tabs_scrolled: 0.0,
            next_id: 0,
            clock: 0,
            sidebar: Sidebar {
                shown: options.sidebar.is_some(),
                kind: options.sidebar.unwrap_or_default(),
                ..Sidebar::default()
            },
            panel: Panel::default(),
            indexer: None,
            attempts: 0,
            appeared: 0,
            books: HashMap::new(),
            indexes: HashMap::new(),
            looking_through: Vec::new(),
            lost: HashMap::new(),
            saving: None,
            closing: false,
            current_row: None,
            reading_for: Vec::new(),
            shift: false,
            search_for: options.search.clone(),
            graph_of: options.graph.clone(),
            search_timer: None,
            cache: TileCache::new(options.cache_bytes),
            idle: false,
            last_frame: None,
            shown: Shown::default(),
            first_shown: (false, false),
            page_input: None,
            choosing: false,
            printing: false,
            prefs: Prefs::new(&Settings::new(), &options.overrides),
            system_font: None,
            overlay: Overlay::None,
            menu: None,
            editing: outline::Editing::default(),
            pointed: crate::page::Pointed::default(),
            graph_shown: Default::default(),
            graph_key: false,
            choosing_now: None,
            keyboard: parts::Keyboard::default(),
            motion: Motion::default(),
            desktop_moves: None,
            said: None,
            times_said: 0,
            asks_for_all: false,
            text_size: None,
            has_title_bar: options.title_bar,
            notice: None,
            noticed: None,
            times_noticed: 0,
            rests_on_notice: false,
            saver: None,
            saved: State::default(),
            settings: Settings::new(),
            starting: None,
            snapshot: options.snapshot.clone(),
            timings: options.timings,
            bench: None,
        };
        viewer.add_tab(None, None);
        let Some(folder) = options.data.clone() else {
            let task = viewer.begin(options, &State::default());
            return (viewer, task);
        };
        let (sender, answers) = mpsc::unbounded();
        let answer = move |saved| {
            let _ = sender.unbounded_send(saved);
        };
        match Saver::start(folder, answer) {
            Ok(saver) => {
                viewer.saver = Some(saver);
                viewer.starting = Some(options.clone());
                (viewer, Task::run(answers, Message::Saved))
            }
            Err(error) => {
                viewer.notice = Some(format!("This session will not be saved: {error}"));
                let task = viewer.begin(options, &State::default());
                (viewer, task)
            }
        }
    }

    /// Opens the tabs of the last session, and those the user asked for.
    fn begin(&mut self, options: &Options, state: &State) -> Task<Message> {
        self.prefs = Prefs::new(&state.settings, &options.overrides);
        let shown = state.settings.get("sidebar");
        self.sidebar.shown |= shown.is_some_and(|shown| *shown != 0.0);
        if options.sidebar.is_none() && state.settings.get("sidebar_pages") == Some(&1.0) {
            self.sidebar.kind = sidebar::Kind::Pages;
        }
        if let Some(width) = state.settings.get("sidebar_width") {
            self.sidebar.drag_to(*width as f32);
        }
        self.panel.shown = state.settings.get("pinned") == Some(&1.0);
        if state.settings.get("panel_highlights") == Some(&1.0) {
            self.panel.kind = panel::Kind::Highlights;
        }
        if state.settings.get("panel_usages") == Some(&1.0) {
            self.panel.kind = panel::Kind::Usages;
        }
        if state.settings.get("panel_needs") == Some(&1.0) {
            self.panel.kind = panel::Kind::Needs;
        }
        if state.settings.get("panel_corrections") == Some(&1.0) {
            self.panel.kind = panel::Kind::Corrections;
        }
        if let Some(width) = state.settings.get("pinned_width") {
            self.panel.drag_to(*width as f32);
        }
        // Kept as they are, also those that only a newer version knows.
        self.settings = state.settings.clone();
        let look = Task::batch([self.follow_title_bar(), self.find_system_font()]);
        let empty_tab = std::mem::take(&mut self.tabs);
        for tab in &state.tabs {
            let spot = tab.view.map(|view| from_saved(&view, self.scale_factor));
            let same = |open: &&Tab| open.path.as_ref() == Some(&tab.path);
            let twin = self.tabs.iter().find(same).map(|twin| twin.id);
            self.add_tab(Some(tab.path.clone()), spot.map(Start::Spot));
            if let Some(new) = self.tabs.last_mut() {
                new.id = twin.unwrap_or(new.id);
                let split = tab.split;
                new.split = split.map(|split| Split::new(split.below, split.share as f32));
            }
        }
        let mut active = state.active;
        for (index, file) in options.files.iter().enumerate() {
            let path = full_path(file);
            let same = |tab: &Tab| tab.path.as_ref() == Some(&path);
            let tab = self.tabs.iter().position(same).unwrap_or_else(|| {
                self.add_tab(Some(path.clone()), None);
                self.tabs.len() - 1
            });
            if index == 0 {
                active = tab;
                if options.page.is_some() || options.zoom.is_some() {
                    let density = f64::from(self.scale_factor);
                    self.tabs[tab].start = Some(Start::Page {
                        page: options.page.unwrap_or(0),
                        scale: options.zoom.map(|zoom| zoom * ACTUAL_SIZE * density),
                    });
                }
            }
        }
        if self.tabs.is_empty() {
            self.tabs = empty_tab;
        }
        if options.split && self.tabs[0].path.is_some() {
            if self.tabs.len() == 1 {
                self.tabs.push(self.tabs[0].twin());
            }
            active = 0;
            self.tabs[0].split = Some(Split::new(false, 0.5));
        }
        let shown = if options.split { 1 } else { self.tabs.len() };
        self.bench = options.bench.map(|what| match what {
            Benched::Pages => Bench::new(shown),
            Benched::Previews => Bench::of_previews(),
            Benched::Graph => Bench::of_graph(),
            Benched::Motion => Bench::of_motion(),
            Benched::Highlights(count) => Bench::of_highlights(count),
        });
        Task::batch([look, self.activate(active.min(self.tabs.len() - 1))])
    }

    /// Shows or hides the desktop's title bar, once there is a window.
    fn follow_title_bar(&mut self) -> Task<Message> {
        match self.window {
            Some(window) if self.has_title_bar != self.prefs.system_title_bar => {
                self.has_title_bar = self.prefs.system_title_bar;
                window::toggle_decorations(window)
            }
            _ => Task::none(),
        }
    }

    /// Asks the desktop for the name of its font, only if it is wanted.
    fn find_system_font(&self) -> Task<Message> {
        if self.prefs.font != UiFont::System || self.system_font.is_some() {
            return Task::none();
        }
        Task::perform(async { desktop::interface_font() }, Message::SystemFont)
    }

    /// Whether the last session has not been read yet.
    pub fn is_starting(&self) -> bool {
        self.starting.is_some()
    }

    fn heard_from_saver(&mut self, saved: Saved) -> Task<Message> {
        match saved {
            Saved::State(state, notice) => {
                self.notice = notice.or_else(trouble::notice);
                if let Some(options) = self.starting.take() {
                    return self.begin(&options, &state);
                }
            }
            Saved::Place(id, hash, place, pins, highlights, corrections, outline) => {
                let density = self.scale_factor;
                for tab in self.of(id) {
                    tab.identified(hash, place.map(|place| from_saved(&place, density)));
                }
                self.found_pins(id, hash, &pins);
                self.found_highlights(id, hash, highlights, corrections, outline);
            }
            Saved::Index(id, index) => self.heard_of_index(id, index),
            Saved::Failed(why) => self.notice = Some(why),
        }
        Task::none()
    }

    /// What is worth remembering about the window.
    fn state(&self) -> State {
        let tabs = self.tabs.iter().enumerate().filter_map(|(index, tab)| {
            // An empty tab is not saved, and nothing can be joined with it.
            let next = self.tabs.get(index + 1);
            let joined = next.is_some_and(|next| next.path.is_some());
            // The place in a document is that of the tab used last.
            let mut others = self.tabs.iter().filter(|other| other.id == tab.id);
            let is_last = others.all(|other| other.used <= tab.used);
            Some(frakreader_store::Tab {
                path: tab.path.clone()?,
                hash: tab.hash.filter(|_| is_last),
                view: tab.spot().map(|spot| to_saved(&spot, self.scale_factor)),
                split: tab
                    .split
                    .filter(|_| joined)
                    .map(|split| frakreader_store::Split {
                        below: split.below,
                        share: split.share().into(),
                    }),
            })
        });
        let before = self.tabs[..self.active].iter();
        let mut settings = self.settings.clone();
        self.prefs.save(&mut settings);
        self.window_size.save(&mut settings);
        settings.insert("sidebar".into(), self.sidebar.shown.into());
        settings.insert("sidebar_width".into(), self.sidebar.width.into());
        let pages = self.sidebar.kind == sidebar::Kind::Pages;
        settings.insert("sidebar_pages".into(), pages.into());
        settings.insert("pinned".into(), self.panel.shown.into());
        settings.insert("pinned_width".into(), self.panel.width.into());
        let highlights = self.panel.kind == panel::Kind::Highlights;
        settings.insert("panel_highlights".into(), highlights.into());
        let usages = self.panel.kind == panel::Kind::Usages;
        settings.insert("panel_usages".into(), usages.into());
        let needs = self.panel.kind == panel::Kind::Needs;
        settings.insert("panel_needs".into(), needs.into());
        let corrections = self.panel.kind == panel::Kind::Corrections;
        settings.insert("panel_corrections".into(), corrections.into());
        State {
            tabs: tabs.collect(),
            active: before.filter(|tab| tab.path.is_some()).count(),
            settings,
        }
    }

    /// Hands over what has changed. The other thread decides when to write it.
    fn save(&mut self) {
        // Until the last session is known, there is nothing to replace it with.
        let Some(saver) = self.saver.as_ref().filter(|_| self.starting.is_none()) else {
            return;
        };
        let state = self.state();
        if state != self.saved {
            saver.save(state.clone());
            self.saved = state;
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// The tabs with this document: none if it was closed, and two if it is shown twice.
    fn of(&mut self, id: DocumentId) -> impl Iterator<Item = &mut Tab> {
        self.tabs.iter_mut().filter(move |tab| tab.id == id)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let covering = self.covering();
        let open = self.what_is_open();
        let mut task = self.handle(message);
        if self.is_choice_over() {
            self.choosing_now = None;
        }
        self.settle_keyboard();
        task = Task::batch([task, self.move_what_opened(open), self.wait_for_notice()]);
        self.prepare_graphs();
        self.note_opened();
        if let Some(part) = self.covering().filter(|_| self.keyboard.is_used)
            && covering != Some(part)
        {
            task = task.chain(reach::step(part, To::First));
        }
        self.save();
        self.save_highlights();
        self.start_indexing();
        task
    }

    /// The strip at the bottom goes away by itself, after as long as it takes to read it.
    fn wait_for_notice(&mut self) -> Task<Message> {
        if self.notice == self.noticed {
            return Task::none();
        }
        self.noticed.clone_from(&self.notice);
        self.times_noticed += 1;
        let Some(notice) = &self.notice else {
            self.rests_on_notice = false;
            return Task::none();
        };
        after(
            time_to_read(notice),
            Message::NoticeOver(self.times_noticed),
        )
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        let mut task = Task::none();
        match message {
            Message::WindowOpened(id, size) => {
                self.window = Some(id);
                (self.window_width, self.window_height) = (size.width, size.height);
                return Task::batch([
                    window::scale_factor(id).map(Message::ScaleFactor),
                    self.follow_title_bar(),
                ]);
            }
            Message::On(side, message) => {
                let first = self.split().map(|(first, _)| first == self.active);
                if first.is_none_or(|first| first == (side == Side::First)) {
                    return self.handle(*message);
                }
                // Looking at a page does not take the keyboard away from the other one.
                if message.only_looks() {
                    self.swap_panes();
                    self.look(&message);
                    self.swap_panes();
                } else {
                    let switch = self.switch_side();
                    return Task::batch([switch, self.handle(*message)]);
                }
            }
            Message::SplitTwice => task = self.split_twice(),
            Message::SplitWithTab => task = self.split_with_tab(),
            Message::SplitBelow => task = self.split_below(),
            Message::ResizeSplit(share) => {
                if let Some((first, split)) = self.split() {
                    self.tabs[first].split = Some(Split::new(split.below, share));
                }
                return Task::none();
            }
            Message::ScaleFactor(factor) => {
                let before = f64::from(std::mem::replace(&mut self.scale_factor, factor));
                self.pane.glide = None;
                self.other.glide = None;
                for tab in &mut self.tabs {
                    tab.change_density(f64::from(factor) / before);
                }
            }
            Message::WindowResized(size) => {
                (self.window_width, self.window_height) = (size.width, size.height);
                return self
                    .window
                    .map_or_else(Task::none, window::is_maximized)
                    .map(move |maximized| Message::Maximized(size, maximized));
            }
            message if message.only_looks() => self.look(&message),
            Message::Frame(now) => {
                let task = self.frame(now);
                return Task::batch([
                    task,
                    self.show_current_section(),
                    self.read_on(),
                    self.look_through(),
                    self.look_on_for_lost(),
                    self.wait_for_previews(),
                ]);
            }
            Message::Opened(id, result) => task = self.opened(id, result),
            Message::Slow(id) => {
                for tab in self.of(id) {
                    tab.slow = tab.load == Load::Opening;
                }
            }
            Message::PasswordInput(typed) => {
                self.tab_mut().typed_password = typed;
                return Task::none();
            }
            Message::PasswordEntered => {
                let tab = self.tab_mut();
                if matches!(tab.load, Load::Locked { .. }) {
                    let password = std::mem::take(&mut tab.typed_password);
                    let id = tab.id;
                    for tab in self.of(id) {
                        tab.password = Some(password.clone());
                        tab.load = Load::Closed;
                    }
                    return self.load(self.active);
                }
            }
            Message::Sizes(id, first, Ok(sizes)) => {
                self.set_sizes(id, first, &sizes);
                task = self.ask_sizes(id, first + sizes.len());
            }
            Message::Sizes(_, _, Err(error)) => eprintln!("could not read page sizes: {error}"),
            Message::Saved(saved) => task = self.heard_from_saver(saved),
            Message::Ready => task = self.take_finished(),
            Message::Built(id, attempt, index) => self.built(id, attempt, index),
            Message::ChooseFiles => {
                // One dialog at a time, however long the keys are held.
                if std::mem::replace(&mut self.choosing, true) {
                    return Task::none();
                }
                let folder = self.tab().path.as_ref().and_then(|path| path.parent());
                let folder = folder.map(Path::to_owned);
                return Task::perform(desktop::choose_files(folder), Message::FilesChosen);
            }
            Message::FilesChosen(files) => {
                self.choosing = false;
                match files {
                    Some(files) => task = self.open_files(&files),
                    None => {
                        self.notice = Some(
                            "No file dialog could be shown. It needs xdg-desktop-portal or \
                             zenity. On the command line, “frakreader FILE” opens a paper as well."
                                .into(),
                        );
                    }
                }
            }
            Message::Print => {
                self.overlay = Overlay::None;
                return self.print();
            }
            Message::Printed(result) => {
                self.printing = false;
                if let Err(why) = result {
                    self.notice = Some(format!("The paper could not be printed: {why}."));
                }
            }
            Message::OpenFile(path) => task = self.open_file(&path),
            Message::SelectTab(tab) => {
                // Whoever chooses a tab wants to read in it.
                self.leave_part();
                task = self.select(tab);
            }
            Message::HoldTab(tab) => {
                self.held = Some(Held::new(tab));
                return Task::none();
            }
            Message::HeldAt(at) if self.held_box.is_some() => self.drag_box(at),
            Message::HeldAt(at) if self.editing.held.is_some() => {
                self.editing
                    .held
                    .iter_mut()
                    .for_each(|held| held.move_to(at));
                return Task::none();
            }
            Message::HeldAt(at) => match self.drag_tab(at) {
                Some(moved) => task = moved,
                None => return Task::none(),
            },
            Message::Pressed(button) => {
                self.keyboard.is_used = false;
                self.pressed |= button == mouse::Button::Left;
                if button == mouse::Button::Left {
                    // The mouse takes over from the keyboard.
                    self.tab_mut().chosen = None;
                    if !self.is_in_needs() {
                        self.leave_part();
                    }
                }
                self.pane.hover.dismiss();
                self.other.hover.dismiss();
                task = self.leave_field_by_click();
            }
            Message::RightBeside => {
                self.pane.hover.dismiss();
                self.other.hover.dismiss();
                self.close_boxes();
            }
            Message::LetGo => {
                self.pressed = false;
                self.let_go_of_box();
                if let Some(task) = self.let_go_of_entry() {
                    return task;
                }
                let zone = self.drop_zone().map(|(zone, _)| zone);
                task = match (self.held.take(), zone) {
                    (Some(held), Some(zone)) => self.drop_tab(held.tab, zone),
                    (Some(held), None) if !held.moving => {
                        return self.handle(Message::SelectTab(held.tab));
                    }
                    // Neither in the row nor on the pages, as on the toolbar.
                    (Some(held), None) if self.tab_at(held.at).is_none() => self.pull_out(held.tab),
                    _ => Task::none(),
                };
            }
            Message::TabEntered(tab) => {
                self.hovered_tab = Some(tab);
                return Task::none();
            }
            Message::TabLeft(tab) => {
                // The next one may have been entered before.
                self.hovered_tab = self.hovered_tab.filter(|hovered| *hovered != tab);
                return Task::none();
            }
            Message::TabsScrolled(by) => {
                self.tabs_scrolled = by;
                return Task::none();
            }
            Message::CloseTab(tab) => task = self.close_tab(tab),
            Message::Escape if self.held.is_some() || self.editing.held.is_some() => {
                (self.held, self.editing.held) = (None, None);
                return Task::none();
            }
            Message::Escape => {
                return self.escape();
            }
            Message::ScrollTo(y) => {
                self.stop_moving();
                if let Some(view) = &mut self.tab_mut().view {
                    view.scroll_to(y);
                }
            }
            Message::Follow(link) => self.follow(link),
            Message::OpenBox(link) => self.open_box(link),
            Message::InBox(InBox::Pin) => task = self.pin_box(),
            Message::Usages | Message::InBox(InBox::Usages) => task = self.find_usages(),
            Message::InUsages(action) => self.in_usages(action),
            Message::Needs => task = self.find_needs(true),
            Message::InBox(InBox::Needs) => task = self.find_needs(false),
            Message::InNeeds(action) => {
                // The mouse takes over from the keyboard.
                if matches!(
                    action,
                    InNeeds::Go(_) | InNeeds::Toggle(_) | InNeeds::Top(_)
                ) {
                    self.leave_needs();
                }
                task = self.in_needs(action);
            }
            Message::InGraph(action) => task = self.in_graph(action),
            Message::NeedsAsGraph(graph) => task = self.choose_graph(graph),
            Message::OpenCited => self.open_cited(0, true),
            Message::InBox(action) => self.in_box(action),
            // It is looked at below whether it really is.
            Message::PreviewDue => self.preview_due = None,
            Message::SearchSite(site, on) => {
                self.prefs.sites = self.prefs.sites.with(site, on);
                return Task::none();
            }
            Message::HoverPreviews(on) => {
                self.prefs.hover_previews = on;
                return Task::none();
            }
            Message::PreviewWidth(width) => self.prefs.preview_width = width,
            Message::InferredLinks(on) => self.prefs.inferred.links = on,
            Message::InferredPreviews(on) => {
                self.prefs.inferred.previews = on;
                self.drop_inferred_previews();
            }
            Message::SelectFrom { at, clicks, extend } => self.select_from(at, clicks, extend),
            Message::SelectTo(at) => self.pane.drag = Some((at, true)),
            Message::SelectEnd => {
                self.select_to_cursor();
                if let Some((at, moved)) = self.pane.drag.take() {
                    self.pane.offer = self.tab().selection.is_some_and(|s| !s.is_empty());
                    if !self.pane.offer && !moved {
                        self.pick(at);
                    }
                    return self.copy(true);
                }
            }
            Message::Copy => task = self.copy(false),
            Message::OpenSearch => task = self.open_search(),
            Message::CloseSearch => self.tab_mut().search = None,
            Message::SearchInput(typed) => self.tab_mut().look_for(typed),
            Message::SearchEntered => self.next_match(!self.shift),
            Message::SearchNext(forward) => self.next_match(forward),
            Message::SearchTexts(id, asked, texts) => self.add_texts(id, &asked, &texts),
            Message::Modifiers(modifiers) => {
                self.shift = modifiers.shift();
                return Task::none();
            }
            Message::Back => self.retrace(Tab::back),
            Message::Forward => self.retrace(Tab::forward),
            Message::ToggleSidebar => self.toggle_sidebar(),
            Message::ResizeSidebar(width) => {
                self.sidebar.drag_to(width);
                return Task::none();
            }
            Message::TogglePanel => {
                self.panel.shown = !self.panel.shown;
                task = self.scroll_panel();
            }
            Message::ResizePanel(width) => self.panel.drag_to(width),
            Message::PanelScrolled(offset) => match self.panel.kind {
                panel::Kind::Pinned => self.tab_mut().pins_offset = offset,
                panel::Kind::Highlights => self.tab_mut().list_offset = offset,
                panel::Kind::Usages => {
                    if let Some(asked) = &mut self.tab_mut().usages {
                        asked.offset = offset;
                    }
                }
                panel::Kind::Needs => {
                    if let Some(asked) = &mut self.tab_mut().needs {
                        asked.offset = offset;
                    }
                    self.menu = None;
                }
                panel::Kind::Corrections => self.tab_mut().corrections_offset = offset,
            },
            Message::ShowInPanel(panel::Kind::Corrections) => task = self.show_corrections(),
            Message::ShowInPanel(kind) => {
                self.panel.kind = kind;
                task = self.scroll_panel();
            }
            Message::Highlight => self.highlight(self.prefs.ink),
            Message::InBar(action) => task = self.in_bar(action),
            Message::ShowCorrections => task = self.show_corrections(),
            Message::InCorrections(action) => task = self.in_corrections(action),
            Message::InMenu(action) => task = self.in_menu(action),
            Message::InOutline(action) => task = self.in_outline(action),
            Message::Choosing(action) => task = self.in_choice(action),
            Message::NoticeOver(times) => {
                if times == self.times_noticed {
                    if self.rests_on_notice {
                        // It stays as long as it may still be read.
                        self.noticed = None;
                    } else {
                        self.notice = None;
                    }
                }
                return Task::none();
            }
            Message::RestOnNotice(rests) => {
                self.rests_on_notice = rests;
                return Task::none();
            }
            Message::Visit(address) => {
                if let Some(address) = WebAddress::new(address) {
                    self.go_to_target(Target::Web(address));
                }
            }
            Message::CopyReport => task = desktop::copy(trouble::line()),
            Message::Unsay(times) => {
                self.said.take_if(|_| times == self.times_said);
                return Task::none();
            }
            Message::InList(action) => {
                self.in_list(action);
                task = self.scroll_panel();
            }
            Message::LookedThrough(id, asked, found) => {
                let mut found = found.lock().unwrap_or_else(PoisonError::into_inner);
                self.looked_through(id, &asked, std::mem::take(&mut *found));
            }
            Message::Lost(id, read) => self.read_for_lost(id, read),
            Message::UndoKey(again) => {
                // Iced's text fields do not undo, but their keys must not reach the paper.
                let fields = [
                    crate::window::SEARCH,
                    crate::window::PAGE,
                    crate::window::PASSWORD,
                    crate::editor::FIELD,
                    FIELD,
                ];
                let typing = Task::batch(fields.map(operation::is_focused)).collect();
                return typing.then(move |typing: Vec<bool>| {
                    if typing.contains(&true) {
                        Task::none()
                    } else {
                        Task::done(Message::Undo(again))
                    }
                });
            }
            Message::Undo(again) => task = self.undo(again),
            Message::Save => task = self.start_saving(),
            Message::InSaving(step) => task = self.go_on_saving(step),
            Message::InPanel(action) => self.in_panel(action),
            Message::SidebarScrolled(sidebar::Kind::Outline, offset) => {
                *self.tab_mut().list_of_outline_mut() = offset;
                return self.leave_field_out_of_view();
            }
            Message::SidebarScrolled(sidebar::Kind::Pages, offset) => {
                self.tab_mut().thumbnails_offset = offset;
            }
            Message::ShowInSidebar(kind) => {
                self.sidebar.kind = kind;
                self.current_row = None;
                task = self.scroll_sidebar();
            }
            Message::GoToPage(page) => self.jump(|view| view.go_to(page)),
            Message::Fold(item) => {
                if let Some(outline) = &mut self.tab_mut().outline {
                    outline.toggle(item);
                }
            }
            Message::GoToSection(item) => {
                let outline = self.tab().outline.as_ref();
                match outline.and_then(|o| o.item(item)?.target.clone()) {
                    Some(target) => self.go_to_target(target),
                    None => return self.handle(Message::Fold(item)),
                }
            }
            Message::CloseNotice => {
                self.notice = None;
                return Task::none();
            }
            Message::ZoomActual(at) => self.zoom_to(self.actual_size(), at),
            Message::Fit(fit) => self.fit(fit),
            Message::TurnRight => self.turn(Turn::right),
            Message::TurnLeft => self.turn(Turn::left),
            Message::Spread(spread) => self.arrange(|now| Arrangement {
                spread: if now.spread == spread {
                    Spread::Single
                } else {
                    spread
                },
                ..now
            }),
            Message::PageInput(input) => {
                self.page_input = Some(input);
                return Task::none();
            }
            Message::PageEntered => {
                let input = self.page_input.take().unwrap_or_default();
                if let Ok(page) = input.trim().parse::<usize>() {
                    self.jump(|view| view.go_to(page.saturating_sub(1)));
                }
                self.leave_part();
                task = reach::unfocus();
            }
            // How things look. Nothing has to be rendered again.
            Message::Reading(reading) => {
                self.prefs.look.reading = reading;
                return Task::none();
            }
            Message::Gamma(gamma) => {
                self.prefs.look.gamma = gamma;
                return Task::none();
            }
            Message::Sharpness(sharpness) => {
                self.prefs.look.sharpness = sharpness;
                return Task::none();
            }
            Message::HighlightLinks(on) => {
                self.prefs.highlight_links = on;
                return Task::none();
            }
            Message::WheelSpeed(speed) => {
                self.prefs.wheel_speed = speed;
                return Task::none();
            }
            Message::Theme(theme) => {
                self.prefs.theme = theme;
                return Task::none();
            }
            Message::Size(size) => {
                self.prefs.size = size;
                return Task::none();
            }
            Message::TextSize(size) => {
                self.text_size = Some(size);
                return Task::none();
            }
            Message::TextSizeChosen => {
                self.apply_text_size();
                return Task::none();
            }
            Message::Font(font) => {
                self.prefs.font = font;
                return self.find_system_font();
            }
            Message::SystemFont(name) => {
                // Iced needs names that live forever. This happens once.
                self.system_font = name.map(|name| &*name.leak());
                return Task::none();
            }
            Message::SystemTitleBar(on) => {
                self.prefs.system_title_bar = on;
                return self.follow_title_bar();
            }
            Message::Motion(on) => {
                self.prefs.motion = Some(on);
                return Task::none();
            }
            Message::DesktopMoves(on) => {
                self.desktop_moves = Some(on);
                return Task::none();
            }

            Message::ToggleReadingMenu => {
                self.overlay = match self.overlay {
                    Overlay::ReadingMenu => Overlay::None,
                    _ => Overlay::ReadingMenu,
                };
                return Task::none();
            }
            Message::ToggleMoreMenu => {
                self.overlay = match self.overlay {
                    Overlay::MoreMenu => Overlay::None,
                    _ => Overlay::MoreMenu,
                };
                return Task::none();
            }
            Message::ToggleSettings => {
                self.apply_text_size();
                self.overlay = match self.overlay {
                    Overlay::Settings(_) => Overlay::None,
                    _ => Overlay::Settings(Page::default()),
                };
                return Task::none();
            }
            Message::ShowSettings(page) => {
                self.apply_text_size();
                self.overlay = Overlay::Settings(page);
                return Task::none();
            }
            Message::CloseOverlay => {
                self.apply_text_size();
                self.overlay = Overlay::None;
                return Task::none();
            }

            Message::MoveWindow => return self.with_window(window::drag),
            Message::ResizeWindow(direction) => {
                return self.with_window(|window| window::drag_resize(window, direction));
            }
            Message::Minimize => return self.with_window(|window| window::minimize(window, true)),
            Message::ToggleMaximized => return self.with_window(window::toggle_maximize),
            Message::Maximized(size, maximized) => {
                self.window_size.follow(size, maximized);
                return Task::none();
            }
            Message::CloseWindow => return self.close_window(),
            // See above.
            Message::Bounds(_)
            | Message::Hover(_)
            | Message::Scroll { .. }
            | Message::ZoomBy(..) => {}
            Message::Key(event) => {
                self.keyboard.is_used = true;
                task = self.key(&event);
            }
            Message::Snapshot(screenshot) => {
                if let Some(path) = self.snapshot.take()
                    && let Err(error) = write_ppm(&path, &screenshot)
                {
                    eprintln!("could not write {}: {error}", path.display());
                }
                return iced::exit();
            }
        }
        self.replan();
        Task::batch([
            task,
            self.show_current_section(),
            self.read_on(),
            self.look_through(),
            self.look_on_for_lost(),
            self.wait_for_previews(),
        ])
    }

    /// See [`Message::only_looks`].
    fn look(&mut self, message: &Message) {
        match *message {
            Message::Bounds(bounds) => {
                if self.pane.bounds.width > 0 {
                    // More sizes may follow, as while zooming.
                    self.pane.zoomed = Some(Instant::now());
                }
                self.pane.bounds = bounds;
                self.pane.glide = None;
                if let Some(view) = &mut self.tab_mut().view {
                    view.set_window(bounds);
                }
                self.single = match self.split() {
                    None => bounds,
                    Some((first, split)) => {
                        let other = self.other.bounds;
                        let sides = if first == self.active {
                            [bounds, other]
                        } else {
                            [other, bounds]
                        };
                        split.single(sides, self.scale_factor)
                    }
                };
            }
            Message::Hover(link) => self.point(link),
            Message::InGraph(action) => self.look_at_graph(action),
            Message::InBox(action) => self.in_box(action),
            Message::Scroll { x, y, smooth } => self.scroll(x, y, smooth),
            Message::ZoomBy(factor, at) => {
                if let Some(view) = &self.tab().view {
                    self.zoom_to(view.scale() * factor, at);
                }
            }
            _ => {}
        }
    }

    /// Also called when the settings are left, because the slider can be moved by the wheel
    /// or the keyboard, and is then never let go.
    fn apply_text_size(&mut self) {
        if let Some(size) = self.text_size.take() {
            self.prefs.text_size = size;
        }
    }

    fn with_window(&self, act: impl FnOnce(window::Id) -> Task<Message>) -> Task<Message> {
        self.window.map_or_else(Task::none, act)
    }

    // Tabs.

    fn add_tab(&mut self, path: Option<PathBuf>, start: Option<Start>) {
        self.next_id += 1;
        let tab = Tab::new(DocumentId(self.next_id), path, start);
        self.tabs.push(tab);
    }

    /// Opens a file in a tab of its own, or selects the tab that has it.
    fn open_file(&mut self, path: &Path) -> Task<Message> {
        let path = full_path(path);
        let same = |tab: &Tab| tab.path.as_ref() == Some(&path);
        if let Some(open) = self.tabs.iter().position(same) {
            return self.select(open);
        }
        if self.tab().path.is_none() {
            // An empty tab is there to be filled.
            self.tab_mut().path = Some(path);
            return self.activate(self.active);
        }
        self.add_tab(Some(path), None);
        self.select(self.tabs.len() - 1)
    }

    /// Opens each file in a tab and shows the first one. The others are read once they are
    /// selected.
    fn open_files(&mut self, paths: &[PathBuf]) -> Task<Message> {
        let Some((first, others)) = paths.split_first() else {
            return Task::none();
        };
        let task = self.open_file(first);
        for path in others {
            let path = full_path(path);
            if self.tabs.iter().all(|tab| tab.path.as_ref() != Some(&path)) {
                self.add_tab(Some(path), None);
            }
        }
        task
    }

    fn select(&mut self, index: usize) -> Task<Message> {
        if index == self.active || index >= self.tabs.len() {
            return Task::none();
        }
        if Some(index) == self.partner() {
            return self.switch_side();
        }
        self.activate(index)
    }

    /// Shows a tab, and the one it is joined with, whatever was shown before.
    fn activate(&mut self, index: usize) -> Task<Message> {
        self.active = index;
        // The images of the other tabs go at once. So do unfinished movements.
        let ids: Vec<DocumentId> = self.in_view().map(|tab| self.tabs[tab].id).collect();
        self.cache.keep_documents(&ids);
        for old in std::mem::replace(&mut self.seen, ids.clone()) {
            let is_open = self.of(old).any(|tab| tab.load == Load::Open);
            if let Some(thread) = self.thread.as_ref().filter(|_| is_open)
                && !ids.contains(&old)
            {
                thread.rest(old);
            }
        }
        let in_view: Vec<usize> = self.in_view().collect();
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if !in_view.contains(&index) {
                tab.rest();
            }
        }
        (self.pane, self.other) = Default::default();
        self.held_box = None;
        self.pane.bounds = self.single;
        if let Some((first, split)) = self.split() {
            let [a, b] = split.sides(self.single, self.scale_factor);
            let (mine, other) = if first == index { (a, b) } else { (b, a) };
            (self.pane.bounds, self.other.bounds) = (mine, other);
        }
        self.page_input = None;
        self.current_row = None;
        self.clock += 1;
        let clock = self.clock;
        self.on_both(|viewer| {
            let bounds = viewer.pane.bounds;
            let tab = viewer.tab_mut();
            tab.used = clock;
            // The window may have changed since the tab was last shown.
            if let Some(view) = &mut tab.view {
                view.set_window(bounds);
            }
        });
        // Used last, of two with the same document.
        self.clock += 1;
        self.tab_mut().used = self.clock;
        let mut task = self.load(self.active);
        if let Some(other) = self.partner() {
            task = Task::batch([task, self.load(other)]);
        }
        self.close_old_documents();
        Task::batch([task, self.scroll_sides(), self.scroll_tabs()])
    }

    /// Brings the active tab into view in the row of tabs.
    fn scroll_tabs(&self) -> Task<Message> {
        let tabs = AbsoluteOffset {
            x: self.tabs_offset(),
            y: 0.0,
        };
        operation::scroll_to(crate::window::TABS, tabs)
    }

    // Two tabs seen together.

    /// The two tabs that are joined, if this is one of them.
    pub fn pair_of(&self, index: usize) -> Option<(usize, usize)> {
        let joined = |first: &usize| {
            let tab = self.tabs.get(*first);
            tab.is_some_and(|tab| tab.split.is_some()) && first + 1 < self.tabs.len()
        };
        let first = Some(index).filter(joined);
        let first = first.or_else(|| index.checked_sub(1).filter(joined))?;
        Some((first, first + 1))
    }

    /// The first of the two tabs in view, and how they are joined.
    pub fn split(&self) -> Option<(usize, Split)> {
        let (first, _) = self.pair_of(self.active)?;
        Some((first, self.tabs[first].split?))
    }

    /// The tab that is seen together with the active one.
    pub fn partner(&self) -> Option<usize> {
        let (first, second) = self.pair_of(self.active)?;
        Some(if first == self.active { second } else { first })
    }

    /// The tabs in view, the active one first.
    fn in_view(&self) -> impl Iterator<Item = usize> + use<> {
        std::iter::once(self.active).chain(self.partner())
    }

    /// Makes the other side the active one, for a moment or for good.
    fn swap_panes(&mut self) {
        if let Some(partner) = self.partner() {
            self.active = partner;
            std::mem::swap(&mut self.pane, &mut self.other);
        }
    }

    /// Does something for the active tab, and then as if the other side were the active one.
    fn on_both<R>(&mut self, mut act: impl FnMut(&mut Self) -> R) -> (R, Option<R>) {
        let first = act(self);
        let second = self.partner().map(|_| {
            self.swap_panes();
            let second = act(self);
            self.swap_panes();
            second
        });
        (first, second)
    }

    /// Gives the keyboard to the other side.
    fn switch_side(&mut self) -> Task<Message> {
        if self.partner().is_none() {
            return Task::none();
        }
        self.pane.drag = None;
        self.held_box = None;
        self.page_input = None;
        self.swap_panes();
        self.current_row = None;
        self.clock += 1;
        self.tab_mut().used = self.clock;
        let task = match self.tab().load {
            Load::Locked { .. } => operation::focus(crate::window::PASSWORD),
            _ => Task::none(),
        };
        Task::batch([task, self.scroll_sides(), self.scroll_tabs()])
    }

    /// Shows the document of the active tab once more. Two tabs that are joined come apart.
    fn split_twice(&mut self) -> Task<Message> {
        self.overlay = Overlay::None;
        if self.split().is_some() {
            return self.take_apart();
        }
        if self.tab().path.is_none() {
            return Task::none();
        }
        let twin = self.tab().twin();
        self.tabs.insert(self.active + 1, twin);
        self.join(self.active)
    }

    fn split_with_tab(&mut self) -> Task<Message> {
        self.overlay = Overlay::None;
        if self.split().is_some() {
            return self.take_apart();
        }
        match self.neighbour() {
            Some(neighbour) => self.join(neighbour.min(self.active)),
            None => Task::none(),
        }
    }

    /// The tab that can be joined with the active one: the next, or else the one before.
    pub fn neighbour(&self) -> Option<usize> {
        let before = self.active.checked_sub(1);
        let after = Some(self.active + 1).filter(|next| *next < self.tabs.len());
        let mut tabs = after.into_iter().chain(before);
        tabs.find(|tab| self.pair_of(*tab).is_none())
    }

    /// Joins this tab with the next one.
    fn join(&mut self, first: usize) -> Task<Message> {
        self.tabs[first].split = Some(Split::new(self.split_below, 0.5));
        self.activate(self.active)
    }

    fn take_apart(&mut self) -> Task<Message> {
        if let Some((first, _)) = self.split() {
            self.tabs[first].split = None;
        }
        self.activate(self.active)
    }

    fn split_below(&mut self) -> Task<Message> {
        self.overlay = Overlay::None;
        let Some((first, split)) = self.split() else {
            return Task::none();
        };
        self.split_below = !split.below;
        self.tabs[first].split = Some(Split::new(self.split_below, split.share()));
        self.activate(self.active)
    }

    // Dragging tabs.

    /// Follows the cursor. Along the row, the tab changes its place at once. Returns nothing
    /// if it stays where it is.
    fn drag_tab(&mut self, at: Point) -> Option<Task<Message>> {
        let held = self.held.as_mut()?;
        held.move_to(at);
        let tab = held.tab;
        if !held.moving || tab >= self.tabs.len() {
            return None;
        }
        let slot = self.tab_at(at)?;
        self.move_tab(tab, slot)
    }

    /// Moves the active tab one place along the row, past two that are joined.
    fn shift_tab(&mut self, forward: bool) -> Task<Message> {
        let tab = self.active;
        let slot = if forward {
            Some(tab + 1).filter(|slot| *slot < self.tabs.len())
        } else {
            tab.checked_sub(1)
        };
        let Some(slot) = slot else {
            return Task::none();
        };
        let slot = match self.pair_of(slot) {
            Some((first, second)) if first != tab && second != tab => {
                if forward {
                    second
                } else {
                    first
                }
            }
            _ => slot,
        };
        self.move_tab(tab, slot).unwrap_or_else(Task::none)
    }

    /// Puts a tab where another one is.
    fn move_tab(&mut self, tab: usize, slot: usize) -> Option<Task<Message>> {
        let pair = self.pair_of(tab);
        let step = drag::step(tab, slot, self.tabs.len(), |tab| self.pair_of(tab))?;
        // Being joined goes with the place in the row, not with the tab.
        let split = pair.and_then(|(first, _)| self.tabs[first].split.take());
        let seen = pair.is_some_and(|(first, second)| [first, second].contains(&self.active));
        let to = match step {
            Step::Swap => slot,
            Step::To(index) => index,
        };
        let moved = self.tabs.remove(tab);
        self.tabs.insert(to, moved);
        if let (Step::Swap, Some((first, _))) = (step, pair) {
            self.tabs[first].split = split;
        }
        self.active = if self.active == tab {
            to
        } else {
            let left = self.active - usize::from(self.active > tab);
            left + usize::from(left >= to)
        };
        if let Some(held) = &mut self.held {
            held.tab = to;
        }
        Some(if seen {
            self.activate(self.active)
        } else {
            Task::none()
        })
    }

    /// Separates a tab from the one it is joined with.
    fn pull_out(&mut self, tab: usize) -> Task<Message> {
        let Some((first, second)) = self.pair_of(tab) else {
            return Task::none();
        };
        self.tabs[first].split = None;
        if [first, second].contains(&self.active) {
            self.activate(self.active)
        } else {
            Task::none()
        }
    }

    /// The part of the pages that the dragged tab would get if it was let go now.
    pub fn drop_zone(&self) -> Option<(Zone, Rectangle)> {
        let held = self.held.filter(|held| held.moving)?;
        let pages = self.pages_area(self.window_height);
        let zone = Zone::at(held.at, pages)?;
        Some((zone, zone.part_of(pages)))
    }

    /// Shows a tab together with the active one. If it is the active one itself, with the tab
    /// used before it, or twice if there is no other.
    fn drop_tab(&mut self, tab: usize, zone: Zone) -> Task<Message> {
        if tab >= self.tabs.len() {
            return Task::none();
        }
        let others = (0..self.tabs.len()).filter(|other| *other != tab);
        let used_before = others.max_by_key(|other| self.tabs[*other].used);
        let stays = match used_before {
            _ if tab != self.active => self.active,
            Some(other) => other,
            None if self.tab().path.is_none() => return Task::none(),
            None => {
                self.tabs.push(self.tab().twin());
                1
            }
        };
        for old in [tab, stays] {
            if let Some((first, _)) = self.pair_of(old) {
                self.tabs[first].split = None;
            }
        }
        let dropped = self.tabs.remove(tab);
        let stays = stays - usize::from(stays > tab);
        let to = stays + usize::from(!zone.is_first());
        self.tabs.insert(to, dropped);
        self.split_below = zone.is_below();
        self.tabs[stays.min(to)].split = Some(Split::new(self.split_below, 0.5));
        self.activate(to)
    }

    /// Opens the document of a tab, unless it is open. One that failed is tried again.
    fn load(&mut self, index: usize) -> Task<Message> {
        let mut task = Task::none();
        let is_active = index == self.active;
        let tab = &mut self.tabs[index];
        let Some(path) = tab.path.clone() else {
            return task;
        };
        match tab.load {
            Load::Open | Load::Opening => return task,
            // The user is asked, and goes on typing after having looked at another tab.
            Load::Locked { .. } if is_active => {
                return operation::focus(crate::window::PASSWORD);
            }
            Load::Locked { .. } => return task,
            Load::Closed | Load::Failed(_) => {}
        }
        if self.thread.is_none() {
            let (ready, results) = mpsc::unbounded();
            let started = RenderThread::start(Pdfium::load, move || {
                let _ = ready.unbounded_send(());
            });
            match started {
                Ok(thread) => {
                    let (indexer, built) = Self::start_indexer(&thread);
                    (self.thread, self.indexer) = (Some(thread), indexer);
                    let ready = Task::run(results, |()| Message::Ready);
                    task = Task::batch([ready, built]);
                }
                Err(error) => {
                    tab.load = Load::Failed(format!("could not start the render thread: {error}"));
                }
            }
        }
        let Some(thread) = &self.thread else {
            return task;
        };
        tab.load = Load::Opening;
        let id = tab.id;
        if let Some(saver) = self.saver.as_ref().filter(|_| tab.hash.is_none()) {
            saver.identify(id, path.clone());
        }
        let (sender, receiver) = oneshot::channel();
        let reply = Box::new(move |result: Result<Opened, Error>| {
            let _ = sender.send(result.map_err(|error| match error {
                Error::Password => None,
                other => Some(other.to_string()),
            }));
        });
        thread.open(id, path, tab.password.clone(), reply);
        for twin in self.of(id) {
            twin.load = Load::Opening;
            twin.slow = false;
        }
        let open = Task::perform(receiver, move |answer| {
            let stopped = || Err(Some("the render thread stopped".into()));
            Message::Opened(id, answer.unwrap_or_else(|_| stopped()))
        });
        Task::batch([task, open, after(SLOW, Message::Slow(id))])
    }

    fn close_old_documents(&mut self) {
        let Some(thread) = &self.thread else { return };
        let mut open: Vec<&mut Tab> = self.tabs.iter_mut().collect();
        open.retain(|tab| matches!(tab.load, Load::Open | Load::Opening));
        open.sort_by_key(|tab| std::cmp::Reverse(tab.used));
        let mut keep: Vec<DocumentId> = Vec::new();
        for tab in open {
            if keep.contains(&tab.id) {
                continue;
            }
            if keep.len() < OPEN_DOCUMENTS {
                keep.push(tab.id);
            } else {
                thread.close(tab.id);
                tab.load = Load::Closed;
            }
        }
    }

    fn close_tab(&mut self, index: usize) -> Task<Message> {
        if index >= self.tabs.len() || self.keeps_draft(index) {
            return Task::none();
        }
        // The one it was joined with stays, on its own.
        let pair = self.pair_of(index);
        let left = pair.map(|(first, second)| if first == index { second } else { first });
        if let Some((first, _)) = pair {
            self.tabs[first].split = None;
        }
        let tab = self.tabs.remove(index);
        if let Some(thread) = &self.thread
            && self.tabs.iter().all(|other| other.id != tab.id)
        {
            thread.close(tab.id);
        }
        self.drop_old_books();
        if self.tabs.is_empty() {
            self.add_tab(None, None);
        }
        let moved = |other: usize| if other > index { other - 1 } else { other };
        if index == self.active {
            // Or else the tab that takes its place, or the one before if it was the last.
            let next = left.map(moved);
            return self.activate(next.unwrap_or(index.min(self.tabs.len() - 1)));
        }
        let was_seen = left == Some(self.active);
        self.active = moved(self.active);
        if was_seen {
            // It has all the space now.
            return self.activate(self.active);
        }
        Task::none()
    }

    fn opened(&mut self, id: DocumentId, result: Result<Opened, Option<String>>) -> Task<Message> {
        // The tab may have been closed meanwhile, or its document to save memory.
        let waiting = |tab: &Tab| tab.id == id && tab.load == Load::Opening;
        let tabs = 0..self.tabs.len();
        let tabs: Vec<usize> = tabs.filter(|tab| waiting(&self.tabs[*tab])).collect();
        for index in &tabs {
            self.tabs[*index].slow = false;
        }
        match result {
            Ok(opened) => {
                let (mut new, mut changed) = (false, None);
                for index in tabs {
                    let (bounds, density) = (self.bounds_of(index), self.scale_factor.into());
                    let tab = &mut self.tabs[index];
                    let path = tab.path.as_ref();
                    let source = path.and_then(|path| std::fs::File::open(path).ok());
                    tab.source = source.map(Arc::new);
                    let is_known = tab.hash.is_some();
                    tab.typed_password = Password::default();
                    let is_new = tab.opened(&opened, bounds, density);
                    let is_other = is_new && is_known && tab.hash.is_none();
                    let book = self.books.entry(id).or_default();
                    if is_other {
                        *book = Book::default();
                        self.indexes.remove(&id);
                    }
                    book.writable = opened.writable;
                    if is_new {
                        new = true;
                        // It was identified when it was asked for, unless it has changed since.
                        let is_changed = is_known && tab.hash.is_none();
                        changed = tab.path.clone().filter(|_| is_changed);
                    }
                }
                if let (Some(saver), Some(path)) = (&self.saver, changed) {
                    saver.identify(id, path);
                }
                if new {
                    return self.ask_sizes(id, 0);
                }
            }
            Err(Some(error)) => {
                for index in tabs {
                    self.tabs[index].load = Load::Failed(error.clone());
                }
            }
            Err(None) => {
                for index in &tabs {
                    let tab = &mut self.tabs[*index];
                    let tried = tab.password.take().is_some();
                    tab.load = Load::Locked { tried };
                }
                if tabs.contains(&self.active) {
                    return Task::batch([
                        operation::focus(crate::window::PASSWORD),
                        operation::select_all(crate::window::PASSWORD),
                    ]);
                }
            }
        }
        Task::none()
    }

    /// The space for the pages of a tab, in physical pixels.
    fn bounds_of(&self, index: usize) -> PixelSize {
        if index == self.active {
            self.pane.bounds
        } else if Some(index) == self.partner() {
            self.other.bounds
        } else {
            self.single
        }
    }

    /// Asks for the sizes of the next pages, a few at a time so that tiles can be rendered
    /// in between.
    fn ask_sizes(&mut self, id: DocumentId, first: usize) -> Task<Message> {
        let pages = self.of(id).find_map(|tab| Some(tab.view.as_ref()?.pages()));
        let (Some(thread), Some(pages)) = (&self.thread, pages) else {
            return Task::none();
        };
        let end = pages.min(first + SIZES_AT_ONCE);
        if first >= end {
            return Task::none();
        }
        ask(
            |reply| thread.page_sizes(id, first..end, reply),
            move |sizes| Message::Sizes(id, first, sizes),
        )
    }

    fn set_sizes(&mut self, id: DocumentId, first: usize, sizes: &[PageSize]) {
        let (active, partner) = (self.active, self.partner());
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            let Some(view) = tab.view.as_mut().filter(|_| tab.id == id) else {
                continue;
            };
            let before = view.y();
            view.set_sizes(first, sizes);
            let moved = view.y() - before;
            let pane = if index == active {
                self.current_row = None;
                &mut self.pane
            } else if Some(index) == partner {
                &mut self.other
            } else {
                continue;
            };
            if let Some(target) = &mut pane.glide {
                *target += moved;
            }
        }
    }

    // Rendering.

    fn take_finished(&mut self) -> Task<Message> {
        let Some(thread) = &self.thread else {
            return Task::none();
        };
        let in_view: Vec<usize> = self.in_view().collect();
        for (id, done) in thread.take_finished() {
            let seen = in_view.iter().copied();
            let seen: Vec<usize> = seen.filter(|tab| self.tabs[*tab].id == id).collect();
            let tabs = self.tabs.iter_mut().filter(|tab| tab.id == id);
            match done {
                // Images are kept only of what is in view.
                Done::Tile(tile, Ok(image)) => {
                    if !seen.is_empty() {
                        let format = image.format;
                        let picture = Arc::new(Picture::new(&tile, image));
                        self.cache.insert(id, tile, picture, format);
                    }
                }
                Done::Tile(tile, Err(error)) => {
                    let mut is_new = false;
                    for tab in tabs {
                        is_new |= tab.broken.insert(tile.page);
                    }
                    if is_new {
                        eprintln!("could not render page {}: {error}", tile.page + 1);
                    }
                }
                // A page that cannot be read has no links, and is not asked again.
                Done::Links(page, links) => {
                    let links = links.unwrap_or_default();
                    tabs.for_each(|tab| tab.set_links(page, links.clone()));
                }
                Done::Text(page, text) => {
                    let layer = TextLayer::new(text.unwrap_or_default());
                    let book = self.books.entry(id).or_default();
                    book.read_words(page, &layer);
                    for index in seen {
                        let pane = if index == self.active {
                            &mut self.pane
                        } else {
                            &mut self.other
                        };
                        if let Some(copying) = &mut pane.copying {
                            copying.add(page, &layer);
                        }
                        if let Some(making) = &mut pane.making {
                            making.add(page, &layer, book);
                        }
                        self.tabs[index].set_text(page, layer.clone());
                    }
                }
                Done::Highlights(page, found) => {
                    let book = self.books.entry(id).or_default();
                    book.read(page, found.unwrap_or_default());
                    if let Some(layer) = tabs.filter_map(|tab| tab.text(page)).next() {
                        book.read_words(page, layer);
                        for pane in [&mut self.pane, &mut self.other] {
                            if let Some(making) = &mut pane.making {
                                making.add(page, layer, book);
                            }
                        }
                    }
                }
                Done::Outline(outline) => {
                    self.heard_of_outline(id, &outline.unwrap_or_default());
                }
            }
        }
        let added = self.go_on_editing();
        self.on_both(Self::finish_making);
        let (task, other) = self.on_both(Self::finish_copying);
        Task::batch([task, added].into_iter().chain(other))
    }

    /// Decides again what to draw and what to render.
    fn replan(&mut self) {
        self.wait_for_chosen();
        // Before the text of pages that are far from the ones in view is dropped.
        let mut beside = self.prepare_pins();
        self.on_both(Self::settle);
        if self.thread.is_none() || self.in_view().all(|tab| self.tabs[tab].view.is_none()) {
            return;
        }
        if let Some(view) = &self.tab().view {
            let pages = self.thumbnails_in_view();
            beside.tiles.extend(pages.map(|page| view.overview(page)));
        }
        // Both sides share the cache.
        let partner = self.partner();
        let limit = self.cache.limit() / (1 + usize::from(partner.is_some()));
        // What is shown elsewhere: in previews, in the panel, and as small pages.
        let mine_beside = [&self.pane.needed.tiles[..], &beside.tiles].concat();
        if let Some(plan) = self.plan_for(self.active, limit, &mine_beside) {
            self.pane.plan = plan;
        }
        let theirs = &self.other.needed.tiles;
        if let Some(plan) = partner.and_then(|partner| self.plan_for(partner, limit, theirs)) {
            self.other.plan = plan;
        }
        let mine = self.tab().id;
        let other = partner.map(|partner| (self.tabs[partner].id, &self.other.plan));
        let plans = || std::iter::once((mine, &self.pane.plan)).chain(other);
        let drawn = plans().flat_map(|(id, plan)| plan.draw.iter().map(move |(t, _)| (id, t)));
        let soon = plans().flat_map(|(id, plan)| plan.soon.iter().map(move |t| (id, t)));
        let mine_too = mine_beside.iter().map(|tile| (mine, tile));
        let others = other.iter().flat_map(|(id, _)| {
            let tiles = self.other.needed.tiles.iter();
            tiles.map(move |tile| (*id, tile))
        });
        self.cache.keep(drawn.chain(mine_too).chain(others), soon);

        // What is urgent on either side goes first, and what may be needed soon last.
        let mut wanted = vec![(mine, self.wants(self.active, &self.pane, &beside))];
        if let Some(partner) = partner {
            let theirs = self.wants(partner, &self.other, &Beside::default());
            wanted.push((self.tabs[partner].id, theirs));
        }
        let mut list = Vec::new();
        for urgency in 0..URGENCIES {
            for (id, wants) in &wanted {
                for want in &wants[urgency] {
                    // The other side may want the same.
                    if !list.contains(&(*id, *want)) {
                        list.push((*id, *want));
                    }
                }
            }
        }
        let is_open = |tab: usize| self.tabs[tab].load == Load::Open;
        let is_loading = |tab: usize| matches!(self.tabs[tab].load, Load::Closed | Load::Opening);
        self.idle = list.is_empty()
            && !waits(&self.pane)
            && is_open(self.active)
            && partner.is_none_or(|partner| !waits(&self.other) && !is_loading(partner));
        if let Some(thread) = &self.thread {
            thread.want(list);
        }
    }

    /// Before planning, one side after the other.
    fn settle(&mut self) {
        self.select_to_cursor();
        self.prepare_choice();
        self.prepare_previews();
        let tab = &mut self.tabs[self.active];
        if tab.show_match() {
            self.pane.glide = None;
        }
        tab.forget_far_text();
        tab.locate_matches();
    }

    fn plan_for(&self, tab: usize, limit: usize, beside: &[Tile]) -> Option<Plan> {
        let tab = &self.tabs[tab];
        let cache = self.cache.share(tab.id, limit);
        let broken = |page| tab.broken.contains(&page);
        Some(tab.view.as_ref()?.plan(&cache, broken, beside))
    }

    /// What a side needs: at once, then to be of use, for previews, for what is beside the
    /// pages, and what it may need soon.
    fn wants(&self, index: usize, pane: &Pane, beside: &Beside) -> [Vec<Want>; URGENCIES] {
        let tab = &self.tabs[index];
        // While it is being opened again, its tiles would count as broken.
        if tab.load != Load::Open {
            return Default::default();
        }
        let plan = &pane.plan;
        let (urgent, later) = if waits(pane) {
            Default::default()
        } else {
            (&plan.wanted[..plan.urgent], &plan.wanted[plan.beside..])
        };
        let small = if waits(pane) { &[] } else { &beside.tiles[..] };
        let tiles =
            |tiles: &[Tile]| -> Vec<Want> { tiles.iter().copied().map(Want::Tile).collect() };
        let texts = |pages: Vec<usize>| pages.into_iter().map(Want::Text);
        let links = |pages: Vec<usize>| pages.into_iter().map(Want::Links);
        let (links_in_view, links_beside) = tab.pages_without_links();
        let (text_in_view, text_beside) = tab.pages_without_text();

        // First where the next match is: the view is about to go there.
        let mut first: Vec<Want> = tab.page_to_show().map(Want::Text).into_iter().collect();
        first.extend(tiles(urgent));

        let mut then: Vec<Want> = tab.page_to_mark().map(Want::Text).into_iter().collect();
        let (marks_in_view, marks_beside) = self.pages_without_marks(tab);
        let marks = |pages: Vec<usize>| pages.into_iter().map(Want::Highlights);
        // They are known as soon as the page is open, so this takes no time.
        then.extend(marks(marks_in_view));
        then.extend(links(links_in_view).chain(texts(text_in_view)));
        then.extend(self.wants_of_making(tab, pane));
        if let Some(copying) = &pane.copying {
            let missing = copying.missing().take(COPIED_AT_ONCE);
            then.extend(missing.map(Want::Text));
        }
        let missing = |tile: &&Tile| {
            self.cache.get(tab.id, tile).is_none() && !tab.broken.contains(&tile.page)
        };
        let needed = &pane.needed;
        let mut previews: Vec<Want> = texts(needed.texts.clone()).collect();
        let in_previews = needed.tiles.iter().filter(missing).copied();
        previews.extend(in_previews.map(Want::Tile));
        previews.extend(links(needed.links.clone()));
        let book = self.book(tab);
        let unknown = |pages: &[usize]| {
            let pages = pages.iter().copied();
            let pages = pages.filter(|page| book.is_none_or(|book| !book.has_read(*page)));
            pages.collect()
        };
        previews.extend(marks(unknown(&needed.marks)));

        let mut sidebar: Vec<Want> = texts(beside.texts.clone()).collect();
        sidebar.extend(marks(unknown(&beside.marks)));
        let outline = self.sees_sidebar() && self.sidebar.kind == sidebar::Kind::Outline;
        if outline && index == self.active && tab.outline.is_none() {
            sidebar.push(Want::Outline);
        }
        let small = small.iter().filter(missing).copied();
        sidebar.extend(
            small
                .filter(|tile| plan.wanted.contains(tile))
                .map(Want::Tile),
        );

        let next = needed.soon.iter().filter(missing).copied();
        let mut soon: Vec<Want> = next.map(Want::Tile).collect();
        soon.extend(tiles(later));
        soon.extend(links(links_beside).chain(texts(text_beside)));
        soon.extend(marks(marks_beside));
        [first, then, previews, sidebar, soon]
    }

    // Selecting text.

    fn select_from(&mut self, at: (f64, f64), clicks: u8, extend: bool) {
        self.pane.offer = false;
        self.pane.picked = None;
        self.pane.drag = Some((at, false));
        let tab = self.tab_mut();
        if extend && tab.selection.is_some() {
            return;
        }
        let place = tab.view.as_ref().and_then(|view| view.point_at(at.0, at.1));
        tab.selection = place.and_then(|(page, point)| {
            Selection::start(tab.text(page)?, page, point, Unit::of(clicks))
        });
    }

    /// Takes the selection to the cursor, which may be over another part of the page now
    /// although it has not moved.
    fn select_to_cursor(&mut self) {
        let Some(((x, y), _)) = self.pane.drag else {
            return;
        };
        let tab = &mut self.tabs[self.active];
        let place = tab.view.as_ref().and_then(|view| view.point_at(x, y));
        let Some((page, point)) = place else { return };
        if let Some(mut selection) = tab.selection
            && let Some(layer) = tab.text(page)
        {
            selection.extend(layer, page, point);
            tab.selection = Some(selection);
        }
    }

    /// How fast the page moves under the cursor while text is being selected, across and
    /// down, in physical pixels per second.
    fn selection_speed(&self) -> (f64, f64) {
        let Some(((x, y), true)) = self.pane.drag else {
            return (0.0, 0.0);
        };
        let Some(view) = &self.tab().view else {
            return (0.0, 0.0);
        };
        let scale = f64::from(self.scale_factor);
        let speed = |at: f64, side: u32, position: f64, (start, end): (f64, f64)| {
            let speed = selection::scroll_speed(at / scale, f64::from(side) / scale) * scale;
            // Not when there is nothing left to scroll to.
            let stuck = speed < 0.0 && position <= start || speed > 0.0 && position >= end;
            if stuck { 0.0 } else { speed }
        };
        (
            speed(
                x,
                self.pane.bounds.width,
                view.x(),
                (view.min_x(), view.max_x()),
            ),
            speed(y, self.pane.bounds.height, view.y(), (0.0, view.max_y())),
        )
    }

    /// Copies what is selected. Pages that are not known have to be read first.
    fn copy(&mut self, primary: bool) -> Task<Message> {
        let selection = self.tab().selection.filter(|s| !s.is_empty());
        let Some(selection) = selection else {
            return Task::none();
        };
        // One for the clipboard is never dropped in favour of one for the middle button.
        if primary
            && self
                .pane
                .copying
                .as_ref()
                .is_some_and(|copying| !copying.primary)
        {
            return Task::none();
        }
        let mut copying = Copying::new(selection, primary);
        for page in selection.pages() {
            if let Some(layer) = self.tab().text(page) {
                copying.add(page, layer);
            }
        }
        self.pane.copying = Some(copying);
        self.finish_copying()
    }

    fn finish_copying(&mut self) -> Task<Message> {
        let Some(copying) = &self.pane.copying else {
            return Task::none();
        };
        let Some(text) = copying.finish() else {
            return Task::none();
        };
        let primary = copying.primary;
        self.pane.copying = None;
        if text.is_empty() {
            Task::none()
        } else if primary {
            desktop::copy_selected(text)
        } else {
            desktop::copy(text)
        }
    }

    // Searching.

    /// Shows the field, or goes back to it. A few selected words are looked for at once.
    fn open_search(&mut self) -> Task<Message> {
        if self.tab().view.is_none() {
            return Task::none();
        }
        self.leave_large();
        let selected = self.tab().selected_words();
        let tab = self.tab_mut();
        if tab.search.is_none() {
            tab.start_search();
        }
        if let Some(words) = selected {
            tab.look_for(words);
        }
        Task::batch([
            operation::focus(crate::window::SEARCH),
            operation::select_all(crate::window::SEARCH),
        ])
    }

    fn next_match(&mut self, forward: bool) {
        self.stop_moving();
        if let Some(search) = &mut self.tab_mut().search {
            search.next(forward);
        }
    }

    /// Reads the next pages for a search in a tab in view, until it has all of them.
    fn read_on(&mut self) -> Task<Message> {
        let Some(thread) = &self.thread else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        for index in self.in_view() {
            let tab = &mut self.tabs[index];
            let (Some(search), Load::Open) = (&mut tab.search, &tab.load) else {
                continue;
            };
            if self.reading_for.contains(&tab.id) {
                continue;
            }
            let pages = search.next_pages();
            if !pages.is_empty() {
                self.reading_for.push(tab.id);
                tasks.push(read_pages(thread, tab.id, pages));
            }
        }
        Task::batch(tasks)
    }

    fn add_texts(&mut self, id: DocumentId, asked: &[usize], texts: &PageTexts) {
        self.reading_for.retain(|reading| *reading != id);
        for tab in self.of(id) {
            let Some(search) = &mut tab.search else {
                continue;
            };
            for (page, text) in texts {
                if !search.has_read(*page) {
                    search.add(*page, text.clone());
                }
            }
            if tab.load == Load::Open {
                // They cannot be read, and must not be asked for again and again.
                for page in asked {
                    search.add(*page, String::new());
                }
            } else {
                search.ask_again();
            }
        }
    }

    /// Looks for what was given on the command line, and says how long that took.
    fn time_search(&mut self) {
        if let Some(typed) = self.search_for.take() {
            let tab = self.tab_mut();
            tab.start_search();
            tab.look_for(typed);
            self.search_timer = Some(SearchTimer {
                begun: Instant::now(),
                shown: false,
            });
            return;
        }
        let Some(timer) = &mut self.search_timer else {
            return;
        };
        let tab = &self.tabs[self.active];
        let Some(search) = &tab.search else { return };
        let time = timer.begun.elapsed().as_secs_f64() * 1000.0;
        if !timer.shown && !tab.matches_in_view().is_empty() {
            timer.shown = true;
            println!("search_first_match_ms={time:.0}");
        }
        if search.is_complete() {
            let (status, bytes) = (search.status(), search.bytes());
            println!("search_all_ms={time:.0} {status:?}, {bytes} bytes of text kept");
            self.search_timer = None;
        }
    }

    // Moving.

    fn stop_moving(&mut self) {
        self.pane.glide = None;
        self.page_input = None;
    }

    fn scroll(&mut self, x: f64, y: f64, smooth: bool) {
        self.page_input = None;
        let glide = &mut self.pane.glide;
        let Some(view) = &mut self.tabs[self.active].view else {
            return;
        };
        if smooth {
            view.scroll_by(x, 0.0);
            let target = glide.unwrap_or(view.y()) + y;
            if y != 0.0 {
                *glide = Some(target.clamp(0.0, view.max_y()));
            }
        } else {
            *glide = None;
            view.scroll_by(x, y);
        }
    }

    /// Moves in a way that can be undone by going back.
    /// The graph makes way for the pages, here and wherever else the user goes to one.
    fn jump(&mut self, go: impl FnOnce(&mut View)) {
        self.leave_large();
        self.stop_moving();
        self.tab_mut().jump(go);
    }

    fn retrace(&mut self, step: fn(&mut Tab)) {
        self.leave_large();
        self.stop_moving();
        step(self.tab_mut());
    }

    fn follow(&mut self, link: LinkId) {
        if let Some(target) = self.tab().link(link).map(|link| link.target.clone()) {
            self.go_to_target(target);
        }
    }

    fn print(&mut self) -> Task<Message> {
        let tab = self.tab();
        let Some(path) = tab.path.clone().filter(|_| tab.load == Load::Open) else {
            return Task::none();
        };
        if tab.password.is_some() {
            // It gets the file as it is, and there is no way to give it the password.
            self.notice = Some("The print service cannot open a paper with a password.".into());
            return Task::none();
        }
        let title = tab.name().into_owned();
        // One dialog at a time, however long the keys are held.
        if std::mem::replace(&mut self.printing, true) {
            return Task::none();
        }
        Task::perform(desktop::print(path, title), Message::Printed)
    }

    fn go_to_target(&mut self, target: Target) {
        match target {
            Target::Page(target) => {
                self.leave_large();
                self.stop_moving();
                let space = self.space_above();
                self.tab_mut().go_to(target, space);
            }
            Target::Web(address) => {
                if let Err(error) = desktop::open(&address) {
                    self.notice = Some(format!("The web browser could not be opened: {error}"));
                }
            }
        }
    }

    fn go_to(&mut self, page: usize) {
        self.stop_moving();
        if let Some(view) = &mut self.tab_mut().view {
            view.go_to(page);
        }
    }

    pub fn space_above(&self) -> f64 {
        SPACE_ABOVE * f64::from(self.scale_factor)
    }

    pub fn actual_size(&self) -> f64 {
        ACTUAL_SIZE * f64::from(self.scale_factor)
    }

    fn zoom_to(&mut self, scale: f64, (x, y): (f64, f64)) {
        self.pane.glide = None;
        self.pane.zoomed = Some(Instant::now());
        if let Some(view) = &mut self.tab_mut().view {
            view.zoom_to(scale, x, y);
        }
    }

    fn fit(&mut self, fit: Fit) {
        self.pane.glide = None;
        if let Some(view) = &mut self.tab_mut().view {
            view.set_fit(fit);
        }
    }

    fn turn(&mut self, turn: fn(Turn) -> Turn) {
        self.arrange(|now| Arrangement {
            turn: turn(now.turn),
            ..now
        });
    }

    fn arrange(&mut self, change: impl FnOnce(Arrangement) -> Arrangement) {
        self.stop_moving();
        // The small pages change their height as well, so the list has to move.
        self.current_row = None;
        if let Some(view) = &mut self.tab_mut().view {
            view.arrange(change(view.arrangement()));
        }
        if let Some(popup) = &mut self.tab_mut().popup {
            // What it shows has another height now.
            popup.tall = 0.0;
        }
    }

    // The sidebar.

    fn toggle_sidebar(&mut self) {
        let is_seen = self.sees_sidebar();
        self.sidebar.shown = !is_seen;
        self.make_room_for_sidebar();
        self.current_row = None;
    }

    /// In a narrow window there is room for one of both sides only. That is the one which was opened
    /// last.
    fn make_room_for_sidebar(&mut self) {
        if self.sidebar.shown && !self.sees_sidebar() {
            self.panel.shown = false;
        }
    }

    /// Whether it is open and has room.
    pub fn sees_sidebar(&self) -> bool {
        self.side_widths().0 > 0.0
    }

    /// The height of the sidebar, in logical pixels.
    pub fn sidebar_height(&self) -> f32 {
        self.single.height as f32 / self.scale_factor
    }

    /// Where the small pages are in the sidebar.
    pub fn thumbnail_row(&self, view: &View) -> thumbnails::Row {
        let sizes = (0..view.pages()).map(|page| view.size(page));
        let (width, _) = self.side_widths();
        thumbnails::Row::new(&self.style(), width, sizes)
    }

    fn thumbnails_in_view(&self) -> std::ops::Range<usize> {
        let shown = self.sees_sidebar() && self.sidebar.kind == sidebar::Kind::Pages;
        match &self.tab().view {
            Some(view) if shown => {
                let height = sidebar::list_height(&self.style(), self.sidebar_height());
                let offset = self.tab().thumbnails_offset;
                self.thumbnail_row(view).in_view(offset, height)
            }
            _ => 0..0,
        }
    }

    /// Puts the lists beside the pages where they were in this tab.
    fn scroll_sides(&self) -> Task<Message> {
        Task::batch([self.scroll_sidebar(), self.scroll_panel()])
    }

    fn scroll_sidebar(&self) -> Task<Message> {
        let (id, y) = match self.sidebar.kind {
            sidebar::Kind::Outline => (sidebar::ID, self.tab().list_of_outline()),
            sidebar::Kind::Pages => (thumbnails::ID, self.tab().thumbnails_offset),
        };
        operation::scroll_to(id, AbsoluteOffset { x: 0.0, y })
    }

    /// Brings the small picture of the current page into view when another page becomes it.
    fn show_current_page(&mut self) -> Task<Message> {
        let Some(view) = &self.tab().view else {
            return Task::none();
        };
        let page = view.current_page();
        if self.current_row == Some(page) {
            return Task::none();
        }
        let height = sidebar::list_height(&self.style(), self.sidebar_height());
        let offset = self.tab().thumbnails_offset;
        let to = self
            .thumbnail_row(view)
            .scroll_to_show(page, offset, height);
        self.current_row = Some(page);
        let Some(y) = to else {
            return Task::none();
        };
        self.tab_mut().thumbnails_offset = y;
        // The list has moved, so other pages are needed.
        self.replan();
        self.scroll_sidebar()
    }

    /// The outline of a document has been read. It is empty if the document brings none.
    fn heard_of_outline(&mut self, id: DocumentId, items: &[OutlineItem]) {
        for tab in self.of(id) {
            tab.outline = Some(Outline::new(items.to_vec()));
            tab.infer_outline();
        }
        // The user may have changed it before.
        self.show_outline(id, None);
    }

    /// The height of the entries of the outline.
    fn outline_height(&self, style: &crate::style::Style) -> f32 {
        let tab = self.tab();
        if tab.draft.is_some() {
            return crate::editor::list_height(style, self.sidebar_height());
        }
        sidebar::outline_height(style, tab.outline.as_ref(), self.sidebar_height())
    }

    /// What the sidebar says where it has no outline to show.
    pub(crate) fn outline_note(&self) -> &'static str {
        match &self.tab().index {
            Indexed::Ready(index) if !index.has_text => {
                "This paper has no outline, and no text in which its sections could be found. It may \
                 be a scan."
            }
            Indexed::Ready(_) => {
                "This paper has no outline, and its sections could not be told from the text."
            }
            // Without the thread that reads papers nothing will come.
            _ if self.indexer.is_none() => "This paper has no outline.",
            _ => "The paper is still being read. Its sections come as soon as that is done.",
        }
    }

    /// Scrolls the outline when another section begins and its row is not in view. Else it
    /// stays as the user left it.
    fn show_current_section(&mut self) -> Task<Message> {
        if !self.sees_sidebar() {
            return Task::none();
        }
        if self.sidebar.kind == sidebar::Kind::Pages {
            return self.show_current_page();
        }
        if self.tab().draft.is_some() {
            // The list is at the entry that is being changed.
            return Task::none();
        }
        let row = self.tab().current_row(self.space_above());
        if row == std::mem::replace(&mut self.current_row, row) {
            return Task::none();
        }
        let style = self.style();
        let height = self.outline_height(&style);
        let (offset, each) = (self.tab().outline_offset, sidebar::row_height(&style));
        let show = |row| sidebar::scroll_to_show(row, offset, height, each);
        let Some(y) = row.and_then(show) else {
            return Task::none();
        };
        self.tab_mut().outline_offset = y;
        operation::scroll_to(sidebar::ID, AbsoluteOffset { x: 0.0, y })
    }

    // Frames.

    /// Moves what is moving, and notes what the previous frame showed.
    fn frame(&mut self, now: Instant) -> Task<Message> {
        // The first frame of a movement has no predecessor to measure from.
        let elapsed = self.last_frame.replace(now).map(|last| now - last);
        let elapsed = elapsed.unwrap_or_default().min(Duration::from_millis(50));
        let shown = self.shown;
        let mut task = Task::none();

        self.on_both(|viewer| viewer.advance(now, elapsed));
        self.motion.advance(now);
        let scrolls = self.scroll_held_entry(elapsed);
        if !self.first_shown.1 {
            task = self.note_first_page(shown);
        } else if self.timings && (self.search_for.is_some() || self.search_timer.is_some()) {
            if self.idle || self.search_timer.is_some() {
                self.time_search();
            }
        } else if let Some(bench) = &mut self.bench {
            let action = bench.frame(now, shown);
            task = self.act(action);
        }

        self.replan();
        if !self.animating() {
            self.last_frame = None;
        }
        self.shown = self.now_showing();
        Task::batch([task, scrolls])
    }

    /// Moves what is moving on the active side.
    fn advance(&mut self, now: Instant, elapsed: Duration) {
        if let (Some(target), Some(view)) = (self.pane.glide, &mut self.tabs[self.active].view) {
            let left = target - view.y();
            let part = 1.0 - (-elapsed.as_secs_f64() / GLIDE.as_secs_f64()).exp();
            if left.abs() < 1.0 {
                view.scroll_to(target);
                self.pane.glide = None;
            } else {
                view.scroll_to(view.y() + left * part);
            }
        }
        self.advance_box(elapsed);
        let (across, down) = self.selection_speed();
        if (across, down) != (0.0, 0.0) {
            let seconds = elapsed.as_secs_f64();
            self.scroll(across * seconds, down * seconds, false);
        }
        self.tab_mut().age_mark(now);
        if self.pane.zoomed.is_some_and(|then| now > then + ZOOM_PAUSE) {
            self.pane.zoomed = None;
        }
    }

    /// Does what the measurement asks for.
    fn act(&mut self, action: Action) -> Task<Message> {
        match action {
            Action::Wait => {}
            Action::Jump { page, cold } => {
                if cold {
                    self.cache.clear();
                }
                self.go_to(page);
            }
            Action::Follow => {
                self.cache.clear();
                let here = self.tab().view.as_ref().map_or(0, View::current_page);
                let targets = self.page_links().map(|to| (to.page.abs_diff(here), to));
                if let Some((_, target)) = targets.max_by_key(|(distance, _)| *distance) {
                    self.go_to_target(Target::Page(target));
                }
            }
            Action::Back => {
                self.cache.clear();
                self.retrace(Tab::back);
            }
            Action::Select(tab) => return self.select(tab),
            Action::ScrollBy(y) => self.scroll(0.0, y, false),
            Action::ZoomBy(factor) => {
                let centre = self.centre();
                let scale = self.tab().view.as_ref().map_or(1.0, View::scale);
                self.zoom_to(scale * factor, centre);
            }
            Action::Hover(number) => self.point(self.link_to_try(number)),
            Action::Leave => self.point(None),
            Action::OpenBox(number) => {
                if let Some(link) = self.link_to_try(number) {
                    self.open_box(link);
                }
            }
            Action::CloseBox => self.in_box(InBox::Close),
            Action::Pin => return self.pin_box(),
            Action::Forget => {
                self.cache.clear();
                self.tab_mut().rest();
                if let Some(thread) = &self.thread {
                    thread.rest(self.tab().id);
                }
            }
            Action::Sweep => self.time_sweep(),
            Action::Highlight { page, place } => self.highlight_words(page, place),
            Action::Save => return self.save_for_bench(),
            Action::PrintSize => {
                let file = self.tab().path.as_ref();
                let file = file.and_then(|path| std::fs::metadata(path).ok());
                let (bytes, count) = (file.map_or(0, |file| file.len()), self.count_highlights());
                println!("   the file has {bytes} bytes and {count} highlights");
            }
            Action::OpenGraph { all } => self.open_largest_graph(all),
            Action::OpenSomething(frame) => return self.open_something(frame),
            Action::CloseGraph => drop(self.leave_large()),
            Action::MoveGraph(frame) => self.move_graph(frame),
            Action::Quit => return iced::exit(),
        }
        Task::none()
    }

    /// One link in view for each place that they lead to.
    fn links_to_try(&self) -> Vec<LinkId> {
        let mut links: Vec<(LinkId, Destination)> = Vec::new();
        for (id, _) in self.tab().links_in_view(self.prefs.inferred) {
            if let Some(whole) = self.tab().whole_link(id)
                && links.iter().all(|(_, target)| *target != whole.target)
            {
                links.push((id, whole.target));
            }
        }
        links.into_iter().map(|(id, _)| id).collect()
    }

    fn link_to_try(&self, number: usize) -> Option<LinkId> {
        let links = self.links_to_try();
        links.get(number % links.len().max(1)).copied()
    }

    /// What the cursor costs that moves over many links.
    fn time_sweep(&mut self) {
        let links = self.tab().links_in_view(self.prefs.inferred);
        let links: Vec<LinkId> = links.iter().map(|link| link.0).collect();
        let mut times = Vec::new();
        for link in links.iter().cycle().take(1000) {
            let start = Instant::now();
            self.point(Some(*link));
            self.replan();
            times.push(start.elapsed());
        }
        self.point(None);
        times.sort_unstable();
        if let (Some(median), Some(worst)) = (times.get(times.len() / 2), times.last()) {
            println!(
                "cursor_onto_a_link: median {median:.0?}, worst {worst:.0?}, {} links in view",
                links.len()
            );
        }
        let start = Instant::now();
        for _ in 0..100 {
            let tab = self.tab();
            std::hint::black_box((tab.links_in_view(self.prefs.inferred), tab.own_in_view()));
        }
        println!("references_for_a_frame: {:.1?}", start.elapsed() / 100);
        self.time_usages();
        self.time_needs();
    }

    /// Where the links in view lead to, without those that lead to the web.
    fn page_links(&self) -> impl Iterator<Item = Destination> {
        let links = self.tab().links_in_view(self.prefs.inferred).into_iter();
        links.filter_map(|(id, _)| match self.tab().link(id)?.target {
            Target::Page(destination) => Some(destination),
            Target::Web(_) => None,
        })
    }

    /// The middle of the space for pages.
    pub fn centre(&self) -> (f64, f64) {
        (
            f64::from(self.pane.bounds.width) / 2.0,
            f64::from(self.pane.bounds.height) / 2.0,
        )
    }

    /// Whether to ask for frames even if nothing else happens.
    pub fn animating(&self) -> bool {
        let moves = |pane: &Pane, tab: &Tab| {
            let popup = tab.popup.as_ref();
            let glides = popup.is_some_and(|popup| popup.glide.is_some());
            pane.zoomed.is_some() || pane.glide.is_some() || tab.is_marked() || glides
        };
        moves(&self.pane, self.tab())
            || self.motion.is_moving()
            || self
                .partner()
                .is_some_and(|partner| moves(&self.other, &self.tabs[partner]))
            || self.bench.is_some()
            || self.search_timer.is_some()
            || self.timings && self.search_for.is_some()
            || self.selection_speed() != (0.0, 0.0)
            || self.entry_speed() != 0.0
            || (self.tab().view.is_some() && !self.first_shown.1)
    }

    /// What the frame about to be drawn shows.
    fn now_showing(&self) -> Shown {
        let Some(view) = &self.tab().view else {
            return Shown {
                blank: true,
                ..Shown::default()
            };
        };
        let measured = self.bench.is_some();
        Shown {
            blank: self.pane.plan.blank,
            sharp_tiles: self.pane.plan.sharp,
            complete: self.pane.plan.missing == 0 && self.pane.plan.sharp > 0,
            idle: self.idle,
            indexed: self.tab().ready_index().is_some(),
            at_end: view.y() >= view.max_y(),
            at_start: view.y() <= 0.0,
            pages: view.pages(),
            links: if measured {
                self.page_links().count()
            } else {
                0
            },
            targets: if measured {
                self.links_to_try().len()
            } else {
                0
            },
            hover: measured && self.is_hover_sharp(),
            popup: measured && self.is_box_sharp(),
            highlights: if measured { self.count_highlights() } else { 0 },
            saving: self.is_saving(),
        }
    }

    fn note_first_page(&mut self, shown: Shown) -> Task<Message> {
        let print = |what: &str| {
            let now = SystemTime::now().duration_since(UNIX_EPOCH);
            println!("{what}_ns={}", now.unwrap_or_default().as_nanos());
        };
        if shown.sharp_tiles > 0 && !self.first_shown.0 {
            self.first_shown.0 = true;
            if self.timings {
                print("first_strip_shown");
            }
        }
        if !shown.complete {
            return Task::none();
        }
        self.first_shown.1 = true;
        if self.timings {
            print("first_page_shown");
        }
        match (self.window, &self.snapshot) {
            (Some(id), Some(_)) => window::screenshot(id).map(Message::Snapshot),
            _ => Task::none(),
        }
    }

    pub fn title(&self) -> String {
        match self.tab().path {
            Some(_) => format!("{} – {}", self.tab().name(), brand::NAME),
            None => brand::NAME.into(),
        }
    }

    pub fn theme(&self) -> Theme {
        self.style().theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let is_held = self.held.is_some() || self.editing.held.is_some();
        let held = if is_held || self.held_box.is_some() {
            event::listen_with(|event, _, _| match event {
                Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::HeldAt(position))
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        Subscription::batch([
            held,
            event::listen_with(|event, status, id| match event {
                Event::Window(event) => match event {
                    window::Event::Opened { size, .. } => Some(Message::WindowOpened(id, size)),
                    window::Event::Rescaled(factor) => Some(Message::ScaleFactor(factor)),
                    window::Event::Resized(size) => Some(Message::WindowResized(size)),
                    window::Event::CloseRequested => Some(Message::CloseWindow),
                    window::Event::FileDropped(path) => Some(Message::OpenFile(path)),
                    _ => None,
                },
                Event::Mouse(mouse::Event::ButtonPressed(button)) => match button {
                    mouse::Button::Back => Some(Message::Back),
                    mouse::Button::Forward => Some(Message::Forward),
                    button => Some(pressed(button, status)),
                },
                // Always, because a quick click is over before anything can be asked for.
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::LetGo)
                }
                Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                    Some(Message::Modifiers(modifiers))
                }
                // A text field keeps this key for itself.
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape),
                _ => None,
            }),
            keyboard::listen().map(Message::Key),
        ])
    }
}

/// What a button does besides what the part of the window under the cursor makes of it.
fn pressed(button: mouse::Button, status: event::Status) -> Message {
    match (button, status) {
        (mouse::Button::Right, event::Status::Ignored) => Message::RightBeside,
        _ => Message::Pressed(button),
    }
}

fn write_ppm(path: &Path, screenshot: &window::Screenshot) -> std::io::Result<()> {
    let size = screenshot.size;
    let mut bytes = format!("P6\n{} {}\n255\n", size.width, size.height).into_bytes();
    let pixels = screenshot.rgba.as_chunks::<4>().0;
    bytes.extend(pixels.iter().flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use frakreader_model::{Char, FileStamp, Link, PageText, Point, Rect};
    use iced::{Rectangle, Size};

    use crate::inferred::Allowed;
    use frakreader_pdf::Error;
    use frakreader_store::FileHash;

    use crate::search::Status;

    use super::*;

    const A4: PageSize = PageSize {
        width: 595.0,
        height: 842.0,
    };

    fn options() -> Options {
        Options {
            files: Vec::new(),
            page: None,
            overrides: Overrides::default(),
            sidebar: None,
            data: None,
            zoom: None,
            search: None,
            graph: None,
            split: false,
            cache_bytes: CACHE_BYTES,
            snapshot: None,
            timings: false,
            bench: None,
            window: None,
            title_bar: false,
        }
    }

    /// A viewer with an open document but no render thread.
    pub(super) fn viewer(page: usize, zoom: Option<f64>) -> Viewer {
        let options = options();
        let (mut viewer, _) = Viewer::new(&options);
        viewer.first_shown = (true, true);
        // One that answers everything with an error, so that no test needs PDFium.
        let thread = RenderThread::start(|| Err::<Pdfium, _>(Error::Password), || ());
        viewer.thread = Some(thread.expect("the thread starts"));
        viewer.tab_mut().start = Some(Start::Page {
            page,
            scale: zoom.map(|zoom| zoom * ACTUAL_SIZE),
        });
        send(&mut viewer, Message::OpenFile("/papers/a.pdf".into()));
        open(&mut viewer, 1);
        send(
            &mut viewer,
            Message::Bounds(PixelSize {
                width: 986,
                height: 1000,
            }),
        );
        viewer
    }

    /// Pretends that the render thread has opened the document of a tab.
    pub(super) fn open(viewer: &mut Viewer, id: u64) {
        let opened = Opened {
            pages: 30,
            first_page: A4,
            file: Some(FileStamp {
                bytes: id,
                modified: 0,
            }),
            writable: Default::default(),
        };
        send(viewer, Message::Opened(DocumentId(id), Ok(opened)));
        send(viewer, Message::Sizes(DocumentId(id), 0, Ok(vec![A4; 30])));
    }

    fn link_id(index: usize) -> LinkId {
        LinkId {
            document: DocumentId(1),
            origin: crate::page::Origin::Document,
            page: 3,
            index,
        }
    }

    pub(super) fn send(viewer: &mut Viewer, message: Message) {
        let _ = viewer.update(message);
    }

    fn page(viewer: &Viewer) -> usize {
        viewer.tab().view.as_ref().unwrap().current_page()
    }

    fn y(viewer: &Viewer) -> f64 {
        viewer.tab().view.as_ref().unwrap().y()
    }

    #[test]
    fn the_start_page_is_kept_when_the_window_gets_its_size_after_the_document() {
        assert_eq!(page(&viewer(12, None)), 12);
        let zoomed = viewer(12, Some(2.0));
        assert_eq!(page(&zoomed), 12);
        assert_eq!(
            zoomed.tab().view.as_ref().unwrap().scale(),
            2.0 * ACTUAL_SIZE
        );
    }

    #[test]
    fn a_smooth_scroll_arrives_and_then_stops_asking_for_frames() {
        let mut viewer = viewer(0, None);
        let notch = Message::Scroll {
            x: 0.0,
            y: 60.0,
            smooth: true,
        };
        send(&mut viewer, notch.clone());
        send(&mut viewer, notch);
        assert_eq!(y(&viewer), 0.0, "it starts with the next frame");
        let start = Instant::now();
        let mut frames = 0;
        let mut before = 0.0;
        while viewer.animating() {
            frames += 1;
            send(
                &mut viewer,
                Message::Frame(start + Duration::from_millis(16 * frames)),
            );
            assert!(y(&viewer) >= before && y(&viewer) <= 120.0);
            before = y(&viewer);
            assert!(frames < 100, "it never arrives");
        }
        assert_eq!(y(&viewer), 120.0, "both notches count");
    }

    #[test]
    fn a_jump_or_drag_cancels_a_smooth_scroll() {
        let moves: [fn(&mut Viewer); 2] = [
            |viewer| viewer.go_to(7),
            |viewer| send(viewer, Message::ScrollTo(5000.0)),
        ];
        for move_away in moves {
            let mut viewer = viewer(0, None);
            let scroll = Message::Scroll {
                x: 0.0,
                y: 900.0,
                smooth: true,
            };
            send(&mut viewer, scroll);
            move_away(&mut viewer);
            assert!(!viewer.animating());
        }
    }

    #[test]
    fn a_zoom_settles_and_then_stops_asking_for_frames() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::ZoomBy(1.15, (0.0, 0.0)));
        assert!(viewer.animating());
        send(&mut viewer, Message::Frame(Instant::now()));
        assert!(viewer.animating(), "it may go on");
        send(&mut viewer, Message::Frame(Instant::now() + 2 * ZOOM_PAUSE));
        assert!(!viewer.animating());
    }

    fn link(target: Target) -> Link {
        let bounds = Rect {
            left: 100.0,
            top: 100.0,
            right: 120.0,
            bottom: 110.0,
        };
        Link { bounds, target }
    }

    #[test]
    fn a_link_leads_to_its_target_which_is_marked_for_a_moment() {
        let mut viewer = viewer(3, None);
        let target = Target::Page(Destination {
            page: 20,
            point: Some(Point { x: 70.0, y: 400.0 }),
            zoom: Some(4.0),
        });
        viewer.tab_mut().set_links(3, vec![link(target)]);
        assert_eq!(viewer.tab().links_in_view(Allowed::ALL).len(), 1);
        let scale = viewer.tab().view.as_ref().unwrap().scale();
        send(&mut viewer, Message::Follow(link_id(0)));
        let view = viewer.tab().view.as_ref().unwrap();
        assert_eq!(view.scale(), scale, "whatever the link asks for");
        // The text there starts a little lower, and is not as wide as others.
        assert!(viewer.tab().mark(None).is_none(), "it is not known yet");
        assert_eq!(viewer.tab().page_to_mark(), Some(20));
        viewer.tab_mut().set_text(20, word_at(71.0, 406.0));
        let (place, strength) = viewer.tab().mark(None).expect("the target is marked");
        let points = |pixels: f64| pixels / scale;
        assert!((points(place.width) - 34.0).abs() < 0.1, "{place:?}");
        assert!((points(place.height) - 13.0).abs() < 0.1, "{place:?}");
        let above = SPACE_ABOVE + 4.5 * scale;
        assert!((place.top - above).abs() <= 1.0, "{place:?}");
        assert_eq!(strength, 1.0);
        let start = Instant::now();
        send(&mut viewer, Message::Frame(start));
        assert!(viewer.animating());
        send(&mut viewer, Message::Frame(start + Duration::from_secs(5)));
        assert!(!viewer.animating() && viewer.tab().mark(None).is_none());
        // A link that is no longer there.
        send(&mut viewer, Message::Follow(link_id(9)));
        assert_eq!(page(&viewer), 20);
    }

    /// A word of six letters, 30 wide and 10 high.
    fn word_at(left: f32, top: f32) -> TextLayer {
        let letter = |(i, value)| Char {
            value,
            font: 0,
            size: 10.0,
            bounds: Rect {
                left: left + 5.0 * i as f32,
                top,
                right: left + 5.0 * (i + 1) as f32,
                bottom: top + 10.0,
            },
        };
        TextLayer::new(PageText {
            squares: Vec::new(),
            fonts: vec!["CMBX10".into()],
            chars: "Lemma2".chars().enumerate().map(letter).collect(),
        })
    }

    #[test]
    fn text_that_comes_too_late_or_is_missing_marks_nothing() {
        let mut viewer = viewer(3, None);
        let target = Destination {
            page: 20,
            point: Some(Point { x: 70.0, y: 400.0 }),
            zoom: None,
        };
        viewer.go_to_target(Target::Page(target));
        viewer.tab_mut().set_text(19, word_at(71.0, 406.0));
        assert!(viewer.tab().mark(None).is_none(), "another page");
        viewer.tab_mut().set_text(20, TextLayer::default());
        assert!(viewer.tab().mark(None).is_none(), "a scan");
        assert_eq!(viewer.tab().page_to_mark(), None, "not asked for again");
        viewer.go_to_target(Target::Page(target));
        send(&mut viewer, Message::Back);
        viewer.tab_mut().set_text(20, word_at(71.0, 406.0));
        assert!(viewer.tab().mark(None).is_none(), "gone back");
    }

    /// Three pages with text, on the first of which the button goes down.
    fn with_text() -> Viewer {
        let mut viewer = viewer(3, None);
        for page in 3..6 {
            let text = selection::tests::page(&["some words here", "and more below"]);
            viewer.tab_mut().set_text(page, TextLayer::new(text));
        }
        viewer
    }

    /// Where a letter of that text is in the window.
    fn letter(viewer: &Viewer, page: usize, column: f32, row: f32) -> (f64, f64) {
        let (left, top) = (50.0 + 5.0 * column, 100.0 + 12.0 * row);
        let part = Rect {
            left,
            top,
            right: left + 5.0,
            bottom: top + 9.0,
        };
        let view = viewer.tab().view.as_ref().unwrap();
        let place = view.place_of(page, &part).expect("it is in view");
        (place.left + 0.2, place.top + place.height / 2.0)
    }

    fn selected(viewer: &Viewer) -> String {
        let Some(selection) = viewer.tab().selection else {
            return "nothing".into();
        };
        let mut copying = Copying::new(selection, false);
        for page in selection.pages() {
            copying.add(page, viewer.tab().text(page).expect("it is known"));
        }
        copying.finish().unwrap()
    }

    fn select_from(at: (f64, f64), clicks: u8, extend: bool) -> Message {
        Message::SelectFrom { at, clicks, extend }
    }

    /// Every way to lay out the pages, reached with the keys.
    fn laid_out(viewer: &mut Viewer, turns: usize, spread: &str) {
        for _ in 0..turns {
            let key = keyboard::Key::Character("r".into());
            press_key(viewer, key, keyboard::Modifiers::CTRL);
        }
        if !spread.is_empty() {
            let key = keyboard::Key::Character(spread.into());
            press_key(viewer, key, keyboard::Modifiers::empty());
        }
    }

    #[test]
    fn links_marks_selection_and_search_work_in_every_layout() {
        for turns in 0..4 {
            for spread in ["", "2", "3"] {
                let mut viewer = with_text();
                laid_out(&mut viewer, turns, spread);
                let case = format!("{turns} turns, {spread:?}");
                // Selecting.
                let view = viewer.tab_mut().view.as_mut().unwrap();
                view.go_to_point(4, Some(Point { x: 60.0, y: 110.0 }), 300.0);
                let start = letter(&viewer, 4, 5.0, 0.0);
                let part = |viewer: &Viewer, column: f32| {
                    let left = 50.0 + 5.0 * column;
                    let part = Rect {
                        left,
                        top: 100.0,
                        right: left + 5.0,
                        bottom: 109.0,
                    };
                    let place = viewer
                        .tab()
                        .view
                        .as_ref()
                        .unwrap()
                        .place_of(4, &part)
                        .unwrap();
                    (
                        place.left + place.width / 2.0,
                        place.top + place.height / 2.0,
                    )
                };
                let (from, to) = (part(&viewer, 6.0), part(&viewer, 8.0));
                assert!((start.0 - from.0).abs() < 100.0);
                send(&mut viewer, select_from(from, 2, false));
                send(&mut viewer, Message::SelectTo(to));
                send(&mut viewer, Message::SelectEnd);
                assert_eq!(selected(&viewer), "words", "{case}");
                let marked = viewer.tab().selection_in_view()[0];
                assert!(marked.contains(to.0, to.1), "{case}");
                // Searching, from the same place on. The page before has a match as well.
                let page = viewer.tab().view.as_ref().unwrap().at_the_top().0;
                if !(3..6).contains(&page) {
                    viewer.tab_mut().set_text(page, TextLayer::default());
                }
                send(&mut viewer, Message::OpenSearch);
                send(&mut viewer, Message::SearchInput("words".into()));
                let others = (0..30).filter(|page| !(3..6).contains(page));
                let others = others.map(|page| (page, String::new())).collect();
                send(
                    &mut viewer,
                    Message::SearchTexts(DocumentId(1), Vec::new(), others),
                );
                assert!(
                    matches!(found(&viewer), Status::Found(Some(_), _)),
                    "{case}"
                );
                let current = viewer
                    .tab()
                    .matches_in_view()
                    .into_iter()
                    .find(|(_, now)| *now);
                let (place, _) = current.unwrap_or_else(|| panic!("{case}"));
                assert!(place.width.max(place.height) > 2.0 * place.width.min(place.height));
                // Following a link, which marks the line, and going back.
                let before = viewer.tab().spot().unwrap();
                let target = Target::Page(Destination {
                    page: 5,
                    point: Some(Point { x: 48.0, y: 98.0 }),
                    zoom: None,
                });
                viewer.go_to_target(target);
                read(&mut viewer, 5, &["some words here"]);
                let (place, _) = viewer.tab().mark(None).unwrap_or_else(|| panic!("{case}"));
                assert!(place.left > -10.0 && place.left < 986.0, "{case}");
                send(&mut viewer, Message::Back);
                let after = viewer.tab().spot().unwrap();
                assert_eq!((before.page, before.y), (after.page, after.y), "{case}");
            }
        }
    }

    #[test]
    fn the_layout_is_saved_for_each_paper() {
        let mut viewer = three_tabs();
        laid_out(&mut viewer, 3, "3");
        send(&mut viewer, Message::PageInput("12".into()));
        send(&mut viewer, Message::PageEntered);
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!(
            viewer.tab().view.as_ref().unwrap().arrangement(),
            Arrangement::default()
        );
        send(&mut viewer, Message::SelectTab(2));
        let before = viewer.tab().spot().unwrap();
        assert_eq!(before.arrangement.turn, Turn::new(3));
        assert_eq!(before.arrangement.spread, Spread::PairsAfterFirst);
        let mut after = restarted(&viewer.state(), &[], None);
        open_active(&mut after);
        assert_eq!(after.tab().spot(), Some(before));
        // The same key puts them below each other again.
        laid_out(&mut after, 1, "3");
        assert_eq!(
            after.tab().spot().unwrap().arrangement,
            Arrangement::default()
        );
    }

    #[test]
    fn text_is_selected_with_the_mouse() {
        let mut viewer = with_text();
        let (start, end) = (letter(&viewer, 3, 5.0, 0.0), letter(&viewer, 3, 3.0, 1.0));
        send(&mut viewer, select_from(start, 1, false));
        assert_eq!(selected(&viewer), "");
        send(&mut viewer, Message::SelectTo(end));
        assert_eq!(selected(&viewer), "words here and");
        assert_eq!(viewer.tab().selection_in_view().len(), 2, "shown at once");
        send(&mut viewer, Message::SelectEnd);
        assert!(!viewer.animating());
        // Shift moves the end.
        let further = letter(&viewer, 3, 8.0, 1.0);
        send(&mut viewer, select_from(further, 1, true));
        send(&mut viewer, Message::SelectEnd);
        assert_eq!(selected(&viewer), "words here and more");
        send(&mut viewer, select_from(end, 2, false));
        send(&mut viewer, Message::SelectEnd);
        assert_eq!(selected(&viewer), "and");
        send(&mut viewer, select_from(end, 3, false));
        send(&mut viewer, Message::SelectEnd);
        assert_eq!(selected(&viewer), "and more below");
        // Escape closes what is open first.
        send(&mut viewer, Message::ToggleReadingMenu);
        send(&mut viewer, Message::Escape);
        assert_eq!(selected(&viewer), "and more below");
        send(&mut viewer, Message::Escape);
        assert_eq!(selected(&viewer), "nothing");
    }

    #[test]
    fn the_page_scrolls_while_the_cursor_is_held_at_the_edge() {
        let mut viewer = with_text();
        let start = letter(&viewer, 3, 5.0, 0.0);
        send(&mut viewer, select_from(start, 1, false));
        send(&mut viewer, Message::SelectTo((start.0, 1010.0)));
        assert!(viewer.animating());
        let (before, now) = (y(&viewer), Instant::now());
        for frame in 0..160 {
            send(
                &mut viewer,
                Message::Frame(now + Duration::from_millis(16 * frame)),
            );
        }
        assert!(y(&viewer) > before + 1000.0, "it moves without the cursor");
        let selection = viewer.tab().selection.unwrap();
        assert!(selection.pages().end() > &3, "{selection:?}");
        send(&mut viewer, Message::SelectEnd);
        assert!(!viewer.animating());
        // A click near the edge is no reason to scroll.
        send(&mut viewer, select_from((500.0, 999.0), 1, false));
        assert!(!viewer.animating());
        send(&mut viewer, Message::SelectEnd);
        // Nor is there anything to scroll at the end.
        press(&mut viewer, Named::End, keyboard::Modifiers::empty());
        send(&mut viewer, select_from((500.0, 500.0), 1, false));
        send(&mut viewer, Message::SelectTo((500.0, 999.0)));
        assert!(!viewer.animating());
    }

    #[test]
    fn text_that_comes_late_is_selected_as_soon_as_it_is_there() {
        let mut viewer = with_text();
        viewer.tab_mut().rest();
        let text = || TextLayer::new(selection::tests::page(&["some words here"]));
        let (start, end) = (letter(&viewer, 3, 5.0, 0.0), letter(&viewer, 3, 10.0, 0.0));
        send(&mut viewer, select_from(start, 1, false));
        assert_eq!(
            selected(&viewer),
            "nothing",
            "a click on a page not read yet"
        );
        send(&mut viewer, Message::SelectEnd);
        viewer.tab_mut().set_text(3, text());
        send(&mut viewer, select_from(start, 1, false));
        viewer.tab_mut().rest();
        send(&mut viewer, Message::SelectTo(end));
        viewer.tab_mut().set_text(3, text());
        send(&mut viewer, Message::Frame(Instant::now()));
        assert_eq!(selected(&viewer), "words");
    }

    /// Gives a page a text and lets the viewer go on.
    fn read(viewer: &mut Viewer, page: usize, lines: &[&str]) {
        let text = TextLayer::new(selection::tests::page(lines));
        viewer.tab_mut().set_text(page, text);
        viewer.replan();
    }

    fn found(viewer: &Viewer) -> Status {
        viewer.tab().search.as_ref().expect("it is open").status()
    }

    /// Looks for "word" in 30 pages, which has it on pages 3, 12 and 25.
    fn searched() -> Viewer {
        let mut viewer = viewer(3, None);
        send(&mut viewer, Message::OpenSearch);
        send(&mut viewer, Message::SearchInput("word".into()));
        assert_eq!(found(&viewer), Status::Reading);
        let texts = (0..30).map(|page| {
            let has_one = [3, 12, 25].contains(&page);
            (page, if has_one { "a word" } else { "none" }.to_owned())
        });
        let texts = Message::SearchTexts(DocumentId(1), Vec::new(), texts.collect());
        send(&mut viewer, texts);
        viewer
    }

    #[test]
    fn the_first_match_can_be_undone_and_the_others_do_not_fill_the_history() {
        let mut viewer = searched();
        let start = y(&viewer);
        assert_eq!(found(&viewer), Status::Found(Some(1), 3));
        assert_eq!(
            viewer.tab().page_to_show(),
            Some(3),
            "its place is not known yet"
        );
        read(&mut viewer, 3, &["a word"]);
        assert_eq!(y(&viewer), start, "it is in view");
        assert_eq!(viewer.tab().matches_in_view().len(), 1);
        send(&mut viewer, Message::SearchEntered);
        assert_eq!(viewer.tab().page_to_show(), Some(12));
        read(&mut viewer, 12, &["a word"]);
        assert_eq!(page(&viewer), 12);
        press(&mut viewer, Named::F3, keyboard::Modifiers::empty());
        read(&mut viewer, 25, &["a word"]);
        assert_eq!(page(&viewer), 25);
        let [(place, true)] = viewer.tab().matches_in_view()[..] else {
            panic!("the current one is in view");
        };
        assert!((200.0..500.0).contains(&place.top), "{place:?}");
        press(&mut viewer, Named::F3, keyboard::Modifiers::SHIFT);
        read(&mut viewer, 12, &["a word"]);
        assert_eq!(
            (page(&viewer), found(&viewer)),
            (12, Status::Found(Some(2), 3))
        );
        send(&mut viewer, Message::Back);
        assert_eq!(y(&viewer), start, "one step for all of them");
        assert!(!viewer.tab().history.can_go_back());
        // From here it is a new jump.
        send(&mut viewer, Message::SearchNext(true));
        read(&mut viewer, 25, &["a word"]);
        assert_eq!(page(&viewer), 25);
        assert!(viewer.tab().history.can_go_back());
    }

    #[test]
    fn typing_more_begins_again_where_the_search_was_opened() {
        let mut viewer = viewer(3, None);
        read(&mut viewer, 3, &["above", "a walk", "a word"]);
        // The first line is out of view.
        let line = letter(&viewer, 3, 0.0, 1.0).1;
        let below = y(&viewer) + line - 10.0;
        send(&mut viewer, Message::ScrollTo(below));
        let start = y(&viewer);
        send(&mut viewer, Message::OpenSearch);
        for (typed, first) in [("a", 1), ("a w", 0), ("a wo", 0), ("a", 1)] {
            send(&mut viewer, Message::SearchInput(typed.into()));
            let current = viewer.tab().search.as_ref().unwrap().current();
            assert_eq!(current.map(|m| m.number), Some(first), "{typed}");
            assert_eq!(y(&viewer), start);
        }
    }

    #[test]
    fn a_search_belongs_to_its_tab() {
        let mut viewer = searched();
        send(&mut viewer, Message::OpenFile("/papers/b.pdf".into()));
        open(&mut viewer, 2);
        assert!(viewer.tab().search.is_none());
        send(&mut viewer, Message::OpenSearch);
        // An answer for the other document.
        let late = vec![(0, "word word".to_owned())];
        send(&mut viewer, Message::SearchInput("word".into()));
        send(
            &mut viewer,
            Message::SearchTexts(DocumentId(1), vec![0], late),
        );
        assert_eq!(found(&viewer), Status::Reading);
        assert!(viewer.tab().matches_in_view().is_empty());
        send(&mut viewer, Message::Escape);
        assert!(viewer.tab().search.is_none());
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!(found(&viewer), Status::Found(Some(1), 3));
        send(&mut viewer, Message::CloseTab(0));
        send(
            &mut viewer,
            Message::SearchTexts(DocumentId(1), vec![0], Vec::new()),
        );
        assert!(viewer.tab().search.is_none());
    }

    #[test]
    fn pages_that_cannot_be_read_do_not_keep_a_search_going() {
        let mut viewer = viewer(3, None);
        send(&mut viewer, Message::OpenSearch);
        send(&mut viewer, Message::SearchInput("word".into()));
        assert_eq!(viewer.reading_for, [DocumentId(1)]);
        let all: Vec<usize> = (0..30).collect();
        send(
            &mut viewer,
            Message::SearchTexts(DocumentId(1), all, Vec::new()),
        );
        assert_eq!((found(&viewer), viewer.reading_for), (Status::Scan, vec![]));
    }

    #[test]
    fn a_long_selection_is_copied_once_its_pages_are_read() {
        let mut viewer = with_text();
        let start = letter(&viewer, 3, 5.0, 0.0);
        send(&mut viewer, select_from(start, 1, false));
        send(&mut viewer, Message::SelectEnd);
        send(&mut viewer, Message::ScrollTo(0.0));
        let view = viewer.tab_mut().view.as_mut().unwrap();
        view.go_to(12);
        let text = selection::tests::page(&["the end"]);
        viewer.tab_mut().set_text(12, TextLayer::new(text));
        let end = letter(&viewer, 12, 3.0, 0.0);
        send(&mut viewer, select_from(end, 1, true));
        send(&mut viewer, Message::SelectEnd);
        send(&mut viewer, Message::Copy);
        let copying = viewer.pane.copying.as_ref().expect("it waits");
        assert!(!copying.primary);
        assert_eq!(
            copying.missing().collect::<Vec<_>>(),
            (3..12).collect::<Vec<_>>()
        );
        // Another tab has nothing to do with it.
        send(&mut viewer, Message::OpenFile("/papers/b.pdf".into()));
        assert!(viewer.pane.copying.is_none());
    }

    pub(super) fn press(viewer: &mut Viewer, named: Named, modifiers: keyboard::Modifiers) {
        press_key(viewer, keyboard::Key::Named(named), modifiers);
    }

    pub(super) fn press_key(
        viewer: &mut Viewer,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) {
        let event = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Home),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        };
        send(viewer, Message::Key(event));
    }

    /// Links, the page field, Home and End can be undone. Scrolling, zooming and stepping
    /// to the next page cannot, but the place they lead to is the one to come back to.
    #[test]
    fn jumps_can_be_undone_and_scrolling_cannot() {
        let none = keyboard::Modifiers::empty();
        let mut viewer = viewer(3, None);
        let target = Destination {
            page: 20,
            point: Some(Point { x: 70.0, y: 400.0 }),
            zoom: None,
        };
        viewer
            .tab_mut()
            .set_links(3, vec![link(Target::Page(target))]);
        let steps: [&dyn Fn(&mut Viewer); 4] = [
            &|viewer| send(viewer, Message::Follow(link_id(0))),
            &|viewer| {
                send(viewer, Message::PageInput("9".into()));
                send(viewer, Message::PageEntered);
            },
            &|viewer| press(viewer, Named::End, none),
            &|viewer| press(viewer, Named::Home, none),
        ];
        let exactly = |viewer: &Viewer| {
            let view = viewer.tab().view.as_ref().unwrap();
            (view.x(), view.y(), view.scale())
        };
        let mut left = Vec::new();
        for step in steps {
            let scroll = Message::Scroll {
                x: 0.0,
                y: 31.7,
                smooth: false,
            };
            send(&mut viewer, scroll);
            send(&mut viewer, Message::ZoomBy(1.01, (300.0, 200.0)));
            press(&mut viewer, Named::ArrowRight, none);
            press(&mut viewer, Named::ArrowLeft, none);
            send(
                &mut viewer,
                Message::Scroll {
                    x: 0.0,
                    y: -11.3,
                    smooth: false,
                },
            );
            left.push(exactly(&viewer));
            step(&mut viewer);
        }
        // Home at the top leads nowhere, so there is nothing to undo.
        press(&mut viewer, Named::Home, none);
        for (x, y, scale) in left.into_iter().rev() {
            press(&mut viewer, Named::ArrowLeft, keyboard::Modifiers::ALT);
            let now = exactly(&viewer);
            assert!((now.0 - x).abs() < 1e-6 && (now.1 - y).abs() < 1e-6);
            assert_eq!(now.2, scale);
        }
        assert!(!viewer.tab().history.can_go_back());
        for _ in 0..4 {
            send(&mut viewer, Message::Forward);
        }
        assert_eq!(y(&viewer), 0.0);
    }

    #[test]
    fn a_section_is_a_jump_and_becomes_the_current_one() {
        let mut viewer = viewer(3, None);
        press(&mut viewer, Named::F9, keyboard::Modifiers::empty());
        assert!(viewer.sidebar.shown);
        let item = |page, y| OutlineItem {
            title: "A section".into(),
            level: 0,
            target: Some(Target::Page(Destination {
                page,
                point: Some(Point { x: 70.0, y }),
                zoom: None,
            })),
        };
        // The last one is too close to the end to be brought to the top.
        let items = vec![item(0, 0.0), item(10, 300.0), item(29, 700.0)];
        viewer.tab_mut().outline = Some(Outline::new(items));
        let row = |viewer: &Viewer| viewer.tab().current_row(viewer.space_above());
        assert_eq!(row(&viewer), Some(0));
        for item in [1, 2] {
            send(&mut viewer, Message::GoToSection(item));
            assert_eq!(row(&viewer), Some(item));
        }
        send(&mut viewer, Message::Back);
        assert_eq!((page(&viewer), row(&viewer)), (10, Some(1)));
        send(&mut viewer, Message::GoToSection(77));
        assert_eq!(page(&viewer), 10);
    }

    #[test]
    fn small_pages_follow_the_reader_and_lead_to_their_page() {
        let mut viewer = viewer(3, None);
        press(&mut viewer, Named::F9, keyboard::Modifiers::SHIFT);
        assert!(viewer.sidebar.shown && viewer.sidebar.kind == sidebar::Kind::Pages);
        let shown = viewer.thumbnails_in_view();
        assert!(shown.contains(&3) && shown.len() < 7, "{shown:?}");
        send(&mut viewer, Message::GoToPage(20));
        assert_eq!(page(&viewer), 20);
        let shown = viewer.thumbnails_in_view();
        assert!(shown.contains(&20), "the list has moved, {shown:?}");
        // They are asked for after what is in view and before all others.
        let small = &viewer.pane.plan.wanted[viewer.pane.plan.urgent..viewer.pane.plan.beside];
        assert!(small.iter().all(|tile| shown.contains(&tile.page)));
        assert!(small.len() >= shown.len() - 2, "{small:?}");
        // The reader looks for another page in the list, which then stays there.
        let offset = Message::SidebarScrolled(sidebar::Kind::Pages, 0.0);
        send(&mut viewer, offset);
        let near = y(&viewer) + 1.0;
        send(&mut viewer, Message::ScrollTo(near));
        assert_eq!(viewer.thumbnails_in_view().start, 0);
        send(&mut viewer, Message::Back);
        assert_eq!(page(&viewer), 3, "it was a jump");
        laid_out(&mut viewer, 1, "");
        assert!(
            viewer.thumbnails_in_view().contains(&3),
            "also once it is turned"
        );
        let state = viewer.state();
        assert_eq!(
            restarted(&state, &[], None).sidebar.kind,
            sidebar::Kind::Pages
        );
        press(&mut viewer, Named::F9, keyboard::Modifiers::empty());
        assert_eq!(viewer.thumbnails_in_view(), 0..0);
    }

    #[test]
    fn the_page_field_goes_to_a_page_and_ignores_nonsense() {
        let mut viewer = viewer(3, None);
        for (typed, expected) in [("9", 8), (" 1 ", 0), ("999", 29), ("x", 29), ("", 29)] {
            send(&mut viewer, Message::PageInput(typed.into()));
            send(&mut viewer, Message::PageEntered);
            assert_eq!(page(&viewer), expected, "{typed:?}");
            assert_eq!(viewer.page_input, None);
        }
    }

    fn names(viewer: &Viewer) -> Vec<String> {
        viewer.tabs.iter().map(|tab| tab.name().into()).collect()
    }

    /// Three tabs, all open, the last one active. Their documents are 1, 2 and 3.
    fn three_tabs() -> Viewer {
        let mut viewer = viewer(3, None);
        for (id, path) in [(2, "/papers/b.pdf"), (3, "/papers/c.pdf")] {
            send(&mut viewer, Message::OpenFile(path.into()));
            open(&mut viewer, id);
        }
        assert_eq!((names(&viewer).concat(), viewer.active), ("abc".into(), 2));
        viewer
    }

    // Two tabs seen together.

    pub(super) fn to_other_side(viewer: &mut Viewer) {
        let _ = viewer.switch_side();
        send(viewer, Message::PreviewDue);
    }

    pub(super) fn on(viewer: &mut Viewer, side: Side, message: Message) {
        send(viewer, Message::On(side, Box::new(message)));
    }

    fn scroll(y: f64) -> Message {
        Message::Scroll {
            x: 0.0,
            y,
            smooth: false,
        }
    }

    fn ys(viewer: &Viewer) -> Vec<f64> {
        let views = viewer.tabs.iter().map(|tab| tab.view.as_ref().unwrap());
        views.map(View::y).collect()
    }

    fn widths(viewer: &Viewer) -> Vec<u32> {
        let views = viewer.tabs.iter().map(|tab| tab.view.as_ref().unwrap());
        views.map(|view| view.window().width).collect()
    }

    /// `b` and `c`, with the keyboard in `c`.
    pub(super) fn split() -> Viewer {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::SplitWithTab);
        assert_eq!(viewer.split().unwrap().0, 1, "the one before the last");
        assert_eq!((viewer.active, viewer.partner()), (2, Some(1)));
        viewer
    }

    #[test]
    fn two_tabs_share_the_window_and_only_one_has_the_keyboard() {
        let mut viewer = split();
        assert_eq!(
            widths(&viewer)[1..],
            [482, 482],
            "986 + 14 - 9, halved, - 14"
        );
        // The wheel moves what is under the cursor, and leaves the keyboard where it is.
        on(&mut viewer, Side::First, scroll(500.0));
        assert_eq!(
            (ys(&viewer)[1..].to_vec(), viewer.active),
            (vec![500.0, 0.0], 2)
        );
        on(&mut viewer, Side::Second, scroll(300.0));
        assert_eq!(
            (ys(&viewer)[1..].to_vec(), viewer.active),
            (vec![500.0, 300.0], 2)
        );
        // Keys go to one side.
        let none = keyboard::Modifiers::empty();
        press(&mut viewer, Named::Home, none);
        assert_eq!(ys(&viewer)[1..], [500.0, 0.0]);
        press(&mut viewer, Named::F6, keyboard::Modifiers::SHIFT);
        assert_eq!(viewer.active, 1);
        press(&mut viewer, Named::Home, none);
        press(&mut viewer, Named::F6, none);
        assert_eq!(
            (ys(&viewer)[1..].to_vec(), viewer.active),
            (vec![0.0, 0.0], 2)
        );
        // A click takes the keyboard along, and so does a click on the tab.
        on(
            &mut viewer,
            Side::First,
            select_from((50.0, 50.0), 1, false),
        );
        assert_eq!(viewer.active, 1);
        send(&mut viewer, Message::SelectTab(2));
        assert_eq!((viewer.active, viewer.partner()), (2, Some(1)));
        // Another tab has the window for itself, and leaves the two joined.
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!((viewer.split(), viewer.pane.bounds.width), (None, 986));
        send(&mut viewer, Message::SelectTab(1));
        assert_eq!((viewer.active, viewer.partner()), (1, Some(2)));
    }

    #[test]
    fn both_sides_move_smoothly_at_once() {
        let mut viewer = split();
        let smooth = |y| Message::Scroll {
            x: 0.0,
            y,
            smooth: true,
        };
        on(&mut viewer, Side::First, smooth(400.0));
        on(&mut viewer, Side::Second, smooth(200.0));
        let mut now = Instant::now();
        for _ in 0..200 {
            now += Duration::from_millis(10);
            on(&mut viewer, Side::Second, Message::Frame(now));
        }
        assert_eq!(ys(&viewer)[1..], [400.0, 200.0]);
        assert!(viewer.pane.glide.is_none() && viewer.other.glide.is_none());
    }

    #[test]
    fn the_sides_can_be_resized_turned_and_taken_apart() {
        let mut viewer = split();
        send(&mut viewer, Message::ResizeSplit(0.99));
        assert_eq!(viewer.split().unwrap().1.share(), 0.85);
        send(&mut viewer, Message::ResizeSplit(0.5));
        // The layout reports the sizes that it has given them. The window is wider now.
        let wide = |width| PixelSize { width, height: 997 };
        on(&mut viewer, Side::First, Message::Bounds(wide(584)));
        on(&mut viewer, Side::Second, Message::Bounds(wide(584)));
        assert_eq!(viewer.single.width, 1191);
        send(&mut viewer, Message::SplitBelow);
        let bounds = [viewer.other.bounds, viewer.pane.bounds];
        assert_eq!(bounds.map(|side| side.width), [1191, 1191]);
        assert!(bounds[0].height.abs_diff(492) < 2, "{bounds:?}");
        send(&mut viewer, Message::SplitTwice);
        assert_eq!((viewer.split(), viewer.active), (None, 2));
        assert_eq!(viewer.pane.bounds.width, 1191);
        // The next two are joined in the same way.
        send(&mut viewer, Message::SplitWithTab);
        assert!(viewer.split().unwrap().1.below);
    }

    #[test]
    fn a_paper_shown_twice_is_opened_once_and_closed_with_its_last_tab() {
        let mut viewer = viewer(3, None);
        send(&mut viewer, scroll(77.0));
        send(&mut viewer, Message::SplitTwice);
        assert_eq!(names(&viewer).concat(), "aa");
        assert_eq!(viewer.tabs[0].id, viewer.tabs[1].id);
        assert_eq!(
            (viewer.active, viewer.tabs[1].load.clone()),
            (0, Load::Open)
        );
        assert_eq!(page(&viewer), 3);
        let places: Vec<_> = viewer.tabs.iter().map(|tab| tab.spot().unwrap()).collect();
        assert_eq!(places[0], places[1], "both begin at the same place");
        // Each has its own place, layout and search from now on.
        on(&mut viewer, Side::Second, Message::GoToPage(20));
        send(&mut viewer, Message::Spread(Spread::Pairs));
        send(&mut viewer, Message::OpenSearch);
        let of = |viewer: &Viewer, tab: usize| viewer.tabs[tab].spot().unwrap();
        assert_eq!((of(&viewer, 0), viewer.active), (places[0], 1));
        assert_eq!(of(&viewer, 1).arrangement.spread, Spread::Pairs);
        assert!(viewer.tabs[0].search.is_none());
        // What is read of the document is for both.
        send(&mut viewer, Message::CloseTab(0));
        assert_eq!((viewer.tabs.len(), viewer.active), (1, 0));
        assert_eq!((viewer.split(), viewer.pane.bounds.width), (None, 986));
        assert_eq!(viewer.tab().load, Load::Open, "it is still needed");
        assert_eq!(page(&viewer), 20);
    }

    #[test]
    fn closing_one_side_gives_the_window_to_the_other() {
        // With and without the keyboard.
        for close in [1, 2] {
            let mut viewer = split();
            send(&mut viewer, Message::CloseTab(close));
            let left = if close == 1 { "ac" } else { "ab" };
            assert_eq!((names(&viewer).concat(), viewer.active), (left.into(), 1));
            assert_eq!((viewer.split(), viewer.pane.bounds.width), (None, 986));
        }
        // One further to the left moves both.
        let mut viewer = split();
        send(&mut viewer, Message::CloseTab(0));
        assert_eq!((viewer.active, viewer.partner()), (1, Some(0)));
    }

    #[test]
    fn a_split_view_survives_a_restart() {
        let mut viewer = split();
        send(&mut viewer, Message::ResizeSplit(0.375));
        send(&mut viewer, Message::SelectTab(0));
        send(&mut viewer, Message::SplitTwice);
        assert_eq!(names(&viewer).concat(), "aabc");
        on(&mut viewer, Side::Second, Message::GoToPage(9));
        let state = viewer.state();
        let mut after = restarted(&state, &[], None);
        assert_eq!((names(&after).concat(), after.active), ("aabc".into(), 1));
        assert_eq!(
            (after.partner(), after.tabs[0].id == after.tabs[1].id),
            (Some(0), true)
        );
        open_active(&mut after);
        assert_eq!(page(&after), 9);
        assert_eq!(after.tabs[0].view.as_ref().unwrap().current_page(), 3);
        assert_eq!(after.tabs[2].split.unwrap().share(), 0.375);
        assert_eq!(after.state(), state);
        // An empty tab is not saved, so nothing can stay joined with it.
        after.tabs[3].path = None;
        assert_eq!(after.state().tabs[2].split, None);
    }

    #[test]
    fn a_password_opens_both_sides() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::SplitTwice);
        let id = viewer.tab().id;
        viewer
            .tabs
            .iter_mut()
            .for_each(|tab| tab.load = Load::Opening);
        send(&mut viewer, Message::Opened(id, Err(None)));
        let locked = Load::Locked { tried: false };
        assert!(viewer.tabs.iter().all(|tab| tab.load == locked));
        let typed = Message::PasswordInput(Password::new("walk".into()));
        on(&mut viewer, Side::Second, typed);
        send(&mut viewer, Message::PasswordEntered);
        assert!(viewer.tabs.iter().all(|tab| tab.load == Load::Opening));
        open(&mut viewer, id.0);
        assert!(viewer.tabs.iter().all(|tab| tab.load == Load::Open));
    }

    /// Takes hold of a tab, moves it over these tabs one after the other, and lets go.
    fn drag_over(viewer: &mut Viewer, tab: usize, over: &[usize]) {
        let place = |viewer: &Viewer, tab: usize| {
            let mut places = (0..1000).map(|x| iced::Point::new(x as f32, 20.0));
            places.find(|at| viewer.tab_at(*at) == Some(tab)).unwrap()
                + iced::Vector::new(30.0, 0.0)
        };
        send(viewer, Message::HoldTab(tab));
        for slot in std::iter::once(&tab).chain(over) {
            let at = place(viewer, *slot);
            send(viewer, Message::HeldAt(at));
        }
        send(viewer, Message::LetGo);
        assert!(viewer.held.is_none());
    }

    /// Takes hold of a tab and lets go of it over the pages.
    fn drop_at(viewer: &mut Viewer, tab: usize, x: f32, y: f32) {
        send(viewer, Message::HoldTab(tab));
        send(viewer, Message::HeldAt(iced::Point::new(100.0, 20.0)));
        send(viewer, Message::HeldAt(iced::Point::new(x, y)));
        send(viewer, Message::LetGo);
    }

    #[test]
    fn a_tab_is_selected_when_the_button_is_let_go_and_reordered_when_dragged() {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::HoldTab(0));
        assert_eq!(viewer.active, 2, "not yet: it may be dragged");
        send(&mut viewer, Message::LetGo);
        assert_eq!(viewer.active, 0);
        // The one with the keyboard keeps it, wherever it goes.
        drag_over(&mut viewer, 0, &[1, 2]);
        assert_eq!((names(&viewer).concat(), viewer.active), ("bca".into(), 2));
        drag_over(&mut viewer, 1, &[0]);
        assert_eq!((names(&viewer).concat(), viewer.active), ("cba".into(), 2));
        drag_over(&mut viewer, 0, &[1, 2]);
        assert_eq!((names(&viewer).concat(), viewer.active), ("bac".into(), 1));
        // Esc lets go of it.
        send(&mut viewer, Message::HoldTab(0));
        send(&mut viewer, Message::Escape);
        send(&mut viewer, Message::LetGo);
        assert_eq!(viewer.active, 1);
    }

    #[test]
    fn tabs_that_are_joined_stay_together_until_one_is_dragged_away() {
        let mut viewer = split(); // a [b c]
        drag_over(&mut viewer, 0, &[1, 2]);
        assert_eq!(names(&viewer).concat(), "bca");
        assert_eq!((viewer.active, viewer.partner()), (1, Some(0)));
        // They change sides.
        drag_over(&mut viewer, 1, &[0]);
        assert_eq!(names(&viewer).concat(), "cba");
        assert_eq!((viewer.active, viewer.partner()), (0, Some(1)));
        // Away from the other one.
        drag_over(&mut viewer, 1, &[2]);
        assert_eq!(names(&viewer).concat(), "cab");
        assert!(viewer.tabs.iter().all(|tab| tab.split.is_none()));
        assert_eq!((viewer.active, viewer.pane.bounds.width), (0, 986));
    }

    /// With no other tab in the row to drag it past.
    #[test]
    fn a_tab_can_be_pulled_out_of_a_pair_that_is_all_there_is() {
        for (tab, x, y, order) in [
            (1, 600.0, 20.0, "ab"),
            (0, 600.0, 20.0, "ba"),
            (1, 300.0, 70.0, "ab"),
            (0, 300.0, 70.0, "ab"),
        ] {
            let mut viewer = three_tabs();
            send(&mut viewer, Message::CloseTab(2));
            send(&mut viewer, Message::SplitWithTab);
            assert_eq!(viewer.partner(), Some(0));
            drop_at(&mut viewer, tab, x, y);
            assert_eq!(names(&viewer).concat(), order, "{tab} to {x}, {y}");
            assert_eq!(viewer.split(), None, "{tab} to {x}, {y}");
            assert_eq!(viewer.tab().name(), "b", "the keyboard stays where it was");
            assert_eq!(viewer.pane.bounds.width, 986);
        }
        // An unsteady hand does not separate them.
        let mut viewer = three_tabs();
        send(&mut viewer, Message::CloseTab(2));
        send(&mut viewer, Message::SplitWithTab);
        drop_at(&mut viewer, 1, 440.0, 25.0);
        assert_eq!(viewer.partner(), Some(0));
    }

    #[test]
    fn a_tab_dropped_on_the_pages_is_seen_together_with_the_one_there() {
        let mut viewer = three_tabs(); // c is in view
        drop_at(&mut viewer, 0, 900.0, 600.0);
        assert_eq!(names(&viewer).concat(), "bca");
        assert_eq!((viewer.active, viewer.partner()), (2, Some(1)));
        assert!(!viewer.split().unwrap().1.below);
        // Another one, above: b goes with a, and c is on its own.
        drop_at(&mut viewer, 0, 500.0, 130.0);
        assert_eq!(names(&viewer).concat(), "cba");
        assert_eq!((viewer.active, viewer.partner()), (1, Some(2)));
        assert!(viewer.split().unwrap().1.below);
        // The tab in view itself, with the one that was used before it.
        send(&mut viewer, Message::SelectTab(0));
        drop_at(&mut viewer, 0, 50.0, 600.0);
        assert_eq!(names(&viewer).concat(), "cba");
        assert_eq!((viewer.active, viewer.partner()), (0, Some(1)));
        assert_eq!(viewer.tabs[1].split, None);
        // Nowhere in particular: on the toolbar.
        let before = viewer.state();
        drop_at(&mut viewer, 2, 500.0, 60.0);
        assert_eq!(viewer.state(), before);
    }

    #[test]
    fn the_only_tab_dropped_on_its_pages_is_shown_twice() {
        let mut viewer = viewer(3, None);
        drop_at(&mut viewer, 0, 900.0, 600.0);
        assert_eq!((names(&viewer).concat(), viewer.active), ("aa".into(), 1));
        assert_eq!(viewer.partner(), Some(0));
    }

    #[test]
    fn each_tab_keeps_its_place_and_history() {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::PageInput("20".into()));
        send(&mut viewer, Message::PageEntered);
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!(page(&viewer), 3);
        assert!(!viewer.tab().history.can_go_back());
        send(&mut viewer, Message::Back);
        assert_eq!(page(&viewer), 3);
        send(&mut viewer, Message::SelectTab(2));
        assert_eq!(page(&viewer), 19);
        send(&mut viewer, Message::Back);
        assert_eq!(page(&viewer), 0);
    }

    #[test]
    fn the_keys_open_close_and_switch_tabs() {
        let mut viewer = three_tabs();
        let control = keyboard::Modifiers::CTRL;
        press(&mut viewer, Named::Tab, control);
        assert_eq!(viewer.active, 0, "from the last to the first");
        press(
            &mut viewer,
            Named::Tab,
            control | keyboard::Modifiers::SHIFT,
        );
        assert_eq!(viewer.active, 2);
        let mut control_and = |key: &str| {
            let task = viewer.control_key(&keyboard::Key::Character(key.into()), false);
            drop(task);
            (names(&viewer).concat(), viewer.active, viewer.choosing)
        };
        assert_eq!(control_and("t"), ("abc".into(), 2, true));
        assert_eq!(control_and("w"), ("ab".into(), 1, true));
        assert_eq!(control_and("w"), ("a".into(), 0, true));
        // One tab always stays.
        assert_eq!(control_and("w"), ("New tab".into(), 0, true));
        assert_eq!(control_and("w"), ("New tab".into(), 0, true));
    }

    #[test]
    fn closing_a_tab_beside_the_active_one_leaves_that_active() {
        for (close, expected) in [(0, "c"), (1, "c"), (2, "b")] {
            let mut viewer = three_tabs();
            send(&mut viewer, Message::CloseTab(close));
            assert_eq!(viewer.tab().name(), expected);
        }
        let mut viewer = three_tabs();
        send(&mut viewer, Message::SelectTab(1));
        send(&mut viewer, Message::CloseTab(1));
        assert_eq!(viewer.tab().name(), "c", "the next one takes its place");
        send(&mut viewer, Message::CloseTab(99));
        send(&mut viewer, Message::SelectTab(99));
        assert_eq!(names(&viewer).concat(), "ac");
    }

    #[test]
    fn a_file_that_is_open_is_not_opened_twice_and_an_empty_tab_is_filled() {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::OpenFile("/papers/a.pdf".into()));
        assert_eq!((names(&viewer).len(), viewer.active), (3, 0));
        for _ in 0..3 {
            send(&mut viewer, Message::CloseTab(0));
        }
        send(&mut viewer, Message::OpenFile("/papers/d.pdf".into()));
        assert_eq!(names(&viewer), ["d"]);
    }

    /// What was asked for before a tab was closed or another one selected arrives late.
    #[test]
    fn late_answers_do_not_reach_another_tab() {
        let mut viewer = three_tabs();
        let link = LinkId {
            document: DocumentId(3),
            origin: crate::page::Origin::Document,
            page: 0,
            index: 0,
        };
        send(&mut viewer, Message::OpenFile("/papers/d.pdf".into()));
        send(&mut viewer, Message::CloseTab(3));
        let gone = viewer.tabs.iter().map(|tab| tab.id.0).max().unwrap() + 1;
        open(&mut viewer, gone);
        assert_eq!(names(&viewer).concat(), "abc");
        send(&mut viewer, Message::OpenFile("/papers/e.pdf".into()));
        assert!(viewer.tab().id.0 > gone, "a number is never used again");
        assert_eq!(viewer.tab().load, Load::Opening);
        // A click that was meant for the other document.
        open(&mut viewer, gone + 1);
        let target = Target::Page(Destination {
            page: 20,
            point: None,
            zoom: None,
        });
        viewer.tab_mut().set_links(0, vec![self::link(target)]);
        send(&mut viewer, Message::Follow(link));
        assert_eq!(page(&viewer), 0);
    }

    #[test]
    fn documents_not_used_for_a_while_are_closed_and_their_tabs_stay() {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::SelectTab(1));
        send(&mut viewer, Message::ScrollTo(4321.5));
        for (id, path) in [
            (4, "/papers/d.pdf"),
            (5, "/papers/e.pdf"),
            (6, "/papers/f.pdf"),
        ] {
            send(&mut viewer, Message::OpenFile(path.into()));
            open(&mut viewer, id);
        }
        let open_now = |viewer: &Viewer| -> String {
            let open = viewer.tabs.iter().filter(|tab| tab.load == Load::Open);
            open.map(|tab| tab.name().into_owned()).collect()
        };
        assert_eq!(open_now(&viewer), "bdef", "b was used after a and c");
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!(viewer.tab().load, Load::Opening);
        assert_eq!(open_now(&viewer), "def");
        assert_eq!(page(&viewer), 3, "the place is known before it is open");
        open(&mut viewer, 1);
        assert_eq!((page(&viewer), viewer.tab().load.clone()), (3, Load::Open));
        send(&mut viewer, Message::SelectTab(1));
        open(&mut viewer, 2);
        assert_eq!(y(&viewer), 4321.5);
    }

    /// The paper was typeset again while its document was closed.
    #[test]
    fn a_file_that_has_changed_is_shown_at_the_same_place() {
        let mut viewer = viewer(12, None);
        viewer.tab_mut().set_links(
            12,
            vec![link(Target::Page(Destination {
                page: 1,
                point: None,
                zoom: None,
            }))],
        );
        assert_eq!(viewer.tab().links_in_view(Allowed::ALL).len(), 1);
        viewer.tab_mut().load = Load::Opening;
        let changed = Opened {
            pages: 40,
            first_page: A4,
            file: Some(FileStamp {
                bytes: 77,
                modified: 5,
            }),
            writable: Default::default(),
        };
        send(&mut viewer, Message::Opened(DocumentId(1), Ok(changed)));
        assert_eq!(page(&viewer), 12);
        assert_eq!(viewer.tab().view.as_ref().unwrap().pages(), 40);
        assert!(
            viewer.tab().links_in_view(Allowed::ALL).is_empty(),
            "they may have moved"
        );
    }

    #[test]
    fn a_file_that_cannot_be_opened_says_so_in_its_tab_only() {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::OpenFile("/papers/bad.pdf".into()));
        send(
            &mut viewer,
            Message::Opened(DocumentId(4), Err(Some("damaged".into()))),
        );
        assert_eq!(viewer.tab().load, Load::Failed("damaged".into()));
        send(&mut viewer, Message::SelectTab(0));
        assert_eq!(viewer.tab().load, Load::Open);
        // It is tried again when it is selected.
        send(&mut viewer, Message::SelectTab(3));
        assert_eq!(viewer.tab().load, Load::Opening);
    }

    #[test]
    fn a_document_that_takes_long_to_open_says_so_until_it_is_open() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::Slow(DocumentId(1)));
        assert!(!viewer.tab().slow, "it is open already");
        send(&mut viewer, Message::OpenFile("/papers/slow.pdf".into()));
        let id = viewer.tab().id;
        assert!(!viewer.tab().slow, "not at once, or it would flash");
        send(&mut viewer, Message::Slow(id));
        assert!(viewer.tab().slow);
        assert!(!viewer.tabs[0].slow, "the other one is not");
        open(&mut viewer, id.0);
        assert!(!viewer.tab().slow);
        // It fails, and is tried again.
        send(&mut viewer, Message::OpenFile("/papers/slower.pdf".into()));
        let id = viewer.tab().id;
        send(&mut viewer, Message::Slow(id));
        send(&mut viewer, Message::Opened(id, Err(Some("no".into()))));
        assert!(!viewer.tab().slow);
    }

    #[test]
    fn a_page_that_cannot_be_read_says_so_where_it_is() {
        let mut viewer = viewer(3, None);
        assert!(viewer.tab().broken_in_view().is_empty());
        viewer.tab_mut().broken.extend([3, 20]);
        let places = viewer.tab().broken_in_view();
        let [place] = places[..] else {
            panic!("one of them is in view: {places:?}");
        };
        let upright = place.height / place.width;
        assert!((upright - 842.0 / 595.0).abs() < 0.01, "{place:?}");
        send(&mut viewer, Message::TurnRight);
        let place = viewer.tab().broken_in_view()[0];
        assert!((place.width / place.height - upright).abs() < 0.01);
        viewer.go_to(12);
        assert!(viewer.tab().broken_in_view().is_empty());
    }

    /// Where the text field with this name is, laid out without a window.
    fn place_of(viewer: &Viewer, field: &'static str, window: Size) -> Option<Rectangle> {
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::operation::{Focusable, Operation};
        use iced::advanced::{Layout, layout::Limits, widget::Tree};

        struct Find(iced::widget::Id, Option<Rectangle>);
        impl Operation for Find {
            fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
                operate(self);
            }
            fn focusable(
                &mut self,
                id: Option<&iced::widget::Id>,
                bounds: Rectangle,
                _: &mut dyn Focusable,
            ) {
                if id == Some(&self.0) {
                    self.1 = Some(bounds);
                }
            }
        }
        let renderer =
            iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(14.0), Some("tiny-skia"));
        let renderer = iced::futures::executor::block_on(renderer).expect("it needs no screen");
        let mut view = viewer.view();
        let mut tree = Tree::new(&view);
        let limits = Limits::new(Size::ZERO, window);
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut find = Find(field.into(), None);
        let layout = Layout::new(&node);
        view.as_widget_mut()
            .operate(&mut tree, layout, &renderer, &mut find);
        find.1
    }

    #[test]
    fn a_password_can_be_seen_to_be_typed_in_the_narrowest_window() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::OpenFile("/papers/locked.pdf".into()));
        let id = viewer.tab().id;
        send(&mut viewer, Message::Opened(id, Err(None)));
        assert_eq!(viewer.tab().load, Load::Locked { tried: false });
        viewer.sidebar.shown = true;
        for (width, text) in [(430.0, 20.0), (430.0, 14.0), (1000.0, 14.0)] {
            viewer.window_width = width;
            viewer.prefs.text_size = text;
            let window = Size::new(width, 700.0);
            let field = place_of(&viewer, crate::window::PASSWORD, window).expect("a field");
            // Enough for some ten dots.
            assert!(field.width >= 80.0, "{width}, {text}: {field:?}");
        }
    }

    #[test]
    fn a_password_is_asked_for_kept_in_memory_and_never_saved() {
        const SECRET: &str = "s3cret-walk";
        let mut viewer = viewer(0, None);
        let locked = |viewer: &mut Viewer| {
            let id = viewer.tab().id;
            send(viewer, Message::Opened(id, Err(None)));
            viewer.tab().load.clone()
        };
        send(&mut viewer, Message::OpenFile("/papers/locked.pdf".into()));
        assert_eq!(locked(&mut viewer), Load::Locked { tried: false });
        // Looking at another tab in between loses nothing.
        let typed = || Message::PasswordInput(Password::new(SECRET.into()));
        send(&mut viewer, typed());
        assert!(
            !format!("{:?}", typed()).contains(SECRET),
            "nor is it printed"
        );
        send(&mut viewer, Message::SelectTab(0));
        send(&mut viewer, Message::SelectTab(1));
        assert_eq!(viewer.tab().load, Load::Locked { tried: false });
        send(&mut viewer, Message::PasswordEntered);
        assert_eq!(viewer.tab().load, Load::Opening);
        // It was wrong, and is not tried again by itself.
        assert_eq!(locked(&mut viewer), Load::Locked { tried: true });
        assert_eq!(viewer.tab().password, None);
        send(&mut viewer, typed());
        send(&mut viewer, Message::PasswordEntered);
        open_active(&mut viewer);
        assert_eq!(viewer.tab().load, Load::Open);
        assert_eq!(viewer.tab().typed_password, Password::default());
        // Closed to save memory, and opened again without asking.
        viewer.tab_mut().load = Load::Closed;
        send(&mut viewer, Message::SelectTab(0));
        send(&mut viewer, Message::SelectTab(1));
        assert_eq!(viewer.tab().load, Load::Opening);
        assert_eq!(viewer.tab().password.as_ref().unwrap().reveal(), SECRET);
        let state = viewer.state();
        assert!(!format!("{state:?}").contains(SECRET));
        let after = restarted(&state, &[], None);
        assert!(after.tabs.iter().all(|tab| tab.password.is_none()));
        // Enter with an open document does nothing.
        open_active(&mut viewer);
        send(&mut viewer, Message::PasswordEntered);
        assert_eq!(viewer.tab().load, Load::Open);
    }

    #[test]
    fn chosen_files_each_get_a_tab_and_the_first_is_shown() {
        let mut viewer = three_tabs();
        let mut choose = |files: &[&str]| {
            send(&mut viewer, Message::ChooseFiles);
            assert!(viewer.choosing);
            let files = files.iter().map(PathBuf::from).collect();
            send(&mut viewer, Message::FilesChosen(Some(files)));
            assert!(!viewer.choosing, "it can be asked for again");
            let loaded = viewer.tabs.iter().filter(|tab| tab.load != Load::Closed);
            (names(&viewer).concat(), viewer.active, loaded.count())
        };
        assert_eq!(choose(&[]), ("abc".into(), 2, 3), "cancelled");
        // b is open already, and e is only opened once it is selected.
        let files = ["/papers/d.pdf", "/papers/b.pdf", "/papers/e.pdf"];
        assert_eq!(choose(&files), ("abcde".into(), 3, 4));
        assert_eq!(choose(&["/papers/a.pdf"]), ("abcde".into(), 0, 4));
        assert_eq!(viewer.notice, None);
    }

    #[test]
    fn the_user_is_told_if_no_dialog_can_be_shown() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::ChooseFiles);
        send(&mut viewer, Message::FilesChosen(None));
        assert!(viewer.notice.as_ref().unwrap().contains("command line"));
        assert!(!viewer.choosing);
    }

    #[test]
    fn one_print_dialog_is_shown_at_a_time() {
        let mut viewer = viewer(0, None);
        let ctrl_p = |viewer: &mut Viewer| {
            let key = keyboard::Key::Character("p".into());
            press_key(viewer, key, keyboard::Modifiers::CTRL);
        };
        ctrl_p(&mut viewer);
        assert!(viewer.printing);
        ctrl_p(&mut viewer);
        send(&mut viewer, Message::Printed(Ok(())));
        assert!(!viewer.printing, "it can be asked for again");
        assert_eq!(viewer.notice, None);
        ctrl_p(&mut viewer);
        send(&mut viewer, Message::Printed(Err("no paper".into())));
        assert!(viewer.notice.as_ref().unwrap().contains("no paper"));
        assert!(!viewer.printing);
    }

    #[test]
    fn a_paper_that_the_print_service_cannot_open_is_not_sent_to_it() {
        let mut viewer = viewer(0, None);
        viewer.tab_mut().password = Some(Password::new("walk".into()));
        send(&mut viewer, Message::Print);
        assert!(!viewer.printing);
        assert!(viewer.notice.as_ref().unwrap().contains("password"));
        // Nor is an empty tab.
        send(&mut viewer, Message::CloseTab(0));
        send(&mut viewer, Message::Print);
        assert!(!viewer.printing);
    }

    const HASH: FileHash = FileHash([7; 32]);

    /// The state saved by a viewer with three tabs in different places, the middle one
    /// active.
    fn left_behind() -> State {
        let mut viewer = three_tabs();
        send(&mut viewer, Message::ScrollTo(777.25));
        send(&mut viewer, Message::SelectTab(1));
        send(&mut viewer, Message::ZoomBy(1.7, (100.0, 200.0)));
        send(&mut viewer, Message::ScrollTo(12_345.5));
        send(&mut viewer, Message::ToggleSidebar);
        send(&mut viewer, Message::ResizeSidebar(333.0));
        send(&mut viewer, Message::Reading(Reading::Sepia));
        send(&mut viewer, Message::Theme(AppTheme::Dark));
        send(&mut viewer, Message::HighlightLinks(true));
        viewer.state()
    }

    /// A viewer that finds this state, and was started with these files.
    fn restarted(state: &State, files: &[&str], page: Option<usize>) -> Viewer {
        let mut viewer = viewer(0, None);
        let options = Options {
            files: files.iter().map(PathBuf::from).collect(),
            page,
            ..options()
        };
        viewer.starting = Some(options);
        let saved = Saved::State(state.clone(), None);
        send(&mut viewer, Message::Saved(saved));
        viewer
    }

    fn open_active(viewer: &mut Viewer) {
        let id = viewer.tab().id.0;
        open(viewer, id);
    }

    #[test]
    fn the_size_of_the_window_is_remembered_but_not_that_of_a_maximised_one() {
        let mut viewer = viewer(1, None);
        let (small, large) = (Size::new(800.0, 700.0), Size::new(1920.0, 1080.0));
        let mut follow = |now: Size, size: Size, maximized: bool| {
            send(&mut viewer, Message::WindowResized(now));
            send(&mut viewer, Message::Maximized(size, maximized));
            WindowSize::new(&viewer.state().settings)
        };
        let window = |normal, maximized| WindowSize { normal, maximized };
        assert_eq!(follow(small, small, false), window(small, false));
        // The answer about the size before comes when the window is large already.
        assert_eq!(follow(large, small, false), window(small, false));
        assert_eq!(follow(large, large, true), window(small, true));
    }

    #[test]
    fn a_restart_restores_everything_and_opens_only_the_active_tab() {
        let state = left_behind();
        let mut viewer = restarted(&state, &[], None);
        assert_eq!((names(&viewer).concat(), viewer.active), ("abc".into(), 1));
        let loads: Vec<_> = viewer.tabs.iter().map(|tab| tab.load.clone()).collect();
        assert_eq!(loads, [Load::Closed, Load::Opening, Load::Closed]);
        assert_eq!(viewer.prefs.look.reading, Reading::Sepia);
        assert_eq!(viewer.prefs.theme, AppTheme::Dark, "not that of the page");
        assert!(viewer.sidebar.shown && viewer.prefs.highlight_links);
        assert_eq!(viewer.sidebar.width, 333.0);
        // What has not been opened yet is not forgotten either.
        assert_eq!(viewer.state(), state);
        open_active(&mut viewer);
        assert!((y(&viewer) - 12_345.5).abs() < 1e-6);
        assert_eq!(viewer.state(), state);
        send(&mut viewer, Message::SelectTab(2));
        open_active(&mut viewer);
        assert!((y(&viewer) - 777.25).abs() < 1e-6);
    }

    #[test]
    fn the_page_and_the_window_have_their_own_colours() {
        let mut viewer = viewer(0, None);
        let none = keyboard::Modifiers::empty();
        let d = |viewer: &mut Viewer| {
            let key = keyboard::Key::Character("d".into());
            press_key(viewer, key, none);
            viewer.prefs.look.reading
        };
        assert_eq!(d(&mut viewer), Reading::Sepia);
        assert_eq!(d(&mut viewer), Reading::Dark);
        assert_eq!(d(&mut viewer), Reading::Light);
        assert_eq!(viewer.prefs.theme, AppTheme::Light);
        send(&mut viewer, Message::Theme(AppTheme::Dark));
        assert_eq!(viewer.prefs.look.reading, Reading::Light);
    }

    #[test]
    fn keys_do_not_reach_the_page_behind_the_settings() {
        let none = keyboard::Modifiers::empty();
        let mut viewer = viewer(3, None);
        send(&mut viewer, Message::ToggleSettings);
        press(&mut viewer, Named::End, none);
        assert_eq!(page(&viewer), 3);
        send(&mut viewer, Message::Escape);
        assert_eq!(viewer.overlay, Overlay::None);
        press(&mut viewer, Named::End, none);
        assert_ne!(page(&viewer), 3);
    }

    #[test]
    fn the_text_size_changes_when_the_slider_is_let_go() {
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::ToggleSettings);
        let before = viewer.style();
        for size in [15.0, 17.0, 18.0] {
            send(&mut viewer, Message::TextSize(size));
            assert_eq!(viewer.style(), before, "nothing moves while it is dragged");
        }
        send(&mut viewer, Message::TextSizeChosen);
        assert_eq!(viewer.prefs.text_size, 18.0);
        // Moved by the wheel, and never let go.
        send(&mut viewer, Message::TextSize(12.0));
        send(&mut viewer, Message::CloseOverlay);
        assert_eq!(viewer.prefs.text_size, 12.0);
    }

    #[test]
    fn settings_of_a_newer_version_are_kept() {
        let mut state = State::default();
        state.settings.insert("from_the_future".into(), 7.0);
        let viewer = restarted(&state, &[], None);
        assert_eq!(viewer.state().settings["from_the_future"], 7.0);
    }

    #[test]
    fn links_are_not_coloured_unless_the_user_has_chosen_it() {
        let viewer = restarted(&State::default(), &[], None);
        assert!(!viewer.prefs.highlight_links);
    }

    #[test]
    fn files_from_the_command_line_come_on_top_of_the_restored_ones() {
        let state = left_behind();
        let mut viewer = restarted(&state, &["/papers/d.pdf", "/papers/e.pdf"], None);
        assert_eq!(
            (names(&viewer).concat(), viewer.active),
            ("abcde".into(), 3)
        );
        // One that was open is selected, at its old place unless a page is asked for.
        viewer = restarted(&state, &["/papers/c.pdf"], None);
        assert_eq!((names(&viewer).concat(), viewer.active), ("abc".into(), 2));
        open_active(&mut viewer);
        assert!((y(&viewer) - 777.25).abs() < 1e-6);
        viewer = restarted(&state, &["/papers/c.pdf"], Some(9));
        open_active(&mut viewer);
        assert_eq!(page(&viewer), 9);
    }

    #[test]
    fn a_missing_paper_keeps_its_tab_and_its_place() {
        let state = left_behind();
        let mut viewer = restarted(&state, &[], None);
        let id = viewer.tab().id;
        send(
            &mut viewer,
            Message::Opened(id, Err(Some("No such file".into()))),
        );
        assert!(matches!(viewer.tab().load, Load::Failed(_)));
        assert_eq!(viewer.state(), state, "it may be back next time");
    }

    /// A paper from an earlier session is opened again. Its hash may be known before or
    /// after the document is open.
    #[test]
    fn a_paper_read_before_opens_at_its_old_place() {
        let place = left_behind().tabs[2].view;
        let known = |id| {
            Message::Saved(Saved::Place(
                DocumentId(id),
                HASH,
                place,
                Vec::new(),
                Default::default(),
                Vec::new(),
                None,
            ))
        };
        for hash_first in [true, false] {
            let mut viewer = viewer(0, None);
            send(
                &mut viewer,
                Message::OpenFile("/papers/new-name.pdf".into()),
            );
            if hash_first {
                send(&mut viewer, known(2));
                open(&mut viewer, 2);
            } else {
                open(&mut viewer, 2);
                send(&mut viewer, known(2));
            }
            assert!((y(&viewer) - 777.25).abs() < 1e-6, "{hash_first}");
            assert!(!viewer.tab().history.can_go_back());
            assert_eq!(viewer.state().tabs[1].hash, Some(HASH));
        }
        // Not if the reader has already moved, nor after the tab is gone.
        let mut viewer = viewer(0, None);
        send(&mut viewer, Message::ScrollTo(50.0));
        send(&mut viewer, known(1));
        send(&mut viewer, known(99));
        assert_eq!(y(&viewer), 50.0);
    }

    /// The window opens on a screen with another number of pixels, which is known only
    /// after the state.
    #[test]
    fn a_place_fits_a_screen_of_another_density() {
        let state = left_behind();
        let mut viewer = restarted(&state, &[], None);
        send(&mut viewer, Message::ScaleFactor(2.0));
        // The window is as large as before, so it has more pixels.
        let PixelSize { width, height } = viewer.pane.bounds;
        send(
            &mut viewer,
            Message::Bounds(PixelSize {
                width: 2 * width,
                height: 2 * height,
            }),
        );
        open_active(&mut viewer);
        let zoom = |viewer: &Viewer| {
            let view = viewer.tab().view.as_ref().unwrap();
            view.scale() / viewer.actual_size()
        };
        let mut before = restarted(&state, &[], None);
        open_active(&mut before);
        assert!((zoom(&viewer) - zoom(&before)).abs() < 1e-9);
        assert_eq!(page(&viewer), page(&before));
        let again = restarted(&viewer.state(), &[], None);
        let Some(Start::Spot(spot)) = again.tab().start else {
            panic!("a place was saved");
        };
        let scale = before.tab().view.as_ref().unwrap().scale();
        assert!((spot.scale - scale).abs() < 1e-9);
    }

    #[test]
    fn nothing_is_saved_before_the_last_session_is_known() {
        let folder = std::env::temp_dir().join(format!("frakreader-early-{}", std::process::id()));
        let saver = Saver::start(folder.clone(), |_| ()).unwrap();
        let mut viewer = viewer(0, None);
        viewer.saver = Some(saver);
        viewer.saved = State::default();
        viewer.starting = Some(options());
        send(&mut viewer, Message::Theme(AppTheme::Dark));
        assert_eq!(viewer.saved, State::default());
        drop(viewer);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
