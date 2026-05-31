//! Generates sample label images for manual/dry-run testing.
//!
//! Run with: `cargo run --example gen_test_image -- <out_dir>`
//! (defaults to `./testdata`). For each supported tape width below it emits a
//! set of patterns sized to the tape's printable-pin count (1 px = 1 dot at
//! 180 dpi). Suffixes encode the tape width:
//!
//!   - `asymmetric_NNmm.png`    L-shaped mark — confirms print orientation
//!   - `gradient_bars_NNmm.png` vertical greys — threshold inspection
//!   - `dot_grid_NNmm.png`      1-px dots on a 4-px pitch — confirms dot-by-dot
//!   - `qr_limit_NNmm.png`      densest QR that fits the tape — largest
//!     QR version with a 4-module quiet zone, rendered at 1 module = 1 dot
//!
//! 12 mm only: two fixed-payload variants of the 14-character alphanumeric
//! string `PTP700TESTDATA`, both at 2 dot / module without rendered quiet
//! zone (the tape's unprinted side margins and the 2 mm feed margin act as
//! the quiet zone in situ):
//!   - `qr_v1_12mm.png`  Normal V1 ECC Q (21 mod × 2 dot = 42 × 42 dot)
//!   - `qr_m4_12mm.png`  Micro M4 ECC M  (17 mod × 2 dot = 34 × 34 dot)
//!
//! Printable heights: 24 mm → 128, 18 mm → 112, 12 mm → 70, 9 mm → 50,
//! 6 mm → 32, 3.5 mm → 24.

use std::path::{Path, PathBuf};

use image::{GrayImage, Luma};
use qrcode::{EcLevel, QrCode, Version};

/// (label suffix, printable-pin height in px) for each set we emit.
const TAPES: &[(&str, u32)] = &[("12mm", 70), ("24mm", 128)];

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("testdata"));
    std::fs::create_dir_all(&out_dir).expect("create out dir");

    for &(label, h) in TAPES {
        gen_set(&out_dir, label, h);
    }

    // 12 mm fixed-payload QR variants (user-requested).
    let payload = "PTP700TESTDATA";
    qr_specific(
        &out_dir,
        "qr_v1",
        "12mm",
        payload,
        Version::Normal(1),
        EcLevel::Q,
        2,
    );
    qr_specific(
        &out_dir,
        "qr_m4",
        "12mm",
        payload,
        Version::Micro(4),
        EcLevel::M,
        2,
    );

    // Margin probe: full-head (128 px) test pattern for 12 mm. Use with --raw
    // to observe what (if anything) the printer puts on tape when bits are
    // sent to the side-margin pins.
    margin_probe_12mm(&out_dir);

    // Borderless frame: 84 px tall (= 70 spec + 2×7 extra), with a 1-px outer
    // frame at the absolute extremes of the --borderless area.
    borderless_frame_12mm(&out_dir);
}

fn gen_set(out_dir: &Path, label: &str, h: u32) {
    asymmetric(out_dir, label, h);
    gradient_bars(out_dir, label, h);
    dot_grid(out_dir, label, h);
    qr_limit(out_dir, label, h);
}

/// Solid leading column + short top row stub — an "L". Makes top/bottom and
/// leading/trailing edges distinguishable on a printed label.
fn asymmetric(out_dir: &Path, label: &str, h: u32) {
    let w = 40u32;
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));
    for y in 0..h {
        img.put_pixel(0, y, Luma([0]));
    }
    let stub = (w / 2).min(20);
    for x in 0..stub {
        img.put_pixel(x, 0, Luma([0]));
    }
    save(out_dir, "asymmetric", label, &img);
}

/// Eight vertical bars stepping from white to black for inspecting where the
/// binarisation threshold lands.
fn gradient_bars(out_dir: &Path, label: &str, h: u32) {
    let w = 64u32;
    let band = 8u32;
    let mut img = GrayImage::new(w, h);
    for x in 0..w {
        let level = ((x / band) * 36).min(255) as u8;
        for y in 0..h {
            img.put_pixel(x, y, Luma([level]));
        }
    }
    save(out_dir, "gradient_bars", label, &img);
}

/// 1-pixel black dots on a 4-pixel grid. If the printer reproduces these as
/// crisp isolated dots (not smeared rows), dot-by-dot output is confirmed.
fn dot_grid(out_dir: &Path, label: &str, h: u32) {
    let w = 128u32;
    let pitch = 4u32;
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));
    for y in (0..h).step_by(pitch as usize) {
        for x in (0..w).step_by(pitch as usize) {
            img.put_pixel(x, y, Luma([0]));
        }
    }
    save(out_dir, "dot_grid", label, &img);
}

