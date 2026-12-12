//! Pull compensation (contour expansion along stitch direction) and inward polygon offsetting.

use kurbo::{BezPath, PathEl, Point, Vec2};
use serde::{Deserialize, Serialize};

/// Default pull compensation amount in millimeters (`0.20–0.40 mm` typical).
pub const DEFAULT_PULL_COMP_MM: f64 = 0.25;

/// Pull compensation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PullCompMode {
    /// Expands contour along the unit stitch direction vector (`±d_pull * (n · u_stitch)`).
    #[default]
    Directional,
    /// Expands contour uniformly along the outward edge normal.
    Uniform,
}

/// Parameters for pull compensation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PullCompParams {
    /// Expansion magnitude in millimeters (clamped `>= 0.0`).
    pub amount_mm: f64,
    /// Local stitch angle in degrees (`0°` = horizontal).
    pub stitch_angle_deg: f64,
    /// Expansion mode.
    pub mode: PullCompMode,
    /// Curve flattening tolerance in millimeters.
    pub chord_gap_mm: f64,
}

impl Default for PullCompParams {
    fn default() -> Self {
        Self {
            amount_mm: DEFAULT_PULL_COMP_MM,
            stitch_angle_deg: 0.0,
            mode: PullCompMode::Directional,
            chord_gap_mm: 0.05,
        }
    }
}

/// Applies pull compensation to a closed [`BezPath`] contour.
#[must_use]
pub fn apply_pull_compensation(path: &BezPath, params: PullCompParams) -> BezPath {
    let amount = params.amount_mm.max(0.0);
    if amount <= 1e-9 {
        return path.clone();
    }

    let ring = flatten_ring(path, params.chord_gap_mm.max(0.01));
    if ring.len() < 3 {
        return path.clone();
    }

    let expanded = apply_pull_comp_ring(&ring, params);
    ring_to_bezpath(&expanded)
}

/// Applies pull compensation to a closed polygon vertex ring.
#[must_use]
pub fn apply_pull_comp_ring(ring: &[Point], params: PullCompParams) -> Vec<Point> {
    let amount = params.amount_mm.max(0.0);
    if ring.len() < 3 || amount <= 1e-9 {
        return ring.to_vec();
    }

    let ccw = signed_area(ring) >= 0.0;
    let rad = params.stitch_angle_deg.to_radians();
    let u_stitch = Vec2::new(rad.cos(), rad.sin());
    let n = ring.len();

    (0..n)
        .map(|i| {
            let prev = ring[(i + n - 1) % n];
            let curr = ring[i];
            let next = ring[(i + 1) % n];

            let n1 = outward_normal(curr - prev, ccw);
            let n2 = outward_normal(next - curr, ccw);
            let avg_n = normalize_or_zero(n1 + n2);

            let delta = match params.mode {
                PullCompMode::Directional => {
                    let proj = avg_n.dot(u_stitch);
                    u_stitch * (amount * proj)
                }
                PullCompMode::Uniform => avg_n * amount,
            };

            curr + delta
        })
        .collect()
}

/// Offsets a closed polygon ring inward (`margin_mm > 0`) or outward (`margin_mm < 0`).
#[must_use]
pub fn offset_closed_ring(ring: &[Point], margin_mm: f64) -> Vec<Point> {
    if ring.len() < 3 || margin_mm.abs() <= 1e-9 {
        return ring.to_vec();
    }

    let ccw = signed_area(ring) >= 0.0;
    let n = ring.len();
    let mut out = Vec::with_capacity(n);

    for i in 0..n {
        let prev = ring[(i + n - 1) % n];
        let curr = ring[i];
        let next = ring[(i + 1) % n];

        let e1 = curr - prev;
        let e2 = next - curr;
        let in_n1 = -outward_normal(e1, ccw);
        let in_n2 = -outward_normal(e2, ccw);

        let p1 = prev + in_n1 * margin_mm;
        let p2 = curr + in_n2 * margin_mm;

        if let Some(inter) = intersect_lines(p1, e1, p2, e2) {
            let miter_dist = curr.distance(inter);
            if miter_dist <= margin_mm.abs() * 3.0 {
                out.push(inter);
                continue;
            }
        }

        let avg_in = normalize_or_zero(in_n1 + in_n2);
        out.push(curr + avg_in * margin_mm);
    }

    out
}

/// Flattens a closed [`BezPath`] into a deduplicated vertex ring.
#[must_use]
pub fn flatten_ring(path: &BezPath, tolerance: f64) -> Vec<Point> {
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
        PathEl::ClosePath | PathEl::QuadTo(_, _) | PathEl::CurveTo(_, _, _) => {}
    });
    if pts.len() >= 2
        && let (Some(&first), Some(&last)) = (pts.first(), pts.last())
        && first.distance(last) <= 1e-9
    {
        pts.pop();
    }
    pts
}

/// Converts a closed vertex ring back into a [`BezPath`].
#[must_use]
pub fn ring_to_bezpath(ring: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    if let Some(&first) = ring.first() {
        path.move_to(first);
        for &p in &ring[1..] {
            path.line_to(p);
        }
        path.close_path();
    }
    path
}

fn signed_area(ring: &[Point]) -> f64 {
    let mut area = 0.0_f64;
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        area += a.x * b.y - b.x * a.y;
    }
    0.5 * area
}

fn outward_normal(edge: Vec2, ccw: bool) -> Vec2 {
    let n = if ccw {
        Vec2::new(edge.y, -edge.x)
    } else {
        Vec2::new(-edge.y, edge.x)
    };
    normalize_or_zero(n)
}

fn normalize_or_zero(v: Vec2) -> Vec2 {
    let len = v.hypot();
    if len <= 1e-12 { Vec2::ZERO } else { v / len }
}

fn intersect_lines(p1: Point, d1: Vec2, p2: Point, d2: Vec2) -> Option<Point> {
    let denom = d1.x * d2.y - d1.y * d2.x;
    if denom.abs() <= 1e-9 {
        return None;
    }
    let diff = p2 - p1;
    let t = (diff.x * d2.y - diff.y * d2.x) / denom;
    Some(p1 + d1 * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Rect, Shape};

    #[test]
    fn directional_pull_comp_expands_along_stitch_angle() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.01);
        let expanded = apply_pull_compensation(
            &rect,
            PullCompParams {
                amount_mm: 0.30,
                stitch_angle_deg: 0.0,
                mode: PullCompMode::Directional,
                chord_gap_mm: 0.05,
            },
        );

        let bbox = expanded.bounding_box();
        // Horizontal stitch angle -> expands X edges, keeps Y bounds unchanged.
        assert!(bbox.x0 < -0.15);
        assert!(bbox.x1 > 10.15);
        assert!((bbox.y0 - 0.0).abs() < 1e-6);
        assert!((bbox.y1 - 10.0).abs() < 1e-6);
    }

    #[test]
    fn inward_offset_shrinks_polygon_by_margin() {
        let ring = vec![
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        let eroded = offset_closed_ring(&ring, 1.0);
        assert_eq!(eroded.len(), 4);
        assert!((eroded[0].x - 1.0).abs() < 1e-6);
        assert!((eroded[0].y - 1.0).abs() < 1e-6);
        assert!((eroded[2].x - 9.0).abs() < 1e-6);
        assert!((eroded[2].y - 9.0).abs() < 1e-6);
    }
}
