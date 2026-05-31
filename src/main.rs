//! CLI for driverless dot-by-dot printing on the Brother PT-P700.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::Parser;

use pt_p700_print::{
    command, margin_mm_to_dots, print_image, FileSink, PrintOptions, Sink, Status, TapeWidth,
    UsbSink, DEFAULT_THRESHOLD,
};

/// Print an image to a Brother PT-P700 at 1 pixel = 1 dot (180 dpi).
#[derive(Parser, Debug)]
#[command(version, about)]
struct Cli {
    /// Image to print (PNG/JPEG/BMP). Not required with --list.
    image: Option<PathBuf>,

    /// List the connected printer and its loaded tape, then exit.
    #[arg(long)]
    list: bool,

    /// Binarisation threshold; pixels darker than this print black (0-255).
    #[arg(long, default_value_t = DEFAULT_THRESHOLD)]
    threshold: u8,

    /// Tape width in mm (3.5, 6, 9, 12, 18, 24). Omit to auto-detect from the
    /// printer; required with --dry-run.
    #[arg(long)]
    tape: Option<String>,

    /// Do not cut the tape after printing.
    #[arg(long)]
    no_cut: bool,

    /// Mirror (flip horizontally).
    #[arg(long)]
    mirror: bool,

    /// Chain printing: do not feed/cut the final label.
    #[arg(long)]
    chain: bool,

    /// Feed margin on each end, in mm (minimum ~2 mm).
    #[arg(long, default_value_t = 2.0)]
    margin_mm: f64,

    /// Write the raw command stream to this file instead of the printer.
    #[arg(long, value_name = "FILE")]
    dry_run: Option<PathBuf>,

    /// Raw / margin-bypass mode: image must be exactly 128 px tall and is
    /// mapped one-to-one across the entire head (including side-margin pins
    /// that normally fall outside the tape's printable area). Use only for
    /// experimentation.
    #[arg(long)]
    raw: bool,

    /// Borderless preset: shorthand for `--extra-pins 7` (~1 mm). Empirically
    /// the head can print ~7 pins into the side margins, eliminating the
    /// visible white border on TZe tape. Not guaranteed by Brother.
    #[arg(long)]
    borderless: bool,

    /// Reduce the side margins by this many pins each (extends the printable
    /// area by 2N centred). 0 = Brother spec. Overrides --borderless if both
    /// are given.
    #[arg(long)]
    extra_pins: Option<u16>,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    if cli.list {
        return list_printer();
    }

    let image_path = cli
        .image
        .as_ref()
        .context("no image specified (use --list to query the printer)")?;
    let img = image::open(image_path)
        .with_context(|| format!("failed to open image {}", image_path.display()))?
        .to_luma8();

    let tape = match &cli.tape {
        Some(s) => Some(TapeWidth::parse(s)?),
        None => None,
    };

    let extra_pins = cli.extra_pins.unwrap_or(if cli.borderless { 7 } else { 0 });

    let opts = PrintOptions {
        threshold: cli.threshold,
        auto_cut: !cli.no_cut,
        mirror: cli.mirror,
        chain_print: cli.chain,
        margin_dots: margin_mm_to_dots(cli.margin_mm),
        tape,
        raw_full_width: cli.raw,
        extra_pins,
    };

    let mut sink: Box<dyn Sink> = match &cli.dry_run {
        Some(path) => {
            if opts.tape.is_none() {
                bail!("--tape is required with --dry-run (the printer is not queried)");
            }
            Box::new(FileSink::create(path)?)
        }
        None => Box::new(UsbSink::open()?),
    };

    let status = print_image(&img, &opts, sink.as_mut())?;

    match (&cli.dry_run, status) {
        (Some(path), _) => println!("Wrote command stream to {}", path.display()),
        (None, Some(_)) => println!("Print complete."),
        (None, None) => println!("Job sent."),
    }
    Ok(())
}

fn list_printer() -> Result<()> {
    let mut sink = UsbSink::open()?;
    let mut req = Vec::new();
    command::status_request(&mut req);
    sink.write_all(&req)?;
    let st: Status = sink
        .read_status()?
        .context("printer returned no status block")?;

    println!("PT-P700 found.");
    match st.tape_width() {
        Ok(w) => println!(
            "  Tape: {} mm ({} printable dots), media type: {:?}",
            st.media_width_mm(),
            w.printable_pins(),
            st.media_type()
        ),
        Err(_) => println!(
            "  Tape: {} mm (unrecognised), media type: {:?}",
            st.media_width_mm(),
            st.media_type()
        ),
    }
    if st.has_error() {
        println!("  Errors: {}", st.error_descriptions().join(", "));
    }
    Ok(())
}
