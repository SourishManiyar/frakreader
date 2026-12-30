//! What the user has chosen, and how it is saved: as a number for each name.

use frakreader_analysis::online::{Site, Sites};
use frakreader_model::Rgb;
use frakreader_store::Settings;

use crate::inferred::Allowed;
use crate::look::{Look, Reading};
use crate::style::INKS;

/// The colours of the window. The page has its own, see [`Reading`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppTheme {
    #[default]
    Light,
    Dark,
}

/// How large buttons, texts and spaces are. The page does not change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ControlSize {
    pub fn factor(self) -> f32 {
        match self {
            Self::Small => 0.9,
            Self::Medium => 1.0,
            Self::Large => 1.15,
        }
    }
}

/// The font of the window. All but the last come with the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UiFont {
    #[default]
    Inter,
    OpenSans,
    NotoSerif,
    /// The one the desktop uses.
    System,
}

impl UiFont {
    pub const ALL: [(&'static str, Self); 4] = [
        ("Inter", Self::Inter),
        ("Open Sans", Self::OpenSans),
        ("Noto Serif", Self::NotoSerif),
        ("System", Self::System),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prefs {
    pub theme: AppTheme,
    pub size: ControlSize,
    pub font: UiFont,
    /// The size of ordinary text in the window, in logical pixels.
    pub text_size: f32,
    /// Let the desktop draw a title bar instead of having our own buttons beside the tabs.
    pub system_title_bar: bool,
    pub look: Look,
    /// Colour the links on a page.
    pub highlight_links: bool,
    /// How far a notch of the mouse wheel scrolls, where 1 is the usual distance.
    pub wheel_speed: f32,
    /// Show what a link leads to while the cursor rests on it.
    pub hover_previews: bool,
    /// What works for references that the document has no link for.
    pub inferred: Allowed,
    /// Where cited papers are looked for that have no address.
    pub sites: Sites,
    /// The width of previews of both kinds, in logical pixels. Those with little in them are
    /// narrower.
    pub preview_width: f32,
    /// The colour used last for a highlight.
    pub ink: Rgb,
    /// Show what a result depends on as a graph, not as a list.
    pub graph: bool,
    /// Let things slide and fade in. Nothing until the user has chosen: then it is as on the desktop.
    pub motion: Option<bool>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: AppTheme::default(),
            size: ControlSize::default(),
            font: UiFont::default(),
            text_size: 14.0,
            system_title_bar: false,
            look: Look::default(),
            highlight_links: false,
            wheel_speed: 1.0,
            hover_previews: true,
            inferred: Allowed::ALL,
            sites: Sites::default(),
            preview_width: 760.0,
            ink: INKS[0].on_white,
            graph: false,
            motion: None,
        }
    }
}

/// Given on the command line. They win over what was saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overrides {
    pub theme: Option<AppTheme>,
    pub reading: Option<Reading>,
    pub gamma: Option<f32>,
    pub sharpness: Option<f32>,
    pub wheel_speed: Option<f32>,
    pub highlight_links: Option<bool>,
    /// Both what they do on a click and their previews.
    pub inferred: Option<bool>,
    pub motion: Option<bool>,
}

impl Prefs {
    /// What the slider for the scroll speed covers. The command line allows more.
    pub const WHEEL_RANGE: std::ops::RangeInclusive<f32> = 0.3..=3.0;

    pub const PREVIEW_RANGE: std::ops::RangeInclusive<f32> = 320.0..=1200.0;

    pub const TEXT_RANGE: std::ops::RangeInclusive<f32> = 11.0..=20.0;

