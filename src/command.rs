//! Construction of the PT-P700 raster command byte stream.
//!
//! Each function appends one command to a byte buffer. Byte values are taken
//! directly from the "Raster Command Reference PT-P700 v1.0".

use crate::media::{MediaType, TapeWidth, RASTER_BYTES};

/// Number of `0x00` bytes in the "invalidate" preamble that resets the
/// printer's command-receive state.
pub const INVALIDATE_LEN: usize = 100;

/// Compression mode: no compression (each raster line is sent verbatim).
pub const COMPRESSION_NONE: u8 = 0;
/// Compression mode: TIFF (PackBits). Not used by this crate.
pub const COMPRESSION_TIFF: u8 = 2;

/// `00 × 100` — invalidate / reset receive state.
pub fn invalidate(out: &mut Vec<u8>) {
    out.extend(std::iter::repeat_n(0x00, INVALIDATE_LEN));
}

/// `ESC @` (1B 40) — initialize.
pub fn initialize(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x1B, 0x40]);
}

/// `ESC i S` (1B 69 53) — status-information request.
pub fn status_request(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x1B, 0x69, 0x53]);
}

/// `ESC i a 1` (1B 69 61 01) — switch the printer into raster mode.
pub fn switch_to_raster_mode(out: &mut Vec<u8>) {
    out.extend_from_slice(&[0x1B, 0x69, 0x61, 0x01]);
}

/// `ESC i z` (1B 69 7A …) — print-information command.
///
/// `raster_lines` is the number of raster lines (the label length in dots).
/// The valid-flags byte enables recovery handling plus media-type and
/// media-width validation so the printer rejects a mismatched tape.
pub fn print_info(
    out: &mut Vec<u8>,
    media_type: MediaType,
    width: TapeWidth,
    raster_lines: u32,
    first_page: bool,
) {
    const FLAG_MEDIA_TYPE: u8 = 0x02;
    const FLAG_MEDIA_WIDTH: u8 = 0x04;
    const FLAG_RECOVER: u8 = 0x80;
    let n1 = FLAG_RECOVER | FLAG_MEDIA_TYPE | FLAG_MEDIA_WIDTH; // 0x86
    let n = raster_lines.to_le_bytes(); // n5..n8, little-endian
    out.extend_from_slice(&[
        0x1B,
        0x69,
        0x7A,
        n1,
        media_type.to_byte(),
        width.mm(),
        0x00, // n4: media length, always 0
        n[0],
        n[1],
        n[2],
        n[3],
        if first_page { 0x00 } else { 0x01 }, // n9
        0x00,                                 // n10: EEPROM setting, fixed 0
    ]);
}

/// `ESC i M` (1B 69 4D n) — various-mode settings.
pub fn various_mode(out: &mut Vec<u8>, auto_cut: bool, mirror: bool) {
    let mut n = 0u8;
    if auto_cut {
        n |= 1 << 6;
    }
    if mirror {
        n |= 1 << 7;
    }
    out.extend_from_slice(&[0x1B, 0x69, 0x4D, n]);
}

/// `ESC i K` (1B 69 4B n) — extended-mode settings.
///
/// When `chain_print` is false, bit 3 is set so the final label is fed and cut.
pub fn extended_mode(
    out: &mut Vec<u8>,
    chain_print: bool,
    special_tape_no_cut: bool,
    no_buffer_clear: bool,
) {
    let mut n = 0u8;
    if !chain_print {
        n |= 1 << 3;
    }
    if special_tape_no_cut {
        n |= 1 << 4;
    }
    if no_buffer_clear {
        n |= 1 << 7;
    }
    out.extend_from_slice(&[0x1B, 0x69, 0x4B, n]);
}

/// `ESC i d` (1B 69 64 n1 n2) — margin / feed amount, `dots = n1 + n2*256`.
pub fn margin(out: &mut Vec<u8>, dots: u16) {
    let n = dots.to_le_bytes();
    out.extend_from_slice(&[0x1B, 0x69, 0x64, n[0], n[1]]);
}

