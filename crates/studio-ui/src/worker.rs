//! Asynchronous background engine worker (geometry, file I/O, and local copilot ML).

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use core_geom::{
    BooleanOpKind, BooleanPolygon, ContourEl, ContourPath, DesignDocument, FabricKind,
    FabricProfile, HoopConfig, LetteringParams, StitchBounds, StitchCommand, TatamiParams,
    TatamiRegion, TemplateDefaults, apply_boolean_op, compute_stats, extract_geometry_features,
    generate_lettering, generate_tatami, knife_cut_polygon,
};
use io_formats::{read_dst, read_stf, write_dst, write_stf};
use smart_assist::{
    CopilotDb, CopilotPrediction, ParamSnapshot, audit_density_warnings, fabric_id,
    predict_parameters, train_on_saved_document,
};

use crate::digitizing::{
    DigitizeNode, DigitizedShape, NodeKind, ObjectStitchType, nodes_to_contour,
    synthesize_shape_stitches,
};

/// Commands sent from `studio-ui` to the background worker thread.
#[derive(Debug, Clone)]
pub enum WorkerCommand {
    LoadSamplePatch,
    LoadStress50k,
    LoadFile(PathBuf),
    RegenerateShapes(Vec<DigitizedShape>),
    ApplyBooleanOp {
        shapes: Vec<DigitizedShape>,
        op: BooleanOpKind,
        next_id: u64,
    },
    KnifeCut {
        shapes: Vec<DigitizedShape>,
        target_idx: usize,
        next_id: u64,
    },
    GenerateLettering(LetteringParams),
    PredictForShape {
        shape: DigitizedShape,
        fabric: FabricKind,
    },
    SaveStfAndTrain {
        path: PathBuf,
        name: String,
        fabric: FabricKind,
        shapes: Vec<DigitizedShape>,
        suggested: Vec<Option<ParamSnapshot>>,
    },
    ExportDst {
        path: PathBuf,
        label: String,
        commands: Vec<StitchCommand>,
    },
}

/// Loaded design payload returned asynchronously to the UI.
#[derive(Debug, Clone)]
pub struct LoadedDesign {
    pub label: String,
    pub commands: Vec<StitchCommand>,
    pub bounds: StitchBounds,
    pub stitch_count: usize,
}

/// Result returned asynchronously by [`EngineWorker`].
#[derive(Debug, Clone)]
pub enum WorkerOutcome {
    Loaded(LoadedDesign),
    ShapesRegenerated {
        shapes: Vec<DigitizedShape>,
        commands: Vec<StitchCommand>,
        bounds: StitchBounds,
        stitch_count: usize,
        regen_ms: f64,
    },
    CopilotSuggestion {
        shape_id: u64,
        prediction: CopilotPrediction,
        ghost_stitches: Vec<StitchCommand>,
        audit_warnings: Vec<String>,
    },
    SavedAndTrained {
        path: PathBuf,
        trained_objects: usize,
    },
    ExportedDst(PathBuf),
}

/// Handle to the background worker thread.
pub struct EngineWorker {
    tx: mpsc::Sender<WorkerCommand>,
    rx: mpsc::Receiver<Result<WorkerOutcome, String>>,
}

impl EngineWorker {
    /// Spawns the worker thread and requests the initial sample patch.
    #[must_use]
    pub fn spawn() -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (res_tx, res_rx) = mpsc::channel::<Result<WorkerOutcome, String>>();

        thread::spawn(move || {
            let mut db = open_local_copilot_db();
            while let Ok(cmd) = cmd_rx.recv() {
                let result = handle_command(cmd, &mut db);
                if res_tx.send(result).is_err() {
                    break;
                }
            }
        });

        let _ = cmd_tx.send(WorkerCommand::LoadSamplePatch);
        Self {
            tx: cmd_tx,
            rx: res_rx,
        }
    }

    /// Sends a command to the background worker without blocking the UI thread.
    pub fn send(&self, cmd: WorkerCommand) {
        let _ = self.tx.send(cmd);
    }

    /// Non-blocking poll for any completed worker result.
    #[must_use]
    pub fn try_recv(&self) -> Option<Result<WorkerOutcome, String>> {
        self.rx.try_recv().ok()
    }
}

