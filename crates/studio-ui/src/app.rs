//! Main `StudioApp` state, workshop keyboard shortcuts, and toolbar/status layout.

use std::time::{Duration, Instant};

use core_geom::{StitchBounds, StitchCommand};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::{button, canvas, column, container, row, text};
use iced::{Alignment, Color, Element, Length, Size, Subscription, time};

use crate::camera::ViewportCamera;
use crate::renderer::{
    BackdropState, CanvasEventMsg, MeasureState, PlayerState, StitchCanvas, ViewMode,
};
use crate::worker::{EngineWorker, LoadedDesign, WorkerCommand};

/// Application messages.
#[derive(Debug, Clone)]
pub enum Message {
    Canvas(CanvasEventMsg),
    WorkerPoll,
    PlayerTick,
    KeyEvent(keyboard::Event),
    SetViewMode(ViewMode),
    ToggleMeasure,
    ToggleBackdrop,
    TogglePlayer,
    TogglePlayerPlay,
    LoadSample,
    LoadStress50k,
    FitDesign,
}

impl From<CanvasEventMsg> for Message {
    fn from(msg: CanvasEventMsg) -> Self {
        Self::Canvas(msg)
    }
}

/// Top-level studio state.
pub struct StudioApp {
    worker: EngineWorker,
    cache: canvas::Cache,
    camera: ViewportCamera,
    design_label: String,
    commands: Vec<StitchCommand>,
    bounds: StitchBounds,
    stitch_count: usize,
    view_mode: ViewMode,
    measure: MeasureState,
    player: PlayerState,
    backdrop: BackdropState,
    cursor_world_mm: (f64, f64),
    last_viewport: Size,
    last_frame_ms: f64,
    last_tick_at: Instant,
    status_note: String,
}

impl StudioApp {
    /// Initializes `StudioApp` and spawns the background worker.
    #[must_use]
    pub fn boot() -> Self {
        let worker = EngineWorker::spawn();
        if let Some(arg) = std::env::args_os().nth(1) {
            worker.send(WorkerCommand::LoadFile(std::path::PathBuf::from(arg)));
        }
        Self {
            worker,
            cache: canvas::Cache::new(),
            camera: ViewportCamera::default(),
            design_label: "Loading...".to_string(),
            commands: Vec::new(),
            bounds: StitchBounds::default(),
            stitch_count: 0,
            view_mode: ViewMode::TrueView,
            measure: MeasureState::default(),
            player: PlayerState::default(),
            backdrop: build_demo_backdrop(),
            cursor_world_mm: (0.0, 0.0),
            last_viewport: Size::new(1180.0, 720.0),
            last_frame_ms: 0.0,
            last_tick_at: Instant::now(),
            status_note: "Ready".to_string(),
        }
    }

    /// Window title.
    #[must_use]
    pub fn title(&self) -> String {
        format!("StitchForge Studio — {}", self.design_label)
    }

