//! Wavegen foreground jobs. Instrument policy and readback tolerances belong to Wavegen.
mod actions;
mod results;
mod runtime;
pub(crate) use actions::validate_action;
pub(crate) use runtime::{ForegroundWavegen, PendingCleanup};
pub use runtime::{authorize_live_writes, run_worker_smoke};

use crate::{
    config::{Config, ResourceIdentity, VisaBackend},
    manifest::ToolManifest,
    process::run_output_with_timeout,
    run::ExecutionMode,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    worker::WorkerLaunchSpec,
};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

pub const SIMULATION_MODEL: &str = crate::simulation_model::WAVEGEN_DEFAULT_ID;
const COMMANDS: &[&str] = &[
    "identify",
    "status",
    "dual-channel-status",
    "readback-waveform",
    "readback-output",
    "readback-advanced",
    "readback-sync",
    "configure-sine",
    "configure-square",
    "configure-ramp",
    "configure-triangle",
    "configure-pulse",
    "configure-dc",
    "configure-noise",
    "configure-prbs",
    "configure-sine-sweep",
    "configure-square-sweep",
    "configure-ramp-sweep",
    "configure-triangle-sweep",
    "configure-sine-list-sweep",
    "configure-square-list-sweep",
    "configure-ramp-list-sweep",
    "configure-triangle-list-sweep",
    "configure-output",
    "output",
    "configure-sync",
    "sync-output",
    "trigger",
    "phase-sync",
];

pub(super) fn validate_manifest(manifest: &ToolManifest) -> Result<(), String> {
    if manifest.tool_id() != &ToolId::wavegen()
        || manifest
            .feature("common.async_jobs")
            .is_none_or(|v| v["contract_version"] != 1)
    {
        return Err("Wavegen requires common.async_jobs v1".into());
    }
    for command in COMMANDS {
        if manifest.command_kind(command) != Some("async_job") {
            return Err(format!(
                "Wavegen Manifest requires commands.{command}.kind = async_job"
            ));
        }
    }
    Ok(())
}

pub fn validate_integration(executable: &Path, manifest: &ToolManifest) -> Result<(), String> {
    super::validate_existing_worker_integration(&ToolId::wavegen(), manifest)?;
    capabilities(executable, SIMULATION_MODEL).map(|_| ())
}

pub(crate) fn channels(model: &str) -> Result<u64, String> {
    match model {
        "keysight-33510b" | SIMULATION_MODEL => Ok(2),
        "keysight-33521b" => Ok(1),
        _ => Err(format!("Unsupported Wavegen model {model}")),
    }
}

fn choices(list: &Value, required: &str) -> bool {
    list.as_array().is_some_and(|items| {
        items.iter().any(|v| v == required)
            && items
                .iter()
                .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
    })
}

pub fn capabilities(executable: &Path, model: &str) -> Result<Value, String> {
    let count = channels(model)?;
    let output = run_output_with_timeout(
        executable,
        ["capabilities", "--model", model, "--json"],
        Duration::from_secs(10),
    )
    .map_err(|e| format!("Wavegen Capability query failed: {e:?}"))?;
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid Wavegen Capability JSON: {e}"))?;
    let meta = &data["settings_metadata"];
    if !output.status.success()
        || data["event"] != "capabilities"
        || data["schema_version"] != 2
        || data["tool_id"] != "wavegen"
        || data["selection"]["requested_model"] != model
        || data["model"]["model_id"] != model
        || data["capabilities"]["channel_count"] != count
        || !meta["waveforms"].as_array().is_some_and(|a| {
            !a.is_empty()
                && a.iter().all(|wave| {
                    wave.as_str().is_some_and(|w| {
                        meta["advanced_modes_by_waveform"][w]
                            .as_array()
                            .is_some_and(|values| values.iter().all(Value::is_string))
                    })
                })
        })
        || !choices(&meta["waveforms"], "sine")
        || !choices(&meta["modulation_shapes"], "sine")
        || !meta["parameter_choices"]["source_channel"]
            .as_array()
            .is_some_and(|channels| {
                channels.len() == count as usize
                    && (1..=count).all(|n| channels.iter().any(|v| v == n))
            })
        || ![
            ("waveform_load", "50"),
            ("polarity", "normal"),
            ("prbs_pattern", "PN7"),
            ("sync_mode", "normal"),
        ]
        .iter()
        .all(|(key, default)| choices(&meta["parameter_choices"][*key], default))
        || !["counted_burst", "sweep", "list_sweep"]
            .iter()
            .all(|k| choices(&meta["trigger_sources"][*k], "immediate"))
        || !meta["parameter_units"]
            .as_object()
            .is_some_and(|o| o.values().all(Value::is_string))
        || !meta["advanced_modes_by_waveform"].is_object()
        || !meta["operations"].is_object()
        || !meta["parameter_choices"].is_object()
        || !meta["limits"]["frequency_hz"]
            .as_array()
            .is_some_and(|a| a.len() == 2 && a.iter().all(Value::is_number))
        || !meta["limits"]["ramp_triangle_max_frequency_hz"].is_number()
        || !meta["trigger_sources"].is_object()
    {
        return Err(format!(
            "Missing or incompatible Wavegen Capability for {model}"
        ));
    }
    Ok(data)
}

