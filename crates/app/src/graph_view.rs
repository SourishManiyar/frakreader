//! What the graph of a result looks like: the boxes, which are drawn here and take the mouse, the
//! arrows below them (`strokes.rs`), the buttons, the sentences of an arrow, and the key to the signs.

use std::sync::Arc;

use frakreader_analysis::graph::Shown;
use frakreader_model::Index;
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, renderer, text as advanced};
use iced::widget::{
    button, column, container, opaque, row, scrollable, shader, space, stack, text,
};
use iced::{
    Background, Center, Color, Element, Event, Fill, Length, Padding, Point, Rectangle, Shadow,
    Size, Theme, Vector, border, keyboard, mouse, window,
};

use crate::graph::{self, Drawn, Hit, Label, Said, Signs, Standing};
use crate::inferred::CORRECTED;
use crate::menu::InMenu;
use crate::needs::{self, Found, On, State};
use crate::page::{WHEEL_LINE, ZOOM_STEP};
use crate::strokes::Strokes;
use crate::style::{Icon, Style, mix};
use crate::usages::Excerpt;
use crate::viewer::{Message, acts_of_row};

/// The heights of the buttons below the graph, and of the bar above the large one.
const TOOLS: f32 = 30.0;
const BAR: f32 = 42.0;
/// The side of a button there.
/// How far the mouse must move with the button held to drag the graph, and not to click.
const SLACK: f32 = 4.0;
/// The widest that the sentences of an arrow and the key get.
const CARD: f32 = 420.0;
/// The size of a sample in the key.
const SAMPLE: Size = Size::new(46.0, 18.0);
/// Two fingers on a touchpad zoom by a step in so many pixels.
const ZOOM_PIXELS: f32 = 60.0;

/// What is done in the graph. Points are in its view, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InGraph {
    /// It has this place in the window.
    Space(Rectangle),
    /// The cursor is on this now, or on nothing.
    Point(Option<Hit>),
    /// A click goes to a box, or shows the sentences of an arrow.
    Click(Hit),
    /// A right click opens the box of what the preview shows.
    Show(Hit),
    Move(Vector),
    Zoom(f32, Point),
    /// Shows all of it.
    All,
    Papers,
    Formulas,
    /// Shows or hides what the signs mean.
    Key,
    /// Lets it cover the pages, or gives them back.
    Large,
    /// Goes to a reference, by its number in the index.
    Sentence(usize),
    CloseArrow,
}

/// How the graph is shown, besides what [`Drawn`] says.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub shown: Shown,
    pub key: bool,
    /// It has the keyboard.
    pub keyboard: bool,
    pub wheel_speed: f32,
}

fn act(action: InGraph) -> Message {
    Message::InGraph(action)
}

/// The least width of a panel that has room for the words "List" and "Graph".
const WITH_WORDS: f32 = 330.0;

/// How wide that choice is in a panel of this width, rather too much than too little.
pub fn choice_width(style: &Style, width: f32) -> f32 {
    if width >= style.letters(WITH_WORDS) {
        style.letters(72.0) + 4.0 * style.size(Style::BESIDE) + 6.0
    } else {
        2.0 * style.small_side()
    }
}

/// The choice between the list and the graph.
pub fn choice<'a>(style: &Style, graph: bool, width: f32) -> Element<'a, Message> {
    let choices = [("List", Icon::List, false), ("Graph", Icon::Graph, true)];
    if width >= style.letters(WITH_WORDS) {
        let named = choices.map(|(name, _, value)| (name, value));
        return style.choice(named, Some(graph), Message::NeedsAsGraph);
    }
    let buttons = choices.map(|(name, icon, value)| {
        let choose = Message::NeedsAsGraph(value);
        style.small_button(icon, name, Some(choose), graph == value)
    });
    row(buttons).into()
}

/// A line from left to right between two parts.
fn rule<'a>(style: &Style) -> Element<'a, Message> {
    let line = container(space()).width(Fill).height(1);
    line.style(style.filled(style.colours.line)).into()
}

/// The graph below the name of the result, with its buttons.
pub fn in_panel<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    drawn: &'a Drawn,
    width: f32,
    options: Options,
) -> Element<'a, Message> {
    let toggles = toggles(style, options.shown, width < style.letters(200.0));
    let buttons = buttons(style, options, false);
    let tools: Element<'_, Message> = if width < style.letters(290.0) {
        column![toggles, buttons].align_x(Center).into()
    } else {
        row![toggles, space().width(Fill), buttons]
            .align_y(Center)
            .into()
    };
    let tools = container(tools).padding([3, 8]).width(Fill);
    column![
        rule(style),
        scene(style, index, found, drawn, options),
        rule(style),
        tools
    ]
    .into()
}

