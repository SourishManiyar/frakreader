//! The frakreader window. Run with `--help` for the options.

mod bench;
mod brand;
mod choosing;
mod chosen;
mod corrections;
mod desktop;
mod draft;
mod drag;
mod editor;
mod entry;
mod graph;
mod graph_view;
mod highlight_bar;
mod highlight_list;
mod highlights;
mod hint;
mod history;
mod indexer;
mod inferred;
mod lines;
mod look;
mod menu;
mod motion;
mod name;
mod needs;
mod opened;
mod outline;
mod page;
mod panel;
mod prefs;
mod preview;
mod reach;
mod replace;
mod saver;
mod scroll_bar;
mod search;
mod selection;
mod settings;
mod sidebar;
mod split;
mod splitter;
mod startup;
mod strokes;
mod style;
mod tab;
mod thumbnails;
mod trouble;
mod usages;
mod viewer;
mod window;
mod window_size;

use std::path::PathBuf;
use std::process::ExitCode;

use look::{Look, Reading};
use prefs::{AppTheme, Overrides, Prefs};
use viewer::{Benched, Options, Viewer};
use window_size::WindowSize;

const USAGE: &str = "\
frakreader, a PDF reader for maths papers

usage: frakreader [OPTIONS] [FILE]...

  --version         print the version
  --help            print this
  --page N          start at page N
  --reading MODE    colours of the page: light, sepia or dark
  --theme THEME     colours of the window: light or dark
  --dark            both dark
  --gamma G         dark-mode gamma, 0.3 to 2, 0.45 if not given
  --sharpness S     0 (as rendered) to 1.5
  --zoom PERCENT    start at this zoom instead of fitting the width
  --search TEXT     look for this in the first file
  --graph NAME      show what this result of the first file depends on, such as 'Lemma 2.1'
  --scroll-speed S  mouse wheel speed, 0.2 to 10, 1 if not given
  --highlight-links colour the links on the pages
  --no-inferred     no links and previews that the app has worked out itself
  --movements on    let what opens slide and fade in, or off. Else as in the settings
  --outline         start with the outline shown
  --thumbnails      start with small pictures of the pages shown
  --split           show the first two files together, or the only one twice
  --fresh           neither restore nor save tabs, places and settings
  --window WxH      size of the window, otherwise as it was left, or 1000x1100
  --cache MB        limit for rendered tiles
  --snapshot FILE   write what the window shows to a PPM file, then quit
  --timings         print when the first page was shown, and how long a search took
  --bench           scroll, jump and zoom through FILE, print the timings, then quit
  --bench-previews  the same with previews and pinned results
  --bench-graph     the same with the largest graph of what a result depends on
  --bench-motion    the same with what slides, fades and grows when it opens
  --bench-highlights N  make N highlights and save them into FILE, which must be a copy in
                    the folder for temporary files

Each FILE gets a tab, next to those of the last session. The options --page and --zoom
are for the first one.

Keys:";

