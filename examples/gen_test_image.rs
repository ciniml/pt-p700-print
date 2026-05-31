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
//!
//! Printable heights: 24 mm → 128, 18 mm → 112, 12 mm → 70, 9 mm → 50,
//! 6 mm → 32, 3.5 mm → 24.

use std::path::{Path, PathBuf};

use image::{GrayImage, Luma};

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
}

fn gen_set(out_dir: &Path, label: &str, h: u32) {
    asymmetric(out_dir, label, h);
    gradient_bars(out_dir, label, h);
    dot_grid(out_dir, label, h);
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

fn save(dir: &Path, base: &str, label: &str, img: &GrayImage) {
    let p = dir.join(format!("{base}_{label}.png"));
    img.save(&p).expect("save");
    let (w, h) = img.dimensions();
    println!("wrote {} ({w}x{h})", p.display());
}
