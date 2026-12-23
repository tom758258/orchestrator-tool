//! Manual instrument diagnostics through the external Tools' existing CLI commands.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    adapters::scopes,
    config::{Config, VisaBackend},
    discovery::{ExecutableStatus, built_in_tool_definitions},
    inspection::inspect_tool,
    process::{CaptureError, run_output_with_timeout},
    run::ExecutionMode,
    tool::ToolId,
    tool_instance::ToolInstanceId,
};

const MAX_READS: usize = 20;
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const METERS_SIMULATION_MODEL: &str = "34461A";

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorQueueStatus {
    QueueEmpty,
    Drained,
    NotFullyDrained,
    Failed,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ErrorQueueEntry {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct ErrorQueueResult {
    pub status: ErrorQueueStatus,
    pub entries: Vec<ErrorQueueEntry>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_evidence: Option<ErrorQueueReadEvidence>,
}

#[derive(Debug, Serialize)]
pub struct ErrorQueueReadEvidence {
    read_count: u64,
    max_reads: Option<u64>,
    empty_confirmed: Option<bool>,
    limit_reached: Option<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Diagnostic {
    Powers,
    Meters,
    Scopes,
}

impl Diagnostic {
    fn command(self) -> &'static str {
        match self {
            Self::Powers => "error",
            Self::Meters => "read-errors",
            Self::Scopes => "check-error",
        }
    }

    fn arguments(
        self,
        live: Option<(&str, VisaBackend)>,
        limit: usize,
        simulation: Option<&crate::simulation_model::SimulationModel>,
    ) -> Vec<String> {
        let mut args = vec![
            self.command().into(),
            "--json".into(),
            "--max-reads".into(),
            limit.to_string(),
        ];
        if self == Self::Scopes {
            args.push("--all".into());
        }
        if let Some((resource, backend)) = live {
            args.push(format!("--resource={resource}"));
            if backend == VisaBackend::Py {
                args.push(
                    if self == Self::Powers {
                        "--backend=@py"
                    } else {
                        "--visa-library=@py"
                    }
                    .into(),
                );
            }
        } else {
            args.push("--simulate".into());
            match self {
                Self::Powers => args.push(format!(
                    "--resource={}",
                    simulation
                        .and_then(|m| m.resource)
                        .expect("Powers SIM resource")
                )),
                Self::Meters | Self::Scopes => args.push(format!(
                    "--model={}",
                    simulation.expect("simulation model").id
                )),
            }
        }
        args
    }
}

/// Reads the selected instrument queue, or the Tool's hardware-free simulator.
pub fn read_and_drain_errors(
    application_dir: &Path,
    config: &Config,
    tool: &ToolId,
    instance: &ToolInstanceId,
    mode: ExecutionMode,
) -> Result<ErrorQueueResult, String> {
    read_and_drain_errors_for_model(application_dir, config, tool, instance, mode, None)
}

pub fn read_and_drain_errors_for_model(
    application_dir: &Path,
    config: &Config,
    tool: &ToolId,
    instance: &ToolInstanceId,
    mode: ExecutionMode,
    simulation_model_id: Option<&str>,
) -> Result<ErrorQueueResult, String> {
    let simulation = if mode == ExecutionMode::Simulate {
        crate::simulation_model::resolve(tool.as_str(), simulation_model_id)?
    } else {
        None
    };
    if tool == &ToolId::wavegen() {
        use crate::adapters::wavegen::{backend_name, identify_resource, saved_target};
        let exe = diagnostic_executable(application_dir, config, tool)?;
        if mode == ExecutionMode::Simulate {
            return read_wavegen_simulated_queue(
                &exe,
                simulation.expect("Wavegen simulation model").id,
            );
        }
        let mut args = vec!["read-errors", "--max-reads", "20", "--json"];
        let mut target = None;
        if mode == ExecutionMode::Live {
            let (resource, backend, model) = saved_target(config, instance)?;
            let identity = identify_resource(&exe, resource, backend)?;
            let saved = &config.live_resource_identities()[instance.as_str()];
            if identity.model_id.as_deref() != Some(model)
                || (saved.serial.is_some() && saved.serial != identity.serial)
            {
                return Err("Wavegen target changed. Identify and confirm again.".into());
            }
            target = Some((resource, backend, identity));
            args.extend(["--resource", resource, "--backend", backend_name(backend)]);
        }
        let output = run_output_with_timeout(&exe, args, READ_TIMEOUT)
            .map_err(|e| format!("Wavegen queue state unconfirmed: {e:?}"))?;
        let data: Value = serde_json::from_slice(&output.stdout)
            .map_err(|e| format!("Invalid Wavegen error queue JSON: {e}"))?;
        let mut report = parse_wavegen_queue(&data, output.status.success(), mode)?;
        if let Some((resource, backend, identity)) = target {
            let transport = crate::adapters::wavegen::transport(
                resource,
                backend,
                identity.model_id.as_deref(),
            )?;
            if data["backend"] != backend_name(backend)
                || data["transport"] != transport
                || data["model"].as_str() != identity.model.as_deref()
                || data
                    .get("manufacturer")
                    .is_some_and(|v| v.as_str() != identity.manufacturer.as_deref())
                || data.get("resource").is_some_and(|v| v != resource)
                || data
                    .get("canonical_model_id")
                    .is_some_and(|v| v.as_str() != identity.model_id.as_deref())
                || data
                    .get("serial")
                    .is_some_and(|v| v.as_str() != identity.serial.as_deref())
            {
                report.status = ErrorQueueStatus::Failed;
                report.error = Some(format!(
                    "Wavegen queue target unconfirmed. Check the device before reading again. {}",
                    report.error.unwrap_or_default()
                ));
                if let Some(evidence) = &mut report.read_evidence {
                    evidence.empty_confirmed = None;
                }
            }
        }
        return Ok(report);
    }
    if tool == &ToolId::electronicload() {
        return read_electronicload_queue(config, instance, mode);
    }
    let diagnostic = match tool.as_str() {
        "powers" => Diagnostic::Powers,
        "meters" => Diagnostic::Meters,
        "scopes" => Diagnostic::Scopes,
        _ => return Err(format!("{tool} does not support Read & Drain Errors")),
    };
    let live = if mode == ExecutionMode::Live {
        let resource = config
            .live_resource(instance)
            .filter(|resource| !resource.trim().is_empty())
            .ok_or_else(|| format!("{instance} saved Live Resource is not configured"))?;
        Some((resource, config.live_backend(instance)))
    } else {
        None
    };
    let executable = diagnostic_executable(application_dir, config, tool)?;
    match diagnostic {
        Diagnostic::Scopes => {
            let model = config
                .live_resource_identities()
                .get(instance.as_str())
                .and_then(|identity| identity.model_id.as_deref());
            let capability = scopes::get_capabilities_for_mode(
                application_dir,
                config,
                mode,
                simulation.map(|m| m.id).or(model),
            )?;
            if !capability.check_error_supported {
                return Err(format!(
                    "{} does not support Read & Drain Errors",
                    capability.model_name
                ));
            }
        }
        Diagnostic::Meters => check_meters_support(
            &executable,
            simulation
                .map(|m| m.id)
                .unwrap_or_else(|| meters_model(config, instance, mode)),
        )?,
        Diagnostic::Powers => {}
    }
    Ok(read_queue(
        diagnostic,
        &executable,
        live,
        READ_TIMEOUT,
        simulation,
    ))
}

/// The standalone read-errors CLI does not accept an explicit simulation
/// model. The existing per-command Worker contract does.
fn read_wavegen_simulated_queue(exe: &Path, model: &str) -> Result<ErrorQueueResult, String> {
    use crate::worker::start_worker;
    let manifest = crate::adapters::probe_existing_worker_integration(exe, &ToolId::wavegen())?;
    if manifest.command_kind("read-errors") != Some("async_job") {
        return Err("Wavegen Worker does not support read-errors".into());
    }
    let context = serde_json::json!({"mode":"simulate","planning_model_id":model});
    let spec =
        crate::adapters::wavegen::launch_spec_for_model(exe, None, model).with_manifest(manifest);
    let session = start_worker(&spec, Duration::from_secs(15)).map_err(|e| e.to_string())?;
    let result = session
        .run_async_job(
            "read-errors",
            &serde_json::json!({"max_reads":20}),
            Some(context),
            "orchestrator-wavegen-error-queue",
            READ_TIMEOUT,
        )
        .and_then(|terminal| parse_wavegen_simulated_terminal(&terminal, model));
    let shutdown = session.shutdown(Duration::from_secs(15));
    let shutdown_error = match shutdown {
        Ok(status) if status.success() => None,
        Ok(status) => Some(format!("Wavegen Worker exited with {status}")),
        Err(error) => Some(format!("Wavegen Worker shutdown failed: {error}")),
    };
    match (result, shutdown_error) {
        (Ok(report), None) => Ok(report),
        (Err(error), None) => Err(error),
        (Ok(mut report), Some(error)) => {
            report.status = ErrorQueueStatus::Failed;
            report.error = Some(match report.error {
                Some(prior) => format!("{prior}; {error}"),
                None => error,
            });
            Ok(report)
        }
        (Err(prior), Some(error)) => Err(format!("{prior}; {error}")),
    }
}

fn parse_wavegen_simulated_terminal(
    terminal: &Value,
    model: &str,
) -> Result<ErrorQueueResult, String> {
    let succeeded = terminal["state"] == "succeeded" && terminal["ok"] == true;
    let mut evidence = if succeeded {
        let result = terminal["result"].clone();
        if result["identity"]["canonical_model_id"] != model {
            return Err("Wavegen simulated queue returned a different model".into());
        }
        result
    } else {
        if terminal
            .pointer("/error/details/domain_error/identity/canonical_model_id")
            .is_some_and(|identity| !identity.is_null() && identity != model)
        {
            return Err(format!(
                "Wavegen simulated queue failure identifies a different model (expected {model}); {}",
                terminal["error"]
            ));
        }
        terminal
            .pointer("/error/details/domain_error/error_queue")
            .cloned()
            .ok_or_else(|| format!("Wavegen simulated queue failed: {}", terminal["error"]))?
    };
    let fields = evidence
        .as_object_mut()
        .ok_or("Invalid Wavegen queue data")?;
    fields.insert("action".into(), serde_json::json!("read-errors"));
    fields.insert("simulated".into(), serde_json::json!(true));
    fields.insert("success".into(), serde_json::json!(succeeded));
    if !fields.contains_key("has_errors") {
        let errors = fields
            .get("errors")
            .and_then(Value::as_array)
            .ok_or("Missing Wavegen queue errors")?;
        fields.insert("has_errors".into(), serde_json::json!(!errors.is_empty()));
    }
    if !succeeded {
        fields.insert(
            "error".into(),
            serde_json::json!(terminal["error"].to_string()),
        );
    }
    parse_wavegen_queue(&evidence, succeeded, ExecutionMode::Simulate)
}

fn parse_wavegen_queue(
    data: &Value,
    exited: bool,
    mode: ExecutionMode,
) -> Result<ErrorQueueResult, String> {
    let invalid = "Malformed Wavegen Error Queue evidence";
    let success = data["success"].as_bool().ok_or(invalid)?;
    let count = data["read_count"].as_u64().ok_or(invalid)?;
    let empty = data["empty_confirmed"].as_bool().ok_or(invalid)?;
    let limit = data["limit_reached"].as_bool().ok_or(invalid)?;
    let entries = data["errors"]
        .as_array()
        .ok_or(invalid)?
        .iter()
        .map(|item| {
            let code = item["code"].as_i64().filter(|n| *n != 0).ok_or(invalid)?;
            let message = item["message"].as_str().unwrap_or_default();
            Ok(ErrorQueueEntry {
                code: code.to_string(),
                message: message.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let parsed = entries.len() as u64 + u64::from(empty);
    if data["action"] != "read-errors"
        || (data["simulated"] == true) != (mode == ExecutionMode::Simulate)
        || data["max_reads"] != 20
        || count > 20
        || data["has_errors"] != !entries.is_empty()
        || (limit && (empty || count != 20))
        || parsed > count
        || count > parsed + 1
        || (success && (count != parsed || empty == limit))
    {
        return Err(invalid.into());
    }
    let status = if !success || !exited {
        ErrorQueueStatus::Failed
    } else if limit {
        ErrorQueueStatus::NotFullyDrained
    } else if entries.is_empty() {
        ErrorQueueStatus::QueueEmpty
    } else {
        ErrorQueueStatus::Drained
    };
    Ok(ErrorQueueResult {
        status,
        entries,
        error: (!exited || !success).then(|| {
            data["error"]
                .as_str()
                .unwrap_or("Wavegen exited unsuccessfully")
                .to_owned()
        }),
        read_evidence: Some(ErrorQueueReadEvidence {
            read_count: count,
            max_reads: Some(20),
            empty_confirmed: Some(empty),
            limit_reached: Some(limit),
        }),
    })
}

fn read_electronicload_queue(
    config: &Config,
    instance: &ToolInstanceId,
    mode: ExecutionMode,
) -> Result<ErrorQueueResult, String> {
    use crate::adapters::electronicload::{
        capabilities, live_transport, require_support, saved_model,
    };
    let model = saved_model(config, instance, mode)?;
    let caps = capabilities(config, model)?;
    require_support(&caps, "error", mode)?;
    let executable = config
        .executable_path(&ToolId::electronicload())
        .expect("probed executable");
    let args = if mode == ExecutionMode::Simulate {
        vec!["error", "--all", "--json", "--simulate"]
    } else {
        let resource = config
            .live_resource(instance)
            .filter(|resource| live_transport(resource).is_some())
            .ok_or("Electronic Load requires a saved USB or ASRL INSTR resource")?;
        if config.live_backend(instance) != VisaBackend::System {
            return Err("Electronic Load requires System VISA".into());
        }
        vec!["error", "--all", "--json", "--resource", resource]
    };
    let output = run_output_with_timeout(executable, args, READ_TIMEOUT)
        .map_err(|error| format!("Electronic Load Error Queue request failed; verify queue state before any further read: {error:?}"))?;
    let reply: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Invalid Electronic Load Error Queue JSON: {error}"))?;
    if reply["command"] != "error"
        || reply["mode"]
            != if mode == ExecutionMode::Simulate {
                "simulate"
            } else {
                "live"
            }
    {
        return Err("Unexpected Electronic Load Error Queue response".into());
    }
    parse_electronicload_queue(&reply, output.status.success(), model)
}

fn parse_electronicload_queue(
    reply: &Value,
    exited_success: bool,
    model: &str,
) -> Result<ErrorQueueResult, String> {
    let success = exited_success && reply["ok"] == true && reply["model_id"] == model;
    if !success && reply["ok"] != false {
        return Err(
            "Electronic Load Error Queue exit, success or model mismatch; queue state unconfirmed"
                .into(),
        );
    }
    let data = if success {
        &reply["result"]
    } else {
        let details = &reply["error"]["details"];
        details.get("previous_readback").unwrap_or(details)
    };
    let invalid = || "Malformed Electronic Load Error Queue evidence".to_owned();
    let entries = match data.get("errors") {
        None if !success => Vec::new(),
        Some(values) => values
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .map(|value| {
                let code = value["error_code"]
                    .as_i64()
                    .filter(|&code| code != 0)
                    .ok_or_else(invalid)?;
                let message = value["message"].as_str().ok_or_else(invalid)?;
                Ok(ErrorQueueEntry {
                    code: code.to_string(),
                    message: message.to_owned(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?,
        None => return Err(invalid()),
    };
    let read_evidence = if let Some(read_count) = data["read_count"].as_u64() {
        let max_reads = data["max_reads"].as_u64();
        let empty_confirmed = data["empty_confirmed"].as_bool();
        let limit_reached = data["limit_reached"].as_bool();
        if read_count > 20
            || read_count != entries.len() as u64 + u64::from(empty_confirmed == Some(true))
            || (max_reads.is_some() && max_reads != Some(20))
            || (empty_confirmed.is_some() && limit_reached != empty_confirmed.map(|empty| !empty))
            || (limit_reached == Some(true) && read_count != 20)
            || (success && (max_reads != Some(20) || empty_confirmed.is_none()))
        {
            return Err(invalid());
        }
        Some(ErrorQueueReadEvidence {
            read_count,
            max_reads,
            empty_confirmed,
            limit_reached,
        })
    } else if success || !entries.is_empty() {
        return Err(invalid());
    } else {
        None
    };
    let (status, error) = if !success {
        (ErrorQueueStatus::Failed, Some(reply["error"].to_string()))
    } else if read_evidence
        .as_ref()
        .is_some_and(|evidence| evidence.empty_confirmed == Some(true))
    {
        (
            if entries.is_empty() {
                ErrorQueueStatus::QueueEmpty
            } else {
                ErrorQueueStatus::Drained
            },
            None,
        )
    } else {
        (ErrorQueueStatus::NotFullyDrained, None)
    };
    Ok(ErrorQueueResult {
        status,
        entries,
        error,
        read_evidence,
    })
}

/// Checks the configured Meters CLI and saved model without opening a VISA session.
pub fn check_meters_error_queue_support(
    application_dir: &Path,
    config: &Config,
    instance: &ToolInstanceId,
    mode: ExecutionMode,
) -> Result<(), String> {
    check_meters_error_queue_support_for_model(application_dir, config, instance, mode, None)
}
pub fn check_meters_error_queue_support_for_model(
    application_dir: &Path,
    config: &Config,
    instance: &ToolInstanceId,
    mode: ExecutionMode,
    simulation_model_id: Option<&str>,
) -> Result<(), String> {
    let simulation = if mode == ExecutionMode::Simulate {
        crate::simulation_model::resolve("meters", simulation_model_id)?
    } else {
        None
    };
    let executable = diagnostic_executable(application_dir, config, &ToolId::meters())?;
    check_meters_support(
        &executable,
        simulation
            .map(|m| m.id)
            .unwrap_or_else(|| meters_model(config, instance, mode)),
    )
}

fn diagnostic_executable(
    application_dir: &Path,
    config: &Config,
    tool: &ToolId,
) -> Result<PathBuf, String> {
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == tool)
        .expect("diagnostic tool is built in");
    let inspection =
        inspect_tool(application_dir, config, &definition).map_err(|error| error.to_string())?;
    if inspection.status() != ExecutableStatus::Available {
        return Err(format!("{tool} executable is unavailable"));
    }
    Ok(inspection
        .resolved()
        .path()
        .expect("available executable has a path")
        .to_path_buf())
}

fn meters_model<'a>(config: &'a Config, instance: &ToolInstanceId, mode: ExecutionMode) -> &'a str {
    if mode == ExecutionMode::Live
        && let Some(identity) = config.live_resource_identities().get(instance.as_str())
        && let Some(model) = [identity.model_id.as_deref(), identity.model.as_deref()]
            .into_iter()
            .flatten()
            .find(|model| !model.trim().is_empty())
    {
        return model;
    }
    METERS_SIMULATION_MODEL
}

fn check_meters_support(executable: &Path, model: &str) -> Result<(), String> {
    let args = [
        "read-errors",
        "--dry-run",
        "--json",
        &format!("--model={model}"),
    ];
    let output =
        run_output_with_timeout(executable, args, Duration::from_secs(10)).map_err(|error| {
            match error {
                CaptureError::Io(error) => format!("Could not start the Meters CLI: {error}"),
                CaptureError::Timeout => {
                    "The Meters CLI did not respond to the offline check".into()
                }
            }
        })?;
    let unavailable = || "Use a Meters CLI that supports read-errors".to_owned();
    let response: Value = serde_json::from_slice(&output.stdout).map_err(|_| unavailable())?;
    if response["schema_version"] != 2 || response["command"] != "read-errors" {
        return Err(unavailable());
    }
    if output.status.success() && response["event"] == "dry_run" && response["mode"] == "dry-run" {
        return Ok(());
    }
    Err(response["message"]
        .as_str()
        .map_or_else(unavailable, str::to_owned))
}

fn read_queue(
    diagnostic: Diagnostic,
    executable: &Path,
    live: Option<(&str, VisaBackend)>,
    timeout: Duration,
    simulation: Option<&crate::simulation_model::SimulationModel>,
) -> ErrorQueueResult {
    // These CLIs publish results after the command completes. Save each Live
    // reply before starting another consumptive read so a timeout retains it.
    let (mode, batch_size) = if live.is_some() {
        (ExecutionMode::Live, 1)
    } else {
        (ExecutionMode::Simulate, MAX_READS)
    };
    let deadline = Instant::now() + timeout;
    let args = diagnostic.arguments(live, batch_size, simulation);
    drain(MAX_READS / batch_size, || {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Error Queue read timed out".into());
        }
        let output =
            run_output_with_timeout(executable, &args, remaining).map_err(|error| match error {
                CaptureError::Io(error) => {
                    format!("Could not run {}: {error}", diagnostic.command())
                }
                CaptureError::Timeout => "Error Queue read timed out".to_owned(),
            })?;
        let response = serde_json::from_slice(&output.stdout).map_err(|error| {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.trim().is_empty() {
                format!(
                    "{} returned invalid Error Queue JSON: {error}",
                    diagnostic.command()
                )
            } else {
                stderr.trim().to_owned()
            }
        })?;
        let reply = parse_reply(
            diagnostic,
            &response,
            output.status.code(),
            mode,
            batch_size,
        )?;
        if let Some(model) = simulation {
            // A failure without observed entries is still the original
            // failure. Any successful or partially observed queue must be
            // attributable to the selected simulation identity.
            if reply.failure.is_none() || !reply.entries.is_empty() {
                let identity = if diagnostic == Diagnostic::Meters && reply.failure.is_some() {
                    &response["partial_result"]
                } else {
                    &response
                };
                if let Err(error) = validate_simulated_queue_identity(diagnostic, identity, model) {
                    return Err(match reply.failure {
                        Some(prior) => format!("{prior}; {error}"),
                        None => error,
                    });
                }
            }
        }
        Ok(reply)
    })
}

fn validate_simulated_queue_identity(
    diagnostic: Diagnostic,
    response: &Value,
    model: &crate::simulation_model::SimulationModel,
) -> Result<(), String> {
    let matches = match diagnostic {
        Diagnostic::Meters => model
            .resource
            .and_then(|resource| resource.strip_prefix("SIM::"))
            .is_some_and(|expected| response["model"] == expected),
        Diagnostic::Powers => model.resource.is_some_and(|resource| {
            response["request"]["resource"] == resource
                && response["data"]["resource"]["name"] == resource
                && response["data"]["resource"]["simulated"] == true
                && (response["data"]["resource"]["model_id"].is_null()
                    || response["data"]["resource"]["model_id"] == model.id)
        }),
        Diagnostic::Scopes => {
            let expected_resource = format!("SIM::{}::INSTR", model.id);
            let expected_model = model.id.split_once('-').map(|(_, model)| model);
            response["resource"] == expected_resource
                && response["idn"]["model"]
                    .as_str()
                    .zip(expected_model)
                    .is_some_and(|(returned, expected)| returned.eq_ignore_ascii_case(expected))
        }
    };
    if matches {
        Ok(())
    } else {
        Err(format!(
            "{} returned an unconfirmed simulation model or resource (expected {})",
            diagnostic.command(),
            model.id
        ))
    }
}

struct ReadReply {
    entries: Vec<ErrorQueueEntry>,
    confirmed_empty: bool,
    failure: Option<String>,
}

fn drain(
    attempt_limit: usize,
    mut read: impl FnMut() -> Result<ReadReply, String>,
) -> ErrorQueueResult {
    let mut result = ErrorQueueResult {
        status: ErrorQueueStatus::NotFullyDrained,
        entries: Vec::new(),
        error: None,
        read_evidence: None,
    };
    for _ in 0..attempt_limit {
        let reply = match read() {
            Ok(reply) => reply,
            Err(error) => {
                result.status = ErrorQueueStatus::Failed;
                result.error = Some(error);
                break;
            }
        };
        result.entries.extend(reply.entries);
        if let Some(error) = reply.failure {
            result.status = ErrorQueueStatus::Failed;
            result.error = Some(error);
            break;
        }
        if reply.confirmed_empty {
            result.status = if result.entries.is_empty() {
                ErrorQueueStatus::QueueEmpty
            } else {
                ErrorQueueStatus::Drained
            };
            break;
        }
    }
    result
}

fn parse_reply(
    diagnostic: Diagnostic,
    response: &Value,
    exit_code: Option<i32>,
    mode: ExecutionMode,
    limit: usize,
) -> Result<ReadReply, String> {
    let simulate = mode == ExecutionMode::Simulate;
    let mode_name = if simulate {
        "simulate"
    } else if diagnostic == Diagnostic::Scopes {
        "live"
    } else {
        "real"
    };
    let invalid = || {
        format!(
            "{} returned an unexpected Error Queue result",
            diagnostic.command()
        )
    };
    let failure = || {
        response["error"]["message"]
            .as_str()
            .or_else(|| response["message"].as_str())
            .map_or_else(invalid, str::to_owned)
    };
    let command = if diagnostic == Diagnostic::Powers {
        &response["command"]["name"]
    } else {
        &response["command"]
    };
    if response["schema_version"] != 2 || command != diagnostic.command() {
        return Err(invalid());
    }

    let (entries, confirmed_empty) = match diagnostic {
        Diagnostic::Powers => {
            if exit_code != Some(0) || response["ok"] != true {
                return Err(failure());
            }
            if response["execution"]["mode"] != mode_name
                || response["execution"]["hardware_touched"] != !simulate
            {
                return Err(invalid());
            }
            let data = &response["data"];
            let errors = data["errors"].as_array().ok_or_else(invalid)?;
            let reads = data["read_count"].as_u64().ok_or_else(invalid)?;
            let empty = reads == errors.len() as u64 + 1;
            if reads > limit as u64 || (!empty && (reads != limit as u64 || errors.len() != limit))
            {
                return Err(invalid());
            }
            let entries = errors
                .iter()
                .map(|value| {
                    let raw = value.as_str().ok_or_else(invalid)?;
                    let (code, message) = raw
                        .split_once(',')
                        .ok_or_else(|| format!("Invalid Powers Error Queue entry: {raw}"))?;
                    let code = code.trim();
                    if matches!(code.parse::<i64>(), Ok(0) | Err(_)) {
                        return Err(format!("Invalid Powers Error Queue entry: {raw}"));
                    }
                    let message = message.trim();
                    Ok(ErrorQueueEntry {
                        code: code.to_owned(),
                        message: message
                            .strip_prefix('"')
                            .and_then(|text| text.strip_suffix('"'))
                            .unwrap_or(message)
                            .to_owned(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            (entries, empty)
        }
        Diagnostic::Meters => {
            if response["event"] == "error" && response["status"] == "error" {
                let partial = &response["partial_result"];
                let entries = if partial["mode"] == mode_name {
                    structured_entries(&partial["errors"]).ok_or_else(invalid)?
                } else {
                    Vec::new()
                };
                return Ok(ReadReply {
                    entries,
                    confirmed_empty: false,
                    failure: Some(failure()),
                });
            }
            if exit_code != Some(0)
                || response["event"] != "read-errors"
                || response["status"] != "ok"
                || response["mode"] != mode_name
            {
                return Err(failure());
            }
            let empty = match (
                response["termination"].as_str(),
                response["queue_cleared"].as_bool(),
            ) {
                (Some("no_error"), Some(true)) => true,
                (Some("max_reads"), Some(false)) => false,
                _ => return Err(invalid()),
            };
            (
                structured_entries(&response["errors"]).ok_or_else(invalid)?,
                empty,
            )
        }
        Diagnostic::Scopes => {
            // The CLI exits 1 for ordinary nonzero queue entries as well as
            // failures. Only the latter carry an error envelope.
            if !matches!(exit_code, Some(0 | 1))
                || !response["error"].is_null()
                || response["mode"] != mode_name
            {
                return Err(failure());
            }
            let mut entries = response["result"]["entries"]
                .as_array()
                .filter(|entries| !entries.is_empty() && entries.len() <= limit)
                .ok_or_else(invalid)?
                .as_slice();
            let empty = entries
                .last()
                .is_some_and(|entry| entry["code"] == 0 && entry["is_error"] == false);
            if empty {
                entries = &entries[..entries.len() - 1];
            } else if entries.len() != limit {
                return Err(invalid());
            }
            if entries
                .iter()
                .any(|entry| entry["code"] == 0 || entry["is_error"] != true)
            {
                return Err(invalid());
            }
            (
                entries
                    .iter()
                    .map(|entry| StructuredEntry::deserialize(entry).map(Into::into))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| invalid())?,
                empty,
            )
        }
    };
    Ok(ReadReply {
        entries,
        confirmed_empty,
        failure: None,
    })
}

#[derive(Deserialize)]
struct StructuredEntry {
    code: i64,
    message: String,
}

impl From<StructuredEntry> for ErrorQueueEntry {
    fn from(entry: StructuredEntry) -> Self {
        Self {
            code: entry.code.to_string(),
            message: entry.message,
        }
    }
}

fn structured_entries(value: &Value) -> Option<Vec<ErrorQueueEntry>> {
    Vec::<StructuredEntry>::deserialize(value)
        .ok()
        .map(|entries| entries.into_iter().map(Into::into).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[cfg(unix)]
    fn fixture_dir() -> PathBuf {
        use std::time::{SystemTime, UNIX_EPOCH};

        let dir = std::env::temp_dir().join(format!(
            "orchestrator-error-queue-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn simulated_wavegen_partial_queue_is_not_attributed_to_wrong_model() {
        let model = "keysight-33521b";
        let mut terminal = json!({
            "state":"failed","ok":false,"error":{
                "message":"partial read",
                "details":{"domain_error":{
                    "identity":{"canonical_model_id":model},
                    "error_queue":{"errors":[{"code":-100}],"has_errors":true,
                        "read_count":2,"max_reads":20,"empty_confirmed":false,"limit_reached":false}
                }}
            }
        });
        let report = parse_wavegen_simulated_terminal(&terminal, model).unwrap();
        assert_eq!(report.status, ErrorQueueStatus::Failed);
        assert_eq!(report.entries[0].code, "-100");
        terminal["error"]["details"]["domain_error"]["identity"]["canonical_model_id"] =
            json!("keysight-33512b");
        let error = parse_wavegen_simulated_terminal(&terminal, model).unwrap_err();
        assert!(error.contains("different model") && error.contains("partial read"));
    }

    #[test]
    fn simulated_queue_replies_must_identify_the_selected_model() {
        let meter = crate::simulation_model::resolve("meters", Some("keysight-34460a"))
            .unwrap()
            .unwrap();
        let powers = crate::simulation_model::resolve("powers", Some("keysight-e3646a"))
            .unwrap()
            .unwrap();
        let scope = crate::simulation_model::resolve("scopes", Some("keysight-dsox2004a"))
            .unwrap()
            .unwrap();
        let cases = [
            (
                Diagnostic::Meters,
                meter,
                json!({"model":"34460A"}),
                json!({"model":"34461A"}),
            ),
            (
                Diagnostic::Powers,
                powers,
                json!({
                    "request":{"resource":"ASRL1::SIM::E3646A::INSTR"},
                    "data":{"resource":{"name":"ASRL1::SIM::E3646A::INSTR","simulated":true,"model_id":null}}
                }),
                json!({
                    "request":{"resource":"USB0::SIM::E36312A::INSTR"},
                    "data":{"resource":{"name":"USB0::SIM::E36312A::INSTR","simulated":true,"model_id":null}}
                }),
            ),
            (
                Diagnostic::Scopes,
                scope,
                json!({"resource":"SIM::keysight-dsox2004a::INSTR","idn":{"model":"DSOX2004A"}}),
                json!({"resource":"SIM::keysight-dsox4024a::INSTR","idn":{"model":"DSOX4024A"}}),
            ),
        ];
        for (diagnostic, model, good, wrong) in cases {
            assert!(validate_simulated_queue_identity(diagnostic, &good, model).is_ok());
            assert!(validate_simulated_queue_identity(diagnostic, &wrong, model).is_err());
            assert!(validate_simulated_queue_identity(diagnostic, &json!({}), model).is_err());
        }
    }

    #[test]
    fn scopes_distinguishes_reported_errors_from_failure_and_confirms_empty() {
        let error =
            json!({"code": -113, "message": "Undefined header, channel 1", "is_error": true});
        let zero = json!({"code": 0, "message": "No error", "is_error": false});
        for (entries, limit, exit, status) in [
            (vec![zero.clone()], 2, 0, ErrorQueueStatus::QueueEmpty),
            (vec![error.clone(), zero], 2, 1, ErrorQueueStatus::Drained),
            (vec![error.clone()], 1, 1, ErrorQueueStatus::NotFullyDrained),
            (vec![error], 2, 1, ErrorQueueStatus::Failed),
        ] {
            let response = json!({"schema_version": 2, "command": "check-error", "mode": "simulate", "error": null,
                "result": {"entries": entries}});
            let result = drain(1, || {
                parse_reply(
                    Diagnostic::Scopes,
                    &response,
                    Some(exit),
                    ExecutionMode::Simulate,
                    limit,
                )
            });
            assert_eq!(result.status, status);
            if matches!(
                status,
                ErrorQueueStatus::Drained | ErrorQueueStatus::NotFullyDrained
            ) {
                assert_eq!(
                    result.entries,
                    [ErrorQueueEntry {
                        code: "-113".into(),
                        message: "Undefined header, channel 1".into()
                    }]
                );
            }
        }
    }

    #[test]
    fn meters_preserves_partial_result_when_the_cli_fails() {
        let response = json!({"schema_version": 2,"command": "read-errors", "event": "error", "status": "error",
            "message": "Connection lost", "partial_result": {"mode": "real", "errors": [{"code": -100, "message": "Command error"}]}});
        let result = drain(1, || {
            parse_reply(
                Diagnostic::Meters,
                &response,
                Some(3),
                ExecutionMode::Live,
                MAX_READS,
            )
        });
        assert_eq!(result.status, ErrorQueueStatus::Failed);
        assert_eq!(result.error.as_deref(), Some("Connection lost"));
        assert_eq!(
            result.entries,
            [ErrorQueueEntry {
                code: "-100".into(),
                message: "Command error".into()
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn meters_retains_completed_reads_when_the_next_cli_times_out() {
        use std::{fs, os::unix::fs::PermissionsExt};

        let dir = fixture_dir();
        let executable = dir.join("meters-tool");
        fs::write(&executable, r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
[ "$*" = 'read-errors --json --max-reads 1 --resource=USB::Saved' ]
if [ -e first-read ]; then
    exec sleep 5
fi
touch first-read
echo '{"schema_version":2,"command":"read-errors","event":"read-errors","status":"ok","mode":"real","termination":"max_reads","queue_cleared":false,"errors":[{"code":-101,"message":"Invalid character, 1"}]}'
"#).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let result = read_queue(
            Diagnostic::Meters,
            &executable,
            Some(("USB::Saved", VisaBackend::System)),
            Duration::from_secs(1),
            None,
        );
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(result.status, ErrorQueueStatus::Failed);
        assert_eq!(result.error.as_deref(), Some("Error Queue read timed out"));
        assert_eq!(
            result.entries,
            [ErrorQueueEntry {
                code: "-101".into(),
                message: "Invalid character, 1".into(),
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn powers_uses_saved_live_binding_and_retains_entries_before_failure() {
        use std::{fs, os::unix::fs::PermissionsExt};

        let dir = fixture_dir();
        let tool = ToolId::powers();
        let executable = dir.join("powers-tool");
        let instance = ToolInstanceId::new("powers-1").unwrap();
        fs::write(&executable, r#"#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ "$*" = 'error --json --max-reads 1 --resource=USB::Saved Address --backend=@py' ]; then
    if [ -e first-read ]; then
        echo '{"schema_version":2,"command":{"name":"error"},"ok":false,"error":{"message":"Connection lost"}}'
        exit 3
    fi
    touch first-read
    echo '{"schema_version":2,"command":{"name":"error"},"ok":true,"execution":{"mode":"real","hardware_touched":true},"data":{"errors":["-100,\"Command error, channel 1\""],"read_count":1}}'
elif [ "$*" = 'error --json --max-reads 20 --simulate --resource=USB0::SIM::E36312A::INSTR' ]; then
    echo '{"schema_version":2,"command":{"name":"error"},"ok":true,"execution":{"mode":"simulate","hardware_touched":false},"request":{"resource":"USB0::SIM::E36312A::INSTR"},"data":{"resource":{"name":"USB0::SIM::E36312A::INSTR","simulated":true,"model_id":null},"errors":[],"read_count":1}}'
else
    echo 'Unexpected command arguments' >&2
    exit 2
fi
"#).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let mut config = Config::default();
        config.set_executable_path(&tool, executable);
        config.set_live_backend(&instance, VisaBackend::Py);
        config.set_live_resource(&instance, "USB::Saved Address");
        let live =
            read_and_drain_errors(&dir, &config, &tool, &instance, ExecutionMode::Live).unwrap();
        let simulate =
            read_and_drain_errors(&dir, &config, &tool, &instance, ExecutionMode::Simulate)
                .unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(live.status, ErrorQueueStatus::Failed);
        assert_eq!(live.error.as_deref(), Some("Connection lost"));
        assert_eq!(
            live.entries,
            [ErrorQueueEntry {
                code: "-100".into(),
                message: "Command error, channel 1".into()
            }]
        );
        assert_eq!(simulate.status, ErrorQueueStatus::QueueEmpty);
    }
}

#[cfg(test)]
mod electronicload_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn electronicload_preserves_consumed_error_queue_entries_and_drain_evidence() {
        let model = "itech-it8812c";
        let entries = json!([{"error_code": -222, "message": "Out of range"}]);
        let complete = json!({"ok":true,"model_id":model,"result":{
            "errors":entries,"read_count":2,"max_reads":20,"empty_confirmed":true,"limit_reached":false
        }});
        let drained = parse_electronicload_queue(&complete, true, model).unwrap();
        assert_eq!(drained.status, ErrorQueueStatus::Drained);
        assert_eq!(drained.entries[0].code, "-222");
        let limit = json!({"ok":true,"model_id":model,"result":{
            "errors": vec![entries[0].clone();20], "read_count":20, "max_reads":20, "empty_confirmed":false,"limit_reached":true
        }});
        assert_eq!(
            parse_electronicload_queue(&limit, true, model)
                .unwrap()
                .status,
            ErrorQueueStatus::NotFullyDrained
        );
        for details in [
            json!({"errors":entries,"read_count":1}),
            json!({"previous_readback": complete["result"]}),
        ] {
            let failed = json!({"ok":false,"error":{"code":"query_failed","message":"read failed","details":details}});
            let result = parse_electronicload_queue(&failed, false, model).unwrap();
            assert_eq!(result.status, ErrorQueueStatus::Failed);
            assert_eq!(result.entries[0].code, "-222");
            assert!(result.error.unwrap().contains("query_failed"));
        }
    }
}

#[test]
fn wavegen_queue_preserves_partial_reads_and_requires_empty_evidence() {
    use serde_json::json;
    let parse = |data: &Value| parse_wavegen_queue(data, true, ExecutionMode::Simulate);
    let mut data = json!({"action":"read-errors","success":true,"simulated":true,"errors":[],"has_errors":false,
        "read_count":1,"max_reads":20,"empty_confirmed":true,"limit_reached":false});
    assert_eq!(parse(&data).unwrap().status, ErrorQueueStatus::QueueEmpty);
    let error = json!({"code":-100,"message":"command error"});
    data["errors"] = json!([error]);
    data["has_errors"] = json!(true);
    data["read_count"] = json!(2);
    assert_eq!(parse(&data).unwrap().status, ErrorQueueStatus::Drained);
    data["empty_confirmed"] = json!(false);
    assert!(parse(&data).is_err());
    data["success"] = json!(false);
    data["error"] = json!("read failed");
    let partial = parse(&data).unwrap();
    assert_eq!(partial.status, ErrorQueueStatus::Failed);
    assert_eq!(partial.entries.len(), 1);
    data["success"] = json!(true);
    data["errors"] = json!(vec![error; 20]);
    data["read_count"] = json!(20);
    data["limit_reached"] = json!(true);
    assert_eq!(
        parse(&data).unwrap().status,
        ErrorQueueStatus::NotFullyDrained
    );
    data["empty_confirmed"] = json!(true);
    assert!(parse(&data).is_err());
}
