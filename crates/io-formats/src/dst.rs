//! Tajima `.DST` binary embroidery format reader and writer.
//!
//! Format summary:
//! - 512-byte ASCII header padded with spaces (`0x20`), terminated with `0x1A`.
//! - 3-byte stitch records encoding relative `(dx, dy)` in `0.1 mm` units using
//!   balanced ternary (`±1, ±3, ±9, ±27, ±81`, max `±121` units = `12.1 mm`).

use std::io::{Read, Write};

use core_geom::StitchCommand;
use thiserror::Error;

/// Length of the Tajima `.DST` ASCII header in bytes.
pub const DST_HEADER_LEN: usize = 512;

/// Maximum single-step displacement in `0.1 mm` units (`12.1 mm`).
pub const DST_MAX_DELTA_UNITS: i32 = 121;

const CTRL_STITCH: u8 = 0x03;
const CTRL_JUMP: u8 = 0x83;
const CTRL_COLOR_CHANGE: u8 = 0xC3;
const CTRL_END: u8 = 0xF3;
const HEADER_TERMINATOR: u8 = 0x1A;

/// Errors that can occur when reading or writing a `.DST` file.
#[derive(Debug, Error)]
pub enum DstError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid DST header: expected at least {DST_HEADER_LEN} bytes, got {0}")]
    InvalidHeaderLength(usize),
    #[error("truncated DST record at byte offset {0}")]
    TruncatedRecord(usize),
    #[error("invalid DST delta ({0}, {1}): exceeds ±{DST_MAX_DELTA_UNITS} units")]
    DeltaOutOfRange(i32, i32),
}

/// Configuration options for `.DST` encoding and decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DstOptions {
    /// Number of consecutive `(0, 0)` jumps used to represent a `Trim` command (typically `2` or `3`).
    pub trim_jumps: u8,
}

impl Default for DstOptions {
    fn default() -> Self {
        Self { trim_jumps: 3 }
    }
}

/// Parsed metadata from a 512-byte `.DST` header.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DstHeader {
    pub label: String,
    pub stitch_count: usize,
    pub color_changes: usize,
    pub pos_x: i32,
    pub neg_x: i32,
    pub pos_y: i32,
    pub neg_y: i32,
    pub end_x: i32,
    pub end_y: i32,
}

/// A decoded Tajima `.DST` design with header metadata and stitch commands.
#[derive(Debug, Clone, PartialEq)]
pub struct DstDesign {
    pub header: DstHeader,
    pub commands: Vec<StitchCommand>,
}

/// Reads and decodes a `.DST` design from any [`Read`] source using default options.
pub fn read_dst<R: Read>(reader: R) -> Result<DstDesign, DstError> {
    read_dst_with_options(reader, DstOptions::default())
}

/// Reads and decodes a `.DST` design from any [`Read`] source with custom [`DstOptions`].
pub fn read_dst_with_options<R: Read>(
    mut reader: R,
    options: DstOptions,
) -> Result<DstDesign, DstError> {
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;

    if data.len() < DST_HEADER_LEN {
        return Err(DstError::InvalidHeaderLength(data.len()));
    }

    let header = parse_header(&data[..DST_HEADER_LEN]);
    let body = &data[DST_HEADER_LEN..];
    let commands = decode_body(body, options)?;

    Ok(DstDesign { header, commands })
}

/// Encodes and writes a sequence of [`StitchCommand`]s as a `.DST` file using default options.
pub fn write_dst<W: Write>(
    writer: W,
    label: &str,
    commands: &[StitchCommand],
) -> Result<(), DstError> {
    write_dst_with_options(writer, label, commands, DstOptions::default())
}

