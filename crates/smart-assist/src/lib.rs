//! Local adaptive embroidery copilot (`smart-assist`).

pub mod db;
pub mod error;
pub mod snapshot;

pub use db::{CopilotDb, DigitizingEvent};
pub use error::CopilotError;
pub use snapshot::{ParamSnapshot, fabric_id};
