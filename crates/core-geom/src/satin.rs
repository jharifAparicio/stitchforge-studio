//! Satin (`Plumetís`) column stitch engine with Auto Spacing, thread-weight offset, and Auto Split.

use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

use crate::stitch::{ABS_MIN_STITCH_LENGTH_MM, MAX_SATIN_LENGTH_MM, StitchCommand};

/// Default satin density multiplier (`1.0` = standard).
pub const DEFAULT_SATIN_DENSITY_FACTOR: f64 = 1.0;

/// Default thread weight in Denier (40 wt standard embroidery thread).
pub const DEFAULT_THREAD_DENIER: u16 = 40;

/// Default fractional spacing position from outer rail toward inner rail (`0.33`).
pub const DEFAULT_FRACTIONAL_SPACING: f64 = 0.33;

/// Default internal angle threshold in degrees below which Miter corner optimization triggers.
pub const DEFAULT_MITER_ANGLE_DEG: f64 = 45.0;

/// Default internal angle threshold in degrees below which Cap corner optimization triggers.
pub const DEFAULT_CAP_ANGLE_DEG: f64 = 20.0;

/// Default inner-rail step threshold in millimeters below which Shortening triggers.
pub const DEFAULT_SHORTENING_THRESHOLD_MM: f64 = 0.45;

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
    /// Fractional spacing position `0.0..=1.0` from outer rail (`0.0`) to inner rail (`1.0`).
    pub fractional_spacing: f64,
    /// Enable stitch shortening when the inner rail compresses on curves.
    pub shortening: bool,
    /// Number of staggered shortening levels (`1..=5`).
    pub shortening_count: u8,
    /// Inner-rail step threshold in millimeters below which shortening activates.
    pub shortening_threshold_mm: f64,
    /// Enable Smart Corners (`Miter` and `Cap`) for acute angles.
    pub smart_corners: bool,
    /// Internal angle threshold in degrees for Miter corner splitting (`< 45°`).
    pub miter_angle_deg: f64,
    /// Internal angle threshold in degrees for Cap corner bridging (`< 20°`).
    pub cap_angle_deg: f64,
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
            fractional_spacing: DEFAULT_FRACTIONAL_SPACING,
            shortening: true,
            shortening_count: 3,
            shortening_threshold_mm: DEFAULT_SHORTENING_THRESHOLD_MM,
            smart_corners: true,
            miter_angle_deg: DEFAULT_MITER_ANGLE_DEG,
            cap_angle_deg: DEFAULT_CAP_ANGLE_DEG,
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
    let frac = params.fractional_spacing.clamp(0.0, 1.0);
    let mut corners = if params.smart_corners {
        detect_smart_corners(
            &poly_a,
            &arc_a,
            &poly_b,
            &arc_b,
            params.miter_angle_deg,
            params.cap_angle_deg,
        )
    } else {
        Vec::new()
    };

    let mut row_idx = 0_usize;
    let mut last_pt: Option<Point> = None;
    let mut prev_pa: Option<Point> = None;
    let mut prev_pb: Option<Point> = None;

    for seg in anchors.windows(2) {
        let (ua0, ub0) = seg[0];
        let (ua1, ub1) = seg[1];
        let mut s = 0.0_f64;

        let seg_len_a = (ua1 - ua0) * total_a;
        let seg_len_b = (ub1 - ub0) * total_b;
        let outer_len = seg_len_a.max(seg_len_b);
        let inner_len = seg_len_a.min(seg_len_b);
        let seg_ref_len = outer_len * (1.0 - frac) + inner_len * frac;
        if seg_ref_len <= 1e-6 {
            continue;
        }

        while s < 1.0 - 1e-6 {
            let ua = ua0 + s * (ua1 - ua0);
            let ub = ub0 + s * (ub1 - ub0);
            let mut pa = sample_rail_at(&poly_a, &arc_a, ua);
            let pb = sample_rail_at(&poly_b, &arc_b, ub);
            let width = pa.distance(pb);

            let spacing = if params.auto_spacing {
                auto_spacing_mm(width, params.density_factor, params.thread_denier)
            } else {
                params.fixed_spacing_mm.max(0.20)
            };

            let ds = (spacing / seg_ref_len).max(1e-4);
            let half_ds = 0.5 * ds;
            let s_b = (s + half_ds).min(1.0);
            let ub_step = ub0 + s_b * (ub1 - ub0);
            let mut pb_step = sample_rail_at(&poly_b, &arc_b, ub_step);

            // Smart Corners (Miter / Cap) adjustment near acute vertices.
            if let Some(corner) = active_corner_mut(&mut corners, ua, ub) {
                match corner.kind {
                    SmartCornerKind::Miter => {
                        if corner.inner_is_a {
                            pa = pa.lerp(corner.bisector_mid, 0.55);
                        } else {
                            pb_step = pb_step.lerp(corner.bisector_mid, 0.55);
                        }
                        if !row_idx.is_multiple_of(2) {
                            row_idx += 1;
                            s += ds;
                            continue;
                        }
                    }
                    SmartCornerKind::Cap => {
                        if !corner.cap_emitted {
                            emit_satin_stroke(
                                &mut commands,
                                &mut last_pt,
                                corner.bisector_mid,
                                params.auto_split,
                                max_split_len,
                                row_idx,
                            );
                            corner.cap_emitted = true;
                        }
                        row_idx += 1;
                        s += ds * 1.5;
                        continue;
                    }
                }
            }

            // Shortening on compressed inner rail.
            if params.shortening
                && let (Some(ppa), Some(ppb)) = (prev_pa, prev_pb)
            {
                let step_a = ppa.distance(pa);
                let step_b = ppb.distance(pb_step);
                let inner_step = step_a.min(step_b);
                if inner_step < params.shortening_threshold_mm {
                    let retract = shortening_retraction(row_idx, params.shortening_count);
                    if retract > 0.0 {
                        if step_a <= step_b {
                            pa = pa.lerp(pb, retract);
                        } else {
                            pb_step = pb_step.lerp(pa, retract);
                        }
                    }
                }
            }

            prev_pa = Some(pa);
            prev_pb = Some(pb_step);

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SmartCornerKind {
    Miter,
    Cap,
}

#[derive(Debug, Clone, Copy)]
struct SmartCorner {
    u_a: f64,
    u_b: f64,
    half_window: f64,
    kind: SmartCornerKind,
    inner_is_a: bool,
    bisector_mid: Point,
    cap_emitted: bool,
}

fn shortening_retraction(row_idx: usize, count: u8) -> f64 {
    let levels = count.clamp(1, 5) as usize;
    let slot = row_idx % (levels + 1);
    if slot == 0 {
        return 0.0;
    }
    let t = slot as f64 / levels as f64;
    // Staggered retraction between 0.25 and 0.55 of column width.
    0.25 + 0.30 * (1.0 - (t - 0.5).abs() * 2.0)
}

fn detect_smart_corners(
    poly_a: &[Point],
    arc_a: &[f64],
    poly_b: &[Point],
    arc_b: &[f64],
    miter_deg: f64,
    cap_deg: f64,
) -> Vec<SmartCorner> {
    let total_a = arc_a.last().copied().unwrap_or(0.0);
    let total_b = arc_b.last().copied().unwrap_or(0.0);
    if total_a <= 1e-6 || total_b <= 1e-6 {
        return Vec::new();
    }

    let mut corners = Vec::new();
    collect_rail_corners(
        poly_a,
        arc_a,
        total_a,
        poly_b,
        arc_b,
        true,
        miter_deg,
        cap_deg,
        &mut corners,
    );
    collect_rail_corners(
        poly_b,
        arc_b,
        total_b,
        poly_a,
        arc_a,
        false,
        miter_deg,
        cap_deg,
        &mut corners,
    );
    corners
}

#[allow(clippy::too_many_arguments)]
fn collect_rail_corners(
    rail: &[Point],
    arc: &[f64],
    total: f64,
    other_rail: &[Point],
    other_arc: &[f64],
    rail_is_a: bool,
    miter_deg: f64,
    cap_deg: f64,
    out: &mut Vec<SmartCorner>,
) {
    if rail.len() < 3 {
        return;
    }

    for i in 1..rail.len() - 1 {
        let v_in = rail[i - 1] - rail[i];
        let v_out = rail[i + 1] - rail[i];
        let len_in = v_in.hypot();
        let len_out = v_out.hypot();
        if len_in <= 1e-6 || len_out <= 1e-6 {
            continue;
        }

        let cos_theta = (v_in.dot(v_out) / (len_in * len_out)).clamp(-1.0, 1.0);
        let internal_deg = cos_theta.acos().to_degrees();

        let kind = if internal_deg < cap_deg {
            Some(SmartCornerKind::Cap)
        } else if internal_deg < miter_deg {
            Some(SmartCornerKind::Miter)
        } else {
            None
        };

        if let Some(kind) = kind {
            let u_self = (arc[i] / total).clamp(0.0, 1.0);
            let other_pt = sample_rail_at(other_rail, other_arc, u_self);
            let bisector_mid = rail[i].midpoint(other_pt);
            let (u_a, u_b) = (u_self, u_self);

            out.push(SmartCorner {
                u_a,
                u_b,
                half_window: 0.08,
                kind,
                inner_is_a: rail_is_a,
                bisector_mid,
                cap_emitted: false,
            });
        }
    }
}

fn active_corner_mut(corners: &mut [SmartCorner], ua: f64, ub: f64) -> Option<&mut SmartCorner> {
    corners.iter_mut().find(|c| {
        if c.inner_is_a {
            (ua - c.u_a).abs() <= c.half_window
        } else {
            (ub - c.u_b).abs() <= c.half_window
        }
    })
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

    #[test]
    fn sharp_30_degree_corner_reduces_inner_penetrations_by_at_least_30_percent() {
        // 4 mm wide satin column bending sharply at a 30-degree acute angle.
        let mut rail_a = BezPath::new();
        rail_a.move_to((0.0, 0.0));
        rail_a.line_to((12.0, 0.0));
        rail_a.line_to((2.0, 5.77)); // ~30 deg return leg

        let mut rail_b = BezPath::new();
        rail_b.move_to((0.0, -4.0));
        rail_b.line_to((19.0, -4.0));
        rail_b.line_to((4.0, 9.23));

        let col = SatinColumn {
            rail_a,
            rail_b,
            rungs: Vec::new(),
        };

        let unoptimized = generate_satin(
            &col,
            SatinParams {
                shortening: false,
                smart_corners: false,
                fractional_spacing: 0.5,
                ..SatinParams::default()
            },
        );
        let optimized = generate_satin(&col, SatinParams::default());

        // Count needle penetrations clustered near the inner corner vertex (12.0, 0.0) within 2.5 mm.
        let count_inner = |cmds: &[StitchCommand]| -> usize {
            cmds.iter()
                .filter(|&&c| match c {
                    StitchCommand::Stitch(x, y) => (x - 12.0).hypot(y - 0.0) <= 2.5,
                    _ => false,
                })
                .count()
        };

        let raw_inner = count_inner(&unoptimized);
        let opt_inner = count_inner(&optimized);
        assert!(raw_inner >= 6, "expected inner cluster, got {raw_inner}");
        assert!(
            opt_inner as f64 <= raw_inner as f64 * 0.70,
            "expected >=30% reduction in inner penetrations: raw={raw_inner}, opt={opt_inner}"
        );
    }
}
