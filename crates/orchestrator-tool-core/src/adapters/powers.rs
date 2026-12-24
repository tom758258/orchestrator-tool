use std::{
    collections::BTreeSet,
    error::Error,
    ffi::OsString,
    fmt,
    path::Path,
    process::ExitStatus,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    config::Config,
    discovery::{ExecutableStatus, built_in_tool_definitions},
    inspection::inspect_tool,
    powers_setup::PowersProtectionChannelSetup,
    process::{CaptureError, run_output_with_timeout},
    run::ExecutionMode,
    tool::ToolId,
    worker::{
        WorkerLaunchSpec, WorkerSession, WorkerShutdownError, WorkerStartError, start_worker,
    },
    worker_http::{WorkerClient, WorkerHttpError},
    workflow::ActionId,
};

const WORKER_SCHEMA_VERSION: u32 = 3;
const READ_STATUS_COMMAND: &str = "read-status";
const SIMULATION_MODEL_ID: &str = crate::simulation_model::POWERS_DEFAULT_ID;
// The fixed SIM planning identity is E36312A; do not infer coverage from a reply.
const SIMULATION_CHANNELS: [u32; 3] = [1, 2, 3];
pub(crate) const SIMULATION_RESOURCE: &str = crate::simulation_model::POWERS_DEFAULT_RESOURCE;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PowersProtectionFeatures {
    pub ovp_voltage: bool,
    pub ocp: bool,
    pub ocp_delay: bool,
    pub ocp_delay_triggers: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PowersCapabilities {
    pub model_id: String,
    pub model_name: String,
    pub channels: Vec<u32>,
    pub protection_features: PowersProtectionFeatures,
    #[serde(default)]
    pub command_support: std::collections::BTreeMap<String, PowersCommandSupport>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PowersCommandSupport {
    pub simulate: bool,
}

pub(crate) fn validate_preflight_action(
    action: &str,
    arguments: &Value,
    caps: &PowersCapabilities,
    check: &mut crate::live_preflight::CapabilityCheck<'_>,
) {
    if matches!(
        action,
        "set-output" | "output-on" | "output-off" | "protection-status" | "measure"
    ) && let Some(channel) = arguments.get("channel")
        && !(action == "protection-status" && channel == "all")
    {
        check.option("channel", channel, Some(json!(caps.channels)));
    }
}

pub(crate) fn validate_preflight_setup(
    setup: &crate::powers_setup::PowersSetup,
    caps: &PowersCapabilities,
    check: &mut crate::live_preflight::CapabilityCheck<'_>,
) {
    if let Some(protection) = &setup.protection {
        for record in &protection.channels {
            check.option(
                "channel",
                &json!(record.channel),
                Some(json!(caps.channels)),
            );
            let fields =
                serde_json::to_value(record).expect("finite validated protection settings");
            for (field, supported) in [
                ("ovp_voltage", caps.protection_features.ovp_voltage),
                ("ocp", caps.protection_features.ocp),
                ("ocp_delay", caps.protection_features.ocp_delay),
            ] {
                if let Some(value) = fields.get(field)
                    && !supported
                {
                    check.option(
                        &format!("CH{} {field}", record.channel),
                        value,
                        Some(json!([])),
                    );
                }
            }
            if let Some(value) = fields.get("ocp_delay_trigger") {
                check.option(
                    &format!("CH{} ocp_delay_trigger", record.channel),
                    value,
                    Some(json!(caps.protection_features.ocp_delay_triggers)),
                );
            }
        }
    }
}

pub fn get_capabilities(
    application_dir: &Path,
    config: &Config,
    model_id: &str,
) -> Result<PowersCapabilities, String> {
    if model_id.trim().is_empty() {
        return Err("Powers canonical model ID is missing".into());
    }
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &ToolId::powers())
        .expect("powers is built in");
    let inspection = inspect_tool(application_dir, config, &definition)
        .map_err(|error| format!("powers executable inspection failed: {error}"))?;
    if inspection.status() != ExecutableStatus::Available {
        return Err("powers executable is unavailable".into());
    }
    let output = run_output_with_timeout(
        inspection
            .resolved()
            .path()
            .expect("available executable has a path"),
        ["capabilities", "--model", model_id, "--json"],
        Duration::from_secs(10),
    )
    .map_err(|error| match error {
        CaptureError::Io(error) => format!("powers capabilities query failed: {error}"),
        CaptureError::Timeout => "powers capabilities query timed out after 10 seconds".into(),
    })?;
    if !output.status.success() {
        return Err(format!(
            "powers capabilities query failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_capabilities(&output.stdout, model_id)
}

pub fn get_capabilities_for_mode(
    application_dir: &Path,
    config: &Config,
    execution_mode: ExecutionMode,
    live_model_id: Option<&str>,
) -> Result<PowersCapabilities, String> {
    let model_id = match execution_mode {
        ExecutionMode::Simulate => {
            crate::simulation_model::resolve("powers", live_model_id)?
                .expect("Powers model")
                .id
        }
        ExecutionMode::Live => live_model_id
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| "Powers canonical model ID is missing".to_owned())?,
    };
    get_capabilities(application_dir, config, model_id)
}

fn parse_capabilities(
    stdout: &[u8],
    requested_model_id: &str,
) -> Result<PowersCapabilities, String> {
    #[derive(Deserialize)]
    struct Command {
        name: String,
    }
    #[derive(Deserialize)]
    struct Response {
        schema_version: u32,
        ok: bool,
        status: String,
        command: Command,
        data: PowersCapabilities,
    }
    let response: Response = serde_json::from_slice(stdout)
        .map_err(|error| format!("powers capabilities returned invalid JSON or shape: {error}"))?;
    if response.schema_version != 2
        || !response.ok
        || response.status != "ok"
        || response.command.name != "capabilities"
        || response.data.model_id != requested_model_id
        || response.data.model_name.trim().is_empty()
        || response.data.channels.contains(&0)
    {
        return Err("powers capabilities returned invalid success data".into());
    }
    Ok(response.data)
}

/// Builds the Powers Worker launch specification used for simulate diagnostics.
pub fn simulate_worker_launch_spec(executable: impl AsRef<Path>) -> WorkerLaunchSpec {
    build_simulate_spec(
        executable.as_ref(),
        SIMULATION_MODEL_ID,
        SIMULATION_RESOURCE,
        SIMULATION_CHANNELS.to_vec(),
    )
}

/// Resolve an alternate simulation identity before starting a Worker.
pub fn simulate_worker_launch_spec_for_model(
    executable: &Path,
    application_dir: &Path,
    config: &Config,
    model_id: Option<&str>,
) -> Result<WorkerLaunchSpec, String> {
    let model = crate::simulation_model::resolve("powers", model_id)?.expect("Powers model");
    let capabilities = get_capabilities(application_dir, config, model.id)?;
    let unique = capabilities
        .channels
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    if unique.is_empty() || unique.len() != capabilities.channels.len() {
        return Err("Invalid Powers simulation channel capabilities".into());
    }
    Ok(build_simulate_spec(
        executable,
        model.id,
        model.resource.expect("Powers simulation resource"),
        capabilities.channels,
    ))
}

fn build_simulate_spec(
    executable: &Path,
    model: &str,
    resource: &str,
    channels: Vec<u32>,
) -> WorkerLaunchSpec {
    let mut spec = WorkerLaunchSpec::new(
        executable,
        [
            OsString::from("worker"),
            OsString::from("--mode"),
            OsString::from("simulate"),
            OsString::from("--resource"),
            OsString::from(resource),
            OsString::from("--control-port"),
            OsString::from("0"),
            OsString::from("--artifact-mode"),
            OsString::from("memory"),
        ],
    )
    .with_per_command_context(json!({"mode":"simulate","planning_model_id":model}));
    spec.powers_simulation_channels = Some(channels);
    spec
}

/// Builds live Worker launch details using the exact caller-supplied resource.
pub fn live_worker_launch_spec(executable: impl AsRef<Path>, resource: &str) -> WorkerLaunchSpec {
    WorkerLaunchSpec::new(
        executable.as_ref(),
        [
            OsString::from("worker"),
            OsString::from("--mode"),
            OsString::from("live"),
            OsString::from("--resource"),
            OsString::from(resource),
            OsString::from("--control-port"),
            OsString::from("0"),
            OsString::from("--artifact-mode"),
            OsString::from("memory"),
        ],
    )
}

/// Runs the bounded Powers simulate Worker diagnostic.
pub fn run_worker_smoke(
    executable: impl AsRef<Path>,
    startup_timeout: Duration,
    operation_timeout: Duration,
    shutdown_timeout: Duration,
) -> Result<(), PowersSmokeError> {
    let spec = simulate_worker_launch_spec(executable);
    let manifest = super::probe_existing_worker_integration(spec.executable(), &ToolId::powers())
        .map_err(PowersSmokeError::InvalidResponse)?;
    let spec = spec.with_manifest(manifest);
    let session = start_worker(&spec, startup_timeout).map_err(PowersSmokeError::Startup)?;
    let operation = run_smoke_operation(&session, operation_timeout);
    let shutdown = session.shutdown(shutdown_timeout);

    match (operation, shutdown) {
        (Ok(()), Ok(status)) if status.success() => Ok(()),
        (Ok(()), Ok(status)) => Err(PowersSmokeError::WorkerExit(status)),
        (Ok(()), Err(error)) => Err(PowersSmokeError::Shutdown(error)),
        (Err(operation), Ok(status)) if !status.success() => {
            Err(PowersSmokeError::OperationAndWorkerExit {
                operation: operation.to_string(),
                status,
            })
        }
        (Err(error), Ok(_)) => Err(error),
        (Err(operation), Err(shutdown)) => Err(PowersSmokeError::OperationAndShutdown {
            operation: operation.to_string(),
            shutdown,
        }),
    }
}

fn common_failure_detail(error: &Value) -> Option<String> {
    let code = error["code"].as_str().filter(|s| !s.is_empty());
    let message = error["message"].as_str().filter(|s| !s.is_empty());
    match (code, message) {
        (Some(code), Some(message)) => Some(format!("{code}: {message}")),
        (Some(code), None) => Some(code.to_owned()),
        (None, Some(message)) => Some(message.to_owned()),
        (None, None) => None,
    }
}

fn run_smoke_operation(
    session: &WorkerSession,
    operation_timeout: Duration,
) -> Result<(), PowersSmokeError> {
    let client = WorkerClient::new(session.ready());
    let initial = client
        .status_with_timeout(operation_timeout)
        .map_err(PowersSmokeError::Http)?;
    if initial["worker_state"] == "failed" || !initial["fatal_error"].is_null() {
        return Err(PowersSmokeError::WorkerFatal(
            common_failure_detail(&initial["fatal_error"])
                .unwrap_or_else(|| "Worker reported fatal status".to_owned()),
        ));
    }
    let request = read_status_request();
    let job_id = format!(
        "orchestrator-powers-smoke-{}-{}",
        std::process::id(),
        NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed)
    );
    let terminal = session
        .run_async_job(
            READ_STATUS_COMMAND,
            &request["arguments"],
            Some(request["context"].clone()),
            &job_id,
            operation_timeout,
        )
        .map_err(PowersSmokeError::InvalidResponse)?;
    match terminal["state"].as_str() {
        Some("succeeded") if terminal["result"]["ok"] == true => Ok(()),
        Some("failed" | "cancelled") => Err(PowersSmokeError::TerminalFailure {
            status: terminal["state"].as_str().unwrap_or("failed").to_owned(),
            detail: common_failure_detail(&terminal["error"]),
        }),
        _ => Err(PowersSmokeError::InvalidResponse(
            "read-status Job did not confirm successful result.ok".into(),
        )),
    }
}

fn read_status_request() -> Value {
    json!({
        "schema_version": WORKER_SCHEMA_VERSION,
        "command": READ_STATUS_COMMAND,
        "arguments": { "channel": "all" },
        "context": {
            "mode": "simulate",
            "planning_model_id": SIMULATION_MODEL_ID
        }
    })
}

/// Errors from the Powers Worker smoke diagnostic.
#[derive(Debug)]
pub enum PowersSmokeError {
    Startup(WorkerStartError),
    Http(WorkerHttpError),
    InvalidResponse(String),
    TerminalFailure {
        status: String,
        detail: Option<String>,
    },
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

impl fmt::Display for PowersSmokeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Startup(error) => write!(formatter, "Powers Worker startup failed: {error}"),
            Self::Http(error) => write!(formatter, "Powers Worker HTTP failed: {error}"),
            Self::InvalidResponse(reason) => {
                write!(formatter, "invalid Powers Worker response: {reason}")
            }
            Self::TerminalFailure { status, detail } => {
                write!(formatter, "Powers read-status job ended with {status}")?;
                if let Some(detail) = detail {
                    write!(formatter, ": {detail}")?;
                }
                Ok(())
            }
            Self::WorkerFatal(detail) => write!(formatter, "Powers Worker fatal error: {detail}"),
            Self::OperationTimeout(timeout) => {
                write!(formatter, "Powers Worker check timed out after {timeout:?}")
            }
            Self::Shutdown(error) => write!(formatter, "Powers Worker shutdown failed: {error}"),
            Self::WorkerExit(status) => write!(formatter, "Powers Worker exited with {status}"),
            Self::OperationAndWorkerExit { operation, status } => write!(
                formatter,
                "Powers Worker check failed: {operation}; Worker also exited with {status}"
            ),
            Self::OperationAndShutdown {
                operation,
                shutdown,
            } => write!(
                formatter,
                "Powers Worker check failed: {operation}; shutdown also failed: {shutdown}"
            ),
        }
    }
}

