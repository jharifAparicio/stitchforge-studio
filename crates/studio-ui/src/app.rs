//! Main `StudioApp` state, workshop keyboard shortcuts (`F2–F9`, `H`, `Tab`, `Ctrl+S`), and layout.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use core_geom::{
    BaselineKind, EnvelopeKind, FabricKind, LetteringParams, StitchBounds, StitchCommand,
};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{button, canvas, column, container, row, text};
use iced::{Alignment, Color, Element, Length, Size, Subscription, time};
use smart_assist::{CopilotPrediction, ParamSnapshot};

use crate::camera::ViewportCamera;
use crate::digitizing::{
    ActiveTool, DigitizedShape, DigitizingDraft, ObjectStitchType, recompute_smooth_handles,
};
use crate::hoops::{HoopPreset, STANDARD_HOOPS, auto_center_start_end, auto_select_hoop};
use crate::panels::{PanelMsg, view_color_palette, view_side_panel};
use crate::renderer::{
    BackdropState, CanvasEventMsg, MeasureState, PlayerState, StitchCanvas, ViewMode,
};
use crate::reshape::{ReshapeState, apply_reshape_drag, hit_test_reshape_handle};
use crate::worker::{EngineWorker, LoadedDesign, WorkerCommand, WorkerOutcome};

