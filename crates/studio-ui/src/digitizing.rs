//! Rapid digitizing FSM, node representation (`Corner` / `Smooth`), and stitch synthesis.

use core_geom::{
    AppliqueParams, ContourEl, ContourPath, EmbroideryObject, ObjectOverrides, PullCompParams,
    RunParams, RunVariant, SanitizeOptions, SatinColumn, SatinParams, StitchCommand, StitchParams,
    TatamiParams, TatamiRegion, TieParams, UnderlayLayer, UnderlayParams, apply_pull_compensation,
    flatten_ring, generate_region_underlay, generate_run, generate_satin, generate_tatami,
    sanitize_stitches, wrap_with_ties,
};

/// Active workshop tool mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActiveTool {
    #[default]
    Select,
    Digitize,
    Reshape,
    Measure,
}

/// Stitch engine assigned to a digitized object (`F3`–`F6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ObjectStitchType {
    Run,
    TripleRun,
    Satin,
    #[default]
    Tatami,
}

/// Digitized node corner/curve kind (`Left click` = Corner, `Right click` = Smooth).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Corner,
    Smooth,
}

/// A vector node with optional incoming/outgoing cubic Bézier handles in world millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DigitizeNode {
    pub pos: (f64, f64),
    pub kind: NodeKind,
    pub handle_in: (f64, f64),
    pub handle_out: (f64, f64),
}

impl DigitizeNode {
    /// Creates a new node at `pos` with collapsed handles.
    #[must_use]
    pub fn new(pos: (f64, f64), kind: NodeKind) -> Self {
        Self {
            pos,
            kind,
            handle_in: pos,
            handle_out: pos,
        }
    }
}

/// An in-progress digitized vector draft before closing/generating (`Enter` or `G`).
#[derive(Debug, Clone, Default)]
pub struct DigitizingDraft {
    pub nodes: Vec<DigitizeNode>,
    pub hover_mm: Option<(f64, f64)>,
    pub ctrl_held: bool,
}

impl DigitizingDraft {
    /// Adds a node (snapping to `15°` if `ctrl_held` is active) and updates smooth handles.
    pub fn push_node(&mut self, raw_pos: (f64, f64), kind: NodeKind) {
        let pos = self.snapped_pos(raw_pos);
        self.nodes.push(DigitizeNode::new(pos, kind));
        recompute_smooth_handles(&mut self.nodes);
    }

    /// Removes the last placed node (`Backspace`).
    pub fn pop_node(&mut self) {
        self.nodes.pop();
        recompute_smooth_handles(&mut self.nodes);
    }

    /// Returns `raw_pos` snapped to `15°` increments from the previous node if `ctrl_held`.
    #[must_use]
    pub fn snapped_pos(&self, raw_pos: (f64, f64)) -> (f64, f64) {
        if !self.ctrl_held {
            return raw_pos;
        }
        let Some(last) = self.nodes.last() else {
            return raw_pos;
        };
        snap_angle_15deg(last.pos, raw_pos)
    }
}

/// Completed digitized object stored in the workshop scene.
#[derive(Debug, Clone)]
pub struct DigitizedShape {
    pub id: u64,
    pub color_index: usize,
    pub stitch_type: ObjectStitchType,
    pub nodes: Vec<DigitizeNode>,
    pub holes: Vec<ContourPath>,
    pub closed: bool,
    pub stitch_angle_deg: f64,
    pub satin_width_mm: f64,
    pub density_mm: f64,
    pub pull_comp_mm: f64,
    pub entry_mm: (f64, f64),
    pub exit_mm: (f64, f64),
    pub underlay_enabled: bool,
    pub visible: bool,
    pub locked: bool,
    pub group_id: Option<u64>,
    pub stitches: Vec<StitchCommand>,
}

