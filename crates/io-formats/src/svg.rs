//! Audit metrics and SVG debug exporter for embroidery stitch sequences.

use std::fmt::Write as FmtWrite;
use std::io::Write;

use core_geom::{
    ABS_MIN_STITCH_LENGTH_MM, MAX_DST_STEP_MM, StitchBounds, StitchCommand, compute_stats,
};

const THREAD_PALETTE: [&str; 8] = [
    "#1d4ed8", // royal blue
    "#dc2626", // crimson red
    "#15803d", // forest green
    "#d97706", // amber gold
    "#7c3aed", // violet
    "#0891b2", // teal
    "#be185d", // magenta
    "#1f2937", // charcoal
];

/// Detailed physical and statistical audit of a [`StitchCommand`] sequence.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StitchAudit {
    pub total_commands: usize,
    pub stitch_count: usize,
    pub jump_count: usize,
    pub trim_count: usize,
    pub color_changes: usize,
    pub min_stitch_length_mm: f64,
    pub max_stitch_length_mm: f64,
    pub max_jump_length_mm: f64,
    pub total_thread_length_mm: f64,
    pub short_stitch_violations: usize,
    pub long_step_violations: usize,
    pub bounds: StitchBounds,
}

/// Computes a detailed physical audit for a slice of [`StitchCommand`]s.
#[must_use]
pub fn audit_stitches(commands: &[StitchCommand]) -> StitchAudit {
    let stats = compute_stats(commands);
    let mut min_stitch = f64::INFINITY;
    let mut max_stitch = 0.0_f64;
    let mut max_jump = 0.0_f64;
    let mut short_violations = 0_usize;
    let mut long_violations = 0_usize;

    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                let dx = x - cur_x;
                let dy = y - cur_y;
                let dist = dx.hypot(dy);
                if dist > 0.0 {
                    min_stitch = min_stitch.min(dist);
                    max_stitch = max_stitch.max(dist);
                    if dist < ABS_MIN_STITCH_LENGTH_MM {
                        short_violations += 1;
                    }
                }
                if dx.abs() > MAX_DST_STEP_MM || dy.abs() > MAX_DST_STEP_MM {
                    long_violations += 1;
                }
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Jump(x, y) => {
                let dx = x - cur_x;
                let dy = y - cur_y;
                let dist = dx.hypot(dy);
                max_jump = max_jump.max(dist);
                if dx.abs() > MAX_DST_STEP_MM || dy.abs() > MAX_DST_STEP_MM {
                    long_violations += 1;
                }
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Trim
            | StitchCommand::ColorChange(_)
            | StitchCommand::Stop
            | StitchCommand::End => {}
        }
    }

    StitchAudit {
        total_commands: stats.total_commands,
        stitch_count: stats.stitch_count,
        jump_count: stats.jump_count,
        trim_count: stats.trim_count,
        color_changes: stats.color_changes,
        min_stitch_length_mm: if min_stitch.is_finite() {
            min_stitch
        } else {
            0.0
        },
        max_stitch_length_mm: max_stitch,
        max_jump_length_mm: max_jump,
        total_thread_length_mm: stats.total_thread_length_mm,
        short_stitch_violations: short_violations,
        long_step_violations: long_violations,
        bounds: stats.bounds,
    }
}

