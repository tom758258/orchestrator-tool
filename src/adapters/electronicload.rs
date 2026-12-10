//! Foreground integration. The external Tool owns instrument control and verification.

use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Map, Value, json};

use crate::{
    config::{Config, VisaBackend},
    electronicload_setup::ElectronicLoadSetup,
    manifest::ToolManifest,
    process::run_output_with_timeout,
    run::{ExecutionMode, WorkflowStop},
    tool::ToolId,
    tool_instance::{ToolInstance, ToolInstanceId},
    worker::{WorkerLaunchSpec, WorkerSession},
    workflow::{Step, StepKind},
};

pub const SIMULATION_MODEL: &str = "itech-it8812c";
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const FIXED: [(&str, &str, &str, &str, &str); 5] = [
    ("CC", "set-cc", "current", "current_a", "CURR"),
    ("CV", "set-cv", "voltage", "voltage_v", "VOLT"),
    ("CR", "set-cr", "resistance", "resistance_ohm", "RES"),
    ("CW", "set-cw", "power", "power_w", "POW"),
    (
        "CR-LED",
        "set-cr-led",
        "resistance",
        "resistance_ohm",
        "RES",
    ),
];
const COMMANDS: &[&str] = &[
    "identify",
    "input-state",
    "input-on",
    "input-off",
    "measure",
    "readback",
    "protection-status",
    "protection-set",
    "protection-clear",
    "set-average",
    "average-status",
    "set-von",
    "von-status",
    "current-slow-rise-status",
    "input-timer-status",
];

pub(crate) fn validate_manifest(manifest: &ToolManifest) -> Result<(), String> {
    for command in COMMANDS.iter().copied().chain(FIXED.map(|mode| mode.1)) {
        if manifest.command_kind(command) != Some("async_job") {
            return Err(format!(
                "Electronic Load Manifest requires async command {command}"
            ));
        }
    }
    Ok(())
}

/// Check the adapter contract and offline capability before reporting compatibility.
pub fn validate_integration(executable: &Path, manifest: &ToolManifest) -> Result<(), String> {
    super::validate_existing_worker_integration(&ToolId::electronicload(), manifest)?;
    probe_capabilities(executable, SIMULATION_MODEL).map(|_| ())
}

pub fn capabilities(config: &Config, model: &str) -> Result<Value, String> {
    probe_capabilities(configured_executable(config)?, model)
}

pub(crate) fn probe_capabilities(executable: &Path, model: &str) -> Result<Value, String> {
    if model.trim().is_empty() {
        return Err("Electronic Load canonical model ID is missing".into());
    }
    let output = run_output_with_timeout(
        executable,
        ["capabilities", "--model", model, "--json"],
        PROBE_TIMEOUT,
    )
    .map_err(|error| format!("Electronic Load Capability query failed: {error:?}"))?;
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Invalid Electronic Load Capability JSON: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Electronic Load Capability query failed: {}",
            data["error"]
        ));
    }
    validate_capabilities(&data, model)?;
    Ok(data)
}

fn valid_limits(value: &Value) -> bool {
    let Some(minimum) = value["minimum"]
        .as_f64()
        .filter(|number| number.is_finite())
    else {
        return false;
    };
    let bounded = value["maximum"]
        .as_f64()
        .is_some_and(|maximum| maximum.is_finite() && maximum >= minimum);
    let instrument_bound =
        value.get("maximum") == Some(&Value::Null) && value["maximum_source"] == "instrument";
    (bounded || instrument_bound)
        && value.get("resolution").is_some_and(|resolution| {
            resolution.is_null()
                || resolution
                    .as_f64()
                    .is_some_and(|number| number.is_finite() && number > 0.0)
        })
}

fn validate_capabilities(data: &Value, model: &str) -> Result<(), String> {
    if data["event"] != "capabilities"
        || data["schema_version"].as_u64() != Some(2)
        || data["selection"]["source"] != "requested_model"
        || data["selection"]["requested_model"] != model
        || data["model"]["model_id"] != model
        || !nonempty(&data["model"]["manufacturer"])
        || !nonempty(&data["model"]["canonical_model"])
        || data["runtime_identity"]["detection_performed"] != false
        || data["runtime_identity"].get("model_id") != Some(&Value::Null)
        || data["connection"]["backend"] != "system"
        || data["connection"]["visa_backend"] != "@ivi"
        || data["connection"]["explicit_resource_required"] != true
        || !data["connection"]["transports"]
            .as_array()
            .is_some_and(|values| values.contains(&json!("usb")) && values.contains(&json!("asrl")))
        || data["auto_range"] != "software_low_then_high"
        || !valid_limits(&data["average"]["count"])
        || !data["average"]["count"]["maximum"].is_number()
        || data["average"]["integer"] != true
        || !valid_limits(&data["von"]["voltage"])
        || data["von"]["latch"] != json!(["on", "off"])
        || !data["current_slow_rise"].is_object()
        || !data["input_timer"].is_object()
        || data["error_queue"]["command"] != "error"
        || data["error_queue"]["all_argument"] != true
        || data["error_queue"]["max_reads"].as_u64() != Some(20)
        || data["error_queue"]["destructive_read"] != true
        || !data["preconditions"].is_object()
    {
        return Err("Incompatible Electronic Load Capability identity or required fields".into());
    }
    for (mode, command, parameter, _, _) in FIXED {
        let mode_data = &data["fixed_modes"][mode];
        let limits_valid = if mode == "CW" {
            mode_data["range_options"] == json!([]) && valid_limits(&mode_data["limits"])
        } else {
            let options = mode_data["range_options"].as_array();
            options.is_some_and(|options| {
                !options.is_empty()
                    && options
                        .iter()
                        .all(|item| matches!(item.as_str(), Some("auto" | "low" | "high")))
            }) && ["low", "high"]
                .into_iter()
                .all(|range| valid_limits(&mode_data["ranges"][range]))
        };
        if mode_data["command"] != command
            || mode_data["parameter"] != parameter
            || !nonempty(&mode_data["unit"])
            || !limits_valid
        {
            return Err(format!(
                "Incompatible Electronic Load Capability for {mode}"
            ));
        }
    }
    let slew = &data["fixed_modes"]["CC"]["slew"];
    let vdrop = &data["fixed_modes"]["CR-LED"]["vdrop"];
    if slew["paired"] != true
        || !nonempty(&slew["unit"])
        || !["ranges", "readback_ranges"].iter().all(|key| {
            ["low", "high"]
                .iter()
                .all(|range| valid_limits(&slew[*key][*range]))
        })
        || !valid_limits(vdrop)
        || !nonempty(&vdrop["unit"])
        || data["protection"]["software_current_enabled"]["type"] != "boolean"
        || data["protection"]["explicit_confirmation_required"] != true
        || !protection_fields()
            .filter(|field| *field != "software_current_enabled")
            .all(|field| {
                let limits = &data["protection"]["parameters"][field];
                valid_limits(limits) && nonempty(&limits["unit"])
            })
    {
        return Err("Invalid Electronic Load Capability limits".into());
    }
    for command in COMMANDS
        .iter()
        .copied()
        .chain(FIXED.map(|mode| mode.1))
        .chain(["error"])
    {
        let support = &data["support"][command];
        if !["simulate", "dry_run", "product_live"]
            .iter()
            .all(|key| support[*key].is_boolean())
        {
            return Err(format!(
                "Electronic Load Capability is missing support for {command}"
            ));
        }
    }
    Ok(())
}