fn open_local_copilot_db() -> CopilotDb {
    let db_path = PathBuf::from("target/copilot.db");
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match CopilotDb::open(&db_path) {
        Ok(db) => db,
        Err(_) => match CopilotDb::open_in_memory() {
            Ok(mem) => mem,
            Err(err) => panic!("failed to initialize fallback in-memory CopilotDb: {err}"),
        },
    }
}

fn handle_command(cmd: WorkerCommand, db: &mut CopilotDb) -> Result<WorkerOutcome, String> {
    match cmd {
        WorkerCommand::LoadSamplePatch => {
            let path = PathBuf::from("tests/fixtures/sample.dst");
            if path.exists() {
                load_file_design(&path).map(WorkerOutcome::Loaded)
            } else {
                Ok(WorkerOutcome::Loaded(build_demo_design(
                    "Demo Patch",
                    24.0,
                    0.40,
                )))
            }
        }
        WorkerCommand::LoadStress50k => Ok(WorkerOutcome::Loaded(build_stress_50k_design())),
        WorkerCommand::LoadFile(path) => load_file_design(&path).map(WorkerOutcome::Loaded),
        WorkerCommand::RegenerateShapes(shapes) => regenerate_all_outcome(shapes),
        WorkerCommand::ApplyBooleanOp {
            mut shapes,
            op,
            next_id,
        } => {
            if shapes.len() < 2 {
                return Err("Need at least 2 shapes for Boolean operation".to_string());
            }
            let b = shapes.pop().ok_or("Missing clip shape")?;
            let a = shapes.pop().ok_or("Missing subject shape")?;
            let ca = nodes_to_contour(&a.nodes, true);
            let cb = nodes_to_contour(&b.nodes, true);
            let polys = apply_boolean_op(&ca, &a.holes, &cb, &b.holes, op, 0.8);
            for (cur_id, poly) in (next_id..).zip(polys) {
                shapes.push(shape_from_boolean(&a, poly, cur_id));
            }
            if matches!(op, BooleanOpKind::Flatten | BooleanOpKind::RemoveOverlaps) {
                shapes.push(b);
            }
            regenerate_all_outcome(shapes)
        }
        WorkerCommand::KnifeCut {
            mut shapes,
            target_idx,
            next_id,
        } => {
            if target_idx >= shapes.len() {
                return Err("No shape selected for knife cut".to_string());
            }
            let target = shapes.remove(target_idx);
            let contour = nodes_to_contour(&target.nodes, true);
            let mid_y = if target.nodes.is_empty() {
                0.0
            } else {
                target.nodes.iter().map(|n| n.pos.1).sum::<f64>() / target.nodes.len() as f64
            };
            let pieces =
                knife_cut_polygon(&contour, &target.holes, (-500.0, mid_y), (500.0, mid_y));
            for (cur_id, poly) in (next_id..).zip(pieces) {
                shapes.push(shape_from_boolean(&target, poly, cur_id));
            }
            regenerate_all_outcome(shapes)
        }
        WorkerCommand::GenerateLettering(params) => {
            let label = format!("Text: {}", params.text);
            let mut cmds = generate_lettering(&params);
            cmds.push(StitchCommand::End);
            let stats = compute_stats(&cmds);
            Ok(WorkerOutcome::Loaded(LoadedDesign {
                label,
                commands: cmds,
                bounds: stats.bounds,
                stitch_count: stats.stitch_count,
            }))
        }
        WorkerCommand::PredictForShape { shape, fabric } => {
            let profile = FabricProfile::for_kind(fabric);
            let fid = fabric_id(&profile);
            let emb = shape.to_embroidery_object();
            let feats = extract_geometry_features(&emb, &fid);
            let prediction =
                predict_parameters(db, &feats).map_err(|e| format!("Copilot error: {e}"))?;

            let current_snap = ParamSnapshot {
                pull_comp_mm: shape.pull_comp_mm,
                density_value: shape.density_mm,
                stitch_angle_deg: shape.stitch_angle_deg,
                underlay_layers: usize::from(shape.underlay_enabled),
            };
            let mut audit_warnings = audit_density_warnings(&feats, current_snap);
            for w in &prediction.warnings {
                if !audit_warnings.contains(w) {
                    audit_warnings.push(w.clone());
                }
            }

            let mut ghost_shape = shape.clone();
            ghost_shape.pull_comp_mm = prediction.snapshot.pull_comp_mm;
            ghost_shape.density_mm = prediction.snapshot.density_value;
            ghost_shape.underlay_enabled = prediction.snapshot.underlay_layers > 0;
            let ghost_stitches = synthesize_shape_stitches(&ghost_shape);

            Ok(WorkerOutcome::CopilotSuggestion {
                shape_id: shape.id,
                prediction,
                ghost_stitches,
                audit_warnings,
            })
        }
        WorkerCommand::SaveStfAndTrain {
            path,
            name,
            fabric,
            shapes,
            suggested,
        } => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create .stf directory: {e}"))?;
            }
            let objects = shapes
                .iter()
                .map(DigitizedShape::to_embroidery_object)
                .collect();
            let doc = DesignDocument {
                name,
                order_id: "STUDIO".to_string(),
                colorway: Vec::new(),
                template: TemplateDefaults::default(),
                fabric: FabricProfile::for_kind(fabric),
                hoop: HoopConfig::default(),
                objects,
            };
            let file =
                std::fs::File::create(&path).map_err(|e| format!("Failed to create .stf: {e}"))?;
            write_stf(std::io::BufWriter::new(file), &doc)
                .map_err(|e| format!("Failed to write .stf: {e}"))?;

            let trained_objects = train_on_saved_document(db, &doc, &suggested)
                .map_err(|e| format!("Copilot training error: {e}"))?;

            Ok(WorkerOutcome::SavedAndTrained {
                path,
                trained_objects,
            })
        }
        WorkerCommand::ExportDst {
            path,
            label,
            commands,
        } => {
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create export directory: {e}"))?;
            }
            let file =
                std::fs::File::create(&path).map_err(|e| format!("Failed to create .dst: {e}"))?;
            write_dst(std::io::BufWriter::new(file), &label, &commands)
                .map_err(|e| format!("Failed to write .dst: {e}"))?;
            Ok(WorkerOutcome::ExportedDst(path))
        }
    }
}

