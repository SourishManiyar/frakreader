//! What the window looks like: the tabs, which are also the title bar, the toolbar, the
//! sidebar and the pages. The parts come from `style.rs`, the settings from `settings.rs`.

use std::sync::Arc;

use frakreader_model::{Password, Target};
use frakreader_render::{Fit, Place, Spread, View};
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::{
    button, center, column, container, mouse_area, opaque, pin, row, scrollable, shader, space,
    stack, text, text_input,
};
use iced::{
    Center, Color, Element, Fill, FillPortion, Point, Rectangle, Right, Shrink, border, mouse,
    window,
};

use crate::brand;
use crate::editor;
use crate::look::{Look, Reading};
use crate::motion::{Moved, Part as Moving, Way};
use crate::page::{Choose, LinkId, Origin, Pages, Piece, Pointed, Thumbnail};
use crate::panel::Kind;
use crate::reach::{self, Part};
use crate::scroll_bar::{self, ScrollBar};
use crate::search::Status;
use crate::settings;
use crate::sidebar;
use crate::split::{LINE, Pane, Side};
use crate::splitter::{self, Splitter};
use crate::style::{self, Icon, Style};
use crate::tab::{Load, Tab};
use crate::thumbnails;
use crate::viewer::{InSaving, Message, Overlay, Viewer};

/// The longest address that is shown, in characters.
const ADDRESS: usize = 110;
/// How wide a tab is, unless there are too many, and how wide it always is.
const TAB: f32 = 210.0;
const NARROWEST_TAB: f32 = 64.0;
/// Only the active tab can be closed by a button if they are narrower than this.
const TAB_WITH_CROSS: f32 = 100.0;
const TAB_GAP: f32 = 3.0;
/// What is left free before the first tab.
const TABS_LEFT: f32 = 8.0;
/// How far past the last tab one must be dragged to be pulled out of a pair.
const PAST_TABS: f32 = 24.0;
pub const TABS: &str = "tabs";
pub const SEARCH: &str = "search";
pub const PASSWORD: &str = "password";
pub const PAGE: &str = "page";
/// The one on the side without the keyboard.
const OTHER_PASSWORD: &str = "other password";
/// Narrower windows leave out the choice of fit, and then the zoom.
const WITH_FIT: f32 = 760.0;
const WITH_ZOOM: f32 = 560.0;
/// The same while the search field is open, which then also takes the place of other
/// buttons.
const SEARCH_WITH_FIT: f32 = 1160.0;
const SEARCH_WITH_ZOOM: f32 = 960.0;
const SEARCH_WITH_BUTTONS: f32 = 680.0;
/// The width of the search field.
const FIELD: f32 = 340.0;
/// The heights of the tab row and the toolbar.
const TOP: f32 = 46.0;
const BAR: f32 = 47.0;
/// Between the toolbar and its menus.
const BELOW: f32 = 6.0;
/// How near the edge of the window it can be taken hold of to resize it.
const EDGE: f32 = 4.0;

impl Viewer {
    pub fn style(&self) -> Style {
        Style::new(&self.prefs, self.system_font)
    }

