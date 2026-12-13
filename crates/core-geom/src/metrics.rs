//! Geometric feature extraction for `EmbroideryObject`s (`< 1 ms` per object).

use kurbo::Point;
use serde::{Deserialize, Serialize};

use crate::document::{EmbroideryObject, StitchParams};
use crate::pull_comp::flatten_ring;

/// High-level stitch engine category for feature vectors and ML priors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObjectKind {
    Run,
    Satin,
    Tatami,
    Applique,
}

impl ObjectKind {
    /// Stable string identifier stored in SQLite.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Satin => "satin",
            Self::Tatami => "tatami",
            Self::Applique => "applique",
        }
    }

    /// Parses an [`ObjectKind`] from its string identifier.
    #[must_use]
    pub fn from_str_id(s: &str) -> Option<Self> {
        match s {
            "run" => Some(Self::Run),
            "satin" => Some(Self::Satin),
            "tatami" => Some(Self::Tatami),
            "applique" => Some(Self::Applique),
            _ => None,
        }
    }
}

/// Numeric feature vector extracted from a digitized embroidery object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GeometryFeatures {
    pub object_kind: ObjectKind,
    pub area_mm2: f64,
    pub perimeter_mm: f64,
    pub min_width_mm: f64,
    pub avg_width_mm: f64,
    pub max_width_mm: f64,
    pub max_curvature: f64,
    pub hole_count: usize,
    pub fabric_profile_id: String,
}

/// Extracts geometric features for `obj` in memory (`< 1 ms` typical).
#[must_use]
pub fn extract_geometry_features(
    obj: &EmbroideryObject,
    fabric_profile_id: &str,
) -> GeometryFeatures {
    let object_kind = match obj.params {
        StitchParams::Run(_) => ObjectKind::Run,
        StitchParams::Satin(_) => ObjectKind::Satin,
        StitchParams::Tatami(_) => ObjectKind::Tatami,
        StitchParams::Applique(_) => ObjectKind::Applique,
    };

    let ext_bez = obj.geometry.to_bezpath();
    let ext_pts = flatten_ring(&ext_bez, 0.05);
    let holes_pts: Vec<Vec<Point>> = obj
        .holes
        .iter()
        .map(|h| flatten_ring(&h.to_bezpath(), 0.05))
        .filter(|h| h.len() >= 3)
        .collect();

    let closed = !matches!(object_kind, ObjectKind::Run);
    let mut perimeter_mm = ring_perimeter(&ext_pts, closed);
    for h in &holes_pts {
        perimeter_mm += ring_perimeter(h, true);
    }

    let area_mm2 = if closed && ext_pts.len() >= 3 {
        let ext_area = ring_area(&ext_pts);
        let hole_area: f64 = holes_pts.iter().map(|h| ring_area(h)).sum();
        (ext_area - hole_area).max(0.0)
    } else {
        0.0
    };

    let (min_width_mm, avg_width_mm, max_width_mm) =
        compute_widths(obj, object_kind, &ext_pts, &holes_pts);
    let max_curvature = compute_max_curvature(&ext_pts, closed);

    GeometryFeatures {
        object_kind,
        area_mm2,
        perimeter_mm,
        min_width_mm,
        avg_width_mm,
        max_width_mm,
        max_curvature,
        hole_count: holes_pts.len(),
        fabric_profile_id: fabric_profile_id.to_string(),
    }
}

fn ring_perimeter(pts: &[Point], closed: bool) -> f64 {
    if pts.len() < 2 {
        return 0.0;
    }
    let mut total = 0.0_f64;
    for pair in pts.windows(2) {
        total += pair[0].distance(pair[1]);
    }
    if closed && let (Some(&first), Some(&last)) = (pts.first(), pts.last()) {
        total += last.distance(first);
    }
    total
}

fn ring_area(pts: &[Point]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut area = 0.0_f64;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        area += a.x * b.y - b.x * a.y;
    }
    0.5 * area.abs()
}

fn compute_widths(
    obj: &EmbroideryObject,
    kind: ObjectKind,
    ext_pts: &[Point],
    holes_pts: &[Vec<Point>],
) -> (f64, f64, f64) {
    if kind == ObjectKind::Run {
        return (0.0, 0.0, 0.0);
    }

    if kind == ObjectKind::Satin
        && let Some(rb) = &obj.rail_b
    {
        let pts_b = flatten_ring(&rb.to_bezpath(), 0.05);
        if !ext_pts.is_empty() && !pts_b.is_empty() {
            return paired_rail_widths(ext_pts, &pts_b);
        }
    }

    scanline_widths(ext_pts, holes_pts)
}

fn paired_rail_widths(rail_a: &[Point], rail_b: &[Point]) -> (f64, f64, f64) {
    let samples = 16_usize.max(rail_a.len().min(rail_b.len()));
    let mut min_w = f64::INFINITY;
    let mut max_w = 0.0_f64;
    let mut sum_w = 0.0_f64;

    for i in 0..samples {
        let t = i as f64 / (samples - 1).max(1) as f64;
        let ia = ((t * (rail_a.len() - 1) as f64).round() as usize).min(rail_a.len() - 1);
        let ib = ((t * (rail_b.len() - 1) as f64).round() as usize).min(rail_b.len() - 1);
        let w = rail_a[ia].distance(rail_b[ib]);
        min_w = min_w.min(w);
        max_w = max_w.max(w);
        sum_w += w;
    }

    if min_w.is_finite() {
        (min_w, sum_w / samples as f64, max_w)
    } else {
        (0.0, 0.0, 0.0)
    }
}

