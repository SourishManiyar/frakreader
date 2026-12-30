//! Lets the keyboard reach what the mouse can click. Iced's buttons know nothing of the keyboard, so
//! each is put into a [`Reach`]: with Tab it gets a frame, and Enter or the space bar clicks it.
//!
//! The window has several parts ([`Part`]), of which one has the keyboard at a time. A button in
//! another part may keep its place, but it neither shows that nor hears keys. So when a menu closes,
//! the keyboard is again where it was.

use crate::style::CORNER;
use iced::advanced::widget::operation::{Focusable, Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation, Tree, operate, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, key::Named};
use iced::widget::container;
use iced::widget::scrollable::AbsoluteOffset;
use iced::{Color, Element, Event, Length, Rectangle, Size, Task, Theme, Vector, border, mouse};

/// A part of the window that can have the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    #[default]
    Pages,
    Sidebar,
    Panel,
    Toolbar,
    /// The tabs, and the buttons of the window.
    Tabs,
    /// The box that stays.
    Box,
    /// The bar with the colours for highlights.
    Colours,
    /// The graph that covers the pages.
    Graph,
    /// What covers everything else: a menu of the toolbar or the settings.
    Over,
    /// The same for the question where to save.
    Question,
}

impl Part {
    /// The way of the key F6. The pages come first, as that is where one comes from.
    const ROUND: [Self; 8] = [
        Self::Pages,
        Self::Graph,
        Self::Colours,
        Self::Box,
        Self::Sidebar,
        Self::Panel,
        Self::Toolbar,
        Self::Tabs,
    ];

    pub fn id(self) -> Id {
        Id::new(match self {
            Self::Pages => "part pages",
            Self::Sidebar => "part sidebar",
            Self::Panel => "part panel",
            Self::Toolbar => "part toolbar",
            Self::Tabs => "part tabs",
            Self::Box => "part box",
            Self::Colours => "part colours",
            Self::Graph => "part graph",
            Self::Over => "part over",
            Self::Question => "part question",
        })
    }

    /// The next one that is there.
    pub fn next(self, forward: bool, is_there: impl Fn(Self) -> bool) -> Self {
        let count = Self::ROUND.len();
        let at = Self::ROUND.iter().position(|part| *part == self);
        let at = at.unwrap_or(0);
        let mut others = (1..=count).map(|step| {
            let step = if forward { step } else { count - step };
            Self::ROUND[(at + step) % count]
        });
        others.find(|part| is_there(*part)).unwrap_or_default()
    }
}

/// Marks what belongs to a part of the window.
pub fn part<'a, Message: 'a>(
    part: Part,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(content).id(part.id()).into()
}

/// Something that can be clicked, with the keyboard as well.
pub struct Reach<'a, Message> {
    content: Element<'a, Message>,
    /// It does something now. Else the keyboard passes it over.
    works: bool,
    /// Its part of the window has the keyboard.
    active: bool,
    /// Left and right change it, as with a slider.
    slides: bool,
    /// What Enter sends, or a slider after each step.
    message: Option<Message>,
    /// It has a frame whatever has the keyboard, such as the chosen row of a list.
    framed: bool,
    colour: Color,
}

impl<'a, Message> Reach<'a, Message> {
    pub fn new(content: Element<'a, Message>, colour: Color) -> Self {
        Self {
            content,
            works: true,
            active: false,
            slides: false,
            message: None,
            framed: false,
            colour,
        }
    }

    pub fn works(self, works: bool) -> Self {
        Self { works, ..self }
    }

    pub fn active(self, active: bool) -> Self {
        Self { active, ..self }
    }

    pub fn framed(self, framed: bool) -> Self {
        Self { framed, ..self }
    }

    /// Enter sends this, instead of clicking on it.
    pub fn sends(self, message: Message) -> Self {
        Self {
            message: Some(message),
            ..self
        }
    }

    /// Left and right move it, and then this is sent.
    pub fn slides(self, after: Option<Message>) -> Self {
        Self {
            slides: true,
            message: after,
            ..self
        }
    }
}

#[derive(Default)]
struct State {
    focused: bool,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }
    fn focus(&mut self) {
        self.focused = true;
    }
    fn unfocus(&mut self) {
        self.focused = false;
    }
}

