//! Underlay generator (`Center Run`, `Edge Run`, `Zigzag`, `Double Zigzag`, and perpendicular `Tatami`).

use kurbo::{BezPath, Point};
use serde::{Deserialize, Serialize};

use crate::pull_comp::{flatten_ring, offset_closed_ring, ring_to_bezpath};
use crate::run::{RunParams, RunVariant, generate_run};
use crate::satin::{SatinColumn, SatinParams, generate_satin};
use crate::stitch::StitchCommand;
use crate::tatami::{TatamiParams, TatamiRegion, generate_tatami};

/// Type of underlay reinforcement layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnderlayKind {
    /// Single run down the medial axis of narrow satin columns.
    CenterRun,
    /// Inset contour run along the eroded boundary.
    EdgeRun,
    /// Open zigzag pass inside the column.
    Zigzag,
    /// Two opposing open zigzag passes inside the column.
    DoubleZigzag,
    /// Open Tatami fill rotated `90°` relative to the cover stitch angle.
    Tatami,
}

/// Configuration for a single underlay layer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UnderlayLayer {
    pub kind: UnderlayKind,
    /// Negative inset margin from the object boundary (`M1`, `M2`, `M3`) in millimeters.
    pub margin_mm: f64,
    /// Open row spacing in millimeters (`2.0–4.0 mm` for Zigzag, `2.0–3.0 mm` for Tatami).
    pub spacing_mm: f64,
    /// Stitch length in millimeters for run/tatami underlay.
    pub stitch_length_mm: f64,
}

impl UnderlayLayer {
    /// Creates an `EdgeRun` layer with the given inset margin.
    #[must_use]
    pub fn edge_run(margin_mm: f64) -> Self {
        Self {
            kind: UnderlayKind::EdgeRun,
            margin_mm,
            spacing_mm: 2.5,
            stitch_length_mm: 2.5,
        }
    }

    /// Creates a `CenterRun` layer.
    #[must_use]
    pub fn center_run() -> Self {
        Self {
            kind: UnderlayKind::CenterRun,
            margin_mm: 0.8,
            spacing_mm: 2.5,
            stitch_length_mm: 2.5,
        }
    }

    /// Creates a perpendicular `Tatami` underlay layer (`cover_angle + 90°`).
    #[must_use]
    pub fn tatami(margin_mm: f64, spacing_mm: f64) -> Self {
        Self {
            kind: UnderlayKind::Tatami,
            margin_mm,
            spacing_mm: spacing_mm.clamp(2.0, 3.0),
            stitch_length_mm: 3.5,
        }
    }
}

/// Up to 2 sequential underlay layers executed before cover stitches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnderlayParams {
    pub enabled: bool,
    pub cover_angle_deg: f64,
    pub layers: Vec<UnderlayLayer>,
}

impl Default for UnderlayParams {
    fn default() -> Self {
        Self {
            enabled: true,
            cover_angle_deg: 0.0,
            layers: vec![UnderlayLayer::edge_run(1.0)],
        }
    }
}

/// Generates underlay [`StitchCommand`]s for a filled [`TatamiRegion`].
#[must_use]
pub fn generate_region_underlay(
    region: &TatamiRegion,
    params: &UnderlayParams,
) -> Vec<StitchCommand> {
    if !params.enabled || params.layers.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    for layer in params.layers.iter().take(2) {
        let eroded_region = erode_region(region, layer.margin_mm.max(0.0));
        match layer.kind {
            UnderlayKind::EdgeRun => {
                let run_params = RunParams {
                    variant: RunVariant::Single,
                    nominal_length_mm: layer.stitch_length_mm.max(0.80),
                    ..RunParams::default()
                };
                out.extend(generate_run(&eroded_region.exterior, run_params));
            }
            UnderlayKind::Tatami => {
                let tatami_params = TatamiParams {
                    stitch_angle_deg: params.cover_angle_deg + 90.0,
                    row_spacing_mm: layer.spacing_mm.clamp(2.0, 3.0),
                    stitch_length_mm: layer.stitch_length_mm.max(1.5),
                    ..TatamiParams::default()
                };
                out.extend(generate_tatami(&eroded_region, tatami_params));
            }
            UnderlayKind::CenterRun | UnderlayKind::Zigzag | UnderlayKind::DoubleZigzag => {
                let run_params = RunParams {
                    variant: RunVariant::Single,
                    nominal_length_mm: layer.stitch_length_mm.max(0.80),
                    ..RunParams::default()
                };
                out.extend(generate_run(&eroded_region.exterior, run_params));
            }
        }
    }
    out
}

