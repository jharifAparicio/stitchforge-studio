//! Asynchronous background engine worker (keeps heavy geometry & file parsing off UI thread).

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use core_geom::{
    ContourEl, ContourPath, StitchBounds, StitchCommand, TatamiParams, TatamiRegion, compute_stats,
    generate_tatami,
};
use io_formats::{read_dst, read_stf, write_dst};

use crate::digitizing::{DigitizedShape, synthesize_shape_stitches};

/// Commands sent from `studio-ui` to the background worker thread.
#[derive(Debug, Clone)]
pub enum WorkerCommand {
    LoadSamplePatch,
    LoadStress50k,
    LoadFile(PathBuf),
    RegenerateShapes(Vec<DigitizedShape>),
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
            while let Ok(cmd) = cmd_rx.recv() {
                let result = handle_command(cmd);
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

fn handle_command(cmd: WorkerCommand) -> Result<WorkerOutcome, String> {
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
        WorkerCommand::RegenerateShapes(mut shapes) => {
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
    // 4 colored Tatami quadrants totaling ~50,000+ stitches for viewport FPS benchmarking.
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
