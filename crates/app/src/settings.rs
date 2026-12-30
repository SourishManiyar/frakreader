//! The settings, in pages. To add one, for example for updates, help or reporting a
//! problem: give it a name in [`Page`], put it into [`GROUPS`] and say what is on it in
//! [`content`]. The list on the left scrolls when there are many.

use std::ops::RangeInclusive;

use iced::widget::{button, center, column, container, opaque, row, scrollable, space, toggler};
use iced::{Center, Element, Fill};

use frakreader_analysis::online::Site;

use crate::brand;
use crate::look::{Look, Reading};
use crate::prefs::{AppTheme, ControlSize, Prefs, UiFont};
use crate::style::{Icon, LARGE_CARD, Style};
use crate::trouble;
use crate::viewer::Message;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Appearance,
    Reading,
    Previews,
    Shortcuts,
    About,
}

/// How the pages are listed. Those of the second group are about the app itself.
const GROUPS: [(&str, &[Page]); 2] = [
    (
        "Settings",
        &[
            Page::Appearance,
            Page::Reading,
            Page::Previews,
            Page::Shortcuts,
        ],
    ),
    (brand::NAME, &[Page::About]),
];

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Reading => "Reading",
            Self::Previews => "Links and previews",
            Self::Shortcuts => "Shortcuts",
            Self::About => "About",
        }
    }
}

/// What scrolls.
pub const CONTENT: &str = "settings";
/// The widest the settings get, in logical pixels.
const WIDTH: f32 = 860.0;

/// How the settings on a page are laid out.
struct Form<'s> {
    style: &'s Style,
    /// There is no room for a setting beside its name, so it goes below.
    narrow: bool,
    /// What the slider for it shows.
    text_size: f32,
    /// Things slide and fade in.
    moves: bool,
}