/// The least width in which everything in the bar above the large graph stands in one row.
const ONE_ROW: f32 = 560.0;

/// A name in the stronger font, as much of it as there is room for.
pub fn shortened(style: &Style, name: &str, room: f32) -> String {
    let measure = measure(*style);
    let size = style.letters(graph::NAME);
    graph::cut(name, room.max(0.0), &|text| measure(text, size, true))
}

/// The graph over the pages of a side of the window.
pub fn large<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    drawn: &'a Drawn,
    width: f32,
    options: Options,
) -> Element<'a, Message> {
    let side = style.small_side();
    let back = Message::InNeeds(needs::InNeeds::Back);
    let back = found.can_go_back().then_some(back);
    let back = style.small_button(Icon::Back, "Back (Backspace)", back, false);
    let wide = width >= style.letters(ONE_ROW);
    let used = if wide { style.letters(330.0) } else { 0.0 };
    let room = width - used - side - 40.0;
    let name = needs::short_name_of_top(style, index, found, room);
    let name = style.strong(name);
    let name = container(name.wrapping(text::Wrapping::None))
        .width(Fill)
        .clip(true);
    let height = style.height(BAR);
    let head = row![back, name].spacing(8).align_y(Center).height(height);
    let toggles = toggles(style, options.shown, width < style.letters(290.0));
    let buttons = buttons(style, options, true);
    let bar: Element<'_, Message> = if !wide {
        let tools = row![toggles, space().width(Fill), buttons].align_y(Center);
        column![head, container(tools).padding([3, 0])].into()
    } else {
        row![head, toggles, buttons]
            .spacing(12)
            .align_y(Center)
            .into()
    };
    let content = column![
        container(bar).padding([0, 10]).width(Fill),
        rule(style),
        scene(style, index, found, drawn, options)
    ];
    let whole = container(content)
        .width(Fill)
        .height(Fill)
        .style(style.filled(style.colours.panel));
    opaque(whole)
}

/// Whether papers and formulas are drawn as well.
fn toggles<'a>(style: &Style, shown: Shown, narrow: bool) -> Element<'a, Message> {
    let height = style.height(TOOLS - 4.0);
    let papers = style.check("Papers", shown.papers, |_| act(InGraph::Papers));
    let formulas = style.check("Formulas", shown.formulas, |_| act(InGraph::Formulas));
    let both = [papers, formulas].map(|one| container(one).center_y(height).into());
    if narrow {
        column(both).into()
    } else {
        row(both).spacing(14).into()
    }
}

fn buttons<'a>(style: &Style, options: Options, is_large: bool) -> Element<'a, Message> {
    let hinted = |icon, message, on, words: &'static str| {
        style.small_button(icon, words, Some(act(message)), on)
    };
    let (large, words) = if is_large {
        (Icon::Close, "Back to the pages (G)")
    } else {
        (Icon::Enlarge, "Large, over the pages (G)")
    };
    row![
        hinted(Icon::Key, InGraph::Key, options.key, "What the signs mean"),
        hinted(Icon::Whole, InGraph::All, false, "See all of it (F)"),
        hinted(large, InGraph::Large, false, words),
    ]
    .spacing(2)
    .into()
}

/// The graph itself with what lies over it.
fn scene<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    drawn: &'a Drawn,
    options: Options,
) -> Element<'a, Message> {
    let colours = style.colours;
    let ink = mix(colours.panel, colours.soft, 0.8);
    let faint = mix(colours.panel, colours.soft, 0.22);
    let strokes = drawn.strokes(options.keyboard, [ink, colours.accent, faint]);
    let arrows = shader(Strokes(Arc::new(strokes))).width(Fill).height(Fill);
    let boxes = Element::new(Boxes {
        drawn,
        style: *style,
        options,
    });
    let over = if let Some(arrow) = drawn.open {
        let card = arrow_card(style, index, found, drawn, arrow);
        let at = if drawn.card_above {
            container(card).align_top(Fill)
        } else {
            container(card).align_bottom(Fill)
        };
        at.center_x(Fill).padding(8).into()
    } else if options.key {
        let key = container(key(style)).align_bottom(Fill).padding(8);
        key.width(Fill).into()
    } else {
        Element::from(space())
    };
    // Its place stays the same whether anything is over it or not, as Iced goes by that.
    stack![arrows, boxes, over]
        .width(Fill)
        .height(Fill)
        .clip(true)
        .into()
}

