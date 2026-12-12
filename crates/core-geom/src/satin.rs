//! Satin (`Plumetís`) column stitch engine with Auto Spacing, thread-weight offset, and Auto Split.

use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, MAX_SATIN_LENGTH_MM, StitchCommand};

/// Default satin density multiplier (`1.0` = standard).
pub const DEFAULT_SATIN_DENSITY_FACTOR: f64 = 1.0;

/// Default thread weight in Denier (40 wt standard embroidery thread).
pub const DEFAULT_THREAD_DENIER: u16 = 40;

/// Standard Auto Spacing lookup table: `(column_width_mm, spacing_mm)`.
const AUTO_SPACING_TABLE: [(f64, f64); 5] = [
    (0.10, 0.54),
    (1.00, 0.48),
    (3.00, 0.40),
    (5.00, 0.37),
    (8.00, 0.34),
];

/// Thread thickness spacing offset table: `(denier, offset_mm)` relative to 40-denier baseline.
const THREAD_DENIER_OFFSET_TABLE: [(f64, f64); 5] = [
    (30.0, 0.08),
    (40.0, 0.00),
    (50.0, -0.03),
    (75.0, -0.07),
    (100.0, -0.10),
];

/// Input geometry for a satin column defined by two rails and optional direction rungs.
#[derive(Debug, Clone)]
pub struct SatinColumn {
    /// First side rail of the satin column.
    pub rail_a: BezPath,
    /// Opposite side rail of the satin column.
    pub rail_b: BezPath,
    /// Optional stitch-direction lines `(point_on_a, point_on_b)` synchronizing rail correspondence.
    pub rungs: Vec<(Point, Point)>,
}

/// Parameters controlling satin column stitch generation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SatinParams {
    /// Multiplier applied to the Auto Spacing table (`< 1.0` = denser, `> 1.0` = sparser).
    pub density_factor: f64,
    /// Thread weight in Denier (clamped to `30..=100`, baseline `40`).
    pub thread_denier: u16,
    /// Enable automatic width-dependent spacing via [`auto_spacing_mm`].
    pub auto_spacing: bool,
    /// Fixed spacing in millimeters used when `auto_spacing` is `false`.
    pub fixed_spacing_mm: f64,
    /// Enable Auto Split for stitches exceeding `max_stitch_length_mm`.
    pub auto_split: bool,
    /// Maximum stitch length in millimeters before Auto Split triggers (default `7.00 mm`).
    pub max_stitch_length_mm: f64,
    /// Curve flattening tolerance in millimeters.
    pub chord_gap_mm: f64,
}

impl Default for SatinParams {
    fn default() -> Self {
        Self {
            density_factor: DEFAULT_SATIN_DENSITY_FACTOR,
            thread_denier: DEFAULT_THREAD_DENIER,
            auto_spacing: true,
            fixed_spacing_mm: 0.40,
            auto_split: true,
            max_stitch_length_mm: MAX_SATIN_LENGTH_MM,
            chord_gap_mm: 0.05,
        }
    }
}

/// Computes satin row spacing in millimeters for a given instantaneous `width_mm`
/// using piecewise linear interpolation on the Auto Spacing table, `density_factor`,
/// and `thread_denier` offset (Denier 30–100).
#[must_use]
pub fn auto_spacing_mm(width_mm: f64, density_factor: f64, thread_denier: u16) -> f64 {
    let base = interpolate_table(&AUTO_SPACING_TABLE, width_mm);
    let denier = f64::from(thread_denier.clamp(30, 100));
    let thread_offset = interpolate_table(&THREAD_DENIER_OFFSET_TABLE, denier);
    (base * density_factor.max(0.2) + thread_offset).max(0.20)
}

fn interpolate_table(table: &[(f64, f64)], x: f64) -> f64 {
    if x <= table[0].0 {
        return table[0].1;
    }
    for pair in table.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if x <= x1 {
            let t = (x - x0) / (x1 - x0);
            return y0 + t * (y1 - y0);
        }
    }
    table[table.len() - 1].1
}

