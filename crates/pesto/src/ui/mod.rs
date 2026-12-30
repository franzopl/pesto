//! Upload progress presentation.
//!
//! Module map: `state` holds the render state, `reducer` applies progress
//! events to it, `metrics` and `format` compute and format derived values,
//! `terminal`, `render` and `wizard` emit the concrete presentations, and
//! `setup_report` describes a config.

mod format;
mod metrics;
mod reducer;
pub mod render;
pub mod setup_report;
mod state;
pub mod terminal;
pub mod wizard;
