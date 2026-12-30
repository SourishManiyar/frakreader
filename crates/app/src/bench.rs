//! Scrolls, jumps, zooms and switches tabs by itself and prints how that went, for `--bench`.
//!
//! A frame counts as shown when the next one starts, as Iced does not say when it reaches
//! the screen. Times are therefore up to a frame too long rather than too short.

use std::time::Duration;

use iced::time::Instant;

use crate::preview::rules::DELAY;

/// Scrolling speed in physical pixels per second: about four screens.
const SPEED: f64 = 4000.0;
/// Later passes only fill the cache again, to see whether memory levels off.
const FAST: f64 = 16_000.0;
const ZOOM_FRAMES: u32 = 60;
const ZOOM_STEP: f64 = 1.02;

/// What a frame showed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    /// Part of a page had nothing to show.
    pub blank: bool,
    pub sharp_tiles: usize,
    /// Every tile in view was sharp.
    pub complete: bool,
    /// Nothing is left to render, not even in advance.
    pub idle: bool,
    /// It is known where the references lead.
    pub indexed: bool,
    /// The document cannot scroll further down.
    pub at_end: bool,
    pub at_start: bool,
    pub pages: usize,
    /// Links in view that lead to a page.
    pub links: usize,
    /// Different places they lead to.
    pub targets: usize,
    /// The hover preview is open and sharp, and the box.
    pub hover: bool,
    pub popup: bool,
    /// How many there are in the paper.
    pub highlights: usize,
    /// They are being saved into the PDF.
    pub saving: bool,
}

/// What the viewer has to do for the frame that is about to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Wait,
    /// Go to a page, with an empty cache if `cold`.
    Jump {
        page: usize,
        cold: bool,
    },
    /// Follow the link in view that leads furthest, with an empty cache.
    Follow,
    /// Go back, with an empty cache.
    Back,
    /// Select a tab. This always empties the cache.
    Select(usize),
    ScrollBy(f64),
    ZoomBy(f64),
    /// Rest on a link in view, of those that lead to different places.
    Hover(usize),
    /// Leave it.
    Leave,
    /// Right-click one, or the box that this has opened.
    OpenBox(usize),
    CloseBox,
    /// Pin what the box shows. This closes it.
    Pin,
    /// Drop the text and the parsed pages, as if they had never been opened.
    Forget,
    /// Move the cursor over all links in view many times and print how long that takes.
    Sweep,
    /// Highlight some words: the one at this place among so many on the page.
    Highlight {
        page: usize,
        place: (usize, usize),
    },
    /// Write the highlights into the file, and print its size afterwards.
    Save,
    PrintSize,
    /// Show the graph of the result that depends on most, with papers and formulas or without, or
    /// close it.
    OpenGraph {
        all: bool,
    },
    CloseGraph,
    /// Open one of the things that move when they open, by the number of the frame, or close it.
    OpenSomething(u32),
    /// Move it or zoom, by the number of the frame.
    MoveGraph(u32),
    Quit,
}

/// What is timed until something, and until everything, is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timed {
    ColdJump,
    WarmJump,
    Link,
    Back,
    /// To a tab whose document has to be opened.
    ClosedTab,
    OpenTab,
    /// Without the delay. Of a page that is not in memory, and once more.
    NewHover,
    Hover,
    NewBox,
    Box,
    /// Until the frame after the one that draws it.
    Highlight,
}

const NAMES: [(Timed, &str); 11] = [
    (Timed::ColdJump, "jump_cold"),
    (Timed::WarmJump, "jump_warm"),
    (Timed::Link, "link_click"),
    (Timed::Back, "back"),
    (Timed::ClosedTab, "switch_to_unopened_tab"),
    (Timed::OpenTab, "switch_to_open_tab"),
    (Timed::NewHover, "hover_preview_of_new_page"),
    (Timed::Hover, "hover_preview_again"),
    (Timed::NewBox, "box_of_new_page"),
    (Timed::Box, "box_again"),
    (Timed::Highlight, "highlight"),
];

