//! Driverless dot-by-dot raster printing for the Brother PT-P700.
//!
//! The protocol is implemented per the official "Raster Command Reference
//! PT-P700 v1.0". Images are printed 1 pixel = 1 dot at 180 dpi (no scaling),
//! so codes such as QR codes keep their exact module grid.
//!
//! ```no_run
//! use pt_p700_print::{print_image, PrintOptions, UsbSink};
//! let img = image::open("label.png").unwrap().to_luma8();
//! let mut sink = UsbSink::open().unwrap();
//! let status = print_image(&img, &PrintOptions::default(), &mut sink).unwrap();
//! ```

pub mod command;
pub mod media;
pub mod raster;
pub mod status;
pub mod transport;

use image::GrayImage;
use thiserror::Error;

pub use media::{MediaError, MediaType, TapeWidth};
pub use raster::{RasterError, DEFAULT_THRESHOLD, MAX_RASTER_LINES};
pub use status::{Status, StatusError, StatusType};
pub use transport::{FileSink, Sink, TransportError, UsbSink, PID, VID};

/// Conversion factor: dots per millimetre at 180 dpi.
const DOTS_PER_MM: f64 = 180.0 / 25.4;
/// Minimum feed margin the printer accepts (2 mm ≈ 14 dots).
pub const MIN_MARGIN_DOTS: u16 = 14;

#[derive(Debug, Error)]
pub enum Error {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error(transparent)]
    Raster(#[from] RasterError),
    #[error(transparent)]
    Transport(#[from] TransportError),
    #[error("printer reported an error: {0}")]
    Printer(String),
    #[error("tape width must be specified (e.g. --tape 24) when the printer cannot be queried")]
    TapeRequired,
    #[error("printer did not report print completion")]
    NoCompletion,
}

/// Print-job options. Defaults: threshold 128, auto-cut on, no chaining,
/// 2 mm margin, tape width auto-detected from the printer.
#[derive(Debug, Clone)]
pub struct PrintOptions {
    /// Binarisation threshold; pixels darker than this print black.
    pub threshold: u8,
    /// Cut the tape after printing.
    pub auto_cut: bool,
    /// Mirror (flip horizontally) — useful for transparent tape applied from
    /// the reverse side.
    pub mirror: bool,
    /// Chain printing (do not feed/cut the final label).
    pub chain_print: bool,
    /// Feed margin on each end, in dots.
    pub margin_dots: u16,
    /// Tape width. `None` = auto-detect from the printer status (required when
    /// the sink can't be queried, e.g. dry-run to a file).
    pub tape: Option<TapeWidth>,
    /// Raw / margin-bypass mode. Requires the image to be exactly 128 px tall
    /// and writes every head pin directly — including the side-margin pins
    /// that normally fall outside the tape's printable area. For
    /// experimentation only.
    pub raw_full_width: bool,
    /// Reduce the side margins by this many pins each, extending the printable
    /// area by `2 * extra_pins` (centred). 0 = Brother's spec. Empirically the
    /// head can drive up to ~7 extra pins per side (~1 mm) — NOT guaranteed
    /// by Brother. Ignored in raw mode.
    pub extra_pins: u16,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            threshold: DEFAULT_THRESHOLD,
            auto_cut: true,
            mirror: false,
            chain_print: false,
            margin_dots: MIN_MARGIN_DOTS,
            tape: None,
            raw_full_width: false,
            extra_pins: 0,
        }
    }
}

/// Convert a margin in millimetres to dots, clamped to the printer minimum.
pub fn margin_mm_to_dots(mm: f64) -> u16 {
    let dots = (mm * DOTS_PER_MM).round() as u16;
    dots.max(MIN_MARGIN_DOTS)
}