    /// Anything that is missing or makes no sense gets its default.
    pub fn new(saved: &Settings, overrides: &Overrides) -> Self {
        let get = |name: &str| saved.get(name).copied();
        let is = |name: &str| get(name).map(|value| value != 0.0);
        let number = |name: &str, range: std::ops::RangeInclusive<f32>| {
            let value = get(name).map(|value| value as f32);
            value.filter(|value| range.contains(value))
        };
        // Until December 2026 this was one setting for the window and the page.
        let was_dark = is("dark") == Some(true);
        let theme = match get("theme") {
            Some(1.0) => Some(AppTheme::Dark),
            Some(_) => Some(AppTheme::Light),
            None => was_dark.then_some(AppTheme::Dark),
        };
        let reading = match get("reading") {
            Some(1.0) => Some(Reading::Dark),
            Some(2.0) => Some(Reading::Sepia),
            Some(_) => Some(Reading::Light),
            None => was_dark.then_some(Reading::Dark),
        };
        let size = match get("size") {
            Some(0.0) => ControlSize::Small,
            Some(2.0) => ControlSize::Large,
            _ => ControlSize::Medium,
        };
        let font = match get("font") {
            Some(1.0) => UiFont::OpenSans,
            Some(2.0) => UiFont::NotoSerif,
            Some(3.0) => UiFont::System,
            _ => UiFont::Inter,
        };
        let look = Look::default();
        let gamma = overrides.gamma.or(number("gamma", Look::GAMMA_RANGE));
        let sharpness = number("sharpness", Look::SHARPNESS_RANGE);
        Self {
            theme: overrides.theme.or(theme).unwrap_or_default(),
            size,
            font,
            text_size: number("text_size", Self::TEXT_RANGE).unwrap_or(14.0),
            system_title_bar: is("system_title_bar").unwrap_or(false),
            look: Look {
                reading: overrides.reading.or(reading).unwrap_or_default(),
                gamma: gamma.unwrap_or(look.gamma),
                sharpness: overrides.sharpness.or(sharpness).unwrap_or(look.sharpness),
                ..look
            },
            highlight_links: overrides
                .highlight_links
                .or(is("highlight_links"))
                .unwrap_or(false),
            wheel_speed: overrides
                .wheel_speed
                .or(number("wheel_speed", 0.2..=10.0))
                .unwrap_or(1.0),
            hover_previews: is("hover_previews").unwrap_or(true),
            inferred: Allowed {
                links: overrides.inferred.or(is("inferred_links")).unwrap_or(true),
                previews: overrides
                    .inferred
                    .or(is("inferred_previews"))
                    .unwrap_or(true),
            },
            sites: {
                // For some days in December 2026 it was one site.
                let before = match get("search_site") {
                    Some(1.0) => Sites::NONE.with(Site::ZbMath, true),
                    Some(2.0) => Sites::NONE.with(Site::Arxiv, true),
                    _ => Sites::default(),
                };
                Site::ALL.into_iter().fold(before, |sites, site| {
                    let on = is(name_of(site)).unwrap_or(sites.has(site));
                    sites.with(site, on)
                })
            },
            preview_width: number("preview_width", Self::PREVIEW_RANGE).unwrap_or(760.0),
            ink: {
                let number = get("highlight_colour").map_or(0, |value| value as usize);
                INKS.get(number).unwrap_or(&INKS[0]).on_white
            },
            graph: is("needs_as_graph").unwrap_or(false),
            motion: overrides.motion.or(is("motion")),
        }
    }

    pub fn save(&self, settings: &mut Settings) {
        let theme = match self.theme {
            AppTheme::Light => 0.0,
            AppTheme::Dark => 1.0,
        };
        let reading = match self.look.reading {
            Reading::Light => 0.0,
            Reading::Dark => 1.0,
            Reading::Sepia => 2.0,
        };
        let size = match self.size {
            ControlSize::Small => 0.0,
            ControlSize::Medium => 1.0,
            ControlSize::Large => 2.0,
        };
        let font = match self.font {
            UiFont::Inter => 0.0,
            UiFont::OpenSans => 1.0,
            UiFont::NotoSerif => 2.0,
            UiFont::System => 3.0,
        };
        let ink = INKS.iter().position(|ink| ink.on_white == self.ink);
        let ink = ink.unwrap_or(0);
        for (name, value) in [
            ("theme", theme),
            ("reading", reading),
            ("size", size),
            ("font", font),
            ("text_size", self.text_size.into()),
            ("system_title_bar", f64::from(self.system_title_bar)),
            ("gamma", self.look.gamma.into()),
            ("sharpness", self.look.sharpness.into()),
            ("highlight_links", self.highlight_links.into()),
            ("wheel_speed", self.wheel_speed.into()),
            ("hover_previews", self.hover_previews.into()),
            ("inferred_links", self.inferred.links.into()),
            ("inferred_previews", self.inferred.previews.into()),
            ("preview_width", self.preview_width.into()),
            ("highlight_colour", ink as f64),
            ("needs_as_graph", self.graph.into()),
        ] {
            settings.insert(name.into(), value);
        }
        if let Some(on) = self.motion {
            settings.insert("motion".into(), on.into());
        }
        for site in Site::ALL {
            let on = self.sites.has(site);
            settings.insert(name_of(site).into(), on.into());
        }
    }
}

