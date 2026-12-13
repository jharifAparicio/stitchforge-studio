//! Deterministic physical priors and density safety audits (`GUARDRAILS.md`).

use core_geom::{
    ABS_MIN_STITCH_LENGTH_MM, FabricKind, FabricProfile, GeometryFeatures, ObjectKind,
};

use crate::snapshot::ParamSnapshot;

/// Source of a copilot parameter prediction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PredictionSource {
    /// Cold-start deterministic physical rules (`< 10` samples).
    PhysicalPrior,
    /// Blended prior + local incremental Ridge regressor (`>= 10` samples).
    AdaptiveLocal,
}

/// Copilot recommendation bounded by physical machine guardrails.
#[derive(Debug, Clone, PartialEq)]
pub struct CopilotPrediction {
    pub snapshot: ParamSnapshot,
    pub source: PredictionSource,
    pub sample_count: usize,
    pub warnings: Vec<String>,
}

/// Computes baseline physical priors for `(fabric_profile_id, object_kind)` and geometry metrics.
#[must_use]
pub fn compute_physical_prior(features: &GeometryFeatures) -> ParamSnapshot {
    let kind = parse_fabric_kind(&features.fabric_profile_id);
    let profile = FabricProfile::for_kind(kind);

    let mut pull_comp = profile.pull_comp_mm.unwrap_or(0.25);
    let mut underlay_layers = profile.default_underlay.len().min(2);

    let density_value = match features.object_kind {
        ObjectKind::Run => 2.50,
        ObjectKind::Satin => profile.satin_density_factor.unwrap_or(1.0),
        ObjectKind::Tatami => profile.tatami_row_spacing_mm.unwrap_or(0.40),
        ObjectKind::Applique => 3.50,
    };

    // Narrow columns (< 2.5 mm) reduce underlay to avoid bulk; wide regions reinforce.
    if features.object_kind == ObjectKind::Satin && features.avg_width_mm < 2.5 {
        underlay_layers = 1;
        pull_comp = (pull_comp * 0.85).max(0.15);
    } else if features.object_kind == ObjectKind::Tatami && features.area_mm2 > 200.0 {
        underlay_layers = underlay_layers.max(2);
    }

    let stitch_angle_deg = if features.hole_count > 0 { 45.0 } else { 25.0 };

    clamp_to_guardrails(
        features.object_kind,
        ParamSnapshot {
            pull_comp_mm: pull_comp,
            density_value,
            stitch_angle_deg,
            underlay_layers,
        },
    )
}

/// Enforces hard embroidery physics guardrails on predicted parameters.
#[must_use]
pub fn clamp_to_guardrails(kind: ObjectKind, mut snap: ParamSnapshot) -> ParamSnapshot {
    snap.pull_comp_mm = snap.pull_comp_mm.clamp(0.10, 0.60);
    snap.underlay_layers = snap.underlay_layers.min(2);
    snap.stitch_angle_deg = snap.stitch_angle_deg.rem_euclid(180.0);

    snap.density_value = match kind {
        ObjectKind::Run => snap.density_value.clamp(0.80, 6.00),
        ObjectKind::Satin => snap.density_value.clamp(0.55, 2.00),
        ObjectKind::Tatami => snap.density_value.clamp(ABS_MIN_STITCH_LENGTH_MM, 1.50),
        ObjectKind::Applique => snap.density_value.clamp(1.50, 6.00),
    };
    snap
}

/// Audits user or predicted parameters for potential stitch-density or pull risks.
#[must_use]
pub fn audit_density_warnings(features: &GeometryFeatures, snap: ParamSnapshot) -> Vec<String> {
    let mut warnings = Vec::new();
    match features.object_kind {
        ObjectKind::Tatami if snap.density_value < 0.34 => {
            warnings.push(format!(
                "Alta densidad Tatami ({:.2} mm): riesgo de fruncido/rotura.",
                snap.density_value
            ));
        }
        ObjectKind::Satin if snap.density_value < 0.75 => {
            warnings.push(format!(
                "Factor Satén muy denso ({:.2}): riesgo de amontonamiento.",
                snap.density_value
            ));
        }
        ObjectKind::Satin if features.max_width_mm > 7.0 => {
            warnings.push(format!(
                "Ancho Satén {:.1} mm > 7.0 mm: Auto Split requerido.",
                features.max_width_mm
            ));
        }
        _ => {}
    }

    if features.max_curvature > 0.6 && snap.underlay_layers >= 2 {
        warnings
            .push("Curvatura alta con 2 capas de refuerzo: vigilar radio interior.".to_string());
    }
    warnings
}

fn parse_fabric_kind(id: &str) -> FabricKind {
    match id.trim().to_ascii_lowercase().as_str() {
        "cotton" => FabricKind::Cotton,
        "pique" => FabricKind::Pique,
        "fleece" => FabricKind::Fleece,
        "denim" => FabricKind::Denim,
        "capbuckram" | "cap" => FabricKind::CapBuckram,
        "silk" => FabricKind::Silk,
        _ => FabricKind::Custom,
    }
}
