//! Parsing of the 32-byte status block returned by the printer.

use crate::media::{MediaError, MediaType, TapeWidth};
use thiserror::Error;

/// Fixed length of a status block.
pub const STATUS_LEN: usize = 32;

#[derive(Debug, Error)]
pub enum StatusError {
    #[error("status block too short: {0} bytes (expected {STATUS_LEN})")]
    TooShort(usize),
    #[error("invalid head mark: 0x{0:02X} (expected 0x80)")]
    BadHeadMark(u8),
}

/// The "status type" field at offset 18.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusType {
    /// Reply to a status-information request (`ESC i S`).
    ReplyToRequest,
    /// One page finished printing.
    PrintingComplete,
    /// An error occurred.
    ErrorOccurred,
    /// Interface mode finished (unused).
    ExitIfMode,
    /// Powered off.
    TurnedOff,
    /// Notification (e.g. cover open/close).
    Notification,
    /// Phase change.
    PhaseChange,
    Other(u8),
}

impl StatusType {
    fn from_byte(b: u8) -> Self {
        match b {
            0x00 => StatusType::ReplyToRequest,
            0x01 => StatusType::PrintingComplete,
            0x02 => StatusType::ErrorOccurred,
            0x03 => StatusType::ExitIfMode,
            0x04 => StatusType::TurnedOff,
            0x05 => StatusType::Notification,
            0x06 => StatusType::PhaseChange,
            other => StatusType::Other(other),
        }
    }
}

/// Active bits of error-information byte 1 (offset 8), as human-readable labels.
const ERROR1_BITS: [(u8, &str); 4] = [
    (0x01, "メディア無し"),
    (0x04, "カッタージャム"),
    (0x08, "バッテリ弱"),
    (0x40, "高圧アダプター"),
];

/// Active bits of error-information byte 2 (offset 9).
const ERROR2_BITS: [(u8, &str); 3] = [
    (0x01, "メディア交換（メディア違い）"),
    (0x10, "カバーオープン"),
    (0x20, "高温エラー"),
];

/// A decoded 32-byte status block. The raw bytes are retained for debugging.
#[derive(Debug, Clone)]
pub struct Status {
    raw: [u8; STATUS_LEN],
}

impl Status {
    /// Validate and copy a status block. Requires the `0x80` head mark.
    pub fn parse(buf: &[u8]) -> Result<Self, StatusError> {
        if buf.len() < STATUS_LEN {
            return Err(StatusError::TooShort(buf.len()));
        }
        if buf[0] != 0x80 {
            return Err(StatusError::BadHeadMark(buf[0]));
        }
        let mut raw = [0u8; STATUS_LEN];
        raw.copy_from_slice(&buf[..STATUS_LEN]);
        Ok(Status { raw })
    }

    pub fn raw(&self) -> &[u8; STATUS_LEN] {
        &self.raw
    }

    pub fn error1(&self) -> u8 {
        self.raw[8]
    }

    pub fn error2(&self) -> u8 {
        self.raw[9]
    }

    /// Media width in mm (3.5 mm tape reports as `4`).
    pub fn media_width_mm(&self) -> u8 {
        self.raw[10]
    }

    pub fn media_type(&self) -> MediaType {
        MediaType::from_byte(self.raw[11])
    }

    pub fn status_type(&self) -> StatusType {
        StatusType::from_byte(self.raw[18])
    }

    /// Phase number as `(high, low)` bytes (offsets 20, 21).
    pub fn phase(&self) -> (u8, u8) {
        (self.raw[20], self.raw[21])
    }

    /// Resolve the loaded tape width from the media-width byte.
    pub fn tape_width(&self) -> Result<TapeWidth, MediaError> {
        TapeWidth::from_mm(self.media_width_mm())
    }

    /// True if either error byte is non-zero or the status type is "error".
    pub fn has_error(&self) -> bool {
        self.error1() != 0 || self.error2() != 0 || self.status_type() == StatusType::ErrorOccurred
    }

    /// Human-readable labels for every active error bit.
    pub fn error_descriptions(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        for (mask, label) in ERROR1_BITS {
            if self.error1() & mask != 0 {
                out.push(label);
            }
        }
        for (mask, label) in ERROR2_BITS {
            if self.error2() & mask != 0 {
                out.push(label);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> [u8; STATUS_LEN] {
        let mut b = [0u8; STATUS_LEN];
        b[0] = 0x80; // head mark
        b[1] = 0x20; // size
        b[2] = b'B';
        b[4] = 0x67; // PT-P700 model code
        b[10] = 24; // 24 mm tape
        b[11] = 0x01; // laminated
        b[18] = 0x00; // reply to request
        b
    }

    #[test]
    fn parses_media_and_type() {
        let s = Status::parse(&sample()).unwrap();
        assert_eq!(s.media_width_mm(), 24);
        assert_eq!(s.tape_width().unwrap(), TapeWidth::Mm24);
        assert_eq!(s.media_type(), MediaType::Laminated);
        assert_eq!(s.status_type(), StatusType::ReplyToRequest);
        assert!(!s.has_error());
    }

    #[test]
    fn rejects_bad_head_mark_and_short() {
        let mut b = sample();
        b[0] = 0x00;
        assert!(matches!(
            Status::parse(&b),
            Err(StatusError::BadHeadMark(0x00))
        ));
        assert!(matches!(
            Status::parse(&[0x80, 0x20]),
            Err(StatusError::TooShort(2))
        ));
    }

    #[test]
    fn decodes_error_bits() {
        let mut b = sample();
        b[8] = 0x01; // no media
        b[9] = 0x10; // cover open
        b[18] = 0x02; // error occurred
        let s = Status::parse(&b).unwrap();
        assert!(s.has_error());
        let errs = s.error_descriptions();
        assert!(errs.contains(&"メディア無し"));
        assert!(errs.contains(&"カバーオープン"));
        assert_eq!(s.status_type(), StatusType::ErrorOccurred);
    }
}
