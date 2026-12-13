//! Boolean contour operations (`Soldar`, `Aplanar`, `Excluir`, `Eliminar traslapes`, `Cuchillo`).

use geo::{BooleanOps, Coord, LineString, MultiPolygon, Polygon};
use kurbo::Point;

use crate::document::{ContourEl, ContourPath};
use crate::pull_comp::{flatten_ring, offset_closed_ring, ring_to_bezpath};

/// Supported 2D polygon Boolean operations for embroidery contours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BooleanOpKind {
    /// Union (`Soldar`): merges two overlapping shapes into one outline.
    Weld,
    /// Flatten (`Aplanar`): trims lower shape `a` under upper shape `b` keeping `overlap_mm` seam.
    Flatten,
    /// Difference (`Excluir`): subtracts `b` from `a`.
    Exclude,
    /// Intersection (`Intersecar`): keeps only the overlapping area.
    Intersect,
    /// Symmetric difference (`XOR`).
    Xor,
    /// Remove overlaps (`Eliminar traslapes`): trims `a` strictly against `b` (`overlap_mm = 0`).
    RemoveOverlaps,
}

/// Resulting polygon contour with optional internal holes.
#[derive(Debug, Clone, PartialEq)]
pub struct BooleanPolygon {
    pub exterior: ContourPath,
    pub holes: Vec<ContourPath>,
}

/// Applies a [`BooleanOpKind`] between `subject` (`a`) and `clip` (`b`).
#[must_use]
pub fn apply_boolean_op(
    subject_ext: &ContourPath,
    subject_holes: &[ContourPath],
    clip_ext: &ContourPath,
    clip_holes: &[ContourPath],
    op: BooleanOpKind,
    overlap_mm: f64,
) -> Vec<BooleanPolygon> {
    let subj = contour_to_geo_polygon(subject_ext, subject_holes);
    let clip = match op {
        BooleanOpKind::Flatten if overlap_mm > 0.01 => {
            let ring = flatten_ring(&clip_ext.to_bezpath(), 0.05);
            let eroded = ring_to_bezpath(&offset_closed_ring(&ring, overlap_mm));
            let eroded_contour = ContourPath::from_bezpath(&eroded);
            contour_to_geo_polygon(&eroded_contour, clip_holes)
        }
        _ => contour_to_geo_polygon(clip_ext, clip_holes),
    };

    let result: MultiPolygon<f64> = match op {
        BooleanOpKind::Weld => subj.union(&clip),
        BooleanOpKind::Flatten | BooleanOpKind::Exclude | BooleanOpKind::RemoveOverlaps => {
            subj.difference(&clip)
        }
        BooleanOpKind::Intersect => subj.intersection(&clip),
        BooleanOpKind::Xor => subj.xor(&clip),
    };

    multipolygon_to_results(&result)
}

/// Splits `subject` along the straight knife line `(p0 -> p1)` into left and right polygons.
#[must_use]
pub fn knife_cut_polygon(
    subject_ext: &ContourPath,
    subject_holes: &[ContourPath],
    p0: (f64, f64),
    p1: (f64, f64),
) -> Vec<BooleanPolygon> {
    let dx = p1.0 - p0.0;
    let dy = p1.1 - p0.1;
    let len = dx.hypot(dy);
    if len <= 1e-6 {
        return vec![BooleanPolygon {
            exterior: subject_ext.clone(),
            holes: subject_holes.to_vec(),
        }];
    }

    let subj = contour_to_geo_polygon(subject_ext, subject_holes);
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let span = 2000.0_f64;
    let kerf = 0.01_f64;

    let left_half = half_plane_polygon(p0, (ux, uy), (nx, ny), span, kerf);
    let right_half = half_plane_polygon(p0, (ux, uy), (-nx, -ny), span, kerf);

    let mut out = multipolygon_to_results(&subj.intersection(&left_half));
    out.extend(multipolygon_to_results(&subj.intersection(&right_half)));
    out
}

fn half_plane_polygon(
    origin: (f64, f64),
    dir: (f64, f64),
    normal: (f64, f64),
    span: f64,
    kerf: f64,
) -> Polygon<f64> {
    let a = Coord {
        x: origin.0 - dir.0 * span + normal.0 * kerf,
        y: origin.1 - dir.1 * span + normal.1 * kerf,
    };
    let b = Coord {
        x: origin.0 + dir.0 * span + normal.0 * kerf,
        y: origin.1 + dir.1 * span + normal.1 * kerf,
    };
    let c = Coord {
        x: b.x + normal.0 * span,
        y: b.y + normal.1 * span,
    };
    let d = Coord {
        x: a.x + normal.0 * span,
        y: a.y + normal.1 * span,
    };
    Polygon::new(LineString::new(vec![a, b, c, d, a]), Vec::new())
}