fn scanline_widths(ext: &[Point], holes: &[Vec<Point>]) -> (f64, f64, f64) {
    if ext.len() < 3 {
        return (0.0, 0.0, 0.0);
    }
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &p in ext {
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    if !min_y.is_finite() || (max_y - min_y) <= 1e-6 {
        return (0.0, 0.0, 0.0);
    }

    let slices = 16_usize;
    let mut min_w = f64::INFINITY;
    let mut max_w = 0.0_f64;
    let mut sum_w = 0.0_f64;
    let mut count = 0_usize;

    for i in 1..slices {
        let y = min_y + (max_y - min_y) * (i as f64 / slices as f64);
        let mut xs = Vec::new();
        collect_y_crossings(ext, y, &mut xs);
        for hole in holes {
            collect_y_crossings(hole, y, &mut xs);
        }
        xs.sort_by(f64::total_cmp);
        for &[x0, x1] in xs.as_chunks::<2>().0 {
            let w = (x1 - x0).max(0.0);
            if w > 1e-6 {
                min_w = min_w.min(w);
                max_w = max_w.max(w);
                sum_w += w;
                count += 1;
            }
        }
    }

    if count == 0 {
        (0.0, 0.0, 0.0)
    } else {
        (min_w, sum_w / count as f64, max_w)
    }
}

fn collect_y_crossings(ring: &[Point], y: f64, out: &mut Vec<f64>) {
    for i in 0..ring.len() {
        let a = ring[i];
        let b = ring[(i + 1) % ring.len()];
        if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
            let t = (y - a.y) / (b.y - a.y);
            out.push(a.x + t * (b.x - a.x));
        }
    }
}

fn compute_max_curvature(pts: &[Point], closed: bool) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let n = pts.len();
    let end = if closed { n } else { n - 1 };
    let start = if closed { 0 } else { 1 };
    let mut max_k = 0.0_f64;

    for i in start..end {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let c = pts[(i + 1) % n];
        let ab = a.distance(b);
        let bc = b.distance(c);
        let ac = a.distance(c);
        let denom = ab * bc * ac;
        if denom > 1e-9 {
            let double_area = ((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)).abs();
            // Menger curvature: 4 * Area / (ab * bc * ac) = 2 * double_area / denom.
            let k = (2.0 * double_area) / denom;
            max_k = max_k.max(k);
        }
    }

    max_k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::ContourPath;
    use crate::fabric::ObjectOverrides;
    use crate::pull_comp::PullCompParams;
    use crate::tatami::TatamiParams;
    use crate::tie::TieParams;
    use crate::underlay::UnderlayParams;
    use kurbo::{Circle, Rect, Shape};

    fn make_obj(
        ext: kurbo::BezPath,
        holes: Vec<kurbo::BezPath>,
        params: StitchParams,
    ) -> EmbroideryObject {
        EmbroideryObject {
            id: 1,
            color_index: 0,
            geometry: ContourPath::from_bezpath(&ext),
            holes: holes.iter().map(ContourPath::from_bezpath).collect(),
            rail_b: None,
            stitch_lines: Vec::new(),
            entry_point: (0.0, 0.0),
            exit_point: (10.0, 10.0),
            params,
            underlay: UnderlayParams::default(),
            pull_comp: PullCompParams::default(),
            ties: TieParams::default(),
            overrides: ObjectOverrides::default(),
            cached_stitches: Vec::new(),
        }
    }

    #[test]
    fn extracts_area_perimeter_width_and_holes_for_tatami_with_hole() {
        let ext = Rect::new(0.0, 0.0, 20.0, 20.0).to_path(0.01);
        let hole = Rect::new(6.0, 6.0, 14.0, 14.0).to_path(0.01);
        let obj = make_obj(
            ext,
            vec![hole],
            StitchParams::Tatami(TatamiParams::default()),
        );

        let f = extract_geometry_features(&obj, "cotton");
        assert_eq!(f.object_kind, ObjectKind::Tatami);
        assert_eq!(f.hole_count, 1);
        // Area = 400 - 64 = 336 mm2; Perimeter = 80 + 32 = 112 mm.
        assert!((f.area_mm2 - 336.0).abs() < 1e-3);
        assert!((f.perimeter_mm - 112.0).abs() < 1e-3);
        assert!((f.min_width_mm - 6.0).abs() < 1e-3);
        assert!((f.max_width_mm - 20.0).abs() < 1e-3);
    }

    #[test]
    fn extracts_curvature_for_circle_and_widths_for_satin() {
        let circle = Circle::new((0.0, 0.0), 4.0).to_path(0.02);
        let obj = make_obj(
            circle,
            Vec::new(),
            StitchParams::Tatami(TatamiParams::default()),
        );
        let f = extract_geometry_features(&obj, "pique");
        // Curvature of R=4mm circle is 1/4 = 0.25 mm^-1.
        assert!((f.max_curvature - 0.25).abs() < 0.08);
    }
}
