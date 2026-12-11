//! Core stitch command types, physical constraints, sanitization, and step splitting.

use serde::{Deserialize, Serialize};

/// Absolute minimum normal stitch length in millimeters (prevents thread nests and needle breaks).
pub const ABS_MIN_STITCH_LENGTH_MM: f64 = 0.30;

/// Default minimum normal stitch length in millimeters.
pub const DEFAULT_MIN_STITCH_LENGTH_MM: f64 = 0.40;

/// Maximum satin stitch length in millimeters before Auto Split / Auto Jump is required.
pub const MAX_SATIN_LENGTH_MM: f64 = 7.00;

/// Maximum single-step axis displacement in millimeters for Tajima `.DST` format.
pub const MAX_DST_STEP_MM: f64 = 12.1;

/// Maximum single-step axis displacement in millimeters for Melco/Barudan `.EXP` format.
pub const MAX_EXP_STEP_MM: f64 = 12.7;

/// A machine-agnostic embroidery stitch or control command in millimeter coordinates.
///
/// Coordinates `(x, y)` for [`StitchCommand::Stitch`] and [`StitchCommand::Jump`] are
/// absolute positions in millimeters relative to the design origin `(0.0, 0.0)`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StitchCommand {
    /// Normal needle penetration at absolute `(x, y)` in millimeters.
    Stitch(f64, f64),
    /// Pantograph movement without needle penetration to absolute `(x, y)` in millimeters.
    Jump(f64, f64),
    /// Thread trim command.
    Trim,
    /// Color change / stop to thread index `usize`.
    ColorChange(usize),
    /// Machine stop command.
    Stop,
    /// End of design.
    End,
}

/// Axis-aligned bounding box of a stitch sequence in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct StitchBounds {
    pub min_x: f64,
    pub max_x: f64,
    pub min_y: f64,
    pub max_y: f64,
}

impl StitchBounds {
    /// Width of the bounding box in millimeters.
    #[must_use]
    pub fn width(&self) -> f64 {
        (self.max_x - self.min_x).max(0.0)
    }

    /// Height of the bounding box in millimeters.
    #[must_use]
    pub fn height(&self) -> f64 {
        (self.max_y - self.min_y).max(0.0)
    }
}

/// Summary statistics for a sequence of [`StitchCommand`]s.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct StitchStats {
    pub total_commands: usize,
    pub stitch_count: usize,
    pub jump_count: usize,
    pub trim_count: usize,
    pub color_changes: usize,
    pub total_thread_length_mm: f64,
    pub bounds: StitchBounds,
}

/// Configuration for physical stitch sanitization.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SanitizeOptions {
    /// Minimum allowed normal stitch length in millimeters.
    /// Clamped at [`ABS_MIN_STITCH_LENGTH_MM`] (`0.30 mm`) to enforce machine safety.
    pub min_stitch_length_mm: f64,
    /// Preserve explicit zero-displacement `(0.0, 0.0)` machine control stitches/jumps.
    pub preserve_empty_controls: bool,
    /// Optional maximum single-step axis displacement in millimeters (e.g., `12.1` for `.DST`).
    pub max_step_mm: Option<f64>,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        Self {
            min_stitch_length_mm: DEFAULT_MIN_STITCH_LENGTH_MM,
            preserve_empty_controls: true,
            max_step_mm: None,
        }
    }
}

/// Computes summary statistics and bounding box for a slice of [`StitchCommand`]s.
#[must_use]
pub fn compute_stats(commands: &[StitchCommand]) -> StitchStats {
    let mut stats = StitchStats {
        total_commands: commands.len(),
        ..StitchStats::default()
    };

    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;
    let mut has_coords = false;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                stats.stitch_count += 1;
                let dist = (x - cur_x).hypot(y - cur_y);
                stats.total_thread_length_mm += dist;
                update_bounds(&mut stats.bounds, &mut has_coords, x, y);
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Jump(x, y) => {
                stats.jump_count += 1;
                update_bounds(&mut stats.bounds, &mut has_coords, x, y);
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Trim => {
                stats.trim_count += 1;
            }
            StitchCommand::ColorChange(_) => {
                stats.color_changes += 1;
            }
            StitchCommand::Stop | StitchCommand::End => {}
        }
    }

    stats
}

fn update_bounds(bounds: &mut StitchBounds, has_coords: &mut bool, x: f64, y: f64) {
    if !*has_coords {
        bounds.min_x = x;
        bounds.max_x = x;
        bounds.min_y = y;
        bounds.max_y = y;
        *has_coords = true;
    } else {
        bounds.min_x = bounds.min_x.min(x);
        bounds.max_x = bounds.max_x.max(x);
        bounds.min_y = bounds.min_y.min(y);
        bounds.max_y = bounds.max_y.max(y);
    }
}