fn protection_fields() -> impl Iterator<Item = &'static str> {
    [
        "software_current_enabled",
        "software_current_limit",
        "software_current_delay",
        "software_power_limit",
        "software_power_delay",
        "hardware_power_limit",
    ]
    .into_iter()
}

fn nonempty(value: &Value) -> bool {
    value.as_str().is_some_and(|value| !value.trim().is_empty())
}

pub(crate) fn require_support(
    caps: &Value,
    command: &str,
    mode: ExecutionMode,
) -> Result<(), String> {
    let scope = match mode {
        ExecutionMode::Live => "product_live",
        ExecutionMode::Simulate => "simulate",
    };
    if caps["support"][command][scope] != true {
        return Err(format!("Electronic Load {command} unavailable in {scope}"));
    }
    Ok(())
}

fn fixed_mode(
    arguments: &Value,
) -> Result<
    (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static str,
    ),
    String,
> {
    FIXED
        .iter()
        .copied()
        .find(|mode| arguments["mode"] == mode.0)
        .ok_or_else(|| "Set Load requires a fixed mode from CC, CV, CR, CW or CR-LED".into())
}

pub(crate) fn validate_action<'a>(
    action: &str,
    arguments: &Value,
    bindings: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let empty = Map::new();
    let arguments_object = if arguments.is_null() && action != "set-load" {
        &empty
    } else {
        arguments
            .as_object()
            .ok_or("Electronic Load arguments must be an object")?
    };
    if action != "set-load" {
        if !matches!(
            action,
            "input-on" | "input-off" | "measure" | "input-state" | "readback" | "protection-status"
        ) {
            return Err(format!("Unknown Electronic Load Action {action}"));
        }
        if !arguments_object.is_empty() || bindings.count() != 0 {
            return Err(format!(
                "Electronic Load {action} does not accept parameters"
            ));
        }
        return Ok(());
    }

    let (mode, _, setpoint, _, _) = fixed_mode(arguments)?;
    let mut numbers = vec![setpoint];
    if mode == "CR-LED" {
        numbers.push("vdrop");
    }
    let bound: Vec<_> = bindings.collect();
    let present = |name: &str| arguments_object.contains_key(name) || bound.contains(&name);
    if mode == "CC" && (present("rise_slew") || present("fall_slew")) {
        numbers.extend(["rise_slew", "fall_slew"]);
    }
    for name in arguments_object.keys() {
        if !(numbers.contains(&name.as_str())
            || name == "mode"
            || (name == "range" && mode != "CW"))
        {
            return Err(format!("Unexpected {mode} parameter {name}"));
        }
    }
    if bound.iter().any(|name| !numbers.contains(name)) {
        return Err(
            "Set Load bindings must target a numeric parameter of the selected mode".into(),
        );
    }
    if mode != "CW" && !matches!(arguments["range"].as_str(), Some("auto" | "low" | "high")) {
        return Err(format!("Set Load {mode} requires auto, low or high range"));
    }
    for name in numbers {
        if !bound.contains(&name) && !arguments[name].as_f64().is_some_and(f64::is_finite) {
            return Err(format!("Set Load {mode} requires a finite numeric {name}"));
        }
    }
    Ok(())
}

pub(crate) fn validate_action_capability(
    action: &str,
    args: &Value,
    caps: &Value,
    mode: ExecutionMode,
) -> Result<(), String> {
    if action != "set-load" {
        return require_support(caps, action, mode);
    }
    let (fixed, command, parameter, _, _) = fixed_mode(args)?;
    let settings = &caps["fixed_modes"][fixed];
    let range = &args["range"];
    let limits = if fixed == "CW" {
        vec![&settings["limits"]]
    } else {
        if !settings["range_options"]
            .as_array()
            .is_some_and(|options| options.contains(range))
        {
            return Err(format!("Electronic Load {fixed} Range is unavailable"));
        }
        match range.as_str() {
            Some("auto") => vec![&settings["ranges"]["low"], &settings["ranges"]["high"]],
            Some(range) => vec![&settings["ranges"][range]],
            None => return Err("Electronic Load Range is missing".into()),
        }
    };
    if let Some(number) = args[parameter].as_f64()
        && !limits.iter().any(|bounds| in_bounds(number, bounds))
    {
        return Err(format!(
            "Electronic Load {fixed} {parameter} is outside the Capability limits"
        ));
    }
    if let Some(number) = args["vdrop"].as_f64()
        && !in_bounds(number, &settings["vdrop"])
    {
        return Err("Electronic Load Vdrop is outside the Capability limits".into());
    }
    if fixed == "CC" {
        let ranges = &settings["slew"]["ranges"];
        for field in ["rise_slew", "fall_slew"] {
            if let Some(number) = args[field].as_f64()
                && !["low", "high"].into_iter().any(|candidate| {
                    (range == "auto" || range == candidate) && in_bounds(number, &ranges[candidate])
                })
            {
                return Err(format!(
                    "Electronic Load CC {field} is outside the Capability limits"
                ));
            }
        }
    }
    require_support(caps, command, mode)
}

