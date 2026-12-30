//! What the name of a font says about its style. TeX fonts put the style after a family
//! prefix: CMBX10, SFTI1000, CMCSC10. Others spell it out: NimbusSanL-Bold,
//! URWPalladioL-Ital.

pub fn is_bold(font: &str) -> bool {
    let names = ["BX", "Bold", "-Bd", "-Medi", "Demi", "Heavy", "Black"];
    // LinLibertineTB and the like.
    let ends = ["TB", "TBI", "TZ", "-B", "-BI", "-Bol", "-BolIta"];
    names.iter().any(|name| font.contains(name)) || ends.iter().any(|end| font.ends_with(end))
}

pub fn is_italic(font: &str) -> bool {
    ["TI", "SL"]
        .iter()
        .any(|style| tex_style(font) == Some(style))
        || ["Ital", "Obli", "Slanted"]
            .iter()
            .any(|name| font.contains(name))
        || ["TI", "-I", "-It", "-Ita"]
            .iter()
            .any(|end| font.len() > 4 && font.ends_with(end))
}

pub fn is_small_caps(font: &str) -> bool {
    matches!(tex_style(font), Some("CSC" | "CC")) || font.contains("SmallCaps")
}

/// "TI" for CMTI10 or SFTI1000.
fn tex_style(font: &str) -> Option<&str> {
    let rest = font
        .strip_prefix("CM")
        .or_else(|| font.strip_prefix("SF"))?;
    let end = rest.find(|c: char| c.is_ascii_digit())?;
    Some(&rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_are_known_by_the_names_of_the_fonts() {
        for font in ["CMBX10", "SFBX1000", "NimbusSanL-Bold", "Times-Bd"] {
            assert!(is_bold(font) && !is_italic(font), "{font}");
        }
        for font in ["CMCSC10", "CMCC10", "Times-SmallCaps"] {
            assert!(is_small_caps(font), "{font}");
        }
        for font in ["CMTI10", "SFSL1000", "URWPalladioL-Ital", "NimbusSanL-Obli"] {
            assert!(is_italic(font) && !is_bold(font), "{font}");
        }
        for font in ["CMR10", "CMMI10", "Times-Roman", "TI", ""] {
            assert!(
                !is_bold(font) && !is_italic(font) && !is_small_caps(font),
                "{font}"
            );
        }
    }
}