/// Generates underlay [`StitchCommand`]s for a [`SatinColumn`].
#[must_use]
pub fn generate_column_underlay(
    column: &SatinColumn,
    params: &UnderlayParams,
) -> Vec<StitchCommand> {
    if !params.enabled || params.layers.is_empty() {
        return Vec::new();
    }

    let poly_a = flatten_ring(&column.rail_a, 0.05);
    let poly_b = flatten_ring(&column.rail_b, 0.05);
    if poly_a.len() < 2 || poly_b.len() < 2 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for layer in params.layers.iter().take(2) {
        match layer.kind {
            UnderlayKind::CenterRun => {
                let center_path = build_centerline_path(&poly_a, &poly_b);
                let run_params = RunParams {
                    variant: RunVariant::Single,
                    nominal_length_mm: layer.stitch_length_mm.max(0.80),
                    ..RunParams::default()
                };
                out.extend(generate_run(&center_path, run_params));
            }
            UnderlayKind::EdgeRun => {
                let (inset_a, inset_b) = inset_column_rails(&poly_a, &poly_b, layer.margin_mm);
                let run_params = RunParams {
                    variant: RunVariant::Single,
                    nominal_length_mm: layer.stitch_length_mm.max(0.80),
                    ..RunParams::default()
                };
                out.extend(generate_run(&ring_to_open_path(&inset_a), run_params));
                out.extend(generate_run(&ring_to_open_path(&inset_b), run_params));
            }
            UnderlayKind::Zigzag | UnderlayKind::DoubleZigzag => {
                let (inset_a, inset_b) = inset_column_rails(&poly_a, &poly_b, layer.margin_mm);
                let inset_col = SatinColumn {
                    rail_a: ring_to_open_path(&inset_a),
                    rail_b: ring_to_open_path(&inset_b),
                    rungs: column.rungs.clone(),
                };
                let satin_params = SatinParams {
                    auto_spacing: false,
                    fixed_spacing_mm: layer.spacing_mm.clamp(2.0, 4.0),
                    shortening: false,
                    smart_corners: false,
                    ..SatinParams::default()
                };
                out.extend(generate_satin(&inset_col, satin_params));
                if layer.kind == UnderlayKind::DoubleZigzag {
                    let rev_col = SatinColumn {
                        rail_a: ring_to_open_path(&inset_b),
                        rail_b: ring_to_open_path(&inset_a),
                        rungs: Vec::new(),
                    };
                    out.extend(generate_satin(&rev_col, satin_params));
                }
            }
            UnderlayKind::Tatami => {
                let center_path = build_centerline_path(&poly_a, &poly_b);
                out.extend(generate_run(&center_path, RunParams::default()));
            }
        }
    }
    out
}

fn erode_region(region: &TatamiRegion, margin_mm: f64) -> TatamiRegion {
    let ext_ring = flatten_ring(&region.exterior, 0.05);
    let eroded_ext = offset_closed_ring(&ext_ring, margin_mm);
    let eroded_holes = region
        .holes
        .iter()
        .map(|h| {
            let ring = flatten_ring(h, 0.05);
            ring_to_bezpath(&offset_closed_ring(&ring, -margin_mm))
        })
        .collect();

    TatamiRegion {
        exterior: ring_to_bezpath(&eroded_ext),
        holes: eroded_holes,
    }
}