impl DigitizedShape {
    /// Converts a draft into a [`DigitizedShape`] and initializes default entry/exit anchors.
    #[must_use]
    pub fn from_draft(
        id: u64,
        color_index: usize,
        stitch_type: ObjectStitchType,
        mut nodes: Vec<DigitizeNode>,
        underlay_enabled: bool,
    ) -> Self {
        recompute_smooth_handles(&mut nodes);
        let entry_mm = nodes.first().map_or((0.0, 0.0), |n| n.pos);
        let exit_mm = nodes.last().map_or(entry_mm, |n| n.pos);
        let closed = matches!(stitch_type, ObjectStitchType::Tatami);
        let mut shape = Self {
            id,
            color_index,
            stitch_type,
            nodes,
            holes: Vec::new(),
            closed,
            stitch_angle_deg: 25.0,
            satin_width_mm: 3.0,
            density_mm: 0.40,
            pull_comp_mm: 0.25,
            entry_mm,
            exit_mm,
            underlay_enabled,
            visible: true,
            locked: false,
            group_id: None,
            stitches: Vec::new(),
        };
        shape.stitches = synthesize_shape_stitches(&shape);
        shape
    }

    /// Converts this UI shape into a `core-geom` [`EmbroideryObject`] for feature extraction and `.stf`.
    #[must_use]
    pub fn to_embroidery_object(&self) -> EmbroideryObject {
        let geometry = nodes_to_contour(&self.nodes, self.closed);
        let (rail_b, params) = match self.stitch_type {
            ObjectStitchType::Run => (None, StitchParams::Run(RunParams::default())),
            ObjectStitchType::TripleRun => (
                None,
                StitchParams::Run(RunParams {
                    variant: RunVariant::Triple,
                    ..RunParams::default()
                }),
            ),
            ObjectStitchType::Satin => {
                let spine: Vec<(f64, f64)> = flatten_ring(&geometry.to_bezpath(), 0.05)
                    .into_iter()
                    .map(|p| (p.x, p.y))
                    .collect();
                let (ra, rb) = if spine.len() >= 2 {
                    offset_spine_rails(&spine, self.satin_width_mm * 0.5)
                } else {
                    (geometry.clone(), geometry.clone())
                };
                let _ = ra;
                (Some(rb), StitchParams::Satin(SatinParams::default()))
            }
            ObjectStitchType::Tatami => (
                None,
                StitchParams::Tatami(TatamiParams {
                    stitch_angle_deg: self.stitch_angle_deg,
                    row_spacing_mm: self.density_mm,
                    ..TatamiParams::default()
                }),
            ),
        };

        let _ = AppliqueParams::default();
        EmbroideryObject {
            id: self.id,
            color_index: self.color_index,
            geometry,
            holes: self.holes.clone(),
            rail_b,
            stitch_lines: Vec::new(),
            entry_point: self.entry_mm,
            exit_point: self.exit_mm,
            params,
            underlay: UnderlayParams {
                enabled: self.underlay_enabled,
                cover_angle_deg: self.stitch_angle_deg,
                layers: if self.underlay_enabled {
                    vec![UnderlayLayer::edge_run(1.0)]
                } else {
                    Vec::new()
                },
            },
            pull_comp: PullCompParams {
                amount_mm: self.pull_comp_mm,
                stitch_angle_deg: self.stitch_angle_deg,
                ..PullCompParams::default()
            },
            ties: TieParams::default(),
            overrides: ObjectOverrides {
                tatami_row_spacing_mm: (self.stitch_type == ObjectStitchType::Tatami)
                    .then_some(self.density_mm),
                satin_density_factor: (self.stitch_type == ObjectStitchType::Satin)
                    .then_some((self.density_mm / 0.40).clamp(0.4, 2.5)),
                pull_comp_mm: Some(self.pull_comp_mm),
            },
            cached_stitches: self.stitches.clone(),
        }
    }
}