#[derive(Clone, Copy, Debug)]
enum Step {
    Time(Timed, Action),
    /// Highlights words, the pages of the paper in turn: which one, and of how many.
    Highlight(usize, usize),
    Save,
    /// Goes to one of [`JUMPS`] places without timing it.
    Prepare(usize),
    Scroll {
        speed: f64,
        down: bool,
    },
    Zoom,
    ZoomBack,
    /// Moves the graph and zooms.
    Graph,
    /// Opens and closes what moves when it opens.
    Motion,
    /// Something that is not timed.
    Do(Action),
    /// Prints a line, for the memory to be read.
    Pass(&'static str),
    /// Gives time for that.
    Rest,
}

#[derive(Default)]
struct Jump {
    /// A sharp strip, or the page at a low resolution.
    something: Option<Duration>,
    /// No blank areas left.
    covered: Option<Duration>,
}

enum State {
    /// Waiting for everything to be rendered before the next step.
    Settling,
    Jumping(Instant, Timed, Jump),
    Scrolling {
        speed: f64,
        down: bool,
    },
    Zooming(u32, f64),
    /// So many frames are left. The processor time used before.
    MovingGraph(u32, Duration),
    /// The same while things open.
    Opening(u32, Duration),
    /// Doing nothing since then.
    Resting(Instant),
    /// Waiting for sharp tiles after zooming.
    Sharpening(Instant),
    /// Waiting for a preview.
    Previewing(Instant, Timed),
    /// Waiting for one highlight more than there were.
    Highlighting(Instant, usize),
    /// Waiting for the file. Nothing until it has begun.
    Saving(Instant),
}

pub struct Bench {
    steps: std::vec::IntoIter<Step>,
    state: State,
    last: Option<Instant>,
    frames: Frames,
    jumps: Vec<(Timed, [Duration; 3])>,
    sharpened: Vec<Duration>,
    pass: usize,
    /// Where the last highlight was made.
    page: Option<usize>,
    /// A step to go on with once the page is there.
    upcoming: Option<Step>,
    /// How many frames it has waited for an index.
    settled: u32,
}

/// So many frames at most, as a paper may have no index.
const LONGEST: u32 = 600;
const JUMPS: usize = 9;
/// Frames in which the graph is moved, and how often it is opened and closed.
const GRAPH_FRAMES: u32 = 300;
const GRAPHS: usize = 50;
const REST: Duration = Duration::from_millis(700);
/// Previews are opened and closed about this often, a tenth of them by resting on a link. Pages
/// without links are left out, so it is a little less.
const PREVIEWS: usize = 600;
/// Highlights that are saved one by one.
const SAVES: usize = 10;

impl Bench {
    /// With one tab it goes through that paper in every way. With several it reads each of
    /// them and switches between them.
    pub fn new(tabs: usize) -> Self {
        let mut steps = Vec::new();
        if tabs > 1 {
            for tab in (0..tabs).rev() {
                steps.push(Step::Time(Timed::ClosedTab, Action::Select(tab)));
                steps.push(Step::Scroll {
                    speed: FAST,
                    down: true,
                });
            }
            for number in 0..2 * JUMPS {
                let tab = 1 - number % 2;
                steps.push(Step::Time(Timed::OpenTab, Action::Select(tab)));
            }
        } else {
            for (timed, cold) in [(Timed::ColdJump, true), (Timed::WarmJump, false)] {
                for number in 0..JUMPS {
                    // The page is filled in when their number is known.
                    let page = number;
                    steps.push(Step::Time(timed, Action::Jump { page, cold }));
                }
            }
            for number in 0..JUMPS {
                steps.push(Step::Prepare(number));
                steps.push(Step::Time(Timed::Link, Action::Follow));
                steps.push(Step::Time(Timed::Back, Action::Back));
            }
            steps.extend((0..5).map(|pass| Step::Scroll {
                speed: if pass == 0 { SPEED } else { FAST },
                down: pass % 2 == 0,
            }));
            steps.extend([Step::Zoom, Step::ZoomBack]);
        }
        Self::with(steps)
    }

