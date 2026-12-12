//! Run stitch engine (`Single`, `Triple`, and `Sculpture`) with adaptive Bézier chord-gap control.

use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, StitchCommand};

/// Default adaptive Bézier flattening / chord-gap tolerance in millimeters.
pub const DEFAULT_CHORD_GAP_MM: f64 = 0.05;

/// Default minimum run stitch length in millimeters.
pub const DEFAULT_RUN_MIN_LENGTH_MM: f64 = 0.80;

/// Default nominal (maximum) run stitch length in millimeters.
pub const DEFAULT_RUN_NOMINAL_LENGTH_MM: f64 = 2.50;

/// Variant of run stitch generation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum RunVariant {
    /// Single forward pass along the path.
    #[default]
    Single,
    /// Three passes per segment (`+1, -1, +1`) for bold outlines.
    Triple,
    /// Alternating blocks `A` and `B` with independent lengths and repetition counts.
    Sculpture {
        block_a_length_mm: f64,
        block_a_reps: u8,
        block_b_length_mm: f64,
        block_b_reps: u8,
    },
}

/// Parameters controlling run stitch generation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RunParams {
    pub variant: RunVariant,
    /// Maximum chord-gap deviation in millimeters when flattening curves.
    pub chord_gap_mm: f64,
    /// Minimum stitch length in millimeters (clamped at [`ABS_MIN_STITCH_LENGTH_MM`]).
    pub min_length_mm: f64,
    /// Nominal / maximum stitch length in millimeters.
    pub nominal_length_mm: f64,
}

impl Default for RunParams {
    fn default() -> Self {
        Self {
            variant: RunVariant::Single,
            chord_gap_mm: DEFAULT_CHORD_GAP_MM,
            min_length_mm: DEFAULT_RUN_MIN_LENGTH_MM,
            nominal_length_mm: DEFAULT_RUN_NOMINAL_LENGTH_MM,
        }
    }
}

/// Generates [`StitchCommand`]s for a [`BezPath`] using the specified [`RunParams`].
#[must_use]
pub fn generate_run(path: &BezPath, params: RunParams) -> Vec<StitchCommand> {
    let min_len = params.min_length_mm.max(ABS_MIN_STITCH_LENGTH_MM);
    let nominal_len = params.nominal_length_mm.max(min_len);
    let chord_gap = params.chord_gap_mm.max(0.01);

    let subpaths = extract_flattened_subpaths(path, chord_gap * 0.25);
    let mut commands = Vec::new();

    for (idx, poly) in subpaths.iter().enumerate() {
        if poly.len() < 2 {
            continue;
        }

        let sampled = match params.variant {
            RunVariant::Single | RunVariant::Triple => {
                sample_polyline_uniform(poly, min_len, nominal_len, chord_gap)
            }
            RunVariant::Sculpture {
                block_a_length_mm,
                block_b_length_mm,
                ..
            } => sample_polyline_sculpture(
                poly,
                min_len,
                block_a_length_mm.max(min_len),
                block_b_length_mm.max(min_len),
                chord_gap,
            ),
        };

        if sampled.len() < 2 {
            continue;
        }

        let start = sampled[0];
        if idx > 0 || start.x != 0.0 || start.y != 0.0 {
            commands.push(StitchCommand::Jump(start.x, start.y));
        }

        emit_variant_stitches(&mut commands, &sampled, params.variant);
    }

    commands
}

fn emit_variant_stitches(commands: &mut Vec<StitchCommand>, pts: &[Point], variant: RunVariant) {
    match variant {
        RunVariant::Single => {
            for &p in &pts[1..] {
                commands.push(StitchCommand::Stitch(p.x, p.y));
            }
        }
        RunVariant::Triple => {
            for pair in pts.windows(2) {
                let a = pair[0];
                let b = pair[1];
                commands.push(StitchCommand::Stitch(b.x, b.y));
                commands.push(StitchCommand::Stitch(a.x, a.y));
                commands.push(StitchCommand::Stitch(b.x, b.y));
            }
        }
        RunVariant::Sculpture {
            block_a_reps,
            block_b_reps,
            ..
        } => {
            for (i, pair) in pts.windows(2).enumerate() {
                let a = pair[0];
                let b = pair[1];
                let reps = if i.is_multiple_of(2) {
                    block_a_reps
                } else {
                    block_b_reps
                };
                let odd_reps = make_odd_reps(reps);
                for step in 0..odd_reps {
                    let target = if step.is_multiple_of(2) { b } else { a };
                    commands.push(StitchCommand::Stitch(target.x, target.y));
                }
            }
        }
    }
}