/// Sanitizes a stitch sequence according to physical embroidery machine constraints.
///
/// - Drops normal [`StitchCommand::Stitch`] steps shorter than `min_stitch_length_mm`
///   (floored at [`ABS_MIN_STITCH_LENGTH_MM`]).
/// - Preserves explicit zero-displacement `(0.0, 0.0)` empty controls when
///   `preserve_empty_controls` is `true`.
/// - Preserves all `Jump`, `Trim`, `ColorChange`, `Stop`, and `End` commands.
/// - Optionally splits steps exceeding `max_step_mm` via [`split_long_steps`].
#[must_use]
pub fn sanitize_stitches(
    commands: &[StitchCommand],
    options: SanitizeOptions,
) -> Vec<StitchCommand> {
    let min_len = options.min_stitch_length_mm.max(ABS_MIN_STITCH_LENGTH_MM);
    let mut filtered = Vec::with_capacity(commands.len());
    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                let dist = (x - cur_x).hypot(y - cur_y);
                if dist == 0.0 {
                    if options.preserve_empty_controls {
                        filtered.push(cmd);
                    }
                } else if dist >= min_len {
                    filtered.push(cmd);
                    cur_x = x;
                    cur_y = y;
                }
            }
            StitchCommand::Jump(x, y) => {
                filtered.push(cmd);
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Trim
            | StitchCommand::ColorChange(_)
            | StitchCommand::Stop
            | StitchCommand::End => {
                filtered.push(cmd);
            }
        }
    }

    match options.max_step_mm {
        Some(max_step) if max_step > 0.0 => split_long_steps(&filtered, max_step),
        _ => filtered,
    }
}

/// Subdivides any `Stitch` or `Jump` whose `|dx|` or `|dy|` exceeds `max_step_mm`
/// into proportional intermediate `Jump` steps ending at the exact target coordinate.
#[must_use]
pub fn split_long_steps(commands: &[StitchCommand], max_step_mm: f64) -> Vec<StitchCommand> {
    if max_step_mm <= 0.0 || !max_step_mm.is_finite() {
        return commands.to_vec();
    }

    let mut out = Vec::with_capacity(commands.len());
    let mut cur_x = 0.0_f64;
    let mut cur_y = 0.0_f64;

    for &cmd in commands {
        match cmd {
            StitchCommand::Stitch(x, y) | StitchCommand::Jump(x, y) => {
                let dx = x - cur_x;
                let dy = y - cur_y;
                let max_axis = dx.abs().max(dy.abs());

                if max_axis > max_step_mm {
                    let steps = (max_axis / max_step_mm).ceil() as usize;
                    for i in 1..steps {
                        let t = i as f64 / steps as f64;
                        out.push(StitchCommand::Jump(cur_x + dx * t, cur_y + dy * t));
                    }
                    out.push(cmd);
                } else {
                    out.push(cmd);
                }
                cur_x = x;
                cur_y = y;
            }
            StitchCommand::Trim
            | StitchCommand::ColorChange(_)
            | StitchCommand::Stop
            | StitchCommand::End => {
                out.push(cmd);
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filters_short_stitches_and_preserves_empty_controls() {
        let input = vec![
            StitchCommand::Stitch(0.0, 0.0),   // empty stitch control
            StitchCommand::Stitch(0.15, 0.10), // ~0.18 mm -> filtered
            StitchCommand::Stitch(1.0, 0.0),   // 1.0 mm from (0,0) -> kept
            StitchCommand::Stitch(1.1, 0.1),   // ~0.14 mm -> filtered
            StitchCommand::Stitch(2.5, 0.0),   // ~1.5 mm from (1,0) -> kept
            StitchCommand::Trim,
            StitchCommand::End,
        ];

        let sanitized = sanitize_stitches(&input, SanitizeOptions::default());
        assert_eq!(
            sanitized,
            vec![
                StitchCommand::Stitch(0.0, 0.0),
                StitchCommand::Stitch(1.0, 0.0),
                StitchCommand::Stitch(2.5, 0.0),
                StitchCommand::Trim,
                StitchCommand::End,
            ]
        );
    }

    #[test]
    fn sanitize_enforces_absolute_minimum_floor() {
        let input = vec![
            StitchCommand::Stitch(0.25, 0.0),
            StitchCommand::Stitch(0.35, 0.0),
        ];

        let opts = SanitizeOptions {
            min_stitch_length_mm: 0.10, // below 0.30 mm floor
            ..SanitizeOptions::default()
        };

        let sanitized = sanitize_stitches(&input, opts);
        assert_eq!(sanitized, vec![StitchCommand::Stitch(0.35, 0.0)]);
    }

    #[test]
    fn split_long_steps_subdivides_proportionally_without_drift() {
        let input = vec![
            StitchCommand::Jump(30.0, -15.0),
            StitchCommand::Stitch(32.0, -15.0),
            StitchCommand::End,
        ];

        let split = split_long_steps(&input, MAX_DST_STEP_MM);
        // 30.0 / 12.1 = 2.479 -> 3 steps of (10.0, -5.0)
        assert_eq!(
            split,
            vec![
                StitchCommand::Jump(10.0, -5.0),
                StitchCommand::Jump(20.0, -10.0),
                StitchCommand::Jump(30.0, -15.0),
                StitchCommand::Stitch(32.0, -15.0),
                StitchCommand::End,
            ]
        );
    }

    #[test]
    fn compute_stats_tracks_counts_length_and_bounds() {
        let cmds = vec![
            StitchCommand::Jump(1.0, 2.0),
            StitchCommand::Stitch(4.0, 6.0), // dist = 5.0
            StitchCommand::ColorChange(1),
            StitchCommand::Trim,
            StitchCommand::End,
        ];

        let stats = compute_stats(&cmds);
        assert_eq!(stats.total_commands, 5);
        assert_eq!(stats.stitch_count, 1);
        assert_eq!(stats.jump_count, 1);
        assert_eq!(stats.trim_count, 1);
        assert_eq!(stats.color_changes, 1);
        assert!((stats.total_thread_length_mm - 5.0).abs() < 1e-9);
        assert_eq!(
            stats.bounds,
            StitchBounds {
                min_x: 1.0,
                max_x: 4.0,
                min_y: 2.0,
                max_y: 6.0,
            }
        );
    }
}