    /// Opens and closes previews and pins some, on pages all over the paper.
    pub fn of_previews() -> Self {
        let mut steps = Vec::new();
        let time = Step::Time;
        for number in 0..JUMPS {
            steps.push(Step::Prepare(number));
            for (first, new, again) in [
                (0, Timed::NewHover, Timed::Hover),
                (1, Timed::NewBox, Timed::Box),
            ] {
                let (open, close) = if first == 0 {
                    (Action::Hover(number), Action::Leave)
                } else {
                    (Action::OpenBox(number + 1), Action::CloseBox)
                };
                steps.push(Step::Do(Action::Forget));
                for timed in [new, again] {
                    steps.extend([time(timed, open), Step::Do(close)]);
                }
            }
        }
        steps.extend([Step::Do(Action::Sweep), Step::Pass("pass_before")]);
        for number in 0..PREVIEWS {
            if number % 50 == 0 {
                steps.push(Step::Prepare(number / 50));
            }
            let (timed, open, close) = if number % 10 == 0 {
                (Timed::Hover, Action::Hover(number), Action::Leave)
            } else {
                (Timed::Box, Action::OpenBox(number), Action::CloseBox)
            };
            steps.extend([time(timed, open), Step::Do(close)]);
            if number % 100 == 99 {
                steps.push(Step::Pass("pass_100_previews"));
            }
        }
        for number in 0..5 {
            steps.extend([
                Step::Prepare(number),
                time(Timed::Box, Action::OpenBox(number)),
                Step::Do(Action::Pin),
            ]);
        }
        steps.extend([
            time(Timed::Box, Action::OpenBox(0)),
            Step::Pass("pass_box_and_pins"),
        ]);
        Self::with(steps)
    }

    /// Opens and closes everything that moves when it opens, and does nothing for as long.
    pub fn of_motion() -> Self {
        Self::with(vec![Step::Prepare(1), Step::Motion])
    }

    /// Scrolls, makes this many highlights, scrolls again, and saves them. Then ten more, each
    /// saved by itself.
    pub fn of_highlights(count: usize) -> Self {
        let scroll = |speed, down| Step::Scroll { speed, down };
        let passes = [
            scroll(FAST, true),
            scroll(FAST, false),
            scroll(SPEED, true),
            scroll(FAST, false),
        ];
        let mut steps = passes.to_vec();
        // Those that are saved one by one are on pages all over the paper.
        let all = count + SAVES;
        let apart = all / SAVES;
        let (single, first): (Vec<_>, Vec<_>) =
            (0..all).partition(|number| number % apart == apart / 2 && number / apart < SAVES);
        steps.extend(first.into_iter().map(|number| Step::Highlight(number, all)));
        steps.push(Step::Pass("pass_highlighted"));
        steps.extend(passes);
        steps.extend([Step::Save, Step::Do(Action::PrintSize)]);
        steps.push(Step::Pass("pass_saved"));
        for number in single {
            steps.push(Step::Highlight(number, all));
            steps.extend([Step::Save, Step::Do(Action::PrintSize)]);
            steps.push(Step::Pass("pass_saved_again"));
        }
        Self::with(steps)
    }

    /// Moves the graph of what the largest result depends on, then opens and closes it many times.
    pub fn of_graph() -> Self {
        let mut steps = vec![Step::Pass("pass_before"), Step::Rest];
        for (all, name) in [
            (false, "pass_results"),
            (true, "pass_with_papers_and_formulas"),
        ] {
            let open = Step::Do(Action::OpenGraph { all });
            steps.extend([open, Step::Graph, Step::Pass(name), Step::Rest]);
            steps.push(Step::Do(Action::CloseGraph));
        }
        steps.extend([Step::Pass("pass_closed"), Step::Rest]);
        for number in 0..GRAPHS {
            let all = number % 2 == 0;
            steps.push(Step::Do(Action::OpenGraph { all }));
            steps.push(Step::Do(Action::CloseGraph));
        }
        steps.extend([Step::Pass("pass_closed_many_times"), Step::Rest]);
        Self::with(steps)
    }

