//! PDFium against the LaTeX fixtures.

mod common;

use common::{fixture, one_at_a_time, open};
use frakreader_model::{Area, Image, PixelFormat, PixelSize};
use frakreader_pdf::{Backend, Error, Pdfium};

fn full(width: u32, height: u32) -> PixelSize {
    PixelSize { width, height }
}

fn whole_page(name: &str, size: PixelSize) -> Image {
    let image = open(name).render(0, size, size.all());
    image.expect("page renders")
}

#[test]
fn black_text_renders_as_grey_at_the_exact_size_asked_for() {
    let _guard = one_at_a_time();
    let image = whole_page("shared-numbering-plain.pdf", full(901, 1167));
    assert_eq!((image.width, image.height), (901, 1167));
    assert_eq!(image.format, PixelFormat::Grey);
    assert_eq!(image.pixels.len(), 901 * 1167);
    assert!(image.pixels.contains(&255), "the paper is white");
    assert!(image.pixels.iter().any(|&p| p < 40), "the text is dark");
}

/// PDFium leaves out `hyperref`'s coloured link boxes, so linking a paper does not cost
/// it the greyscale path. The app has to draw link highlights itself.
#[test]
fn hyperref_link_boxes_are_not_drawn() {
    let _guard = one_at_a_time();
    let image = whole_page("shared-numbering-linked.pdf", full(901, 1167));
    assert_eq!(image.format, PixelFormat::Grey);
}

/// The square of `amsthm` is drawn and not written.
#[test]
fn the_squares_that_end_proofs_are_found() {
    let _guard = one_at_a_time();
    let document = open("proofs-plain.pdf");
    let squares = |page: usize| document.text(page).expect("text extracts").squares;
    // The black bar of the figure on page 2 is none.
    assert_eq!([0, 1, 2].map(|page| squares(page).len()), [2, 3, 0]);
    let first = squares(0)[0];
    let (width, height) = (first.right - first.left, first.bottom - first.top);
    assert!(
        (5.0..9.0).contains(&width) && (5.0..9.0).contains(&height),
        "{first:?}"
    );
    assert!((230.0..310.0).contains(&first.top), "{first:?}");
}

/// Each on a line of its own.
#[test]
fn squares_are_found_however_they_are_drawn_and_dots_are_none() {
    let _guard = one_at_a_time();
    let text = open("squares.pdf").text(0).expect("text extracts");
    let line = |word: &str| {
        let letters: Vec<_> = text
            .chars
            .iter()
            .filter(|c| !c.value.is_whitespace())
            .collect();
        let is_it = |at: &usize| {
            let own = letters[*at..].iter().map(|c| c.value).take(word.len());
            own.eq(word.chars())
        };
        letters[(0..letters.len()).find(is_it).expect("it is there")].bounds
    };
    let has_square = |word: &str| {
        let own = line(word);
        let near = |square: &&frakreader_model::Rect| {
            let middle = (square.top + square.bottom) / 2.0;
            (own.top - 2.0..own.bottom + 2.0).contains(&middle)
        };
        text.squares.iter().filter(near).count()
    };
    let words = [
        "Fourbars",
        "Ablack",
        "Fourimages",
        "Adot",
        "Abar",
        "Oneimage",
        "Somepicture",
    ];
    let wanted = [1, 1, 1, 0, 0, 1, 0];
    assert_eq!(words.map(has_square), wanted, "{:?}", text.squares);
}

#[test]
fn characters_carry_tex_font_names_sizes_and_positions() {
    let _guard = one_at_a_time();
    let text = open("shared-numbering-plain.pdf")
        .text(0)
        .expect("text extracts");
    let string: String = text.chars.iter().map(|c| c.value).collect();
    let at = string.find("Lemma 1.2").expect("the lemma heading");
    let first = text.chars[string[..at].chars().count()];
    let font = &text.fonts[usize::from(first.font)];
    assert!(font.contains("CMBX10"), "unexpected font {font}");
    assert!((first.size - 9.96).abs() < 0.05, "size {}", first.size);
    // Positions from `pdftotext -bbox`: the word starts at x = 133.768, y = 329.9.
    assert!((first.bounds.left - 133.77).abs() < 1.0, "{first:?}");
    assert!(
        first.bounds.top > 320.0 && first.bounds.bottom < 345.0,
        "{first:?}"
    );
}

#[test]
fn a_password_opens_a_document_and_a_wrong_one_does_not() {
    let _guard = common::one_at_a_time();
    let pdfium = Pdfium::load().unwrap();
    for (name, password) in [
        ("password-aes.pdf", "Erdős 42"),
        ("password-rc4.pdf", "walk"),
        // The other one, for the owner.
        ("password-rc4.pdf", "owner of the paper"),
    ] {
        let path = common::fixture(name);
        let before = std::fs::read(&path).unwrap();
        for wrong in [
            None,
            Some(""),
            Some("Walk"),
            Some("walk\0"),
            Some("Erdos 42"),
        ] {
            let refused = matches!(pdfium.open(&path, wrong), Err(Error::Password));
            assert!(refused, "{name} with {wrong:?}");
        }
        let document = pdfium.open(&path, Some(password)).expect(name);
        let text = document.text(0).unwrap();
        let start: String = text.chars.iter().take(5).map(|c| c.value).collect();
        assert_eq!(start, "Walks");
        drop(document);
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }
    // One that needs none does not mind.
    let path = common::fixture("two-column-plain.pdf");
    assert!(pdfium.open(&path, Some("walk")).is_ok());
}