impl Error for PowersSmokeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Startup(source) => Some(source),
            Self::Http(source) => Some(source),
            Self::Shutdown(source) => Some(source),
            Self::OperationAndShutdown { shutdown, .. } => Some(shutdown),
            Self::InvalidResponse(_)
            | Self::TerminalFailure { .. }
            | Self::WorkerFatal(_)
            | Self::OperationTimeout(_)
            | Self::WorkerExit(_)
            | Self::OperationAndWorkerExit { .. } => None,
        }
    }
}

/// Runs a single runtime Powers action on an already-started Worker session.
///
/// Supported actions: `set-output`, `output-on`, `output-off`, `protection-status`, `measure`.
/// Execution context and output confirmation are runtime-only.
pub fn run_action(
    session: &WorkerSession,
    action: &ActionId,
    arguments: &Value,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<Value, PowersActionError> {
    let worker_command = match action.as_str() {
        "set-output" => "set",
        "output-on" => "output-on",
        "output-off" => "output-off",
        "protection-status" => "protection-status",
        "measure" => "measure",
        _ => {
            return Err(PowersActionError::UnsupportedAction(action.clone()));
        }
    };

    let arguments = validate_arguments(action.as_str(), arguments)?;
    let requested_channel = arguments["channel"].as_u64();
    let result = run_command(session, worker_command, arguments, execution_mode, timeout)?;
    match action.as_str() {
        "protection-status" => augment_protection_status_result(result),
        "measure" => validate_measure_result(result, requested_channel.expect("validated channel")),
        _ => Ok(result),
    }
}

fn validate_measure_result(
    result: Value,
    requested_channel: u64,
) -> Result<Value, PowersActionError> {
    let data = result
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| PowersActionError::InvalidResponse("missing data object".to_owned()))?;
    if data.get("channel").and_then(Value::as_u64) != Some(requested_channel) {
        return Err(PowersActionError::InvalidResponse(
            "data.channel does not match the requested channel".to_owned(),
        ));
    }
    let measurements = data
        .get("measurements")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            PowersActionError::InvalidResponse("missing data.measurements object".to_owned())
        })?;
    for field in ["voltage", "current"] {
        if !measurements
            .get(field)
            .and_then(Value::as_f64)
            .is_some_and(f64::is_finite)
        {
            return Err(PowersActionError::InvalidResponse(format!(
                "data.measurements.{field} must be a finite number"
            )));
        }
    }
    Ok(result)
}

