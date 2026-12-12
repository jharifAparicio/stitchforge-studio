//! Unified `Reshape` (`H`) handles for nodes, Bézier arms, stitch angle, and Entry/Exit points.

use iced::widget::canvas::{Frame, Path, Stroke};
use iced::{Color, Point, Size};

use crate::camera::ViewportCamera;
use crate::digitizing::{DigitizedShape, DigitizingDraft, NodeKind, nodes_to_contour};

/// Selectable/draggable handle inside a [`DigitizedShape`] during `Reshape` (`H`) mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReshapeHandle {
    Node(usize),
    HandleIn(usize),
    HandleOut(usize),
    EntryPoint,
    ExitPoint,
    AngleKnob,
}

/// Active selection state for `Reshape` mode.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReshapeState {
    pub selected_shape: Option<usize>,
    pub dragging: Option<ReshapeHandle>,
}

/// Computes the world position of the stitch-angle control knob for `shape`.
#[must_use]
pub fn angle_knob_pos(shape: &DigitizedShape) -> (f64, f64) {
    let (cx, cy) = shape_center(shape);
    let rad = shape.stitch_angle_deg.to_radians();
    (cx + 8.0 * rad.cos(), cy + 8.0 * rad.sin())
}

/// Hit-tests all reshape handles of `shape` within `tol_mm`.
#[must_use]
pub fn hit_test_reshape_handle(
    shape: &DigitizedShape,
    cursor_mm: (f64, f64),
    tol_mm: f64,
) -> Option<ReshapeHandle> {
    let dist = |a: (f64, f64)| (a.0 - cursor_mm.0).hypot(a.1 - cursor_mm.1);

    if dist(shape.entry_mm) <= tol_mm {
        return Some(ReshapeHandle::EntryPoint);
    }
    if dist(shape.exit_mm) <= tol_mm {
        return Some(ReshapeHandle::ExitPoint);
    }
    if dist(angle_knob_pos(shape)) <= tol_mm {
        return Some(ReshapeHandle::AngleKnob);
    }

    for (i, node) in shape.nodes.iter().enumerate() {
        if node.kind == NodeKind::Smooth {
            if dist(node.handle_in) <= tol_mm {
                return Some(ReshapeHandle::HandleIn(i));
            }
            if dist(node.handle_out) <= tol_mm {
                return Some(ReshapeHandle::HandleOut(i));
            }
        }
        if dist(node.pos) <= tol_mm {
            return Some(ReshapeHandle::Node(i));
        }
    }
    None
}

/// Applies a pointer drag update to `handle` inside `shape`.
pub fn apply_reshape_drag(shape: &mut DigitizedShape, handle: ReshapeHandle, target: (f64, f64)) {
    match handle {
        ReshapeHandle::Node(i) => {
            if let Some(n) = shape.nodes.get_mut(i) {
                let dx = target.0 - n.pos.0;
                let dy = target.1 - n.pos.1;
                n.pos = target;
                n.handle_in.0 += dx;
                n.handle_in.1 += dy;
                n.handle_out.0 += dx;
                n.handle_out.1 += dy;
            }
        }
        ReshapeHandle::HandleIn(i) => {
            if let Some(n) = shape.nodes.get_mut(i) {
                n.handle_in = target;
            }
        }
        ReshapeHandle::HandleOut(i) => {
            if let Some(n) = shape.nodes.get_mut(i) {
                n.handle_out = target;
            }
        }
        ReshapeHandle::EntryPoint => shape.entry_mm = target,
        ReshapeHandle::ExitPoint => shape.exit_mm = target,
        ReshapeHandle::AngleKnob => {
            let center = shape_center(shape);
            shape.stitch_angle_deg = (target.1 - center.1)
                .atan2(target.0 - center.0)
                .to_degrees();
        }
    }
}

/// Draws the active digitizing draft and `Reshape` handles on the canvas overlay frame.
pub fn draw_digitizing_overlay(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    draft: &DigitizingDraft,
    reshape_shape: Option<&DigitizedShape>,
) {
    if !draft.nodes.is_empty() {
        let line_color = Color::from_rgb(0.35, 0.85, 1.0);
        let stroke = Stroke::default().with_color(line_color).with_width(1.6);

        for pair in draft.nodes.windows(2) {
            let p1 = cam.world_to_screen(pair[0].pos, size);
            let p2 = cam.world_to_screen(pair[1].pos, size);
            frame.stroke(&Path::line(p1, p2), stroke);
        }

        if let (Some(last), Some(hover)) = (draft.nodes.last(), draft.hover_mm) {
            let snapped = draft.snapped_pos(hover);
            let p1 = cam.world_to_screen(last.pos, size);
            let p2 = cam.world_to_screen(snapped, size);
            frame.stroke(
                &Path::line(p1, p2),
                Stroke::default()
                    .with_color(Color::from_rgba(0.35, 0.85, 1.0, 0.65))
                    .with_width(1.2),
            );
        }

        for node in &draft.nodes {
            draw_node_marker(frame, cam.world_to_screen(node.pos, size), node.kind);
        }
    }

    if let Some(shape) = reshape_shape {
        draw_reshape_handles(frame, cam, size, shape);
    }
}