/// Snaps `target` to the nearest `15°` ray anchored at `origin`.
#[must_use]
pub fn snap_angle_15deg(origin: (f64, f64), target: (f64, f64)) -> (f64, f64) {
    let dx = target.0 - origin.0;
    let dy = target.1 - origin.1;
    let len = dx.hypot(dy);
    if len <= 1e-6 {
        return target;
    }
    let step = 15.0_f64.to_radians();
    let angle = (dy.atan2(dx) / step).round() * step;
    (origin.0 + len * angle.cos(), origin.1 + len * angle.sin())
}

/// Recomputes Catmull-Rom-style tangent handles on `Smooth` nodes.
pub fn recompute_smooth_handles(nodes: &mut [DigitizeNode]) {
    let n = nodes.len();
    for i in 0..n {
        if nodes[i].kind != NodeKind::Smooth {
            let p = nodes[i].pos;
            nodes[i].handle_in = p;
            nodes[i].handle_out = p;
            continue;
        }
        let prev = if i > 0 {
            nodes[i - 1].pos
        } else {
            nodes[i].pos
        };
        let next = if i + 1 < n {
            nodes[i + 1].pos
        } else {
            nodes[i].pos
        };
        let tx = (next.0 - prev.0) * 0.22;
        let ty = (next.1 - prev.1) * 0.22;
        nodes[i].handle_in = (nodes[i].pos.0 - tx, nodes[i].pos.1 - ty);
        nodes[i].handle_out = (nodes[i].pos.0 + tx, nodes[i].pos.1 + ty);
    }
}

/// Converts a slice of [`DigitizeNode`]s into a [`ContourPath`] using cubic Bézier segments.
#[must_use]
pub fn nodes_to_contour(nodes: &[DigitizeNode], closed: bool) -> ContourPath {
    let mut elements = Vec::new();
    let Some(first) = nodes.first() else {
        return ContourPath::default();
    };
    elements.push(ContourEl::MoveTo(first.pos.0, first.pos.1));

    for pair in nodes.windows(2) {
        push_segment(&mut elements, &pair[0], &pair[1]);
    }
    if closed
        && nodes.len() >= 3
        && let Some(last) = nodes.last()
    {
        push_segment(&mut elements, last, first);
        elements.push(ContourEl::ClosePath);
    }
    ContourPath { elements }
}

fn push_segment(elements: &mut Vec<ContourEl>, a: &DigitizeNode, b: &DigitizeNode) {
    if a.kind == NodeKind::Corner && b.kind == NodeKind::Corner {
        elements.push(ContourEl::LineTo(b.pos.0, b.pos.1));
    } else {
        elements.push(ContourEl::CurveTo(a.handle_out, b.handle_in, b.pos));
    }
}

/// Generates stitch commands for a [`DigitizedShape`] using `core-geom` engines.
#[must_use]
pub fn synthesize_shape_stitches(shape: &DigitizedShape) -> Vec<StitchCommand> {
    if shape.nodes.len() < 2 {
        return Vec::new();
    }
    let contour = nodes_to_contour(&shape.nodes, shape.closed);
    let bez = contour.to_bezpath();

    let raw = match shape.stitch_type {
        ObjectStitchType::Run => generate_run(&bez, RunParams::default()),
        ObjectStitchType::TripleRun => generate_run(
            &bez,
            RunParams {
                variant: RunVariant::Triple,
                ..RunParams::default()
            },
        ),
        ObjectStitchType::Satin => {
            let spine: Vec<(f64, f64)> = flatten_ring(&bez, 0.05)
                .into_iter()
                .map(|p| (p.x, p.y))
                .collect();
            if spine.len() < 2 {
                return Vec::new();
            }
            let (ra, rb) = offset_spine_rails(&spine, shape.satin_width_mm * 0.5);
            let col = SatinColumn {
                rail_a: ra.to_bezpath(),
                rail_b: rb.to_bezpath(),
                rungs: Vec::new(),
            };
            generate_satin(
                &col,
                SatinParams {
                    density_factor: (shape.density_mm / 0.40).clamp(0.4, 2.5),
                    ..SatinParams::default()
                },
            )
        }
        ObjectStitchType::Tatami => {
            if shape.nodes.len() < 3 {
                return Vec::new();
            }
            let pull = PullCompParams {
                amount_mm: shape.pull_comp_mm.max(0.0),
                stitch_angle_deg: shape.stitch_angle_deg,
                ..PullCompParams::default()
            };
            let comp = apply_pull_compensation(&bez, pull);
            let region = TatamiRegion {
                exterior: comp,
                holes: shape.holes.iter().map(ContourPath::to_bezpath).collect(),
            };
            let mut cmds = if shape.underlay_enabled {
                generate_region_underlay(
                    &region,
                    &UnderlayParams {
                        cover_angle_deg: shape.stitch_angle_deg,
                        ..UnderlayParams::default()
                    },
                )
            } else {
                Vec::new()
            };
            cmds.extend(generate_tatami(
                &region,
                TatamiParams {
                    stitch_angle_deg: shape.stitch_angle_deg,
                    row_spacing_mm: shape.density_mm.clamp(0.25, 1.50),
                    ..TatamiParams::default()
                },
            ));
            cmds
        }
    };

    let tied = wrap_with_ties(&raw, TieParams::default());
    sanitize_stitches(&tied, SanitizeOptions::default())
}

