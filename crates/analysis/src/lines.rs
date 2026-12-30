use frakreader_model::{PageText, Rect};

/// Characters next to each other in one font and size.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The font name without its subset prefix ("ABCDEF+").
    pub font: String,
    /// In points, rounded to a tenth.
    pub size: f32,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub bounds: Rect,
    pub runs: Vec<Run>,
}

impl Line {
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

/// Splits a page at the line ends reported by the backend. Blank lines are dropped.
/// A space takes the style of the text before it, so that it never starts a run.
pub fn lines(page: &PageText) -> Vec<Line> {
    page.chars
        .split(|c| c.value == '\n')
        .filter_map(|chars| {
            let mut bounds: Option<Rect> = None;
            let mut runs: Vec<Run> = Vec::new();
            for char in chars {
                if char.value.is_whitespace() {
                    if let Some(run) = runs.last_mut() {
                        run.text.push(' ');
                    }
                    continue;
                }
                bounds = Some(bounds.map_or(char.bounds, |b| union(b, char.bounds)));
                let font = page.fonts.get(usize::from(char.font));
                let font = without_subset_prefix(font.map_or("", String::as_str));
                let size = (char.size * 10.0).round() / 10.0;
                match runs.last_mut() {
                    Some(run) if run.font == font && run.size == size => run.text.push(char.value),
                    _ => runs.push(Run {
                        font: font.to_owned(),
                        size,
                        text: char.value.to_string(),
                    }),
                }
            }
            Some(Line {
                bounds: bounds?,
                runs,
            })
        })
        .collect()
}

pub fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// Subset fonts are named "ABCDEF+Name": six capitals and a plus sign.
pub fn without_subset_prefix(font: &str) -> &str {
    match font.split_once('+') {
        Some((tag, name)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => name,
        _ => font,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use frakreader_model::Char;

    fn page(parts: &[(&str, u16)]) -> PageText {
        let mut chars = Vec::new();
        for (text, font) in parts {
            for value in text.chars() {
                let left = chars.len() as f32;
                chars.push(Char {
                    value,
                    font: *font,
                    size: 9.963,
                    bounds: Rect {
                        left,
                        top: 10.0,
                        right: left + 1.0,
                        bottom: 20.0,
                    },
                });
            }
        }
        PageText {
            squares: Vec::new(),
            fonts: vec!["ABCDEF+CMBX10".into(), "CMR10".into()],
            chars,
        }
    }

    #[test]
    fn runs_follow_fonts_and_spaces_join_the_run_before() {
        let lines = lines(&page(&[("Lemma 1.", 0), (" A tile.\n \nNext", 1)]));
        assert_eq!(lines.len(), 2, "the blank line is dropped");
        let runs: Vec<_> = lines[0]
            .runs
            .iter()
            .map(|r| (r.font.as_str(), r.size, r.text.as_str()))
            .collect();
        assert_eq!(
            runs,
            [("CMBX10", 10.0, "Lemma 1. "), ("CMR10", 10.0, "A tile.")]
        );
        assert_eq!(lines[0].bounds.left, 0.0);
        assert_eq!(lines[1].text(), "Next");
    }

    #[test]
    fn only_real_subset_prefixes_are_removed() {
        assert_eq!(without_subset_prefix("ABCDEF+CMR10"), "CMR10");
        assert_eq!(without_subset_prefix("C+Font"), "C+Font");
        assert_eq!(without_subset_prefix("CMR10"), "CMR10");
    }
}
