use std::{
    error::Error,
    ffi::OsString,
    fmt,
    path::Path,
    process::ExitStatus,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    common_v3,
    config::Config,
    discovery::{ExecutableStatus, built_in_tool_definitions},
    inspection::inspect_tool,
    meters_setup::{
        AutoZero, DcvInputImpedance, MetersMeasurement, MetersSetup, MetersTriggerMode, RangeMode,
        VmCompSlope,
    },
    process::{CaptureError, run_output_with_timeout},
    tool::ToolId,
    worker::{
        WorkerEventError, WorkerLaunchSpec, WorkerReady, WorkerSession, WorkerShutdownError,
        WorkerStartError, start_worker,
    },
    worker_http::{WorkerClient, WorkerHttpError},
    workflow::ActionId,
};

const WORKER_SCHEMA_VERSION: u32 = 3;
const SERVICE_NAME: &str = "keysight-meter";
const SOFTWARE_TRIGGER_COMMAND: &str = "software_trigger";
const SMOKE_JOB_ID: &str = "orchestrator-meter-smoke";
const POLL_INTERVAL: Duration = Duration::from_millis(50);
static NEXT_CONTROL_JOB: AtomicU64 = AtomicU64::new(0);
fn control_job_id() -> String {
    format!(
        "orchestrator-meter-{}-{}",
        std::process::id(),
        NEXT_CONTROL_JOB.fetch_add(1, Ordering::Relaxed)
    )
}

/// Integer limits advertised by meters-tool capabilities.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetersIntegerLimit {
    pub min: usize,
    pub max: usize,
}

/// Capability limits used by the Desktop Meters setup UI.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetersCapabilityLimits {
    pub buffer_drain_size: MetersIntegerLimit,
    pub sample_count: MetersIntegerLimit,
    pub trigger_count: MetersIntegerLimit,
}

/// Measurement capabilities used by Orchestrator.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetersMeasurementCapabilities {
    pub measurement_name: String,
    pub range_values: Vec<f64>,
    pub nplc_values: Vec<f64>,
    #[serde(default)]
    pub current_terminal_values: Option<Vec<u32>>,
}

/// Model capabilities used by Orchestrator without duplicating meters-tool policy.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MetersCapabilities {
    pub model: String,
    pub model_id: String,
    pub reading_memory_limit: usize,
    pub trigger_modes: Vec<String>,
    pub limits: MetersCapabilityLimits,
    pub measurements: Vec<MetersMeasurementCapabilities>,
}