fn in_bounds(number: f64, limits: &Value) -> bool {
    limits["minimum"].as_f64().is_some_and(|min| number >= min)
        && limits["maximum"].as_f64().is_none_or(|max| number <= max)
}

pub(crate) fn validate_setup_capabilities(
    setup: &ElectronicLoadSetup,
    caps: &Value,
    mode: ExecutionMode,
) -> Result<(), String> {
    for (command, args) in setup.commands() {
        require_support(caps, command, mode)?;
        let fields = match command {
            "set-average" => &caps["average"],
            "set-von" => &caps["von"],
            _ => &caps["protection"]["parameters"],
        };
        for (field, value) in args.as_object().expect("setup arguments") {
            if let Some(number) = value.as_f64()
                && !in_bounds(number, &fields[field])
            {
                return Err(format!(
                    "Electronic Load {command} {field} is outside the Capability limits"
                ));
            }
        }
    }
    Ok(())
}

fn visits(steps: &[Step], target: &ToolInstanceId, matches_action: &impl Fn(&str) -> bool) -> bool {
    steps.iter().any(|step| match step.kind() {
        StepKind::ToolAction {
            target: id, action, ..
        } => id == target && matches_action(action.as_str()),
        StepKind::For { body, .. } | StepKind::While { body, .. } => {
            visits(body, target, matches_action)
        }
        StepKind::If {
            then_steps,
            else_steps,
            ..
        } => {
            visits(then_steps, target, matches_action) || visits(else_steps, target, matches_action)
        }
        _ => false,
    })
}

/// Called by the application after the operator confirms this Live Run.
pub fn authorize_live_input_on(
    spec: &mut WorkerLaunchSpec,
    steps: &[Step],
    target: &ToolInstanceId,
) {
    if spec
        .per_command_context()
        .is_some_and(|context| context["mode"] == "live")
        && visits(steps, target, &|action| action == "input-on")
    {
        spec.add_argument("--allow-input-on");
    }
}

fn control_instance(steps: &[Step], instance: &ToolInstance) -> bool {
    instance
        .electronicload_setup()
        .is_some_and(ElectronicLoadSetup::writes_settings)
        || visits(steps, &instance.id, &|action| {
            matches!(action, "set-load" | "input-on" | "input-off")
        })
}

pub fn live_transport(resource: &str) -> Option<&'static str> {
    let upper = resource.to_ascii_uppercase();
    if !upper.ends_with("::INSTR") || resource.contains(['<', '>', '\r', '\n']) {
        return None;
    }
    if upper.starts_with("USB") {
        Some("usb")
    } else if upper.starts_with("ASRL") {
        Some("asrl")
    } else {
        None
    }
}

pub(crate) fn launch_spec(
    executable: &Path,
    mode: ExecutionMode,
    resource: Option<(&str, VisaBackend)>,
    model: &str,
) -> Result<WorkerLaunchSpec, String> {
    let mut args = vec!["worker", "--mode", "simulate", "--control-port", "0"];
    let context = if mode == ExecutionMode::Live {
        let (resource, backend) = resource.ok_or("Missing Electronic Load resource")?;
        if backend != VisaBackend::System || live_transport(resource).is_none() {
            return Err("Electronic Load Live requires USB or ASRL INSTR with System VISA".into());
        }
        args[2] = "live";
        args.extend(["--resource", resource, "--backend", "system"]);
        json!({"mode":"live","expected_model_id":model})
    } else {
        json!({"mode":"simulate","planning_model_id":model})
    };
    Ok(WorkerLaunchSpec::new(executable, args)
        .with_per_command_context(context)
        .with_versioned_stop_body())
}

fn finite(value: &Value) -> bool {
    value.as_f64().is_some_and(f64::is_finite)
}

fn decimal(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|value| value.parse::<f64>().is_ok_and(f64::is_finite))
}

fn state(value: &Value) -> bool {
    matches!(value.as_str(), Some("OFF" | "ON"))
}

fn confirmed_fixed(
    command: &str,
    args: &Value,
    result: &Value,
    execution_mode: ExecutionMode,
) -> bool {
    let Some((mode, _, _, setpoint, function)) = FIXED.into_iter().find(|mode| mode.1 == command)
    else {
        return false;
    };
    let range_readback = match mode {
        "CC" => "range_readback_a",
        "CV" => "range_readback_v",
        _ => "range_readback_ohm",
    };
    let alias = match function {
        "CURR" => "CURRENT",
        "VOLT" => "VOLTAGE",
        "RES" => "RESISTANCE",
        "POW" => "POWER",
        _ => return false,
    };
    result["input_state"] == "OFF"
        && matches!(result["function_mode"].as_str(), Some("FIX" | "FIXED"))
        && (result["function"] == function || result["function"] == alias)
        && finite(&result[setpoint])
        && (mode == "CW"
            || (matches!(result["range"].as_str(), Some("low" | "high"))
                && result[range_readback]
                    .as_f64()
                    .is_some_and(|raw| raw.is_finite() && raw >= 0.0)))
        && (mode != "CV" || execution_mode != ExecutionMode::Live || result["range_auto"] == false)
        && (!matches!(mode, "CR" | "CR-LED")
            || (result["fixed_cr"] == true && result["led_enabled"] == (mode == "CR-LED")))
        && (mode != "CR-LED" || decimal(&result["vdrop_v"]))
        && (args.get("rise_slew").is_none()
            || (decimal(&result["rise_slew_a_per_us"]) && decimal(&result["fall_slew_a_per_us"])))
}

fn register(value: &Value) -> bool {
    value["raw"].as_u64().is_some()
        && value["flags"]
            .as_array()
            .is_some_and(|flags| flags.iter().all(Value::is_string))
}

fn protection_setting(field: &str, value: &Value) -> bool {
    if field == "software_current_enabled" {
        value.is_boolean()
    } else {
        decimal(value)
    }
}