/// With the keys, which the settings show as well.
fn usage() -> String {
    let mut text = USAGE.to_owned();
    for (group, keys) in settings::SHORTCUTS {
        text += &format!("\n{group}:\n");
        for (keys, effect) in *keys {
            text += &format!("  {keys:42} {effect}\n");
        }
    }
    text.trim_end().to_owned()
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        files: Vec::new(),
        page: None,
        overrides: Overrides::default(),
        sidebar: None,
        data: desktop::data_folder(),
        zoom: None,
        search: None,
        graph: None,
        split: false,
        cache_bytes: viewer::CACHE_BYTES,
        snapshot: None,
        timings: false,
        bench: None,
        window: None,
        title_bar: false,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--page" => {
                let page: usize = value()?.parse().map_err(|_| "--page needs a number")?;
                options.page = Some(page.checked_sub(1).ok_or("pages start at 1")?);
            }
            "--dark" => {
                options.overrides.reading = Some(Reading::Dark);
                options.overrides.theme = Some(AppTheme::Dark);
            }
            "--reading" => {
                options.overrides.reading = Some(match value()?.as_str() {
                    "light" => Reading::Light,
                    "sepia" => Reading::Sepia,
                    "dark" => Reading::Dark,
                    _ => return Err("--reading must be light, sepia or dark".into()),
                });
            }
            "--theme" => {
                options.overrides.theme = Some(match value()?.as_str() {
                    "light" => AppTheme::Light,
                    "dark" => AppTheme::Dark,
                    _ => return Err("--theme must be light or dark".into()),
                });
            }
            "--outline" => options.sidebar = Some(sidebar::Kind::Outline),
            "--thumbnails" => options.sidebar = Some(sidebar::Kind::Pages),
            "--fresh" => options.data = None,
            "--gamma" => {
                let gamma = value()?.parse().map_err(|_| "--gamma needs a number")?;
                if !Look::GAMMA_RANGE.contains(&gamma) {
                    return Err("--gamma must be between 0.3 and 2".into());
                }
                options.overrides.gamma = Some(gamma);
            }
            "--sharpness" => {
                let sharpness = value()?.parse().map_err(|_| "--sharpness needs a number")?;
                if !Look::SHARPNESS_RANGE.contains(&sharpness) {
                    return Err("--sharpness must be between 0 and 1.5".into());
                }
                options.overrides.sharpness = Some(sharpness);
            }
            "--zoom" => {
                let percent: f64 = value()?.parse().map_err(|_| "--zoom needs a number")?;
                if !(5.0..=1000.0).contains(&percent) {
                    return Err("--zoom must be between 5 and 1000".into());
                }
                options.zoom = Some(percent / 100.0);
            }
            "--split" => options.split = true,
            "--search" => options.search = Some(value()?),
            "--graph" => options.graph = Some(value()?),
            "--highlight-links" => options.overrides.highlight_links = Some(true),
            "--no-inferred" => options.overrides.inferred = Some(false),
            "--movements" => {
                options.overrides.motion = Some(match value()?.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err("--movements needs on or off".into()),
                });
            }
            "--scroll-speed" => {
                let speed = value()?.parse();
                let speed = speed.map_err(|_| "--scroll-speed needs a number")?;
                if !(0.2..=10.0).contains(&speed) {
                    return Err("--scroll-speed must be between 0.2 and 10".into());
                }
                options.overrides.wheel_speed = Some(speed);
            }
            "--window" => {
                let size = value()?;
                let sides = size.split_once('x');
                let sides = sides.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                let sane = |side: &f32| (200.0..=9000.0).contains(side);
                let sides = sides.filter(|(w, h)| sane(w) && sane(h));
                let sides = sides.ok_or("--window needs a size such as 1000x1100")?;
                options.window = Some(WindowSize {
                    normal: sides.into(),
                    maximized: false,
                });
            }
            "--cache" => {
                let megabytes: usize = value()?.parse().map_err(|_| "--cache needs a number")?;
                if megabytes > 1000 {
                    return Err("--cache must be at most 1000".into());
                }
                options.cache_bytes = megabytes * 1_000_000;
            }
            "--snapshot" => options.snapshot = Some(PathBuf::from(value()?)),
            "--timings" => options.timings = true,
            "--bench" => options.bench = Some(Benched::Pages),
            "--bench-previews" => options.bench = Some(Benched::Previews),
            "--bench-graph" => options.bench = Some(Benched::Graph),
            "--bench-motion" => options.bench = Some(Benched::Motion),
            "--bench-highlights" => {
                let count = value()?.parse();
                let count = count.map_err(|_| "--bench-highlights needs a number")?;
                options.bench = Some(Benched::Highlights(count));
            }
            flag if flag.starts_with('-') => return Err(usage()),
            file => options.files.push(PathBuf::from(file)),
        }
    }
    Ok(options)
}

/// What is only printed, on its own.
fn answer(argument: &str) -> Option<String> {
    match argument {
        "--version" | "-V" => Some(format!("{} {}", brand::NAME, brand::version())),
        "--help" | "-h" => Some(usage()),
        _ => None,
    }
}

