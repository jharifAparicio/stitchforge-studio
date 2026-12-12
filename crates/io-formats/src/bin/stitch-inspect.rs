//! CLI inspector for Tajima `.DST` embroidery files with SVG debug export.

use std::env;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use io_formats::{audit_stitches, read_dst, write_svg};

fn default_svg_path(input: &Path) -> PathBuf {
    input.with_extension("svg")
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let Some(input_arg) = args.next() else {
        return Err("usage: stitch-inspect <input.dst> [output.svg]".into());
    };

    let input_path = PathBuf::from(input_arg);
    let output_path = match args.next() {
        Some(out_arg) => PathBuf::from(out_arg),
        None => default_svg_path(&input_path),
    };

    let file = File::open(&input_path)?;
    let design = read_dst(BufReader::new(file))?;
    let audit = audit_stitches(&design.commands);

    println!("=== StitchForge DST Audit ===");
    println!("File:               {}", input_path.display());
    println!("Label:              {}", design.header.label);
    println!("Commands:           {}", audit.total_commands);
    println!("Stitches:           {}", audit.stitch_count);
    println!("Jumps:              {}", audit.jump_count);
    println!("Trims:              {}", audit.trim_count);
    println!("Color changes:      {}", audit.color_changes);
    println!("Min stitch (mm):    {:.2}", audit.min_stitch_length_mm);
    println!("Max stitch (mm):    {:.2}", audit.max_stitch_length_mm);
    println!("Max jump (mm):      {:.2}", audit.max_jump_length_mm);
    println!(
        "Thread length:      {:.2} mm ({:.3} m)",
        audit.total_thread_length_mm,
        audit.total_thread_length_mm / 1000.0
    );
    println!(
        "Bounds (mm):        X [{:.2}, {:.2}] ({:.2} w) x Y [{:.2}, {:.2}] ({:.2} h)",
        audit.bounds.min_x,
        audit.bounds.max_x,
        audit.bounds.width(),
        audit.bounds.min_y,
        audit.bounds.max_y,
        audit.bounds.height()
    );
    println!(
        "Physical warnings:  short (<0.30mm) = {}, long (>12.1mm) = {}",
        audit.short_stitch_violations, audit.long_step_violations
    );

    let out_file = File::create(&output_path)?;
    write_svg(BufWriter::new(out_file), &design.commands)?;
    println!("SVG exported to:    {}", output_path.display());

    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("stitch-inspect error: {err}");
            ExitCode::FAILURE
        }
    }
}
