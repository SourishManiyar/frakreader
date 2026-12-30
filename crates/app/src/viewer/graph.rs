//! What the viewer does with the graph of a result, in the panel and over the pages. What is asked
//! about, the way back and the corrections are those of the list (`viewer/needs.rs`).

use frakreader_analysis::depends::Dependencies;
use frakreader_analysis::graph::Shown;
use frakreader_analysis::layers::Way;
use frakreader_analysis::usages;
use frakreader_model::{Aim, ThingKind};
use iced::keyboard::{self, key::Named};
use iced::time::Instant;
use iced::{Element, Point, Rectangle, Task, Vector};

use super::{Message, Viewer};
use crate::graph::{self, Drawn, Hit, Made};
use crate::graph_view::{self, InGraph, Options};
use crate::menu::Of;
use crate::needs::{self, Known, On};
use crate::page::ZOOM_STEP;
use crate::panel::Kind;
use crate::split::Pane;
use crate::style::Style;
use crate::tab::Tab;
use crate::usages::Topic;

impl Tab {
    pub(super) fn drawn(&self) -> Option<&Drawn> {
        self.needs.as_ref()?.drawn.as_deref()
    }

    fn drawn_mut(&mut self) -> Option<&mut Drawn> {
        self.needs.as_mut()?.drawn.as_deref_mut()
    }

    /// Whether the graph of this tab covers its pages.
    fn has_large_graph(&self) -> bool {
        self.needs
            .as_ref()
            .is_some_and(|asked| asked.large && asked.found.is_some())
    }
}

impl Viewer {
    /// Whether the graph covers the pages of a tab. While something is chosen there they are seen.
    pub(crate) fn is_large(&self, index: usize) -> bool {
        let chooses = self.choosing_now.is_some() && index == self.active;
        self.tabs[index].has_large_graph() && !chooses
    }

    /// Whether the panel shows the graph. While that is large, the panel has the list.
    fn has_graph_in_panel(&self) -> bool {
        self.prefs.graph
            && self.side_widths().1 > 0.0
            && self.panel.kind == Kind::Needs
            && !self.tab().has_large_graph()
    }

    /// Whether the graph of the active tab is seen anywhere.
    pub(super) fn shows_graph(&self) -> bool {
        self.has_graph_in_panel() || self.is_large(self.active)
    }

    /// Whether the graph has the keyboard.
    pub(crate) fn is_in_graph(&self) -> bool {
        self.shows_graph() && self.is_in_needs()
    }

    pub(super) fn graph_options(&self, index: usize) -> Options {
        Options {
            shown: self.graph_shown,
            key: self.graph_key,
            keyboard: index == self.active && self.is_in_needs(),
            wheel_speed: self.prefs.wheel_speed,
        }
    }

    /// Makes the graphs that are to be seen, if anything that they show has changed, and drops those
    /// that are not.
    pub(super) fn prepare_graphs(&mut self) {
        if self.tabs.iter().all(|tab| tab.needs.is_none()) {
            return;
        }
        let style = self.style();
        let partner = self.partner();
        for index in 0..self.tabs.len() {
            let is_active = index == self.active;
            let is_large = self.tabs[index].has_large_graph();
            let seen = is_large && (is_active || partner == Some(index))
                || is_active && self.has_graph_in_panel();
            let shown = self.graph_shown;
            let tab = &mut self.tabs[index];
            let number = tab.index_number;
            // Without what is in the tab nothing else can be borrowed from it.
            let Some(mut asked) = tab.needs.take() else {
                continue;
            };
            match (&mut asked.found, tab.ready_index()) {
                (Some(found), Some(paper)) if seen => {
                    let made = Made {
                        top: found.top,
                        shown,
                        index: number,
                        scale: style.letters(1.0),
                        font: style.font,
                    };
                    let old = asked.drawn.take();
                    let mut drawn = match old {
                        Some(old) if *old.made() == made => old,
                        old => {
                            let start = Instant::now();
                            let measure = graph_view::measure(style);
                            let new = Drawn::new(paper, found, made, &measure, old.as_deref());
                            if self.timings {
                                let (boxes, arrows) = (new.sizes.len(), new.graph.arrows.len());
                                let took = start.elapsed();
                                println!("graph: {took:.1?}, {boxes} boxes, {arrows} arrows");
                            }
                            found.learn(&new.graph);
                            Box::new(new)
                        }
                    };
                    // The keyboard is somewhere from the start: where it was in the list, or at the top.
                    if let (Some(row), None) = (asked.cursor, drawn.chosen) {
                        let on = found.need(row).map(|need| &need.on);
                        let at = on.filter(|_| row > 0).and_then(|on| drawn.number(on));
                        drawn.chosen = Some(at.unwrap_or(0));
                    }
                    asked.drawn = Some(drawn);
                }
                _ => asked.drawn = None,
            }
            tab.needs = Some(asked);
        }
    }