fn readback(result: &Value, mode: ExecutionMode) -> bool {
    let configuration = &result["configuration"];
    if !state(&result["input_state"])
        || !state(&result["short_state"])
        || !result["transient_enabled"].is_boolean()
        || !configuration.is_object()
    {
        return false;
    }
    let function = result["function"].as_str();
    let fixed = matches!(result["function_mode"].as_str(), Some("FIX" | "FIXED"));
    // Fixed snapshots include the numeric range observation even in SIM.
    // Transient/LIST SIM summaries may omit it for a named range.
    let range = |raw_field: &str, required: bool| {
        let raw = configuration.get(raw_field);
        if function == Some("CW") {
            return configuration.get("range") == Some(&Value::Null)
                && raw.is_none_or(Value::is_null);
        }
        let valid_raw = raw
            .and_then(Value::as_f64)
            .is_some_and(|raw| raw.is_finite() && raw >= 0.0);
        match configuration.get("range") {
            Some(value) if value.is_null() => valid_raw,
            Some(value) => {
                matches!(value.as_str(), Some("low" | "high"))
                    && (valid_raw || (!required && raw.is_none()))
            }
            None => false,
        }
    };
    match result["active_mode"].as_str() {
        Some("fixed") => {
            let setpoint = match function {
                Some("CC") => "current_a",
                Some("CV") => "voltage_v",
                Some("CR") => "resistance_ohm",
                Some("CW") => "power_w",
                _ => return false,
            };
            let raw_range = match function {
                Some("CC") => "range_readback_a",
                Some("CV") => "range_readback_v",
                Some("CR") => "range_readback_ohm",
                _ => "",
            };
            let mode_fields = match function {
                Some("CV") => configuration["range_auto"].is_boolean(),
                Some("CR") => match configuration["led_enabled"].as_bool() {
                    Some(true) => decimal(&configuration["vdrop_v"]),
                    Some(false) => true,
                    None => false,
                },
                _ => true,
            };
            fixed
                && result["transient_enabled"] == false
                && range(raw_range, true)
                && finite(&configuration[setpoint])
                && mode_fields
        }
        Some("transient") => {
            let unit = match function {
                Some("CC") => "a",
                Some("CV") => "v",
                Some("CR") => "ohm",
                Some("CW") => "w",
                _ => return false,
            };
            (fixed || result["function_mode"] == "TRAN")
                && result["transient_enabled"] == true
                && range("range_readback", mode == ExecutionMode::Live)
                && nonempty(&configuration["transient_mode"])
                && ["level_a", "level_b"].iter().all(|field| {
                    let level = &configuration[format!("{field}_{unit}")];
                    finite(level) || decimal(level)
                })
        }
        Some("list") => {
            result["function_mode"] == "LIST"
                && function == Some("CC")
                && range("range_readback_a", mode == ExecutionMode::Live)
                && configuration["step_count"].as_u64().is_some()
                && configuration["repeat_count"].as_u64().is_some()
        }
        _ => false,
    }
}

fn valid_identity(result: &Value) -> bool {
    nonempty(&result["model_id"])
        && nonempty(&result["canonical_model"])
        && nonempty(&result["manufacturer"])
}