#[test]
fn bad_requests_are_errors() {
    let _guard = one_at_a_time();
    let document = open("shared-numbering-plain.pdf");
    assert_eq!(document.page_count(), 1);
    assert!(matches!(
        document.render(1, full(10, 10), full(10, 10).all()),
        Err(Error::NoSuchPage(1))
    ));
    let area = |left, top, width, height| Area {
        left,
        top,
        width,
        height,
    };
    for (size, area) in [
        (full(10, 10), area(0, 0, 0, 10)),
        (full(10, 10), area(5, 0, 6, 10)),
        (full(10, 10), area(u32::MAX, 0, 2, 10)),
        (full(100_000, 100_000), area(0, 0, 100_000, 100_000)),
        (full(u32::MAX, 10), area(0, 0, 10, 10)),
    ] {
        let result = document.render(0, size, area);
        assert!(matches!(result, Err(Error::ImageSize(_))), "{area:?}");
    }
    let pdfium = Pdfium::load().expect("PDFium loads");
    let not_a_pdf = pdfium.open(&fixture("two-column.tex"), None);
    assert!(matches!(not_a_pdf, Err(Error::Document(_))));
    let missing = pdfium.open(&fixture("missing.pdf"), None);
    assert!(matches!(missing, Err(Error::Document(_))));
    // These are shown to the user.
    for (result, expected) in [(not_a_pdf, "not a PDF file"), (missing, "No such file")] {
        let message = result.err().expect("an error").to_string();
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn colours_keep_their_channels() {
    let _guard = one_at_a_time();
    let image = whole_page("colour-plain.pdf", full(612, 792));
    assert_eq!(image.format, PixelFormat::Rgba);
    let pixels = image.pixels.as_chunks::<4>().0;
    let first = |colour: [u8; 4]| {
        let at = pixels.iter().position(|p| *p == colour);
        at.map(|at| at % image.width as usize)
    };
    let red = first([255, 0, 0, 255]).expect("a pure red pixel");
    let blue = first([0, 0, 255, 255]).expect("a pure blue pixel");
    assert!(red < blue, "red is on the left: {red} {blue}");
}

/// Dark pixels for each half-grey one. PDFium's own smoothing gives 0.24 on this page and
/// looked smudged on a 92 dpi screen. Poppler gives 0.31 and MuPDF 0.34.
#[test]
fn small_text_is_crisp() {
    let _guard = one_at_a_time();
    let image = whole_page("two-column-plain.pdf", full(986, 1394));
    let count = |range: std::ops::Range<u8>| {
        image.pixels.iter().filter(|p| range.contains(p)).count() as f32
    };
    let crispness = count(0..64) / count(64..224);
    assert!(crispness > 0.28, "crispness {crispness}");
}

/// The largest difference between the top of a page and the same put together from tiles.
fn worst_seam(name: &str, size: PixelSize, tile: PixelSize) -> u8 {
    const ROWS: u32 = 500;
    let document = open(name);
    let top_of_page = Area {
        height: ROWS,
        ..size.all()
    };
    let page = document.render(0, size, top_of_page);
    let page = page.expect("page renders");
    let rgb = |image: &Image, x: u32, y: u32| {
        let at = (y * image.width + x) as usize;
        match image.format {
            PixelFormat::Grey => [image.pixels[at]; 3],
            PixelFormat::Rgba => image.pixels.as_chunks::<4>().0[at][..3].try_into().unwrap(),
        }
    };
    let mut worst = 0;
    for top in (0..ROWS).step_by(tile.height as usize) {
        for left in (0..size.width).step_by(tile.width as usize) {
            let area = Area {
                left,
                top,
                width: tile.width.min(size.width - left),
                height: tile.height.min(ROWS - top),
            };
            let part = document.render(0, size, area).expect("tile renders");
            assert_eq!((part.width, part.height), (area.width, area.height));
            for y in 0..area.height {
                for x in 0..area.width {
                    let (a, b) = (rgb(&part, x, y), rgb(&page, left + x, top + y));
                    worst = a
                        .iter()
                        .zip(b)
                        .fold(worst, |w, (a, b)| w.max(a.abs_diff(b)));
                }
            }
        }
    }
    worst
}

/// At each amount of finer drawing, and with a tile grid that cuts through letters. PDFium
/// misplaces letters cut by the left edge of an image, by up to 136 of 255 at 2400 pixels.
#[test]
fn tiles_put_together_match_the_whole_page() {
    let _guard = one_at_a_time();
    for (name, size) in [
        ("two-column-plain.pdf", full(700, 990)),
        ("two-column-plain.pdf", full(1500, 2121)),
        ("two-column-plain.pdf", full(2400, 3394)),
        ("colour-plain.pdf", full(986, 1276)),
    ] {
        let worst = worst_seam(name, size, full(333, 217));
        assert!(worst <= 2, "{name} at {size:?}: off by {worst}");
    }
}

/// Very low tiles end just above many letters, whose faint edge PDFium then leaves out.
#[test]
fn letters_keep_their_faint_edges_where_a_tile_ends() {
    let _guard = one_at_a_time();
    for (name, size) in [
        ("two-column-plain.pdf", full(2400, 3394)),
        ("shared-numbering-plain.pdf", full(700, 906)),
    ] {
        let worst = worst_seam(name, size, full(size.width, 3));
        assert!(worst <= 2, "{name}: off by {worst}");
    }
}