fn offset_spine_rails(spine: &[(f64, f64)], half_width: f64) -> (ContourPath, ContourPath) {
    let mut els_a = Vec::with_capacity(spine.len());
    let mut els_b = Vec::with_capacity(spine.len());

    for (i, &pt) in spine.iter().enumerate() {
        let prev = if i > 0 { spine[i - 1] } else { pt };
        let next = if i + 1 < spine.len() {
            spine[i + 1]
        } else {
            pt
        };
        let dx = next.0 - prev.0;
        let dy = next.1 - prev.1;
        let len = dx.hypot(dy);
        let (nx, ny) = if len <= 1e-9 {
            (0.0, 1.0)
        } else {
            (-dy / len, dx / len)
        };

        let pa = (pt.0 + nx * half_width, pt.1 + ny * half_width);
        let pb = (pt.0 - nx * half_width, pt.1 - ny * half_width);
        if i == 0 {
            els_a.push(ContourEl::MoveTo(pa.0, pa.1));
            els_b.push(ContourEl::MoveTo(pb.0, pb.1));
        } else {
            els_a.push(ContourEl::LineTo(pa.0, pa.1));
            els_b.push(ContourEl::LineTo(pb.0, pb.1));
        }
    }

    (
        ContourPath { elements: els_a },
        ContourPath { elements: els_b },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_angle_15deg_locks_to_expected_rays() {
        let snapped = snap_angle_15deg((0.0, 0.0), (10.0, 2.5));
        // atan2(2.5, 10) = 14.04 deg -> snaps to 15.0 deg.
        let deg = snapped.1.atan2(snapped.0).to_degrees();
        assert!((deg - 15.0).abs() < 1e-6);
    }

    #[test]
    fn digitizing_three_color_shapes_generates_valid_stitches() {
        let make_tri = |id: u64, color: usize, ox: f64, kind: ObjectStitchType| {
            let nodes = vec![
                DigitizeNode::new((ox, 0.0), NodeKind::Corner),
                DigitizeNode::new((ox + 10.0, 0.0), NodeKind::Corner),
                DigitizeNode::new((ox + 5.0, 8.0), NodeKind::Smooth),
            ];
            DigitizedShape::from_draft(id, color, kind, nodes, true)
        };

        let s1 = make_tri(1, 0, 0.0, ObjectStitchType::Tatami);
        let s2 = make_tri(2, 1, 15.0, ObjectStitchType::Satin);
        let s3 = make_tri(3, 2, 30.0, ObjectStitchType::TripleRun);

        assert!(!s1.stitches.is_empty());
        assert!(!s2.stitches.is_empty());
        assert!(!s3.stitches.is_empty());
    }
}