    /// The graph in the window, in logical pixels, moved there from its own view.
    fn in_window(drawn: &Drawn, bounds: Rectangle) -> Rectangle {
        bounds + Vector::new(drawn.corner.x, drawn.corner.y)
    }

    /// What only looks at the graph. It does not take the keyboard from the other side.
    pub(super) fn look_at_graph(&mut self, action: InGraph) {
        let Some(drawn) = self.tab_mut().drawn_mut() else {
            return;
        };
        match action {
            InGraph::Space(bounds) => {
                drawn.corner = bounds.position();
                drawn.resize(bounds.size());
            }
            InGraph::Point(hit) => {
                drawn.hovered = hit;
                self.rest_on(hit);
                return;
            }
            InGraph::Move(by) => drawn.move_by(by),
            InGraph::Zoom(factor, at) => drawn.zoom_by(factor, at),
            _ => return,
        }
        // What is under the cursor now comes with the next frame.
        self.rest_on(None);
    }

    /// The preview of what is in the box under the cursor.
    fn rest_on(&mut self, hit: Option<Hit>) {
        let tab = self.tab();
        let place = tab.drawn().and_then(|drawn| {
            let Some(Hit::Box(at)) = hit else { return None };
            let link = tab.own_link(needs::topic(drawn.on(at)?))?;
            Some((link, Self::in_window(drawn, drawn.bounds(at)?)))
        });
        let place = place.filter(|_| self.prefs.hover_previews && !self.pressed);
        let was_here = self.pane.beside.take().is_some();
        match place {
            Some((link, bounds)) => {
                self.pane.beside = Some(bounds);
                self.pane.hover.point(Some(link), Instant::now());
            }
            // The cursor may be on a link of the page by now.
            None if was_here => drop(self.pane.hover.point(None, Instant::now())),
            None => {}
        }
    }

    pub(super) fn in_graph(&mut self, action: InGraph) -> Task<Message> {
        match action {
            InGraph::Space(_) | InGraph::Point(_) | InGraph::Move(_) | InGraph::Zoom(..) => {
                self.look_at_graph(action);
            }
            InGraph::All => {
                if let Some(drawn) = self.tab_mut().drawn_mut() {
                    drawn.show_all();
                }
                self.rest_on(None);
            }
            InGraph::Click(Hit::Arrow(arrow)) => {
                self.graph_key = false;
                if let Some(drawn) = self.tab_mut().drawn_mut() {
                    if drawn.open == Some(arrow) {
                        drawn.open = None;
                    } else {
                        drawn.open_arrow(arrow);
                    }
                }
            }
            InGraph::Click(Hit::Box(at)) => {
                // The mouse takes over from the keyboard.
                self.leave_needs();
                self.go_to_box(at);
            }
            InGraph::Show(Hit::Box(at)) => {
                let topic = self.tab().drawn().and_then(|drawn| drawn.on(at));
                let topic = topic.map(needs::topic);
                if let Some(link) = topic.and_then(|topic| self.tab().own_link(topic)) {
                    self.show_in_box(link);
                }
            }
            InGraph::Show(Hit::Arrow(arrow)) => {
                return self.in_menu(crate::menu::InMenu::Open(Of::Arrow(arrow)));
            }
            InGraph::Papers => self.graph_shown.papers = !self.graph_shown.papers,
            InGraph::Formulas => self.graph_shown.formulas = !self.graph_shown.formulas,
            InGraph::Key => {
                self.graph_key = !self.graph_key;
                self.close_arrow();
            }
            InGraph::Large => return self.toggle_large(),
            InGraph::Sentence(number) => {
                let index = self.tab().ready_index();
                let mention = index.and_then(|index| index.mentions.get(number));
                let place = mention.and_then(|mention| mention.places.first().copied());
                if let Some(place) = place {
                    self.go_to_place(place);
                }
            }
            InGraph::CloseArrow => {
                self.close_arrow();
            }
        }
        Task::none()
    }