/// The sentences that an arrow stands for, and what can be put right.
fn arrow_card<'a>(
    style: &Style,
    index: &Index,
    found: &Found,
    drawn: &Drawn,
    arrow: usize,
) -> Element<'a, Message> {
    let (Some((from, to)), Some(need), Some(row)) =
        (drawn.ends(arrow), drawn.graph.need(arrow), drawn.row(arrow))
    else {
        return space().into();
    };
    let name = |at: usize| {
        drawn
            .on(at)
            .map_or(String::new(), |on| needs::name(index, on))
    };
    let title = style.strong(format!("{} needs {}", name(from), name(to)));
    let close = Some(act(InGraph::CloseArrow));
    let close = style.small_button(Icon::Close, "Close (Esc)", close, false);
    let word = match drawn.signs[arrow].said {
        Said::Inferred => Some(style.tag("Inferred")),
        Said::Corrected => Some(style.corrected()),
        Said::Paper | Said::Added => None,
    };
    let remarks = style.note(needs::remarks(index, found, need, State::Empty));
    let acts = |row| {
        let acts = acts_of_row(found, row).into_iter();
        let words = acts.map(|act| {
            let word = style.text(act.label()).size(style.letters(13.0));
            // In a narrow panel it takes two lines.
            let word = button(word.color(style.colours.accent))
                .on_press(Message::InMenu(InMenu::Choose(act)))
                .padding(style.around_word(13.0, 6.0));
            style.reached(word.style(style.plain(false)), true)
        });
        column(words)
    };
    let several = need.mentions.len() > 1;
    let sentences = need.mentions.iter().filter_map(|number| {
        let own = index.mentions.get(*number)?;
        let room = drawn.view.width.min(CARD) - 52.0;
        let words = Excerpt::new(style, own, 12.5, room);
        let go = button(column![words.view(style)])
            .on_press(act(InGraph::Sentence(*number)))
            .padding([4, 6])
            .width(Fill)
            .style(style.plain(false));
        let go = style.reached(go, true);
        let own = needs::Row::Sentence {
            mention: *number,
            depth: 0,
        };
        Some(column![go].push(several.then(|| acts(own))).into())
    });
    let content = column![
        row![container(title).width(Fill), close].spacing(6),
        row![].push(word).push(remarks).spacing(8).align_y(Center),
    ]
    .extend(sentences)
    .push(acts(row))
    .spacing(3)
    .padding(Padding {
        left: 12.0,
        right: 8.0,
        top: 8.0,
        bottom: 8.0,
    });
    let content = scrollable(content.width(Fill)).style(style.scroll());
    let card = container(content)
        .max_width(CARD)
        .max_height((0.62 * drawn.view.height).max(60.0))
        .style(style.card());
    opaque(card)
}

/// What the shapes, lines and marks mean.
fn key<'a>(style: &Style) -> Element<'a, Message> {
    let line = |signs: Signs, words: &'static str| {
        let mut strokes = Vec::new();
        let middle = SAMPLE.height / 2.0;
        let points = [
            Point::new(3.0, middle),
            Point::new(SAMPLE.width - 4.0, middle),
        ];
        graph::draw_arrow(&points, signs, (1.0, 1.0), style.colours.ink, &mut strokes);
        let sample = shader(Strokes(Arc::new(strokes)))
            .width(SAMPLE.width)
            .height(SAMPLE.height);
        (sample.into(), words)
    };
    let shape = |on: &On, words: &'static str| {
        // About half as high as a box.
        let radius = 0.5 * radius(on);
        let colours = style.colours;
        let sample = container(space()).width(26).height(15);
        let sample = sample.style(move |_| container::Style {
            border: border::rounded(radius).width(1).color(colours.soft),
            ..container::Style::default()
        });
        let sample = container(sample).center_x(SAMPLE.width);
        (Element::<Message>::from(sample), words)
    };
    let said = |said| Signs {
        broken: false,
        said,
    };
    let broken = Signs {
        broken: true,
        said: Said::Paper,
    };
    let rows = [
        line(
            said(Said::Paper),
            "The proof refers to it, with a link of the paper",
        ),
        line(said(Said::Inferred), "The same, inferred"),
        line(said(Said::Corrected), CORRECTED),
        line(said(Said::Added), "Added by you"),
        line(broken, "Only the statement refers to it"),
        shape(&On::Result(0), "Result"),
        shape(&On::Other(0), "Formula"),
        shape(&On::Paper(0, String::new()), "Paper"),
    ];
    let rows = rows.map(|(sample, words): (Element<'_, Message>, _)| {
        row![sample, style.note(words)]
            .spacing(10)
            .align_y(Center)
            .into()
    });
    let hidden = style.note("“+ 2 papers”: so much more it needs that is not drawn");
    let content = column(rows).push(hidden).spacing(4).padding([10, 12]);
    let content = scrollable(content).style(style.scroll());
    opaque(container(content).style(style.card()))
}