fn validate_result(
    command: &str,
    args: &Value,
    result: &Value,
    mode: ExecutionMode,
    caps: &Value,
) -> Result<(), String> {
    let valid = match command {
        "input-on" => result["input_state"] == "ON",
        "input-off" => result["input_state"] == "OFF",
        "input-state" => state(&result["input_state"]),
        "measure" => ["voltage_v", "current_a", "power_w"]
            .into_iter()
            .all(|field| finite(&result[field])),
        "readback" => readback(result, mode),
        "protection-status" => {
            state(&result["input_state"])
                && register(&result["condition"])
                && protection_fields()
                    .all(|field| protection_setting(field, &result["settings"][field]))
        }
        "protection-clear" => result["input_state"] == "OFF" && register(&result["condition"]),
        "protection-set" => {
            result["input_state"] == "OFF"
                && args.as_object().is_some_and(|args| {
                    args.keys()
                        .filter(|field| *field != "confirm")
                        .all(|field| protection_setting(field, &result["applied"][field]))
                })
        }
        "set-average" | "average-status" => result["average_count"]
            .as_u64()
            .is_some_and(|count| in_bounds(count as f64, &caps["average"]["count"])),
        "set-von" | "von-status" => {
            decimal(&result["threshold_v"])
                && matches!(result["latch"].as_str(), Some("on" | "off"))
                && (command != "set-von"
                    || mode != ExecutionMode::Live
                    || result["input_state"] == "OFF")
        }
        "identify" => valid_identity(result),
        "current-slow-rise-status" => result["enabled"].is_boolean(),
        "input-timer-status" => {
            result["enabled"].is_boolean() && result["seconds"].as_u64().is_some()
        }
        _ => confirmed_fixed(command, args, result, mode),
    };
    valid.then_some(()).ok_or_else(|| {
        format!("Electronic Load {command} returned malformed or unconfirmed result: {result}")
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadResponsibility {
    None,
    NeedsOff,
    OffConfirmed,
    Uncertain,
}

pub(crate) struct ForegroundLoad {
    live_transport: Option<&'static str>,
    mode: ExecutionMode,
    context: Value,
    caps: Value,
    responsibility: LoadResponsibility,
    last_terminal: Option<Value>,
}

impl ForegroundLoad {
    pub(crate) fn prepare(spec: &WorkerLaunchSpec, mode: ExecutionMode) -> Result<Self, String> {
        let context = spec
            .per_command_context()
            .ok_or("Electronic Load launch lacks a per-command model context")?;
        let model = context[if mode == ExecutionMode::Live {
            "expected_model_id"
        } else {
            "planning_model_id"
        }]
        .as_str()
        .filter(|model| !model.is_empty())
        .ok_or("Electronic Load canonical model ID missing")?;
        let caps = probe_capabilities(spec.executable(), model)?;
        let transport = if mode == ExecutionMode::Live {
            let transport = spec
                .arguments()
                .windows(2)
                .find(|pair| pair[0] == "--resource")
                .and_then(|pair| pair[1].to_str())
                .and_then(live_transport)
                .ok_or("Electronic Load launch lacks a USB or ASRL INSTR resource")?;
            Some(transport)
        } else {
            None
        };
        Ok(Self {
            live_transport: transport,
            mode,
            context: context.clone(),
            caps,
            responsibility: LoadResponsibility::None,
            last_terminal: None,
        })
    }

    fn identify(&mut self, session: &WorkerSession, timeout: Duration) -> Result<(), String> {
        let identity = self.submit(session, "identify", &json!({}), timeout)?;
        if identity["model_id"] != self.caps["model"]["model_id"]
            || identity["canonical_model"] != self.caps["model"]["canonical_model"]
            || (self.live_transport.is_some()
                && (identity["product_supported"] != true
                    || identity["identity_status"] != "identified"
                    || identity["backend"] != "system"
                    || identity["transport"].as_str() != self.live_transport))
        {
            return Err(
                "Electronic Load identity does not match the selected model and connection".into(),
            );
        }
        Ok(())
    }

    pub(crate) fn setup(
        &mut self,
        session: &WorkerSession,
        instance: &ToolInstance,
        steps: &[Step],
        timeout: Duration,
        stop: &WorkflowStop,
    ) -> Result<(), String> {
        let setup = instance
            .electronicload_setup()
            .expect("validated Electronic Load");
        validate_setup_capabilities(setup, &self.caps, self.mode)?;
        self.identify(session, timeout)?;
        if stop.is_requested() {
            return Ok(());
        }
        let input = self.submit(session, "input-state", &json!({}), timeout)?;
        if control_instance(steps, instance) && input["input_state"] != "OFF" {
            return Err(format!(
                "Electronic Load control requires initial Input OFF; observed {}",
                input["input_state"]
            ));
        }
        for (command, arguments) in setup.commands() {
            if stop.is_requested() {
                break;
            }
            self.submit(session, command, &arguments, timeout)?;
        }
        Ok(())
    }

    pub(crate) fn action(
        &mut self,
        session: &WorkerSession,
        action: &str,
        arguments: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        validate_action(action, arguments, std::iter::empty())?;
        validate_action_capability(action, arguments, &self.caps, self.mode)?;
        match action {
            "set-load" => {
                let (_, command, _, _, _) = fixed_mode(arguments)?;
                let mut args = arguments.as_object().expect("validated arguments").clone();
                args.remove("mode");
                self.submit(session, command, &Value::Object(args), timeout)
            }
            "input-on" => self.submit(session, action, &json!({"confirm_input_on": true}), timeout),
            _ => self.submit(session, action, &json!({}), timeout),
        }
    }

    fn submit(
        &mut self,
        session: &WorkerSession,
        command: &str,
        args: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        static NEXT_JOB: AtomicU64 = AtomicU64::new(1);
        require_support(&self.caps, command, self.mode)?;
        if !session.supports_async_command(command) {
            return Err(format!("Electronic Load Worker did not adopt {command}"));
        }
        let deadline = Instant::now() + timeout;
        let prior = self.responsibility;
        if matches!(command, "input-on" | "input-off") || prior != LoadResponsibility::None {
            self.responsibility = LoadResponsibility::Uncertain;
        }
        let mut rejection = None;
        let terminal = match session.run_async_job_with_rejection(
            command,
            args,
            Some(self.context.clone()),
            &format!("load-{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed)),
            timeout,
            |status, detail| rejection = Some((status, detail.clone())),
        ) {
            Ok(terminal) => terminal,
            Err(error) => {
                if let Some((status, detail)) = rejection {
                    let safe_rejection = status == 400
                        || (status == 409 && detail["error"]["code"] == "confirmation_required");
                    if safe_rejection
                        && (prior == LoadResponsibility::None
                            || wait_idle(session, self.last_terminal.as_ref(), deadline).is_ok())
                    {
                        self.responsibility = prior;
                    }
                    return Err(format!("{error}. Rejection evidence: {}", detail["error"]));
                }
                return Err(error);
            }
        };
        wait_idle(session, Some(&terminal), deadline)
            .map_err(|error| format!("{error} after {command}: {terminal}"))?;
        if terminal["state"] != "succeeded" || terminal["ok"] != true {
            let error = &terminal["error"];
            let details = &error["details"];
            let trusted_rejection = matches!(
                error["code"].as_str(),
                Some("readback_mismatch" | "input_not_off")
            ) && details.get("cleanup_errors").is_none()
                && !matches!(
                    details["phase"].as_str(),
                    Some("open" | "identity" | "cleanup")
                );
            if command == "input-on"
                && details["input_on_attempted"] == false
                && prior == LoadResponsibility::None
            {
                self.responsibility = prior;
            } else if command != "input-off" && trusted_rejection {
                self.responsibility = match (prior, command) {
                    (_, "input-on") if details["input_on_attempted"] == true => {
                        LoadResponsibility::NeedsOff
                    }
                    (LoadResponsibility::OffConfirmed, _)
                        if details["input_state"] == "ON"
                            || details["observed_input_state"] == "ON" =>
                    {
                        LoadResponsibility::Uncertain
                    }
                    (_, "input-on") if details["input_on_attempted"] != false => {
                        LoadResponsibility::Uncertain
                    }
                    _ => prior,
                };
            }
            let message = format!("Electronic Load {command} failed: {error}");
            self.last_terminal = Some(terminal);
            return Err(message);
        }
        let result = &terminal["result"];
        validate_result(command, args, result, self.mode, &self.caps)?;
        self.responsibility = match command {
            "input-on" => LoadResponsibility::NeedsOff,
            "input-off" => LoadResponsibility::OffConfirmed,
            _ if prior == LoadResponsibility::OffConfirmed && result["input_state"] == "ON" => {
                return Err(format!(
                    "Electronic Load {command} contradicted the previous OFF confirmation: {result}"
                ));
            }
            _ => prior,
        };
        let result = result.clone();
        self.last_terminal = Some(terminal);
        Ok(result)
    }

    pub(crate) fn cleanup(
        &mut self,
        session: &WorkerSession,
        timeout: Duration,
    ) -> Result<bool, String> {
        let detail = match self.responsibility {
            LoadResponsibility::None | LoadResponsibility::OffConfirmed => return Ok(false),
            LoadResponsibility::NeedsOff => {
                let deadline = Instant::now() + timeout;
                let result =
                    wait_idle(session, self.last_terminal.as_ref(), deadline).and_then(|()| {
                        self.submit(
                            session,
                            "input-off",
                            &json!({}),
                            deadline.saturating_duration_since(Instant::now()),
                        )
                    });
                if let Err(error) = result {
                    error
                } else {
                    return Ok(true);
                }
            }
            LoadResponsibility::Uncertain => {
                "Worker admission, Input state or communication is uncertain".into()
            }
        };
        Err(format!(
            "{detail}. Input OFF unconfirmed. Verify the device independently or use the physical cutoff."
        ))
    }
}

fn wait_idle(
    session: &WorkerSession,
    terminal: Option<&Value>,
    deadline: Instant,
) -> Result<(), String> {
    let expected_job = terminal.and_then(|terminal| terminal["worker_job_id"].as_str());
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Electronic Load Worker idle status could not be confirmed within the action deadline".into());
        }
        if let Some(status) = session.job_status(remaining.min(Duration::from_millis(300)))? {
            if status["worker_state"] != "running" || !status["fatal_error"].is_null() {
                return Err("Electronic Load Worker cannot accept another command".into());
            }
            if status["active_job"].is_null()
                && expected_job.is_none_or(|id| status["last_job"]["worker_job_id"] == id)
            {
                if let Some(expected) = terminal
                    && ["job_id", "command", "state", "ok", "result", "error"]
                        .iter()
                        .any(|key| status["last_job"][*key] != expected[*key])
                {
                    return Err(
                        "Electronic Load Worker terminal conflicts with its idle status snapshot"
                            .into(),
                    );
                }
                return Ok(());
            }
            if status["active_job"].is_object()
                && status["active_job"]["worker_job_id"].as_str() != expected_job
            {
                return Err("Electronic Load Worker reported an unexpected active job".into());
            }
        }
        thread::sleep(remaining.min(Duration::from_millis(20)));
    }
}

fn configured_executable(config: &Config) -> Result<&Path, String> {
    let tool = ToolId::electronicload();
    let executable = config
        .executable_path(&tool)
        .ok_or("Electronic Load executable is not configured")?;
    super::probe_existing_worker_integration(executable, &tool)?;
    Ok(executable)
}

#[derive(serde::Serialize)]
pub struct Discovery {
    pub resources: Vec<DiscoveredResource>,
    pub probe_errors: Vec<Value>,
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct DiscoveredResource {
    pub resource: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub canonical_model: Option<String>,
    pub model_id: Option<String>,
    pub transport: Option<String>,
    pub backend: String,
    pub identity_status: String,
    pub product_supported: Option<bool>,
}

pub fn discover(config: &Config) -> Result<Discovery, String> {
    let executable = configured_executable(config)?;
    let result = cli_result(
        executable,
        "list-resources",
        &["--live-only", "--include-asrl"],
    )
    .map_err(|error| {
        if error.contains("argument_error") && error.contains("--include-asrl") {
            format!("Update Electronic Load to a version supporting --include-asrl: {error}")
        } else {
            error
        }
    })?;
    let resources = result["resources"]
        .as_array()
        .ok_or("Missing Electronic Load resource list")?;
    if result["backend"] != "system"
        || result["live_only"] != true
        || result["count"].as_u64() != Some(resources.len() as u64)
    {
        return Err("Invalid Electronic Load resource results".into());
    }
    let probe_errors = result["probe_errors"]
        .as_array()
        .filter(|items| {
            items
                .iter()
                .all(|item| nonempty(&item["resource"]) && nonempty(&item["code"]))
        })
        .ok_or("Invalid Electronic Load probe diagnostics")?
        .clone();
    let mut rows = Vec::new();
    for value in resources {
        let row: DiscoveredResource = serde_json::from_value(value.clone())
            .map_err(|error| format!("Invalid Electronic Load resource: {error}"))?;
        let Some(transport) = live_transport(&row.resource) else {
            continue;
        };
        if row.backend == "system"
            && row.transport.as_deref() == Some(transport)
            && row.identity_status == "identified"
            && row.product_supported.is_some()
            && (row.product_supported != Some(true) || valid_identity(value))
        {
            rows.push(row);
        }
    }
    Ok(Discovery {
        resources: rows,
        probe_errors,
    })
}

pub fn identify_resource(
    config: &Config,
    resource: &str,
) -> Result<crate::config::ResourceIdentity, String> {
    let transport =
        live_transport(resource).ok_or("Select a USB or ASRL INSTR Electronic Load resource")?;
    let executable = configured_executable(config)?;
    let result = cli_result(executable, "identify", &["--resource", resource])?;
    if !valid_identity(&result) {
        return Err(format!(
            "Electronic Load identify returned malformed or unconfirmed result: {result}"
        ));
    }
    if result["backend"] != "system"
        || result["identity_status"] != "identified"
        || result["product_supported"] != true
        || result["transport"] != transport
        || (transport == "asrl" && result["resource"] != resource)
    {
        return Err("Electronic Load identity or System VISA connection is unsupported".into());
    }
    let model = result["model_id"].as_str().expect("validated identity");
    probe_capabilities(executable, model)?;
    Ok(crate::config::ResourceIdentity {
        manufacturer: result["manufacturer"].as_str().map(str::to_owned),
        model: result["model"].as_str().map(str::to_owned),
        model_id: Some(model.to_owned()),
        ..Default::default()
    })
}

fn cli_result(executable: &Path, command: &str, args: &[&str]) -> Result<Value, String> {
    let output = run_output_with_timeout(
        executable,
        [command, "--json"].into_iter().chain(args.iter().copied()),
        Duration::from_secs(60),
    )
    .map_err(|error| format!("Electronic Load {command} failed: {error:?}"))?;
    let response: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("Invalid Electronic Load {command} JSON: {error}"))?;
    if !output.status.success()
        || response["ok"] != true
        || response["command"] != command
        || response["mode"] != "live"
        || !response["result"].is_object()
    {
        return Err(format!(
            "Electronic Load {command} failed: {}",
            response["error"]
        ));
    }
    Ok(response["result"].clone())
}

/// Bounded, read-only Worker simulation diagnostic; never opens a Live resource.
pub fn run_worker_smoke(
    executable: &Path,
    startup_timeout: Duration,
    operation_timeout: Duration,
    shutdown_timeout: Duration,
) -> Result<(), String> {
    let mode = ExecutionMode::Simulate;
    let manifest = super::probe_existing_worker_integration(executable, &ToolId::electronicload())?;
    let spec = launch_spec(executable, mode, None, SIMULATION_MODEL)?.with_manifest(manifest);
    let mut load = ForegroundLoad::prepare(&spec, mode)?;
    let session =
        crate::worker::start_worker(&spec, startup_timeout).map_err(|error| error.to_string())?;
    let operation = load
        .identify(&session, operation_timeout)
        .and_then(|()| load.submit(&session, "measure", &json!({}), operation_timeout))
        .map(|_| ());
    let shutdown = session.shutdown(shutdown_timeout);
    match (operation, shutdown) {
        (Ok(()), Ok(exit)) if exit.success() => Ok(()),
        (Ok(()), Ok(exit)) => Err(format!("Electronic Load Worker exited with {exit}")),
        (Ok(()), Err(error)) => Err(format!("Worker shutdown failed: {error}")),
        (Err(error), Ok(exit)) if exit.success() => Err(error),
        (Err(error), Ok(exit)) => Err(format!("{error}. Worker exited with {exit}")),
        (Err(error), Err(shutdown)) => Err(format!("{error}. Worker shutdown failed: {shutdown}")),
    }
}

pub fn settings_operation(
    config: &Config,
    id: &ToolInstanceId,
    mode: ExecutionMode,
    command: &str,
    confirm: bool,
    timeout: Duration,
) -> Result<Value, String> {
    let args = match (command, confirm) {
        ("protection-status" | "average-status" | "von-status", false) => json!({}),
        ("protection-clear", true) => json!({"confirm":true}),
        _ => return Err("Unsupported or unconfirmed Electronic Load settings operation".into()),
    };
    let executable = config
        .executable_path(&ToolId::electronicload())
        .ok_or("Electronic Load executable is not configured")?;
    let resource = config
        .live_resource(id)
        .map(|resource| (resource, config.live_backend(id)));
    let model = saved_model(config, id, mode)?;
    let manifest = super::probe_existing_worker_integration(executable, &ToolId::electronicload())?;
    let spec = launch_spec(executable, mode, resource, model)?.with_manifest(manifest);
    let mut load = ForegroundLoad::prepare(&spec, mode)?;
    let session = crate::worker::start_worker(&spec, timeout).map_err(|error| error.to_string())?;
    let result = load
        .identify(&session, timeout)
        .and_then(|()| load.submit(&session, command, &args, timeout));
    let stop = session
        .shutdown(timeout)
        .map_err(|error| error.to_string())
        .and_then(|exit| {
            exit.success()
                .then_some(())
                .ok_or_else(|| format!("Electronic Load Worker exited with {exit}"))
        });
    match (result, stop) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Err(shutdown)) => Err(format!("{error}. Worker shutdown failed: {shutdown}")),
        (Ok(value), Err(shutdown)) => Err(format!(
            "Worker shutdown failed: {shutdown}. Operation evidence: {value}"
        )),
        (Err(error), Ok(())) => Err(error),
    }
}