fn contour_to_geo_polygon(ext: &ContourPath, holes: &[ContourPath]) -> Polygon<f64> {
    let ext_ring = contour_to_linestring(ext);
    let hole_rings = holes.iter().map(contour_to_linestring).collect();
    Polygon::new(ext_ring, hole_rings)
}

fn contour_to_linestring(path: &ContourPath) -> LineString<f64> {
    let pts = flatten_ring(&path.to_bezpath(), 0.05);
    if pts.len() < 3 {
        return LineString::new(Vec::new());
    }
    let mut coords: Vec<Coord<f64>> = pts.iter().map(|p| Coord { x: p.x, y: p.y }).collect();
    if let Some(&first) = coords.first() {
        coords.push(first);
    }
    LineString::new(coords)
}

fn multipolygon_to_results(mp: &MultiPolygon<f64>) -> Vec<BooleanPolygon> {
    mp.0.iter()
        .filter_map(|poly| {
            let ext = linestring_to_contour(poly.exterior())?;
            let holes = poly
                .interiors()
                .iter()
                .filter_map(linestring_to_contour)
                .collect();
            Some(BooleanPolygon {
                exterior: ext,
                holes,
            })
        })
        .collect()
}

fn linestring_to_contour(ls: &LineString<f64>) -> Option<ContourPath> {
    let coords = &ls.0;
    if coords.len() < 4 {
        return None;
    }
    let mut elements = Vec::with_capacity(coords.len() + 1);
    elements.push(ContourEl::MoveTo(coords[0].x, coords[0].y));
    for c in &coords[1..coords.len() - 1] {
        elements.push(ContourEl::LineTo(c.x, c.y));
    }
    elements.push(ContourEl::ClosePath);
    Some(ContourPath { elements })
}

/// Computes total closed area of a [`BooleanPolygon`] in square millimeters.
#[must_use]
pub fn boolean_polygon_area_mm2(poly: &BooleanPolygon) -> f64 {
    let ext = flatten_ring(&poly.exterior.to_bezpath(), 0.05);
    let ext_area = ring_area_abs(&ext);
    let hole_area: f64 = poly
        .holes
        .iter()
        .map(|h| ring_area_abs(&flatten_ring(&h.to_bezpath(), 0.05)))
        .sum();
    (ext_area - hole_area).max(0.0)
}

fn ring_area_abs(pts: &[Point]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut area = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        area += a.x * b.y - b.x * a.y;
    }
    0.5 * area.abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_contour(x0: f64, y0: f64, x1: f64, y1: f64) -> ContourPath {
        ContourPath {
            elements: vec![
                ContourEl::MoveTo(x0, y0),
                ContourEl::LineTo(x1, y0),
                ContourEl::LineTo(x1, y1),
                ContourEl::LineTo(x0, y1),
                ContourEl::ClosePath,
            ],
        }
    }

    #[test]
    fn weld_exclude_and_flatten_produce_expected_areas() {
        let a = rect_contour(0.0, 0.0, 10.0, 10.0); // 100 mm2
        let b = rect_contour(5.0, 0.0, 15.0, 10.0); // 100 mm2, 50 mm2 overlap

        let welded = apply_boolean_op(&a, &[], &b, &[], BooleanOpKind::Weld, 0.0);
        assert_eq!(welded.len(), 1);
        assert!((boolean_polygon_area_mm2(&welded[0]) - 150.0).abs() < 1e-3);

        let excluded = apply_boolean_op(&a, &[], &b, &[], BooleanOpKind::Exclude, 0.0);
        assert_eq!(excluded.len(), 1);
        assert!((boolean_polygon_area_mm2(&excluded[0]) - 50.0).abs() < 1e-3);

        // Flatten with 1.0 mm overlap keeps more of `a` than strict Exclude.
        let flattened = apply_boolean_op(&a, &[], &b, &[], BooleanOpKind::Flatten, 1.0);
        assert_eq!(flattened.len(), 1);
        assert!(boolean_polygon_area_mm2(&flattened[0]) > 55.0);
    }

    #[test]
    fn knife_cut_splits_square_into_two_pieces() {
        let sq = rect_contour(0.0, 0.0, 10.0, 10.0);
        let pieces = knife_cut_polygon(&sq, &[], (-2.0, 5.0), (12.0, 5.0));
        assert_eq!(pieces.len(), 2);
        let total: f64 = pieces.iter().map(boolean_polygon_area_mm2).sum();
        assert!((total - 100.0).abs() < 1.0);
    }
}