    fn with(steps: Vec<Step>) -> Self {
        Self {
            steps: steps.into_iter(),
            state: State::Settling,
            last: None,
            frames: Frames::default(),
            jumps: Vec::new(),
            sharpened: Vec::new(),
            pass: 0,
            page: None,
            upcoming: None,
            settled: 0,
        }
    }

    /// Called at the start of each frame, with what the previous one showed.
    pub fn frame(&mut self, now: Instant, shown: Shown) -> Action {
        let interval = self.last.replace(now).map(|last| now - last);
        match &mut self.state {
            State::Settling => {
                // Without an index the first step would find no references.
                let waits = !shown.indexed && self.settled < LONGEST;
                self.settled += u32::from(waits);
                if shown.idle && shown.complete && !waits {
                    return self.next_step(now, shown);
                }
                Action::Wait
            }
            State::Jumping(start, timed, jump) => {
                let (elapsed, timed) = (now - *start, *timed);
                if shown.sharp_tiles > 0 || !shown.blank {
                    jump.something.get_or_insert(elapsed);
                }
                if !shown.blank {
                    jump.covered.get_or_insert(elapsed);
                }
                if shown.complete {
                    let times = [
                        jump.something.unwrap_or(elapsed),
                        jump.covered.unwrap_or(elapsed),
                        elapsed,
                    ];
                    self.jumps.push((timed, times));
                    self.state = State::Settling;
                }
                Action::Wait
            }
            State::Scrolling { speed, down } => {
                let (speed, down) = (*speed, *down);
                let interval = interval.unwrap_or_default();
                self.frames.add(interval, shown);
                let finished = if down { shown.at_end } else { shown.at_start };
                if finished {
                    self.pass += 1;
                    self.frames.print(&format!("pass_{}_at_{speed}", self.pass));
                    self.state = State::Settling;
                    return Action::Wait;
                }
                let distance = speed * interval.as_secs_f64().min(0.1);
                Action::ScrollBy(if down { distance } else { -distance })
            }
            State::Zooming(left, step) => {
                let step = *step;
                self.frames.add(interval.unwrap_or_default(), shown);
                *left -= 1;
                if *left == 0 {
                    self.state = State::Sharpening(now);
                }
                Action::ZoomBy(step)
            }
            State::MovingGraph(left, before) => {
                self.frames.add(interval.unwrap_or_default(), shown);
                *left -= 1;
                let (left, before) = (*left, *before);
                if left == 0 {
                    let used = processor_time().saturating_sub(before) / GRAPH_FRAMES;
                    let used = 1000.0 * milliseconds(used);
                    self.frames.print("graph_moved");
                    println!("   {used:.0} µs of processor time for each frame");
                    self.state = State::Settling;
                }
                Action::MoveGraph(left)
            }
            State::Opening(left, before) => {
                self.frames.add(interval.unwrap_or_default(), shown);
                *left -= 1;
                let (left, before) = (*left, *before);
                if left == 0 {
                    let used = processor_time().saturating_sub(before) / GRAPH_FRAMES;
                    let used = 1000.0 * milliseconds(used);
                    self.frames.print("movements");
                    println!("   {used:.0} µs of processor time for each frame");
                    self.state = State::Settling;
                }
                Action::OpenSomething(left)
            }
            State::Resting(start) => {
                if now - *start > REST {
                    self.state = State::Settling;
                }
                Action::Wait
            }
            State::Previewing(start, timed) => {
                let (elapsed, timed) = (now - *start, *timed);
                let hovers = matches!(timed, Timed::NewHover | Timed::Hover);
                let is_shown = if hovers { shown.hover } else { shown.popup };
                if is_shown {
                    let delay = if hovers { DELAY } else { Duration::ZERO };
                    self.jumps.push((timed, [elapsed.saturating_sub(delay); 3]));
                    self.state = State::Settling;
                } else if elapsed > 10 * DELAY {
                    // Its link is on a page that cannot be read, or there is no room.
                    println!("no preview after {elapsed:?}");
                    self.state = State::Settling;
                }
                Action::Wait
            }
            State::Highlighting(start, before) => {
                let (elapsed, before) = (now - *start, *before);
                if shown.highlights > before {
                    self.jumps.push((Timed::Highlight, [elapsed; 3]));
                    self.state = State::Settling;
                } else if elapsed > DELAY {
                    // A page without text, or the words were highlighted already.
                    self.state = State::Settling;
                }
                Action::Wait
            }
            State::Saving(start) => {
                let elapsed = now - *start;
                self.frames.add(interval.unwrap_or_default(), shown);
                if !shown.saving {
                    println!("saved in {:.0} ms", milliseconds(elapsed));
                    self.frames.print("   meanwhile");
                    self.state = State::Settling;
                }
                Action::Wait
            }
            State::Sharpening(start) => {
                if shown.complete {
                    self.sharpened.push(now - *start);
                    self.state = State::Settling;
                }
                Action::Wait
            }
        }
    }