/// Queries offline model capabilities using the configured executable.
///
/// A missing model queries the executable without `--model` so meters-tool
/// uses its own default fallback profile.
pub fn get_capabilities(
    application_dir: &Path,
    config: &Config,
    model: Option<&str>,
) -> Result<MetersCapabilities, String> {
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &ToolId::meters())
        .expect("meters is built in");
    let inspection = inspect_tool(application_dir, config, &definition)
        .map_err(|error| format!("meters executable inspection failed: {error}"))?;
    if inspection.status() != ExecutableStatus::Available {
        return Err(format!(
            "meters executable is unavailable: {}",
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        ));
    }
    let mut arguments = vec![OsString::from("capabilities"), OsString::from("--json")];
    if let Some(model) = model {
        arguments.push(OsString::from("--model"));
        arguments.push(OsString::from(model));
    }
    let output = run_output_with_timeout(
        inspection
            .resolved()
            .path()
            .expect("available executable has a path"),
        arguments,
        Duration::from_secs(10),
    )
    .map_err(|error| match error {
        CaptureError::Io(error) => format!("meters capabilities query failed: {error}"),
        CaptureError::Timeout => "meters capabilities query timed out after 10 seconds".to_owned(),
    })?;
    if !output.status.success() {
        return Err(format!(
            "meters capabilities query failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_capabilities(&output.stdout)
}

fn parse_capabilities(stdout: &[u8]) -> Result<MetersCapabilities, String> {
    #[derive(Deserialize)]
    struct CapabilityProfile {
        model: String,
        model_id: String,
        reading_memory_limit: usize,
    }

    #[derive(Deserialize)]
    struct Capabilities {
        schema_version: u32,
        event: String,
        capability_profile: CapabilityProfile,
        limits: MetersCapabilityLimits,
        measurements: Vec<MetersMeasurementCapabilities>,
        trigger_modes: Vec<String>,
    }

    let response: Capabilities = serde_json::from_slice(stdout)
        .map_err(|error| format!("meters capabilities returned invalid JSON or shape: {error}"))?;
    if response.schema_version != 2 || response.event != "capabilities" {
        return Err(
            "meters capabilities expected schema_version 2 and event capabilities".to_owned(),
        );
    }
    Ok(MetersCapabilities {
        model: response.capability_profile.model,
        model_id: response.capability_profile.model_id,
        reading_memory_limit: response.capability_profile.reading_memory_limit,
        trigger_modes: response.trigger_modes,
        limits: response.limits,
        measurements: response.measurements,
    })
}

/// Maps setup to `meters-tool start-trigger-record` setup arguments.
/// Call [`MetersSetup::validate`] before using this mapping.
///
/// # Panics
/// Panics if manual range mode has no range value.
pub fn setup_arguments(setup: &MetersSetup) -> Vec<OsString> {
    let mut arguments = vec![
        OsString::from("--measurement"),
        OsString::from(match setup.measurement {
            MetersMeasurement::VoltageDc => "voltage-dc",
            MetersMeasurement::CurrentDc => "current-dc",
        }),
        OsString::from("--auto-range"),
        OsString::from(match setup.range_mode {
            RangeMode::Auto => "on",
            RangeMode::Manual => "off",
        }),
    ];
    if setup.range_mode == RangeMode::Manual {
        arguments.extend([
            OsString::from("--range"),
            OsString::from(
                setup
                    .manual_range
                    .expect("validated manual range mode requires a range")
                    .to_string(),
            ),
        ]);
    }
    arguments.extend([
        OsString::from("--nplc"),
        OsString::from(setup.nplc.to_string()),
        OsString::from("--auto-zero"),
        OsString::from(match setup.auto_zero {
            AutoZero::On => "on",
            AutoZero::Off => "off",
            AutoZero::Once => "once",
        }),
    ]);
    match setup.measurement {
        MetersMeasurement::VoltageDc => {
            if let Some(impedance) = setup.dcv_input_impedance {
                arguments.extend([
                    OsString::from("--dcv-input-impedance"),
                    OsString::from(match impedance {
                        DcvInputImpedance::Default => "default",
                        DcvInputImpedance::TenMegohm => "10m",
                        DcvInputImpedance::Auto => "auto",
                    }),
                ]);
            }
        }
        MetersMeasurement::CurrentDc => {
            if let Some(terminal) = setup.current_terminal {
                arguments.extend([
                    OsString::from("--current-terminal"),
                    OsString::from(terminal.to_string()),
                ]);
            }
        }
    }
    if let Some(slope) = setup.vm_comp_slope {
        arguments.extend([
            OsString::from("--vm-comp-slope"),
            OsString::from(match slope {
                VmCompSlope::Pos => "pos",
                VmCompSlope::Neg => "neg",
            }),
        ]);
    }
    arguments
}

fn trigger_arguments(limit: Option<usize>, setup: &MetersSetup) -> Vec<OsString> {
    let mode = match setup.trigger_mode {
        MetersTriggerMode::Software => "software",
        MetersTriggerMode::Immediate => "immediate",
        MetersTriggerMode::External => "external",
        MetersTriggerMode::SoftwareCustom => "software-custom",
        MetersTriggerMode::ImmediateCustom => "immediate-custom",
        MetersTriggerMode::ExternalCustom => "external-custom",
    };
    let mut arguments = vec!["--trigger-mode".into(), mode.into()];
    if setup.trigger_mode.is_custom() {
        match limit {
            Some(count) => arguments.extend(["--trigger-count".into(), count.to_string().into()]),
            None => arguments.push("--trigger-count-infinite".into()),
        }
        arguments.extend([
            "--sample-count".into(),
            setup.sample_count.to_string().into(),
        ]);
        if let Some(size) = setup.buffer_drain_size {
            arguments.extend(["--buffer-drain-size".into(), size.to_string().into()]);
        }
        if setup.allow_buffer_overflow_risk {
            arguments.push("--allow-buffer-overflow-risk".into());
        }
    } else if let Some(count) = limit {
        arguments.extend(["--max-samples".into(), count.to_string().into()]);
    }
    if setup.trigger_mode.is_external() {
        if let Some(slope) = setup.hw_trigger_slope {
            arguments.extend([
                "--hw-trigger-slope".into(),
                match slope {
                    VmCompSlope::Pos => "pos",
                    VmCompSlope::Neg => "neg",
                }
                .into(),
            ]);
        }
        if let Some(delay) = setup.hw_trigger_delay_s {
            arguments.extend(["--hw-trigger-delay-s".into(), delay.to_string().into()]);
        }
    }
    arguments
}

/// Builds a native finite or infinite streaming source for any Meters mode.
pub fn background_worker_launch_spec(
    executable: &Path,
    mode: crate::run::ExecutionMode,
    resource: Option<&str>,
    limit_count: Option<usize>,
    setup: &MetersSetup,
    backend: crate::config::VisaBackend,
) -> WorkerLaunchSpec {
    let spec = match mode {
        crate::run::ExecutionMode::Simulate => simulate_worker_launch_spec_for_model(
            executable,
            limit_count,
            setup,
            resource.unwrap_or(crate::simulation_model::METERS_DEFAULT_RESOURCE),
        ),
        crate::run::ExecutionMode::Live => live_worker_launch_spec(
            executable,
            resource.expect("validated live resource"),
            limit_count,
            setup,
            backend,
        ),
    };
    let mut arguments = spec.arguments().to_vec();
    arguments.push("--streaming".into());
    WorkerLaunchSpec::new(executable, arguments)
}

/// Sends only the control request. The caller remains the sole event consumer.
pub(crate) fn trigger_background(session: &WorkerSession, timeout: Duration) -> Result<(), String> {
    let job_id = control_job_id();
    let (code, value) = WorkerClient::new(session.ready()).command_with_rejection_timeout(
        &json!({"schema_version": 3, "command": SOFTWARE_TRIGGER_COMMAND, "arguments": {}, "job_id": job_id}),
        timeout,
    ).map_err(|e| e.to_string())?;
    validate_runtime_accepted_response(code, value, session.ready().run_id(), &job_id)
        .map_err(|e| e.to_string())
}

pub fn validate_background_sample(sample: &Value) -> Result<(), String> {
    if sample["value"].as_f64().is_none_or(|v| !v.is_finite())
        || sample["captured"].as_u64().is_none()
        || sample["unit"].as_str().is_none()
        || sample["timestamp_utc"]
            .as_str()
            .is_none_or(|s| chrono::DateTime::parse_from_rfc3339(s).is_err())
    {
        return Err("Invalid Meters sample payload".into());
    }
    if sample["status"] != "ok" {
        return Err(format!("Meters sample quality: {}", sample["status"]));
    }
    Ok(())
}

pub fn validate_background_summary(summary: &Value, received: usize) -> Result<(), String> {
    if summary["ok"] != true
        || summary["captured"].as_u64() != Some(received as u64)
        || summary["errors"] != 0
        || !matches!(
            summary.get("overflow_detected"),
            Some(Value::Null | Value::Bool(false))
        )
        || !matches!(
            summary.get("final_drain_complete"),
            Some(Value::Null | Value::Bool(true))
        )
        || !matches!(
            summary["data_integrity"].as_str(),
            Some("unknown" | "no_loss_detected")
        )
        || !matches!(
            summary["overflow_monitoring"].as_str(),
            Some("off" | "active")
        )
    {
        return Err(format!(
            "Meters termination or data quality unconfirmed: {summary}"
        ));
    }
    if summary["stop_reason"] == "completed"
        && summary["expected_readings"]
            .as_u64()
            .is_some_and(|count| count != received as u64)
    {
        return Err("Meters completed with an unexpected sample count".into());
    }
    Ok(())
}

/// Classifies only a Run-confirmed user stop; ordinary Worker OFF remains strict.
pub(crate) fn validate_stopped_background_summary(
    summary: &Value,
    received: usize,
    exit_code: Option<i32>,
    expected_readings: Option<usize>,
    custom: bool,
) -> Result<bool, String> {
    if !custom {
        validate_background_summary(summary, received)?;
        if exit_code != Some(0)
            || summary["exit_code"] != 0
            || summary.get("fatal_error") != Some(&Value::Null)
            || summary["trigger_count_infinite"] != false
            || summary.get("expected_readings") != Some(&Value::Null)
            || expected_readings.is_some_and(|count| received > count)
        {
            return Err(format!(
                "Meters Simple stop evidence unconfirmed: {summary}"
            ));
        }
        return match summary["stop_reason"].as_str() {
            Some("stop_requested") => Ok(expected_readings.is_none_or(|count| received < count)),
            Some("max_samples_reached") if expected_readings == Some(received) => Ok(false),
            _ => Err(format!(
                "Meters Simple completion evidence unconfirmed: {summary}"
            )),
        };
    }
    if summary["stop_reason"] != "stop_requested" {
        validate_background_summary(summary, received)?;
        if exit_code != Some(0)
            || summary["exit_code"] != 0
            || summary["stop_reason"] != "completed"
            || expected_readings != Some(received)
            || summary.get("expected_readings") != Some(&json!(expected_readings))
            || summary["trigger_count_infinite"] != false
            || summary.get("fatal_error") != Some(&Value::Null)
        {
            return Err("Meters completion evidence is unconfirmed".into());
        }
        return Ok(false);
    }
    let finite_shortfall = summary["trigger_count_infinite"] == false
        && summary["expected_readings"]
            .as_u64()
            .is_some_and(|n| n > received as u64);
    let infinite = summary["trigger_count_infinite"] == true
        && summary.get("expected_readings") == Some(&Value::Null);
    let finite_complete = summary["trigger_count_infinite"] == false
        && summary["expected_readings"].as_u64() == Some(received as u64);
    let monitoring_ok = match summary["overflow_monitoring"].as_str() {
        Some("active") => summary["overflow_detected"] == false,
        Some("off") => matches!(
            summary.get("overflow_detected"),
            Some(Value::Null | Value::Bool(false))
        ),
        _ => false,
    };
    let expected_shortfall_failure = finite_shortfall
        && summary["data_integrity"] == "incomplete"
        && summary["overflow_monitoring"] == "active"
        && summary["ok"] == false
        && summary["exit_code"] == 3
        && exit_code == Some(3);
    let normal_exit = summary["ok"] == true && summary["exit_code"] == 0 && exit_code == Some(0);
    let count_mode_matches = match expected_readings {
        Some(count) => {
            summary["trigger_count_infinite"] == false
                && summary["expected_readings"].as_u64() == Some(count as u64)
        }
        None => infinite,
    };
    if !count_mode_matches
        || !(finite_shortfall || infinite || finite_complete)
        || summary["captured"].as_u64() != Some(received as u64)
        || summary["errors"] != 0
        || summary.get("fatal_error") != Some(&Value::Null)
        || !monitoring_ok
        || !matches!(
            summary.get("final_drain_complete"),
            Some(Value::Null | Value::Bool(true))
        )
        || !(normal_exit || expected_shortfall_failure)
        || !(matches!(
            summary["data_integrity"].as_str(),
            Some("unknown" | "no_loss_detected")
        ) || (finite_shortfall && summary["data_integrity"] == "incomplete"))
    {
        return Err(format!(
            "Meters controlled stop evidence unconfirmed: {summary}"
        ));
    }
    Ok(finite_shortfall || infinite)
}

/// Builds a simulate Worker launch specification from a validated setup.
pub fn simulate_worker_launch_spec(
    executable: impl AsRef<Path>,
    max_samples: Option<usize>,
    setup: &MetersSetup,
) -> WorkerLaunchSpec {
    simulate_worker_launch_spec_for_model(
        executable,
        max_samples,
        setup,
        crate::simulation_model::METERS_DEFAULT_RESOURCE,
    )
}

pub(crate) fn simulate_worker_launch_spec_for_model(
    executable: impl AsRef<Path>,
    max_samples: Option<usize>,
    setup: &MetersSetup,
    resource: &str,
) -> WorkerLaunchSpec {
    WorkerLaunchSpec::new(
        executable.as_ref(),
        [
            OsString::from("start-trigger-record"),
            OsString::from("--resource"),
            OsString::from(resource),
            OsString::from("--simulate"),
        ]
        .into_iter()
        .chain(trigger_arguments(max_samples, setup))
        .chain([
            OsString::from("--status-format"),
            OsString::from("jsonl"),
            OsString::from("--sw-trigger-port"),
            OsString::from("0"),
            OsString::from("--no-csv"),
        ])
        .chain(setup_arguments(setup)),
    )
}

/// Builds live Worker launch details from a validated setup and exact resource.
pub fn live_worker_launch_spec(
    executable: impl AsRef<Path>,
    resource: &str,
    max_samples: Option<usize>,
    setup: &MetersSetup,
    backend: crate::config::VisaBackend,
) -> WorkerLaunchSpec {
    WorkerLaunchSpec::new(
        executable.as_ref(),
        [
            OsString::from("start-trigger-record"),
            OsString::from("--resource"),
            OsString::from(resource),
        ]
        .into_iter()
        .chain(trigger_arguments(max_samples, setup))
        .chain([
            OsString::from("--status-format"),
            OsString::from("jsonl"),
            OsString::from("--sw-trigger-port"),
            OsString::from("0"),
            OsString::from("--no-csv"),
        ])
        .chain(setup_arguments(setup))
        .chain(
            (backend == crate::config::VisaBackend::Py)
                .then_some([OsString::from("--visa-library"), OsString::from("@py")])
                .into_iter()
                .flatten(),
        ),
    )
}

/// Runs the bounded Meters simulate Worker diagnostic.
pub fn run_worker_smoke(
    executable: impl AsRef<Path>,
    startup_timeout: Duration,
    operation_timeout: Duration,
    shutdown_timeout: Duration,
) -> Result<(), MetersSmokeError> {
    let setup = MetersSetup {
        measurement: MetersMeasurement::VoltageDc,
        range_mode: RangeMode::Auto,
        manual_range: None,
        nplc: 1.0,
        auto_zero: AutoZero::On,
        dcv_input_impedance: None,
        current_terminal: None,
        ..MetersSetup::default()
    };
    let spec = simulate_worker_launch_spec(executable, Some(2), &setup);
    let manifest = super::probe_existing_worker_integration(spec.executable(), &ToolId::meters())
        .map_err(MetersSmokeError::InvalidResponse)?;
    let spec = spec.with_manifest(manifest);
    let session = start_worker(&spec, startup_timeout).map_err(MetersSmokeError::Startup)?;
    let operation = run_smoke_operation(session.ready(), operation_timeout);
    let shutdown = session.shutdown(shutdown_timeout);

    match (operation, shutdown) {
        (Ok(()), Ok(status)) if status.success() => Ok(()),
        (Ok(()), Ok(status)) => Err(MetersSmokeError::WorkerExit(status)),
        (Ok(()), Err(error)) => Err(MetersSmokeError::Shutdown(error)),
        (Err(operation), Ok(status)) if !status.success() => {
            Err(MetersSmokeError::OperationAndWorkerExit {
                operation: operation.to_string(),
                status,
            })
        }
        (Err(error), Ok(_)) => Err(error),
        (Err(operation), Err(shutdown)) => Err(MetersSmokeError::OperationAndShutdown {
            operation: operation.to_string(),
            shutdown,
        }),
    }
}

fn run_smoke_operation(
    ready: &WorkerReady,
    operation_timeout: Duration,
) -> Result<(), MetersSmokeError> {
    let deadline = Instant::now() + operation_timeout;
    let client = WorkerClient::new(ready);

    let status = client
        .status_with_timeout(remaining(deadline, operation_timeout)?)
        .map_err(MetersSmokeError::Http)?;
    parse_status(status, ready)?;

    let (http_status, response) = client
        .command_with_timeout(
            &software_trigger_request(),
            remaining(deadline, operation_timeout)?,
        )
        .map_err(MetersSmokeError::Http)?;
    validate_accepted_response(http_status, response, ready.run_id())?;

    loop {
        let status = client
            .status_with_timeout(remaining(deadline, operation_timeout)?)
            .map_err(MetersSmokeError::Http)?;
        let status = parse_status(status, ready)?;
        if status.captured.is_some_and(|captured| captured >= 1) {
            return Ok(());
        }

        let wait = POLL_INTERVAL.min(remaining(deadline, operation_timeout)?);
        thread::sleep(wait);
    }
}

fn remaining(deadline: Instant, timeout: Duration) -> Result<Duration, MetersSmokeError> {
    let now = Instant::now();
    if now >= deadline {
        return Err(MetersSmokeError::OperationTimeout(timeout));
    }
    Ok(deadline.saturating_duration_since(now))
}

fn software_trigger_request() -> Value {
    json!({
        "schema_version": WORKER_SCHEMA_VERSION,
        "command": SOFTWARE_TRIGGER_COMMAND,
        "job_id": SMOKE_JOB_ID
    })
}

#[derive(Deserialize)]
struct StatusResponse {
    schema_version: u32,
    service: String,
    run_id: String,
    captured: Option<u64>,
    #[serde(default)]
    fatal_error: Option<Value>,
    worker_state: String,
}

fn parse_status(value: Value, ready: &WorkerReady) -> Result<StatusResponse, MetersSmokeError> {
    let status: StatusResponse = serde_json::from_value(value)
        .map_err(|error| MetersSmokeError::InvalidResponse(error.to_string()))?;

    if status.schema_version != WORKER_SCHEMA_VERSION {
        return Err(MetersSmokeError::InvalidResponse(format!(
            "status schema_version was {}, expected {WORKER_SCHEMA_VERSION}",
            status.schema_version
        )));
    }
    if status.service != SERVICE_NAME {
        return Err(MetersSmokeError::InvalidResponse(format!(
            "status service was {:?}, expected {SERVICE_NAME:?}",
            status.service
        )));
    }
    if status.run_id != ready.run_id() {
        return Err(MetersSmokeError::InvalidResponse(format!(
            "status run_id was {:?}, expected {:?}",
            status.run_id,
            ready.run_id()
        )));
    }
    if let Some(detail) = status.fatal_error.as_ref() {
        return Err(MetersSmokeError::WorkerFatal(detail.to_string()));
    }
    if status.worker_state == "failed" {
        return Err(MetersSmokeError::WorkerFatal("Worker failed".to_owned()));
    }

    Ok(status)
}

fn validate_accepted_response(
    http_status: u16,
    value: Value,
    run_id: &str,
) -> Result<(), MetersSmokeError> {
    common_v3::command_accepted(
        &value,
        http_status,
        run_id,
        SOFTWARE_TRIGGER_COMMAND,
        SMOKE_JOB_ID,
        "control",
    )
    .map_err(MetersSmokeError::InvalidResponse)?;
    Ok(())
}

/// Errors from the Meters Worker smoke diagnostic.
#[derive(Debug)]
pub enum MetersSmokeError {
    Startup(WorkerStartError),
    Http(WorkerHttpError),
    InvalidResponse(String),
    WorkerFatal(String),
    OperationTimeout(Duration),
    Shutdown(WorkerShutdownError),
    WorkerExit(ExitStatus),
    OperationAndWorkerExit {
        operation: String,
        status: ExitStatus,
    },
    OperationAndShutdown {
        operation: String,
        shutdown: WorkerShutdownError,
    },
}

impl fmt::Display for MetersSmokeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(error) => write!(formatter, "Meters Worker startup failed: {error}"),
            Self::Http(error) => write!(formatter, "Meters Worker HTTP failed: {error}"),
            Self::InvalidResponse(reason) => {
                write!(formatter, "invalid Meters Worker response: {reason}")
            }
            Self::WorkerFatal(detail) => write!(formatter, "Meters Worker fatal error: {detail}"),
            Self::OperationTimeout(timeout) => {
                write!(formatter, "Meters Worker check timed out after {timeout:?}")
            }
            Self::Shutdown(error) => write!(formatter, "Meters Worker shutdown failed: {error}"),
            Self::WorkerExit(status) => write!(formatter, "Meters Worker exited with {status}"),
            Self::OperationAndWorkerExit { operation, status } => write!(
                formatter,
                "Meters Worker check failed: {operation}; Worker also exited with {status}"
            ),
            Self::OperationAndShutdown {
                operation,
                shutdown,
            } => write!(
                formatter,
                "Meters Worker check failed: {operation}; shutdown also failed: {shutdown}"
            ),
        }
    }
}