fn augment_protection_status_result(mut result: Value) -> Result<Value, PowersActionError> {
    let protection = result
        .get("data")
        .and_then(Value::as_object)
        .and_then(|data| data.get("protection"))
        .and_then(Value::as_object)
        .ok_or_else(|| {
            PowersActionError::InvalidResponse("missing data.protection object".to_owned())
        })?;
    let flag = |name: &str| {
        protection
            .get(name)
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(format!(
                    "data.protection.{name} must be a boolean"
                ))
            })
    };
    let over_voltage = flag("over_voltage_tripped")?;
    let over_current = flag("over_current_tripped")?;
    let object = result
        .as_object_mut()
        .expect("data object implies result object");
    object.insert(
        "protection_tripped".to_owned(),
        json!(over_voltage || over_current),
    );
    object.insert("over_voltage_tripped".to_owned(), json!(over_voltage));
    object.insert("over_current_tripped".to_owned(), json!(over_current));
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub enum PowersSafeOffResult {
    Simulated,
    Live(PowersSafeOffReadback),
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PowersSafeOffReadback {
    pub output_off_confirmed: Option<bool>,
    pub outputs: Vec<PowersSafeOffOutput>,
    pub instrument_errors: Option<Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct PowersSafeOffOutput {
    pub channel: u32,
    pub enabled: bool,
}

/// Requests bounded safe-off for every Powers channel and checks the mode-specific readback.
pub fn safe_off_all(
    session: &WorkerSession,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<PowersSafeOffResult, PowersActionError> {
    let terminal = submit_command(
        session,
        "safe-off",
        json!({ "channel": "all" }),
        execution_mode,
        timeout,
    )
    .map_err(|error| match execution_mode {
        ExecutionMode::Simulate => error,
        ExecutionMode::Live => PowersActionError::SafeOffFailed {
            readback: None,
            detail: Some(error.to_string()),
        },
    })?;
    let job = command_result(&terminal);
    if execution_mode == ExecutionMode::Simulate {
        let result = job?;
        validate_simulated_model(session, "safe-off", result)?;
        validate_simulated_safe_off_for_channels(result, simulation_channels(session)?)?;
        return Ok(PowersSafeOffResult::Simulated);
    }

    let execution = &terminal["result"]["execution"];
    let readback = if execution["mode"] != "live"
        || execution["dry_run"] != false
        || execution["hardware_touched"] != true
    {
        Err("the Worker result does not show live hardware execution".to_owned())
    } else {
        let data = match &job {
            Ok(result) => Some(result.get("data").unwrap_or(result)),
            Err(_) => terminal.pointer("/error/details/partial_result"),
        };
        data.ok_or_else(|| "no safe-off readback was returned".to_owned())
            .and_then(parse_safe_off_readback)
    };

    match (job, readback) {
        (Ok(_), Ok(readback))
            if readback.output_off_confirmed == Some(true)
                && readback.instrument_errors.is_some() =>
        {
            Ok(PowersSafeOffResult::Live(readback))
        }
        (job, Ok(readback)) => Err(PowersActionError::SafeOffFailed {
            readback: Some(Box::new(readback)),
            detail: job.err().map(|error| error.to_string()),
        }),
        (job, Err(detail)) => Err(PowersActionError::SafeOffFailed {
            readback: None,
            detail: Some(match job {
                Ok(_) => detail,
                Err(error) => format!("{error}. {detail}"),
            }),
        }),
    }
}

fn parse_safe_off_readback(data: &Value) -> Result<PowersSafeOffReadback, String> {
    if data.get("output_off_confirmed").is_none() || data.get("instrument_errors").is_none() {
        return Err("safe-off result is missing confirmation or instrument diagnostics".into());
    }
    let readback: PowersSafeOffReadback = serde_json::from_value(data.clone())
        .map_err(|error| format!("invalid safe-off readback: {error}"))?;
    let mut channels = BTreeSet::new();
    if readback
        .outputs
        .iter()
        .any(|output| output.channel == 0 || !channels.insert(output.channel))
    {
        return Err("invalid or duplicate safe-off channel".into());
    }
    let any_on = readback.outputs.iter().any(|output| output.enabled);
    if (readback.output_off_confirmed == Some(false)) != any_on
        || (readback.output_off_confirmed == Some(true) && readback.outputs.is_empty())
    {
        return Err("safe-off confirmation conflicts with the channel readbacks".into());
    }
    Ok(readback)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PowersProtectionChannelStatus {
    pub channel: u32,
    pub output_enabled: bool,
    pub over_voltage_tripped: bool,
    pub over_current_tripped: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PowersProtectionStatus {
    pub protection_tripped: bool,
    pub over_voltage_tripped: bool,
    pub over_current_tripped: bool,
    pub channels: Vec<PowersProtectionChannelStatus>,
}

pub fn normalized_protection_status_all(
    session: &WorkerSession,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<PowersProtectionStatus, PowersActionError> {
    let result = run_command(
        session,
        "protection-status",
        json!({"channel": "all"}),
        execution_mode,
        timeout,
    )?;
    parse_protection_status(&result)
}

pub fn clear_protection(
    session: &WorkerSession,
    channel: u32,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<Value, PowersActionError> {
    if channel == 0 {
        return Err(PowersActionError::InvalidArguments(
            "clear-protection channel must be a positive integer".to_owned(),
        ));
    }
    run_command(
        session,
        "clear-protection",
        json!({"channel": channel}),
        execution_mode,
        timeout,
    )
}

fn parse_protection_status(result: &Value) -> Result<PowersProtectionStatus, PowersActionError> {
    use std::collections::{BTreeMap, BTreeSet};

    let data = result
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| PowersActionError::InvalidResponse("missing data object".to_owned()))?;
    let protection = data
        .get("protection")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            PowersActionError::InvalidResponse("missing data.protection object".to_owned())
        })?;
    let aggregate_flag = |name: &str| {
        protection
            .get(name)
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(format!(
                    "data.protection.{name} must be a boolean"
                ))
            })
    };
    let over_voltage_tripped = aggregate_flag("over_voltage_tripped")?;
    let over_current_tripped = aggregate_flag("over_current_tripped")?;

    let protection_by_channel = data
        .get("protection_by_channel")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            PowersActionError::InvalidResponse(
                "data.protection_by_channel must be an array".to_owned(),
            )
        })?;
    let mut channel_protection = BTreeMap::new();
    for item in protection_by_channel {
        let object = item.as_object().ok_or_else(|| {
            PowersActionError::InvalidResponse(
                "data.protection_by_channel entries must be objects".to_owned(),
            )
        })?;
        let channel = object
            .get("channel")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(
                    "protection channel must be a positive integer".to_owned(),
                )
            })?;
        let channel_flags = object
            .get("protection")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(format!(
                    "CH{channel} protection object is missing"
                ))
            })?;
        let flag = |name: &str| {
            channel_flags
                .get(name)
                .and_then(Value::as_bool)
                .ok_or_else(|| {
                    PowersActionError::InvalidResponse(format!(
                        "CH{channel} protection.{name} must be a boolean"
                    ))
                })
        };
        let flags = (flag("over_voltage_tripped")?, flag("over_current_tripped")?);
        if channel_protection.insert(channel, flags).is_some() {
            return Err(PowersActionError::InvalidResponse(format!(
                "duplicate protection channel {channel}"
            )));
        }
    }

    let outputs = data
        .get("outputs")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            PowersActionError::InvalidResponse("data.outputs must be an array".to_owned())
        })?;
    let mut channel_outputs = BTreeMap::new();
    for item in outputs {
        let object = item.as_object().ok_or_else(|| {
            PowersActionError::InvalidResponse("data.outputs entries must be objects".to_owned())
        })?;
        let channel = object
            .get("channel")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(
                    "output channel must be a positive integer".to_owned(),
                )
            })?;
        let enabled = object
            .get("enabled")
            .and_then(Value::as_bool)
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(format!(
                    "CH{channel} output enabled must be a boolean"
                ))
            })?;
        if channel_outputs.insert(channel, enabled).is_some() {
            return Err(PowersActionError::InvalidResponse(format!(
                "duplicate output channel {channel}"
            )));
        }
    }

    let protection_channels = channel_protection.keys().copied().collect::<BTreeSet<_>>();
    let output_channels = channel_outputs.keys().copied().collect::<BTreeSet<_>>();
    if protection_channels != output_channels {
        return Err(PowersActionError::InvalidResponse(
            "protection and output channel sets do not match".to_owned(),
        ));
    }
    let channel_ovp = channel_protection.values().any(|flags| flags.0);
    let channel_ocp = channel_protection.values().any(|flags| flags.1);
    if over_voltage_tripped != channel_ovp || over_current_tripped != channel_ocp {
        return Err(PowersActionError::InvalidResponse(
            "aggregate protection state disagrees with per-channel state".to_owned(),
        ));
    }

    let channels = channel_protection
        .into_iter()
        .map(|(channel, flags)| PowersProtectionChannelStatus {
            channel,
            output_enabled: channel_outputs[&channel],
            over_voltage_tripped: flags.0,
            over_current_tripped: flags.1,
        })
        .collect();

    Ok(PowersProtectionStatus {
        protection_tripped: over_voltage_tripped || over_current_tripped,
        over_voltage_tripped,
        over_current_tripped,
        channels,
    })
}

