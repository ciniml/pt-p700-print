//! Conversion of a binarised image into PT-P700 raster lines.
//!
//! Orientation:
//! - image rows (`y`, height) map across the tape width onto the head pins,
//! - image columns (`x`, width) map along the tape length — one raster line each.
//!
//! A pixel strictly darker than `threshold` becomes a printed (black) dot. The
//! image is centred within the printable pins. Each line is built as a `u128`
//! whose bit `b` corresponds to pin `b`; `to_be_bytes()` then yields the 16
//! transmission bytes, MSB first (the first byte covers the highest pins).
//!
//! The y → pin mapping is inverted (image row 0 → highest pin in the centred
//! window). This was confirmed empirically against the printed output — the
//! reference's pin diagram is ambiguous about which physical edge pin 0 sits
//! on, and the printer treats higher pins as the "top" of the label.

use crate::media::{TapeWidth, RASTER_BYTES, TOTAL_PINS};
use image::GrayImage;
use thiserror::Error;

/// Maximum number of raster lines (label length) for TZe tape at 180 dpi
/// (1000 mm ≈ 7086 dots).
pub const MAX_RASTER_LINES: u32 = 7086;

/// Default binarisation threshold (mid-grey).
pub const DEFAULT_THRESHOLD: u8 = 128;

#[derive(Debug, Error)]
pub enum RasterError {
    #[error("image has zero width or height")]
    Empty,
    #[error(
        "image height {height} px exceeds the {printable}-pin printable area of the loaded tape"
    )]
    TooTall { height: u32, printable: u16 },
    #[error("image width {width} px exceeds the maximum label length of {MAX_RASTER_LINES} dots")]
    TooLong { width: u32 },
}

/// Encode a grayscale image into a sequence of 16-byte raster lines.
pub fn encode(
    img: &GrayImage,
    tape: TapeWidth,
    threshold: u8,
) -> Result<Vec<[u8; RASTER_BYTES]>, RasterError> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err(RasterError::Empty);
    }
    let printable = tape.printable_pins();
    if h > printable as u32 {
        return Err(RasterError::TooTall {
            height: h,
            printable,
        });
    }
    if w > MAX_RASTER_LINES {
        return Err(RasterError::TooLong { width: w });
    }

    // Centre the image: margin pin plus any slack when narrower than printable.
    let margin = tape.margin_pins();
    let slack = (printable - h as u16) / 2;
    let pin_offset = margin + slack;
    debug_assert!(pin_offset + h as u16 <= TOTAL_PINS);

    // Image row 0 maps to the top of the centred window (highest pin); row
    // h-1 maps to the bottom. Without this inversion the print comes out
    // upside-down relative to the source image.
    let top_pin = pin_offset + h as u16 - 1;
    let mut lines = Vec::with_capacity(w as usize);
    for x in 0..w {
        let mut bits: u128 = 0;
        for y in 0..h {
            if img.get_pixel(x, y)[0] < threshold {
                bits |= 1u128 << (top_pin - y as u16);
            }
        }
        lines.push(bits.to_be_bytes());
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma};

    /// All-black 1-column image fills exactly the printable pins, centred.
    #[test]
    fn full_black_column_sets_printable_pins() {
        // 24 mm: margin 0, printable 128 -> all 128 bits set.
        let img = GrayImage::from_pixel(1, 128, Luma([0]));
        let lines = encode(&img, TapeWidth::Mm24, 128).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0], [0xFF; RASTER_BYTES]);
    }

    #[test]
    fn white_image_is_all_zero() {
        let img = GrayImage::from_pixel(3, 64, Luma([255]));
        let lines = encode(&img, TapeWidth::Mm24, 128).unwrap();
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|l| l == &[0u8; RASTER_BYTES]));
    }

    #[test]
    fn single_dot_lands_at_expected_pin_on_24mm() {
        // 24 mm, height 128 -> no slack, top_pin=127. A black pixel at y=0
        // sets pin 127 (top of the print), i.e. the MSB of the first byte.
        let mut img = GrayImage::from_pixel(1, 128, Luma([255]));
        img.put_pixel(0, 0, Luma([0]));
        let line = encode(&img, TapeWidth::Mm24, 128).unwrap()[0];
        let mut expected = [0u8; RASTER_BYTES];
        expected[0] = 0x80; // pin 127
        assert_eq!(line, expected);

        // A black pixel at y=127 sets pin 0 (bottom), the LSB of the last byte.
        let mut img2 = GrayImage::from_pixel(1, 128, Luma([255]));
        img2.put_pixel(0, 127, Luma([0]));
        let line2 = encode(&img2, TapeWidth::Mm24, 128).unwrap()[0];
        let mut expected2 = [0u8; RASTER_BYTES];
        expected2[RASTER_BYTES - 1] = 0x01; // pin 0
        assert_eq!(line2, expected2);
    }

    #[test]
    fn centring_offsets_by_margin_on_12mm() {
        // 12 mm: margin 29, printable 70. A 70-px-tall black image occupies
        // pins 29..=98. Pins 0..28 and 99..127 stay clear.
        let img = GrayImage::from_pixel(1, 70, Luma([0]));
        let line = encode(&img, TapeWidth::Mm12, 128).unwrap()[0];
        let bits = u128::from_be_bytes(line);
        for pin in 0..128u16 {
            let set = bits & (1u128 << pin) != 0;
            assert_eq!(set, (29..=98).contains(&pin), "pin {pin}");
        }
    }

    #[test]
    fn rejects_too_tall_and_empty() {
        let tall = GrayImage::from_pixel(1, 71, Luma([0]));
        assert!(matches!(
            encode(&tall, TapeWidth::Mm12, 128),
            Err(RasterError::TooTall {
                height: 71,
                printable: 70
            })
        ));
        let empty = GrayImage::new(0, 0);
        assert!(matches!(
            encode(&empty, TapeWidth::Mm24, 128),
            Err(RasterError::Empty)
        ));
    }
}