fn draw_reshape_handles(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    shape: &DigitizedShape,
) {
    let contour = nodes_to_contour(&shape.nodes, shape.closed);
    let outline_stroke = Stroke::default()
        .with_color(Color::from_rgba(0.95, 0.80, 0.25, 0.85))
        .with_width(1.4);

    let mut prev = None;
    for el in &contour.elements {
        match *el {
            core_geom::ContourEl::MoveTo(x, y) => prev = Some((x, y)),
            core_geom::ContourEl::LineTo(x, y)
            | core_geom::ContourEl::QuadTo(_, (x, y))
            | core_geom::ContourEl::CurveTo(_, _, (x, y)) => {
                if let Some(p0) = prev {
                    frame.stroke(
                        &Path::line(
                            cam.world_to_screen(p0, size),
                            cam.world_to_screen((x, y), size),
                        ),
                        outline_stroke,
                    );
                }
                prev = Some((x, y));
            }
            core_geom::ContourEl::ClosePath => {
                if let (Some(p0), Some(first)) = (prev, shape.nodes.first()) {
                    frame.stroke(
                        &Path::line(
                            cam.world_to_screen(p0, size),
                            cam.world_to_screen(first.pos, size),
                        ),
                        outline_stroke,
                    );
                }
            }
        }
    }

    let arm_stroke = Stroke::default()
        .with_color(Color::from_rgba(0.65, 0.70, 0.90, 0.75))
        .with_width(1.0);
    for node in &shape.nodes {
        let p = cam.world_to_screen(node.pos, size);
        if node.kind == NodeKind::Smooth {
            let hi = cam.world_to_screen(node.handle_in, size);
            let ho = cam.world_to_screen(node.handle_out, size);
            frame.stroke(&Path::line(p, hi), arm_stroke);
            frame.stroke(&Path::line(p, ho), arm_stroke);
            frame.fill(&Path::circle(hi, 3.2), Color::from_rgb(0.65, 0.50, 0.98));
            frame.fill(&Path::circle(ho, 3.2), Color::from_rgb(0.65, 0.50, 0.98));
        }
        draw_node_marker(frame, p, node.kind);
    }

    // Angle bar + Entry (green) / Exit (red) anchors.
    let center = cam.world_to_screen(shape_center(shape), size);
    let knob = cam.world_to_screen(angle_knob_pos(shape), size);
    frame.stroke(
        &Path::line(center, knob),
        Stroke::default()
            .with_color(Color::from_rgb(0.98, 0.78, 0.22))
            .with_width(2.0),
    );
    frame.fill(&Path::circle(knob, 4.5), Color::from_rgb(0.98, 0.78, 0.22));
    frame.fill(
        &Path::circle(cam.world_to_screen(shape.entry_mm, size), 5.0),
        Color::from_rgb(0.20, 0.85, 0.45),
    );
    frame.fill(
        &Path::circle(cam.world_to_screen(shape.exit_mm, size), 5.0),
        Color::from_rgb(0.92, 0.28, 0.30),
    );
}

fn draw_node_marker(frame: &mut Frame, pt: Point, kind: NodeKind) {
    match kind {
        NodeKind::Corner => {
            frame.fill_rectangle(
                Point::new(pt.x - 4.0, pt.y - 4.0),
                Size::new(8.0, 8.0),
                Color::from_rgb(0.25, 0.78, 0.98),
            );
        }
        NodeKind::Smooth => {
            frame.fill(&Path::circle(pt, 4.2), Color::from_rgb(0.98, 0.65, 0.20));
        }
    }
}

fn shape_center(shape: &DigitizedShape) -> (f64, f64) {
    if shape.nodes.is_empty() {
        return (0.0, 0.0);
    }
    let mut sx = 0.0;
    let mut sy = 0.0;
    for n in &shape.nodes {
        sx += n.pos.0;
        sy += n.pos.1;
    }
    let count = shape.nodes.len() as f64;
    (sx / count, sy / count)
}
