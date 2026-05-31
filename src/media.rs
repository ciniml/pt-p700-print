//! Tape/media definitions: head geometry, per-width pin layout, media types.

use thiserror::Error;

/// Number of thermal-head pins on the PT-P700.
pub const TOTAL_PINS: u16 = 128;
/// Bytes per raster line (`TOTAL_PINS / 8`).
pub const RASTER_BYTES: usize = (TOTAL_PINS / 8) as usize; // 16

/// Supported TZe tape widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapeWidth {
    Mm3_5,
    Mm6,
    Mm9,
    Mm12,
    Mm18,
    Mm24,
}

impl TapeWidth {
    /// Width value used in the status block (media-width byte) and the
    /// `ESC i z` print-information command. Note 3.5 mm tape reports as `4`.
    pub fn mm(self) -> u8 {
        match self {
            TapeWidth::Mm3_5 => 4,
            TapeWidth::Mm6 => 6,
            TapeWidth::Mm9 => 9,
            TapeWidth::Mm12 => 12,
            TapeWidth::Mm18 => 18,
            TapeWidth::Mm24 => 24,
        }
    }

    /// `(left_margin_pins, printable_pins, right_margin_pins)` for TZe tape.
    /// Margins are symmetric (left == right) on every supported width.
    pub fn pin_layout(self) -> (u16, u16, u16) {
        match self {
            TapeWidth::Mm3_5 => (52, 24, 52),
            TapeWidth::Mm6 => (48, 32, 48),
            TapeWidth::Mm9 => (39, 50, 39),
            TapeWidth::Mm12 => (29, 70, 29),
            TapeWidth::Mm18 => (8, 112, 8),
            TapeWidth::Mm24 => (0, 128, 0),
        }
    }

    /// Number of printable pins — the maximum image height (in pixels) that
    /// fits across this tape at 180 dpi.
    pub fn printable_pins(self) -> u16 {
        self.pin_layout().1
    }

    /// Margin (in pins) on each side of the printable area.
    pub fn margin_pins(self) -> u16 {
        self.pin_layout().0
    }

    /// Resolve a tape width from the status block's media-width byte (mm).
    pub fn from_mm(mm: u8) -> Result<Self, MediaError> {
        Ok(match mm {
            4 => TapeWidth::Mm3_5,
            6 => TapeWidth::Mm6,
            9 => TapeWidth::Mm9,
            12 => TapeWidth::Mm12,
            18 => TapeWidth::Mm18,
            24 => TapeWidth::Mm24,
            0 => return Err(MediaError::NoTape),
            other => return Err(MediaError::UnknownWidth(other)),
        })
    }

    /// Parse a width from a CLI-style label such as `"12"` or `"3.5"`.
    pub fn parse(s: &str) -> Result<Self, MediaError> {
        Ok(match s.trim() {
            "3.5" => TapeWidth::Mm3_5,
            "6" => TapeWidth::Mm6,
            "9" => TapeWidth::Mm9,
            "12" => TapeWidth::Mm12,
            "18" => TapeWidth::Mm18,
            "24" => TapeWidth::Mm24,
            other => return Err(MediaError::UnknownLabel(other.to_string())),
        })
    }
}

/// Media type, as reported in the status block and set in `ESC i z`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    None,
    Laminated,
    NonLaminated,
    HeatShrink,
    Incompatible,
    Unknown(u8),
}

impl MediaType {
    pub fn from_byte(b: u8) -> Self {
        match b {
            0x00 => MediaType::None,
            0x01 => MediaType::Laminated,
            0x03 => MediaType::NonLaminated,
            0x11 => MediaType::HeatShrink,
            0xFF => MediaType::Incompatible,
            other => MediaType::Unknown(other),
        }
    }

    pub fn to_byte(self) -> u8 {
        match self {
            MediaType::None => 0x00,
            MediaType::Laminated => 0x01,
            MediaType::NonLaminated => 0x03,
            MediaType::HeatShrink => 0x11,
            MediaType::Incompatible => 0xFF,
            MediaType::Unknown(b) => b,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MediaError {
    #[error("no tape is loaded in the printer")]
    NoTape,
    #[error("unsupported tape width reported by printer: {0} mm")]
    UnknownWidth(u8),
    #[error("unknown tape width '{0}' (expected one of 3.5, 6, 9, 12, 18, 24)")]
    UnknownLabel(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_sum_to_total_pins_and_are_symmetric() {
        for w in [
            TapeWidth::Mm3_5,
            TapeWidth::Mm6,
            TapeWidth::Mm9,
            TapeWidth::Mm12,
            TapeWidth::Mm18,
            TapeWidth::Mm24,
        ] {
            let (l, p, r) = w.pin_layout();
            assert_eq!(l + p + r, TOTAL_PINS, "{w:?} pins must total 128");
            assert_eq!(l, r, "{w:?} margins must be symmetric");
            assert_eq!(l, w.margin_pins());
            assert_eq!(p, w.printable_pins());
        }
    }

    #[test]
    fn from_mm_roundtrips() {
        assert_eq!(TapeWidth::from_mm(24).unwrap(), TapeWidth::Mm24);
        assert_eq!(TapeWidth::from_mm(12).unwrap(), TapeWidth::Mm12);
        assert_eq!(TapeWidth::from_mm(4).unwrap(), TapeWidth::Mm3_5);
        assert_eq!(TapeWidth::Mm3_5.mm(), 4);
        assert_eq!(TapeWidth::from_mm(0), Err(MediaError::NoTape));
        assert!(matches!(
            TapeWidth::from_mm(7),
            Err(MediaError::UnknownWidth(7))
        ));
    }

    #[test]
    fn parse_labels() {
        assert_eq!(TapeWidth::parse("3.5").unwrap(), TapeWidth::Mm3_5);
        assert_eq!(TapeWidth::parse(" 24 ").unwrap(), TapeWidth::Mm24);
        assert!(TapeWidth::parse("10").is_err());
    }

    #[test]
    fn media_type_byte_roundtrip() {
        for b in [0x00u8, 0x01, 0x03, 0x11, 0xFF] {
            assert_eq!(MediaType::from_byte(b).to_byte(), b);
        }
        assert_eq!(MediaType::from_byte(0x42), MediaType::Unknown(0x42));
    }
}
