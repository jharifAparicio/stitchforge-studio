//! Incremental local Ridge regressor (`>= 10` samples) with physical prior fallback.

use core_geom::{GeometryFeatures, ObjectKind};

use crate::db::CopilotDb;
use crate::error::CopilotError;
use crate::priors::{
    CopilotPrediction, PredictionSource, audit_density_warnings, clamp_to_guardrails,
    compute_physical_prior,
};
use crate::snapshot::ParamSnapshot;

/// Minimum recorded samples before adaptive local weights blend with physical priors.
pub const MIN_SAMPLES_FOR_ADAPTATION: usize = 10;

/// Number of standardized input features (bias + 7 geometry metrics).
pub const FEATURE_DIM: usize = 8;

/// Lightweight L2-regularized linear regressor for `(pull_comp, density, underlay_layers)`.
#[derive(Debug, Clone, PartialEq)]
pub struct RidgeWeights {
    pub pull_comp: [f64; FEATURE_DIM],
    pub density: [f64; FEATURE_DIM],
    pub underlay: [f64; FEATURE_DIM],
}

impl Default for RidgeWeights {
    fn default() -> Self {
        Self {
            pull_comp: [0.0; FEATURE_DIM],
            density: [0.0; FEATURE_DIM],
            underlay: [0.0; FEATURE_DIM],
        }
    }
}

impl RidgeWeights {
    /// Serializes weights to little-endian `f64` bytes for SQLite `model_weights`.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FEATURE_DIM * 3 * 8);
        for arr in [&self.pull_comp, &self.density, &self.underlay] {
            for &v in arr {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        out
    }

    /// Deserializes weights from little-endian `f64` bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CopilotError> {
        let expected = FEATURE_DIM * 3 * 8;
        if bytes.len() != expected {
            return Err(CopilotError::InvalidSnapshot(format!(
                "expected {expected} weight bytes, got {}",
                bytes.len()
            )));
        }

        let mut vals = [0.0_f64; FEATURE_DIM * 3];
        for (i, &arr) in bytes.as_chunks::<8>().0.iter().enumerate() {
            vals[i] = f64::from_le_bytes(arr);
        }

        let mut w = Self::default();
        w.pull_comp.copy_from_slice(&vals[0..FEATURE_DIM]);
        w.density
            .copy_from_slice(&vals[FEATURE_DIM..FEATURE_DIM * 2]);
        w.underlay
            .copy_from_slice(&vals[FEATURE_DIM * 2..FEATURE_DIM * 3]);
        Ok(w)
    }

    /// Predicts residual delta from the prior given standardized feature vector `x`.
    #[must_use]
    pub fn predict_delta(&self, x: &[f64; FEATURE_DIM]) -> (f64, f64, f64) {
        (
            dot(&self.pull_comp, x),
            dot(&self.density, x),
            dot(&self.underlay, x),
        )
    }
}

/// Converts [`GeometryFeatures`] into a bounded, standardized feature vector.
#[must_use]
pub fn encode_feature_vector(f: &GeometryFeatures) -> [f64; FEATURE_DIM] {
    [
        1.0,
        (f.area_mm2 / 500.0).clamp(0.0, 2.0),
        (f.perimeter_mm / 150.0).clamp(0.0, 2.0),
        (f.min_width_mm / 10.0).clamp(0.0, 2.0),
        (f.avg_width_mm / 10.0).clamp(0.0, 2.0),
        (f.max_width_mm / 10.0).clamp(0.0, 2.0),
        f.max_curvature.clamp(0.0, 2.0),
        (f.hole_count as f64 / 4.0).clamp(0.0, 2.0),
    ]
}

/// Canonical SQLite `model_weights` key for `(fabric_id, object_kind)`.
#[must_use]
pub fn context_key(fabric_id: &str, kind: ObjectKind) -> String {
    format!("{}:{}", fabric_id.to_ascii_lowercase(), kind.as_str())
}

/// Predicts recommended parameters for `features` using SQLite weights when `>= 10` samples exist,
/// falling back safely to deterministic physical priors otherwise.
pub fn predict_parameters(
    db: &CopilotDb,
    features: &GeometryFeatures,
) -> Result<CopilotPrediction, CopilotError> {
    let prior = compute_physical_prior(features);
    let key = context_key(&features.fabric_profile_id, features.object_kind);
    let loaded = db.load_model_weights(&key)?;
    let event_count = db.count_events(&features.fabric_profile_id, features.object_kind)?;

    let (snapshot, source, sample_count) = match loaded {
        Some((blob, n)) if n >= MIN_SAMPLES_FOR_ADAPTATION => {
            let weights = RidgeWeights::from_bytes(&blob)?;
            let x = encode_feature_vector(features);
            let (d_pull, d_dens, d_ul) = weights.predict_delta(&x);
            let blend = ((n - MIN_SAMPLES_FOR_ADAPTATION + 1) as f64 / 10.0).clamp(0.35, 0.90);

            let raw = ParamSnapshot {
                pull_comp_mm: prior.pull_comp_mm + blend * d_pull,
                density_value: prior.density_value + blend * d_dens,
                stitch_angle_deg: prior.stitch_angle_deg,
                underlay_layers: (prior.underlay_layers as f64 + blend * d_ul)
                    .round()
                    .clamp(0.0, 2.0) as usize,
            };
            (
                clamp_to_guardrails(features.object_kind, raw),
                PredictionSource::AdaptiveLocal,
                n,
            )
        }
        _ => (prior, PredictionSource::PhysicalPrior, event_count),
    };

    let warnings = audit_density_warnings(features, snapshot);
    Ok(CopilotPrediction {
        snapshot,
        source,
        sample_count,
        warnings,
    })
}

fn dot(w: &[f64; FEATURE_DIM], x: &[f64; FEATURE_DIM]) -> f64 {
    w.iter().zip(x.iter()).map(|(a, b)| a * b).sum()
}
