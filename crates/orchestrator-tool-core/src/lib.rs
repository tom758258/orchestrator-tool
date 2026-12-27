//! Shared core for orchestrator-tool.
//!
//! The core is intentionally independent of CLI and desktop presentation
//! layers so both can reuse the same orchestration behavior.

pub mod adapters;
pub mod background;
pub mod background_export;
pub mod common_job;
pub mod common_v3;
pub mod config;
pub mod data_context;
pub mod data_processing;
pub mod diagnostics;
pub mod discovery;
pub mod electronicload_setup;
pub mod error_queue;
pub mod example;
pub mod executor;
pub mod inspection;
pub mod interaction;
pub mod live_preflight;
pub mod live_resources;
pub mod live_run;
pub mod manifest;
pub mod manifest_probe;
pub mod meters_setup;
pub mod output_file;
pub mod output_time;
pub mod powers_setup;
pub mod process;
pub mod run;
pub mod run_failure;
pub mod run_preparation;
pub mod scopes_setup;
pub mod serial_setup;
pub mod serial_text;
pub mod status;
pub mod stream_csv;
pub mod template;
pub mod tool;
pub mod tool_instance;
pub mod wavegen_setup;
pub mod worker;
pub mod worker_http;
pub mod workflow;
pub mod workflow_csv;

/// Product name shared by application frontends.
pub const PRODUCT_NAME: &str = "orchestrator-tool";

/// Package version shared by application frontends.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod workflow_export;

pub mod simulation_model;

#[cfg(test)]
#[path = "../../../tests/support/paths.rs"]
mod test_paths;