fn main() -> ExitCode {
    // Only if it comes first: a paper may have any name.
    if let Some(answer) = std::env::args().nth(1).as_deref().and_then(answer) {
        println!("{answer}");
        return ExitCode::SUCCESS;
    }
    let mut options = match parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    if let Some(missing) = startup::no_desktop() {
        eprintln!("{missing}");
        return ExitCode::FAILURE;
    }
    startup::prepare();
    trouble::watch(options.data.clone());
    // Read before there is a window, which would otherwise be seen to change its size.
    let saved = options.data.as_deref().map(frakreader_store::settings);
    let saved = saved.unwrap_or_default();
    let window = options.window.unwrap_or_else(|| WindowSize::new(&saved));
    options.window = Some(window);
    options.title_bar = Prefs::new(&saved, &options.overrides).system_title_bar;
    let decorations = options.title_bar;
    let boot = move || Viewer::new(&options);
    let mut app = iced::application(boot, Viewer::update, Viewer::view);
    for font in style::FONTS {
        app = app.font(font);
    }
    let result = app
        .title(Viewer::title)
        .theme(Viewer::theme)
        .subscription(Viewer::subscription)
        .exit_on_close_request(false)
        .window(iced::window::Settings {
            size: window.normal,
            maximized: window.maximized,
            min_size: Some(window_size::LEAST),
            // Ours are beside the tabs. The settings can bring back those of the desktop. If
            // they came later, they would take their height from the window at every start.
            decorations,
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: brand::APPLICATION_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if matches!(error, iced::Error::GraphicsCreationFailed(_)) {
                startup::try_next_backend();
            }
            eprintln!(
                "{error}\nIf you think that this should work, please report it at {}, with this line:\n  {}",
                brand::REPORT,
                trouble::line()
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AppTheme, Reading, answer, parse};

    fn options(args: &[&str]) -> Result<super::Options, String> {
        parse(args.iter().map(ToString::to_string))
    }

    #[test]
    fn the_version_has_two_numbers_unless_it_only_mends_errors() {
        let said = answer("--version").unwrap();
        let version = said.strip_prefix("frakreader ").unwrap();
        assert!(!version.ends_with(".0"), "{version}");
        assert!(env!("CARGO_PKG_VERSION").starts_with(version));
        assert!(answer("--help").unwrap().contains("--version"));
        assert_eq!(answer("a.pdf"), None);
    }

    #[test]
    fn arguments_are_checked() {
        let good = options(&["--page", "3", "--dark", "--gamma", "0.5", "a.pdf"]).unwrap();
        assert_eq!(good.page, Some(2));
        assert_eq!(good.overrides.theme, Some(AppTheme::Dark));
        assert_eq!(good.overrides.reading, Some(Reading::Dark));
        assert_eq!(good.overrides.gamma, Some(0.5));
        let links = options(&["--highlight-links", "--no-inferred"]).unwrap();
        assert_eq!(links.overrides.highlight_links, Some(true));
        assert_eq!(links.overrides.inferred, Some(false));
        for (word, on) in [("on", true), ("off", false)] {
            let moves = options(&["--movements", word]).unwrap();
            assert_eq!(moves.overrides.motion, Some(on));
        }
        assert!(options(&["--movements", "slow"]).is_err());
        let mixed = options(&["--theme", "dark", "--reading", "sepia"]).unwrap();
        assert_eq!(mixed.overrides.theme, Some(AppTheme::Dark));
        assert_eq!(mixed.overrides.reading, Some(Reading::Sepia));
        for bad in [
            &["--page", "0"][..],
            &["--gamma", "9"],
            &["--reading", "blue"],
            &["--theme", "sepia"],
            &["--sharpness", "-1"],
            &["--page"],
            &["--zoom", "0"],
            &["--zoom", "NaN"],
            &["--scroll-speed", "0"],
            &["--scroll-speed", "NaN"],
            &["--window", "1000"],
            &["--window", "NaNx500"],
            &["--window", "500x99999"],
            &["-x"],
        ] {
            assert!(options(bad).is_err(), "{bad:?}");
        }
    }
}