/// Fixed channel choices shared by runtime capability checks and explicit
/// Simulation draft validation. The caller validates the action shape first.
pub(crate) fn channel_conflict(count: u64, args: &Value) -> Option<&'static str> {
    if count >= 2 {
        None
    } else if args["channel"] == 2 || args["channel"] == "all" {
        Some("channel")
    } else if args["source_channel"] == 2 {
        Some("source_channel")
    } else {
        None
    }
}

pub(crate) fn validate_capability(
    action: &str,
    args: &Value,
    caps: &Value,
    mode: ExecutionMode,
) -> Result<(), String> {
    let cmd = actions::command(action, args);
    let meta = &caps["settings_metadata"];
    let count = caps["capabilities"]["channel_count"]
        .as_u64()
        .ok_or("Missing Wavegen channel count")?;
    // Include the queries performed implicitly before the first control.
    let initial = match action {
        "readback" | "status" => None,
        "set-sync" | "sync-on" | "sync-off" => Some("readback-sync"),
        _ => Some("status"),
    };
    for name in ["identify", &cmd].into_iter().chain(initial) {
        let op = &meta["operations"][name];
        if (mode == ExecutionMode::Simulate && op["simulate"] != true)
            || (mode == ExecutionMode::Live
                && (meta["product_live_model"] != true || op["product_live"] != "admitted"))
        {
            return Err(format!("Wavegen {name} unavailable in {mode}"));
        }
    }
    if channel_conflict(count, args).is_some() {
        return Err("Wavegen model only supports CH1".into());
    }
    let offered = |field: &str, selected: &str, items: &Value| {
        if items
            .as_array()
            .is_some_and(|values| values.iter().any(|v| v == selected))
        {
            Ok(())
        } else {
            Err(format!("Wavegen {field} does not support {selected}"))
        }
    };
    let choices = &meta["parameter_choices"];
    for (field, key) in [
        ("polarity", "polarity"),
        ("mode", "sync_mode"),
        ("pattern", "prbs_pattern"),
    ] {
        if let Some(value) = args[field].as_str() {
            offered(field, value, &choices[key])?;
        }
    }
    let restrictions = &meta["product_live_parameter_restrictions"];
    if mode == ExecutionMode::Live && restrictions.is_object() {
        if matches!(action, "sync-on" | "sync-off") {
            offered(
                "sync_output",
                if action == "sync-on" { "on" } else { "off" },
                &restrictions["sync_output"],
            )?;
        }
        if args.get("trigger_delay_s").is_some() && restrictions["explicit_trigger_delay"] != true {
            return Err("Wavegen explicit trigger delay unavailable in Live".into());
        }
    }
    if action != "set-waveform" {
        return Ok(());
    }
    let wave = args["waveform"]
        .as_str()
        .ok_or("Missing Wavegen waveform")?;
    let advanced = match args["advanced_mode"].as_str() {
        Some("counted" | "gated") => "burst",
        Some("am") if args["am_type"] == "dssc" => "am-dssc",
        other => other.unwrap_or("cw"),
    };
    if !meta["waveforms"]
        .as_array()
        .is_some_and(|v| v.contains(&args["waveform"]))
        || (advanced != "cw"
            && !meta["advanced_modes_by_waveform"][wave]
                .as_array()
                .is_some_and(|v| v.iter().any(|m| m == advanced)))
    {
        return Err(format!(
            "Wavegen Capability does not allow {wave}/{advanced}"
        ));
    }
    let selected = args["advanced_mode"].as_str().unwrap_or("cw");
    let source = args["trigger_source"].as_str().unwrap_or("immediate");
    let group = match selected {
        "counted" => Some("counted_burst"),
        "sweep" => Some("sweep"),
        "list-sweep" => Some("list_sweep"),
        _ => None,
    };
    if let Some(group) = group {
        offered("trigger_source", source, &meta["trigger_sources"][group])?;
    }
    if mode == ExecutionMode::Live && restrictions.is_object() {
        if selected == "sweep" {
            offered(
                "trigger_source",
                source,
                &restrictions["sweep_trigger_sources"],
            )?;
        }
        if matches!(selected, "am" | "fm" | "pm" | "pwm" | "sum") {
            offered(
                "shape",
                args["shape"].as_str().unwrap_or("sine"),
                &restrictions["modulation_shape"],
            )?;
            offered("source", "internal", &restrictions["modulation_source"])?;
        }
    }
    if matches!(selected, "am" | "fm" | "pm" | "pwm" | "sum") {
        offered(
            "shape",
            args["shape"].as_str().unwrap_or("sine"),
            &meta["modulation_shapes"],
        )?;
    }
    offered(
        "load",
        args["load"].as_str().unwrap_or("50"),
        &choices["waveform_load"],
    )?;
    let limits = &meta["limits"];
    let voltage = &limits["voltage_by_load"][args["load"].as_str().unwrap_or("50")];
    let limit = |key: &str| {
        limits[key]
            .as_f64()
            .ok_or_else(|| format!("Missing Wavegen limit for {key}"))
    };
    if let Some(bandwidth) = args["bandwidth_hz"].as_f64()
        && bandwidth
            > caps["capabilities"]["max_sine_square_pulse_noise_frequency_hz"]
                .as_f64()
                .ok_or("Missing Wavegen bandwidth limit")?
    {
        return Err("Wavegen bandwidth_hz exceeds model limit".into());
    }
    if let Some(width) = args["pulse_width_s"].as_f64()
        && width < limit("pulse_min_width_s")?
    {
        return Err("Wavegen pulse_width_s below minimum".into());
    }
    if let Some(rate) = args["frequency_hz"]
        .as_f64()
        .or_else(|| args["bit_rate_bps"].as_f64())
        && selected == "counted"
        && ((matches!(source, "immediate" | "timer")
            && rate < limit("counted_burst_min_timed_carrier_rate_hz")?)
            || (matches!(wave, "sine" | "square")
                && rate > limit("counted_burst_max_sine_square_frequency_hz")?))
    {
        return Err("Wavegen counted burst carrier rate outside model limits".into());
    }
    if let Some(points) = args["frequencies_hz"].as_array() {
        let bounds = &limits["list_points"];
        if !matches!((bounds[0].as_u64(),bounds[1].as_u64()), (Some(min),Some(max)) if (min..=max).contains(&(points.len() as u64)))
        {
            return Err("Wavegen frequency list length outside model limits".into());
        }
    }
    if ["high_level_v", "low_level_v", "amplitude_vpp"]
        .iter()
        .any(|key| args[*key].is_number())
    {
        let peak = voltage["peak_limit_v"]
            .as_f64()
            .ok_or("Missing Wavegen peak voltage limit")?;
        for name in ["high_level_v", "low_level_v"] {
            if args[name].as_f64().is_some_and(|n| n.abs() > peak) {
                return Err(format!("Wavegen {name} exceeds peak voltage {peak} V"));
            }
        }
        if let Some(amplitude) = args["amplitude_vpp"].as_f64()
            && args["offset_v"].as_f64().unwrap_or(0.).abs() + amplitude / 2. > peak
        {
            return Err(format!(
                "Wavegen amplitude and offset exceed peak voltage {peak} V"
            ));
        }
    }
    // Match the Tool's decimal inputs at the exact lower bound and delay grid.
    let decimal = |n: f64| {
        Decimal::from_str_exact(&n.to_string())
            .map_err(|_| format!("Wavegen value {n} exceeds decimal precision"))
    };
    if let (Some(high), Some(low)) = (args["high_level_v"].as_f64(), args["low_level_v"].as_f64()) {
        let min = voltage["amplitude_vpp"][0]
            .as_f64()
            .ok_or("Missing Wavegen minimum amplitude")?;
        // A tiny level outside Decimal's scale cannot cancel a level near
        // the model's minimum. Preserve the ordinary comparison in that case.
        let below_min = match (decimal(high), decimal(low)) {
            (Ok(h), Ok(l)) => h.checked_sub(l).ok_or("Wavegen amplitude overflow")? < decimal(min)?,
            _ => high - low < min,
        };
        if high <= low || below_min {
            return Err("Wavegen high and low levels require a valid positive amplitude".into());
        }
    }
    if let Some(delay) = args["trigger_delay_s"].as_f64()
        && limits.get("trigger_delay_step_s").is_some()
    {
        let step = limit("trigger_delay_step_s")?;
        if step <= 0. || !(decimal(delay)? % decimal(step)?).is_zero() {
            return Err(format!(
                "Wavegen trigger_delay_s requires increments of {step} s"
            ));
        }
    }
    if let (Some(frequency), Some(deviation)) =
        (args["frequency_hz"].as_f64(), args["deviation_hz"].as_f64())
    {
        let max = if matches!(wave, "ramp" | "triangle") {
            limit("ramp_triangle_max_frequency_hz")?
        } else {
            limits["frequency_hz"][1]
                .as_f64()
                .ok_or("Missing Wavegen frequency limit")?
        };
        if deviation > frequency
            || frequency + deviation > max + limit("fm_upper_frequency_margin_hz")?
        {
            return Err("Wavegen FM deviation outside carrier limits".into());
        }
    }
    for (field, value) in args.as_object().ok_or("Expected Wavegen arguments")? {
        let range = match field.as_str() {
            "frequency_hz" | "start_frequency_hz" | "stop_frequency_hz" | "frequencies_hz" => {
                &limits["frequency_hz"]
            }
            "modulation_frequency_hz" => {
                &limits["modulation_frequency_hz_by_shape"]
                    [args["shape"].as_str().unwrap_or("sine")]
            }
            "hop_frequency_hz" => &limits["fsk_hop_frequency_hz"],
            "rate_hz" => {
                &limits[if advanced == "fsk" {
                    "fsk_rate_hz"
                } else {
                    "bpsk_rate_hz"
                }]
            }
            "leading_edge_s" | "trailing_edge_s" => &limits["edge_time_s"],
            "bit_rate_bps" => &limits["prbs_bit_rate_bps"],
            "amplitude_vpp" | "offset_v" | "voltage_v" => &voltage[field],
            "depth_percent" => &limits["am_depth_percent"],
            "deviation_hz" => &limits["fm_deviation_hz"],
            "deviation_deg" => &limits["pm_deviation_deg"],
            "phase_shift_deg" => &limits["bpsk_phase_shift_deg"],
            "deviation_s" => &limits["pwm_deviation_s"],
            "amplitude_percent" => &limits["sum_amplitude_percent"],
            "count" => &limits["burst_count"],
            "period_s" => &limits["burst_period_s"],
            "start_phase_deg" => &limits["phase_deg"],
            "dwell_s" => &limits["list_dwell_s"],
            "sweep_time_s" => {
                &limits["sweep_time_s_by_spacing"][args["spacing"].as_str().unwrap_or_default()]
            }
            _ => &limits[field],
        };
        if (value.is_number() || value.is_array())
            && !matches!(
                field.as_str(),
                "channel" | "high_level_v" | "low_level_v" | "pulse_width_s" | "bandwidth_hz"
            )
            && (!range[0].is_number() || !range[1].is_number())
        {
            return Err(format!("Missing Wavegen limit for {field}"));
        }
        if let (Some(min), Some(mut max)) = (range[0].as_f64(), range[1].as_f64()) {
            if matches!(wave, "triangle" | "ramp")
                && matches!(
                    field.as_str(),
                    "frequency_hz"
                        | "start_frequency_hz"
                        | "stop_frequency_hz"
                        | "frequencies_hz"
                        | "hop_frequency_hz"
                )
            {
                max = limits["ramp_triangle_max_frequency_hz"]
                    .as_f64()
                    .ok_or("Missing ramp/triangle frequency limit")?;
            }
            let values = value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or(std::slice::from_ref(value));
            if values
                .iter()
                .filter_map(Value::as_f64)
                .any(|n| n < min || n > max)
            {
                return Err(format!("Wavegen {field} outside {min}–{max} for {wave}"));
            }
        }
    }
    Ok(())
}

