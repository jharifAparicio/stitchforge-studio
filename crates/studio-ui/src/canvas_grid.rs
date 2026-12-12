//! Millimeter grid, rulers, hoop frame, dimmed backdrop image, and Measure tool overlay.

use iced::widget::canvas::{Frame, Path, Stroke, Text};
use iced::{Color, Point, Size};

use crate::camera::ViewportCamera;

/// Draws the background, millimeter grid, active hoop outline, and edge rulers.
pub fn draw_grid_and_rulers(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    hoop_mm: (f64, f64),
) {
    // Dark workshop background
    frame.fill_rectangle(Point::ORIGIN, size, Color::from_rgb(0.09, 0.10, 0.12));

    let step_mm = cam.grid_step_mm();
    let tl = cam.screen_to_world(Point::ORIGIN, size);
    let br = cam.screen_to_world(Point::new(size.width, size.height), size);
    let min_x = (tl.0.min(br.0) / step_mm).floor() * step_mm;
    let max_x = (tl.0.max(br.0) / step_mm).ceil() * step_mm;
    let min_y = (tl.1.min(br.1) / step_mm).floor() * step_mm;
    let max_y = (tl.1.max(br.1) / step_mm).ceil() * step_mm;

    let grid_stroke = Stroke::default()
        .with_color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))
        .with_width(1.0);

    let mut x = min_x;
    while x <= max_x {
        let p = cam.world_to_screen((x, 0.0), size);
        let line = Path::line(Point::new(p.x, 0.0), Point::new(p.x, size.height));
        frame.stroke(&line, grid_stroke);
        x += step_mm;
    }

    let mut y = min_y;
    while y <= max_y {
        let p = cam.world_to_screen((0.0, y), size);
        let line = Path::line(Point::new(0.0, p.y), Point::new(size.width, p.y));
        frame.stroke(&line, grid_stroke);
        y += step_mm;
    }

    // Origin axes
    let origin = cam.world_to_screen((0.0, 0.0), size);
    let axis_stroke = Stroke::default()
        .with_color(Color::from_rgba(0.35, 0.65, 1.0, 0.25))
        .with_width(1.2);
    frame.stroke(
        &Path::line(Point::new(0.0, origin.y), Point::new(size.width, origin.y)),
        axis_stroke,
    );
    frame.stroke(
        &Path::line(Point::new(origin.x, 0.0), Point::new(origin.x, size.height)),
        axis_stroke,
    );

    // Active hoop outline centered at (0, 0)
    let half_hw = hoop_mm.0 * 0.5;
    let half_hh = hoop_mm.1 * 0.5;
    let hoop_tl = cam.world_to_screen((-half_hw, half_hh), size);
    let hoop_br = cam.world_to_screen((half_hw, -half_hh), size);
    let hoop_rect = Path::rounded_rectangle(
        hoop_tl,
        Size::new(
            (hoop_br.x - hoop_tl.x).max(1.0),
            (hoop_br.y - hoop_tl.y).max(1.0),
        ),
        8.0.into(),
    );
    frame.stroke(
        &hoop_rect,
        Stroke::default()
            .with_color(Color::from_rgba(0.95, 0.72, 0.25, 0.45))
            .with_width(1.5),
    );

    draw_rulers(frame, cam, size, step_mm, min_x, max_x, min_y, max_y);
}