/// Generates [`StitchCommand`]s for a [`SatinColumn`] using the specified [`SatinParams`].
#[must_use]
pub fn generate_satin(column: &SatinColumn, params: SatinParams) -> Vec<StitchCommand> {
    let tol = params.chord_gap_mm.max(0.01);
    let poly_a = flatten_rail(&column.rail_a, tol);
    let poly_b = flatten_rail(&column.rail_b, tol);

    if poly_a.len() < 2 || poly_b.len() < 2 {
        return Vec::new();
    }

    let arc_a = cumulative_arc_lengths(&poly_a);
    let arc_b = cumulative_arc_lengths(&poly_b);
    let total_a = arc_a.last().copied().unwrap_or(0.0);
    let total_b = arc_b.last().copied().unwrap_or(0.0);
    if total_a <= 1e-6 || total_b <= 1e-6 {
        return Vec::new();
    }

    let anchors = build_rung_anchors(&poly_a, &arc_a, &poly_b, &arc_b, &column.rungs);
    let mut commands = Vec::new();

    let start_a = poly_a[0];
    if start_a.x != 0.0 || start_a.y != 0.0 {
        commands.push(StitchCommand::Jump(start_a.x, start_a.y));
    }

    let max_split_len = params
        .max_stitch_length_mm
        .max(ABS_MIN_STITCH_LENGTH_MM * 2.0);
    let mut row_idx = 0_usize;
    let mut last_pt: Option<Point> = None;

    for seg in anchors.windows(2) {
        let (ua0, ub0) = seg[0];
        let (ua1, ub1) = seg[1];
        let mut s = 0.0_f64;

        let seg_len_a = (ua1 - ua0) * total_a;
        let seg_len_b = (ub1 - ub0) * total_b;
        let seg_center_len = 0.5 * (seg_len_a + seg_len_b);
        if seg_center_len <= 1e-6 {
            continue;
        }

        while s < 1.0 - 1e-6 {
            let ua = ua0 + s * (ua1 - ua0);
            let ub = ub0 + s * (ub1 - ub0);
            let pa = sample_rail_at(&poly_a, &arc_a, ua);
            let pb = sample_rail_at(&poly_b, &arc_b, ub);
            let width = pa.distance(pb);

            let spacing = if params.auto_spacing {
                auto_spacing_mm(width, params.density_factor, params.thread_denier)
            } else {
                params.fixed_spacing_mm.max(0.20)
            };

            let ds = (spacing / seg_center_len).max(1e-4);
            let half_ds = 0.5 * ds;
            let s_b = (s + half_ds).min(1.0);
            let pb_step = sample_rail_at(&poly_b, &arc_b, ub0 + s_b * (ub1 - ub0));

            // Emit A -> B, then B -> next A
            emit_satin_stroke(
                &mut commands,
                &mut last_pt,
                pa,
                params.auto_split,
                max_split_len,
                row_idx,
            );
            emit_satin_stroke(
                &mut commands,
                &mut last_pt,
                pb_step,
                params.auto_split,
                max_split_len,
                row_idx,
            );

            row_idx += 1;
            s += ds;
        }
    }

    // Close final point on rail B
    let end_b = poly_b[poly_b.len() - 1];
    emit_satin_stroke(
        &mut commands,
        &mut last_pt,
        end_b,
        params.auto_split,
        max_split_len,
        row_idx,
    );

    commands
}