pub fn protection_status_all(
    session: &WorkerSession,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<bool, PowersActionError> {
    let result = run_command(
        session,
        "protection-status",
        json!({"channel": "all"}),
        execution_mode,
        timeout,
    )?;
    let result = augment_protection_status_result(result)?;
    result["protection_tripped"].as_bool().ok_or_else(|| {
        PowersActionError::InvalidResponse("missing protection_tripped boolean".into())
    })
}

fn protection_set_arguments(record: &PowersProtectionChannelSetup) -> Value {
    let mut arguments = json!({"channel": record.channel});
    if let Some(value) = record.ovp_voltage {
        arguments["ovp_voltage"] = json!(value);
    }
    if let Some(value) = record.ocp {
        arguments["ocp"] = json!(value);
    }
    if let Some(value) = record.ocp_delay {
        arguments["ocp_delay"] = json!(value);
    }
    if let Some(value) = record.ocp_delay_trigger {
        arguments["ocp_delay_trigger"] = json!(value);
    }
    arguments
}

#[cfg(test)]
mod protection_setup_tests {
    use super::*;
    use crate::powers_setup::{OcpDelayTrigger, OcpState};

    #[test]
    fn parses_offline_capabilities_and_rejects_malformed_features() {
        let mut payload = json!({"schema_version":2,"ok":true,"status":"ok",
            "command":{"name":"capabilities"},"data":{"model_id":"test-model","model_name":"Test",
                "channels":[1,2],"protection_features":{"ovp_voltage":true,"ocp":true,
                    "ocp_delay":true,"ocp_delay_triggers":["setting-change","cc-transition"]}}});
        payload["future"] = json!(42);
        let full = parse_capabilities(payload.to_string().as_bytes(), "test-model").unwrap();
        assert_eq!(full.channels, vec![1, 2]);
        assert!(full.protection_features.ocp_delay);
        assert_eq!(full.protection_features.ocp_delay_triggers.len(), 2);
        payload["data"]["protection_features"]["ocp_delay"] = json!(false);
        payload["data"]["protection_features"]["ocp_delay_triggers"] = json!([]);
        let limited = parse_capabilities(payload.to_string().as_bytes(), "test-model").unwrap();
        assert!(limited.protection_features.ovp_voltage && limited.protection_features.ocp);
        assert!(!limited.protection_features.ocp_delay);
        payload["data"]["protection_features"]["ocp"] = json!("yes");
        assert!(parse_capabilities(payload.to_string().as_bytes(), "test-model").is_err());
    }

    #[test]
    fn offline_capabilities_require_exact_requested_model_id() {
        let payload = json!({"schema_version":2,"ok":true,"status":"ok",
            "command":{"name":"capabilities"},"data":{"model_id":"keysight-e36312a","model_name":"Test",
                "channels":[1],"protection_features":{"ovp_voltage":false,"ocp":false,
                    "ocp_delay":false,"ocp_delay_triggers":[]}}});
        assert!(parse_capabilities(payload.to_string().as_bytes(), "keysight-e36312a").is_ok());
        assert!(parse_capabilities(payload.to_string().as_bytes(), "gw-instek-psm-2010").is_err());
    }

    #[test]
    fn live_protection_status_is_strict_and_normalized() {
        let valid = json!({"data":{
            "protection":{"over_voltage_tripped":true,"over_current_tripped":false},
            "protection_by_channel":[
                {"channel":1,"protection":{"over_voltage_tripped":false,"over_current_tripped":false}},
                {"channel":2,"protection":{"over_voltage_tripped":true,"over_current_tripped":false}}],
            "outputs":[{"channel":1,"enabled":false},{"channel":2,"enabled":false}]
        }});
        let status = parse_protection_status(&valid).unwrap();
        assert!(status.protection_tripped);
        assert_eq!(status.channels.len(), 2);
        assert!(status.channels[1].over_voltage_tripped);
        assert!(!status.channels[1].output_enabled);

        let mut cases = Vec::new();
        let mut missing_aggregate = valid.clone();
        missing_aggregate["data"]["protection"]
            .as_object_mut()
            .unwrap()
            .remove("over_voltage_tripped");
        cases.push(missing_aggregate);
        let mut non_boolean = valid.clone();
        non_boolean["data"]["protection_by_channel"][1]["protection"]["over_voltage_tripped"] =
            json!("yes");
        cases.push(non_boolean);
        let mut duplicate = valid.clone();
        duplicate["data"]["protection_by_channel"][1]["channel"] = json!(1);
        cases.push(duplicate);
        let mut mismatch = valid.clone();
        mismatch["data"]["outputs"][1]["channel"] = json!(3);
        cases.push(mismatch);
        let mut aggregate_mismatch = valid.clone();
        aggregate_mismatch["data"]["protection"]["over_voltage_tripped"] = json!(false);
        cases.push(aggregate_mismatch);

        for malformed in cases {
            assert!(parse_protection_status(&malformed).is_err());
        }
    }

    #[test]
    fn maps_only_configured_protection_fields() {
        let mut record = PowersProtectionChannelSetup {
            channel: 1,
            ovp_voltage: Some(5.5),
            ocp: Some(OcpState::On),
            ocp_delay: None,
            ocp_delay_trigger: None,
        };
        assert_eq!(
            protection_set_arguments(&record),
            json!({"channel":1,"ovp_voltage":5.5,"ocp":"on"})
        );
        record.ovp_voltage = None;
        record.ocp = None;
        record.ocp_delay = Some(0.05);
        record.ocp_delay_trigger = Some(OcpDelayTrigger::SettingChange);
        assert_eq!(
            protection_set_arguments(&record),
            json!({"channel":1,"ocp_delay":0.05,
            "ocp_delay_trigger":"setting-change"})
        );
    }
}

pub fn apply_protection_setup(
    session: &WorkerSession,
    record: &PowersProtectionChannelSetup,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<Value, PowersActionError> {
    run_command(
        session,
        "protection-set",
        protection_set_arguments(record),
        execution_mode,
        timeout,
    )
}

static NEXT_JOB_ID: AtomicU64 = AtomicU64::new(0);

fn run_command(
    session: &WorkerSession,
    worker_command: &str,
    arguments: Value,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<Value, PowersActionError> {
    let channel = arguments["channel"].as_u64();
    if execution_mode == ExecutionMode::Simulate
        && channel.is_some_and(|ch| {
            !simulation_channels(session)
                .is_ok_and(|channels| channels.iter().any(|expected| u64::from(*expected) == ch))
        })
    {
        return Err(PowersActionError::InvalidArguments(
            "Channel is not supported by the selected simulation model".into(),
        ));
    }
    let terminal = submit_command(
        session,
        worker_command,
        arguments.clone(),
        execution_mode,
        timeout,
    )?;
    let result = command_result(&terminal)?;
    if execution_mode == ExecutionMode::Simulate {
        validate_simulated_model(session, worker_command, result)?;
        validate_simulated_write(worker_command, &arguments, result)?;
        validate_simulated_read_for_channels(
            worker_command,
            channel,
            result,
            simulation_channels(session)?,
        )?;
    }
    Ok(result.clone())
}

fn require_simulated_execution(result: &Value) -> Result<(), PowersActionError> {
    let execution = &result["execution"];
    if execution["mode"] != "simulate"
        || execution["dry_run"] != false
        || execution["hardware_touched"] != false
    {
        return Err(PowersActionError::InvalidResponse(
            "Powers SIM requires actual simulated execution; use a Stateful SIM-capable Powers executable"
                .to_owned(),
        ));
    }
    Ok(())
}

fn validate_simulated_write(
    command: &str,
    arguments: &Value,
    result: &Value,
) -> Result<(), PowersActionError> {
    let channel = arguments["channel"].as_u64();
    let data = &result["data"];
    let executed = match command {
        "set" | "output-on" | "output-off" => {
            require_simulated_execution(result)?;
            data["state_source"] == "simulate"
        }
        "protection-set" => {
            require_simulated_execution(result)?;
            data["channels"].as_array().is_some_and(|channels| {
                channels.len() == 1
                    && channel.is_some()
                    && channels[0]["channel"].as_u64() == channel
                    && matches_simulated_protection_settings(arguments, &channels[0]["protection"])
            })
        }
        "clear-protection" => {
            require_simulated_execution(result)?;
            channel.is_some() && data["cleared_channels"] == json!([channel])
        }
        _ => return Ok(()),
    };
    if !executed {
        return Err(PowersActionError::InvalidResponse(format!(
            "{command} did not return a Stateful SIM execution result; update the Powers executable"
        )));
    }
    Ok(())
}

// Powers reports the applied request parameters, not a separate settings readback.
fn matches_simulated_protection_settings(arguments: &Value, protection: &Value) -> bool {
    protection.is_object()
        && ["ovp_voltage", "ocp_delay"].iter().all(|&field| {
            arguments.get(field).is_none_or(|expected| {
                expected
                    .as_f64()
                    .is_some_and(|value| protection[field].as_f64() == Some(value))
            })
        })
        && arguments
            .get("ocp")
            .is_none_or(|expected| match expected.as_str() {
                Some("on") => protection["ocp_enabled"] == true,
                Some("off") => protection["ocp_enabled"] == false,
                _ => false,
            })
        && arguments
            .get("ocp_delay_trigger")
            .is_none_or(|expected| protection["ocp_delay_trigger"] == *expected)
}

fn validate_simulated_model(
    session: &WorkerSession,
    worker_command: &str,
    result: &Value,
) -> Result<(), PowersActionError> {
    let model = session
        .per_command_context
        .as_ref()
        .and_then(|context| context["planning_model_id"].as_str())
        .unwrap_or(SIMULATION_MODEL_ID);
    if result
        .pointer("/data/resource/model_id")
        .is_some_and(|returned| {
            // Single-channel SIM measure can report a resource without identity.
            // The local command, not the reply's request field, controls the exception.
            !(worker_command == "measure" && returned.is_null()) && returned.as_str() != Some(model)
        })
        || result
            .pointer("/data/plan/target/planning_model_id")
            .is_some_and(|returned| returned.as_str() != Some(model))
    {
        return Err(PowersActionError::InvalidResponse(
            "Powers simulation reply identifies a different model".into(),
        ));
    }
    Ok(())
}

fn simulation_channels(session: &WorkerSession) -> Result<&[u32], PowersActionError> {
    if session
        .per_command_context
        .as_ref()
        .is_some_and(|ctx| ctx["planning_model_id"] != SIMULATION_MODEL_ID)
    {
        return session
            .powers_simulation_channels
            .as_deref()
            .ok_or_else(|| {
                PowersActionError::InvalidResponse(
                    "Missing selected simulation model capabilities".into(),
                )
            });
    }
    Ok(session
        .powers_simulation_channels
        .as_deref()
        .unwrap_or(&SIMULATION_CHANNELS))
}

#[cfg(test)]
fn validate_simulated_read(
    command: &str,
    channel: Option<u64>,
    result: &Value,
) -> Result<(), PowersActionError> {
    validate_simulated_read_for_channels(command, channel, result, &SIMULATION_CHANNELS)
}
#[cfg(test)]
fn validate_simulated_safe_off(result: &Value) -> Result<(), PowersActionError> {
    validate_simulated_safe_off_for_channels(result, &SIMULATION_CHANNELS)
}

fn require_simulated_channels(
    channels: impl Iterator<Item = u32>,
    expected: &[u32],
) -> Result<(), PowersActionError> {
    let channels = channels.collect::<BTreeSet<_>>();
    if channels != expected.iter().copied().collect() {
        return Err(PowersActionError::InvalidResponse(
            "Powers SIM all-channel readback does not cover the selected model channels".to_owned(),
        ));
    }
    Ok(())
}

fn validate_simulated_read_for_channels(
    command: &str,
    channel: Option<u64>,
    result: &Value,
    expected: &[u32],
) -> Result<(), PowersActionError> {
    match command {
        "measure" => require_simulated_execution(result),
        "protection-status" => {
            require_simulated_execution(result)?;
            let status = parse_protection_status(result)?;
            if let Some(channel) = channel {
                if status.channels.len() != 1 || u64::from(status.channels[0].channel) != channel {
                    return Err(PowersActionError::InvalidResponse(
                        "Powers SIM protection status does not match the requested channel"
                            .to_owned(),
                    ));
                }
            } else {
                require_simulated_channels(
                    status.channels.iter().map(|item| item.channel),
                    expected,
                )?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn validate_simulated_safe_off_for_channels(
    result: &Value,
    expected: &[u32],
) -> Result<(), PowersActionError> {
    require_simulated_execution(result)?;
    let data = &result["data"];
    if data["state_source"] != "simulate" {
        return Err(PowersActionError::InvalidResponse(
            "safe-off did not return a Stateful SIM execution result; update the Powers executable"
                .to_owned(),
        ));
    }
    let readback = parse_safe_off_readback(data).map_err(PowersActionError::InvalidResponse)?;
    require_simulated_channels(readback.outputs.iter().map(|item| item.channel), expected)?;
    // Powers reserves output_off_confirmed for Live hardware confirmation;
    // a successful Stateful SIM reply may intentionally contain null. Its
    // observed simulated output rows must still cover every expected channel.
    if readback.output_off_confirmed == Some(false)
        || readback.outputs.iter().any(|row| row.enabled)
        || readback.instrument_errors.is_none()
    {
        return Err(PowersActionError::InvalidResponse(
            "simulated safe-off could not confirm all outputs OFF and complete diagnostics"
                .to_owned(),
        ));
    }
    Ok(())
}

fn submit_command(
    session: &WorkerSession,
    worker_command: &str,
    mut arguments: Value,
    execution_mode: ExecutionMode,
    timeout: Duration,
) -> Result<Value, PowersActionError> {
    let context = match execution_mode {
        ExecutionMode::Simulate => session.per_command_context.clone().unwrap_or_else(|| {
            json!({
                "mode": "simulate",
                "planning_model_id": SIMULATION_MODEL_ID
            })
        }),
        ExecutionMode::Live => {
            // Existing Powers safety semantics stay in the thin adapter.
            arguments["confirm_output"] = json!(true);
            json!({ "mode": "live" })
        }
    };
    let job_id = format!(
        "orchestrator-powers-{}-{}",
        std::process::id(),
        NEXT_JOB_ID.fetch_add(1, Ordering::Relaxed)
    );
    session
        .run_async_job(worker_command, &arguments, Some(context), &job_id, timeout)
        .map_err(PowersActionError::InvalidResponse)
}

fn command_result(terminal: &Value) -> Result<&Value, PowersActionError> {
    match terminal["state"].as_str() {
        Some("succeeded") if terminal["ok"] == true => Ok(&terminal["result"]),
        Some("failed" | "cancelled") => Err(PowersActionError::WorkerFailure {
            status: terminal["state"].as_str().unwrap_or("failed").to_owned(),
            detail: terminal["error"]["message"].as_str().map(str::to_owned),
        }),
        _ => Err(PowersActionError::InvalidResponse(
            "Common v3 Job Tracker returned invalid terminal".into(),
        )),
    }
}

fn validate_arguments(action: &str, arguments: &Value) -> Result<Value, PowersActionError> {
    let object = arguments.as_object().ok_or_else(|| {
        PowersActionError::InvalidArguments("arguments must be a JSON object".to_owned())
    })?;

    let (required_fields, allowed_fields): (&[&str], &[&str]) = match action {
        "set-output" => (&["channel"], &["channel", "voltage", "current"]),
        "output-on" | "output-off" | "protection-status" | "measure" => {
            (&["channel"], &["channel"])
        }
        _ => {
            return Err(PowersActionError::InvalidArguments(format!(
                "unsupported action {action:?}"
            )));
        }
    };

    for &field in required_fields {
        if !object.contains_key(field) {
            return Err(PowersActionError::InvalidArguments(format!(
                "missing required field {field:?}"
            )));
        }
    }

    if object
        .keys()
        .any(|key| !allowed_fields.contains(&key.as_str()))
    {
        return Err(PowersActionError::InvalidArguments(
            "unexpected argument field".to_owned(),
        ));
    }

    if action == "protection-status" && object.get("channel") == Some(&json!("all")) {
        return Ok(json!({ "channel": "all" }));
    }
    let channel = object
        .get("channel")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            PowersActionError::InvalidArguments("channel must be a positive integer".to_owned())
        })?;
    if channel == 0 {
        return Err(PowersActionError::InvalidArguments(
            "channel must be a positive integer".to_owned(),
        ));
    }

    if action == "set-output" && !object.contains_key("voltage") && !object.contains_key("current")
    {
        return Err(PowersActionError::InvalidArguments(
            "set-output requires voltage or current".to_owned(),
        ));
    }
    for field in ["voltage", "current"] {
        if let Some(value) = object.get(field)
            && !value.is_number()
        {
            return Err(PowersActionError::InvalidArguments(format!(
                "{field} must be a number"
            )));
        }
    }

    let mut normalized = json!({ "channel": channel });
    for field in ["voltage", "current"] {
        if let Some(value) = object.get(field) {
            normalized[field] = value.clone();
        }
    }
    Ok(normalized)
}

/// Errors from Powers runtime action execution.
#[derive(Debug)]
pub enum PowersActionError {
    UnsupportedAction(ActionId),
    InvalidArguments(String),
    Http(WorkerHttpError),
    InvalidResponse(String),
    WorkerFailure {
        status: String,
        detail: Option<String>,
    },
    SafeOffFailed {
        readback: Option<Box<PowersSafeOffReadback>>,
        detail: Option<String>,
    },
    WorkerFatal(String),
    Timeout(Duration),
}

impl fmt::Display for PowersActionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedAction(action) => {
                write!(formatter, "unsupported Powers action {action}")
            }
            Self::InvalidArguments(reason) => {
                write!(formatter, "invalid Powers arguments: {reason}")
            }
            Self::Http(error) => write!(formatter, "Powers Worker HTTP failed: {error}"),
            Self::InvalidResponse(reason) => {
                write!(formatter, "invalid Powers Worker response: {reason}")
            }
            Self::WorkerFailure { status, detail } => {
                write!(formatter, "Powers job ended with {status}")?;
                if let Some(detail) = detail {
                    write!(formatter, ": {detail}")?;
                }
                Ok(())
            }
            Self::SafeOffFailed { readback, detail } => {
                let message = match readback.as_deref() {
                    Some(readback) if readback.output_off_confirmed == Some(false) => {
                        "Powers output is still ON"
                    }
                    Some(readback) if readback.output_off_confirmed == Some(true) => {
                        if readback.instrument_errors.is_none() {
                            "Powers output OFF confirmed, but no instrument Error Queue result was returned"
                        } else {
                            "Powers output OFF confirmed, but the Worker job failed"
                        }
                    }
                    _ => "Powers output OFF could not be confirmed",
                };
                formatter.write_str(message)?;
                if let Some(detail) = detail {
                    write!(formatter, ": {detail}")?;
                }
                Ok(())
            }
            Self::WorkerFatal(detail) => write!(formatter, "Powers Worker fatal error: {detail}"),
            Self::Timeout(timeout) => {
                write!(
                    formatter,
                    "Powers runtime action timed out after {timeout:?}"
                )
            }
        }
    }
}

impl Error for PowersActionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Http(source) => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, path::Path};

    use serde_json::json;

    use super::{
        PowersActionError, augment_protection_status_result, read_status_request,
        simulate_worker_launch_spec, validate_arguments, validate_measure_result,
    };

    #[test]
    fn simulated_writes_require_execution_evidence_not_just_a_plan() {
        let mut result = json!({
            "execution":{"mode":"simulate","dry_run":false,"hardware_touched":false},
            "data":{"plan":[],"state_source":"simulate"}
        });
        let channel = json!({"channel":1});
        for command in ["set", "output-on", "output-off"] {
            assert!(super::validate_simulated_write(command, &channel, &result).is_ok());
        }
        result["data"]["state_source"] = json!(null);
        assert!(super::validate_simulated_write("set", &channel, &result).is_err());

        let setup = json!({"channel":1,"ovp_voltage":5.5,"ocp":"on","ocp_delay":0.05,
            "ocp_delay_trigger":"setting-change"});
        result["data"] = json!({"channels":[{"channel":1,"protection":{
            "ovp_voltage":5.5,"ocp_enabled":true,"ocp_delay":0.05,
            "ocp_delay_trigger":"setting-change"}}]});
        assert!(super::validate_simulated_write("protection-set", &setup, &result).is_ok());
        for (pointer, value) in [
            ("/data/channels/0/channel", json!(2)),
            ("/data/channels/0/protection", json!({})),
            ("/data/channels/0/protection/ovp_voltage", json!(null)),
            ("/data/channels/0/protection/ovp_voltage", json!(6.0)),
            ("/data/channels/0/protection/ocp_enabled", json!(false)),
            ("/data/channels/0/protection/ocp_delay", json!("0.05")),
            (
                "/data/channels/0/protection/ocp_delay_trigger",
                json!("cc-transition"),
            ),
        ] {
            let mut invalid = result.clone();
            *invalid.pointer_mut(pointer).unwrap() = value;
            assert!(super::validate_simulated_write("protection-set", &setup, &invalid).is_err());
        }
        let ocp_only = json!({"channel":1,"ocp":"off"});
        result["data"] = json!({"channels":[{"channel":1,"protection":{
            "ovp_voltage":null,"ocp_enabled":false,"ocp_delay":null,
            "ocp_delay_trigger":null}}]});
        assert!(super::validate_simulated_write("protection-set", &ocp_only, &result).is_ok());
        result["data"] = json!({"cleared_channels":[1]});
        assert!(super::validate_simulated_write("clear-protection", &channel, &result).is_ok());
        result["execution"]["dry_run"] = json!(true);
        assert!(super::validate_simulated_write("clear-protection", &channel, &result).is_err());
    }

    #[test]
    fn simulated_safe_off_requires_confirmed_simulated_readback() {
        let valid = json!({
            "execution":{"mode":"simulate","dry_run":false,"hardware_touched":false},
            "data":{"state_source":"simulate","output_off_confirmed":true,
                "outputs":[{"channel":1,"enabled":false},{"channel":2,"enabled":false},
                    {"channel":3,"enabled":false}],"instrument_errors":[],"plan":[]}
        });
        assert!(super::validate_simulated_safe_off(&valid).is_ok());
        let mut without_live_confirmation = valid.clone();
        without_live_confirmation["data"]["output_off_confirmed"] = json!(null);
        assert!(super::validate_simulated_safe_off(&without_live_confirmation).is_ok());
        without_live_confirmation["data"]["outputs"][0]["enabled"] = json!(true);
        assert!(super::validate_simulated_safe_off(&without_live_confirmation).is_err());
        for (pointer, value) in [
            ("/execution/mode", json!("live")),
            ("/execution/hardware_touched", json!(true)),
            ("/data/state_source", json!(null)),
            ("/data/output_off_confirmed", json!(false)),
            ("/data/outputs/0/enabled", json!(true)),
            ("/data/outputs", json!([])),
            ("/data/outputs", json!([{"channel":1,"enabled":false}])),
            ("/data/outputs/2/channel", json!(4)),
            ("/data/instrument_errors", json!(null)),
        ] {
            let mut invalid = valid.clone();
            *invalid.pointer_mut(pointer).unwrap() = value;
            assert!(super::validate_simulated_safe_off(&invalid).is_err());
        }
    }

    #[test]
    fn selected_model_safe_off_requires_exact_expected_channels() {
        for expected in [&[1u32][..], &[1, 2][..], &[1, 2, 3][..]] {
            let outputs: Vec<_> = expected
                .iter()
                .map(|ch| json!({"channel":ch,"enabled":false}))
                .collect();
            let valid = json!({"execution":{"mode":"simulate","dry_run":false,"hardware_touched":false},
                "data":{"state_source":"simulate","output_off_confirmed":true,"outputs":outputs,"instrument_errors":[]}});
            assert!(super::validate_simulated_safe_off_for_channels(&valid, expected).is_ok());
            let mut missing = valid.clone();
            missing["data"]["outputs"].as_array_mut().unwrap().pop();
            assert!(super::validate_simulated_safe_off_for_channels(&missing, expected).is_err());
            let mut wrong = valid.clone();
            wrong["data"]["outputs"][0]["channel"] = json!(99);
            assert!(super::validate_simulated_safe_off_for_channels(&wrong, expected).is_err());
            let mut duplicate = valid.clone();
            duplicate["data"]["outputs"]
                .as_array_mut()
                .unwrap()
                .push(json!({"channel":1,"enabled":false}));
            assert!(super::validate_simulated_safe_off_for_channels(&duplicate, expected).is_err());
        }
    }

    #[test]
    fn simulated_reads_require_mode_and_complete_all_channel_status() {
        let protection_by_channel = [1, 2, 3].map(|channel| {
            json!({"channel":channel,"protection":{
                "over_voltage_tripped":false,"over_current_tripped":false}})
        });
        let outputs = [1, 2, 3].map(|channel| json!({"channel":channel,"enabled":false}));
        let valid = json!({
            "execution":{"mode":"simulate","dry_run":false,"hardware_touched":false},
            "data":{
                "protection":{"over_voltage_tripped":false,"over_current_tripped":false},
                "protection_by_channel":protection_by_channel,
                "outputs":outputs
            }
        });
        assert!(super::validate_simulated_read("protection-status", None, &valid).is_ok());
        assert!(super::validate_simulated_read("measure", Some(1), &valid).is_ok());
        for mode in ["live", "dry_run"] {
            let mut invalid = valid.clone();
            invalid["execution"]["mode"] = json!(mode);
            assert!(super::validate_simulated_read("protection-status", None, &invalid).is_err());
            assert!(super::validate_simulated_read("measure", Some(1), &invalid).is_err());
        }
        let mut single = valid.clone();
        for field in ["protection_by_channel", "outputs"] {
            single["data"][field].as_array_mut().unwrap().truncate(1);
        }
        assert!(super::validate_simulated_read("protection-status", Some(1), &single).is_ok());
        assert!(super::validate_simulated_read("protection-status", Some(2), &single).is_err());
        assert!(super::validate_simulated_read("protection-status", Some(1), &valid).is_err());
        single["data"].as_object_mut().unwrap().remove("outputs");
        assert!(super::validate_simulated_read("protection-status", Some(1), &single).is_err());

        for count in [0, 2] {
            let mut incomplete = valid.clone();
            for field in ["protection_by_channel", "outputs"] {
                incomplete["data"][field]
                    .as_array_mut()
                    .unwrap()
                    .truncate(count);
            }
            assert!(
                super::validate_simulated_read("protection-status", None, &incomplete).is_err()
            );
        }
    }

    #[test]
    fn powers_live_contract_shape_is_correct() {
        let resource = " USB0::Vendor::Serial With Spaces::INSTR ";
        let spec = super::live_worker_launch_spec("powers-tool.exe", resource);
        assert_eq!(spec.executable(), Path::new("powers-tool.exe"));
        assert_eq!(
            spec.arguments(),
            [
                OsString::from("worker"),
                OsString::from("--mode"),
                OsString::from("live"),
                OsString::from("--resource"),
                OsString::from(resource),
                OsString::from("--control-port"),
                OsString::from("0"),
                OsString::from("--artifact-mode"),
                OsString::from("memory"),
            ]
        );
    }

    #[test]
    fn powers_simulate_contract_shape_is_correct() {
        let spec = simulate_worker_launch_spec(Path::new("powers-tool.exe"));

        assert_eq!(spec.executable(), Path::new("powers-tool.exe"));
        assert_eq!(
            spec.arguments(),
            [
                OsString::from("worker"),
                OsString::from("--mode"),
                OsString::from("simulate"),
                OsString::from("--resource"),
                OsString::from("USB0::SIM::E36312A::INSTR"),
                OsString::from("--control-port"),
                OsString::from("0"),
                OsString::from("--artifact-mode"),
                OsString::from("memory"),
            ]
        );
        assert_eq!(
            read_status_request(),
            json!({
                "schema_version": 3,
                "command": "read-status",
                "arguments": { "channel": "all" },
                "context": {
                    "mode": "simulate",
                    "planning_model_id": "keysight-e36312a"
                }
            })
        );
    }

    #[test]
    fn worker_failure_status_cannot_establish_v3_readiness() {
        let ready = json!({
            "schema_version":3,"timestamp_utc":"2026-10-23T12:00:00Z",
            "run_id":"r1","worker_state":"failed",
            "fatal_error":{"category":"worker","code":"broken",
                "message":"broken","details":{}},
            "features":{"common.async_jobs":{"contract_version":1}},
            "status_url":"http://127.0.0.1:8080/status",
            "command_url":"http://127.0.0.1:8080/command",
            "stop_url":"http://127.0.0.1:8080/stop",
            "active_job":null,"last_job":null
        });
        let origin = crate::common_v3::endpoints(&ready).unwrap();
        assert!(
            crate::common_v3::status(&ready, "r1", &origin, None, &ready["features"], true)
                .is_err()
        );
    }

    #[test]
    fn powers_action_mapping_and_argument_validation() {
        assert!(matches!(
            validate_arguments("set-voltage", &json!({ "channel": 1, "voltage": 5.0 })),
            Err(PowersActionError::InvalidArguments(_))
        ));
        for arguments in [
            json!({ "channel": 1, "voltage": 5.0 }),
            json!({ "channel": 1, "current": 0.2 }),
            json!({ "channel": 1, "voltage": 5.0, "current": 0.2 }),
        ] {
            assert_eq!(
                validate_arguments("set-output", &arguments).unwrap(),
                arguments
            );
        }

        assert_eq!(
            validate_arguments("measure", &json!({ "channel": 2 })).unwrap(),
            json!({ "channel": 2 })
        );

        let output_on = validate_arguments("output-on", &json!({ "channel": 2 })).unwrap();
        assert_eq!(output_on, json!({ "channel": 2 }));

        let output_off = validate_arguments("output-off", &json!({ "channel": 1 })).unwrap();
        assert_eq!(output_off, json!({ "channel": 1 }));
    }

    #[test]
    fn powers_unsupported_action_and_invalid_arguments_are_rejected() {
        let error = validate_arguments("unknown-action", &json!({ "channel": 1 })).unwrap_err();
        assert!(matches!(error, PowersActionError::InvalidArguments(_)));

        let error =
            validate_arguments("set-output", &json!({ "channel": 0, "voltage": 5.0 })).unwrap_err();
        assert!(matches!(error, PowersActionError::InvalidArguments(_)));

        let error = validate_arguments("set-output", &json!({ "channel": 1, "voltage": "high" }))
            .unwrap_err();
        assert!(matches!(error, PowersActionError::InvalidArguments(_)));

        let error = validate_arguments(
            "set-output",
            &json!({ "channel": 1, "voltage": 5.0, "extra": true }),
        )
        .unwrap_err();
        assert!(matches!(error, PowersActionError::InvalidArguments(_)));

        let error = validate_arguments("set-output", &json!("not-an-object")).unwrap_err();
        assert!(matches!(error, PowersActionError::InvalidArguments(_)));

        for arguments in [
            json!({ "channel": 1 }),
            json!({ "channel": 0, "current": 0.2 }),
            json!({ "channel": 1, "voltage": "high" }),
            json!({ "channel": 1, "current": null }),
            json!({ "channel": 1, "current": 0.2, "extra": true }),
        ] {
            assert!(matches!(
                validate_arguments("set-output", &arguments),
                Err(PowersActionError::InvalidArguments(_))
            ));
        }
    }

    #[test]
    fn protection_status_arguments_are_exact() {
        for channel in [json!("all"), json!(1), json!(2)] {
            let arguments = json!({ "channel": channel });
            assert_eq!(
                validate_arguments("protection-status", &arguments).unwrap(),
                arguments
            );
        }
        for arguments in [
            json!({}),
            json!({ "channel": 0 }),
            json!({ "channel": -1 }),
            json!({ "channel": 1.5 }),
            json!({ "channel": true }),
            json!({ "channel": "1" }),
            json!({ "channel": "ALL" }),
            json!({ "channel": null }),
            json!({ "channel": 1, "extra": true }),
        ] {
            assert!(
                matches!(
                    validate_arguments("protection-status", &arguments),
                    Err(PowersActionError::InvalidArguments(_))
                ),
                "{arguments}"
            );
        }
    }

    #[test]
    fn power_measure_rejects_invalid_arguments_and_results() {
        for arguments in [
            json!({}),
            json!({ "channel": 0 }),
            json!({ "channel": 1.5 }),
            json!({ "channel": "1" }),
            json!({ "channel": "all" }),
            json!({ "channel": 1, "extra": true }),
        ] {
            assert!(
                validate_arguments("measure", &arguments).is_err(),
                "{arguments}"
            );
        }
        let valid = json!({
            "request": { "command": "measure" },
            "data": { "channel": 2, "measurements": { "voltage": 5.002, "current": 0.125 } },
            "metadata": { "source": "worker" }
        });
        assert_eq!(validate_measure_result(valid.clone(), 2).unwrap(), valid);
        for invalid in [
            json!({}),
            json!({ "data": { "channel": 1, "measurements": { "voltage": 5.0, "current": 0.2 } } }),
            json!({ "data": { "channel": 2, "measurements": { "voltage": 5.0 } } }),
            json!({ "data": { "channel": 2, "measurements": { "voltage": "5.0", "current": 0.2 } } }),
        ] {
            assert!(validate_measure_result(invalid, 2).is_err());
        }
    }

    #[test]
    fn protection_status_derives_flags_and_preserves_envelope() {
        for (over_voltage, over_current) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let original = json!({
                "request": { "command": "protection-status" },
                "data": { "protection": { "over_voltage_tripped": over_voltage, "over_current_tripped": over_current } },
                "metadata": { "source": "worker" }
            });
            let result = augment_protection_status_result(original.clone()).unwrap();
            assert_eq!(result["protection_tripped"], over_voltage || over_current);
            assert_eq!(result["over_voltage_tripped"], over_voltage);
            assert_eq!(result["over_current_tripped"], over_current);
            for key in ["request", "data", "metadata"] {
                assert_eq!(result[key], original[key]);
            }
        }
    }

    #[test]
    fn malformed_protection_status_fails_closed() {
        for result in [
            json!({ "data": {} }),
            json!({ "data": { "protection": { "over_voltage_tripped": false } } }),
            json!({ "data": { "protection": { "over_voltage_tripped": "false", "over_current_tripped": false } } }),
        ] {
            assert!(matches!(
                augment_protection_status_result(result),
                Err(PowersActionError::InvalidResponse(_))
            ));
        }
    }
}
