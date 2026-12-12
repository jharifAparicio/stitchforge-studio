//! Parametric native design document (`DesignDocument`, `EmbroideryObject`, and scaling).

use kurbo::{BezPath, PathEl, Point};
use serde::{Deserialize, Serialize};

use crate::fabric::{
    EffectivePhysics, FabricProfile, ObjectOverrides, TemplateDefaults, resolve_effective_physics,
};
use crate::pull_comp::{PullCompParams, apply_pull_compensation};
use crate::run::{RunParams, generate_run};
use crate::satin::{SatinColumn, SatinParams, generate_satin};
use crate::stitch::{SanitizeOptions, StitchCommand, sanitize_stitches};
use crate::tatami::{TatamiParams, TatamiRegion, generate_tatami};
use crate::tie::{TieParams, wrap_with_ties};
use crate::underlay::{UnderlayParams, generate_region_underlay};

/// Serializable path element mirroring [`kurbo::PathEl`] for `.stf` persistence.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ContourEl {
    MoveTo(f64, f64),
    LineTo(f64, f64),
    QuadTo((f64, f64), (f64, f64)),
    CurveTo((f64, f64), (f64, f64), (f64, f64)),
    ClosePath,
}

/// Serializable 2D Bézier contour in millimeters.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ContourPath {
    pub elements: Vec<ContourEl>,
}

impl ContourPath {
    /// Converts a [`kurbo::BezPath`] into a serializable [`ContourPath`].
    #[must_use]
    pub fn from_bezpath(path: &BezPath) -> Self {
        let elements = path
            .elements()
            .iter()
            .map(|el| match *el {
                PathEl::MoveTo(p) => ContourEl::MoveTo(p.x, p.y),
                PathEl::LineTo(p) => ContourEl::LineTo(p.x, p.y),
                PathEl::QuadTo(p1, p2) => ContourEl::QuadTo((p1.x, p1.y), (p2.x, p2.y)),
                PathEl::CurveTo(p1, p2, p3) => {
                    ContourEl::CurveTo((p1.x, p1.y), (p2.x, p2.y), (p3.x, p3.y))
                }
                PathEl::ClosePath => ContourEl::ClosePath,
            })
            .collect();
        Self { elements }
    }

    /// Reconstructs a [`kurbo::BezPath`] from this [`ContourPath`].
    #[must_use]
    pub fn to_bezpath(&self) -> BezPath {
        let mut path = BezPath::new();
        for &el in &self.elements {
            match el {
                ContourEl::MoveTo(x, y) => path.move_to((x, y)),
                ContourEl::LineTo(x, y) => path.line_to((x, y)),
                ContourEl::QuadTo((x1, y1), (x2, y2)) => path.quad_to((x1, y1), (x2, y2)),
                ContourEl::CurveTo((x1, y1), (x2, y2), (x3, y3)) => {
                    path.curve_to((x1, y1), (x2, y2), (x3, y3))
                }
                ContourEl::ClosePath => path.close_path(),
            }
        }
        path
    }

    /// Scales all contour coordinates uniformly by `factor` around the origin `(0, 0)`.
    pub fn scale(&mut self, factor: f64) {
        for el in &mut self.elements {
            match el {
                ContourEl::MoveTo(x, y) | ContourEl::LineTo(x, y) => {
                    *x *= factor;
                    *y *= factor;
                }
                ContourEl::QuadTo((x1, y1), (x2, y2)) => {
                    *x1 *= factor;
                    *y1 *= factor;
                    *x2 *= factor;
                    *y2 *= factor;
                }
                ContourEl::CurveTo((x1, y1), (x2, y2), (x3, y3)) => {
                    *x1 *= factor;
                    *y1 *= factor;
                    *x2 *= factor;
                    *y2 *= factor;
                    *x3 *= factor;
                    *y3 *= factor;
                }
                ContourEl::ClosePath => {}
            }
        }
    }
}

/// Thread color definition inside a document colorway.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadColor {
    pub name: String,
    pub code: String,
    pub rgb: [u8; 3],
}

/// Machine hoop configuration in millimeters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HoopConfig {
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Default for HoopConfig {
    fn default() -> Self {
        Self {
            name: "100x100 Standard".to_string(),
            width_mm: 100.0,
            height_mm: 100.0,
        }
    }
}

/// Applique stitch parameters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AppliqueParams {
    pub placement_length_mm: f64,
    pub tack_down_length_mm: f64,
    pub cover_width_mm: f64,
}

impl Default for AppliqueParams {
    fn default() -> Self {
        Self {
            placement_length_mm: 3.0,
            tack_down_length_mm: 2.0,
            cover_width_mm: 3.5,
        }
    }
}