    fn next_step(&mut self, now: Instant, shown: Shown) -> Action {
        self.frames = Frames::default();
        let step = self.upcoming.take().or_else(|| self.steps.next());
        match step {
            Some(Step::Highlight(number, of)) => {
                let on_each = of.div_ceil(shown.pages.max(1));
                let (page, place) = (number / on_each, number % on_each);
                if self.page.replace(page) != Some(page) {
                    self.upcoming = step;
                    self.state = State::Settling;
                    return Action::Jump { page, cold: false };
                }
                self.state = State::Highlighting(now, shown.highlights);
                let place = (place, on_each);
                Action::Highlight { page, place }
            }
            Some(Step::Save) => {
                self.state = State::Saving(now);
                Action::Save
            }
            // No link here, so nothing to come back from either.
            Some(Step::Time(Timed::Link, _)) if shown.links == 0 => {
                self.steps.next();
                self.next_step(now, shown)
            }
            // With what closes it.
            Some(Step::Time(_, Action::Hover(_) | Action::OpenBox(_))) if shown.targets == 0 => {
                self.steps.next();
                self.next_step(now, shown)
            }
            Some(Step::Time(timed, action @ (Action::Hover(_) | Action::OpenBox(_)))) => {
                self.state = State::Previewing(now, timed);
                action
            }
            Some(Step::Do(action)) => {
                self.state = State::Settling;
                action
            }
            Some(Step::Pass(name)) => {
                println!("{name}:");
                self.state = State::Settling;
                Action::Wait
            }
            Some(Step::Time(timed, action)) => {
                self.state = State::Jumping(now, timed, Jump::default());
                match action {
                    Action::Jump { page: number, cold } => Action::Jump {
                        page: place(number, shown.pages),
                        cold,
                    },
                    other => other,
                }
            }
            Some(Step::Prepare(number)) => {
                self.state = State::Settling;
                Action::Jump {
                    page: place(number, shown.pages),
                    cold: false,
                }
            }
            Some(Step::Scroll { speed, down }) => {
                self.state = State::Scrolling { speed, down };
                Action::Wait
            }
            Some(Step::Rest) => {
                self.state = State::Resting(now);
                Action::Wait
            }
            Some(Step::Graph) => {
                self.state = State::MovingGraph(GRAPH_FRAMES, processor_time());
                Action::Wait
            }
            Some(Step::Motion) => {
                self.state = State::Opening(GRAPH_FRAMES, processor_time());
                Action::Wait
            }
            Some(Step::Zoom) => {
                self.state = State::Zooming(ZOOM_FRAMES, ZOOM_STEP);
                Action::Wait
            }
            Some(Step::ZoomBack) => {
                self.state = State::Zooming(ZOOM_FRAMES, 1.0 / ZOOM_STEP);
                Action::Wait
            }
            None => {
                self.print();
                Action::Quit
            }
        }
    }