/// Application messages.
#[derive(Debug, Clone)]
pub enum Message {
    Canvas(CanvasEventMsg),
    Panel(PanelMsg),
    WorkerPoll,
    PlayerTick,
    KeyEvent(keyboard::Event),
    SetViewMode(ViewMode),
    SetTool(ActiveTool),
    SetStitchType(ObjectStitchType),
    CycleColor,
    CloseAndGenerate,
    SaveStfAndTrain,
    ExportDst,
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
    active_hoop: HoopPreset,
    active_fabric: FabricKind,
    letter_text: String,
    letter_baseline: BaselineKind,
    letter_height_mm: f64,
    design_label: String,
    commands: Vec<StitchCommand>,
    bounds: StitchBounds,
    stitch_count: usize,
    view_mode: ViewMode,
    active_tool: ActiveTool,
    active_stitch_type: ObjectStitchType,
    active_color: usize,
    underlay_enabled: bool,
    shapes: Vec<DigitizedShape>,
    suggested_by_id: HashMap<u64, ParamSnapshot>,
    active_copilot: Option<CopilotPrediction>,
    ghost_stitches: Vec<StitchCommand>,
    audit_warnings: Vec<String>,
    next_shape_id: u64,
    next_group_id: u64,
    draft: DigitizingDraft,
    reshape: ReshapeState,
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
            worker.send(WorkerCommand::LoadFile(PathBuf::from(arg)));
        }
        Self {
            worker,
            cache: canvas::Cache::new(),
            camera: ViewportCamera::default(),
            active_hoop: STANDARD_HOOPS[0],
            active_fabric: FabricKind::Pique,
            letter_text: "STITCH".to_string(),
            letter_baseline: BaselineKind::Straight,
            letter_height_mm: 14.0,
            design_label: "Loading...".to_string(),
            commands: Vec::new(),
            bounds: StitchBounds::default(),
            stitch_count: 0,
            view_mode: ViewMode::TrueView,
            active_tool: ActiveTool::Select,
            active_stitch_type: ObjectStitchType::Tatami,
            active_color: 0,
            underlay_enabled: true,
            shapes: Vec::new(),
            suggested_by_id: HashMap::new(),
            active_copilot: None,
            ghost_stitches: Vec::new(),
            audit_warnings: Vec::new(),
            next_shape_id: 1,
            next_group_id: 1,
            draft: DigitizingDraft::default(),
            reshape: ReshapeState::default(),
            measure: MeasureState::default(),
            player: PlayerState::default(),
            backdrop: build_demo_backdrop(),
            cursor_world_mm: (0.0, 0.0),
            last_viewport: Size::new(900.0, 680.0),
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

    /// Handles UI, canvas, panel, worker, and keyboard events.
    pub fn update(&mut self, message: Message) {
        match message {
            Message::WorkerPoll => self.poll_worker(),
            Message::PlayerTick => self.tick_player(),
            Message::Canvas(ev) => self.handle_canvas_event(ev),
            Message::Panel(p) => self.handle_panel_msg(p),
            Message::KeyEvent(ev) => self.handle_key_event(ev),
            Message::SetViewMode(mode) => {
                self.view_mode = mode;
                self.cache.clear();
            }
            Message::SetTool(tool) => self.set_active_tool(tool),
            Message::SetStitchType(st) => {
                self.active_stitch_type = st;
                self.set_active_tool(ActiveTool::Digitize);
                self.status_note = format!("Digitizing {:?}", st);
            }
            Message::CycleColor => {
                self.active_color = (self.active_color + 1) % 8;
                self.status_note = format!("Active thread color #{}", self.active_color + 1);
            }
            Message::CloseAndGenerate => self.commit_draft_shape(),
            Message::SaveStfAndTrain => self.trigger_save_and_train(),
            Message::ExportDst => self.trigger_export_dst(),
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
                self.shapes.clear();
                self.active_copilot = None;
                self.ghost_stitches.clear();
                self.audit_warnings.clear();
                self.reshape = ReshapeState::default();
                self.status_note = "Loading sample...".to_string();
                self.worker.send(WorkerCommand::LoadSamplePatch);
            }
            Message::LoadStress50k => {
                self.shapes.clear();
                self.active_copilot = None;
                self.ghost_stitches.clear();
                self.audit_warnings.clear();
                self.reshape = ReshapeState::default();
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

    fn handle_panel_msg(&mut self, msg: PanelMsg) {
        match msg {
            PanelMsg::SelectShape(idx) => {
                if idx < self.shapes.len() {
                    self.reshape.selected_shape = Some(idx);
                    self.request_copilot_prediction();
                    self.cache.clear();
                }
            }
            PanelMsg::ToggleVisible(idx) => {
                if let Some(s) = self.shapes.get_mut(idx) {
                    s.visible = !s.visible;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::ToggleLocked(idx) => {
                if let Some(s) = self.shapes.get_mut(idx) {
                    s.locked = !s.locked;
                }
            }
            PanelMsg::MoveUp(idx) => {
                if idx > 0 && idx < self.shapes.len() {
                    self.shapes.swap(idx, idx - 1);
                    if self.reshape.selected_shape == Some(idx) {
                        self.reshape.selected_shape = Some(idx - 1);
                    }
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::MoveDown(idx) => {
                if idx + 1 < self.shapes.len() {
                    self.shapes.swap(idx, idx + 1);
                    if self.reshape.selected_shape == Some(idx) {
                        self.reshape.selected_shape = Some(idx + 1);
                    }
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::ToggleGroupSelected => {
                if let Some(idx) = self.reshape.selected_shape
                    && let Some(s) = self.shapes.get_mut(idx)
                {
                    if s.group_id.is_some() {
                        s.group_id = None;
                    } else {
                        s.group_id = Some(self.next_group_id);
                        self.next_group_id += 1;
                    }
                }
            }
            PanelMsg::SetObjectStitchType(st) => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.stitch_type = st;
                    s.closed = matches!(st, ObjectStitchType::Tatami);
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SetDensity(v) => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.density_mm = v;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SetAngle(deg) => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.stitch_angle_deg = deg;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SetSatinWidth(w) => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.satin_width_mm = w;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SetPullComp(p) => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.pull_comp_mm = p;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::ToggleUnderlay => {
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.underlay_enabled = !s.underlay_enabled;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SelectColor(c) => {
                let color = c % 8;
                self.active_color = color;
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.color_index = color;
                    self.trigger_worker_regen();
                }
            }
            PanelMsg::SelectHoop(hoop) => {
                self.active_hoop = hoop;
                self.cache.clear();
            }
            PanelMsg::SelectFabric(fabric) => {
                self.active_fabric = fabric;
                self.request_copilot_prediction();
            }
            PanelMsg::ApplyCopilotSuggestion => self.apply_copilot_suggestion(),
            PanelMsg::AutoHoop => {
                self.active_hoop = auto_select_hoop(self.bounds);
                self.status_note = format!("Auto Hoop: {}", self.active_hoop.name);
                self.cache.clear();
            }
            PanelMsg::AutoStartEnd => {
                let (dx, dy) = auto_center_start_end(&mut self.shapes);
                self.status_note = format!("Centered ({dx:.1}, {dy:.1}) mm");
                self.trigger_worker_regen();
            }
            PanelMsg::ApplyBoolean(op) => {
                let next_id = self.next_shape_id;
                self.next_shape_id += 4;
                self.worker.send(WorkerCommand::ApplyBooleanOp {
                    shapes: self.shapes.clone(),
                    op,
                    next_id,
                });
            }
            PanelMsg::KnifeCutSelected => {
                if let Some(idx) = self.reshape.selected_shape {
                    let next_id = self.next_shape_id;
                    self.next_shape_id += 4;
                    self.worker.send(WorkerCommand::KnifeCut {
                        shapes: self.shapes.clone(),
                        target_idx: idx,
                        next_id,
                    });
                }
            }
            PanelMsg::LetterTextChanged(txt) => {
                self.letter_text = txt;
            }
            PanelMsg::LetterBaselineChanged(b) => {
                self.letter_baseline = b;
            }
            PanelMsg::LetterHeightChanged(h) => {
                self.letter_height_mm = h;
            }
            PanelMsg::GenerateLettering => {
                self.shapes.clear();
                self.active_copilot = None;
                self.ghost_stitches.clear();
                self.reshape = ReshapeState::default();
                self.worker
                    .send(WorkerCommand::GenerateLettering(LetteringParams {
                        text: self.letter_text.clone(),
                        height_mm: self.letter_height_mm,
                        letter_spacing_mm: 1.4,
                        baseline: self.letter_baseline,
                        envelope: EnvelopeKind::None,
                        origin_mm: (0.0, 0.0),
                    }));
            }
        }
    }

    fn apply_copilot_suggestion(&mut self) {
        let Some(pred) = self.active_copilot.clone() else {
            return;
        };
        if let Some(s) = self.selected_unlocked_shape_mut() {
            s.pull_comp_mm = pred.snapshot.pull_comp_mm;
            s.density_mm = pred.snapshot.density_value;
            s.underlay_enabled = pred.snapshot.underlay_layers > 0;
            self.ghost_stitches.clear();
            self.status_note = "Copilot parameters applied".to_string();
            self.trigger_worker_regen();
        }
    }

    fn request_copilot_prediction(&self) {
        if let Some(idx) = self.reshape.selected_shape
            && let Some(shape) = self.shapes.get(idx)
        {
            self.worker.send(WorkerCommand::PredictForShape {
                shape: shape.clone(),
                fabric: self.active_fabric,
            });
        }
    }

    fn selected_unlocked_shape_mut(&mut self) -> Option<&mut DigitizedShape> {
        let idx = self.reshape.selected_shape?;
        let s = self.shapes.get_mut(idx)?;
        if s.locked {
            self.status_note = format!("Obj #{} is locked", s.id);
            return None;
        }
        Some(s)
    }

    fn trigger_worker_regen(&self) {
        if !self.shapes.is_empty() {
            self.worker
                .send(WorkerCommand::RegenerateShapes(self.shapes.clone()));
            self.request_copilot_prediction();
        }
    }

    fn trigger_save_and_train(&mut self) {
        if self.shapes.is_empty() {
            self.status_note = "Digitize at least 1 object before saving .stf".to_string();
            return;
        }
        let suggested = self
            .shapes
            .iter()
            .map(|s| self.suggested_by_id.get(&s.id).copied())
            .collect();
        self.worker.send(WorkerCommand::SaveStfAndTrain {
            path: PathBuf::from("target/saved_design.stf"),
            name: self.design_label.clone(),
            fabric: self.active_fabric,
            shapes: self.shapes.clone(),
            suggested,
        });
    }

    fn poll_worker(&mut self) {
        while let Some(res) = self.worker.try_recv() {
            match res {
                Ok(WorkerOutcome::Loaded(design)) => self.apply_loaded_design(design),
                Ok(WorkerOutcome::ShapesRegenerated {
                    shapes,
                    commands,
                    bounds,
                    stitch_count,
                    regen_ms,
                }) => {
                    self.shapes = shapes;
                    self.commands = commands;
                    self.bounds = bounds;
                    self.stitch_count = stitch_count;
                    self.player.visible_commands = self.commands.len();
                    self.status_note = format!(
                        "{} objs, {} stitches ({regen_ms:.2} ms)",
                        self.shapes.len(),
                        stitch_count
                    );
                    self.cache.clear();
                }
                Ok(WorkerOutcome::CopilotSuggestion {
                    shape_id,
                    prediction,
                    ghost_stitches,
                    audit_warnings,
                }) => {
                    self.suggested_by_id.insert(shape_id, prediction.snapshot);
                    self.active_copilot = Some(prediction);
                    self.ghost_stitches = ghost_stitches;
                    self.audit_warnings = audit_warnings;
                    self.cache.clear();
                }
                Ok(WorkerOutcome::SavedAndTrained {
                    path,
                    trained_objects,
                }) => {
                    self.status_note = format!(
                        "Saved {} + trained {trained_objects} objs in SQLite",
                        path.display()
                    );
                    self.request_copilot_prediction();
                }
                Ok(WorkerOutcome::ExportedDst(path)) => {
                    self.status_note = format!("Exported .DST -> {}", path.display());
                }
                Err(err) => self.status_note = err,
            }
        }
    }

    fn tick_player(&mut self) {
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

    fn apply_loaded_design(&mut self, design: LoadedDesign) {
        self.design_label = design.label;
        self.commands = design.commands;
        self.bounds = design.bounds;
        self.stitch_count = design.stitch_count;
        self.active_hoop = auto_select_hoop(self.bounds);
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

    fn set_active_tool(&mut self, tool: ActiveTool) {
        self.active_tool = tool;
        self.measure.active = tool == ActiveTool::Measure;
        if !self.measure.active {
            self.measure.anchor_mm = None;
            self.measure.hover_mm = None;
        }
        if tool == ActiveTool::Reshape && self.reshape.selected_shape.is_none() {
            self.reshape.selected_shape = self.shapes.len().checked_sub(1);
        }
        self.reshape.dragging = None;
    }

    fn commit_draft_shape(&mut self) {
        if self.draft.nodes.len() < 2 {
            self.status_note = "Need at least 2 nodes to generate stitches".to_string();
            return;
        }
        let nodes = std::mem::take(&mut self.draft.nodes);
        let shape = DigitizedShape::from_draft(
            self.next_shape_id,
            self.active_color,
            self.active_stitch_type,
            nodes,
            self.underlay_enabled,
        );
        self.next_shape_id += 1;
        self.shapes.push(shape);
        self.reshape.selected_shape = Some(self.shapes.len() - 1);
        self.design_label = format!("Digitized ({} objs)", self.shapes.len());
        self.trigger_worker_regen();
    }

    fn trigger_export_dst(&mut self) {
        if self.commands.is_empty() {
            self.status_note = "Nothing to export".to_string();
            return;
        }
        let path = PathBuf::from("target/exported_design.dst");
        self.worker.send(WorkerCommand::ExportDst {
            path,
            label: self.design_label.clone(),
            commands: self.commands.clone(),
        });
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
                self.draft.hover_mm = Some(w);
                if self.measure.active && self.measure.anchor_mm.is_some() {
                    self.measure.hover_mm = Some(w);
                }
                if self.active_tool == ActiveTool::Reshape
                    && let (Some(si), Some(handle)) =
                        (self.reshape.selected_shape, self.reshape.dragging)
                    && let Some(shape) = self.shapes.get_mut(si)
                    && !shape.locked
                {
                    apply_reshape_drag(shape, handle, w);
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
            CanvasEventMsg::DigitizeClick {
                pos_px,
                bounds,
                kind,
            } => {
                self.last_viewport = bounds;
                let w = self.camera.screen_to_world(pos_px, bounds);
                self.draft.push_node(w, kind);
                self.status_note = format!(
                    "Draft nodes: {} (Enter/G to generate)",
                    self.draft.nodes.len()
                );
            }
            CanvasEventMsg::ReshapePress { pos_px, bounds } => {
                self.last_viewport = bounds;
                let w = self.camera.screen_to_world(pos_px, bounds);
                let tol = 10.0 / self.camera.zoom_px_per_mm;
                if let Some(si) = self.reshape.selected_shape
                    && let Some(shape) = self.shapes.get(si)
                    && !shape.locked
                {
                    self.reshape.dragging = hit_test_reshape_handle(shape, w, tol);
                }
            }
            CanvasEventMsg::ReshapeRelease => {
                if self.reshape.dragging.take().is_some() {
                    if let Some(si) = self.reshape.selected_shape
                        && let Some(shape) = self.shapes.get_mut(si)
                    {
                        recompute_smooth_handles(&mut shape.nodes);
                    }
                    self.trigger_worker_regen();
                }
            }
        }
    }

    fn handle_key_event(&mut self, ev: keyboard::Event) {
        if let keyboard::Event::ModifiersChanged(mods) = ev {
            self.draft.ctrl_held = mods.contains(Modifiers::CTRL);
            return;
        }
        let keyboard::Event::KeyPressed { key, modifiers, .. } = ev else {
            return;
        };
        self.draft.ctrl_held = modifiers.contains(Modifiers::CTRL);

        match key {
            Key::Named(Named::Tab) => self.apply_copilot_suggestion(),
            Key::Named(Named::Enter) => self.commit_draft_shape(),
            Key::Named(Named::Backspace) => {
                if self.active_tool == ActiveTool::Digitize {
                    self.draft.pop_node();
                }
            }
            Key::Named(Named::Escape) => {
                self.draft.nodes.clear();
                self.set_active_tool(ActiveTool::Select);
            }
            Key::Named(Named::Space) => self.update(Message::TogglePlayerPlay),
            Key::Named(Named::F2) => self.set_active_tool(ActiveTool::Select),
            Key::Named(Named::F3) => self.update(Message::SetStitchType(ObjectStitchType::Run)),
            Key::Named(Named::F4) => {
                self.update(Message::SetStitchType(ObjectStitchType::TripleRun));
            }
            Key::Named(Named::F5) => self.update(Message::SetStitchType(ObjectStitchType::Satin)),
            Key::Named(Named::F6) => self.update(Message::SetStitchType(ObjectStitchType::Tatami)),
            Key::Named(Named::F7) => self.rotate_selected_angle(15.0),
            Key::Named(Named::F8) => {
                let ul = !self.underlay_enabled;
                self.underlay_enabled = ul;
                if let Some(s) = self.selected_unlocked_shape_mut() {
                    s.underlay_enabled = ul;
                    self.trigger_worker_regen();
                }
            }
            Key::Named(Named::F9) => self.trigger_export_dst(),
            Key::Character(ref ch) => match ch.as_str() {
                "s" | "S" if modifiers.contains(Modifiers::CTRL) => self.trigger_save_and_train(),
                "g" | "G" => self.commit_draft_shape(),
                "h" | "H" => {
                    let next = if self.active_tool == ActiveTool::Reshape {
                        ActiveTool::Select
                    } else {
                        ActiveTool::Reshape
                    };
                    self.set_active_tool(next);
                }
                "m" | "M" => {
                    let next = if self.active_tool == ActiveTool::Measure {
                        ActiveTool::Select
                    } else {
                        ActiveTool::Measure
                    };
                    self.set_active_tool(next);
                }
                "c" | "C" => self.update(Message::CycleColor),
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
            _ => {}
        }
    }

    fn rotate_selected_angle(&mut self, delta_deg: f64) {
        if let Some(s) = self.selected_unlocked_shape_mut() {
            s.stitch_angle_deg = (s.stitch_angle_deg + delta_deg) % 360.0;
            self.trigger_worker_regen();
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

    /// Renders the workshop toolbar, 2D/3D canvas, contextual side panel, palette, and status bar.
    #[must_use]
    pub fn view(&self) -> Element<'_, Message> {
        let tool_tag = |tool: ActiveTool, label: &str| {
            if self.active_tool == tool {
                format!("{label} *")
            } else {
                label.to_string()
            }
        };

        let toolbar = row![
            button(text(tool_tag(ActiveTool::Select, "[F2] Select")).size(12))
                .on_press(Message::SetTool(ActiveTool::Select)),
            button(text(tool_tag(ActiveTool::Digitize, "[F3-6] Digitize")).size(12))
                .on_press(Message::SetStitchType(self.active_stitch_type)),
            button(text(tool_tag(ActiveTool::Reshape, "[H] Reshape")).size(12))
                .on_press(Message::SetTool(ActiveTool::Reshape)),
            button(text(tool_tag(ActiveTool::Measure, "[M] Measure")).size(12))
                .on_press(Message::SetTool(ActiveTool::Measure)),
            button(text("[Enter] Gen").size(12)).on_press(Message::CloseAndGenerate),
            button(text("[Ctrl+S] Save .stf").size(12)).on_press(Message::SaveStfAndTrain),
            button(text("[F9] .DST").size(12)).on_press(Message::ExportDst),
            button(text("[T] View").size(12)).on_press(Message::SetViewMode(
                if self.view_mode == ViewMode::TrueView {
                    ViewMode::Technical
                } else {
                    ViewMode::TrueView
                }
            )),
            button(text("[D] Bg").size(12)).on_press(Message::ToggleBackdrop),
            button(text("[Shift+R] Play").size(12)).on_press(Message::TogglePlayer),
            button(text("Fit [F]").size(12)).on_press(Message::FitDesign),
            button(text("Sample").size(12)).on_press(Message::LoadSample),
            button(text("50k").size(12)).on_press(Message::LoadStress50k),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let reshape_shape = if self.active_tool == ActiveTool::Reshape {
            self.reshape.selected_shape.and_then(|i| self.shapes.get(i))
        } else {
            None
        };

        let viewport = canvas(StitchCanvas {
            cache: &self.cache,
            camera: &self.camera,
            hoop_mm: (self.active_hoop.width_mm, self.active_hoop.height_mm),
            commands: &self.commands,
            ghost_stitches: &self.ghost_stitches,
            view_mode: self.view_mode,
            active_tool: self.active_tool,
            measure: &self.measure,
            player: &self.player,
            backdrop: &self.backdrop,
            draft: &self.draft,
            reshape_shape,
        })
        .width(Length::Fill)
        .height(Length::Fill);

        let side_panel = view_side_panel(
            &self.shapes,
            self.reshape.selected_shape,
            self.active_hoop,
            self.active_fabric,
            self.active_copilot.as_ref(),
            &self.audit_warnings,
            &self.letter_text,
            self.letter_baseline,
            self.letter_height_mm,
            Message::Panel,
        );

        let palette_bar = view_color_palette(self.active_color, Message::Panel);
        let sel_label = reshape_shape.map_or_else(String::new, |s| format!(" | Obj #{}", s.id));
        let status = row![
            text(format!(
                "Cursor: ({:.2}, {:.2}) mm",
                self.cursor_world_mm.0, self.cursor_world_mm.1
            ))
            .size(12),
            text(format!(
                "Tool: {:?} ({:?}){sel_label}",
                self.active_tool, self.active_stitch_type
            ))
            .size(12),
            text(format!("Stitches: {}", self.stitch_count)).size(12),
            text(format!("Hoop: {}", self.active_hoop.name)).size(12),
            text(format!("Status: {}", self.status_note)).size(12),
        ]
        .spacing(14);

        column![
            container(toolbar).padding(6).width(Length::Fill),
            row![viewport, side_panel]
                .width(Length::Fill)
                .height(Length::Fill),
            palette_bar,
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