pub(crate) fn saved_model<'a>(
    config: &'a Config,
    id: &ToolInstanceId,
    mode: ExecutionMode,
) -> Result<&'a str, String> {
    if mode == ExecutionMode::Simulate {
        return Ok(SIMULATION_MODEL);
    }
    config
        .live_resource_identities()
        .get(id.as_str())
        .and_then(|identity| identity.model_id.as_deref())
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| format!("{id} has no confirmed Electronic Load model"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPS: &str = include_str!("../../tests/fixtures/electronicload/capabilities.json");

    #[test]
    fn capabilities_validate_setup_metadata() {
        let caps: Value = serde_json::from_str(CAPS).unwrap();
        assert!(validate_capabilities(&caps, SIMULATION_MODEL).is_ok());
        for field in ["software_current_enabled", "explicit_confirmation_required"] {
            let mut missing = caps.clone();
            let protection = missing["protection"].as_object_mut().unwrap();
            protection.remove(field);
            assert!(validate_capabilities(&missing, SIMULATION_MODEL).is_err());
        }
        let mut invalid = caps.clone();
        invalid["protection"]["software_current_enabled"]["type"] = json!("number");
        assert!(validate_capabilities(&invalid, SIMULATION_MODEL).is_err());

        let mut invalid = caps.clone();
        invalid["protection"]["explicit_confirmation_required"] = json!(false);
        assert!(validate_capabilities(&invalid, SIMULATION_MODEL).is_err());

        let mut invalid = caps;
        invalid["average"]["count"]["maximum"] = Value::Null;
        invalid["average"]["count"]["maximum_source"] = json!("instrument");
        assert!(validate_capabilities(&invalid, SIMULATION_MODEL).is_err());
    }

    #[test]
    fn setting_results_validate_mode_specific_confirmation_evidence() {
        let sim = ExecutionMode::Simulate;
        let live = ExecutionMode::Live;
        let args = json!({});
        let caps: Value = serde_json::from_str(CAPS).unwrap();
        for (command, short, alias, setpoint, raw_range) in [
            ("set-cc", "CURR", "CURRENT", "current_a", "range_readback_a"),
            ("set-cv", "VOLT", "VOLTAGE", "voltage_v", "range_readback_v"),
            (
                "set-cr",
                "RES",
                "RESISTANCE",
                "resistance_ohm",
                "range_readback_ohm",
            ),
            ("set-cw", "POW", "POWER", "power_w", ""),
            (
                "set-cr-led",
                "RES",
                "RESISTANCE",
                "resistance_ohm",
                "range_readback_ohm",
            ),
        ] {
            let mut result = json!({"input_state":"OFF","function_mode":"FIX","function":short});
            result[setpoint] = json!(1.0);
            if command != "set-cw" {
                result["range"] = json!("low");
                result[raw_range] = json!(3.0);
            }
            if matches!(command, "set-cr" | "set-cr-led") {
                result["fixed_cr"] = json!(true);
                result["led_enabled"] = json!(command == "set-cr-led");
                result["vdrop_v"] = json!("1.0");
            }
            if command == "set-cv" {
                result["range_auto"] = json!(false);
            }
            assert!(validate_result(command, &args, &result, live, &caps).is_ok());
            result["function_mode"] = json!("FIXED");
            assert!(validate_result(command, &args, &result, live, &caps).is_ok());
            result["function"] = json!(alias);
            assert!(validate_result(command, &args, &result, live, &caps).is_ok());
            result["function"] = json!("UNKNOWN");
            assert!(validate_result(command, &args, &result, live, &caps).is_err());
            result["function"] = json!(short);
            result["function_mode"] = json!("LIST");
            assert!(validate_result(command, &args, &result, live, &caps).is_err());
            result["function_mode"] = json!("FIX");
            if command != "set-cw" {
                for invalid in [json!(-1.0), json!("3"), Value::Null] {
                    result[raw_range] = invalid;
                    assert!(validate_result(command, &args, &result, live, &caps).is_err());
                }
                result[raw_range] = json!(3.0);
            }
            if command == "set-cv" {
                result.as_object_mut().unwrap().remove("range_auto");
                assert!(validate_result(command, &args, &result, sim, &caps).is_ok());
                assert!(validate_result(command, &args, &result, live, &caps).is_err());
                result["range_auto"] = json!(true);
                assert!(validate_result(command, &args, &result, live, &caps).is_err());
            }
        }

        let mut von = json!({"threshold_v":"1.0","latch":"off"});
        assert!(validate_result("set-von", &args, &von, sim, &caps).is_ok());
        assert!(validate_result("von-status", &args, &von, live, &caps).is_ok());
        assert!(validate_result("set-von", &args, &von, live, &caps).is_err());
        von["input_state"] = json!("ON");
        assert!(validate_result("set-von", &args, &von, live, &caps).is_err());
        assert!(validate_result("von-status", &args, &von, live, &caps).is_ok());
        von["input_state"] = json!("OFF");
        assert!(validate_result("set-von", &args, &von, live, &caps).is_ok());

        for mode in [sim, live] {
            for command in ["set-average", "average-status"] {
                for (count, valid) in [(1, false), (2, true), (16, true), (17, false)] {
                    let result = json!({"average_count":count});
                    assert_eq!(
                        validate_result(command, &args, &result, mode, &caps).is_ok(),
                        valid,
                        "{command}: {count}"
                    );
                }
            }
        }
    }

    #[test]
    fn readback_validates_mode_specific_range_evidence() {
        let sim = ExecutionMode::Simulate;
        let live = ExecutionMode::Live;
        let fixed = json!({
            "active_mode":"fixed", "function_mode":"FIX", "function":"CC",
            "transient_enabled":false, "input_state":"OFF", "short_state":"OFF",
            "configuration":{"current_a":1.0,"range":"low","range_readback_a":3.0}
        });
        let mut value = fixed.clone();
        assert!(readback(&value, sim));
        for invalid in [json!(-1.0), json!("3"), Value::Null] {
            value["configuration"]["range_readback_a"] = invalid;
            assert!(!readback(&value, sim));
        }
        value["configuration"]
            .as_object_mut()
            .unwrap()
            .remove("range_readback_a");
        assert!(!readback(&value, sim));
        value["configuration"]["range"] = Value::Null;
        assert!(!readback(&value, sim));
        // An unnamed LIVE range is valid with the actual numeric observation.
        value["configuration"]["range_readback_a"] = json!(3.0);
        assert!(readback(&value, live));
        value["configuration"]["range_readback_a"] = json!(-1.0);
        assert!(!readback(&value, live));

        value["function"] = json!("CV");
        value["configuration"] = json!({
            "voltage_v":2.0,"range":"low","range_readback_v":18.0
        });
        assert!(!readback(&value, sim));
        value["configuration"]["range_auto"] = json!("false");
        assert!(!readback(&value, sim));
        for auto in [true, false] {
            value["configuration"]["range_auto"] = json!(auto);
            assert!(readback(&value, sim));
        }

        value["function"] = json!("CR");
        value["configuration"] = json!({
            "resistance_ohm":10.0,"range":"low","range_readback_ohm":10.0
        });
        assert!(!readback(&value, sim));
        value["configuration"]["led_enabled"] = json!(0);
        assert!(!readback(&value, sim));
        value["configuration"]["led_enabled"] = json!(false);
        assert!(readback(&value, sim));
        value["configuration"]["led_enabled"] = json!(true);
        assert!(!readback(&value, sim));
        value["configuration"]["vdrop_v"] = json!("1.0");
        assert!(readback(&value, sim));
        value["configuration"]["vdrop_v"] = json!(1.0);
        assert!(!readback(&value, sim));

        value["function"] = json!("CW");
        value["configuration"] = json!({"power_w":1.0,"range":"low"});
        assert!(!readback(&value, sim));
        value["configuration"]["range"] = Value::Null;
        assert!(readback(&value, sim));

        value = fixed;
        value["active_mode"] = json!("transient");
        value["transient_enabled"] = json!(true);
        value["configuration"] = json!({
            "transient_mode":"continuous","level_a_a":1.0,"level_b_a":2.0
        });
        assert!(!readback(&value, sim));
        value["configuration"]["range"] = json!("high");
        assert!(readback(&value, sim));
        assert!(!readback(&value, live));
        value["configuration"]["range_readback"] = json!(3.0);
        assert!(readback(&value, live));
        value["configuration"]["range_readback"] = json!(-1.0);
        assert!(!readback(&value, sim));
        value["configuration"]["range"] = Value::Null;
        assert!(!readback(&value, sim));
        value["configuration"]["range_readback"] = json!(3.0);
        assert!(readback(&value, sim));

        value["active_mode"] = json!("list");
        value["function_mode"] = json!("LIST");
        value["transient_enabled"] = json!(false);
        value["configuration"] = json!({"range":null,"step_count":2,"repeat_count":1});
        assert!(!readback(&value, sim));
        value["configuration"]["range_readback_a"] = json!(3.0);
        assert!(readback(&value, sim));
        value["configuration"]["range"] = json!("low");
        assert!(readback(&value, sim));
        value["configuration"]["range_readback_a"] = json!(-1.0);
        assert!(!readback(&value, sim));
        value["configuration"]
            .as_object_mut()
            .unwrap()
            .remove("range_readback_a");
        assert!(readback(&value, sim));
        assert!(!readback(&value, live));
    }
}