/// The corners of a box tell what it is.
fn radius(on: &On) -> f32 {
    match on {
        On::Result(_) => 7.0,
        On::Other(_) => 18.0,
        On::Paper(..) => 1.5,
    }
}

/// How wide a text is, in the font of the window.
pub fn measure(style: Style) -> impl Fn(&str, f32, bool) -> f32 {
    move |content, size, strong| {
        use advanced::Paragraph as _;
        let text = letters(&style, content, size, strong, Size::INFINITE);
        iced::advanced::graphics::text::Paragraph::with_text(text).min_width()
    }
}

fn letters<'t>(
    style: &Style,
    content: &'t str,
    size: f32,
    strong: bool,
    bounds: Size,
) -> advanced::Text<&'t str> {
    advanced::Text {
        content,
        bounds,
        size: size.into(),
        line_height: advanced::LineHeight::Relative(graph::LINE),
        font: if strong {
            style.strong_font()
        } else {
            style.font
        },
        // Without an end there is no middle.
        align_x: if bounds.width.is_finite() {
            advanced::Alignment::Center
        } else {
            advanced::Alignment::Default
        },
        align_y: iced::alignment::Vertical::Top,
        shaping: advanced::Shaping::Auto,
        wrapping: advanced::Wrapping::None,
    }
}

/// The boxes, and everything that the mouse does.
struct Boxes<'a> {
    drawn: &'a Drawn,
    style: Style,
    options: Options,
}

#[derive(Default)]
struct Mouse {
    /// Where the button went down and where the cursor was last, while it is held.
    held: Option<(Point, Point)>,
    /// It is being dragged.
    moving: bool,
    click: Option<iced::advanced::mouse::Click>,
    modifiers: keyboard::Modifiers,
}

impl Boxes<'_> {
    fn hit(&self, cursor: mouse::Cursor, bounds: Rectangle) -> Option<Hit> {
        self.drawn.hit(cursor.position_in(bounds)?)
    }

    fn wheel(&self, delta: mouse::ScrollDelta, held: keyboard::Modifiers, at: Point) -> InGraph {
        let line = WHEEL_LINE * self.options.wheel_speed;
        let (x, y, step) = match delta {
            mouse::ScrollDelta::Lines { x, y } => (x * line, y * line, line),
            mouse::ScrollDelta::Pixels { x, y } => (x, y, ZOOM_PIXELS),
        };
        if held.control() {
            return InGraph::Zoom((ZOOM_STEP as f32).powf(y / step), at);
        }
        // Shift turns a plain wheel sideways.
        InGraph::Move(if held.shift() && x == 0.0 {
            Vector::new(y, 0.0)
        } else {
            Vector::new(x, y)
        })
    }

    fn colours(&self, at: usize, standing: Option<&Standing>) -> Paint {
        let colours = self.style.colours;
        let out = standing.is_some_and(|out| out.boxes[at]);
        let back = !out && standing.is_some_and(|out| out.rest_steps_back);
        let fade = |colour: Color| {
            if back {
                mix(colours.panel, colour, 0.4)
            } else {
                colour
            }
        };
        let top = at == 0;
        let chosen = self.drawn.chosen == Some(at);
        Paint {
            background: fade(if top {
                colours.accent_soft
            } else {
                colours.raised
            }),
            line: fade(if chosen || out || top {
                colours.accent
            } else {
                colours.edge
            }),
            thick: match (chosen, out || top) {
                (true, _) => 2.5,
                (false, true) => 1.5,
                (false, false) => 1.0,
            },
            // Letters can be read also in what steps back.
            ink: if back { colours.soft } else { colours.ink },
            soft: colours.soft,
        }
    }

    fn write(
        &self,
        renderer: &mut iced::Renderer,
        label: &Label,
        bounds: Rectangle,
        paint: &Paint,
        clip: Rectangle,
    ) {
        let scale = self.drawn.sight.zoom * self.drawn.made().scale;
        let line = |size: f32| size * scale * graph::LINE;
        let small = label.small().count() as f32;
        // In the middle, whatever was rounded.
        let height = line(graph::NAME) + small * line(graph::SMALL);
        let mut at = Point::new(bounds.center_x(), bounds.y + (bounds.height - height) / 2.0);
        let mut write = |words: &str, size: f32, strong: bool, colour: Color| {
            // What is too small to be seen as letters is left out.
            if size * scale >= 2.5 {
                let text = letters(&self.style, words, size * scale, strong, bounds.size());
                let text = text.with_content(words.to_owned());
                advanced::Renderer::fill_text(renderer, text, at, colour, clip);
            }
            at.y += line(size);
        };
        write(&label.name, graph::NAME, true, paint.ink);
        for words in label.small() {
            write(words, graph::SMALL, false, paint.soft);
        }
    }
}

