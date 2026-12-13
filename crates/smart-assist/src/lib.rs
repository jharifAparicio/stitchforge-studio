//! Local adaptive embroidery copilot (`smart-assist`).

pub mod db;
pub mod error;
pub mod predictor;
pub mod priors;
pub mod snapshot;
pub mod trainer;

pub use db::{CopilotDb, DigitizingEvent};
pub use error::CopilotError;
pub use predictor::{MIN_SAMPLES_FOR_ADAPTATION, RidgeWeights, predict_parameters};
pub use priors::{
    CopilotPrediction, PredictionSource, audit_density_warnings, clamp_to_guardrails,
    compute_physical_prior,
};
pub use snapshot::{ParamSnapshot, fabric_id};
pub use trainer::{retrain_context, train_on_saved_document};