pub(crate) fn backend_name(backend: VisaBackend) -> &'static str {
    match backend {
        VisaBackend::System => "system",
        VisaBackend::Py => "@py",
    }
}
pub(crate) fn transport(
    resource: &str,
    backend: VisaBackend,
    model: Option<&str>,
) -> Result<&'static str, String> {
    if let Some(model) = model {
        channels(model)?;
    }
    let prefix = resource
        .trim()
        .split_once("::")
        .map_or("", |(s, _)| s)
        .trim_end_matches(|c: char| c.is_ascii_digit());
    if prefix.eq_ignore_ascii_case("USB") && backend == VisaBackend::System {
        Ok("usb")
    } else if prefix.eq_ignore_ascii_case("TCPIP")
        && !(backend == VisaBackend::Py && model == Some("keysight-33512b"))
    {
        Ok("tcpip")
    } else {
        Err("Wavegen requires System USB/LAN or @py LAN with 33510B/33521B".into())
    }
}

pub(crate) fn saved_target<'a>(
    config: &'a Config,
    id: &ToolInstanceId,
) -> Result<(&'a str, VisaBackend, &'a str), String> {
    let resource = config
        .live_resource(id)
        .ok_or("Missing Wavegen Live resource")?;
    let backend = config.live_backend(id);
    let model = config
        .live_resource_identities()
        .get(id.as_str())
        .and_then(|i| i.model_id.as_deref())
        .ok_or("Identify the Wavegen Live resource first")?;
    transport(resource, backend, Some(model))?;
    Ok((resource, backend, model))
}