    pub fn view(&self) -> Element<'_, Message> {
        let style = self.style();
        // One part of the window has the keyboard.
        let at = self.keyboard_at();
        let own = |part| style.with_keys(at == part);
        let over = own(Part::Over).faded(self.motion.part(Moving::Over));
        let question = own(Part::Question).faded(self.motion.part(Moving::Question));
        let line = || {
            container(space())
                .width(Fill)
                .height(1)
                .style(style.filled(style.colours.line))
        };
        let content = column![
            reach::part(Part::Tabs, self.top(&own(Part::Tabs))),
            line(),
            reach::part(Part::Toolbar, self.toolbar(&own(Part::Toolbar))),
            line(),
            self.body(&style),
            self.notice(&style),
        ];
        let content = container(content)
            .width(Fill)
            .height(Fill)
            .style(style.filled(style.colours.background));
        // What may be missing leaves an empty space, because Iced tells widgets apart by
        // their position and the pages would lose their state.
        stack![
            content,
            self.previews(),
            self.choice_card(&style),
            self.open_menu(&style.faded(self.motion.part(Moving::Menu))),
            reach::part(Part::Over, self.overlay(&over)),
            reach::part(Part::Question, self.saving_card(&question)),
            self.edges(&style),
            self.dragged(&style)
        ]
        .into()
    }

    fn body<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let tab = self.tab();
        let at = self.keyboard_at();
        let row = self.row_at(Part::Sidebar);
        let content = match (self.sidebar.kind, &tab.view) {
            _ if !self.sees_sidebar() => space().into(),
            (sidebar::Kind::Outline, view) if let Some(draft) = &tab.draft => {
                let typed = self.typed_field();
                let shown = editor::Shown {
                    draft,
                    pages: view.as_ref().map_or(0, |view| view.pages()),
                    keyboard: row,
                    typed: typed.map(|(_, field, typed)| (field, typed)),
                    drop: self.entry_drop(),
                    height: self.sidebar_height(),
                };
                let keys = style.with_keys(at == Part::Sidebar);
                editor::view(style, &keys, self.side_widths().0, shown)
            }
            (sidebar::Kind::Outline, _) => {
                let shown = sidebar::Shown {
                    outline: tab.outline.as_ref(),
                    note: self.outline_note(),
                    current: tab.current_row(self.space_above()),
                    keyboard: row,
                    is_secret: tab.password.is_some(),
                    offset: tab.outline_offset,
                    height: self.sidebar_height(),
                };
                let keys = style.with_keys(at == Part::Sidebar);
                sidebar::outline(style, &keys, shown)
            }
            (sidebar::Kind::Pages, Some(view)) => self.thumbnails(style, view, row),
            (sidebar::Kind::Pages, None) => space().into(),
        };
        let (width, pinned) = self.side_widths();
        let own = style.with_keys(at == Part::Sidebar);
        let sidebar = if self.sees_draft() {
            content
        } else {
            sidebar::view(&own, self.sidebar.kind, width, content)
        };
        let slides =
            |content, side, part| Moved::new(content, Way::Slides(side), self.motion.part(part));
        let panel = self.beside(&style.with_keys(at == Part::Panel));
        row![
            slides(reach::part(Part::Sidebar, sidebar), -1.0, Moving::Sidebar),
            Splitter::new(self.sees_sidebar(), move |by| {
                Message::ResizeSidebar(width + by)
            }),
            self.sides(style),
            Splitter::new(pinned > 0.0, move |by| Message::ResizePanel(pinned - by)),
            slides(reach::part(Part::Panel, panel), 1.0, Moving::Panel),
        ]
        .height(Fill)
        .into()
    }

    /// The pages of the active tab, or of the two that are seen together.
    fn sides<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let Some((first, split)) = self.split() else {
            return self.side(style, self.active);
        };
        let one = |index: usize, side: Side| {
            let colour = if index == self.active {
                style.colours.accent
            } else {
                self.desk(style, index).0
            };
            let line = container(space()).width(Fill).height(LINE);
            let line = line.style(style.filled(colour));
            let side = move |message| Message::On(side, Box::new(message));
            container(column![line, self.side(style, index).map(side)])
        };
        let (one, two) = (one(first, Side::First), one(first + 1, Side::Second));
        let [part, rest] = split.portions().map(FillPortion);
        // What the share is a part of, in logical pixels.
        let room = if split.below {
            self.single.height as f32 / self.scale_factor
        } else {
            self.single.width as f32 / self.scale_factor + scroll_bar::WIDTH
        };
        let room = (room - splitter::WITH_DOTS).max(1.0);
        let drag = move |by: f32| Message::ResizeSplit(split.moved(by, room));
        let bar = Splitter::new(true, drag)
            .lying(split.below)
            .with_dots()
            .on_double_click(Message::ResizeSplit(0.5));
        if split.below {
            column![one.height(part), bar, two.height(rest)].into()
        } else {
            row![one.width(part), bar, two.width(rest)].into()
        }
    }

    /// The colours around the pages of a tab, and of the scroll bar on them.
    fn desk(&self, style: &Style, index: usize) -> (Color, Color) {
        if self.tabs[index].view.is_some() {
            style::desk(self.prefs.look.reading)
        } else {
            (style.colours.background, style.colours.soft)
        }
    }

    /// The pages of one tab, with what is over them.
    fn side<'a>(&'a self, style: &Style, index: usize) -> Element<'a, Message> {
        let tab = &self.tabs[index];
        let has_keyboard = index == self.active;
        let pane = if has_keyboard {
            &self.pane
        } else {
            &self.other
        };
        let chooses = self.chooses().filter(|_| has_keyboard);
        // A line can be chosen also where a link is.
        let links = if chooses == Some(Choose::Line) {
            Vec::new()
        } else {
            tab.links_in_view(self.prefs.inferred)
        };
        let [under, suggested] = if has_keyboard {
            self.marked_lines()
        } else {
            [None; 2]
        };
        let mut found = tab.matches_in_view();
        found.extend(suggested.map(|line| (line, false)));
        let mut selected = tab.selection_in_view();
        selected.extend(under);
        let pages = shader(Pages {
            pieces: self.pieces(tab, pane),
            cursor: has_keyboard.then(|| Pointed::clone(&self.pointed)),
            chooses,
            links,
            own: tab.own_in_view(),
            inferred_links: self.prefs.inferred.links,
            appeared: self.appeared,
            highlight_links: self.prefs.highlight_links,
            inked: self.inked_in_view(tab),
            mark: tab.mark(self.last_frame),
            text: tab.text_in_view(),
            selected,
            found,
            look: self.prefs.look,
            scale_factor: self.scale_factor,
            wheel_speed: self.prefs.wheel_speed,
            window: pane.bounds,
            // One of two is enough, as the frames are for both.
            animate: has_keyboard && self.animating(),
            has_keyboard: has_keyboard && !self.is_in_graph(),
        })
        .width(Fill)
        .height(Fill);
        let (position, range, height) = tab
            .view
            .as_ref()
            .map_or((0.0, 0.0, 0.0), |v| (v.y(), v.max_y(), v.height()));
        let (desk, ink) = self.desk(style, index);
        let pages = row![
            stack![
                pages,
                self.chosen_frame(style, tab),
                self.over_the_pages(style, tab, pane)
            ],
            ScrollBar::new(position, range, height, ink, Message::ScrollTo)
        ];
        // What covers them is part of the same stack, so that the pages stay what they are.
        let width = pane.bounds.width as f32 / self.scale_factor + scroll_bar::WIDTH;
        let own = if has_keyboard {
            style.with_keys(self.keyboard_at() == Part::Graph)
        } else {
            *style
        };
        let graph = self.large_graph(&own, index, width);
        let mut graph = graph.unwrap_or_else(|| space().into());
        if has_keyboard {
            // Out of the panel, if that is open.
            let from = (self.side_widths().1 / width.max(1.0)).clamp(0.3, 0.9);
            let part = self.motion.part(Moving::Graph);
            graph = Moved::new(reach::part(Part::Graph, graph), Way::Grows(from), part).into();
        }
        container(stack![pages, graph])
            .style(style.filled(desk))
            .into()
    }

    fn thumbnails<'a>(
        &'a self,
        style: &Style,
        view: &View,
        row: Option<usize>,
    ) -> Element<'a, Message> {
        // Sharpening is meant for letters that can be read.
        let look = Look {
            sharpness: 0.0,
            ..self.prefs.look
        };
        let height = sidebar::list_height(style, self.sidebar_height());
        let scale = f64::from(self.scale_factor);
        let turn = view.arrangement().turn;
        thumbnails::view(
            style,
            &self.thumbnail_row(view),
            self.tab().thumbnails_offset,
            height,
            (view.current_page(), row),
            look,
            |page, width, height| {
                let picture = self
                    .cache
                    .get(self.tab().id, &view.overview(page))
                    .map(Arc::clone);
                let side = |length: f32| (f64::from(length) * scale).round();
                let piece = picture.map(|picture| Piece {
                    picture: Some(picture),
                    turn,
                    clip: None,
                    place: Place {
                        left: 0.0,
                        top: 0.0,
                        width: side(width),
                        height: side(height),
                    },
                });
                let inked = if piece.is_some() {
                    self.inked_on_small(view, page, (side(width), side(height)), turn)
                } else {
                    Vec::new()
                };
                Thumbnail { piece, inked, look }
            },
        )
    }

    /// The plan with the pictures it needs, from back to front.
    fn pieces(&self, tab: &Tab, pane: &Pane) -> Vec<Piece> {
        let (id, view) = (tab.id, tab.view.as_ref());
        let turn = view.map(|view| view.arrangement().turn).unwrap_or_default();
        let paper = pane.plan.paper.iter().map(move |place| Piece {
            picture: None,
            clip: None,
            turn,
            place: *place,
        });
        let tiles = pane.plan.draw.iter().filter_map(move |(tile, place)| {
            Some(Piece {
                picture: Some(Arc::clone(self.cache.get(id, tile)?)),
                turn,
                clip: None,
                place: *place,
            })
        });
        paper.chain(tiles).collect()
    }

    /// The tabs and, unless the desktop draws a title bar, the buttons of the window. The
    /// empty part moves the window.
    fn top<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let ours = !self.prefs.system_title_bar;
        let (room, width) = self.tab_widths(style);
        let label = |index: usize| self.tab_label(style, index, width);
        let tabs = (0..self.tabs.len()).filter_map(|index| match self.pair_of(index) {
            None => Some(label(index)),
            // Two that are seen together sit in one frame.
            Some((first, second)) if first == index => {
                let both = row![label(first), label(second)].spacing(TAB_GAP);
                let colours = style.colours;
                let frame = container(both).style(move |_| container::Style {
                    border: border::rounded(style::CORNER).width(1).color(colours.line),
                    ..container::background(colours.accent_soft)
                });
                Some(frame.into())
            }
            Some(_) => None,
        });
        // Room for the shadow of the active tab.
        let tabs = scrollable(row(tabs).spacing(TAB_GAP).padding([3, 0]))
            .id(TABS)
            .on_scroll(|viewport| Message::TabsScrolled(viewport.absolute_offset().x))
            .direction(Direction::Horizontal(Scrollbar::hidden()))
            .width(room);
        let new = Some(Message::ChooseFiles);
        let new = style.icon_button(Icon::Plus, "Open a paper (Ctrl+O)", new, false);
        let grip = mouse_area(space().width(Fill).height(Fill));
        let grip = if ours {
            grip.on_press(Message::MoveWindow)
                .on_double_click(Message::ToggleMaximized)
        } else {
            grip
        };
        let mut top = row![tabs, new, grip];
        if ours {
            let (size, words) = if self.window_size.maximized {
                (Icon::Restore, "Restore the size of the window")
            } else {
                (Icon::Maximize, "Maximize the window")
            };
            for (icon, words, message) in [
                (Icon::Minus, "Minimize the window", Message::Minimize),
                (size, words, Message::ToggleMaximized),
                (Icon::Close, "Close the window", Message::CloseWindow),
            ] {
                top = top.push(style.icon_button(icon, words, Some(message), false));
            }
        }
        container(top.spacing(4).align_y(Center))
            .padding([0.0, TABS_LEFT])
            .height(tabs_height(style))
            .align_y(Center)
            .clip(true)
            .into()
    }

    fn tab_label<'a>(&'a self, style: &Style, index: usize, width: f32) -> Element<'a, Message> {
        let tab = &self.tabs[index];
        let on = index == self.active;
        let hovered = self.hovered_tab == Some(index);
        let colours = style.colours;
        let height = style.height(35.0);
        // A dot says that there are highlights which are not in the PDF.
        let dot = if self.is_unsaved(tab) { "• " } else { "" };
        let name = format!("{dot}{}", tab.name());
        let name = style.name(name).width(Fill);
        let name = if on {
            name.font(style.strong_font())
        } else {
            name.color(colours.soft)
        };
        let name = container(style.whole(name)).center_y(height);
        // The tab has a key for it.
        let close = || {
            let close = Some(Message::CloseTab(index));
            let style = style.without_keys();
            style.small_button(Icon::Close, "Close the tab (Ctrl+W)", close, false)
        };
        let close = (on || width >= TAB_WITH_CROSS).then(close);
        let content = row![name].push(close).spacing(4).align_y(Center);
        let content = container(content)
            .padding(iced::Padding {
                left: 12.0,
                right: 6.0,
                ..iced::Padding::ZERO
            })
            .width(width)
            .height(height)
            .clip(true)
            .style(move |_| container::Style {
                background: match () {
                    () if on => Some(colours.raised.into()),
                    () if hovered => Some(colours.hover.into()),
                    () => None,
                },
                border: style::chosen_frame(on, style::CORNER, colours),
                shadow: iced::Shadow {
                    color: if on {
                        colours.shadow
                    } else {
                        Color::TRANSPARENT
                    },
                    offset: iced::Vector::new(0.0, 1.0),
                    blur_radius: 3.0,
                },
                ..container::Style::default()
            });
        // Not a button, which would not say when it is taken hold of.
        let label = mouse_area(content)
            .on_press(Message::HoldTab(index))
            .on_enter(Message::TabEntered(index))
            .on_exit(Message::TabLeft(index))
            .interaction(mouse::Interaction::Pointer);
        style.reached_for(label, Message::SelectTab(index))
    }

    /// The width of all tabs together and of each. With very many they scroll.
    fn tab_widths(&self, style: &Style) -> (f32, f32) {
        let buttons = if self.prefs.system_title_bar {
            1.0
        } else {
            4.0
        };
        // Some of the row stays free, to take hold of the window.
        let room = (self.window_width - buttons * (style.large_side() + 4.0) - 70.0).max(60.0);
        let count = self.tabs.len() as f32;
        let each = (room / count - TAB_GAP).min(style.size(TAB));
        let each = each.max(NARROWEST_TAB);
        ((count * (each + TAB_GAP)).min(room), each)
    }

    /// How far the tabs must be scrolled for the active one to be in the middle.
    pub fn tabs_offset(&self) -> f32 {
        let (room, each) = self.tab_widths(&self.style());
        let middle = (self.active as f32 + 0.5) * (each + TAB_GAP);
        (middle - room / 2.0).max(0.0)
    }

    /// The tab at this point of the window, or the nearest one in the row. Clearly past the
    /// last one, this is the number of tabs.
    pub fn tab_at(&self, at: Point) -> Option<usize> {
        let style = self.style();
        if at.y >= tabs_height(&style) {
            return None;
        }
        let (_, each) = self.tab_widths(&style);
        let along = (at.x - TABS_LEFT + self.tabs_scrolled).max(0.0);
        let count = self.tabs.len();
        if along > count as f32 * (each + TAB_GAP) + PAST_TABS {
            return Some(count);
        }
        let tab = (along / (each + TAB_GAP)) as usize;
        Some(tab.min(count - 1))
    }

    /// Where the pages are in the window, in a window that is this high.
    pub fn pages_area(&self, height: f32) -> Rectangle {
        let style = self.style();
        let (left, right) = self.side_widths();
        let bar = |shown| if shown { splitter::WIDTH } else { 0.0 };
        let left = left + bar(self.sees_sidebar());
        let right = right + bar(right > 0.0);
        // With the lines below the tabs and the toolbar.
        let top = tabs_height(&style) + bar_height(&style) + 2.0;
        Rectangle {
            x: left,
            y: top,
            width: (self.window_width - left - right).max(1.0),
            height: (height - top).max(1.0),
        }
    }

    /// The tab that is being dragged, once it has left the row, and what it would cover.
    fn dragged<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let Some(held) = self.held.filter(|held| held.moving) else {
            return space().into();
        };
        let accent = style.colours.accent;
        let zone: Element<'_, Message> = match self.drop_zone() {
            Some((_, part)) => {
                let part_style = container::Style {
                    border: border::rounded(style::CORNER).width(2).color(accent),
                    ..container::background(accent.scale_alpha(0.18))
                };
                let area = container(space()).width(part.width).height(part.height);
                pin(area.style(move |_| part_style))
                    .position(part.position())
                    .into()
            }
            None => space().into(),
        };
        let name = self.tabs.get(held.tab).map(Tab::name).unwrap_or_default();
        let label: Element<'_, Message> = if self.tab_at(held.at).is_none() {
            let name = container(style.strong(name)).padding([8, 12]);
            pin(name.style(style.card()))
                .x(held.at.x + 12.0)
                .y(held.at.y + 10.0)
                .into()
        } else {
            space().into()
        };
        let all = container(stack![zone, label]).width(Fill).height(Fill);
        mouse_area(all)
            .interaction(mouse::Interaction::Grabbing)
            .into()
    }

    /// What is wrong, what to do, or the address of the link under the cursor.
    fn over_the_pages<'a>(
        &'a self,
        style: &Style,
        tab: &'a Tab,
        pane: &Pane,
    ) -> Element<'a, Message> {
        match (&tab.load, &tab.path) {
            (Load::Failed(error), _) => {
                let path = tab.path.as_ref().map(|path| path.display().to_string());
                let message = column![
                    style.strong("This paper could not be opened"),
                    style.note(path.unwrap_or_default()),
                    style.text(sentence(error)),
                ];
                let card = container(message.spacing(8)).padding(20).max_width(560);
                center(card.style(style.large_card())).padding(16).into()
            }
            (Load::Locked { tried }, _) => self.password_card(style, tab, *tried),
            (_, None) if self.is_starting() => space().into(),
            (_, None) => {
                let open = style.main_button("Open a PDF", Message::ChooseFiles);
                let welcome = column![
                    brand::logo(96.0),
                    style.strong(brand::NAME).size(style.letters(26.0)),
                    open,
                    style.note("or press Ctrl+O"),
                ];
                center(welcome.spacing(16).align_x(Center)).into()
            }
            (Load::Opening, _) if tab.slow => {
                let note = container(style.note("Opening…")).padding([8, 14]);
                center(note.style(style.card())).into()
            }
            _ => {
                let notes = self.unreadable_pages(style, tab, pane);
                stack![notes, self.address(style, tab, pane)].into()
            }
        }
    }

    /// Says so on each page that could not be rendered, in the middle of the part in view.
    /// Otherwise it would look like an empty one.
    fn unreadable_pages<'a>(&self, style: &Style, tab: &Tab, pane: &Pane) -> Element<'a, Message> {
        let logical = |pixels: f64| pixels as f32 / self.scale_factor;
        let (width, height) = (pane.bounds.width.into(), pane.bounds.height.into());
        let notes = tab.broken_in_view().into_iter().filter_map(|place| {
            let left = logical(place.left.max(0.0));
            let top = logical(place.top.max(0.0));
            let right = logical((place.left + place.width).min(width));
            let bottom = logical((place.top + place.height).min(height));
            if bottom - top < style.height(48.0) {
                return None;
            }
            let note = container(style.note("This page could not be read")).padding([8, 14]);
            let part = center(note.style(style.card()))
                .padding(4)
                .width(right - left)
                .height(bottom - top)
                .clip(true);
            Some(pin(part).x(left).y(top).into())
        });
        stack(notes).width(Fill).height(Fill).into()
    }

    /// Asks for the password of a document. It is not shown.
    fn password_card<'a>(
        &'a self,
        style: &Style,
        tab: &'a Tab,
        tried: bool,
    ) -> Element<'a, Message> {
        let has_keyboard = std::ptr::eq(tab, self.tab());
        let field = text_input("Password", tab.typed_password.reveal())
            .id(if has_keyboard {
                PASSWORD
            } else {
                OTHER_PASSWORD
            })
            .secure(true)
            .on_input(|typed| Message::PasswordInput(Password::new(typed)))
            .on_submit(Message::PasswordEntered)
            .font(style.font)
            .size(style.letters(14.0))
            .padding(0)
            .style(style.bare_input());
        let field = container(field)
            .padding([0.0, 11.0])
            .height(style.height(35.0))
            .align_y(Center)
            .style(style.active_pill());
        let note = if tried {
            style.text("That password does not open it.")
        } else {
            style.note("It is not saved, and is asked for again after a restart.")
        };
        let open = style.main_button("Open", Message::PasswordEntered);
        let card = column![
            style.strong(format!("{} needs a password", tab.name())),
            field.width(Fill),
            note,
            // Not beside the field, which would have no room left in a narrow window.
            container(open).align_right(Fill),
        ];
        let card = container(card.spacing(14)).padding(20).max_width(440);
        center(opaque(card.style(style.large_card())))
            .padding(16)
            .into()
    }

    /// The address of the web link under the cursor, in a corner at the bottom.
    fn address<'a>(&self, style: &Style, tab: &Tab, pane: &Pane) -> Element<'a, Message> {
        // An inferred one may have been switched off while the cursor was on it.
        let works = |id: &LinkId| id.origin != Origin::Index || self.prefs.inferred.links;
        let link = pane.hovered.filter(works);
        let link = link.and_then(|id| Some((id, tab.link(id)?)));
        let Some((id, Target::Web(address))) = link.map(|(id, link)| (id, &link.target)) else {
            return space().into();
        };
        // In the other corner if it would cover the link.
        let mut links = tab.links_in_view(self.prefs.inferred).into_iter();
        let height = f64::from(pane.bounds.height) - 48.0 * f64::from(self.scale_factor);
        let covered = links.find(|(i, _)| *i == id).is_some_and(|(_, place)| {
            place.left < f64::from(pane.bounds.width) / 2.0 && place.top + place.height > height
        });
        let label = container(style.address(address, ADDRESS))
            .padding([5, 11])
            .style(style.card());
        let corner = container(label).padding(8).width(Fill).height(Fill);
        let corner = corner.align_bottom(Fill);
        if covered {
            corner.align_right(Fill).into()
        } else {
            corner.into()
        }
    }

    fn notice<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let Some(notice) = &self.notice else {
            return space().into();
        };
        let notice = container(
            row![
                style.text(sentence(notice)).width(Fill),
                style.small_button(
                    Icon::Close,
                    "Close (Esc)",
                    Some(Message::CloseNotice),
                    false
                ),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .padding([8, 12])
        .style(style.filled(style.colours.accent_soft));
        // It goes by itself, but not while somebody is at it.
        mouse_area(notice)
            .on_enter(Message::RestOnNotice(true))
            .on_exit(Message::RestOnNotice(false))
            .into()
    }

    fn toolbar<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let tab = self.tab();
        let button =
            |icon, hint: &'static str, message| style.icon_button(icon, hint, message, false);
        let sidebar = style.icon_button(
            Icon::Sidebar,
            "Sidebar (F9)",
            Some(Message::ToggleSidebar),
            self.sees_sidebar(),
        );
        let room = self.window_width / style.letters(1.0).max(style.size(100.0) / 100.0);
        let searching = tab.search.is_some();
        let (with_zoom, with_fit) = if searching {
            (room >= SEARCH_WITH_ZOOM, room >= SEARCH_WITH_FIT)
        } else {
            (room >= WITH_ZOOM, room >= WITH_FIT)
        };
        let with_buttons = !searching || room >= SEARCH_WITH_BUTTONS;
        let back = tab.history.can_go_back().then_some(Message::Back);
        let forward = tab.history.can_go_forward().then_some(Message::Forward);
        let mut left = row![sidebar];
        if with_buttons {
            left = left.extend([
                style.separator(),
                button(Icon::Back, "Back (Alt+Left)", back),
                button(Icon::Forward, "Forward (Alt+Right)", forward),
            ]);
        }
        let mut middle = row![];
        if let Some(view) = &tab.view {
            if with_buttons {
                left = left.push(self.page_field(style, view.current_page(), view.pages()));
            }
            let centre = self.centre();
            let zoom = view.scale() / self.actual_size() * 100.0;
            let zoom = style.text(format!("{zoom:.0} %")).align_x(Center);
            let fit = match view.fit() {
                Fit::None => None,
                fit => Some(fit),
            };
            let fits = [("Width", Fit::Width), ("Page", Fit::Page)];
            if with_zoom {
                middle = row![
                    button(
                        Icon::Minus,
                        "Smaller (−)",
                        Some(Message::ZoomBy(1.0 / 1.15, centre))
                    ),
                    zoom.width(style.letters(56.0)),
                    button(
                        Icon::Plus,
                        "Larger (+)",
                        Some(Message::ZoomBy(1.15, centre))
                    ),
                ];
            }
            if with_fit {
                middle = middle.push(style.choice(fits, fit, Message::Fit));
            }
        }
        let reading = match self.prefs.look.reading {
            Reading::Light => Icon::Sun,
            Reading::Sepia => Icon::Book,
            Reading::Dark => Icon::Moon,
        };
        let menu = self.overlay == Overlay::ReadingMenu;
        let more = self.overlay == Overlay::MoreMenu;
        let some = tab.view.is_some();
        let in_settings = matches!(self.overlay, Overlay::Settings(_));
        let mut right = row![];
        if searching {
            // What is left beside the sidebar button, in a narrow window.
            let most = self.window_width - 20.0 - 2.0 * style.large_side();
            right = right.push(self.search_field(style, style.letters(FIELD).min(most)));
        } else {
            let open = tab.view.as_ref().map(|_| Message::OpenSearch);
            right = right.push(button(Icon::Search, "Search (Ctrl+F)", open));
        }
        if with_buttons {
            let on =
                |icon, hint: &'static str, message, on| style.icon_button(icon, hint, message, on);
            let [colours, others, settings, panel] = [
                Some(Message::ToggleReadingMenu),
                some.then_some(Message::ToggleMoreMenu),
                Some(Message::ToggleSettings),
                Some(Message::TogglePanel),
            ];
            right = right.extend([
                on(reading, "Colours of the page (D)", colours, menu),
                on(Icon::More, "More", others, more),
                on(Icon::Sliders, "Settings (Ctrl+,)", settings, in_settings),
                on(Icon::Panel, "Panel (F8)", panel, self.panel.shown),
            ]);
        }
        let left = container(left.spacing(4).align_y(Center));
        let right = container(right.spacing(4).align_y(Center));
        // The middle stays in the middle, unless the field needs the room.
        let bar = if searching && !with_buttons {
            row![left, right.width(Fill).align_x(Right)]
        } else {
            row![
                left.width(Fill),
                middle.spacing(4).align_y(Center),
                space().width(if searching { 14 } else { 0 }),
                right
                    .width(if searching { Shrink } else { Fill })
                    .align_x(Right),
            ]
        };
        container(bar.align_y(Center))
            .padding([0, 10])
            .height(bar_height(style))
            .align_y(Center)
            .style(style.filled(style.colours.panel))
            .into()
    }

    fn search_field<'a>(&'a self, style: &Style, width: f32) -> Element<'a, Message> {
        let Some(search) = &self.tab().search else {
            return space().into();
        };
        let field = text_input("Search", &search.typed)
            .id(SEARCH)
            .on_input(Message::SearchInput)
            .on_submit(Message::SearchEntered)
            .font(style.font)
            .size(style.letters(14.0))
            .padding(0)
            .width(Fill)
            .style(style.bare_input());
        let status = match search.status() {
            Status::Nothing => String::new(),
            Status::Reading => "…".into(),
            Status::Found(Some(number), total) => format!("{number} / {total}"),
            Status::Found(None, total) => total.to_string(),
            Status::NotFound => "Not found".into(),
            Status::Scan => "Scan without text".into(),
        };
        let some = matches!(search.status(), Status::Found(..));
        let small =
            |icon, hint: &'static str, message| style.small_button(icon, hint, message, false);
        let [up, down] = [false, true].map(|next| some.then_some(Message::SearchNext(next)));
        let buttons = row![
            small(Icon::Up, "Previous match (Shift+Enter)", up),
            small(Icon::Down, "Next match (Enter)", down),
            small(
                Icon::Close,
                "Close the search (Esc)",
                Some(Message::CloseSearch)
            ),
        ];
        let icon = style.icon(Icon::Search, 16.0).color(style.colours.soft);
        let status = style.note(status).wrapping(text::Wrapping::None);
        container(
            row![icon, field, status, buttons]
                .spacing(8)
                .align_y(Center),
        )
        .padding(iced::Padding {
            left: 10.0,
            right: 3.0,
            ..iced::Padding::ZERO
        })
        .width(width)
        .height(style.height(35.0))
        .align_y(Center)
        .style(style.active_pill())
        .into()
    }

    fn page_field<'a>(&'a self, style: &Style, page: usize, pages: usize) -> Element<'a, Message> {
        let number = (page + 1).to_string();
        let digits = pages.max(10).to_string().len() as f32;
        let field = text_input("", self.page_input.as_deref().unwrap_or(&number))
            .on_input(Message::PageInput)
            .on_submit(Message::PageEntered)
            .id(PAGE)
            .font(style.font)
            .size(style.letters(14.0))
            .padding(0)
            .align_x(Right)
            .width(style.letters(9.5) * digits + 4.0)
            .style(style.bare_input());
        let count = style.text(format!(" / {pages}")).color(style.colours.soft);
        let count = count.wrapping(text::Wrapping::None);
        container(row![field, count].align_y(Center))
            .padding([0.0, style.size(12.0)])
            .height(style.height(35.0))
            .align_y(Center)
            .style(style.pill())
            .into()
    }

    /// What lies over everything else. A click beside it closes it.
    fn overlay<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let (content, veil) = match self.overlay {
            Overlay::None => return space().into(),
            Overlay::ReadingMenu => (self.reading_menu(style), Color::TRANSPARENT),
            Overlay::MoreMenu => (self.more_menu(style), Color::TRANSPARENT),
            Overlay::Settings(page) => (
                settings::view(
                    style,
                    &self.prefs,
                    self.text_size,
                    self.moves(),
                    page,
                    self.window_width,
                ),
                style.fade(Color::from_rgba(0.06, 0.07, 0.1, 0.35)),
            ),
        };
        let behind = mouse_area(container(space()).width(Fill).height(Fill))
            .on_press(Message::CloseOverlay)
            .interaction(mouse::Interaction::Idle);
        let behind = container(behind).style(style.filled(veil));
        stack![opaque(behind), content].into()
    }

    /// The colours of the page. Those of the window are in the settings.
    fn reading_menu<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let look = self.prefs.look;
        let ink = style.colours.soft;
        let modes = Reading::ALL.map(|reading| {
            let on = look.reading == reading;
            let paper = style.fade(style::paper(reading));
            let sample = container(space().width(18).height(18)).style(move |_| {
                iced::widget::container::Style {
                    border: border::rounded(9).width(1).color(ink),
                    ..container::background(paper)
                }
            });
            let check: Element<'_, Message> = if on {
                style.icon(Icon::Check, 16.0).into()
            } else {
                space().into()
            };
            let name = text(reading.name()).font(style.font);
            let name = name.size(style.letters(14.0)).width(Fill);
            let entry = button(
                row![sample, name, check]
                    .spacing(12)
                    .align_y(Center)
                    .height(Fill),
            )
            .on_press(Message::Reading(reading))
            .padding([0, 10])
            .width(Fill)
            .height(style.row())
            .style(style.plain(on));
            style.reached(entry, true)
        });
        let mut menu = column(modes).spacing(2);
        if look.reading == Reading::Dark {
            let gamma =
                settings::slider(style, Look::GAMMA_RANGE, look.gamma, 0.01, Message::Gamma);
            let value = style.note(format!("{:.2}", look.gamma));
            let label = row![style.note("Gamma").width(Fill), value];
            menu = menu.push(container(column![label, gamma].spacing(4)).padding([8, 10]));
        }
        below_the_toolbar(style, menu.into(), 230.0)
    }

    /// What is not used often enough for a button of its own.
    fn more_menu<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        let view = self.tab().view.as_ref();
        let spread = view
            .map(|view| view.arrangement().spread)
            .unwrap_or_default();
        let entry = |icon, name, keys, on, message: Option<Message>| {
            let name = text(name).font(style.font).size(style.letters(14.0));
            let content = row![style.icon(icon, 18.0), name.width(Fill), style.note(keys),];
            let works = message.is_some();
            let entry = button(content.spacing(12).align_y(Center).height(Fill))
                .on_press_maybe(message)
                .padding([0, 10])
                .width(Fill)
                .height(style.row())
                .style(style.plain(on));
            style.reached(entry, works)
        };
        let line = || {
            let line = container(space()).width(Fill).height(1);
            container(line.style(style.filled(style.colours.line))).padding([4, 10])
        };
        let split = self.split();
        let partner = self.partner().map(|partner| self.tabs[partner].id);
        let twice = partner == Some(self.tab().id);
        let neighbour = self.partner().or(self.neighbour());
        let with = if neighbour.is_some_and(|other| other < self.active) {
            "Split: with the tab before"
        } else {
            "Split: with the next tab"
        };
        let menu = column![
            entry(
                Icon::Rotate,
                "Turn right",
                "Ctrl+R",
                false,
                Some(Message::TurnRight)
            ),
            entry(
                Icon::Pages,
                "Pages side by side",
                "2",
                spread == Spread::Pairs,
                Some(Message::Spread(Spread::Pairs))
            ),
            entry(
                Icon::Cover,
                "First page alone",
                "3",
                spread == Spread::PairsAfterFirst,
                Some(Message::Spread(Spread::PairsAfterFirst))
            ),
            line(),
            entry(
                Icon::Split,
                "Split: this paper twice",
                "Ctrl+\\",
                twice,
                Some(Message::SplitTwice)
            ),
            entry(
                Icon::Join,
                with,
                "",
                partner.is_some() && !twice,
                neighbour.map(|_| Message::SplitWithTab)
            ),
            entry(
                Icon::Below,
                "Below instead of beside",
                "",
                split.is_some_and(|(_, split)| split.below),
                split.map(|_| Message::SplitBelow)
            ),
            line(),
            entry(
                Icon::Save,
                "Save into the PDF",
                "Ctrl+S",
                false,
                self.is_unsaved(self.tab()).then_some(Message::Save)
            ),
            entry(
                Icon::Folder,
                "Save into the PDF, to…",
                "",
                false,
                self.has_something_to_save()
                    .then_some(Message::InSaving(InSaving::Ask))
            ),
            line(),
            entry(
                Icon::Pencil,
                "Corrections",
                "",
                self.side_widths().1 > 0.0 && self.panel.kind == Kind::Corrections,
                Some(Message::ShowCorrections)
            ),
            line(),
            entry(Icon::Print, "Print", "Ctrl+P", false, Some(Message::Print)),
        ];
        // It scrolls in a low window, with a bar beside it and not over it.
        let menu = scrollable(menu.spacing(2)).spacing(4).style(style.scroll());
        below_the_toolbar(style, menu.into(), 300.0)
    }

    /// Thin strips along the edges, by which the window is resized.
    fn edges<'a>(&'a self, style: &Style) -> Element<'a, Message> {
        use mouse::Interaction::{
            ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally, ResizingVertically,
        };
        use window::Direction::{
            East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West,
        };

        if self.prefs.system_title_bar || self.window_size.maximized {
            return space().into();
        }
        let strip = |direction, width: iced::Length, height: iced::Length| {
            let cursor = match direction {
                North | South => ResizingVertically,
                East | West => ResizingHorizontally,
                NorthEast | SouthWest => ResizingDiagonallyUp,
                NorthWest | SouthEast => ResizingDiagonallyDown,
            };
            mouse_area(space().width(width).height(height))
                .on_press(Message::ResizeWindow(direction))
                .interaction(cursor)
        };
        let thin = iced::Length::Fixed(EDGE);
        let line = style.colours.line;
        container(column![
            row![
                strip(NorthWest, thin, thin),
                strip(North, Fill, thin),
                strip(NorthEast, thin, thin)
            ]
            .height(Shrink),
            row![
                strip(West, thin, Fill),
                space().width(Fill).height(Fill),
                strip(East, thin, Fill)
            ],
            row![
                strip(SouthWest, thin, thin),
                strip(South, Fill, thin),
                strip(SouthEast, thin, thin)
            ]
            .height(Shrink),
        ])
        .style(move |_| container::Style {
            border: border::width(1).color(line),
            ..container::Style::default()
        })
        .into()
    }
}

/// The words of an error with a full stop.
fn sentence(words: &str) -> String {
    format!("{}.", words.trim_end().trim_end_matches('.'))
}

fn tabs_height(style: &Style) -> f32 {
    style.height(TOP).max(style.height(35.0) + 8.0)
}

fn bar_height(style: &Style) -> f32 {
    style.height(BAR).max(style.height(35.0) + 10.0)
}

/// A menu at the right, under the toolbar.
fn below_the_toolbar<'a>(
    style: &Style,
    menu: Element<'a, Message>,
    width: f32,
) -> Element<'a, Message> {
    let card = container(menu)
        .padding(6)
        .width(style.size(width))
        .style(style.card());
    let above = tabs_height(style) + bar_height(style) + BELOW;
    let place = iced::Padding {
        top: above,
        right: 10.0,
        ..iced::Padding::ZERO
    };
    container(opaque(card))
        .padding(place)
        .width(Fill)
        .align_x(Right)
        .into()
}