/// What the keys do, in groups. `main.rs` prints the same list.
pub const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    (
        "Moving in a paper",
        &[
            ("Wheel, arrows, Page Up, Page Down, Space", "Scroll"),
            (
                "Left, Right",
                "Previous or next page, or sideways if zoomed in",
            ),
            ("Home, End", "First page, end of the paper"),
            ("Ctrl + G", "Type the number of a page"),
            ("Alt + Left, Alt + Right", "Back and forward after a jump"),
            (
                "Mouse buttons back, forward",
                "Back and forward after a jump",
            ),
            ("Ctrl + wheel, plus, minus", "Zoom about the cursor"),
            ("Ctrl + 0", "Actual size"),
            ("W", "Fit the width"),
            ("F", "Fit the page"),
            ("Ctrl + R, Ctrl + Shift + R", "Turn the pages right, left"),
            ("2", "Pages side by side, or below each other again"),
            ("3", "The same with the first page alone"),
            ("Ctrl + F", "Search"),
            ("Enter, F3", "Next match"),
            ("Shift + Enter, Shift + F3", "Previous match"),
        ],
    ),
    (
        "References and the box",
        &[
            (
                "Tab, Shift + Tab",
                "Next or previous link or reference, from the first one in view",
            ),
            (
                "N, Shift + N",
                "The same for results, numbers of formulas and entries themselves",
            ),
            (
                "Enter on one of these",
                "Go there. On a result, open its box",
            ),
            (
                "B on one of these",
                "Open its box. Arrows, Page Up, Page Down and Space scroll it",
            ),
            ("Rest on a link or a reference", "Preview what it leads to"),
            (
                "Right click on a link or a reference",
                "Read what it leads to in a box that stays, or close it again",
            ),
            (
                "Right click on a result, a formula number or an entry",
                "Show it in that box, with where it is used",
            ),
            (
                "Right click anywhere else",
                "Close the box. On a link in it, show that instead",
            ),
            (
                "The pin in the box",
                "Keep it beside the pages, also after a restart",
            ),
            (
                "O",
                "Open the cited paper of a preview or the box in the browser",
            ),
            ("U", "List where that is used what the box shows"),
            ("T", "List what the result in the box needs"),
        ],
    ),
    (
        "Lists and the graph",
        &[
            (
                "Arrows, Enter, B, T, Backspace in what a result needs",
                "Choose and open, go there, open its box, make it the top, back",
            ),
            (
                "G",
                "Show what a result needs as a graph over the pages, or bring the pages back",
            ),
            (
                "Arrows, Enter, T, Backspace, F in the graph",
                "Go from box to box, go there, make it the top, back, see all",
            ),
            (
                "Wheel, drag, Ctrl + wheel on the graph",
                "Move it, zoom about the cursor. A double click beside the boxes shows all",
            ),
            (
                "Click on a box, on an arrow",
                "Go there, read the sentences that it stands for",
            ),
            (
                "Delete in the panel",
                "Remove a pin or a highlight, take a correction back",
            ),
            (
                "Shift + arrows on a pin, 1 to 5 on a highlight",
                "Move it, change its colour",
            ),
            (
                "Left, Right in the outline",
                "Fold an entry, or open it. Enter goes there",
            ),
        ],
    ),
    (
        "Marking and putting right",
        &[
            ("Drag, Shift + click", "Select text"),
            ("Double click, triple click", "Select a word or a line"),
            ("Ctrl + C", "Copy what is selected"),
            ("H", "Highlight what is selected, in the colour used last"),
            ("Click on a highlight", "Change its colour or remove it"),
            (
                "C",
                "Put something right: the row or box at the keyboard or the cursor, its proof, or the reference in the box. Where a line is asked for, Up and Down mark it",
            ),
            ("R", "Make the selected words a reference"),
            (
                "Ctrl + Z, Ctrl + Shift + Z",
                "Undo and redo highlights, corrections and changes of the outline, the last one first",
            ),
            (
                "Ctrl + S",
                "Save the highlights and the outline into the PDF or a copy",
            ),
        ],
    ),
    (
        "Changing the outline",
        &[
            (
                "F2",
                "Edit it in the sidebar. The other keys below are for there",
            ),
            (
                "B, also on the pages",
                "Add an entry: for the selected words, else for the line at the cursor or the top of what is seen",
            ),
            (
                "Up, Down",
                "Another entry. Above the first one are the buttons",
            ),
            (
                "Enter, or a click",
                "Type the title. Enter takes it, Esc leaves it as it was, Up and Down go on to the next one",
            ),
            ("F2 while typing", "On to the page, and to the height on it"),
            (
                "Tab, Shift + Tab",
                "One level deeper, or higher, with what is below it",
            ),
            (
                "Shift + Up, Down, or drag it",
                "Move an entry, with what is below it. Dragged to the side, it changes the level",
            ),
            (
                "Delete, Shift + Delete",
                "Delete an entry with what is below it, or alone",
            ),
            (
                "Space, V",
                "Go where the entry leads, or let it lead to what is seen",
            ),
            ("C, right click", "All that can be done with an entry"),
            (
                "Ctrl + Z, Ctrl + Shift + Z",
                "Undo and redo the changes one by one",
            ),
            (
                "Ctrl + Enter",
                "Apply all changes, as one step. Esc drops them, but asks first",
            ),
        ],
    ),
    (
        "The window",
        &[
            ("F9", "Show or hide the sidebar"),
            ("Shift + F9", "Outline or small pages in the sidebar"),
            ("F8", "Show or hide the panel on the right"),
            (
                "Shift + F8",
                "The next list in it: pinned results, highlights, usages, what a result needs, corrections",
            ),
            (
                "F6, Shift + F6",
                "The keyboard goes to the next part of the window: the other side of a split view, the box, the sidebar, the panel, the toolbar, the tabs",
            ),
            (
                "Tab, arrows, Enter or Space in a part or a menu",
                "Go around in it, use what has the frame",
            ),
            ("Esc", "Close what was opened last, or go back to the pages"),
            ("D", "Next reading mode: light, sepia, dark"),
            ("Ctrl + comma", "Settings"),
            ("Ctrl + O, Ctrl + T", "Open files in new tabs"),
            ("Ctrl + W", "Close the tab"),
            ("Ctrl + Tab", "Next tab"),
            ("Ctrl + Shift + Tab", "Previous tab"),
            (
                "Ctrl + Shift + Page Up, Page Down",
                "Move the tab along the row",
            ),
            (
                "Drag a tab along the row",
                "Put it elsewhere, or take it out of a split view",
            ),
            (
                "Drag a tab onto the page",
                "See both together, on the side where it is let go",
            ),
            (
                "Ctrl + \\",
                "Show this paper twice, or take a split view apart",
            ),
            ("Ctrl + P", "Print"),
        ],
    ),
];