fn load_file_design(path: &PathBuf) -> Result<LoadedDesign, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let reader = std::io::BufReader::new(file);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if ext == "stf" {
        let doc = read_stf(reader).map_err(|e| format!("Invalid .stf: {e}"))?;
        let mut commands = Vec::new();
        for obj in &doc.objects {
            if !commands.is_empty() {
                commands.push(StitchCommand::ColorChange(obj.color_index));
            }
            commands.extend_from_slice(&obj.cached_stitches);
        }
        commands.push(StitchCommand::End);
        let stats = compute_stats(&commands);
        Ok(LoadedDesign {
            label: doc.name,
            commands,
            bounds: stats.bounds,
            stitch_count: stats.stitch_count,
        })
    } else {
        let dst = read_dst(reader).map_err(|e| format!("Invalid .dst: {e}"))?;
        let stats = compute_stats(&dst.commands);
        let label = if dst.header.label.is_empty() {
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Design")
                .to_string()
        } else {
            dst.header.label
        };
        Ok(LoadedDesign {
            label,
            commands: dst.commands,
            bounds: stats.bounds,
            stitch_count: stats.stitch_count,
        })
    }
}

fn build_demo_design(label: &str, size_mm: f64, row_spacing_mm: f64) -> LoadedDesign {
    let half = size_mm * 0.5;
    let hole_half = size_mm * 0.2;
    let ext = make_rect_contour(-half, -half, half, half).to_bezpath();
    let hole = make_rect_contour(-hole_half, -hole_half, hole_half, hole_half).to_bezpath();
    let region = TatamiRegion {
        exterior: ext,
        holes: vec![hole],
    };
    let mut cmds = generate_tatami(
        &region,
        TatamiParams {
            row_spacing_mm,
            stitch_angle_deg: 25.0,
            ..TatamiParams::default()
        },
    );
    cmds.push(StitchCommand::End);
    let stats = compute_stats(&cmds);
    LoadedDesign {
        label: label.to_string(),
        commands: cmds,
        bounds: stats.bounds,
        stitch_count: stats.stitch_count,
    }
}