pub fn identify_resource(
    executable: &Path,
    resource: &str,
    backend: VisaBackend,
) -> Result<ResourceIdentity, String> {
    let expected = transport(resource, backend, None)?;
    let output = run_output_with_timeout(
        executable,
        [
            "identify",
            "--resource",
            resource,
            "--backend",
            backend_name(backend),
            "--json",
        ],
        Duration::from_secs(30),
    )
    .map_err(|e| format!("Wavegen Identify failed: {e:?}"))?;
    let data: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid Wavegen Identify JSON: {e}"))?;
    if !output.status.success()
        || data["success"] != true
        || data["model_supported"] != true
        || data["backend"] != backend_name(backend)
        || data["transport"] != expected
        || data["simulated"] == true
        || data.get("resource").is_some_and(|v| v != resource)
    {
        return Err(format!(
            "Wavegen Identify did not confirm a supported device: {}",
            data["error"]
        ));
    }
    let field = |key: &str| {
        data[key]
            .as_str()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("Missing Wavegen {key}"))
    };
    let model = field("canonical_model_id")?;
    transport(resource, backend, Some(model))?;
    Ok(ResourceIdentity {
        model_id: Some(model.into()),
        manufacturer: Some(field("manufacturer")?.into()),
        model: Some(field("model")?.into()),
        serial: data["serial"].as_str().map(str::to_owned),
        identity: None,
    })
}