/// `text_size` is where its slider is while it is dragged, and `window` the width of the
/// window.
pub fn view<'a>(
    style: &Style,
    prefs: &Prefs,
    text_size: Option<f32>,
    moves: bool,
    page: Page,
    window: f32,
) -> Element<'a, Message> {
    // The list, and what is left beside it for a setting.
    let list_width = style.letters(200.0).min(window * 0.3);
    let room = WIDTH.min(window - 48.0) - list_width - 56.0;
    let form = Form {
        style,
        narrow: room < style.letters(500.0),
        text_size: text_size.unwrap_or(prefs.text_size),
        moves,
    };
    let mut list = column![].spacing(2);
    for (index, (group, pages)) in GROUPS.into_iter().enumerate() {
        let above = if index == 0 { 4.0 } else { 18.0 };
        let padding = iced::Padding {
            top: above,
            left: 12.0,
            bottom: 6.0,
            right: 12.0,
        };
        list = list.push(container(style.note(group)).padding(padding));
        for entry in pages {
            let label = iced::widget::text(entry.name()).font(style.font);
            let entry = button(label.size(style.letters(14.0)).height(Fill).align_y(Center))
                .on_press(Message::ShowSettings(*entry))
                .padding([0, 12])
                .width(Fill)
                .height(style.row())
                .style(style.plain(*entry == page));
            list = list.push(style.reached(entry, true));
        }
    }
    let colours = style.colours;
    let list = container(scrollable(list.padding(8)).style(style.scroll()))
        .padding([6, 0])
        .width(list_width)
        .height(Fill)
        .style(move |_| container::Style {
            border: iced::Border {
                radius: iced::border::left(LARGE_CARD - 1.0),
                ..iced::Border::default()
            },
            ..container::background(colours.panel)
        });
    let title = row![
        style
            .strong(page.name())
            .size(style.letters(19.0))
            .width(Fill),
        style.icon_button(
            Icon::Close,
            "Close (Esc)",
            Some(Message::CloseOverlay),
            false
        ),
    ];
    let content = scrollable(
        container(content(&form, prefs, page)).padding(iced::Padding {
            right: 16.0,
            ..iced::Padding::ZERO
        }),
    )
    .id(CONTENT)
    .height(Fill)
    .style(style.scroll());
    let content = column![title.align_y(Center), content].spacing(8);
    let divider = container(space())
        .width(1)
        .height(Fill)
        .style(style.filled(colours.line));
    let card = row![
        list,
        divider,
        container(content).padding(iced::Padding {
            top: 16.0,
            left: 26.0,
            bottom: 16.0,
            right: 12.0,
        })
    ];
    let card = container(card)
        .padding(1)
        .max_width(WIDTH)
        .max_height(600)
        .style(style.large_card());
    center(opaque(card)).padding(24).into()
}

fn content<'a>(form: &Form<'_>, prefs: &Prefs, page: Page) -> Element<'a, Message> {
    match page {
        Page::Appearance => appearance(form, prefs),
        Page::Reading => reading(form, prefs),
        Page::Previews => previews(form, prefs),
        Page::Shortcuts => shortcuts(form.style),
        Page::About => about(form.style),
    }
}

