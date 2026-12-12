//! 2D millimeter viewport camera with cursor-centered zoom, panning, and bounds fitting.

use iced::{Point, Size, Vector};

/// Minimum zoom level in pixels per millimeter.
pub const MIN_ZOOM_PX_PER_MM: f64 = 0.5;

/// Maximum zoom level in pixels per millimeter.
pub const MAX_ZOOM_PX_PER_MM: f64 = 120.0;

/// 2D orthographic camera operating in millimeter world coordinates (`+Y` up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportCamera {
    /// World coordinate in millimeters positioned at the center of the viewport.
    pub center_mm: (f64, f64),
    /// Scale factor in screen pixels per millimeter.
    pub zoom_px_per_mm: f64,
}

impl Default for ViewportCamera {
    fn default() -> Self {
        Self {
            center_mm: (0.0, 0.0),
            zoom_px_per_mm: 8.0,
        }
    }
}

impl ViewportCamera {
    /// Converts a world coordinate `(x_mm, y_mm)` (`+Y` up) to screen pixels (`+Y` down).
    #[must_use]
    pub fn world_to_screen(&self, pt_mm: (f64, f64), viewport: Size) -> Point {
        let half_w = f64::from(viewport.width) * 0.5;
        let half_h = f64::from(viewport.height) * 0.5;
        let sx = half_w + (pt_mm.0 - self.center_mm.0) * self.zoom_px_per_mm;
        let sy = half_h - (pt_mm.1 - self.center_mm.1) * self.zoom_px_per_mm;
        Point::new(sx as f32, sy as f32)
    }

    /// Converts a screen pixel coordinate (`+Y` down) back to world millimeters (`+Y` up).
    #[must_use]
    pub fn screen_to_world(&self, pt_px: Point, viewport: Size) -> (f64, f64) {
        let half_w = f64::from(viewport.width) * 0.5;
        let half_h = f64::from(viewport.height) * 0.5;
        let wx = self.center_mm.0 + (f64::from(pt_px.x) - half_w) / self.zoom_px_per_mm;
        let wy = self.center_mm.1 - (f64::from(pt_px.y) - half_h) / self.zoom_px_per_mm;
        (wx, wy)
    }

    /// Zooms by `factor` while keeping the world millimeter point under `cursor_px` stationary.
    pub fn zoom_at(&mut self, cursor_px: Point, viewport: Size, factor: f64) {
        if factor <= 0.0 || !factor.is_finite() {
            return;
        }
        let world_before = self.screen_to_world(cursor_px, viewport);
        self.zoom_px_per_mm =
            (self.zoom_px_per_mm * factor).clamp(MIN_ZOOM_PX_PER_MM, MAX_ZOOM_PX_PER_MM);

        let half_w = f64::from(viewport.width) * 0.5;
        let half_h = f64::from(viewport.height) * 0.5;
        self.center_mm.0 = world_before.0 - (f64::from(cursor_px.x) - half_w) / self.zoom_px_per_mm;
        self.center_mm.1 = world_before.1 + (f64::from(cursor_px.y) - half_h) / self.zoom_px_per_mm;
    }

    /// Pans the camera by a screen-space pixel delta.
    pub fn pan_by_pixels(&mut self, delta_px: Vector) {
        self.center_mm.0 -= f64::from(delta_px.x) / self.zoom_px_per_mm;
        self.center_mm.1 += f64::from(delta_px.y) / self.zoom_px_per_mm;
    }

    /// Centers and zooms the camera to fit a millimeter bounding box inside `viewport`.
    pub fn fit_bounds(&mut self, min_x: f64, max_x: f64, min_y: f64, max_y: f64, viewport: Size) {
        let w = (max_x - min_x).max(10.0);
        let h = (max_y - min_y).max(10.0);
        self.center_mm = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);

        let avail_w = (f64::from(viewport.width) * 0.80).max(100.0);
        let avail_h = (f64::from(viewport.height) * 0.80).max(100.0);
        let zoom_x = avail_w / w;
        let zoom_y = avail_h / h;
        self.zoom_px_per_mm = zoom_x
            .min(zoom_y)
            .clamp(MIN_ZOOM_PX_PER_MM, MAX_ZOOM_PX_PER_MM);
    }

    /// Returns a human-readable grid major step in millimeters for the current zoom.
    #[must_use]
    pub fn grid_step_mm(&self) -> f64 {
        let px_per_10mm = self.zoom_px_per_mm * 10.0;
        if px_per_10mm < 35.0 {
            50.0
        } else if px_per_10mm < 90.0 {
            10.0
        } else if px_per_10mm < 250.0 {
            5.0
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_world_conversions_round_trip() {
        let cam = ViewportCamera {
            center_mm: (12.5, -4.0),
            zoom_px_per_mm: 10.0,
        };
        let viewport = Size::new(1000.0, 800.0);
        let world = (25.3, 14.7);
        let screen = cam.world_to_screen(world, viewport);
        let back = cam.screen_to_world(screen, viewport);

        assert!((back.0 - world.0).abs() < 1e-4);
        assert!((back.1 - world.1).abs() < 1e-4);
    }

    #[test]
    fn zoom_at_keeps_cursor_world_point_stationary() {
        let mut cam = ViewportCamera::default();
        let viewport = Size::new(1200.0, 800.0);
        let cursor = Point::new(780.0, 260.0);
        let before = cam.screen_to_world(cursor, viewport);

        cam.zoom_at(cursor, viewport, 1.8);
        let after = cam.screen_to_world(cursor, viewport);

        assert!((before.0 - after.0).abs() < 1e-4);
        assert!((before.1 - after.1).abs() < 1e-4);
    }
}