fn emit_satin_stroke(
    commands: &mut Vec<StitchCommand>,
    last_pt: &mut Option<Point>,
    target: Point,
    auto_split: bool,
    max_len: f64,
    row_idx: usize,
) {
    let Some(prev) = *last_pt else {
        commands.push(StitchCommand::Stitch(target.x, target.y));
        *last_pt = Some(target);
        return;
    };

    let dist = prev.distance(target);
    if dist < ABS_MIN_STITCH_LENGTH_MM {
        return;
    }

    if !auto_split || dist <= max_len {
        commands.push(StitchCommand::Stitch(target.x, target.y));
        *last_pt = Some(target);
        return;
    }

    // Staggered Auto Split to prevent linear grooves across adjacent rows.
    let n_parts = (dist / max_len).ceil() as usize;
    let stagger_offsets = [-0.14_f64, 0.11, -0.06, 0.16, -0.10, 0.05];
    let shift = stagger_offsets[row_idx % stagger_offsets.len()];

    let mut cur = prev;
    for i in 1..n_parts {
        let base_t = i as f64 / n_parts as f64;
        let min_t = (i as f64 - 0.35) / n_parts as f64;
        let max_t = (i as f64 + 0.35) / n_parts as f64;
        let t = (base_t + shift / n_parts as f64).clamp(min_t, max_t);
        let cand = prev.lerp(target, t);

        if cur.distance(cand) >= ABS_MIN_STITCH_LENGTH_MM
            && cand.distance(target) >= ABS_MIN_STITCH_LENGTH_MM
            && cur.distance(cand) <= max_len
        {
            commands.push(StitchCommand::Stitch(cand.x, cand.y));
            cur = cand;
        }
    }

    // Ensure final segment also respects max_len if clamping shifted a split.
    while cur.distance(target) > max_len {
        let rem = cur.distance(target);
        let t = (max_len * 0.9) / rem;
        let mid = cur.lerp(target, t);
        commands.push(StitchCommand::Stitch(mid.x, mid.y));
        cur = mid;
    }

    if cur.distance(target) >= ABS_MIN_STITCH_LENGTH_MM {
        commands.push(StitchCommand::Stitch(target.x, target.y));
        *last_pt = Some(target);
    }
}