fn build_stress_50k_design() -> LoadedDesign {
    let mut commands = Vec::with_capacity(55_000);
    let quadrants = [
        (-45.0, -45.0, -2.0, -2.0),
        (2.0, -45.0, 45.0, -2.0),
        (-45.0, 2.0, -2.0, 45.0),
        (2.0, 2.0, 45.0, 45.0),
    ];

    for (idx, &(x0, y0, x1, y1)) in quadrants.iter().enumerate() {
        if idx > 0 {
            commands.push(StitchCommand::Trim);
            commands.push(StitchCommand::ColorChange(idx));
        }
        let region = TatamiRegion {
            exterior: make_rect_contour(x0, y0, x1, y1).to_bezpath(),
            holes: Vec::new(),
        };
        let block = generate_tatami(
            &region,
            TatamiParams {
                row_spacing_mm: 0.28,
                stitch_length_mm: 1.6,
                stitch_angle_deg: (idx as f64) * 35.0,
                ..TatamiParams::default()
            },
        );
        commands.extend(block);
    }
    commands.push(StitchCommand::End);
    let stats = compute_stats(&commands);
    LoadedDesign {
        label: format!("50k Stress Benchmark ({} stitches)", stats.stitch_count),
        commands,
        bounds: stats.bounds,
        stitch_count: stats.stitch_count,
    }
}

fn make_rect_contour(x0: f64, y0: f64, x1: f64, y1: f64) -> ContourPath {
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

fn regenerate_all_outcome(mut shapes: Vec<DigitizedShape>) -> Result<WorkerOutcome, String> {
    let started = std::time::Instant::now();
    let mut commands = Vec::new();
    let mut prev_color: Option<usize> = None;
    for shape in &mut shapes {
        shape.stitches = synthesize_shape_stitches(shape);
        if !shape.visible {
            continue;
        }
        if let Some(pc) = prev_color {
            if pc != shape.color_index {
                commands.push(StitchCommand::Trim);
                commands.push(StitchCommand::ColorChange(shape.color_index));
            }
        } else if shape.color_index > 0 {
            commands.push(StitchCommand::ColorChange(shape.color_index));
        }
        commands.extend_from_slice(&shape.stitches);
        prev_color = Some(shape.color_index);
    }
    if !commands.is_empty() {
        commands.push(StitchCommand::End);
    }
    let stats = compute_stats(&commands);
    let regen_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(WorkerOutcome::ShapesRegenerated {
        shapes,
        commands,
        bounds: stats.bounds,
        stitch_count: stats.stitch_count,
        regen_ms,
    })
}

fn shape_from_boolean(template: &DigitizedShape, poly: BooleanPolygon, id: u64) -> DigitizedShape {
    let nodes: Vec<DigitizeNode> = poly
        .exterior
        .elements
        .iter()
        .filter_map(|&el| match el {
            ContourEl::MoveTo(x, y) | ContourEl::LineTo(x, y) => {
                Some(DigitizeNode::new((x, y), NodeKind::Corner))
            }
            _ => None,
        })
        .collect();
    let mut shape = DigitizedShape::from_draft(
        id,
        template.color_index,
        ObjectStitchType::Tatami,
        nodes,
        template.underlay_enabled,
    );
    shape.holes = poly.holes;
    shape.stitch_angle_deg = template.stitch_angle_deg;
    shape.density_mm = template.density_mm;
    shape.pull_comp_mm = template.pull_comp_mm;
    shape
}