/// Print a single grayscale image to the given sink.
///
/// Flow (per the reference's USB sequential-print sequence):
/// reset → request status → validate media → send job → await completion.
/// Returns the final status block when the sink supports status reads.
pub fn print_image(
    img: &GrayImage,
    opts: &PrintOptions,
    sink: &mut dyn Sink,
) -> Result<Option<Status>, Error> {
    // 1. Reset receive state and initialize.
    let mut head = Vec::new();
    command::invalidate(&mut head);
    command::initialize(&mut head);
    sink.write_all(&head)?;

    // 2. Determine the loaded media (query the printer if possible).
    let (tape, media_type, await_completion) = if sink.supports_status() {
        let mut req = Vec::new();
        command::status_request(&mut req);
        sink.write_all(&req)?;
        let st = sink.read_status()?.ok_or(Error::NoCompletion)?;
        if st.has_error() {
            return Err(Error::Printer(st.error_descriptions().join(", ")));
        }
        let tape = match opts.tape {
            Some(t) => t,
            None => st.tape_width()?,
        };
        (tape, st.media_type(), true)
    } else {
        let tape = opts.tape.ok_or(Error::TapeRequired)?;
        (tape, MediaType::Laminated, false)
    };

    // 3. Encode the image and build the page.
    let lines = if opts.raw_full_width {
        raster::encode_raw(img, opts.threshold)?
    } else {
        raster::encode(img, tape, opts.threshold, opts.extra_pins)?
    };
    let mut job = Vec::new();
    command::switch_to_raster_mode(&mut job);
    command::print_info(&mut job, media_type, tape, lines.len() as u32, true);
    command::various_mode(&mut job, opts.auto_cut, opts.mirror);
    command::extended_mode(&mut job, opts.chain_print, false, false);
    command::margin(&mut job, opts.margin_dots);
    command::compression(&mut job, command::COMPRESSION_NONE);
    for line in &lines {
        command::raster_transfer(&mut job, line);
    }
    command::print_command(&mut job, true); // single, final page
    sink.write_all(&job)?;

    // 4. Await print completion (status is sent automatically while printing).
    if !await_completion {
        return Ok(None);
    }
    // Bound the loop so we never spin forever on unexpected phase traffic.
    for _ in 0..64 {
        match sink.read_status()? {
            Some(st) if st.has_error() => {
                return Err(Error::Printer(st.error_descriptions().join(", ")));
            }
            Some(st) if st.status_type() == StatusType::PrintingComplete => {
                return Ok(Some(st));
            }
            Some(_) => continue, // phase change / print start — keep reading
            None => return Ok(None),
        }
    }
    Err(Error::NoCompletion)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{GrayImage, Luma};

    #[test]
    fn margin_conversion() {
        assert_eq!(margin_mm_to_dots(2.0), 14);
        assert_eq!(margin_mm_to_dots(0.0), MIN_MARGIN_DOTS); // clamped
        assert_eq!(margin_mm_to_dots(10.0), 71);
    }

    /// In-memory sink that captures bytes and cannot report status.
    #[derive(Default)]
    struct MemSink(Vec<u8>);
    impl Sink for MemSink {
        fn write_all(&mut self, data: &[u8]) -> Result<(), TransportError> {
            self.0.extend_from_slice(data);
            Ok(())
        }
        fn read_status(&mut self) -> Result<Option<Status>, TransportError> {
            Ok(None)
        }
        fn supports_status(&self) -> bool {
            false
        }
    }

    #[test]
    fn full_job_has_expected_shape() {
        // 3 columns × 128 px on 24 mm tape, black image.
        let img = GrayImage::from_pixel(3, 128, Luma([0]));
        let opts = PrintOptions {
            tape: Some(TapeWidth::Mm24),
            ..Default::default()
        };
        let mut sink = MemSink::default();
        print_image(&img, &opts, &mut sink).unwrap();
        let b = sink.0;

        // Preamble: 100 nulls + ESC @.
        assert!(b[..command::INVALIDATE_LEN].iter().all(|&x| x == 0));
        assert_eq!(
            &b[command::INVALIDATE_LEN..command::INVALIDATE_LEN + 2],
            &[0x1B, 0x40]
        );
        // Raster-mode switch follows the preamble.
        assert_eq!(&b[102..106], &[0x1B, 0x69, 0x61, 0x01]);
        // Three raster-transfer commands (one per column), each 0x47 0x10 0x00.
        assert_eq!(b.iter().filter(|&&x| x == 0x47).count(), 3);
        // Ends with the eject-and-print command.
        assert_eq!(*b.last().unwrap(), 0x1A);
    }

    #[test]
    fn dry_run_requires_tape() {
        let img = GrayImage::from_pixel(1, 64, Luma([0]));
        let mut sink = MemSink::default();
        let err = print_image(&img, &PrintOptions::default(), &mut sink).unwrap_err();
        assert!(matches!(err, Error::TapeRequired));
    }
}