struct Paint {
    background: Color,
    line: Color,
    thick: f32,
    ink: Color,
    soft: Color,
}

impl Widget<Message, Theme, iced::Renderer> for Boxes<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Mouse>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Mouse::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Fill, Fill)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &iced::Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let state: &mut Mouse = tree.state.downcast_mut();
        let bounds = layout.bounds();
        if let Event::Window(window::Event::RedrawRequested(_)) = event {
            let known = Rectangle::new(self.drawn.corner, self.drawn.view);
            if known != bounds {
                shell.publish(act(InGraph::Space(bounds)));
                return;
            }
        }
        // The graph may also move under a cursor that stays where it is.
        if let Event::Window(window::Event::RedrawRequested(_))
        | Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) = event
        {
            if let (Some((start, last)), Some(at)) = (state.held, cursor.position()) {
                state.moving |= at.distance(start) > SLACK;
                if state.moving && at != last {
                    state.held = Some((start, at));
                    shell.publish(act(InGraph::Move(at - last)));
                    shell.capture_event();
                }
            }
            let hovered = self.hit(cursor, bounds).filter(|_| !state.moving);
            if hovered != self.drawn.hovered {
                shell.publish(act(InGraph::Point(hovered)));
            }
            return;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let hit = self.hit(cursor, bounds);
                match button {
                    mouse::Button::Left => {
                        use iced::advanced::mouse::{Click, click::Kind};
                        let click = Click::new(at, mouse::Button::Left, state.click);
                        state.click = Some(click);
                        (state.held, state.moving) = (Some((at, at)), false);
                        if click.kind() == Kind::Double && hit.is_none() {
                            shell.publish(act(InGraph::All));
                        }
                        shell.capture_event();
                    }
                    // Beside them it only closes a box, as everywhere.
                    mouse::Button::Right => {
                        if let Some(hit) = hit {
                            shell.publish(act(InGraph::Show(hit)));
                            shell.capture_event();
                        }
                    }
                    _ => {}
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some((start, _)) = state.held.take() else {
                    return;
                };
                if !std::mem::take(&mut state.moving) {
                    let at = start - Vector::new(bounds.x, bounds.y);
                    shell.publish(match self.drawn.hit(at) {
                        Some(hit) => act(InGraph::Click(hit)),
                        None => act(InGraph::CloseArrow),
                    });
                    shell.capture_event();
                }
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if let Some(at) = cursor.position_in(bounds) {
                    shell.publish(act(self.wheel(*delta, state.modifiers, at)));
                    shell.capture_event();
                }
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &iced::Renderer,
    ) -> mouse::Interaction {
        let state: &Mouse = tree.state.downcast_ref();
        if state.moving {
            mouse::Interaction::Grabbing
        } else if self.hit(cursor, layout.bounds()).is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use renderer::Renderer as _;
        let whole = layout.bounds();
        let Some(clip) = whole.intersection(viewport) else {
            return;
        };
        let standing = self.drawn.standing_out(self.options.keyboard);
        let zoom = self.drawn.sight.zoom;
        renderer.with_layer(clip, |renderer| {
            for (at, label) in self.drawn.labels.iter().enumerate() {
                let Some(own) = self.drawn.bounds(at) else {
                    continue;
                };
                let own = own + Vector::new(whole.x, whole.y);
                if !own.intersects(&clip) {
                    continue;
                }
                let paint = self.colours(at, standing.as_ref());
                let radius = self.drawn.on(at).map_or(0.0, radius) * zoom;
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: own,
                        border: border::rounded(radius.min(own.height / 2.0))
                            .width(paint.thick)
                            .color(paint.line),
                        shadow: Shadow::default(),
                        snap: false,
                    },
                    Background::Color(paint.background),
                );
                self.write(renderer, label, own, &paint, clip);
            }
        });
    }
}

#[cfg(test)]
mod tests;
