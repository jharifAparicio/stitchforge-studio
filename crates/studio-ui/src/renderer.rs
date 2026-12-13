//! High-performance 2D/3D stitch canvas renderer (`Technical` & `TrueView` modes).

use core_geom::StitchCommand;
use iced::mouse;
use iced::widget::canvas::{self, Action, Cache, Frame, Geometry, LineCap, LineDash, Path, Stroke};
use iced::{Color, Event, Point, Rectangle, Renderer, Size, Theme, Vector};

use crate::camera::ViewportCamera;
pub use crate::canvas_grid::BackdropState;
use crate::canvas_grid::{draw_backdrop_grid, draw_grid_and_rulers, draw_measure_overlay};
use crate::digitizing::{ActiveTool, DigitizedShape, DigitizingDraft, NodeKind};
use crate::reshape::draw_digitizing_overlay;

pub const THREAD_COLORS: [Color; 8] = [
    Color::from_rgb(0.24, 0.56, 0.98),
    Color::from_rgb(0.94, 0.30, 0.32),
    Color::from_rgb(0.22, 0.78, 0.48),
    Color::from_rgb(0.96, 0.68, 0.18),
    Color::from_rgb(0.68, 0.42, 0.96),
    Color::from_rgb(0.16, 0.78, 0.86),
    Color::from_rgb(0.92, 0.34, 0.68),
    Color::from_rgb(0.86, 0.88, 0.92),
];

/// Rendering mode for stitches in the viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    /// Crisp 2D vector stitch lines, needle penetration dots, dashed jumps, and trims (`.`).
    Technical,
    /// 3D shaded thread simulation with drop-shadow and specular core (`T`).
    #[default]
    TrueView,
}

/// State of the interactive Measure (`M`) tool.
#[derive(Debug, Clone, Copy, Default)]
pub struct MeasureState {
    pub active: bool,
    pub anchor_mm: Option<(f64, f64)>,
    pub hover_mm: Option<(f64, f64)>,
}

/// State of the stitch sequence player (`Shift+R`).
#[derive(Debug, Clone, Copy)]
pub struct PlayerState {
    pub active: bool,
    pub playing: bool,
    pub visible_commands: usize,
    pub speed_per_tick: usize,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            active: false,
            playing: false,
            visible_commands: usize::MAX,
            speed_per_tick: 12,
        }
    }
}

/// Internal interaction state persisted by the Iced `Canvas`.
#[derive(Debug, Default)]
pub struct CanvasInteraction {
    panning: bool,
    last_cursor: Option<Point>,
}

/// Messages emitted by canvas pointer interactions.
#[derive(Debug, Clone)]
pub enum CanvasEventMsg {
    ZoomAt {
        cursor_px: Point,
        bounds: Size,
        factor: f64,
    },
    PanBy(Vector),
    CursorMoved {
        pos_px: Point,
        bounds: Size,
    },
    MeasureClick {
        pos_px: Point,
        bounds: Size,
    },
    DigitizeClick {
        pos_px: Point,
        bounds: Size,
        kind: NodeKind,
    },
    ReshapePress {
        pos_px: Point,
        bounds: Size,
    },
    ReshapeRelease,
}

/// Iced `canvas::Program` rendering the grid, backdrop, stitches, and overlays.
pub struct StitchCanvas<'a> {
    pub cache: &'a Cache,
    pub camera: &'a ViewportCamera,
    pub hoop_mm: (f64, f64),
    pub commands: &'a [StitchCommand],
    pub ghost_stitches: &'a [StitchCommand],
    pub view_mode: ViewMode,
    pub active_tool: ActiveTool,
    pub measure: &'a MeasureState,
    pub player: &'a PlayerState,
    pub backdrop: &'a BackdropState,
    pub draft: &'a DigitizingDraft,
    pub reshape_shape: Option<&'a DigitizedShape>,
}