    /// Goes to what a box stands for, in the paper.
    fn go_to_box(&mut self, at: usize) {
        let tab = self.tab_mut();
        let on = tab.drawn().and_then(|drawn| drawn.on(at)).cloned();
        let index = tab.ready_index();
        let place = on.and_then(|on| needs::start_of(index?, &on));
        if let Some(drawn) = tab.drawn_mut() {
            drawn.chosen = Some(at);
        }
        if let Some(place) = place {
            self.go_to_place(place);
        }
    }

    /// Hides the sentences of an arrow. Returns whether they were there.
    pub(super) fn close_arrow(&mut self) -> bool {
        let drawn = self.tab_mut().drawn_mut();
        drawn.is_some_and(|drawn| drawn.open.take().is_some())
    }

    /// The pages come back as they were. Returns whether the graph covered them.
    pub(super) fn leave_large(&mut self) -> bool {
        let is_large = self.is_large(self.active);
        if let Some(asked) = self.tab_mut().needs.as_mut().filter(|_| is_large) {
            asked.large = false;
            asked.drawn = None;
            self.rest_on(None);
        }
        is_large
    }

    /// Lets the graph cover the pages, or gives them back. If the box shows another result, the graph
    /// is of that.
    fn toggle_large(&mut self) -> Task<Message> {
        if self.leave_large() {
            return Task::none();
        }
        if self.choosing_now.is_some() {
            return Task::none();
        }
        self.ask_needs();
        if !matches!(self.tab().known_needs(), Known::Found(..)) {
            // The panel says why there is nothing to see.
            return self.find_needs(false);
        }
        self.rest_on(None);
        if let Some(asked) = &mut self.tab_mut().needs {
            asked.large = true;
            // It gets another space.
            asked.drawn = None;
            asked.cursor = asked.cursor.or(Some(0));
        }
        self.tab_mut().popup = None;
        Task::none()
    }

    /// For measuring: the graph of the result that depends on most.
    pub(super) fn open_largest_graph(&mut self, all: bool) {
        let tab = self.tab();
        let Some(index) = tab.ready_index() else {
            return;
        };
        let depends = Dependencies::new(index);
        let most = (0..index.things.len())
            .filter(|thing| index.things[*thing].kind == ThingKind::Result)
            .max_by_key(|thing| depends.tree(index, *thing).len());
        let link = most.and_then(|thing| tab.own_link(Topic::Thing(thing)));
        if let Some(link) = link {
            self.graph_shown = Shown {
                papers: all,
                formulas: all,
            };
            self.ask_about(link);
            if let Some(asked) = &mut self.tab_mut().needs {
                asked.large = true;
            }
        }
    }

    /// For measuring: zooms in and out again, and moves meanwhile.
    pub(super) fn move_graph(&mut self, frame: u32) {
        let up = (frame / 50).is_multiple_of(2);
        let factor = if up { 1.02 } else { 1.0 / 1.02 };
        let by = if up { 3.0 } else { -3.0 };
        self.look_at_graph(InGraph::Zoom(factor, Point::new(400.0, 300.0)));
        self.look_at_graph(InGraph::Move(Vector::new(by, by)));
    }