fn appearance<'a>(form: &Form<'_>, prefs: &Prefs) -> Element<'a, Message> {
    let style = form.style;
    let themes = [("Light", AppTheme::Light), ("Dark", AppTheme::Dark)];
    let sizes = [
        ("Small", ControlSize::Small),
        ("Medium", ControlSize::Medium),
        ("Large", ControlSize::Large),
    ];
    let text_size = iced::widget::slider(Prefs::TEXT_RANGE, form.text_size, Message::TextSize)
        .step(1.0_f32)
        .on_release(Message::TextSizeChosen)
        .style(style.slider());
    let text_size = style.slides(text_size, Some(Message::TextSizeChosen));
    column![
        option(
            form,
            "Window colours",
            "Toolbar, sidebar and menus. The page has its own, under Reading",
            style.choice(themes, Some(prefs.theme), Message::Theme),
        ),
        option(
            form,
            "Font",
            "For the window, not for papers. System is the font of your desktop",
            style.choice(UiFont::ALL, Some(prefs.font), Message::Font),
        ),
        option(
            form,
            "Text size",
            "Tabs, sidebar, menus and settings",
            with_value(style, format!("{:.0}", form.text_size), text_size),
        ),
        option(
            form,
            "Size of controls",
            "Buttons and the space around them",
            style.choice(sizes, Some(prefs.size), Message::Size),
        ),
        option(
            form,
            "System title bar",
            "Instead of the window buttons beside the tabs",
            switch(style, prefs.system_title_bar, Message::SystemTitleBar),
        ),
        option(
            form,
            "Movements",
            "What opens slides or fades in. Until you choose, as on your desktop",
            switch(style, form.moves, Message::Motion),
        ),
    ]
    .into()
}

fn reading<'a>(form: &Form<'_>, prefs: &Prefs) -> Element<'a, Message> {
    let style = form.style;
    let look = prefs.look;
    let modes = Reading::ALL.map(|reading| (reading.name(), reading));
    let gamma = slider(style, Look::GAMMA_RANGE, look.gamma, 0.01, Message::Gamma);
    let sharpness = slider(
        style,
        Look::SHARPNESS_RANGE,
        look.sharpness,
        0.05,
        Message::Sharpness,
    );
    let speed = slider(
        style,
        Prefs::WHEEL_RANGE,
        prefs.wheel_speed,
        0.1,
        Message::WheelSpeed,
    );
    column![
        option(
            form,
            "Page colours",
            "Also in the toolbar. D changes to the next one",
            style.choice(modes, Some(look.reading), Message::Reading),
        ),
        option(
            form,
            "Gamma of dark pages",
            "Lower makes thin strokes brighter",
            with_value(style, format!("{:.2}", look.gamma), gamma),
        ),
        option(
            form,
            "Sharpness",
            "How strongly the edges of letters are sharpened",
            with_value(style, format!("{:.2}", look.sharpness), sharpness),
        ),
        option(
            form,
            "Scroll speed",
            "Of the mouse wheel. Touchpads follow the system",
            with_value(style, format!("{:.1}", prefs.wheel_speed), speed),
        ),
        option(
            form,
            "Highlight links",
            "Colour the links on a page",
            switch(style, prefs.highlight_links, Message::HighlightLinks),
        ),
    ]
    .into()
}

fn previews<'a>(form: &Form<'_>, prefs: &Prefs) -> Element<'a, Message> {
    let style = form.style;
    let sites = Site::ALL.map(|site| {
        style.check(site.name(), prefs.sites.has(site), move |on| {
            Message::SearchSite(site, on)
        })
    });
    let width = slider(
        style,
        Prefs::PREVIEW_RANGE,
        prefs.preview_width,
        10.0,
        Message::PreviewWidth,
    );
    column![
        option(
            form,
            "Preview on hover",
            "Shows what a link leads to while the cursor rests on it. A right click on the \
             link works either way",
            switch(style, prefs.hover_previews, Message::HoverPreviews),
        ),
        option(
            form,
            "Inferred links",
            "Click references that the paper has no link for, and printed arXiv numbers, \
             DOIs and web addresses",
            switch(style, prefs.inferred.links, Message::InferredLinks),
        ),
        option(
            form,
            "Inferred previews",
            "Show what such references lead to, on hover and with a right click",
            switch(style, prefs.inferred.previews, Message::InferredPreviews),
        ),
        option(
            form,
            "What a result needs",
            "In the panel on the right. The graph can also cover the pages, with G",
            style.choice(
                [("List", false), ("Graph", true)],
                Some(prefs.graph),
                Message::NeedsAsGraph,
            ),
        ),
        option(
            form,
            "Search for cited papers",
            "Where to look for a paper whose entry has neither an arXiv number nor a DOI. With \
             a DOI alone, arXiv is offered as well if it is ticked. The browser opens after a \
             click, with the title and, except on arXiv, the authors",
            column(sites).spacing(style.size(8.0)),
        ),
        option(
            form,
            "Width of previews",
            "The most that a preview takes. The box that stays can also be pulled by its sides",
            with_value(style, format!("{:.0}", prefs.preview_width), width),
        ),
    ]
    .into()
}