/// Stitch engine parameters associated with an [`EmbroideryObject`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum StitchParams {
    Run(RunParams),
    Satin(SatinParams),
    Tatami(TatamiParams),
    Applique(AppliqueParams),
}

/// A single parametric embroidery object inside a [`DesignDocument`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EmbroideryObject {
    pub id: u64,
    pub color_index: usize,
    pub geometry: ContourPath,
    pub holes: Vec<ContourPath>,
    /// Optional second rail for Satin columns when not using `holes`.
    pub rail_b: Option<ContourPath>,
    pub stitch_lines: Vec<((f64, f64), (f64, f64))>,
    pub entry_point: (f64, f64),
    pub exit_point: (f64, f64),
    pub params: StitchParams,
    pub underlay: UnderlayParams,
    pub pull_comp: PullCompParams,
    pub ties: TieParams,
    pub overrides: ObjectOverrides,
    pub cached_stitches: Vec<StitchCommand>,
}

impl EmbroideryObject {
    /// Scales the object's vector geometry by `factor` while keeping density parameters constant.
    pub fn scale_geometry(&mut self, factor: f64) {
        self.geometry.scale(factor);
        for hole in &mut self.holes {
            hole.scale(factor);
        }
        if let Some(rb) = &mut self.rail_b {
            rb.scale(factor);
        }
        for (a, b) in &mut self.stitch_lines {
            a.0 *= factor;
            a.1 *= factor;
            b.0 *= factor;
            b.1 *= factor;
        }
        self.entry_point.0 *= factor;
        self.entry_point.1 *= factor;
        self.exit_point.0 *= factor;
        self.exit_point.1 *= factor;
    }

    /// Regenerates `cached_stitches` deterministically using resolved 3-layer physics.
    pub fn regenerate(&mut self, physics: EffectivePhysics) {
        let ext = self.geometry.to_bezpath();
        let raw = match self.params {
            StitchParams::Run(p) => generate_run(&ext, p),
            StitchParams::Satin(mut p) => {
                p.density_factor = physics.satin_density_factor;
                let rail_b = self
                    .rail_b
                    .as_ref()
                    .map(ContourPath::to_bezpath)
                    .unwrap_or_else(|| ext.clone());
                let rungs = self
                    .stitch_lines
                    .iter()
                    .map(|&(a, b)| (Point::new(a.0, a.1), Point::new(b.0, b.1)))
                    .collect();
                let col = SatinColumn {
                    rail_a: ext,
                    rail_b,
                    rungs,
                };
                generate_satin(&col, p)
            }
            StitchParams::Tatami(mut p) => {
                p.row_spacing_mm = physics.tatami_row_spacing_mm;
                let mut pull = self.pull_comp;
                pull.amount_mm = physics.pull_comp_mm;
                pull.stitch_angle_deg = p.stitch_angle_deg;
                let compensated_ext = apply_pull_compensation(&ext, pull);
                let holes = self.holes.iter().map(ContourPath::to_bezpath).collect();
                let region = TatamiRegion {
                    exterior: compensated_ext,
                    holes,
                };

                let mut cmds = generate_region_underlay(&region, &self.underlay);
                cmds.extend(generate_tatami(&region, p));
                cmds
            }
            StitchParams::Applique(p) => generate_run(
                &ext,
                RunParams {
                    nominal_length_mm: p.placement_length_mm.max(0.80),
                    ..RunParams::default()
                },
            ),
        };

        let tied = wrap_with_ties(&raw, self.ties);
        self.cached_stitches = sanitize_stitches(
            &tied,
            SanitizeOptions {
                min_stitch_length_mm: physics.min_stitch_length_mm,
                ..SanitizeOptions::default()
            },
        );
    }
}

/// Top-level native `.stf` parametric embroidery document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignDocument {
    pub name: String,
    pub order_id: String,
    pub colorway: Vec<ThreadColor>,
    pub template: TemplateDefaults,
    pub fabric: FabricProfile,
    pub hoop: HoopConfig,
    pub objects: Vec<EmbroideryObject>,
}

impl DesignDocument {
    /// Regenerates cached stitches for every object using 3-layer physics inheritance.
    pub fn regenerate_all(&mut self) {
        for obj in &mut self.objects {
            let eff = resolve_effective_physics(&self.template, &self.fabric, &obj.overrides);
            obj.regenerate(eff);
        }
    }

    /// Scales all vector objects by `factor` and regenerates stitches at constant density.
    pub fn scale_and_regenerate(&mut self, factor: f64) {
        if factor <= 0.0 || !factor.is_finite() {
            return;
        }
        for obj in &mut self.objects {
            obj.scale_geometry(factor);
        }
        self.regenerate_all();
    }
}