/// `M` (4D n) — select compression mode (see `COMPRESSION_*`).
pub fn compression(out: &mut Vec<u8>, mode: u8) {
    out.extend_from_slice(&[0x4D, mode]);
}

/// `g` (47 n1 n2 d…) — raster graphics transfer, uncompressed (fixed 16 bytes).
pub fn raster_transfer(out: &mut Vec<u8>, line: &[u8; RASTER_BYTES]) {
    let k = (RASTER_BYTES as u16).to_le_bytes();
    out.extend_from_slice(&[0x47, k[0], k[1]]);
    out.extend_from_slice(line);
}

/// Print command: `FF` (0C) for a non-final page, `Control-Z` (1A, with eject)
/// for the final page.
pub fn print_command(out: &mut Vec<u8>, last_page: bool) {
    out.push(if last_page { 0x1A } else { 0x0C });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamble_bytes() {
        let mut b = Vec::new();
        invalidate(&mut b);
        initialize(&mut b);
        assert_eq!(b.len(), INVALIDATE_LEN + 2);
        assert!(b[..INVALIDATE_LEN].iter().all(|&x| x == 0));
        assert_eq!(&b[INVALIDATE_LEN..], &[0x1B, 0x40]);
    }

    #[test]
    fn raster_mode_and_status_request() {
        let mut b = Vec::new();
        switch_to_raster_mode(&mut b);
        assert_eq!(b, [0x1B, 0x69, 0x61, 0x01]);
        let mut s = Vec::new();
        status_request(&mut s);
        assert_eq!(s, [0x1B, 0x69, 0x53]);
    }

    #[test]
    fn print_info_matches_reference_layout() {
        // Reference example (p.5/p.11): 24 mm tape, 668 (0x029C) raster lines.
        // Opcode, width byte and little-endian raster count must match; the
        // reference driver used n1=0x84/n2=0x00 (no media-type check) whereas
        // this crate additionally validates the media type (n1=0x86).
        let mut b = Vec::new();
        print_info(
            &mut b,
            MediaType::Laminated,
            TapeWidth::Mm24,
            0x0000_029C,
            true,
        );
        assert_eq!(
            b,
            [0x1B, 0x69, 0x7A, 0x86, 0x01, 0x18, 0x00, 0x9C, 0x02, 0x00, 0x00, 0x00, 0x00]
        );
    }

    #[test]
    fn mode_bytes_match_reference_defaults() {
        // Auto-cut ON -> 0x40 ; "do not chain print" -> bit3 (0x08).
        let mut m = Vec::new();
        various_mode(&mut m, true, false);
        assert_eq!(m, [0x1B, 0x69, 0x4D, 0x40]);

        let mut k = Vec::new();
        extended_mode(&mut k, false, false, false);
        assert_eq!(k, [0x1B, 0x69, 0x4B, 0x08]);

        let mut mir = Vec::new();
        various_mode(&mut mir, false, true);
        assert_eq!(mir, [0x1B, 0x69, 0x4D, 0x80]);
    }

    #[test]
    fn margin_and_compression_and_raster() {
        let mut b = Vec::new();
        margin(&mut b, 14); // 2 mm
        assert_eq!(b, [0x1B, 0x69, 0x64, 0x0E, 0x00]);

        let mut c = Vec::new();
        compression(&mut c, COMPRESSION_NONE);
        assert_eq!(c, [0x4D, 0x00]);

        let mut g = Vec::new();
        let line = [0xAAu8; RASTER_BYTES];
        raster_transfer(&mut g, &line);
        assert_eq!(g[..3], [0x47, 0x10, 0x00]); // k = 16
        assert_eq!(&g[3..], &line);
    }

    #[test]
    fn print_command_bytes() {
        let mut last = Vec::new();
        print_command(&mut last, true);
        assert_eq!(last, [0x1A]);
        let mut mid = Vec::new();
        print_command(&mut mid, false);
        assert_eq!(mid, [0x0C]);
    }
}