    /// The one that the command line asks for.
    pub(super) fn show_first_graph(&mut self, id: super::DocumentId) {
        if self.tab().id != id {
            return;
        }
        let Some(name) = self.graph_of.take() else {
            return;
        };
        let tab = self.tab();
        let known = tab.ready_index().and_then(|index| {
            let is_it = |thing: &usize| {
                let own = usages::name(index, &Aim::Thing(*thing));
                own.eq_ignore_ascii_case(name.trim())
            };
            (0..index.things.len()).find(is_it)
        });
        let link = known.and_then(|thing| tab.own_link(Topic::Thing(thing)));
        let Some(link) = link else {
            self.notice = Some(format!("“{name}” was not found in this paper."));
            return;
        };
        self.ask_about(link);
        if let Some(asked) = &mut self.tab_mut().needs {
            asked.large = true;
        }
    }

    /// Shows what is needed as a graph from now on, or as a list.
    pub(super) fn choose_graph(&mut self, graph: bool) -> Task<Message> {
        self.prefs.graph = graph;
        if graph {
            self.leave_large();
            return Task::none();
        }
        let keyboard = self.is_in_needs();
        if let Some(asked) = &mut self.tab_mut().needs {
            let chosen = asked.drawn.as_ref().and_then(|drawn| {
                let on = drawn.on(drawn.chosen?)?;
                asked.found.as_ref()?.first_row_of(on)
            });
            if keyboard {
                asked.cursor = Some(chosen.unwrap_or(0));
            }
        }
        self.scroll_needs()
    }

    /// The box that T and C are about: the one under the cursor, or else that at the keyboard.
    fn meant(&self) -> Option<Hit> {
        let drawn = self.tab().drawn().filter(|_| self.shows_graph())?;
        let chosen = drawn.chosen.filter(|_| self.is_in_needs());
        let open = drawn.open.map(Hit::Arrow);
        drawn.hovered.or(open).or(chosen.map(Hit::Box))
    }

    /// Puts the result that is meant at the top. Nothing if the graph is not what is meant.
    pub(super) fn new_top_in_graph(&mut self) -> Option<Task<Message>> {
        let Hit::Box(at) = self.meant()? else {
            return None;
        };
        let top = self.tab().drawn()?.result(at)?;
        Some(self.put_at_top(top))
    }

    pub(super) fn graph_menu(&self) -> Option<Of> {
        Some(match self.meant()? {
            Hit::Box(at) => Of::Box(at),
            Hit::Arrow(arrow) => Of::Arrow(arrow),
        })
    }

    /// The upper right corner of a menu: at the box, or in the middle of the arrow.
    pub(super) fn menu_in_graph(&self, of: Of) -> Option<Point> {
        let drawn = self.tab().drawn()?;
        let at = match of {
            Of::Box(at) => {
                let bounds = drawn.bounds(at)?;
                Point::new(bounds.x + bounds.width, bounds.y + bounds.height + 4.0)
            }
            Of::Arrow(arrow) => {
                let line = drawn.layers.lines.get(arrow)?;
                let middle = line.get(line.len() / 2)?;
                drawn.sight.to_view(*middle) + Vector::new(8.0, 8.0)
            }
            _ => return None,
        };
        let inside = Point::new(
            at.x.clamp(0.0, drawn.view.width),
            at.y.clamp(0.0, drawn.view.height),
        );
        Some(inside + Vector::new(drawn.corner.x, drawn.corner.y))
    }

    /// A key while the keyboard is in the graph. Nothing if it means nothing there.
    pub(super) fn graph_key(&mut self, key: &keyboard::Key) -> Option<Task<Message>> {
        let way = match key.as_ref() {
            keyboard::Key::Named(Named::ArrowUp) => Way::Up,
            keyboard::Key::Named(Named::ArrowDown) => Way::Down,
            keyboard::Key::Named(Named::ArrowLeft) => Way::Left,
            keyboard::Key::Named(Named::ArrowRight) => Way::Right,
            keyboard::Key::Named(Named::Enter) => {
                let at = self.tab().drawn()?.chosen?;
                self.go_to_box(at);
                return Some(Task::none());
            }
            keyboard::Key::Named(Named::Backspace) => {
                return Some(self.in_needs(needs::InNeeds::Back));
            }
            keyboard::Key::Character("f") => return Some(self.in_graph(InGraph::All)),
            _ => return None,
        };
        let drawn = self.tab_mut().drawn_mut()?;
        let to = drawn.step(way);
        (drawn.chosen, drawn.open) = (Some(to), None);
        drawn.bring(to);
        Some(Task::none())
    }