#[allow(clippy::too_many_arguments)]
fn draw_rulers(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    step_mm: f64,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
) {
    let ruler_bg = Color::from_rgba(0.05, 0.06, 0.08, 0.85);
    frame.fill_rectangle(Point::ORIGIN, Size::new(size.width, 20.0), ruler_bg);
    frame.fill_rectangle(Point::ORIGIN, Size::new(34.0, size.height), ruler_bg);

    let tick_stroke = Stroke::default()
        .with_color(Color::from_rgba(0.8, 0.85, 0.9, 0.45))
        .with_width(1.0);
    let label_color = Color::from_rgb(0.68, 0.73, 0.80);

    let mut x = min_x;
    while x <= max_x {
        let sx = cam.world_to_screen((x, 0.0), size).x;
        if sx > 36.0 && sx < size.width - 10.0 {
            frame.stroke(
                &Path::line(Point::new(sx, 14.0), Point::new(sx, 20.0)),
                tick_stroke,
            );
            frame.fill_text(Text {
                content: format!("{x:.0}"),
                position: Point::new(sx + 2.0, 3.0),
                color: label_color,
                size: 10.0.into(),
                ..Text::default()
            });
        }
        x += step_mm;
    }

    let mut y = min_y;
    while y <= max_y {
        let sy = cam.world_to_screen((0.0, y), size).y;
        if sy > 22.0 && sy < size.height - 10.0 {
            frame.stroke(
                &Path::line(Point::new(28.0, sy), Point::new(34.0, sy)),
                tick_stroke,
            );
            frame.fill_text(Text {
                content: format!("{y:.0}"),
                position: Point::new(3.0, sy - 6.0),
                color: label_color,
                size: 10.0.into(),
                ..Text::default()
            });
        }
        y += step_mm;
    }
}

/// Dimmed reference backdrop image (`D`).
#[derive(Debug, Clone)]
pub struct BackdropState {
    pub visible: bool,
    pub opacity: f32,
    pub cols: usize,
    pub rows: usize,
    pub pixels: Vec<Color>,
    pub width_mm: f64,
    pub height_mm: f64,
}

impl Default for BackdropState {
    fn default() -> Self {
        Self {
            visible: false,
            opacity: 0.35,
            cols: 0,
            rows: 0,
            pixels: Vec::new(),
            width_mm: 60.0,
            height_mm: 60.0,
        }
    }
}

/// Draws a dimmed reference backdrop image centered at `(0, 0)` in world millimeters.
pub fn draw_backdrop_grid(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    backdrop: &BackdropState,
) {
    if !backdrop.visible
        || backdrop.cols == 0
        || backdrop.rows == 0
        || backdrop.pixels.len() < backdrop.cols * backdrop.rows
    {
        return;
    }
    let cell_w_mm = backdrop.width_mm / backdrop.cols as f64;
    let cell_h_mm = backdrop.height_mm / backdrop.rows as f64;
    let start_x = -backdrop.width_mm * 0.5;
    let start_y = backdrop.height_mm * 0.5;

    for r in 0..backdrop.rows {
        for c in 0..backdrop.cols {
            let color = backdrop.pixels[r * backdrop.cols + c];
            let x0 = start_x + c as f64 * cell_w_mm;
            let y0 = start_y - r as f64 * cell_h_mm;
            let tl = cam.world_to_screen((x0, y0), size);
            let br = cam.world_to_screen((x0 + cell_w_mm, y0 - cell_h_mm), size);
            let w = (br.x - tl.x).max(0.5);
            let h = (br.y - tl.y).max(0.5);
            frame.fill_rectangle(
                tl,
                Size::new(w, h),
                Color::from_rgba(color.r, color.g, color.b, color.a * backdrop.opacity),
            );
        }
    }
}

/// Draws the interactive Measure (`M`) ruler line and distance readout overlay.
pub fn draw_measure_overlay(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    anchor: (f64, f64),
    end: (f64, f64),
) {
    let p1 = cam.world_to_screen(anchor, size);
    let p2 = cam.world_to_screen(end, size);
    let accent = Color::from_rgb(0.22, 0.85, 0.65);

    frame.stroke(
        &Path::line(p1, p2),
        Stroke::default().with_color(accent).with_width(2.0),
    );
    frame.fill(&Path::circle(p1, 4.0), accent);
    frame.fill(&Path::circle(p2, 4.0), accent);

    let dx = end.0 - anchor.0;
    let dy = end.1 - anchor.1;
    let dist = dx.hypot(dy);
    let mid = Point::new((p1.x + p2.x) * 0.5 + 8.0, (p1.y + p2.y) * 0.5 - 18.0);

    frame.fill_rectangle(
        Point::new(mid.x - 4.0, mid.y - 2.0),
        Size::new(155.0, 20.0),
        Color::from_rgba(0.05, 0.08, 0.12, 0.90),
    );
    frame.fill_text(Text {
        content: format!("{dist:.2} mm (dx:{dx:.1}, dy:{dy:.1})"),
        position: mid,
        color: accent,
        size: 12.0.into(),
        ..Text::default()
    });
}