impl Error for MetersSmokeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Startup(source) => Some(source),
            Self::Http(source) => Some(source),
            Self::Shutdown(source) => Some(source),
            Self::OperationAndShutdown { shutdown, .. } => Some(shutdown),
            Self::InvalidResponse(_)
            | Self::WorkerFatal(_)
            | Self::OperationTimeout(_)
            | Self::WorkerExit(_)
            | Self::OperationAndWorkerExit { .. } => None,
        }
    }
}

/// Runs a single runtime Meters action on an already-started Worker session.
///
/// Single sends `software_trigger` and returns one sample.
/// Software-trigger requests contain no `context`, and include a unique client `job_id`.
pub fn run_action(
    session: &WorkerSession,
    action: &ActionId,
    arguments: &Value,
    timeout: Duration,
) -> Result<Value, MetersActionError> {
    run_action_with_setup(session, action, arguments, &MetersSetup::default(), timeout)
}

/// Runs a Meters action using the configured trigger mode.
pub fn run_action_with_setup(
    session: &WorkerSession,
    action: &ActionId,
    arguments: &Value,
    setup: &MetersSetup,
    timeout: Duration,
) -> Result<Value, MetersActionError> {
    if action.as_str() != "measure" {
        return Err(MetersActionError::UnsupportedAction(action.clone()));
    }
    validate_measure_arguments(arguments)?;
    if setup.trigger_mode != MetersTriggerMode::Software {
        return Err(MetersActionError::InvalidArguments(
            "Foreground Meters requires Single; use Background for other modes".into(),
        ));
    }

    // Only explicit runtime opt-in enables the optional source state.
    // This is read-only readiness monitoring, never a new start command.
    if session.ready().features().get("common.streaming").is_some() {
        session
            .wait_for_stream_active(timeout)
            .map_err(MetersActionError::InvalidResponse)?;
    }

    let client = WorkerClient::new(session.ready());

    let command_deadline = Instant::now() + timeout;
    let job_id = control_job_id();
    let request = json!({
        "schema_version": WORKER_SCHEMA_VERSION,
        "command": SOFTWARE_TRIGGER_COMMAND,
        "arguments": {},
        "job_id": job_id
    });

    let remaining =
        remaining_duration(command_deadline).ok_or(MetersActionError::Timeout(timeout))?;
    let (http_status, response) = client
        .command_with_timeout(&request, remaining)
        .map_err(MetersActionError::Http)?;
    validate_runtime_accepted_response(http_status, response, session.ready().run_id(), &job_id)?;

    let sample_deadline = Instant::now() + timeout;
    loop {
        let Some(remaining) = remaining_duration(sample_deadline) else {
            return Err(MetersActionError::Timeout(timeout));
        };
        match session.recv_event(remaining) {
            Ok(value) => match classify_meters_event(&value, session.ready().run_id()) {
                MetersEventDecision::Continue => {}
                MetersEventDecision::Success(sample) => return Ok(sample),
                MetersEventDecision::Failure(error) => return Err(error),
            },
            Err(WorkerEventError::Timeout(_)) => {
                return Err(MetersActionError::Timeout(timeout));
            }
            Err(WorkerEventError::Disconnected) => {
                return Err(MetersActionError::Disconnected);
            }
            Err(WorkerEventError::Io(error)) => {
                return Err(MetersActionError::Io(error));
            }
            Err(WorkerEventError::InvalidJson(error)) => {
                return Err(MetersActionError::InvalidResponse(error.to_string()));
            }
            Err(WorkerEventError::Protocol(message)) => {
                return Err(MetersActionError::InvalidResponse(message));
            }
        }
    }
}

