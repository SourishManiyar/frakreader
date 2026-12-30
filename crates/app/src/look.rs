//! How a page is coloured: light, sepia or dark, and sharpening. The
//! colours of the window around it are a separate choice, see `style.rs`.
//!
//! `page.wgsl` does this work on screen. The Rust version of the formula exists only to
//! test the rule without a graphics card.

/// The colours of the page, whatever those of the window are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    #[default]
    Light,
    Sepia,
    Dark,
}

impl Reading {
    pub const ALL: [Self; 3] = [Self::Light, Self::Sepia, Self::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Sepia => "Sepia",
            Self::Dark => "Dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Light => Self::Sepia,
            Self::Sepia => Self::Dark,
            Self::Dark => Self::Light,
        }
    }
}

/// How page colours are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub reading: Reading,
    /// Below 1 brightens thin strokes in dark mode.
    pub gamma: f32,
    /// OKLab lightness given to white paper in dark mode.
    pub background: f32,
    /// OKLab lightness given to black ink in dark mode.
    pub foreground: f32,
    /// How strongly edges are sharpened. 0 shows the page exactly as rendered.
    pub sharpness: f32,
}

impl Look {
    pub const GAMMA_RANGE: std::ops::RangeInclusive<f32> = 0.3..=2.0;
    pub const SHARPNESS_RANGE: std::ops::RangeInclusive<f32> = 0.0..=1.5;
}

impl Default for Look {
    fn default() -> Self {
        Self {
            reading: Reading::Light,
            gamma: 0.45, // chosen by eye
            background: 0.22,
            foreground: 0.93,
            sharpness: 0.25, // chosen by eye on a 92 dpi screen
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Look, Reading};

    type Rgb = [f32; 3];

    fn multiply(m: [[f32; 3]; 3], v: Rgb) -> Rgb {
        m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
    }

    /// Björn Ottosson's OKLab, from linear sRGB.
    fn to_oklab(linear: Rgb) -> Rgb {
        let lms = multiply(
            [
                [0.412_221_46, 0.536_332_55, 0.051_445_995],
                [0.211_903_5, 0.680_699_5, 0.107_396_96],
                [0.088_302_46, 0.281_718_85, 0.629_978_7],
            ],
            linear,
        );
        multiply(
            [
                [0.210_454_26, 0.793_617_8, -0.004_072_047],
                [1.977_998_5, -2.428_592_2, 0.450_593_7],
                [0.025_904_037, 0.782_771_77, -0.808_675_77],
            ],
            lms.map(f32::cbrt),
        )
    }

    fn from_oklab(lab: Rgb) -> Rgb {
        let lms = multiply(
            [
                [1.0, 0.396_337_78, 0.215_803_76],
                [1.0, -0.105_561_346, -0.063_854_17],
                [1.0, -0.089_484_18, -1.291_485_5],
            ],
            lab,
        );
        multiply(
            [
                [4.076_741_7, -3.307_711_6, 0.230_969_94],
                [-1.268_438, 2.609_757_4, -0.341_319_4],
                [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
            ],
            lms.map(|x| x * x * x),
        )
    }

    fn decode(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn encode(c: f32) -> f32 {
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    }

    /// The dark-mode colour of an sRGB pixel. Must match `darken` in `page.wgsl`.
    fn darken(look: Look, pixel: Rgb) -> Rgb {
        let [lightness, a, b] = to_oklab(pixel.map(decode));
        let ink = (1.0 - lightness).clamp(0.0, 1.0);
        let lightness =
            look.background + (look.foreground - look.background) * ink.powf(look.gamma);
        from_oklab([lightness, a, b]).map(|c| encode(c.clamp(0.0, 1.0)))
    }

    fn lightness(pixel: Rgb) -> f32 {
        to_oklab(pixel.map(decode))[0]
    }

    fn dark(gamma: f32) -> Look {
        Look {
            reading: Reading::Dark,
            gamma,
            ..Look::default()
        }
    }

    #[test]
    fn paper_and_ink_get_the_chosen_lightness_at_any_gamma() {
        for gamma in [0.3, 1.0, 2.0] {
            let look = dark(gamma);
            assert!((lightness(darken(look, [1.0; 3])) - look.background).abs() < 0.002);
            assert!((lightness(darken(look, [0.0; 3])) - look.foreground).abs() < 0.002);
        }
    }

    #[test]
    fn grey_stays_grey_and_order_is_reversed() {
        let mut previous = f32::INFINITY;
        for step in 0..=10 {
            let [r, g, b] = darken(dark(0.7), [step as f32 / 10.0; 3]);
            assert!((r - g).abs() < 0.002 && (g - b).abs() < 0.002);
            assert!(g < previous, "lighter paper must become darker");
            previous = g;
        }
    }

    #[test]
    fn gamma_below_one_brightens_the_faint_edges_of_strokes() {
        let edge = [0.8; 3];
        assert!(darken(dark(0.5), edge)[0] > darken(dark(1.0), edge)[0]);
        assert!(darken(dark(1.0), edge)[0] > darken(dark(1.8), edge)[0]);
    }

    #[test]
    fn colours_keep_their_hue() {
        for pixel in [[0.7, 0.2, 0.2], [0.2, 0.3, 0.7], [0.1, 0.5, 0.2]] {
            let hue = |p: Rgb| {
                let [_, a, b] = to_oklab(p.map(decode));
                b.atan2(a)
            };
            let after = darken(dark(1.0), pixel);
            assert!((hue(pixel) - hue(after)).abs() < 0.1, "{pixel:?} {after:?}");
        }
    }
}
