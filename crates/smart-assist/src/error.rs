//! Error types for the local adaptive copilot (`smart-assist`).

use thiserror::Error;

/// Errors returned by [`crate::CopilotDb`] and copilot inference/training operations.
#[derive(Debug, Error)]
pub enum CopilotError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("invalid snapshot format: {0}")]
    InvalidSnapshot(String),
}