    /// Subscribes to keyboard shortcuts, worker polling, and sequence player ticks.
    pub fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().map(Message::KeyEvent);
        let worker_poll = time::every(Duration::from_millis(40)).map(|_| Message::WorkerPoll);
        if self.player.active && self.player.playing {
            let player_tick = time::every(Duration::from_millis(16)).map(|_| Message::PlayerTick);
            Subscription::batch([keys, worker_poll, player_tick])
        } else {
            Subscription::batch([keys, worker_poll])
        }
    }

    /// Handles UI, canvas, worker, and keyboard events.
    pub fn update(&mut self, message: Message) {
        match message {
            Message::WorkerPoll => {
                while let Some(res) = self.worker.try_recv() {
                    match res {
                        Ok(design) => self.apply_loaded_design(design),
                        Err(err) => self.status_note = err,
                    }
                }
            }
            Message::PlayerTick => {
                let now = Instant::now();
                self.last_frame_ms = now.duration_since(self.last_tick_at).as_secs_f64() * 1000.0;
                self.last_tick_at = now;
                if self.player.active && self.player.playing {
                    let next = self
                        .player
                        .visible_commands
                        .saturating_add(self.player.speed_per_tick);
                    if next >= self.commands.len() {
                        self.player.visible_commands = self.commands.len();
                        self.player.playing = false;
                    } else {
                        self.player.visible_commands = next;
                    }
                    self.cache.clear();
                }
            }
            Message::Canvas(ev) => self.handle_canvas_event(ev),
            Message::KeyEvent(ev) => self.handle_key_event(ev),
            Message::SetViewMode(mode) => {
                self.view_mode = mode;
                self.cache.clear();
            }
            Message::ToggleMeasure => {
                self.measure.active = !self.measure.active;
                if !self.measure.active {
                    self.measure.anchor_mm = None;
                    self.measure.hover_mm = None;
                }
            }
            Message::ToggleBackdrop => {
                self.backdrop.visible = !self.backdrop.visible;
                self.cache.clear();
            }
            Message::TogglePlayer => self.toggle_player(),
            Message::TogglePlayerPlay => {
                if self.player.active {
                    if self.player.visible_commands >= self.commands.len() {
                        self.player.visible_commands = 0;
                    }
                    self.player.playing = !self.player.playing;
                }
            }
            Message::LoadSample => {
                self.status_note = "Loading sample...".to_string();
                self.worker.send(WorkerCommand::LoadSamplePatch);
            }
            Message::LoadStress50k => {
                self.status_note = "Generating 50k stitches on worker...".to_string();
                self.worker.send(WorkerCommand::LoadStress50k);
            }
            Message::FitDesign => {
                self.camera.fit_bounds(
                    self.bounds.min_x,
                    self.bounds.max_x,
                    self.bounds.min_y,
                    self.bounds.max_y,
                    self.last_viewport,
                );
                self.cache.clear();
            }
        }
    }

    fn apply_loaded_design(&mut self, design: LoadedDesign) {
        self.design_label = design.label;
        self.commands = design.commands;
        self.bounds = design.bounds;
        self.stitch_count = design.stitch_count;
        self.player.visible_commands = self.commands.len();
        self.player.playing = false;
        self.camera.fit_bounds(
            self.bounds.min_x,
            self.bounds.max_x,
            self.bounds.min_y,
            self.bounds.max_y,
            self.last_viewport,
        );
        self.status_note = format!("Loaded {} stitches", self.stitch_count);
        self.cache.clear();
    }

    fn handle_canvas_event(&mut self, ev: CanvasEventMsg) {
        match ev {
            CanvasEventMsg::ZoomAt {
                cursor_px,
                bounds,
                factor,
            } => {
                self.last_viewport = bounds;
                self.camera.zoom_at(cursor_px, bounds, factor);
                self.cache.clear();
            }
            CanvasEventMsg::PanBy(delta) => {
                self.camera.pan_by_pixels(delta);
                self.cache.clear();
            }
            CanvasEventMsg::CursorMoved { pos_px, bounds } => {
                self.last_viewport = bounds;
                let w = self.camera.screen_to_world(pos_px, bounds);
                self.cursor_world_mm = w;
                if self.measure.active && self.measure.anchor_mm.is_some() {
                    self.measure.hover_mm = Some(w);
                }
            }
            CanvasEventMsg::MeasureClick { pos_px, bounds } => {
                self.last_viewport = bounds;
                let w = self.camera.screen_to_world(pos_px, bounds);
                if self.measure.anchor_mm.is_none() || self.measure.hover_mm.is_some() {
                    self.measure.anchor_mm = Some(w);
                    self.measure.hover_mm = Some(w);
                } else {
                    self.measure.hover_mm = Some(w);
                }
            }
        }
    }

    fn handle_key_event(&mut self, ev: keyboard::Event) {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = ev else {
            return;
        };
        match key {
            Key::Character(ref ch) => match ch.as_str() {
                "m" | "M" => self.update(Message::ToggleMeasure),
                "d" | "D" => self.update(Message::ToggleBackdrop),
                "." => self.update(Message::SetViewMode(ViewMode::Technical)),
                "t" | "T" => {
                    let next = if self.view_mode == ViewMode::TrueView {
                        ViewMode::Technical
                    } else {
                        ViewMode::TrueView
                    };
                    self.update(Message::SetViewMode(next));
                }
                "r" | "R" if modifiers.contains(Modifiers::SHIFT) => self.toggle_player(),
                "f" | "F" | "0" => self.update(Message::FitDesign),
                _ => {}
            },
            Key::Named(keyboard::key::Named::Space) => self.update(Message::TogglePlayerPlay),
            _ => {}
        }
    }

    fn toggle_player(&mut self) {
        self.player.active = !self.player.active;
        if self.player.active {
            self.player.visible_commands = 0;
            self.player.playing = true;
        } else {
            self.player.playing = false;
            self.player.visible_commands = self.commands.len();
        }
        self.cache.clear();
    }

    /// Renders the workshop toolbar, 2D/3D canvas, and millimeter status bar.
    #[must_use]
    pub fn view(&self) -> Element<'_, Message> {
        let tech_label = if self.view_mode == ViewMode::Technical {
            "[.] Technical *"
        } else {
            "[.] Technical"
        };
        let tv_label = if self.view_mode == ViewMode::TrueView {
            "[T] TrueView *"
        } else {
            "[T] TrueView"
        };
        let measure_label = if self.measure.active {
            "[M] Measure *"
        } else {
            "[M] Measure"
        };
        let backdrop_label = if self.backdrop.visible {
            "[D] Backdrop *"
        } else {
            "[D] Backdrop"
        };
        let player_label = if self.player.active {
            "[Shift+R] Player *"
        } else {
            "[Shift+R] Player"
        };

        let toolbar = row![
            button(text(tech_label).size(13)).on_press(Message::SetViewMode(ViewMode::Technical)),
            button(text(tv_label).size(13)).on_press(Message::SetViewMode(ViewMode::TrueView)),
            button(text(measure_label).size(13)).on_press(Message::ToggleMeasure),
            button(text(backdrop_label).size(13)).on_press(Message::ToggleBackdrop),
            button(text(player_label).size(13)).on_press(Message::TogglePlayer),
            button(text("Fit [F]").size(13)).on_press(Message::FitDesign),
            button(text("Sample").size(13)).on_press(Message::LoadSample),
            button(text("50k Benchmark").size(13)).on_press(Message::LoadStress50k),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let viewport = canvas(StitchCanvas {
            cache: &self.cache,
            camera: &self.camera,
            commands: &self.commands,
            view_mode: self.view_mode,
            measure: &self.measure,
            player: &self.player,
            backdrop: &self.backdrop,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        let status = row![
            text(format!(
                "Cursor: ({:.2}, {:.2}) mm",
                self.cursor_world_mm.0, self.cursor_world_mm.1
            ))
            .size(12),
            text(format!("Zoom: {:.1} px/mm", self.camera.zoom_px_per_mm)).size(12),
            text(format!("Stitches: {}", self.stitch_count)).size(12),
            text(format!(
                "Player: {}/{}",
                self.player.visible_commands.min(self.commands.len()),
                self.commands.len()
            ))
            .size(12),
            text(format!("Status: {}", self.status_note)).size(12),
        ]
        .spacing(18);

        column![
            container(toolbar).padding(8).width(Length::Fill),
            viewport,
            container(status).padding([4, 10]).width(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }
}

fn build_demo_backdrop() -> BackdropState {
    let cols = 24_usize;
    let rows = 24_usize;
    let mut pixels = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let light = ((c / 3) + (r / 3)).is_multiple_of(2);
            let v = if light { 0.80 } else { 0.55 };
            pixels.push(Color::from_rgb(v, v, v));
        }
    }
    BackdropState {
        visible: false,
        opacity: 0.25,
        cols,
        rows,
        pixels,
        width_mm: 40.0,
        height_mm: 40.0,
    }
}