fn make_odd_reps(reps: u8) -> u8 {
    let r = reps.max(1);
    if r.is_multiple_of(2) {
        r.saturating_add(1)
    } else {
        r
    }
}

fn extract_flattened_subpaths(path: &BezPath, tolerance: f64) -> Vec<Vec<Point>> {
    let mut subpaths = Vec::new();
    let mut current_elements: Vec<PathEl> = Vec::new();

    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => {
                if !current_elements.is_empty() {
                    subpaths.push(flatten_single_subpath(&current_elements, tolerance));
                    current_elements.clear();
                }
                current_elements.push(*el);
            }
            _ => current_elements.push(*el),
        }
    }

    if !current_elements.is_empty() {
        subpaths.push(flatten_single_subpath(&current_elements, tolerance));
    }

    subpaths
}

fn flatten_single_subpath(elements: &[PathEl], tolerance: f64) -> Vec<Point> {
    let mut pts = Vec::new();
    kurbo::flatten(elements.iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => pts.push(p),
        PathEl::LineTo(p) => {
            if pts.last().is_none_or(|&last| last.distance(p) > 1e-9) {
                pts.push(p);
            }
        }
        PathEl::ClosePath => {
            if let (Some(&first), Some(&last)) = (pts.first(), pts.last())
                && first.distance(last) > 1e-9
            {
                pts.push(first);
            }
        }
        PathEl::QuadTo(_, _) | PathEl::CurveTo(_, _, _) => {}
    });
    pts
}

fn sample_polyline_uniform(
    poly: &[Point],
    min_len: f64,
    nominal_len: f64,
    chord_gap: f64,
) -> Vec<Point> {
    sample_polyline_with_targets(poly, min_len, |_| nominal_len, chord_gap)
}

fn sample_polyline_sculpture(
    poly: &[Point],
    min_len: f64,
    len_a: f64,
    len_b: f64,
    chord_gap: f64,
) -> Vec<Point> {
    sample_polyline_with_targets(
        poly,
        min_len,
        |idx| if idx.is_multiple_of(2) { len_a } else { len_b },
        chord_gap,
    )
}

fn sample_polyline_with_targets<F>(
    poly: &[Point],
    min_len: f64,
    target_for_segment: F,
    chord_gap: f64,
) -> Vec<Point>
where
    F: Fn(usize) -> f64,
{
    let mut out = vec![poly[0]];
    let mut anchor = poly[0];
    let mut intermediate: Vec<Point> = Vec::new();
    let mut seg_idx = 0_usize;

    for i in 1..poly.len() {
        let p = poly[i];
        let mut cursor = poly[i - 1];
        let seg_vec = p - cursor;
        let seg_len = seg_vec.hypot();
        if seg_len <= 1e-9 {
            continue;
        }

        // Subdivide long straight segments into nominal steps.
        let mut target_len = target_for_segment(seg_idx).max(min_len);
        let sub_step = (target_len * 0.5).max(min_len * 0.5);
        let n_sub = (seg_len / sub_step).ceil().max(1.0) as usize;

        for s in 1..=n_sub {
            let t = s as f64 / n_sub as f64;
            let cand = cursor + seg_vec * t;
            let dist = anchor.distance(cand);
            intermediate.push(cand);

            let max_dev = max_chord_deviation(anchor, cand, &intermediate);
            let chord_exceeded = max_dev > chord_gap && dist >= min_len;

            if dist >= target_len || chord_exceeded {
                out.push(cand);
                anchor = cand;
                intermediate.clear();
                seg_idx += 1;
                target_len = target_for_segment(seg_idx).max(min_len);
            }
        }
        cursor = p;
        let _ = cursor;
    }

    if let Some(&end_pt) = poly.last() {
        let rem = anchor.distance(end_pt);
        if rem >= min_len {
            out.push(end_pt);
        } else if rem > 1e-6 && out.len() >= 2 {
            // Merge short remainder into the previous vertex if it keeps length >= min_len.
            let prev_prev = out[out.len() - 2];
            if prev_prev.distance(end_pt) >= min_len
                && let Some(last) = out.last_mut()
            {
                *last = end_pt;
            }
        }
    }

    out
}