fn flatten_rail(path: &BezPath, tolerance: f64) -> Vec<Point> {
    let mut pts = Vec::new();
    kurbo::flatten(path.elements().iter().copied(), tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            if pts.is_empty() {
                pts.push(p);
            }
        }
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

fn cumulative_arc_lengths(poly: &[Point]) -> Vec<f64> {
    let mut acc = Vec::with_capacity(poly.len());
    acc.push(0.0);
    let mut total = 0.0_f64;
    for pair in poly.windows(2) {
        total += pair[0].distance(pair[1]);
        acc.push(total);
    }
    acc
}

fn sample_rail_at(poly: &[Point], arc: &[f64], u: f64) -> Point {
    let total = arc.last().copied().unwrap_or(0.0);
    if total <= 1e-9 || poly.is_empty() {
        return poly.first().copied().unwrap_or(Point::ZERO);
    }
    let target = u.clamp(0.0, 1.0) * total;
    for i in 1..arc.len() {
        if target <= arc[i] {
            let len = arc[i] - arc[i - 1];
            if len <= 1e-9 {
                return poly[i];
            }
            let t = (target - arc[i - 1]) / len;
            return poly[i - 1].lerp(poly[i], t);
        }
    }
    poly[poly.len() - 1]
}

fn nearest_u_on_rail(poly: &[Point], arc: &[f64], pt: Point) -> f64 {
    let total = arc.last().copied().unwrap_or(0.0);
    if total <= 1e-9 || poly.len() < 2 {
        return 0.0;
    }

    let mut best_dist = f64::INFINITY;
    let mut best_s = 0.0_f64;

    for i in 1..poly.len() {
        let a = poly[i - 1];
        let b = poly[i];
        let ab = b - a;
        let len_sq = ab.hypot2();
        let t = if len_sq <= 1e-12 {
            0.0
        } else {
            ((pt - a).dot(ab) / len_sq).clamp(0.0, 1.0)
        };
        let proj = a + ab * t;
        let dist = proj.distance(pt);
        if dist < best_dist {
            best_dist = dist;
            best_s = arc[i - 1] + t * (arc[i] - arc[i - 1]);
        }
    }

    (best_s / total).clamp(0.0, 1.0)
}

fn build_rung_anchors(
    poly_a: &[Point],
    arc_a: &[f64],
    poly_b: &[Point],
    arc_b: &[f64],
    rungs: &[(Point, Point)],
) -> Vec<(f64, f64)> {
    let mut anchors = Vec::with_capacity(rungs.len() + 2);
    anchors.push((0.0, 0.0));

    for &(pa, pb) in rungs {
        let ua = nearest_u_on_rail(poly_a, arc_a, pa);
        let ub = nearest_u_on_rail(poly_b, arc_b, pb);
        if let Some(&(prev_a, prev_b)) = anchors.last()
            && ua > prev_a + 1e-4
            && ub > prev_b + 1e-4
            && ua < 1.0 - 1e-4
            && ub < 1.0 - 1e-4
        {
            anchors.push((ua, ub));
        }
    }

    anchors.push((1.0, 1.0));
    anchors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_spacing_interpolates_table_and_thread_denier() {
        let narrow = auto_spacing_mm(0.10, 1.0, 40);
        assert!((narrow - 0.54).abs() < 1e-9);

        let mid = auto_spacing_mm(3.00, 1.0, 40);
        assert!((mid - 0.40).abs() < 1e-9);

        let wide = auto_spacing_mm(8.00, 1.0, 40);
        assert!((wide - 0.34).abs() < 1e-9);

        // Thicker 30-denier thread increases spacing; finer 75-denier decreases it.
        let thick = auto_spacing_mm(3.00, 1.0, 30);
        let fine = auto_spacing_mm(3.00, 1.0, 75);
        assert!(thick > mid);
        assert!(fine < mid);
    }

    #[test]
    fn variable_width_column_adjusts_density_and_auto_splits_without_linear_grooves() {
        // Tapered column: X from 0 to 20 mm; width grows from 1.0 mm (at X=0) to 10.0 mm (at X=20).
        let mut rail_a = BezPath::new();
        rail_a.move_to((0.0, 0.0));
        rail_a.line_to((20.0, 0.0));

        let mut rail_b = BezPath::new();
        rail_b.move_to((0.0, 1.0));
        rail_b.line_to((20.0, 10.0));

        let col = SatinColumn {
            rail_a,
            rail_b,
            rungs: Vec::new(),
        };

        let cmds = generate_satin(&col, SatinParams::default());
        assert!(!cmds.is_empty());

        let mut cur: Option<(f64, f64)> = None;
        let mut split_mid_x = Vec::new();
        let mut narrow_stitches = 0_usize;
        let mut wide_stitches = 0_usize;

        for &cmd in &cmds {
            match cmd {
                StitchCommand::Jump(x, y) => {
                    cur = Some((x, y));
                }
                StitchCommand::Stitch(x, y) => {
                    if let Some((px, py)) = cur {
                        let dist = (x - px).hypot(y - py);
                        assert!(
                            dist >= ABS_MIN_STITCH_LENGTH_MM - 1e-6,
                            "stitch {dist} < minimum"
                        );
                        assert!(
                            dist <= MAX_SATIN_LENGTH_MM + 1e-6,
                            "stitch {dist} > 7.00 mm Auto Split limit"
                        );
                    }
                    if x < 5.0 {
                        narrow_stitches += 1;
                    } else if x > 15.0 {
                        wide_stitches += 1;
                    }
                    // Collect interior Auto Split penetrations (away from rail_a y=0 and rail_b y=1+0.45x).
                    let rail_b_y = 1.0 + 0.45 * x;
                    if y > 0.2 && y < rail_b_y - 0.2 {
                        split_mid_x.push(y / rail_b_y);
                    }
                    cur = Some((x, y));
                }
                _ => {}
            }
        }

        // Wide region has smaller spacing (0.34 mm vs 0.48 mm) AND Auto Split penetrations -> more stitches.
        assert!(wide_stitches > narrow_stitches);
        // Verify Auto Split actually triggered and split fractions vary (no single linear groove).
        assert!(split_mid_x.len() >= 4);
        let first_frac = split_mid_x[0];
        assert!(
            split_mid_x.iter().any(|&f| (f - first_frac).abs() > 0.02),
            "Auto Split fractions should stagger to avoid a linear groove"
        );
    }

    #[test]
    fn custom_rungs_synchronize_rails() {
        let mut rail_a = BezPath::new();
        rail_a.move_to((0.0, 0.0));
        rail_a.line_to((10.0, 0.0));

        let mut rail_b = BezPath::new();
        rail_b.move_to((0.0, 3.0));
        rail_b.line_to((10.0, 3.0));

        let col = SatinColumn {
            rail_a,
            rail_b,
            rungs: vec![(Point::new(5.0, 0.0), Point::new(5.0, 3.0))],
        };

        let cmds = generate_satin(&col, SatinParams::default());
        assert!(cmds.len() > 10);
    }
}