/// Renders a [`StitchCommand`] sequence as a debug SVG string.
///
/// Visualizes:
/// - Normal stitches colored by thread index.
/// - Needle penetrations as small dots.
/// - Jumps as dashed gray lines.
/// - Trims as red cross markers.
#[must_use]
pub fn render_svg(commands: &[StitchCommand]) -> String {
    let stats = compute_stats(commands);
    let pad = 2.0_f64;

    // Flip Y for SVG (+Y down) while keeping +Y up in embroidery coordinates.
    let min_x = stats.bounds.min_x.min(0.0) - pad;
    let max_x = stats.bounds.max_x.max(0.0) + pad;
    let min_svg_y = -stats.bounds.max_y.max(0.0) - pad;
    let max_svg_y = -stats.bounds.min_y.min(0.0) + pad;
    let width = (max_x - min_x).max(10.0);
    let height = (max_svg_y - min_svg_y).max(10.0);

    let mut svg = String::with_capacity(commands.len() * 64 + 512);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{min_x:.2} {min_svg_y:.2} {width:.2} {height:.2}" width="{width_px:.0}" height="{height_px:.0}">"#,
        width_px = (width * 8.0).clamp(200.0, 2400.0),
        height_px = (height * 8.0).clamp(200.0, 2400.0),
    );
    let _ = writeln!(
        svg,
        r##"  <rect x="{min_x:.2}" y="{min_svg_y:.2}" width="{width:.2}" height="{height:.2}" fill="#fafafa"/>"##
    );
    let _ = writeln!(
        svg,
        r##"  <g stroke="#e5e7eb" stroke-width="0.15">
    <line x1="-1.5" y1="0" x2="1.5" y2="0"/>
    <line x1="0" y1="-1.5" x2="0" y2="1.5"/>
  </g>"##
    );

    let mut jumps_layer = String::new();
    let mut stitches_layer = String::new();
    let mut penetrations_layer = String::new();
    let mut trims_layer = String::new();

    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;
    let mut color_idx = 0_usize;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                let sy1 = -cur_y;
                let sy2 = -y;
                let color = THREAD_PALETTE[color_idx % THREAD_PALETTE.len()];
                let _ = writeln!(
                    stitches_layer,
                    r#"    <line x1="{cur_x:.2}" y1="{sy1:.2}" x2="{x:.2}" y2="{sy2:.2}" stroke="{color}"/>"#
                );
                let _ = writeln!(
                    penetrations_layer,
                    r#"    <circle cx="{x:.2}" cy="{sy2:.2}" r="0.12" fill="{color}"/>"#
                );
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Jump(x, y) => {
                let sy1 = -cur_y;
                let sy2 = -y;
                if (x - cur_x).abs() > f64::EPSILON || (y - cur_y).abs() > f64::EPSILON {
                    let _ = writeln!(
                        jumps_layer,
                        r#"    <line x1="{cur_x:.2}" y1="{sy1:.2}" x2="{x:.2}" y2="{sy2:.2}"/>"#
                    );
                }
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Trim => {
                let sy = -cur_y;
                let _ = writeln!(
                    trims_layer,
                    r#"    <path d="M {x1:.2} {y1:.2} L {x2:.2} {y2:.2} M {x1:.2} {y2:.2} L {x2:.2} {y1:.2}"/>"#,
                    x1 = cur_x - 0.35,
                    x2 = cur_x + 0.35,
                    y1 = sy - 0.35,
                    y2 = sy + 0.35,
                );
            }
            StitchCommand::ColorChange(idx) => {
                color_idx = idx;
            }
            StitchCommand::Stop | StitchCommand::End => {}
        }
    }

    let _ = writeln!(
        svg,
        r##"  <g id="jumps" stroke="#9ca3af" stroke-width="0.15" stroke-dasharray="0.6,0.4" fill="none">"##
    );
    svg.push_str(&jumps_layer);
    let _ = writeln!(svg, "  </g>");

    let _ = writeln!(
        svg,
        r#"  <g id="stitches" stroke-width="0.30" stroke-linecap="round" stroke-linejoin="round" fill="none">"#
    );
    svg.push_str(&stitches_layer);
    let _ = writeln!(svg, "  </g>");

    let _ = writeln!(svg, r#"  <g id="penetrations">"#);
    svg.push_str(&penetrations_layer);
    let _ = writeln!(svg, "  </g>");

    let _ = writeln!(
        svg,
        r##"  <g id="trims" stroke="#ef4444" stroke-width="0.20" fill="none">"##
    );
    svg.push_str(&trims_layer);
    let _ = writeln!(svg, "  </g>");

    let _ = writeln!(svg, "</svg>");
    svg
}

/// Writes the rendered debug SVG for `commands` to `writer`.
pub fn write_svg<W: Write>(mut writer: W, commands: &[StitchCommand]) -> std::io::Result<()> {
    let svg = render_svg(commands);
    writer.write_all(svg.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_stitches_computes_min_max_and_violations() {
        let cmds = vec![
            StitchCommand::Jump(2.0, 0.0),
            StitchCommand::Stitch(2.2, 0.0), // 0.20 mm -> short violation
            StitchCommand::Stitch(5.2, 0.0), // 3.00 mm
            StitchCommand::Trim,
            StitchCommand::ColorChange(1),
            StitchCommand::End,
        ];

        let audit = audit_stitches(&cmds);
        assert_eq!(audit.stitch_count, 2);
        assert_eq!(audit.jump_count, 1);
        assert_eq!(audit.trim_count, 1);
        assert_eq!(audit.color_changes, 1);
        assert!((audit.min_stitch_length_mm - 0.2).abs() < 1e-6);
        assert!((audit.max_stitch_length_mm - 3.0).abs() < 1e-6);
        assert!((audit.max_jump_length_mm - 2.0).abs() < 1e-6);
        assert_eq!(audit.short_stitch_violations, 1);
        assert_eq!(audit.long_step_violations, 0);
    }

    #[test]
    fn render_svg_contains_expected_layers_and_elements() {
        let cmds = vec![
            StitchCommand::Jump(2.0, 2.0),
            StitchCommand::Stitch(6.0, 2.0),
            StitchCommand::Trim,
            StitchCommand::ColorChange(1),
            StitchCommand::Stitch(6.0, 6.0),
            StitchCommand::End,
        ];

        let svg = render_svg(&cmds);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains(r#"id="jumps""#));
        assert!(svg.contains(r#"id="stitches""#));
        assert!(svg.contains(r#"id="penetrations""#));
        assert!(svg.contains(r#"id="trims""#));
        assert!(svg.trim_end().ends_with("</svg>"));
    }
}