fn validate_measure_arguments(arguments: &Value) -> Result<(), MetersActionError> {
    let object = arguments.as_object().ok_or_else(|| {
        MetersActionError::InvalidArguments("arguments must be a JSON object".to_owned())
    })?;
    if !object.is_empty() {
        return Err(MetersActionError::InvalidArguments(
            "unexpected argument field".to_owned(),
        ));
    }
    Ok(())
}

fn validate_runtime_accepted_response(
    http_status: u16,
    value: Value,
    run_id: &str,
    job_id: &str,
) -> Result<(), MetersActionError> {
    common_v3::command_accepted(
        &value,
        http_status,
        run_id,
        SOFTWARE_TRIGGER_COMMAND,
        job_id,
        "control",
    )
    .map_err(MetersActionError::InvalidResponse)?;
    Ok(())
}

enum MetersEventDecision {
    Continue,
    Success(Value),
    Failure(MetersActionError),
}

fn classify_meters_event(value: &Value, expected_run_id: &str) -> MetersEventDecision {
    let event = value.get("event").and_then(Value::as_str).unwrap_or("");
    match event {
        "sample" => match value.get("run_id").and_then(Value::as_str) {
            Some(run_id) if run_id == expected_run_id => {
                MetersEventDecision::Success(value.clone())
            }
            Some(run_id) => MetersEventDecision::Failure(MetersActionError::InvalidResponse(
                format!("sample run_id mismatch: expected {expected_run_id:?}, got {run_id:?}"),
            )),
            None => MetersEventDecision::Failure(MetersActionError::InvalidResponse(
                "sample missing run_id".to_owned(),
            )),
        },
        "error" => {
            let detail = extract_meters_diagnostic(value)
                .unwrap_or_else(|| "Meters Worker reported error".to_owned());
            if value["scope"] == "worker" && value["fatal"] == true {
                MetersEventDecision::Failure(MetersActionError::WorkerFatal(detail))
            } else {
                MetersEventDecision::Failure(MetersActionError::InvalidResponse(detail))
            }
        }
        "summary" => {
            if let Some(detail) = extract_meters_diagnostic(value) {
                MetersEventDecision::Failure(MetersActionError::WorkerFatal(detail))
            } else {
                MetersEventDecision::Failure(MetersActionError::InvalidResponse(
                    "Meters Worker ended before producing a sample".to_owned(),
                ))
            }
        }
        "status" | "message" => MetersEventDecision::Continue,
        _ => MetersEventDecision::Continue,
    }
}