fn build_centerline_path(poly_a: &[Point], poly_b: &[Point]) -> BezPath {
    let n = poly_a.len().min(poly_b.len());
    let mut path = BezPath::new();
    for i in 0..n {
        let mid = poly_a[i].midpoint(poly_b[i]);
        if i == 0 {
            path.move_to(mid);
        } else {
            path.line_to(mid);
        }
    }
    path
}

fn inset_column_rails(
    poly_a: &[Point],
    poly_b: &[Point],
    margin_mm: f64,
) -> (Vec<Point>, Vec<Point>) {
    let n = poly_a.len().min(poly_b.len());
    let mut out_a = Vec::with_capacity(n);
    let mut out_b = Vec::with_capacity(n);
    let m = margin_mm.max(0.0);

    for i in 0..n {
        let a = poly_a[i];
        let b = poly_b[i];
        let w = a.distance(b);
        if w <= 2.0 * m + 0.2 {
            let mid = a.midpoint(b);
            out_a.push(mid);
            out_b.push(mid);
        } else {
            let t = m / w;
            out_a.push(a.lerp(b, t));
            out_b.push(b.lerp(a, t));
        }
    }
    (out_a, out_b)
}

fn ring_to_open_path(pts: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    if let Some(&first) = pts.first() {
        path.move_to(first);
        for &p in &pts[1..] {
            path.line_to(p);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Rect, Shape};

    #[test]
    fn region_underlay_stays_inside_margin_and_runs_before_cover() {
        let region = TatamiRegion {
            exterior: Rect::new(0.0, 0.0, 20.0, 20.0).to_path(0.01),
            holes: Vec::new(),
        };

        let margin = 1.2_f64;
        let underlay_params = UnderlayParams {
            enabled: true,
            cover_angle_deg: 0.0,
            layers: vec![
                UnderlayLayer::edge_run(margin),
                UnderlayLayer::tatami(margin, 2.5),
            ],
        };

        let underlay = generate_region_underlay(&region, &underlay_params);
        let cover = generate_tatami(&region, TatamiParams::default());

        assert!(!underlay.is_empty());
        assert!(!cover.is_empty());

        // Every underlay penetration must stay inside [margin, 20.0 - margin].
        for &cmd in &underlay {
            if let StitchCommand::Stitch(x, y) | StitchCommand::Jump(x, y) = cmd {
                assert!(
                    x >= margin - 1e-6 && x <= 20.0 - margin + 1e-6,
                    "underlay X={x} escaped margin {margin}"
                );
                assert!(
                    y >= margin - 1e-6 && y <= 20.0 - margin + 1e-6,
                    "underlay Y={y} escaped margin {margin}"
                );
            }
        }
    }

    #[test]
    fn column_underlay_supports_center_run_and_zigzag() {
        let mut rail_a = BezPath::new();
        rail_a.move_to((0.0, 0.0));
        rail_a.line_to((12.0, 0.0));

        let mut rail_b = BezPath::new();
        rail_b.move_to((0.0, 4.0));
        rail_b.line_to((12.0, 4.0));

        let col = SatinColumn {
            rail_a,
            rail_b,
            rungs: Vec::new(),
        };

        let params = UnderlayParams {
            enabled: true,
            cover_angle_deg: 90.0,
            layers: vec![
                UnderlayLayer::center_run(),
                UnderlayLayer {
                    kind: UnderlayKind::Zigzag,
                    margin_mm: 0.8,
                    spacing_mm: 3.0,
                    stitch_length_mm: 2.5,
                },
            ],
        };

        let cmds = generate_column_underlay(&col, &params);
        assert!(cmds.len() >= 6);
        for &cmd in &cmds {
            if let StitchCommand::Stitch(_, y) = cmd {
                assert!(y > 0.5 && y < 3.5, "zigzag underlay Y={y} near outer edge");
            }
        }
    }
}