/// Encodes and writes a sequence of [`StitchCommand`]s as a `.DST` file with custom [`DstOptions`].
pub fn write_dst_with_options<W: Write>(
    mut writer: W,
    label: &str,
    commands: &[StitchCommand],
    options: DstOptions,
) -> Result<(), DstError> {
    let mut body = Vec::with_capacity(commands.len() * 3 + 3);
    let mut cur_x: i32 = 0;
    let mut cur_y: i32 = 0;
    let mut min_x: i32 = 0;
    let mut max_x: i32 = 0;
    let mut min_y: i32 = 0;
    let mut max_y: i32 = 0;
    let mut record_count: usize = 0;
    let mut color_changes: usize = 0;
    let mut has_end = false;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x_mm, y_mm) => {
                let target_x = (x_mm * 10.0).round() as i32;
                let target_y = (y_mm * 10.0).round() as i32;
                let dx = target_x - cur_x;
                let dy = target_y - cur_y;
                emit_split_move(&mut body, dx, dy, false, &mut record_count)?;
                cur_x = target_x;
                cur_y = target_y;
                update_extents(cur_x, cur_y, &mut min_x, &mut max_x, &mut min_y, &mut max_y);
            }
            StitchCommand::Jump(x_mm, y_mm) => {
                let target_x = (x_mm * 10.0).round() as i32;
                let target_y = (y_mm * 10.0).round() as i32;
                let dx = target_x - cur_x;
                let dy = target_y - cur_y;
                emit_split_move(&mut body, dx, dy, true, &mut record_count)?;
                cur_x = target_x;
                cur_y = target_y;
                update_extents(cur_x, cur_y, &mut min_x, &mut max_x, &mut min_y, &mut max_y);
            }
            StitchCommand::Trim => {
                let count = options.trim_jumps.max(1);
                for _ in 0..count {
                    let triplet = encode_triplet(0, 0, CTRL_JUMP)?;
                    body.extend_from_slice(&triplet);
                    record_count += 1;
                }
            }
            StitchCommand::ColorChange(_) | StitchCommand::Stop => {
                let triplet = encode_triplet(0, 0, CTRL_COLOR_CHANGE)?;
                body.extend_from_slice(&triplet);
                record_count += 1;
                color_changes += 1;
            }
            StitchCommand::End => {
                body.extend_from_slice(&[0x00, 0x00, CTRL_END]);
                has_end = true;
                break;
            }
        }
    }

    if !has_end {
        body.extend_from_slice(&[0x00, 0x00, CTRL_END]);
    }

    let header = DstHeader {
        label: label.to_string(),
        stitch_count: record_count,
        color_changes,
        pos_x: max_x.max(0),
        neg_x: (-min_x).max(0),
        pos_y: max_y.max(0),
        neg_y: (-min_y).max(0),
        end_x: cur_x,
        end_y: cur_y,
    };

    let header_bytes = encode_header(&header);
    writer.write_all(&header_bytes)?;
    writer.write_all(&body)?;
    Ok(())
}

fn update_extents(
    x: i32,
    y: i32,
    min_x: &mut i32,
    max_x: &mut i32,
    min_y: &mut i32,
    max_y: &mut i32,
) {
    *min_x = (*min_x).min(x);
    *max_x = (*max_x).max(x);
    *min_y = (*min_y).min(y);
    *max_y = (*max_y).max(y);
}

fn emit_split_move(
    body: &mut Vec<u8>,
    dx: i32,
    dy: i32,
    is_jump: bool,
    record_count: &mut usize,
) -> Result<(), DstError> {
    let max_axis = dx.abs().max(dy.abs());
    if max_axis <= DST_MAX_DELTA_UNITS {
        let ctrl = if is_jump { CTRL_JUMP } else { CTRL_STITCH };
        let triplet = encode_triplet(dx, dy, ctrl)?;
        body.extend_from_slice(&triplet);
        *record_count += 1;
        return Ok(());
    }

    let steps = (max_axis + DST_MAX_DELTA_UNITS - 1) / DST_MAX_DELTA_UNITS;
    let mut prev_x = 0_i32;
    let mut prev_y = 0_i32;

    for i in 1..=steps {
        let next_x = ((i64::from(dx) * i64::from(i)) / i64::from(steps)) as i32;
        let next_y = ((i64::from(dy) * i64::from(i)) / i64::from(steps)) as i32;
        let step_dx = next_x - prev_x;
        let step_dy = next_y - prev_y;
        prev_x = next_x;
        prev_y = next_y;

        let ctrl = if i < steps || is_jump {
            CTRL_JUMP
        } else {
            CTRL_STITCH
        };
        let triplet = encode_triplet(step_dx, step_dy, ctrl)?;
        body.extend_from_slice(&triplet);
        *record_count += 1;
    }

    Ok(())
}