fn extract_meters_diagnostic(value: &Value) -> Option<String> {
    if let Some(message) = value["error"]["message"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(message.to_owned());
    }
    if let Some(message) = value
        .get("message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(message.to_owned());
    }
    if let Some(fatal) = value.get("fatal_error")
        && let Some(object) = fatal.as_object()
    {
        if let Some(message) = object
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(message.to_owned());
        }
        if let Some(code) = object
            .get("code")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(code.to_owned());
        }
    }
    None
}

fn remaining_duration(deadline: Instant) -> Option<Duration> {
    let now = Instant::now();
    if now >= deadline {
        None
    } else {
        Some(deadline.saturating_duration_since(now))
    }
}

/// Errors from Meters runtime action execution.
#[derive(Debug)]
pub enum MetersActionError {
    UnsupportedAction(ActionId),
    InvalidArguments(String),
    Http(WorkerHttpError),
    InvalidResponse(String),
    Timeout(Duration),
    Disconnected,
    Io(std::io::Error),
    WorkerFatal(String),
}

impl fmt::Display for MetersActionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedAction(action) => {
                write!(formatter, "unsupported Meters action {action}")
            }
            Self::InvalidArguments(reason) => {
                write!(formatter, "invalid Meters arguments: {reason}")
            }
            Self::Http(error) => write!(formatter, "Meters Worker HTTP failed: {error}"),
            Self::InvalidResponse(reason) => {
                write!(formatter, "invalid Meters Worker response: {reason}")
            }
            Self::Timeout(timeout) => {
                write!(
                    formatter,
                    "Meters runtime action timed out after {timeout:?}"
                )
            }
            Self::Disconnected => write!(formatter, "Meters Worker event channel disconnected"),
            Self::Io(error) => write!(formatter, "Meters Worker event I/O error: {error}"),
            Self::WorkerFatal(detail) => write!(formatter, "Meters Worker fatal error: {detail}"),
        }
    }
}