    fn print(&self) {
        for (timed, name) in NAMES {
            for (which, what) in ["something", "no_blank", "all_sharp"].iter().enumerate() {
                let times = self.jumps.iter().filter(|(kind, _)| *kind == timed);
                let times: Vec<Duration> = times.map(|(_, times)| times[which]).collect();
                let once = ["preview", "box", "highlight"]
                    .iter()
                    .any(|n| name.contains(n));
                if once && which == 0 && !times.is_empty() {
                    println!("{name}: {}", summary(times));
                } else if !once && !times.is_empty() {
                    println!("{name}_{what}: {}", summary(times));
                }
            }
        }
        if self.sharpened.is_empty() {
            return;
        }
        println!("sharp_after_zoom: {}", summary(self.sharpened.clone()));
    }
}

/// A page far from the one before, in either direction.
fn place(number: usize, pages: usize) -> usize {
    pages * [5, 1, 8, 3, 7, 2, 6, 4, 0][number % 9] / 9
}

/// What all threads have used so far, in steps of a hundredth of a second. Nothing where that is not
/// known.
fn processor_time() -> Duration {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // The name before may have spaces in it.
    let after = stat.rsplit(')').next().unwrap_or_default();
    let ticks = after.split_whitespace().skip(11).take(2);
    let ticks: u64 = ticks.filter_map(|part| part.parse::<u64>().ok()).sum();
    Duration::from_millis(10 * ticks)
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn summary(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    match (times.get(times.len() / 2), times.last()) {
        (Some(median), Some(worst)) => format!(
            "median {:.0} ms, worst {:.0} ms, of {}",
            milliseconds(*median),
            milliseconds(*worst),
            times.len()
        ),
        _ => "not measured".into(),
    }
}

#[derive(Default)]
struct Frames {
    intervals: Vec<Duration>,
    blank: usize,
    unsharp: usize,
}

impl Frames {
    fn add(&mut self, interval: Duration, shown: Shown) {
        self.intervals.push(interval);
        self.blank += usize::from(shown.blank);
        self.unsharp += usize::from(!shown.complete);
    }

    /// The median, the best of the slowest hundredth, the worst, and how many refreshes of
    /// the display passed without a new frame, taking the median for one refresh.
    fn statistics(&self) -> Option<(Duration, Duration, Duration, usize)> {
        let mut sorted = self.intervals.clone();
        sorted.sort_unstable();
        let median = *sorted.get(sorted.len() / 2)?;
        let slow = sorted[sorted.len() - sorted.len().div_ceil(100)];
        let refreshes = |time: &Duration| {
            (time.as_secs_f64() / median.as_secs_f64().max(0.001)).round() as usize
        };
        let dropped = sorted.iter().map(|t| refreshes(t).saturating_sub(1)).sum();
        Some((median, slow, *sorted.last()?, dropped))
    }

    fn print(&self, label: &str) {
        if let Some((median, slow, worst, dropped)) = self.statistics() {
            println!(
                "{label}: {} frames, median {:.1} ms, slowest 1% from {:.1} ms, worst {:.1} ms, \
                 {dropped} dropped, {} not all sharp, {} partly blank",
                self.intervals.len(),
                milliseconds(median),
                milliseconds(slow),
                milliseconds(worst),
                self.unsharp,
                self.blank
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs it against a viewer that shows everything at once.
    fn actions(tabs: usize, links: usize) -> Vec<Action> {
        run(Bench::new(tabs), links)
    }

    fn run(mut bench: Bench, links: usize) -> Vec<Action> {
        let mut now = Instant::now();
        let (mut actions, mut highlights) = (Vec::new(), 0);
        for _ in 0..10_000 {
            now += Duration::from_millis(10);
            let shown = Shown {
                blank: false,
                sharp_tiles: 5,
                complete: true,
                idle: true,
                indexed: true,
                at_end: true,
                at_start: true,
                pages: 30,
                links,
                targets: links,
                hover: true,
                popup: true,
                highlights,
                saving: false,
            };
            let action = bench.frame(now, shown);
            highlights += usize::from(matches!(action, Action::Highlight { .. }));
            actions.push(action);
            if action == Action::Quit {
                return actions;
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn it_ends_and_follows_links_only_where_there_are_some() {
        let count = |tabs, links, wanted: fn(&Action) -> bool| {
            actions(tabs, links).iter().filter(|a| wanted(a)).count()
        };
        let follow: fn(&Action) -> bool = |action| *action == Action::Follow;
        let back: fn(&Action) -> bool = |action| *action == Action::Back;
        assert_eq!((count(1, 3, follow), count(1, 3, back)), (JUMPS, JUMPS));
        assert_eq!((count(1, 0, follow), count(1, 0, back)), (0, 0));
        let select = |action: &Action| matches!(action, Action::Select(tab) if *tab < 5);
        assert_eq!(count(5, 3, select), 5 + 2 * JUMPS);
    }

    #[test]
    fn each_graph_that_is_opened_is_closed() {
        let actions = run(Bench::of_graph(), 0);
        let count = |wanted: fn(&Action) -> bool| actions.iter().filter(|a| wanted(a)).count();
        assert_eq!(count(|a| matches!(a, Action::OpenGraph { .. })), 2 + GRAPHS);
        assert_eq!(count(|a| matches!(a, Action::CloseGraph)), 2 + GRAPHS);
        let moves = count(|a| matches!(a, Action::MoveGraph(_)));
        assert_eq!(moves, 2 * GRAPH_FRAMES as usize);
        assert_eq!(actions.last(), Some(&Action::Quit));
    }

    #[test]
    fn previews_are_opened_and_closed_only_where_there_are_links() {
        let count = |links, wanted: fn(&Action) -> bool| {
            let actions = run(Bench::of_previews(), links);
            actions.iter().filter(|action| wanted(action)).count()
        };
        let open: fn(&Action) -> bool = |a| matches!(a, Action::Hover(_) | Action::OpenBox(_));
        let close: fn(&Action) -> bool =
            |a| matches!(a, Action::Leave | Action::CloseBox | Action::Pin);
        // The last box stays open.
        assert_eq!(count(3, open), 4 * JUMPS + PREVIEWS + 6);
        assert_eq!(count(3, close), 4 * JUMPS + PREVIEWS + 5);
        assert_eq!(count(0, open), 0);
    }

    #[test]
    fn highlights_are_made_on_all_pages_and_saved() {
        let actions = run(Bench::of_highlights(80), 0);
        let mut made: Vec<_> = actions
            .iter()
            .filter_map(|action| match action {
                Action::Highlight { page, place } => Some((*page, *place)),
                _ => None,
            })
            .collect();
        assert_eq!(made.len(), 80 + SAVES);
        made.sort_unstable();
        made.dedup();
        assert_eq!(made.len(), 80 + SAVES, "each once");
        assert_eq!((made[0], made[89]), ((0, (0, 3)), (29, (2, 3))));
        let saved = actions.iter().filter(|action| **action == Action::Save);
        assert_eq!(saved.count(), 1 + SAVES);
    }

    #[test]
    fn dropped_frames_are_counted_in_refreshes() {
        let mut frames = Frames::default();
        for time in [16; 98].into_iter().chain([33, 66]) {
            frames.add(Duration::from_millis(time), Shown::default());
        }
        let (median, slow, worst, dropped) = frames.statistics().unwrap();
        assert_eq!(median.as_millis(), 16);
        assert_eq!((slow.as_millis(), worst.as_millis()), (66, 66));
        assert_eq!(dropped, 1 + 3);
    }
}