pub(crate) fn launch_spec(
    executable: &Path,
    live: Option<(&str, VisaBackend, &str)>,
) -> WorkerLaunchSpec {
    launch_spec_for_model(executable, live, SIMULATION_MODEL)
}
pub(crate) fn launch_spec_for_model(
    executable: &Path,
    live: Option<(&str, VisaBackend, &str)>,
    simulation_model: &str,
) -> WorkerLaunchSpec {
    let mut args = vec!["worker", "--mode", "simulate", "--control-port", "0"];
    let context = if let Some((resource, backend, model)) = live {
        args[2] = "live";
        args.extend(["--resource", resource, "--backend", backend_name(backend)]);
        json!({"mode":"live","expected_model_id":model})
    } else {
        json!({"mode":"simulate","planning_model_id":simulation_model})
    };
    WorkerLaunchSpec::new(executable, args).with_per_command_context(context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{manifest::parse_manifest, template::Template};

    #[test]
    fn wavegen_requires_only_used_async_commands() {
        let mut doc = json!({"event":"tool_manifest","schema_version":2,"tool_id":"wavegen","tool_version":"fixture",
            "worker_protocol":{"compatibility_policy":"v3-only","schema_versions":[3]},
            "execution":{"model":"multi_job","context_binding":"per_command"},"features":{"common.async_jobs":{"contract_version":1}}});
        let compatible = |doc: &Value| {
            parse_manifest(&doc.to_string(), &ToolId::wavegen())
                .is_ok_and(|manifest| validate_manifest(&manifest).is_ok())
        };
        assert!(!compatible(&doc));
        for cmd in COMMANDS {
            doc["commands"][*cmd] = json!({"kind":"async_job"});
        }
        assert!(compatible(&doc));
        doc["commands"]["trigger"]["kind"] = json!("control");
        assert!(!compatible(&doc));
        doc["commands"].as_object_mut().unwrap().remove("trigger");
        assert!(!compatible(&doc));
    }

    #[test]
    fn wavegen_model_and_backend_admission() {
        for (model, count, max) in [
            ("keysight-33510b", 2, 20000000),
            (SIMULATION_MODEL, 2, 20000000),
            ("keysight-33521b", 1, 30000000),
        ] {
            assert_eq!(channels(model), Ok(count));
            assert_eq!(
                transport("USB0::device::INSTR", VisaBackend::System, Some(model)).unwrap(),
                "usb"
            );
            assert!(transport("USB0::device::INSTR", VisaBackend::Py, Some(model)).is_err());
            assert!(transport("ASRL5::INSTR", VisaBackend::System, Some(model)).is_err());
            assert!(transport("TCPIP0::host::INSTR", VisaBackend::System, Some(model)).is_ok());
            assert_eq!(
                transport("TCPIP0::host::INSTR", VisaBackend::Py, Some(model)).is_ok(),
                model != SIMULATION_MODEL
            );
            let caps = json!({"capabilities":{"channel_count":count},"settings_metadata":{"waveforms":["sine"],"product_live_model":true,
                "parameter_choices":{"waveform_load":["50"]},"operations":{"identify":{"product_live":"admitted"},"status":{"product_live":"admitted"},"configure-sine":{"product_live":"admitted"},"output":{"product_live":"admitted"}},"limits":{"frequency_hz":[1e-6,max]}}});
            for ch in [json!(2), json!("all")] {
                assert_eq!(
                    validate_capability(
                        "output-on",
                        &json!({"channel":ch}),
                        &caps,
                        ExecutionMode::Live
                    )
                    .is_ok(),
                    count == 2
                );
            }
            assert_eq!(
                validate_capability(
                    "set-waveform",
                    &json!({"channel":1,"waveform":"sine","frequency_hz":25000000}),
                    &caps,
                    ExecutionMode::Live
                )
                .is_ok(),
                count == 1
            );
        }
    }

    #[test]
    fn wavegen_conflicts_with_another_tool_on_the_same_live_resource() {
        let template = Template::from_json_str(include_str!(
            "../../../../examples/integration-02-wavegen-scopes/template.json"
        ))
        .unwrap();
        let mut config = Config::default();
        for instance in template.tool_instances() {
            let address = if instance.tool == ToolId::wavegen() {
                "TCPIP::fixture::INSTR"
            } else {
                "TCPIP0::fixture::inst0::INSTR"
            };
            let identity = ResourceIdentity {
                model_id: Some(SIMULATION_MODEL.into()),
                ..Default::default()
            };
            config.set_live_resource_with_identity(&instance.id, address, Some(identity));
        }
        let error =
            crate::run_preparation::validate_live_resources(&template, &config).unwrap_err();
        assert!(
            error.contains("assigned to both") && error.contains("probe") && error.contains("fg")
        );
    }

    #[test]
    fn wavegen_voltage_edges_load_and_binding_boundaries() {
        let request = |args: &Value| actions::request("set-waveform", args, false);
        let mut p = json!({"waveform":"pulse","channel":1,"frequency_hz":1000,"amplitude_vpp":1,"pulse_width_s":0.0001});
        let (_, basic) = request(&p).unwrap();
        assert_eq!(basic["load"], "50");
        assert!(basic.get("verify_readback").is_none());
        p["high_level_v"] = json!(1);
        assert!(request(&p).is_err());
        p["low_level_v"] = json!(0);
        assert!(request(&p).is_err());
        p.as_object_mut().unwrap().remove("amplitude_vpp");
        p["leading_edge_s"] = json!(1e-8);
        assert!(request(&p).is_err());
        p["trailing_edge_s"] = json!(1e-8);
        assert!(request(&p).is_ok());
        p["edge_time_s"] = json!(1e-8);
        assert!(request(&p).is_err());
        for load in [0, 1, 10000, 10001] {
            assert_eq!(
                actions::request("set-output", &json!({"channel":1,"load":load}), false).is_ok(),
                (1..=10000).contains(&load)
            );
        }
        for args in [
            json!({"channel":1}),
            json!({"channel":1,"voltage_limits_enabled":true}),
            json!({"channel":1,"load":null}),
            json!({"channel":1,"voltage_limit_low":-1}),
            json!({"channel":1,"load":50,"voltage_limit_low":-1,"voltage_limit_high":1}),
        ] {
            assert!(actions::request("set-output", &args, false).is_err());
        }
        assert!(
            validate_action("output-on", &json!({"channel":1}), ["channel"].into_iter()).is_err()
        );
    }

    #[test]
    fn wavegen_decimal_limits_follow_advertised_minimum_and_delay_step() {
        let mut caps = json!({"capabilities":{"channel_count":2},"settings_metadata":{
            "operations":{"identify":{"simulate":true},"status":{"simulate":true},"configure-sine":{"simulate":true}},
            "waveforms":["sine"],"advanced_modes_by_waveform":{"sine":["burst"]},
            "parameter_choices":{"waveform_load":["50"]},"trigger_sources":{"counted_burst":["bus"]},
            "limits":{"frequency_hz":[1e-6,20000000],"counted_burst_max_sine_square_frequency_hz":6000000,
                "voltage_by_load":{"50":{"amplitude_vpp":[0.001,10],"peak_limit_v":5}},
                "burst_count":[1,100],"trigger_delay_s":[0,1000],"trigger_delay_step_s":4e-9}}});
        let valid = |args: &Value, caps: &Value| {
            validate_capability("set-waveform", args, caps, ExecutionMode::Simulate).is_ok()
        };
        let mut args = json!({"channel":1,"waveform":"sine","frequency_hz":1000,
            "high_level_v":1.001,"low_level_v":1,"advanced_mode":"counted","trigger_source":"bus","count":1});
        assert!(valid(&args, &caps));
        args["high_level_v"] = json!(1.0009999999999997);
        assert!(!valid(&args, &caps));
        args["high_level_v"] = json!(1.1);
        args["low_level_v"] = json!(1e-30);
        assert!(valid(&args, &caps));
        args["low_level_v"] = json!(1);
        for (delay, expected) in [
            (0., true),
            (1e-9, false),
            (4e-9, true),
            (12e-9, true),
            (999.999999999, false),
            (1000., true),
        ] {
            args["trigger_delay_s"] = json!(delay);
            assert_eq!(valid(&args, &caps), expected, "{delay}");
        }
        caps["settings_metadata"]["limits"]["trigger_delay_step_s"] = json!(5e-9);
        args["trigger_delay_s"] = json!(5e-9);
        assert!(valid(&args, &caps));
        caps["settings_metadata"]["limits"]["trigger_delay_step_s"] = json!(0);
        assert!(!valid(&args, &caps));
        caps["settings_metadata"]["limits"]
            .as_object_mut()
            .unwrap()
            .remove("trigger_delay_step_s");
        assert!(valid(&args, &caps));
    }

    #[test]
    fn wavegen_output_accepts_native_load_precision_only() {
        let valid = |load: Value, actual: &str| {
            results::valid_result(
                "configure-output",
                &json!({"channel":1,"load":load}),
                &json!({"channel":1,"output_state":"off","load":actual}),
                2,
            )
        };
        assert!(valid(json!(100.0 / 3.0), "33.3333333333333"));
        assert!(!valid(json!(100.0 / 3.0), "33.3333333333334"));
        assert!(!valid(json!(50), "75"));
        assert!(!valid(json!("high-z"), "50"));
    }

    #[test]
    fn wavegen_list_and_trigger_applicability() {
        let request = |args: &Value| actions::request("set-waveform", args, false);
        let mut list = json!({"channel":2,"waveform":"square","advanced_mode":"list-sweep","amplitude_vpp":1,"trigger_source":"bus"});
        assert!(validate_action("set-waveform", &list, ["frequencies_hz"].into_iter()).is_ok());
        for invalid in [
            json!([]),
            json!([[1]]),
            json!([1, "2"]),
            json!([null]),
            json!(false),
            json!(vec![1; 129]),
        ] {
            list["frequencies_hz"] = invalid;
            assert!(request(&list).is_err());
        }
        for points in [vec![1], vec![2, 1, 2], vec![10; 128]] {
            list["frequencies_hz"] = json!(points);
            assert_eq!(request(&list).unwrap().1["frequencies_hz"], json!(points));
        }
        list["dwell_s"] = json!(0.1);
        assert!(request(&list).is_err());
        list["trigger_source"] = json!("immediate");
        assert!(request(&list).is_ok());
        list["trigger_delay_s"] = json!(0);
        assert!(request(&list).is_err());
        let mut burst = json!({"channel":1,"waveform":"sine","frequency_hz":1,"amplitude_vpp":1,"advanced_mode":"counted","trigger_source":"timer","count":3});
        assert!(request(&burst).is_err());
        burst["trigger_timer_s"] = json!(0.1);
        assert!(
            request(&burst).unwrap().1["burst"]
                .get("trigger_delay_s")
                .is_none()
        );
        burst["trigger_delay_s"] = json!(0);
        assert_eq!(request(&burst).unwrap().1["burst"]["trigger_delay_s"], 0);
        burst["trigger_slope"] = json!("positive");
        assert!(request(&burst).is_err());
        burst["trigger_source"] = json!("external");
        assert!(request(&burst).is_err());
        burst.as_object_mut().unwrap().remove("trigger_timer_s");
        assert!(request(&burst).is_ok());
        burst["count"] = json!(1e33);
        assert!(request(&burst).is_err());
    }

    #[test]
    fn wavegen_permission_covers_setup_and_nested_control_only_in_live() {
        let mut t: Value = serde_json::from_str(include_str!(
            "../../../../examples/wavegen-01-sine/template.json"
        ))
        .unwrap();
        let literal = json!({"source":"literal","value":true});
        let mut step = t["workflow"]["steps"][2].clone();
        t["workflow"]["steps"] = json!([step]);
        let check = |t: &Value, writes: bool| {
            let template = Template::from_json_str(&t.to_string()).unwrap();
            for live in [false, true] {
                let mut spec = launch_spec(
                    Path::new("wavegen"),
                    live.then_some(("USB::test", VisaBackend::System, SIMULATION_MODEL)),
                );
                authorize_live_writes(
                    &mut spec,
                    &template.tool_instances()[0],
                    template.workflow().steps(),
                );
                assert_eq!(
                    spec.arguments()
                        .iter()
                        .any(|a| a == "--allow-output-writes"),
                    live && writes
                );
            }
        };
        check(&t, false);
        t["tool_instances"][0]["setup"] = json!({"output":{"channels":[{"channel":2,"load":50}]}});
        check(&t, true);
        t["tool_instances"][0]["setup"]["output"]["channels"]
            .as_array_mut()
            .unwrap()
            .push(json!({"channel":2,"polarity":"inverted"}));
        assert!(Template::from_json_str(&t.to_string()).is_err());
        t["tool_instances"][0]["setup"] = json!({});
        step["action"] = json!("output-on");
        t["workflow"]["steps"] = json!([{"type":"if","id":"branch","left":literal,"operator":"equal","right":literal,"then_steps":[],"else_steps":[
            {"type":"for","id":"range","variable":"i","range":{"start":"1","stop":"2","step":"1"},"steps":[
                {"type":"while","id":"repeat","left":literal,"operator":"equal","right":literal,"max_iterations":1,"steps":[step]}]}]}]);
        check(&t, true);
        for live in [false, true] {
            assert_eq!(
                actions::request("output-on", &json!({"channel":1}), live)
                    .unwrap()
                    .1
                    .get("confirm_output")
                    .is_some(),
                live
            );
            assert!(
                actions::request("output-off", &json!({"channel":1}), live)
                    .unwrap()
                    .1
                    .get("confirm_output")
                    .is_none()
            );
        }
    }
}