impl Error for MetersActionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Http(source) => Some(source),
            Self::Io(source) => Some(source),
            Self::UnsupportedAction(_)
            | Self::InvalidArguments(_)
            | Self::InvalidResponse(_)
            | Self::Timeout(_)
            | Self::Disconnected
            | Self::WorkerFatal(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    fn capabilities_payload(event: &str, schema_version: u32) -> String {
        serde_json::json!({
            "schema_version": schema_version,
            "event": event,
            "capability_profile": {
                "model": "34461A",
                "model_id": "keysight-34461a",
                "reading_memory_limit": 10000,
                "other": true
            },
            "limits": {
                "buffer_drain_size": { "min": 1, "max": 10000 },
                "sample_count": { "min": 1, "max": 1000000 },
                "trigger_count": { "min": 1, "max": 1000000 },
                "other": { "min": 0, "max": 1 }
            },
            "measurements": [
                {
                    "measurement_name": "voltage-dc",
                    "range_values": [0.1, 10],
                    "nplc_values": [0.02, 0.2, 1],
                    "other": true
                },
                {
                    "measurement_name": "current-dc",
                    "range_values": [0.0001, 0.001],
                    "nplc_values": [0.02, 1]
                }
            ],
            "trigger_modes": [
                "software", "immediate", "immediate-custom",
                "software-custom", "external-custom"
            ],
            "other": true
        })
        .to_string()
    }

    #[test]
    fn capabilities_parse_v2_with_additive_fields() {
        let payload = capabilities_payload("capabilities", 2);
        let capabilities = super::parse_capabilities(payload.as_bytes()).unwrap();
        assert_eq!(capabilities.model, "34461A");
        assert_eq!(capabilities.model_id, "keysight-34461a");
        assert_eq!(capabilities.reading_memory_limit, 10_000);
        assert!(
            capabilities
                .trigger_modes
                .contains(&"external-custom".to_owned())
        );
        assert_eq!(capabilities.limits.sample_count.max, 1_000_000);
        assert_eq!(capabilities.limits.buffer_drain_size.max, 10_000);
        assert_eq!(
            capabilities.measurements[0].nplc_values,
            vec![0.02, 0.2, 1.0]
        );
        assert_eq!(capabilities.measurements[0].range_values, vec![0.1, 10.0]);
        assert_eq!(
            capabilities.measurements[1].range_values,
            vec![0.0001, 0.001]
        );
    }

    #[test]
    fn capabilities_reject_invalid_contract() {
        for payload in [
            capabilities_payload("capabilities", 1),
            capabilities_payload("other", 2),
            r#"{"schema_version":2,"event":"capabilities","measurements":[]}"#.to_owned(),
        ] {
            assert!(super::parse_capabilities(payload.as_bytes()).is_err());
        }
    }

    use std::{ffi::OsString, path::Path};

    use serde_json::json;

    use crate::meters_setup::{
        AutoZero, DcvInputImpedance, MetersMeasurement, MetersSetup, MetersTriggerMode, RangeMode,
        VmCompSlope,
    };

    use super::{
        MetersActionError, MetersEventDecision, classify_meters_event, simulate_worker_launch_spec,
        software_trigger_request,
    };

    #[test]
    fn meters_setup_arguments_dcv_manual() {
        let mut setup = MetersSetup {
            measurement: MetersMeasurement::VoltageDc,
            range_mode: RangeMode::Manual,
            manual_range: Some(10.0),
            nplc: 1.0,
            auto_zero: AutoZero::Once,
            dcv_input_impedance: Some(DcvInputImpedance::TenMegohm),
            current_terminal: None,
            ..MetersSetup::default()
        };
        setup.validate().unwrap();
        let expected = [
            "--measurement",
            "voltage-dc",
            "--auto-range",
            "off",
            "--range",
            "10",
            "--nplc",
            "1",
            "--auto-zero",
            "once",
            "--dcv-input-impedance",
            "10m",
        ]
        .map(OsString::from);
        assert_eq!(super::setup_arguments(&setup), expected);

        setup.current_terminal = Some(3);
        assert_eq!(super::setup_arguments(&setup), expected);

        setup.dcv_input_impedance = None;
        assert_eq!(super::setup_arguments(&setup), expected[..10]);

        setup.vm_comp_slope = Some(VmCompSlope::Pos);
        assert_eq!(
            super::setup_arguments(&setup),
            expected[..10]
                .iter()
                .cloned()
                .chain([OsString::from("--vm-comp-slope"), OsString::from("pos")])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn meters_setup_arguments_dci_auto() {
        let mut setup = MetersSetup {
            measurement: MetersMeasurement::CurrentDc,
            range_mode: RangeMode::Auto,
            manual_range: None,
            nplc: 0.2,
            auto_zero: AutoZero::On,
            dcv_input_impedance: None,
            current_terminal: Some(3),
            ..MetersSetup::default()
        };
        setup.validate().unwrap();
        let expected = [
            "--measurement",
            "current-dc",
            "--auto-range",
            "on",
            "--nplc",
            "0.2",
            "--auto-zero",
            "on",
            "--current-terminal",
            "3",
        ]
        .map(OsString::from);
        assert_eq!(super::setup_arguments(&setup), expected);

        setup.manual_range = Some(10.0);
        assert_eq!(super::setup_arguments(&setup), expected);

        setup.dcv_input_impedance = Some(DcvInputImpedance::TenMegohm);
        assert_eq!(super::setup_arguments(&setup), expected);

        setup.current_terminal = None;
        assert_eq!(super::setup_arguments(&setup), expected[..8]);

        setup.vm_comp_slope = Some(VmCompSlope::Neg);
        assert_eq!(
            super::setup_arguments(&setup),
            expected[..8]
                .iter()
                .cloned()
                .chain([OsString::from("--vm-comp-slope"), OsString::from("neg")])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn meters_live_contract_shape_is_correct() {
        let resource = " USB0::Vendor::Serial With Spaces::INSTR ";
        let setup = MetersSetup {
            measurement: MetersMeasurement::VoltageDc,
            range_mode: RangeMode::Auto,
            manual_range: None,
            nplc: 1.0,
            auto_zero: AutoZero::On,
            dcv_input_impedance: None,
            current_terminal: None,
            ..MetersSetup::default()
        };
        let spec = super::live_worker_launch_spec(
            "meters-tool.exe",
            resource,
            Some(2),
            &setup,
            crate::config::VisaBackend::System,
        );
        assert_eq!(spec.executable(), Path::new("meters-tool.exe"));
        assert_eq!(
            spec.arguments(),
            [
                OsString::from("start-trigger-record"),
                OsString::from("--resource"),
                OsString::from(resource),
                OsString::from("--trigger-mode"),
                OsString::from("software"),
                OsString::from("--max-samples"),
                OsString::from("2"),
                OsString::from("--status-format"),
                OsString::from("jsonl"),
                OsString::from("--sw-trigger-port"),
                OsString::from("0"),
                OsString::from("--no-csv"),
            ]
            .into_iter()
            .chain(super::setup_arguments(&setup))
            .collect::<Vec<_>>()
        );
        let py = super::live_worker_launch_spec(
            "meters-tool.exe",
            resource,
            Some(2),
            &setup,
            crate::config::VisaBackend::Py,
        );
        assert_eq!(&py.arguments()[..spec.arguments().len()], spec.arguments());
        assert_eq!(
            &py.arguments()[spec.arguments().len()..],
            ["--visa-library", "@py"]
        );
    }

    #[test]
    fn meters_event_matching_sample_is_success() {
        let value = json!({
            "event": "sample",
            "run_id": "run-123",
            "value": 1.23
        });
        assert!(matches!(
            classify_meters_event(&value, "run-123"),
            MetersEventDecision::Success(v) if v["event"] == "sample"
        ));
    }

    #[test]
    fn meters_event_mismatched_and_missing_run_id_are_invalid_response() {
        let mismatched = json!({
            "event": "sample",
            "run_id": "other-run",
            "value": 1.23
        });
        assert!(matches!(
            classify_meters_event(&mismatched, "run-123"),
            MetersEventDecision::Failure(MetersActionError::InvalidResponse(_))
        ));

        let missing = json!({
            "event": "sample",
            "value": 1.23
        });
        assert!(matches!(
            classify_meters_event(&missing, "run-123"),
            MetersEventDecision::Failure(MetersActionError::InvalidResponse(_))
        ));
    }

    #[test]
    fn meters_event_error_is_worker_fatal() {
        let value = json!({
            "event": "error",
            "run_id": "run-123", "scope":"worker", "fatal":true,
            "error":{"category":"worker","code":"sensor_fault",
                "message":"sensor fault","details":{}}
        });
        assert!(matches!(
            classify_meters_event(&value, "run-123"),
            MetersEventDecision::Failure(MetersActionError::WorkerFatal(msg)) if msg.contains("sensor fault")
        ));

        let with_fatal = json!({
            "event": "error",
            "scope":"worker","fatal":true,
            "error":{"category":"worker","code":"fatal",
                "message":"fatal sensor error","details":{}},
            "run_id": "run-123"
        });
        assert!(matches!(
            classify_meters_event(&with_fatal, "run-123"),
            MetersEventDecision::Failure(MetersActionError::WorkerFatal(_))
        ));
    }

    #[test]
    fn meters_event_summary_before_sample_is_failure() {
        let summary = json!({
            "event": "summary",
            "run_id": "run-123",
            "count": 0
        });
        assert!(matches!(
            classify_meters_event(&summary, "run-123"),
            MetersEventDecision::Failure(MetersActionError::InvalidResponse(msg)) if msg.contains("before producing a sample")
        ));

        let summary_with_fatal = json!({
            "event": "summary",
            "run_id": "run-123",
            "fatal_error": {"category":"worker","code":"early",
                "message":"early termination","details":{}}
        });
        assert!(matches!(
            classify_meters_event(&summary_with_fatal, "run-123"),
            MetersEventDecision::Failure(MetersActionError::WorkerFatal(msg)) if msg.contains("early termination")
        ));
    }

    #[test]
    fn meters_event_harmless_events_are_ignored() {
        for value in [
            json!({"event": "status", "run_id": "run-123"}),
            json!({"event": "message", "run_id": "run-123", "message": "calibrating"}),
            json!({"event": "heartbeat", "run_id": "run-123"}),
        ] {
            assert!(matches!(
                classify_meters_event(&value, "run-123"),
                MetersEventDecision::Continue
            ));
        }
    }

    #[test]
    fn meters_simulate_contract_shape_is_correct() {
        let setup = MetersSetup {
            measurement: MetersMeasurement::VoltageDc,
            range_mode: RangeMode::Auto,
            manual_range: None,
            nplc: 1.0,
            auto_zero: AutoZero::On,
            dcv_input_impedance: None,
            current_terminal: None,
            ..MetersSetup::default()
        };
        let spec = simulate_worker_launch_spec(Path::new("meters-tool.exe"), Some(2), &setup);

        assert_eq!(spec.executable(), Path::new("meters-tool.exe"));
        assert_eq!(
            spec.arguments(),
            [
                OsString::from("start-trigger-record"),
                OsString::from("--resource"),
                OsString::from("SIM::34461A"),
                OsString::from("--simulate"),
                OsString::from("--trigger-mode"),
                OsString::from("software"),
                OsString::from("--max-samples"),
                OsString::from("2"),
                OsString::from("--status-format"),
                OsString::from("jsonl"),
                OsString::from("--sw-trigger-port"),
                OsString::from("0"),
                OsString::from("--no-csv"),
            ]
            .into_iter()
            .chain(super::setup_arguments(&setup))
            .collect::<Vec<_>>()
        );
        assert_eq!(
            software_trigger_request(),
            json!({
                "schema_version": 3,
                "command": "software_trigger",
                "job_id": "orchestrator-meter-smoke"
            })
        );
    }

    #[test]
    fn background_launches_keep_simple_and_custom_parameters_separate() {
        for (trigger_mode, cli_mode) in [
            (MetersTriggerMode::Software, "software"),
            (MetersTriggerMode::Immediate, "immediate"),
            (MetersTriggerMode::External, "external"),
            (MetersTriggerMode::SoftwareCustom, "software-custom"),
            (MetersTriggerMode::ImmediateCustom, "immediate-custom"),
            (MetersTriggerMode::ExternalCustom, "external-custom"),
        ] {
            let setup = MetersSetup {
                trigger_mode,
                sample_count: 3,
                buffer_drain_size: Some(50),
                allow_buffer_overflow_risk: true,
                hw_trigger_slope: Some(VmCompSlope::Neg),
                hw_trigger_delay_s: Some(0.25),
                ..Default::default()
            };
            for limit in [Some(7), None] {
                for mode in [
                    crate::run::ExecutionMode::Simulate,
                    crate::run::ExecutionMode::Live,
                ] {
                    let spec = super::background_worker_launch_spec(
                        Path::new("meters-tool.exe"),
                        mode,
                        Some("USB0::Meter::INSTR"),
                        limit,
                        &setup,
                        crate::config::VisaBackend::System,
                    );
                    let args = spec.arguments();
                    let has = |flag: &str| args.iter().any(|arg| arg == flag);
                    assert!(
                        args.windows(2)
                            .any(|pair| pair == ["--trigger-mode", cli_mode])
                    );
                    assert!(has("--streaming") && has("--status-format"));
                    assert_eq!(
                        has("--max-samples"),
                        !trigger_mode.is_custom() && limit.is_some()
                    );
                    assert_eq!(
                        has("--trigger-count"),
                        trigger_mode.is_custom() && limit.is_some()
                    );
                    assert_eq!(
                        has("--trigger-count-infinite"),
                        trigger_mode.is_custom() && limit.is_none()
                    );
                    assert_eq!(has("--sample-count"), trigger_mode.is_custom());
                    assert_eq!(has("--buffer-drain-size"), trigger_mode.is_custom());
                    assert_eq!(
                        has("--allow-buffer-overflow-risk"),
                        trigger_mode.is_custom()
                    );
                    assert_eq!(has("--hw-trigger-slope"), trigger_mode.is_external());
                    assert_eq!(has("--hw-trigger-delay-s"), trigger_mode.is_external());
                    for (flag, expected) in [
                        ("--max-samples", "7"),
                        ("--trigger-count", "7"),
                        ("--sample-count", "3"),
                        ("--buffer-drain-size", "50"),
                        ("--hw-trigger-slope", "neg"),
                        ("--hw-trigger-delay-s", "0.25"),
                        ("--status-format", "jsonl"),
                    ] {
                        if has(flag) {
                            assert!(args.windows(2).any(|pair| pair == [flag, expected]));
                        }
                    }
                    assert!(!has("--timer-interval-s"));
                }
            }
        }
    }
}