fn max_chord_deviation(a: Point, b: Point, pts: &[Point]) -> f64 {
    let ab = b - a;
    let ab_len = ab.hypot();
    if ab_len <= 1e-9 {
        return 0.0;
    }

    let mut max_dev = 0.0_f64;
    for &p in pts {
        let ap = p - a;
        let cross = (ab.x * ap.y - ab.y * ap.x).abs();
        let dev = cross / ab_len;
        max_dev = max_dev.max(dev);
    }
    max_dev
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Circle, Shape};

    #[test]
    fn closed_circle_radius_2mm_maintains_smoothness_without_short_stitches() {
        let circle = Circle::new((10.0, 10.0), 2.0);
        let path = circle.to_path(0.01);
        let cmds = generate_run(&path, RunParams::default());

        let mut cur = None;
        let mut stitch_count = 0_usize;

        for cmd in &cmds {
            match *cmd {
                StitchCommand::Jump(x, y) => {
                    cur = Some((x, y));
                }
                StitchCommand::Stitch(x, y) => {
                    stitch_count += 1;
                    if let Some((px, py)) = cur {
                        let dist = (x - px).hypot(y - py);
                        assert!(
                            dist >= DEFAULT_RUN_MIN_LENGTH_MM - 1e-6,
                            "stitch length {dist} < {DEFAULT_RUN_MIN_LENGTH_MM}"
                        );
                        assert!(
                            dist <= DEFAULT_RUN_NOMINAL_LENGTH_MM + 0.05,
                            "stitch length {dist} > nominal"
                        );
                    }
                    cur = Some((x, y));
                }
                _ => {}
            }
        }

        // Circumference of R=2mm is ~12.57 mm -> expect at least 5 stitches for smooth circle.
        assert!(
            stitch_count >= 5,
            "expected smooth circle, got {stitch_count} stitches"
        );
    }

    #[test]
    fn triple_run_emits_three_passes_per_segment() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((4.0, 0.0));

        let params = RunParams {
            variant: RunVariant::Triple,
            nominal_length_mm: 2.0,
            ..RunParams::default()
        };

        let cmds = generate_run(&path, params);
        // 4.0 mm with nominal 2.0 mm -> 2 segments (0->2, 2->4), 3 stitches each = 6 stitches.
        assert_eq!(cmds.len(), 6);
        assert_eq!(
            cmds,
            vec![
                StitchCommand::Stitch(2.0, 0.0),
                StitchCommand::Stitch(0.0, 0.0),
                StitchCommand::Stitch(2.0, 0.0),
                StitchCommand::Stitch(4.0, 0.0),
                StitchCommand::Stitch(2.0, 0.0),
                StitchCommand::Stitch(4.0, 0.0),
            ]
        );
    }

    #[test]
    fn sculpture_run_alternates_block_lengths_and_reps() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((6.0, 0.0));

        let params = RunParams {
            variant: RunVariant::Sculpture {
                block_a_length_mm: 2.0,
                block_a_reps: 1,
                block_b_length_mm: 2.0,
                block_b_reps: 3,
            },
            nominal_length_mm: 2.0,
            ..RunParams::default()
        };

        let cmds = generate_run(&path, params);
        // 3 segments of 2.0 mm:
        // seg 0 (block A, 1 rep): -> 2.0
        // seg 1 (block B, 3 reps): -> 4.0 -> 2.0 -> 4.0
        // seg 2 (block A, 1 rep): -> 6.0
        assert_eq!(
            cmds,
            vec![
                StitchCommand::Stitch(2.0, 0.0),
                StitchCommand::Stitch(4.0, 0.0),
                StitchCommand::Stitch(2.0, 0.0),
                StitchCommand::Stitch(4.0, 0.0),
                StitchCommand::Stitch(6.0, 0.0),
            ]
        );
    }
}