/// The width of the frame, and how far it is from what is in it.
const FRAME: f32 = 2.0;
const AWAY: f32 = 1.0;

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for Reach<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let content = self.content.as_widget_mut();
        content.layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.works {
            let state: &mut State = tree.state.downcast_mut();
            operation.focusable(None, layout.bounds(), state);
        }
        // For the test of how large everything is that can be clicked.
        #[cfg(test)]
        operation.custom(None, layout.bounds(), &mut tests::Clicked);
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget_mut();
        let state: &mut State = tree.state.downcast_mut();
        if let Event::Mouse(mouse::Event::ButtonPressed(_)) = event
            && self.active
            && std::mem::take(&mut state.focused)
        {
            // The mouse takes over.
            shell.request_redraw();
        }
        let here = mouse::Cursor::Available(layout.bounds().center());
        let mut pretend = |event: Event, shell: &mut Shell<'_, Message>| {
            // What it covers must not be seen as captured by the first of two events.
            content.update(
                &mut tree.children[0],
                &event,
                layout,
                here,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        };
        if state.focused
            && self.active
            && self.works
            && let Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(key),
                modifiers,
                ..
            }) = event
            && !(modifiers.control() || modifiers.alt() || modifiers.logo())
        {
            let slides = self.slides.then_some(match key {
                Named::ArrowLeft => Named::ArrowDown,
                Named::ArrowRight => Named::ArrowUp,
                other => *other,
            });
            match (key, slides) {
                (Named::Enter | Named::Space, None) if self.message.is_some() => {
                    self.message
                        .iter()
                        .for_each(|own| shell.publish(own.clone()));
                    shell.capture_event();
                    return;
                }
                (Named::Enter | Named::Space, None) => {
                    let button = mouse::Button::Left;
                    let mut messages = Vec::new();
                    // Each of the two has to be heard, and a shell that was captured lets no more
                    // through.
                    for event in [
                        mouse::Event::ButtonPressed(button),
                        mouse::Event::ButtonReleased(button),
                    ] {
                        let mut own = Shell::new(&mut messages);
                        pretend(Event::Mouse(event), &mut own);
                    }
                    for message in messages {
                        shell.publish(message);
                    }
                    shell.capture_event();
                    return;
                }
                (Named::ArrowLeft | Named::ArrowRight, Some(turned)) => {
                    if let Event::Keyboard(keyboard::Event::KeyPressed {
                        physical_key,
                        location,
                        modifiers,
                        text,
                        repeat,
                        ..
                    }) = event
                    {
                        let key = keyboard::Key::Named(turned);
                        let event = Event::Keyboard(keyboard::Event::KeyPressed {
                            key: key.clone(),
                            modified_key: key,
                            physical_key: *physical_key,
                            location: *location,
                            modifiers: *modifiers,
                            text: text.clone(),
                            repeat: *repeat,
                        });
                        pretend(event, shell);
                    }
                    self.message
                        .iter()
                        .for_each(|own| shell.publish(own.clone()));
                    shell.capture_event();
                    return;
                }
                _ => {}
            }
        }
        content.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget();
        content.draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let state: &State = tree.state.downcast_ref();
        let is_there = state.focused && self.active && self.works;
        if is_there || self.framed {
            // A row fills its list, so nothing may stand out of it.
            let away = if self.framed { 0.0 } else { AWAY };
            let bounds = layout.bounds().expand(away);
            renderer::Renderer::fill_quad(
                renderer,
                renderer::Quad {
                    bounds,
                    border: border::rounded(CORNER).width(FRAME).color(self.colour),
                    ..renderer::Quad::default()
                },
                Color::TRANSPARENT,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: Clone + 'a> From<Reach<'a, Message>> for Element<'a, Message> {
    fn from(reach: Reach<'a, Message>) -> Self {
        Self::new(reach)
    }
}

/// Which one gets the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Next,
    Previous,
    First,
}

impl To {
    /// The number of the one that gets it, of so many, if this one has it now.
    fn choose(self, now: Option<usize>, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        match (self, now) {
            (Self::First, _) | (Self::Next, None) => Some(0),
            (Self::Previous, None) => Some(last),
            (Self::Next, Some(now)) => Some(if now >= last { 0 } else { now + 1 }),
            (Self::Previous, Some(now)) => Some(now.checked_sub(1).unwrap_or(last)),
        }
    }
}

