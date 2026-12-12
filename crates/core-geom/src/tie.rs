//! Tie-in (4-stitch initial lock) and Tie-off (3 standard lock methods) generators.

use kurbo::{Point, Vec2};
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, StitchCommand};

/// Default micro-stitch length for tie-ins and tie-offs (`0.80–1.00 mm`).
pub const DEFAULT_TIE_LENGTH_MM: f64 = 0.90;

/// Geometric locking method for Tie-in / Tie-off micro-stitches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TieMethod {
    /// Micro-stitches back and forth along the local stitch tangent.
    #[default]
    Backtrack,
    /// Compact triangular lock returning to the anchor point.
    Triangle,
    /// Perpendicular T-bar lock across the stitch axis.
    LineLock,
}

/// Configuration for object start/end tie stitches.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TieParams {
    pub tie_in_enabled: bool,
    pub tie_off_enabled: bool,
    pub method: TieMethod,
    /// Micro-stitch length in millimeters (clamped to `[0.80, 1.20]` mm).
    pub micro_stitch_len_mm: f64,
}

impl Default for TieParams {
    fn default() -> Self {
        Self {
            tie_in_enabled: true,
            tie_off_enabled: true,
            method: TieMethod::Triangle,
            micro_stitch_len_mm: DEFAULT_TIE_LENGTH_MM,
        }
    }
}

/// Generates a 4-stitch initial Tie-in sequence anchored at `entry` along `tangent`.
#[must_use]
pub fn generate_tie_in(entry: Point, tangent: Vec2, params: TieParams) -> Vec<StitchCommand> {
    if !params.tie_in_enabled {
        return Vec::new();
    }
    let len = params
        .micro_stitch_len_mm
        .clamp(0.80, 1.20)
        .max(ABS_MIN_STITCH_LENGTH_MM);
    let dir = unit_or_default(tangent);
    let perp = Vec2::new(-dir.y, dir.x);

    let pts = match params.method {
        TieMethod::Backtrack => [entry + dir * len, entry, entry + dir * (len * 0.9), entry],
        TieMethod::Triangle => [
            entry + dir * len,
            entry + dir * (len * 0.5) + perp * (len * 0.85),
            entry + perp * (len * 0.85),
            entry,
        ],
        TieMethod::LineLock => [
            entry + perp * (len * 0.5),
            entry - perp * (len * 0.5),
            entry + dir * len,
            entry,
        ],
    };

    pts.into_iter()
        .map(|p| StitchCommand::Stitch(p.x, p.y))
        .collect()
}

/// Generates a final Tie-off lock sequence anchored at `exit` using the configured [`TieMethod`].
#[must_use]
pub fn generate_tie_off(exit: Point, tangent: Vec2, params: TieParams) -> Vec<StitchCommand> {
    if !params.tie_off_enabled {
        return Vec::new();
    }
    let len = params
        .micro_stitch_len_mm
        .clamp(0.80, 1.20)
        .max(ABS_MIN_STITCH_LENGTH_MM);
    let dir = unit_or_default(tangent);
    let perp = Vec2::new(-dir.y, dir.x);

    let pts = match params.method {
        TieMethod::Backtrack => [exit - dir * len, exit, exit - dir * len, exit],
        TieMethod::Triangle => [
            exit - dir * len,
            exit - dir * (len * 0.5) + perp * (len * 0.85),
            exit,
            exit,
        ],
        TieMethod::LineLock => [
            exit + perp * (len * 0.5),
            exit - perp * (len * 0.5),
            exit + perp * (len * 0.5),
            exit,
        ],
    };

    // Deduplicate consecutive identical endpoints (e.g. Triangle's 3-step close).
    let mut cmds = Vec::with_capacity(4);
    let mut prev = exit;
    for p in pts {
        if prev.distance(p) >= ABS_MIN_STITCH_LENGTH_MM {
            cmds.push(StitchCommand::Stitch(p.x, p.y));
            prev = p;
        }
    }
    cmds
}

/// Wraps an object's stitch sequence with a Tie-in after entry and a Tie-off before exit.
#[must_use]
pub fn wrap_with_ties(commands: &[StitchCommand], params: TieParams) -> Vec<StitchCommand> {
    let coords: Vec<(usize, Point)> = commands
        .iter()
        .enumerate()
        .filter_map(|(i, &c)| match c {
            StitchCommand::Stitch(x, y) => Some((i, Point::new(x, y))),
            _ => None,
        })
        .collect();

    if coords.is_empty() {
        return commands.to_vec();
    }

    let (first_idx, entry) = coords[0];
    let in_tangent = coords
        .get(1)
        .map_or(Vec2::new(1.0, 0.0), |&(_, p)| p - entry);

    let (last_idx, exit) = coords[coords.len() - 1];
    let out_tangent = if coords.len() >= 2 {
        exit - coords[coords.len() - 2].1
    } else {
        Vec2::new(1.0, 0.0)
    };

    let mut out = Vec::with_capacity(commands.len() + 8);
    for (i, &cmd) in commands.iter().enumerate() {
        out.push(cmd);
        if i == first_idx {
            out.extend(generate_tie_in(entry, in_tangent, params));
        }
        if i == last_idx {
            out.extend(generate_tie_off(exit, out_tangent, params));
        }
    }
    out
}

fn unit_or_default(v: Vec2) -> Vec2 {
    let len = v.hypot();
    if len <= 1e-9 {
        Vec2::new(1.0, 0.0)
    } else {
        v / len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tie_in_emits_four_micro_stitches_above_physical_min() {
        let cmds = generate_tie_in(
            Point::new(5.0, 5.0),
            Vec2::new(1.0, 0.0),
            TieParams::default(),
        );
        assert_eq!(cmds.len(), 4);

        let mut prev = Point::new(5.0, 5.0);
        for cmd in cmds {
            if let StitchCommand::Stitch(x, y) = cmd {
                let p = Point::new(x, y);
                let dist = prev.distance(p);
                assert!(dist >= ABS_MIN_STITCH_LENGTH_MM);
                assert!(dist <= 1.25);
                prev = p;
            }
        }
        assert!((prev.x - 5.0).abs() < 1e-9 && (prev.y - 5.0).abs() < 1e-9);
    }

    #[test]
    fn all_three_tie_off_methods_stay_within_micro_stitch_bounds() {
        for method in [
            TieMethod::Backtrack,
            TieMethod::Triangle,
            TieMethod::LineLock,
        ] {
            let params = TieParams {
                method,
                ..TieParams::default()
            };
            let cmds = generate_tie_off(Point::new(10.0, 10.0), Vec2::new(0.0, 1.0), params);
            assert!(cmds.len() >= 3);
            let mut prev = Point::new(10.0, 10.0);
            for cmd in cmds {
                if let StitchCommand::Stitch(x, y) = cmd {
                    let p = Point::new(x, y);
                    assert!(prev.distance(p) >= ABS_MIN_STITCH_LENGTH_MM);
                    prev = p;
                }
            }
        }
    }
}
