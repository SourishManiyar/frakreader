//! How large the window is, and how it comes back the next time. Where it is on the screen is
//! up to the desktop: on Wayland a program can neither ask nor choose.

use frakreader_store::Settings;
use iced::Size;

/// The smallest window that still works, in logical pixels.
pub const LEAST: Size = Size::new(420.0, 300.0);
const MOST: f32 = 9000.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSize {
    /// When it is not maximised, in logical pixels.
    pub normal: Size,
    pub maximized: bool,
}

impl Default for WindowSize {
    fn default() -> Self {
        Self {
            normal: Size::new(1000.0, 1100.0),
            maximized: false,
        }
    }
}

impl WindowSize {
    /// Anything that is missing or makes no sense gets its default.
    pub fn new(saved: &Settings) -> Self {
        let side = |name: &str, least: f32| {
            let value = saved.get(name).map(|value| *value as f32);
            value.filter(|value| (least..=MOST).contains(value))
        };
        let width = side("window_width", LEAST.width);
        let height = side("window_height", LEAST.height);
        let normal = width.zip(height).map(Size::from);
        Self {
            normal: normal.unwrap_or(Self::default().normal),
            maximized: saved.get("window_maximized") == Some(&1.0),
        }
    }

    pub fn save(&self, settings: &mut Settings) {
        settings.insert("window_width".into(), self.normal.width.into());
        settings.insert("window_height".into(), self.normal.height.into());
        settings.insert("window_maximized".into(), self.maximized.into());
    }

    /// The window has this size now. That of a maximised one is not worth remembering.
    pub fn follow(&mut self, size: Size, maximized: bool) {
        self.maximized = maximized;
        if !maximized {
            self.normal = size;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(settings: &[(&str, f64)]) -> WindowSize {
        let settings = settings.iter();
        WindowSize::new(&settings.map(|(name, n)| ((*name).into(), *n)).collect())
    }

    #[test]
    fn a_maximised_window_remembers_the_size_it_had_before() {
        let mut window = WindowSize::default();
        window.follow(Size::new(800.0, 700.0), false);
        window.follow(Size::new(1920.0, 1080.0), true);
        let mut settings = Settings::new();
        window.save(&mut settings);
        let back = WindowSize::new(&settings);
        assert_eq!(back, window);
        assert_eq!((back.normal.width, back.normal.height), (800.0, 700.0));
        assert!(back.maximized);
        window.follow(Size::new(800.0, 700.0), false);
        window.save(&mut settings);
        assert!(!WindowSize::new(&settings).maximized);
    }

    #[test]
    fn nothing_or_nonsense_gives_the_usual_size() {
        assert_eq!(saved(&[]), WindowSize::default());
        for bad in [0.0, -900.0, 299.0, 1e9, f64::NAN, f64::INFINITY] {
            let window = saved(&[("window_width", 800.0), ("window_height", bad)]);
            assert_eq!(window, WindowSize::default(), "{bad}");
        }
        let half = saved(&[("window_width", 800.0), ("window_maximized", 1.0)]);
        assert_eq!(half.normal, WindowSize::default().normal);
        assert!(half.maximized);
    }
}