fn parse_header(raw: &[u8]) -> DstHeader {
    let end = raw
        .iter()
        .position(|&b| b == HEADER_TERMINATOR)
        .unwrap_or(raw.len());
    let text = String::from_utf8_lossy(&raw[..end]);
    let mut header = DstHeader::default();

    for line in text.split(['\r', '\n']) {
        let line = line.trim_end();
        if let Some(val) = line.strip_prefix("LA:") {
            header.label = val.trim().to_string();
        } else if let Some(val) = line.strip_prefix("ST:") {
            header.stitch_count = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("CO:") {
            header.color_changes = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("+X:") {
            header.pos_x = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("-X:") {
            header.neg_x = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("+Y:") {
            header.pos_y = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("-Y:") {
            header.neg_y = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("AX:") {
            header.end_x = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("AY:") {
            header.end_y = val.trim().parse().unwrap_or(0);
        }
    }

    header
}

fn encode_header(header: &DstHeader) -> [u8; DST_HEADER_LEN] {
    let mut buf = [b' '; DST_HEADER_LEN];
    let clean_label: String = header
        .label
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .take(16)
        .collect();

    let formatted = format!(
        "LA:{:<16}\rST:{:7}\rCO:{:3}\r+X:{:5}\r-X:{:5}\r+Y:{:5}\r-Y:{:5}\rAX:{:+6}\rAY:{:+6}\rMX:{:+6}\rMY:{:+6}\rPD:******\r",
        clean_label,
        header.stitch_count.min(9_999_999),
        header.color_changes.min(999),
        header.pos_x.clamp(0, 99_999),
        header.neg_x.clamp(0, 99_999),
        header.pos_y.clamp(0, 99_999),
        header.neg_y.clamp(0, 99_999),
        header.end_x.clamp(-99_999, 99_999),
        header.end_y.clamp(-99_999, 99_999),
        0,
        0,
    );

    let bytes = formatted.as_bytes();
    let copy_len = bytes.len().min(DST_HEADER_LEN - 1);
    buf[..copy_len].copy_from_slice(&bytes[..copy_len]);
    buf[DST_HEADER_LEN - 1] = HEADER_TERMINATOR;
    buf
}

fn decode_body(body: &[u8], options: DstOptions) -> Result<Vec<StitchCommand>, DstError> {
    let mut commands = Vec::with_capacity(body.len() / 3);
    let mut cur_x: i32 = 0;
    let mut cur_y: i32 = 0;
    let mut color_idx: usize = 0;
    let mut zero_jump_streak: u8 = 0;
    let trim_threshold = options.trim_jumps;

    let mut offset = 0;
    while offset < body.len() {
        if offset + 3 > body.len() {
            return Err(DstError::TruncatedRecord(DST_HEADER_LEN + offset));
        }
        let b0 = body[offset];
        let b1 = body[offset + 1];
        let b2 = body[offset + 2];
        offset += 3;

        if b2 == CTRL_END {
            flush_zero_jumps(&mut commands, &mut zero_jump_streak, cur_x, cur_y);
            commands.push(StitchCommand::End);
            break;
        }

        let (dx, dy) = decode_delta(b0, b1, b2);
        let is_jump = (b2 & 0x80) != 0;
        let is_stop = (b2 & 0x40) != 0;

        if is_stop {
            flush_zero_jumps(&mut commands, &mut zero_jump_streak, cur_x, cur_y);
            if dx != 0 || dy != 0 {
                cur_x += dx;
                cur_y += dy;
                commands.push(StitchCommand::Jump(
                    f64::from(cur_x) / 10.0,
                    f64::from(cur_y) / 10.0,
                ));
            }
            color_idx += 1;
            commands.push(StitchCommand::ColorChange(color_idx));
        } else if is_jump {
            if dx == 0 && dy == 0 && trim_threshold > 0 {
                zero_jump_streak += 1;
                if zero_jump_streak == trim_threshold {
                    commands.push(StitchCommand::Trim);
                    zero_jump_streak = 0;
                }
            } else {
                flush_zero_jumps(&mut commands, &mut zero_jump_streak, cur_x, cur_y);
                cur_x += dx;
                cur_y += dy;
                commands.push(StitchCommand::Jump(
                    f64::from(cur_x) / 10.0,
                    f64::from(cur_y) / 10.0,
                ));
            }
        } else {
            flush_zero_jumps(&mut commands, &mut zero_jump_streak, cur_x, cur_y);
            cur_x += dx;
            cur_y += dy;
            commands.push(StitchCommand::Stitch(
                f64::from(cur_x) / 10.0,
                f64::from(cur_y) / 10.0,
            ));
        }
    }

    flush_zero_jumps(&mut commands, &mut zero_jump_streak, cur_x, cur_y);
    Ok(commands)
}

fn flush_zero_jumps(commands: &mut Vec<StitchCommand>, streak: &mut u8, cur_x: i32, cur_y: i32) {
    while *streak > 0 {
        commands.push(StitchCommand::Jump(
            f64::from(cur_x) / 10.0,
            f64::from(cur_y) / 10.0,
        ));
        *streak -= 1;
    }
}

fn decode_delta(b0: u8, b1: u8, b2: u8) -> (i32, i32) {
    let mut dx = 0_i32;
    let mut dy = 0_i32;

    if (b0 & 0x01) != 0 {
        dx += 1;
    }
    if (b0 & 0x02) != 0 {
        dx -= 1;
    }
    if (b0 & 0x04) != 0 {
        dx += 9;
    }
    if (b0 & 0x08) != 0 {
        dx -= 9;
    }
    if (b0 & 0x10) != 0 {
        dy += 9;
    }
    if (b0 & 0x20) != 0 {
        dy -= 9;
    }
    if (b0 & 0x40) != 0 {
        dy += 1;
    }
    if (b0 & 0x80) != 0 {
        dy -= 1;
    }

    if (b1 & 0x01) != 0 {
        dx += 3;
    }
    if (b1 & 0x02) != 0 {
        dx -= 3;
    }
    if (b1 & 0x04) != 0 {
        dx += 27;
    }
    if (b1 & 0x08) != 0 {
        dx -= 27;
    }
    if (b1 & 0x10) != 0 {
        dy += 27;
    }
    if (b1 & 0x20) != 0 {
        dy -= 27;
    }
    if (b1 & 0x40) != 0 {
        dy += 3;
    }
    if (b1 & 0x80) != 0 {
        dy -= 3;
    }

    if (b2 & 0x04) != 0 {
        dx += 81;
    }
    if (b2 & 0x08) != 0 {
        dx -= 81;
    }
    if (b2 & 0x10) != 0 {
        dy += 81;
    }
    if (b2 & 0x20) != 0 {
        dy -= 81;
    }

    (dx, dy)
}

fn to_balanced_ternary(mut val: i32) -> [i8; 5] {
    let mut trits = [0_i8; 5];
    for trit in &mut trits {
        let rem = val.rem_euclid(3);
        match rem {
            0 => {
                *trit = 0;
                val /= 3;
            }
            1 => {
                *trit = 1;
                val = (val - 1) / 3;
            }
            _ => {
                *trit = -1;
                val = (val + 1) / 3;
            }
        }
    }
    trits
}

fn encode_triplet(dx: i32, dy: i32, ctrl: u8) -> Result<[u8; 3], DstError> {
    if dx.abs() > DST_MAX_DELTA_UNITS || dy.abs() > DST_MAX_DELTA_UNITS {
        return Err(DstError::DeltaOutOfRange(dx, dy));
    }

    let tx = to_balanced_ternary(dx);
    let ty = to_balanced_ternary(dy);

    let mut b0 = 0_u8;
    let mut b1 = 0_u8;
    let mut b2 = ctrl | 0x03;

    // X trits: 1, 3, 9, 27, 81
    if tx[0] > 0 {
        b0 |= 0x01;
    } else if tx[0] < 0 {
        b0 |= 0x02;
    }
    if tx[1] > 0 {
        b1 |= 0x01;
    } else if tx[1] < 0 {
        b1 |= 0x02;
    }
    if tx[2] > 0 {
        b0 |= 0x04;
    } else if tx[2] < 0 {
        b0 |= 0x08;
    }
    if tx[3] > 0 {
        b1 |= 0x04;
    } else if tx[3] < 0 {
        b1 |= 0x08;
    }
    if tx[4] > 0 {
        b2 |= 0x04;
    } else if tx[4] < 0 {
        b2 |= 0x08;
    }

    // Y trits: 1, 3, 9, 27, 81
    if ty[0] > 0 {
        b0 |= 0x40;
    } else if ty[0] < 0 {
        b0 |= 0x80;
    }
    if ty[1] > 0 {
        b1 |= 0x40;
    } else if ty[1] < 0 {
        b1 |= 0x80;
    }
    if ty[2] > 0 {
        b0 |= 0x10;
    } else if ty[2] < 0 {
        b0 |= 0x20;
    }
    if ty[3] > 0 {
        b1 |= 0x10;
    } else if ty[3] < 0 {
        b1 |= 0x20;
    }
    if ty[4] > 0 {
        b2 |= 0x10;
    } else if ty[4] < 0 {
        b2 |= 0x20;
    }

    Ok([b0, b1, b2])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn balanced_ternary_round_trip_all_valid_deltas() {
        for dx in -DST_MAX_DELTA_UNITS..=DST_MAX_DELTA_UNITS {
            let Ok(triplet) = encode_triplet(dx, -dx, CTRL_STITCH) else {
                panic!("encode_triplet failed for valid delta {dx}");
            };
            let (dec_x, dec_y) = decode_delta(triplet[0], triplet[1], triplet[2]);
            assert_eq!(dec_x, dx);
            assert_eq!(dec_y, -dx);
        }
    }

    #[test]
    fn dst_round_trip_preserves_stitches_jumps_trims_and_colors() {
        let commands = vec![
            StitchCommand::Jump(5.0, 5.0),
            StitchCommand::Stitch(7.5, 5.0),
            StitchCommand::Stitch(7.5, 8.2),
            StitchCommand::Trim,
            StitchCommand::ColorChange(1),
            StitchCommand::Jump(-4.0, -3.5),
            StitchCommand::Stitch(-2.0, -3.5),
            StitchCommand::End,
        ];

        let mut buf = Vec::new();
        if let Err(err) = write_dst(&mut buf, "TEST_DESIGN", &commands) {
            panic!("write_dst failed: {err}");
        }

        assert_eq!(buf[DST_HEADER_LEN - 1], HEADER_TERMINATOR);

        let design = match read_dst(Cursor::new(&buf)) {
            Ok(d) => d,
            Err(err) => panic!("read_dst failed: {err}"),
        };

        assert_eq!(design.header.label, "TEST_DESIGN");
        assert_eq!(design.header.color_changes, 1);
        assert_eq!(design.commands, commands);
    }

    #[test]
    fn dst_splits_long_displacements_over_12_1_mm() {
        let commands = vec![
            StitchCommand::Jump(30.0, -25.0),
            StitchCommand::Stitch(32.0, -25.0),
            StitchCommand::End,
        ];

        let mut buf = Vec::new();
        if let Err(err) = write_dst(&mut buf, "LONG_JUMP", &commands) {
            panic!("write_dst failed: {err}");
        }

        let design = match read_dst(Cursor::new(&buf)) {
            Ok(d) => d,
            Err(err) => panic!("read_dst failed: {err}"),
        };

        // 30.0 mm = 300 units -> 3 jumps of 10.0 mm (100 units), -25.0 mm = -250 units -> -83, -83, -84
        assert_eq!(
            design.commands,
            vec![
                StitchCommand::Jump(10.0, -8.3),
                StitchCommand::Jump(20.0, -16.6),
                StitchCommand::Jump(30.0, -25.0),
                StitchCommand::Stitch(32.0, -25.0),
                StitchCommand::End,
            ]
        );
    }

    #[test]
    fn dst_rejects_short_header() {
        let short = [0_u8; 100];
        let res = read_dst(Cursor::new(&short));
        assert!(matches!(res, Err(DstError::InvalidHeaderLength(100))));
    }
}
