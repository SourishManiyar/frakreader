use frakreader_model::{Image, PixelFormat};

/// Averages an oversampled drawing, given in bands from top to bottom, into an [`Image`].
///
/// The input is PDFium's red-green-blue-unused pixels. The result has one byte per pixel
/// if every pixel is grey, and RGBA otherwise. Only exactly grey pixels count: a faint
/// colour kept is better than one lost.
pub struct Averager {
    width: usize,
    height: usize,
    factor: usize,
    /// For each byte of an input row, its sum over the rows of the output row in progress.
    sums: Vec<u16>,
    rows_in_sums: usize,
    pixels: Vec<[u8; 4]>,
}

impl Averager {
    pub fn new(width: u32, height: u32, factor: u32) -> Self {
        assert!((1..=3).contains(&factor), "see `average` in `add`");
        let (width, height) = (width as usize, height as usize);
        Self {
            width,
            height,
            factor: factor as usize,
            sums: vec![0; width * factor as usize * 4],
            rows_in_sums: 0,
            pixels: Vec::with_capacity(width * height),
        }
    }

    /// Adds rows of `stride` bytes, leaving out the first `skip` pixels of each. Rows past
    /// the end of the image are ignored.
    pub fn add(&mut self, rgbx: &[u8], stride: usize, skip: usize) {
        for row in rgbx.chunks_exact(stride) {
            let row = &row[skip * 4..];
            if self.pixels.len() == self.width * self.height {
                return;
            }
            // Whole rows first: this simple loop is the bulk of the work and vectorises.
            for (sum, value) in self.sums.iter_mut().zip(row) {
                *sum += u16::from(*value);
            }
            self.rows_in_sums += 1;
            if self.rows_in_sums == self.factor {
                self.rows_in_sums = 0;
                match self.factor {
                    1 => average::<1>(&self.sums, &mut self.pixels),
                    2 => average::<2>(&self.sums, &mut self.pixels),
                    _ => average::<3>(&self.sums, &mut self.pixels),
                }
                self.sums.fill(0);
            }
        }
    }

    pub fn finish(self) -> Image {
        debug_assert_eq!(self.pixels.len(), self.width * self.height);
        let is_grey = self.pixels.chunks(self.width).all(|row| {
            // No early exit inside a row, so that the compiler can vectorise it.
            row.iter()
                .fold(0, |diff, p| diff | (p[0] ^ p[1]) | (p[1] ^ p[2]))
                == 0
        });
        let (format, pixels) = if is_grey {
            (
                PixelFormat::Grey,
                self.pixels.iter().map(|p| p[0]).collect(),
            )
        } else {
            (PixelFormat::Rgba, self.pixels.into_flattened())
        };
        Image {
            width: self.width as u32,
            height: self.height as u32,
            format,
            pixels,
        }
    }
}

/// Averages groups of `FACTOR` pixels of a row that holds sums of `FACTOR` rows. The
/// factor is a constant so that the division compiles to something fast.
fn average<const FACTOR: usize>(sums: &[u16], pixels: &mut Vec<[u8; 4]>) {
    let samples = (FACTOR * FACTOR) as u16;
    let groups = sums.as_chunks::<4>().0.as_chunks::<FACTOR>().0;
    pixels.extend(groups.iter().map(|group| {
        let mut total = [samples / 2; 3]; // rounds to nearest
        for sum in group {
            for (total, sum) in total.iter_mut().zip(sum) {
                *total += sum;
            }
        }
        let [r, g, b] = total.map(|t| (t / samples) as u8);
        [r, g, b, u8::MAX]
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_pages_take_one_byte_per_pixel_and_drop_row_padding() {
        // Two pixels per row, then four bytes of padding that must be ignored.
        let rgbx = [
            10, 10, 10, 0, 20, 20, 20, 0, 1, 2, 3, 4, //
            30, 30, 30, 0, 40, 40, 40, 0, 5, 6, 7, 8,
        ];
        let mut averager = Averager::new(2, 2, 1);
        averager.add(&rgbx, 12, 0);
        let image = averager.finish();
        assert_eq!(image.format, PixelFormat::Grey);
        assert_eq!(image.pixels, [10, 20, 30, 40]);
    }

    #[test]
    fn one_coloured_pixel_keeps_the_page_in_colour() {
        let mut averager = Averager::new(2, 1, 1);
        averager.add(&[7, 8, 9, 0, 255, 255, 255, 0, 1, 2, 3, 0], 12, 1);
        let image = averager.finish();
        assert_eq!(image.format, PixelFormat::Rgba);
        assert_eq!(image.pixels, [255, 255, 255, 255, 1, 2, 3, 255]);
    }

    #[test]
    fn samples_are_averaged_and_a_row_may_span_two_bands() {
        let mut averager = Averager::new(1, 1, 2);
        averager.add(&[0, 0, 0, 0, 100, 100, 100, 0], 8, 0);
        averager.add(&[100, 100, 100, 0, 255, 255, 255, 0], 8, 0);
        // A last band may be longer than the image.
        averager.add(&[9; 16], 8, 0);
        let image = averager.finish();
        assert_eq!((image.width, image.height), (1, 1));
        assert_eq!(image.pixels, [114]); // 455 / 4 = 113.75
    }
}
