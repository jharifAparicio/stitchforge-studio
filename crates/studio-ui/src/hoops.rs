//! Standard embroidery hoop presets, Auto-Hoop selection, and Auto Start/End centering.

use core_geom::StitchBounds;

use crate::digitizing::DigitizedShape;

/// An embroidery machine hoop dimension preset in millimeters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoopPreset {
    pub name: &'static str,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// Standard commercial hoop sizes ordered from smallest to largest.
pub const STANDARD_HOOPS: [HoopPreset; 4] = [
    HoopPreset {
        name: "100x100 mm",
        width_mm: 100.0,
        height_mm: 100.0,
    },
    HoopPreset {
        name: "130x180 mm",
        width_mm: 130.0,
        height_mm: 180.0,
    },
    HoopPreset {
        name: "200x200 mm",
        width_mm: 200.0,
        height_mm: 200.0,
    },
    HoopPreset {
        name: "200x300 mm",
        width_mm: 200.0,
        height_mm: 300.0,
    },
];

/// Selects the smallest standard hoop capable of fitting `bounds` with a `4 mm` safety margin.
#[must_use]
pub fn auto_select_hoop(bounds: StitchBounds) -> HoopPreset {
    let req_w = bounds.width() + 4.0;
    let req_h = bounds.height() + 4.0;

    for hoop in STANDARD_HOOPS {
        if hoop.width_mm >= req_w && hoop.height_mm >= req_h {
            return hoop;
        }
    }
    STANDARD_HOOPS[STANDARD_HOOPS.len() - 1]
}

/// Centers all digitized objects around `(0, 0)` and sets Start/End anchors to the hoop center.
/// Returns the `(dx, dy)` translation applied in millimeters.
pub fn auto_center_start_end(shapes: &mut [DigitizedShape]) -> (f64, f64) {
    if shapes.is_empty() {
        return (0.0, 0.0);
    }

    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for shape in shapes.iter() {
        for n in &shape.nodes {
            min_x = min_x.min(n.pos.0);
            max_x = max_x.max(n.pos.0);
            min_y = min_y.min(n.pos.1);
            max_y = max_y.max(n.pos.1);
        }
    }

    if !min_x.is_finite() {
        return (0.0, 0.0);
    }

    let dx = -0.5 * (min_x + max_x);
    let dy = -0.5 * (min_y + max_y);

    for shape in shapes.iter_mut() {
        for n in &mut shape.nodes {
            n.pos.0 += dx;
            n.pos.1 += dy;
            n.handle_in.0 += dx;
            n.handle_in.1 += dy;
            n.handle_out.0 += dx;
            n.handle_out.1 += dy;
        }
        shape.entry_mm.0 += dx;
        shape.entry_mm.1 += dy;
        shape.exit_mm.0 += dx;
        shape.exit_mm.1 += dy;
    }

    if let Some(first) = shapes.first_mut() {
        first.entry_mm = (0.0, 0.0);
    }
    if let Some(last) = shapes.last_mut() {
        last.exit_mm = (0.0, 0.0);
    }

    (dx, dy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digitizing::{DigitizeNode, NodeKind, ObjectStitchType};

    #[test]
    fn auto_select_hoop_picks_smallest_fitting_preset() {
        let small = StitchBounds {
            min_x: -30.0,
            max_x: 30.0,
            min_y: -25.0,
            max_y: 25.0,
        };
        assert_eq!(auto_select_hoop(small), STANDARD_HOOPS[0]);

        let medium = StitchBounds {
            min_x: -55.0,
            max_x: 55.0,
            min_y: -70.0,
            max_y: 70.0,
        };
        assert_eq!(auto_select_hoop(medium), STANDARD_HOOPS[1]);
    }

    #[test]
    fn auto_center_start_end_centers_design_at_origin() {
        let nodes = vec![
            DigitizeNode::new((10.0, 20.0), NodeKind::Corner),
            DigitizeNode::new((30.0, 20.0), NodeKind::Corner),
            DigitizeNode::new((30.0, 40.0), NodeKind::Corner),
        ];
        let mut shapes = vec![DigitizedShape::from_draft(
            1,
            0,
            ObjectStitchType::Tatami,
            nodes,
            true,
        )];

        auto_center_start_end(&mut shapes);
        // Original bbox [10..30] x [20..40] -> center (20, 30) -> translated by (-20, -30).
        assert!((shapes[0].nodes[0].pos.0 - (-10.0)).abs() < 1e-9);
        assert!((shapes[0].nodes[0].pos.1 - (-10.0)).abs() < 1e-9);
        assert_eq!(shapes[0].entry_mm, (0.0, 0.0));
        assert_eq!(shapes[0].exit_mm, (0.0, 0.0));
    }
}