impl<Message> canvas::Program<Message> for StitchCanvas<'_>
where
    Message: From<CanvasEventMsg>,
{
    type State = CanvasInteraction;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let Event::Mouse(mouse_event) = event else {
            return None;
        };

        let cursor_pos = cursor.position_in(bounds);

        match *mouse_event {
            mouse::Event::WheelScrolled { delta } => {
                let pos = cursor_pos?;
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y / 24.0,
                };
                let factor = if y > 0.0 { 1.15 } else { 1.0 / 1.15 };
                Some(
                    Action::publish(Message::from(CanvasEventMsg::ZoomAt {
                        cursor_px: pos,
                        bounds: bounds.size(),
                        factor,
                    }))
                    .and_capture(),
                )
            }
            mouse::Event::ButtonPressed(mouse::Button::Middle) => {
                if let Some(pos) = cursor_pos {
                    state.panning = true;
                    state.last_cursor = Some(pos);
                    return Some(Action::capture());
                }
                None
            }
            mouse::Event::ButtonPressed(mouse::Button::Right) => {
                let pos = cursor_pos?;
                if self.active_tool == ActiveTool::Digitize {
                    return Some(
                        Action::publish(Message::from(CanvasEventMsg::DigitizeClick {
                            pos_px: pos,
                            bounds: bounds.size(),
                            kind: NodeKind::Smooth,
                        }))
                        .and_capture(),
                    );
                }
                state.panning = true;
                state.last_cursor = Some(pos);
                Some(Action::capture())
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let pos = cursor_pos?;
                match self.active_tool {
                    ActiveTool::Measure => {
                        return Some(
                            Action::publish(Message::from(CanvasEventMsg::MeasureClick {
                                pos_px: pos,
                                bounds: bounds.size(),
                            }))
                            .and_capture(),
                        );
                    }
                    ActiveTool::Digitize => {
                        return Some(
                            Action::publish(Message::from(CanvasEventMsg::DigitizeClick {
                                pos_px: pos,
                                bounds: bounds.size(),
                                kind: NodeKind::Corner,
                            }))
                            .and_capture(),
                        );
                    }
                    ActiveTool::Reshape => {
                        return Some(
                            Action::publish(Message::from(CanvasEventMsg::ReshapePress {
                                pos_px: pos,
                                bounds: bounds.size(),
                            }))
                            .and_capture(),
                        );
                    }
                    ActiveTool::Select => {}
                }
                state.panning = true;
                state.last_cursor = Some(pos);
                Some(Action::capture())
            }
            mouse::Event::ButtonReleased(
                mouse::Button::Left | mouse::Button::Middle | mouse::Button::Right,
            ) => {
                let was_panning = state.panning;
                state.panning = false;
                state.last_cursor = None;
                if !was_panning && self.active_tool == ActiveTool::Reshape {
                    return Some(Action::publish(Message::from(
                        CanvasEventMsg::ReshapeRelease,
                    )));
                }
                None
            }
            mouse::Event::CursorMoved { .. } => {
                let pos = cursor_pos?;
                if state.panning
                    && let Some(prev) = state.last_cursor
                {
                    let delta = pos - prev;
                    state.last_cursor = Some(pos);
                    return Some(
                        Action::publish(Message::from(CanvasEventMsg::PanBy(delta))).and_capture(),
                    );
                }
                Some(Action::publish(Message::from(
                    CanvasEventMsg::CursorMoved {
                        pos_px: pos,
                        bounds: bounds.size(),
                    },
                )))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let size = bounds.size();
        let base_geom = self.cache.draw(renderer, size, |frame| {
            draw_grid_and_rulers(frame, self.camera, size, self.hoop_mm);
            draw_backdrop_grid(frame, self.camera, size, self.backdrop);
            draw_stitches(
                frame,
                self.camera,
                size,
                self.commands,
                self.view_mode,
                self.player,
            );
        });

        let has_measure = self.measure.active
            && self.measure.anchor_mm.is_some()
            && self.measure.hover_mm.is_some();
        let has_digitizing_overlay = !self.draft.nodes.is_empty() || self.reshape_shape.is_some();
        let has_ghost = !self.ghost_stitches.is_empty();

        if has_measure || has_digitizing_overlay || has_ghost {
            let mut overlay = Frame::new(renderer, size);
            if has_ghost {
                draw_ghost_preview(&mut overlay, self.camera, size, self.ghost_stitches);
            }
            if let (Some(a), Some(b)) = (self.measure.anchor_mm, self.measure.hover_mm)
                && self.measure.active
            {
                draw_measure_overlay(&mut overlay, self.camera, size, a, b);
            }
            draw_digitizing_overlay(
                &mut overlay,
                self.camera,
                size,
                self.draft,
                self.reshape_shape,
            );
            return vec![base_geom, overlay.into_geometry()];
        }

        vec![base_geom]
    }

    fn mouse_interaction(
        &self,
        state: &Self::State,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.panning {
            mouse::Interaction::Grabbing
        } else if matches!(
            self.active_tool,
            ActiveTool::Measure | ActiveTool::Digitize | ActiveTool::Reshape
        ) && cursor.is_over(bounds)
        {
            mouse::Interaction::Crosshair
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

fn draw_ghost_preview(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    ghost_stitches: &[StitchCommand],
) {
    let ghost_stroke = Stroke {
        style: canvas::Style::Solid(Color::from_rgba(0.18, 0.92, 0.88, 0.35)),
        width: 1.4,
        line_cap: LineCap::Round,
        line_dash: LineDash {
            segments: &[3.0, 2.0],
            offset: 0,
        },
        ..Stroke::default()
    };

    let mut cur_mm = (0.0_f64, 0.0_f64);
    for &cmd in ghost_stitches {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                let p1 = cam.world_to_screen(cur_mm, size);
                let p2 = cam.world_to_screen((x, y), size);
                frame.stroke(&Path::line(p1, p2), ghost_stroke);
                cur_mm = (x, y);
            }
            StitchCommand::Jump(x, y) => {
                cur_mm = (x, y);
            }
            _ => {}
        }
    }
}

fn draw_stitches(
    frame: &mut Frame,
    cam: &ViewportCamera,
    size: Size,
    commands: &[StitchCommand],
    mode: ViewMode,
    player: &PlayerState,
) {
    let limit = if player.active {
        player.visible_commands.min(commands.len())
    } else {
        commands.len()
    };

    let mut cur_mm = (0.0_f64, 0.0_f64);
    let mut color_idx = 0_usize;
    let thread_px = (0.34 * cam.zoom_px_per_mm as f32).clamp(1.2, 6.5);

    let jump_stroke = Stroke {
        style: canvas::Style::Solid(Color::from_rgba(0.65, 0.70, 0.78, 0.45)),
        width: 1.0,
        line_dash: LineDash {
            segments: &[4.0, 3.0],
            offset: 0,
        },
        ..Stroke::default()
    };

    for &cmd in &commands[..limit] {
        match cmd {
            StitchCommand::Stitch(x, y) => {
                let p1 = cam.world_to_screen(cur_mm, size);
                let p2 = cam.world_to_screen((x, y), size);
                let seg = Path::line(p1, p2);
                let base_color = THREAD_COLORS[color_idx % THREAD_COLORS.len()];

                match mode {
                    ViewMode::Technical => {
                        frame.stroke(
                            &seg,
                            Stroke::default()
                                .with_color(base_color)
                                .with_width(1.4)
                                .with_line_cap(LineCap::Round),
                        );
                        if cam.zoom_px_per_mm >= 4.0 {
                            frame.fill(&Path::circle(p2, 1.8), Color::from_rgb(0.95, 0.97, 1.0));
                        }
                    }
                    ViewMode::TrueView => {
                        // Subtle drop shadow + full thread body + specular core highlight.
                        let shadow = Path::line(
                            Point::new(p1.x + 0.8, p1.y + 1.0),
                            Point::new(p2.x + 0.8, p2.y + 1.0),
                        );
                        frame.stroke(
                            &shadow,
                            Stroke::default()
                                .with_color(Color::from_rgba(0.0, 0.0, 0.0, 0.40))
                                .with_width(thread_px * 1.15)
                                .with_line_cap(LineCap::Round),
                        );
                        frame.stroke(
                            &seg,
                            Stroke::default()
                                .with_color(base_color)
                                .with_width(thread_px)
                                .with_line_cap(LineCap::Round),
                        );
                        if thread_px >= 2.0 {
                            let highlight = Color::from_rgba(
                                (base_color.r + 0.35).min(1.0),
                                (base_color.g + 0.35).min(1.0),
                                (base_color.b + 0.35).min(1.0),
                                0.55,
                            );
                            frame.stroke(
                                &seg,
                                Stroke::default()
                                    .with_color(highlight)
                                    .with_width((thread_px * 0.35).max(0.8))
                                    .with_line_cap(LineCap::Round),
                            );
                        }
                    }
                }
                cur_mm = (x, y);
            }
            StitchCommand::Jump(x, y) => {
                if mode == ViewMode::Technical {
                    let p1 = cam.world_to_screen(cur_mm, size);
                    let p2 = cam.world_to_screen((x, y), size);
                    frame.stroke(&Path::line(p1, p2), jump_stroke);
                }
                cur_mm = (x, y);
            }
            StitchCommand::Trim => {
                if mode == ViewMode::Technical {
                    let p = cam.world_to_screen(cur_mm, size);
                    let r = 4.0;
                    let s = Stroke::default()
                        .with_color(Color::from_rgb(0.95, 0.25, 0.25))
                        .with_width(1.4);
                    frame.stroke(
                        &Path::line(Point::new(p.x - r, p.y - r), Point::new(p.x + r, p.y + r)),
                        s,
                    );
                    frame.stroke(
                        &Path::line(Point::new(p.x - r, p.y + r), Point::new(p.x + r, p.y - r)),
                        s,
                    );
                }
            }
            StitchCommand::ColorChange(idx) => {
                color_idx = idx;
            }
            StitchCommand::Stop | StitchCommand::End => {}
        }
    }
}