/// QR code at the tape size limit: pick the largest QR Normal version V whose
/// module count (`17 + 4V`) plus the 4-module quiet zone on each side still
/// fits in `h` pixels, rendered at 1 module = 1 dot. The result is the
/// densest scannable QR that fits the tape's printable height.
fn qr_limit(out_dir: &Path, label: &str, h: u32) {
    // 17 + 4V + 8 ≤ h  →  V ≤ (h - 25) / 4. QR Normal versions are 1..=40.
    let version: i16 = ((h.saturating_sub(25) / 4).clamp(1, 40)) as i16;
    let payload = format!("PT-P700 RASTER LIMIT {}", label.to_uppercase());
    let code = QrCode::with_version(payload.as_bytes(), Version::Normal(version), EcLevel::H)
        .expect("QR encode failed");
    let img: GrayImage = code
        .render::<Luma<u8>>()
        .module_dimensions(1, 1)
        .quiet_zone(true)
        .build();
    let modules = 17 + 4 * version as u32;
    println!(
        "  qr_limit_{label}: version {version} ({modules}×{modules} modules, image {0}×{0})",
        modules + 8
    );
    save(out_dir, "qr_limit", label, &img);
}

/// Render a QR for a fixed payload at the given version, EC level and
/// modules-per-dot scale. No quiet zone is added to the image — the tape's
/// natural margins fill that role on the actual print.
fn qr_specific(
    out_dir: &Path,
    name: &str,
    label: &str,
    payload: &str,
    version: Version,
    ec: EcLevel,
    dot_per_module: u32,
) {
    let code = QrCode::with_version(payload.as_bytes(), version, ec)
        .expect("QR encode failed; check payload/version/ECC compatibility");
    let img: GrayImage = code
        .render::<Luma<u8>>()
        .module_dimensions(dot_per_module, dot_per_module)
        .quiet_zone(false)
        .build();
    let (w, h) = img.dimensions();
    println!("  {name}_{label}: {w}×{h} dot, payload {payload:?}, {version:?}/{ec:?}");
    save(out_dir, name, label, &img);
}

/// 128-px-tall probe to test whether side-margin pins land on 12 mm tape.
///
/// Layout (with `--raw`, y=0 = top of head = highest pin):
///   y=  0..=28  → pins 99..=127 = RIGHT margin region
///   y= 29..=98  → pins 29..=98  = printable area
///   y= 99..=127 → pins  0..=28  = LEFT margin region
///
/// Five 8-px-wide black bars separated by 4-px white gaps, each bar covering
/// a different region so the print result tells you precisely which pins
/// landed on tape:
///   bar 0: full 128 px            (every pin)
///   bar 1: right margin only      (y=0..=28)
///   bar 2: printable only         (y=29..=98)  ← control: should always print
///   bar 3: left margin only       (y=99..=127)
///   bar 4: full 128 px            (every pin, duplicate for symmetry)
fn margin_probe_12mm(out_dir: &Path) {
    let bar_w = 8u32;
    let gap = 4u32;
    let w = 5 * bar_w + 4 * gap; // 5*8 + 4*4 = 56
    let h = 128u32;
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));
    let pitch = bar_w + gap;
    let bars: [(u32, std::ops::Range<u32>); 5] = [
        (0, 0..128),          // full
        (pitch, 0..29),       // right margin only
        (2 * pitch, 29..99),  // printable only (control)
        (3 * pitch, 99..128), // left margin only
        (4 * pitch, 0..128),  // full (duplicate)
    ];
    for (x0, ref y_range) in bars {
        for x in x0..x0 + bar_w {
            for y in y_range.clone() {
                img.put_pixel(x, y, Luma([0]));
            }
        }
    }
    save(out_dir, "margin_probe", "12mm", &img);
    println!("  margin_probe_12mm: print with --raw --tape 12 to test margin pins");
}

/// Borderless calibration frame for 12 mm tape.
///
/// 200 × 84 px (= 70 spec printable + 2×7 extra pins). A 1-px black outer
/// frame; on print with `--borderless --tape 12` the top/bottom edges land on
/// pins 105 and 22 — the absolute extremes of the borderless printable area.
/// Dashed reference lines at y=7 (pin 98) and y=76 (pin 29) mark Brother's
/// official spec edges, so the print directly visualises the ≈1 mm gained by
/// going borderless.
///
/// Use with: `pt-p700-print testdata/borderless_frame_12mm.png --tape 12 --borderless`
fn borderless_frame_12mm(out_dir: &Path) {
    let w = 200u32;
    let h = 84u32;
    let mut img = GrayImage::from_pixel(w, h, Luma([255]));

    // Outer frame at the borderless extremes.
    for x in 0..w {
        img.put_pixel(x, 0, Luma([0]));
        img.put_pixel(x, h - 1, Luma([0]));
    }
    for y in 0..h {
        img.put_pixel(0, y, Luma([0]));
        img.put_pixel(w - 1, y, Luma([0]));
    }

    // Dashed reference lines at the Brother-spec printable edges (y=7 and
    // y=76 = pins 98 and 29 once centred on 12 mm).
    for x in (4..w - 4).step_by(4) {
        img.put_pixel(x, 7, Luma([0]));
        img.put_pixel(x, h - 8, Luma([0])); // h-1-7 = 76
    }
    save(out_dir, "borderless_frame", "12mm", &img);
}

fn save(dir: &Path, base: &str, label: &str, img: &GrayImage) {
    let p = dir.join(format!("{base}_{label}.png"));
    img.save(&p).expect("save");
    let (w, h) = img.dimensions();
    println!("wrote {} ({w}x{h})", p.display());
}