    /// Ctrl with plus, minus or 0 while the keyboard is in the graph. Returns whether it was one.
    pub(super) fn zoom_graph(&mut self, key: &keyboard::Key) -> bool {
        if !self.is_in_graph() {
            return false;
        }
        let Some(drawn) = self.tab_mut().drawn_mut() else {
            return false;
        };
        let middle = Point::new(drawn.view.width / 2.0, drawn.view.height / 2.0);
        let factor = match key.as_ref() {
            keyboard::Key::Character("+" | "=") => ZOOM_STEP as f32,
            keyboard::Key::Character("-") => 1.0 / ZOOM_STEP as f32,
            keyboard::Key::Character("0") => 1.0 / drawn.sight.zoom,
            _ => return false,
        };
        drawn.zoom_by(factor, middle);
        true
    }

    /// Where the boxes are in the window that stand out in the graph of a tab, but the one under the
    /// cursor.
    pub(super) fn neighbours(&self, index: usize) -> Vec<Rectangle> {
        let Some(drawn) = self.tabs[index].drawn() else {
            return Vec::new();
        };
        let boxes = drawn
            .standing_out(false)
            .map_or(Vec::new(), |out| out.boxes);
        let own = |at: &usize| boxes[*at] && drawn.hovered != Some(Hit::Box(*at));
        (0..boxes.len())
            .filter(own)
            .filter_map(|at| Some(Self::in_window(drawn, drawn.bounds(at)?)))
            .collect()
    }

    /// Where a result, a formula or an entry is in the graph that covers the pages of a tab.
    pub(super) fn box_in_large_graph(
        &self,
        index: usize,
        topic: Option<Topic>,
    ) -> Option<Rectangle> {
        let drawn = self.tabs[index].drawn().filter(|_| self.is_large(index))?;
        let mut boxes = drawn.graph.boxes.iter();
        let at = boxes.position(|on| Some(needs::topic(on)) == topic)?;
        Some(Self::in_window(drawn, drawn.bounds(at)?))
    }

    /// What else there is to say about the box that a preview belongs to.
    pub(super) fn words_of_box(&self, index: usize, pane: &Pane) -> Option<String> {
        pane.beside?;
        let tab = &self.tabs[index];
        let (paper, drawn) = (tab.ready_index()?, tab.drawn()?);
        let Some(Hit::Box(at)) = drawn.hovered else {
            return None;
        };
        let mut words = Vec::new();
        if let On::Result(of) = drawn.on(at)? {
            let found = tab.found_needs()?;
            match needs::proofs_of_result(paper, found, *of).as_slice() {
                [] => words.push("no proof found".to_owned()),
                [proof, ..] => {
                    let page = paper.proofs[*proof].start.page + 1;
                    words.push(format!("proof on p. {page}"));
                }
            }
            let hidden = drawn.graph.hidden.get(at).copied().unwrap_or_default();
            let hidden = graph::hidden_words(hidden);
            if !hidden.is_empty() {
                words.push(format!("not drawn: {}", hidden.join(", ")));
            }
        }
        (!words.is_empty()).then(|| words.join(" · "))
    }

    /// The graph over the pages of a tab.
    pub(crate) fn large_graph<'a>(
        &'a self,
        style: &Style,
        index: usize,
        width: f32,
    ) -> Option<Element<'a, Message>> {
        if !self.is_large(index) {
            return None;
        }
        let Known::Found(paper, asked, found) = self.tabs[index].known_needs() else {
            return None;
        };
        let options = self.graph_options(index);
        let drawn = asked.drawn.as_deref()?;
        Some(graph_view::large(
            style, paper, found, drawn, width, options,
        ))
    }
}

#[cfg(test)]
mod tests;