/// The name under which it is saved whether a site is searched.
fn name_of(site: Site) -> &'static str {
    match site {
        Site::Arxiv => "search_arxiv",
        Site::Scholar => "search_scholar",
        Site::ZbMath => "search_zbmath",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(settings: &[(&str, f64)]) -> Prefs {
        let settings = settings
            .iter()
            .map(|(name, value)| ((*name).into(), *value));
        Prefs::new(&settings.collect(), &Overrides::default())
    }

    #[test]
    fn what_is_saved_comes_back() {
        for theme in [AppTheme::Light, AppTheme::Dark] {
            for reading in Reading::ALL {
                for (size, (_, font)) in
                    [ControlSize::Small, ControlSize::Medium, ControlSize::Large]
                        .into_iter()
                        .cycle()
                        .zip(UiFont::ALL)
                {
                    let prefs = Prefs {
                        theme,
                        size,
                        font,
                        text_size: 17.0,
                        system_title_bar: true,
                        look: Look {
                            reading,
                            gamma: 0.61,
                            sharpness: 0.0,
                            ..Look::default()
                        },
                        highlight_links: true,
                        wheel_speed: 2.5,
                        hover_previews: false,
                        inferred: Allowed {
                            links: size == ControlSize::Small,
                            previews: size == ControlSize::Large,
                        },
                        sites: Sites::default()
                            .with(Site::ALL[size as usize % 3], font == UiFont::Inter),
                        preview_width: 700.0,
                        ink: INKS[3].on_white,
                        graph: reading == Reading::Dark,
                        motion: [None, Some(true), Some(false)][reading as usize],
                    };
                    let mut settings = Settings::new();
                    prefs.save(&mut settings);
                    assert_eq!(Prefs::new(&settings, &Overrides::default()), prefs);
                }
            }
        }
    }

    #[test]
    fn nothing_or_nonsense_gives_the_defaults() {
        assert_eq!(saved(&[]), Prefs::default());
        let nonsense = saved(&[
            ("gamma", 99.0),
            ("sharpness", f64::NAN),
            ("wheel_speed", -1.0),
            ("size", 7.0),
            ("reading", 9.0),
        ]);
        assert_eq!(nonsense, Prefs::default());
    }

    #[test]
    fn every_combination_of_sites_comes_back_also_none() {
        for chosen in 0..8_u8 {
            let sites = Site::ALL.into_iter().fold(Sites::NONE, |sites, site| {
                sites.with(site, chosen & (1 << site as u8) != 0)
            });
            let prefs = Prefs {
                sites,
                ..Prefs::default()
            };
            // What was saved by the version before does not matter any more.
            let mut settings: Settings = [("search_site".into(), 1.0)].into();
            prefs.save(&mut settings);
            assert_eq!(Prefs::new(&settings, &Overrides::default()), prefs);
        }
    }

    #[test]
    fn the_one_site_of_before_stays_chosen() {
        for (number, site) in [
            (0.0, Site::Scholar),
            (1.0, Site::ZbMath),
            (2.0, Site::Arxiv),
        ] {
            let sites = saved(&[("search_site", number)]).sites;
            assert_eq!(sites, Sites::NONE.with(site, true));
        }
    }

    #[test]
    fn the_old_dark_mode_was_for_both() {
        let old = saved(&[("dark", 1.0)]);
        assert_eq!(
            (old.theme, old.look.reading),
            (AppTheme::Dark, Reading::Dark)
        );
        let new = saved(&[("dark", 1.0), ("theme", 0.0), ("reading", 2.0)]);
        assert_eq!(
            (new.theme, new.look.reading),
            (AppTheme::Light, Reading::Sepia)
        );
    }

    #[test]
    fn the_command_line_wins() {
        let settings = [("gamma".into(), 0.8), ("reading".into(), 1.0)].into();
        let overrides = Overrides {
            gamma: Some(0.5),
            ..Overrides::default()
        };
        let prefs = Prefs::new(&settings, &overrides);
        assert_eq!((prefs.look.gamma, prefs.look.reading), (0.5, Reading::Dark));
    }
}