/// Goes only into one part of the window.
#[derive(Clone, Debug)]
struct Inside {
    id: Id,
    /// The part comes next, or this is it.
    enters: bool,
    inside: bool,
}

impl Inside {
    fn new(part: Part) -> Self {
        Self {
            id: part.id(),
            enters: false,
            inside: false,
        }
    }

    fn container(&mut self, id: Option<&Id>) {
        self.enters = id == Some(&self.id);
    }

    /// Whether what comes now is inside, and whether what comes after it is.
    fn enter(&mut self) -> bool {
        let before = self.inside;
        self.inside |= std::mem::take(&mut self.enters);
        before
    }
}

/// Finds out what can have the keyboard, and what has it.
struct Look {
    within: Inside,
    to: To,
    all: Vec<Rectangle>,
    now: Option<usize>,
}

impl Look {
    fn new(part: Part, to: To) -> Self {
        Self {
            within: Inside::new(part),
            to,
            all: Vec::new(),
            now: None,
        }
    }
}

impl<T: Send + 'static> Operation<T> for Look {
    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        self.within.container(id);
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let before = self.within.enter();
        operate(self);
        self.within.inside = before;
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if self.within.inside {
            if state.is_focused() {
                self.now = Some(self.all.len());
            }
            self.all.push(bounds);
        }
    }

    fn finish(&self) -> Outcome<T> {
        let chosen = self.to.choose(self.now, self.all.len());
        let mut within = self.within.clone();
        (within.enters, within.inside) = (false, false);
        Outcome::Chain(Box::new(Give {
            within,
            chosen,
            at: chosen.map(|chosen| self.all[chosen]),
            count: 0,
        }))
    }
}

/// Gives one the keyboard, takes it from the others in this part, and brings it into view.
struct Give {
    within: Inside,
    chosen: Option<usize>,
    at: Option<Rectangle>,
    count: usize,
}

impl<T> Operation<T> for Give {
    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        self.within.container(id);
    }

    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        let before = self.within.enter();
        operate(self);
        self.within.inside = before;
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if !self.within.inside {
            return;
        }
        if self.chosen == Some(self.count) {
            state.focus();
        } else {
            state.unfocus();
        }
        self.count += 1;
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        let Some(at) = self.at.filter(|at| content.contains(at.center())) else {
            return;
        };
        if let Some(y) = scroll_to_show(at, bounds, translation.y)
            && self.within.inside
        {
            let offset = AbsoluteOffset {
                x: None,
                y: Some(y),
            };
            state.scroll_to(offset);
        }
    }
}

/// Where to scroll so that something is seen in a frame, which is scrolled this far, with a little space
/// around it.
fn scroll_to_show(at: Rectangle, frame: Rectangle, offset: f32) -> Option<f32> {
    const AROUND: f32 = 14.0;
    let top = at.y - frame.y;
    if top - offset < 0.0 {
        Some((top - AROUND).max(0.0))
    } else if top + at.height - offset > frame.height {
        Some(top + at.height + AROUND - frame.height)
    } else {
        None
    }
}

/// Moves the keyboard within a part of the window.
pub fn step<T: Send + 'static>(part: Part, to: To) -> Task<T> {
    operate(Look::new(part, to))
}

/// Takes the keyboard from whatever has it, also from a text field.
pub fn unfocus<T: Send + 'static>() -> Task<T> {
    operate(iced::advanced::widget::operation::focusable::unfocus())
}

/// Gives the keyboard to a text field, unless that has it already. Iced's own way to do so moves the
/// caret to the end each time.
struct Keep(Id);

impl<T> Operation<T> for Keep {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, id: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if id != Some(&self.0) {
            state.unfocus();
        } else if !state.is_focused() {
            state.focus();
        }
    }
}

/// Makes sure that a text field has the keyboard. The caret stays where it is if it has.
pub fn keep<T: Send + 'static>(field: impl Into<Id>) -> Task<T> {
    operate(Keep(field.into()))
}

#[cfg(test)]
pub(crate) mod tests;