fn shortcuts<'a>(style: &Style) -> Element<'a, Message> {
    let mut list = column![];
    for (number, (group, keys)) in SHORTCUTS.iter().enumerate() {
        let name = style.strong(*group).color(style.colours.accent);
        let above = if number == 0 { 4.0 } else { 22.0 };
        list = list.push(container(name).padding(iced::Padding {
            top: above,
            bottom: 6.0,
            ..iced::Padding::ZERO
        }));
        list = list.extend(keys.iter().map(|&(keys, effect)| {
            let keys = style.text(keys).width(iced::Length::FillPortion(2));
            let effect = style.note(effect).width(iced::Length::FillPortion(3));
            container(row![keys, effect].spacing(16).align_y(Center))
                .padding([6, 0])
                .into()
        }));
    }
    list.into()
}

fn about<'a>(style: &Style) -> Element<'a, Message> {
    let version = format!("Version {}", brand::version());
    let pages = row![
        style.other_button("Website", Message::Visit(brand::WEBSITE)),
        style.other_button("Report an error", Message::Visit(brand::REPORT)),
        style.other_button("Copy the line for a report", Message::CopyReport),
    ];
    let name = column![
        style.strong(brand::NAME).size(style.letters(17.0)),
        style.note(version)
    ];
    column![
        row![brand::logo(64.0), name.spacing(4)]
            .spacing(16)
            .align_y(Center),
        style.text("An app for reading papers."),
        pages.spacing(8).wrap(),
        style.note(
            "The first two open in your browser. frakreader itself never goes online and sends nothing. In a report, \
             say what you did and add this line. Do not add a paper that others must not see."
        ),
        style.note(trouble::line()),
        style.note("Licensed under MIT or Apache 2.0, as you choose."),
        style.note(
            "Pages are drawn by PDFium. The window uses Iced and the fonts Inter and Noto \
             Serif (SIL Open Font License) and Open Sans (Apache 2.0)."
        ),
    ]
    .spacing(14)
    .padding([10, 0])
    .into()
}

/// A setting with a line that explains it, and what changes it.
fn option<'a>(
    form: &Form<'_>,
    name: &'a str,
    note: &'a str,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let style = form.style;
    let line = container(space())
        .width(Fill)
        .height(1)
        .style(style.filled(style.colours.line));
    let words = column![style.text(name), style.note(note)].spacing(2);
    let option: Element<'_, Message> = if form.narrow {
        column![words, control.into()].spacing(8).into()
    } else {
        row![words.width(Fill), control.into()]
            .spacing(16)
            .align_y(Center)
            .into()
    };
    column![container(option).padding([12, 0]), line].into()
}

fn with_value<'a>(
    style: &Style,
    value: String,
    slider: Element<'a, Message>,
) -> Element<'a, Message> {
    row![style.text(value), container(slider).width(170)]
        .spacing(12)
        .align_y(Center)
        .into()
}

fn switch<'a>(style: &Style, on: bool, message: fn(bool) -> Message) -> Element<'a, Message> {
    let toggler = toggler(on).size(24).on_toggle(message);
    style.reached(toggler.style(style.toggle()), true)
}

pub fn slider<'a>(
    style: &Style,
    range: RangeInclusive<f32>,
    value: f32,
    step: f32,
    message: fn(f32) -> Message,
) -> Element<'a, Message> {
    let slider = iced::widget::slider(range, value, message).step(step);
    style.slides(slider.style(style.slider()), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_listed_once_with_its_own_name() {
        let pages: Vec<Page> = GROUPS
            .iter()
            .flat_map(|(_, pages)| *pages)
            .copied()
            .collect();
        let mut names: Vec<&str> = pages.iter().map(|page| page.name()).collect();
        assert_eq!(pages[0], Page::default());
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), pages.len());
    }
}
