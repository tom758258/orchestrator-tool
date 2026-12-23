//! Template fields stay flat until existing Workflow bindings have been resolved.
use serde_json::{Value, json};

const CARRIERS: &[&str] = &["sine", "square", "ramp", "triangle"];
const POLARITY: &[&str] = &["normal", "inverted"];
const SHAPES: &[&str] = &["sine", "square", "up-ramp", "triangle", "down-ramp"];

fn nested_fields(mode: &str) -> &'static [&'static str] {
    match mode {
        "am" => &[
            "modulation_frequency_hz",
            "depth_percent",
            "am_type",
            "shape",
        ],
        "fm" => &["modulation_frequency_hz", "deviation_hz", "shape"],
        "pm" => &["modulation_frequency_hz", "deviation_deg", "shape"],
        "pwm" => &["modulation_frequency_hz", "deviation_s", "shape"],
        "sum" => &["modulation_frequency_hz", "amplitude_percent", "shape"],
        "fsk" => &["hop_frequency_hz", "rate_hz"],
        "bpsk" => &["phase_shift_deg", "rate_hz"],
        "counted" => &[
            "count",
            "period_s",
            "trigger_source",
            "trigger_timer_s",
            "trigger_slope",
            "start_phase_deg",
            "trigger_delay_s",
        ],
        "gated" => &["polarity", "start_phase_deg"],
        _ => &[],
    }
}

pub(crate) fn validate_action<'a>(
    action: &str,
    args: &Value,
    bindings: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    let bound: Vec<_> = bindings.collect();
    let has = |key: &str| args.get(key).is_some() || bound.contains(&key);
    let mut numbers = Vec::new();
    let mut required = Vec::new();
    let mut fixed = Vec::new();
    let channel = |key: &str, all: bool| {
        if matches!(args[key].as_u64(), Some(1 | 2)) || (all && args[key] == "all") {
            Ok(())
        } else {
            Err(format!("Invalid Wavegen {key}"))
        }
    };
    let choice = |key: &str, choices: &[&str]| {
        if args[key].as_str().is_some_and(|s| choices.contains(&s)) {
            Ok(())
        } else {
            Err(format!(
                "Invalid Wavegen {key}, expected one of {}",
                choices.join(", ")
            ))
        }
    };
    match action {
        "trigger" | "phase-sync" | "sync-on" | "sync-off" => {
            if args.is_null() && bound.is_empty() {
                return Ok(());
            }
        }
        "set-sync" => {
            fixed.extend(["source_channel", "mode", "polarity"]);
            channel("source_channel", false)?;
            choice("mode", &["normal", "carrier"])?;
            choice("polarity", POLARITY)?;
        }
        "status" | "output-on" | "output-off" => {
            fixed.push("channel");
            channel("channel", true)?;
        }
        "readback" => {
            fixed.push("kind");
            choice("kind", &["waveform", "output", "advanced", "sync"])?;
            if args["kind"] != "sync" {
                fixed.push("channel");
                channel("channel", false)?;
            }
        }
        "set-output" => {
            channel("channel", false)?;
            fixed.extend([
                "channel",
                "polarity",
                "voltage_limits_enabled",
                "autorange_enabled",
            ]);
            if has("polarity") {
                choice("polarity", POLARITY)?;
            }
            for key in ["voltage_limits_enabled", "autorange_enabled"] {
                if has(key) && !args[key].is_boolean() {
                    return Err(format!("{key} must be boolean"));
                }
            }
            if args["load"] == "high-z" || args["load"] == "50" {
                fixed.push("load");
            } else {
                numbers.push("load");
                if args["load"]
                    .as_f64()
                    .is_some_and(|n| !(1.0..=10000.0).contains(&n))
                {
                    return Err("Output load must be 1–10000 Ω or high-z".into());
                }
            }
            numbers.extend(["voltage_limit_low", "voltage_limit_high"]);
            if has("voltage_limit_low") != has("voltage_limit_high") {
                return Err("Set both voltage limits together".into());
            }
            if has("load") && has("voltage_limit_low") && !has("voltage_limits_enabled") {
                return Err(
                    "Specify voltage_limits_enabled when changing load and limits together".into(),
                );
            }
            if args["voltage_limits_enabled"] == true {
                required.extend(["voltage_limit_low", "voltage_limit_high"]);
            }
            if !fixed
                .iter()
                .chain(&numbers)
                .any(|&key| key != "channel" && has(key))
            {
                return Err("Select at least one output setting".into());
            }
        }
        "set-waveform" => {
            channel("channel", false)?;
            fixed.extend(["channel", "waveform", "advanced_mode", "load"]);
            if has("load") {
                choice("load", &["50", "high-z"])?;
            }
            let wave = args["waveform"].as_str().ok_or("Select a waveform")?;
            let mode = args
                .get("advanced_mode")
                .map_or(Some("cw"), Value::as_str)
                .ok_or("Invalid advanced_mode")?;
            let burst = matches!(mode, "counted" | "gated");
            let sweep = matches!(mode, "sweep" | "list-sweep");
            let supported = match wave {
                "dc" | "noise" => mode == "cw",
                "prbs" => mode == "cw" || burst,
                "pulse" => matches!(mode, "cw" | "am" | "pwm" | "sum") || burst,
                _ => {
                    CARRIERS.contains(&wave)
                        && (mode == "cw"
                            || sweep
                            || (mode != "pwm" && !nested_fields(mode).is_empty()))
                }
            };
            if !supported {
                return Err(format!("Unsupported Wavegen waveform/mode {wave}/{mode}"));
            }
            if wave == "dc" {
                required.push("voltage_v");
            } else if has("high_level_v") || has("low_level_v") {
                required.extend(["high_level_v", "low_level_v"]);
            } else {
                required.push("amplitude_vpp");
                numbers.push("offset_v");
            }
            if (CARRIERS.contains(&wave) || wave == "pulse") && !burst {
                numbers.push("phase_deg");
            }
            match wave {
                "noise" => required.push("bandwidth_hz"),
                "prbs" => {
                    required.push("bit_rate_bps");
                    numbers.push("edge_time_s");
                    fixed.push("pattern");
                    if has("pattern") {
                        choice("pattern", &["PN7", "PN9", "PN11", "PN15", "PN20", "PN23"])?;
                    }
                }
                "dc" => {}
                _ if !sweep => required.push("frequency_hz"),
                _ => {}
            }
            match wave {
                "square" => numbers.push("duty_cycle_percent"),
                "ramp" => numbers.push("symmetry_percent"),
                "pulse" => {
                    required.push("pulse_width_s");
                    if has("leading_edge_s") || has("trailing_edge_s") {
                        required.extend(["leading_edge_s", "trailing_edge_s"]);
                    } else {
                        numbers.push("edge_time_s");
                    }
                }
                _ => {}
            }
            if burst {
                numbers.push("start_phase_deg");
            }
            if sweep || mode == "counted" {
                let source = args
                    .get("trigger_source")
                    .map_or(Some("immediate"), Value::as_str);
                fixed.push("trigger_source");
                match source {
                    Some("immediate") => match mode {
                        "counted" => required.push("period_s"),
                        "list-sweep" => required.push("dwell_s"),
                        _ => {}
                    },
                    Some("bus") => {}
                    Some("timer") if mode != "list-sweep" => required.push("trigger_timer_s"),
                    Some("external") if mode != "list-sweep" => {
                        fixed.push("trigger_slope");
                        if has("trigger_slope") {
                            choice("trigger_slope", &["positive", "negative"])?;
                        }
                    }
                    _ => return Err("Unsupported Wavegen trigger source".into()),
                }
                if mode != "list-sweep" {
                    numbers.push("trigger_delay_s");
                }
            }
            match mode {
                "cw" => {}
                "counted" => {
                    required.push("count");
                    if let Some(v) = args["count"].as_f64()
                        && (v.fract() != 0. || !(1.0..=100_000_000.0).contains(&v))
                    {
                        return Err("Burst count requires an integer from 1 to 100000000".into());
                    }
                }
                "gated" => {
                    fixed.push("polarity");
                    if has("polarity") {
                        choice("polarity", POLARITY)?;
                    }
                }
                "sweep" => {
                    required.extend(["start_frequency_hz", "stop_frequency_hz", "sweep_time_s"]);
                    numbers.extend(["hold_time_s", "return_time_s"]);
                    fixed.push("spacing");
                    choice("spacing", &["linear", "logarithmic"])?;
                }
                "list-sweep" => {
                    required.push("frequencies_hz");
                    if !bound.contains(&"frequencies_hz")
                        && !args["frequencies_hz"].as_array().is_some_and(|a| {
                            (1..=128).contains(&a.len())
                                && a.iter()
                                    .all(|v| v.as_f64().is_some_and(|n| n.is_finite() && n >= 1e-6))
                        })
                    {
                        return Err("List Sweep requires 1–128 numeric frequencies in Hz".into());
                    }
                }
                _ => {
                    for &key in nested_fields(mode) {
                        match key {
                            "shape" => {
                                fixed.push(key);
                                if has(key) {
                                    choice(key, SHAPES)?;
                                }
                            }
                            "am_type" => {
                                fixed.push(key);
                                if has(key) {
                                    choice(key, &["normal", "dssc"])?;
                                }
                            }
                            _ => required.push(key),
                        }
                    }
                }
            }
        }
        _ => return Err(format!("Unknown Wavegen Action {action}")),
    }
    for &key in &required {
        if !has(key) {
            return Err(format!("Missing Wavegen {key}"));
        }
    }
    numbers.extend(required);
    for key in bound {
        if args.get(key).is_some() || !numbers.contains(&key) {
            return Err(format!("Unsupported Wavegen binding {key}"));
        }
    }
    for (key, value) in args
        .as_object()
        .ok_or("Wavegen arguments must be an object")?
    {
        if numbers.contains(&key.as_str()) {
            if key != "frequencies_hz" && !value.as_f64().is_some_and(f64::is_finite) {
                return Err(format!("{key} must be numeric"));
            }
        } else if !fixed.contains(&key.as_str()) {
            return Err(format!("Unexpected Wavegen {action} parameter {key}"));
        }
    }
    Ok(())
}

pub(super) fn command(action: &str, args: &Value) -> String {
    match action {
        "set-waveform" => {
            let suffix = match args["advanced_mode"].as_str() {
                Some("sweep") => "-sweep",
                Some("list-sweep") => "-list-sweep",
                _ => "",
            };
            format!(
                "configure-{}{suffix}",
                args["waveform"].as_str().unwrap_or_default()
            )
        }
        "readback" => format!("readback-{}", args["kind"].as_str().unwrap_or_default()),
        "status" if args["channel"] == "all" => "dual-channel-status".into(),
        "set-output" => "configure-output".into(),
        "output-on" | "output-off" => "output".into(),
        "set-sync" => "configure-sync".into(),
        "sync-on" | "sync-off" => "sync-output".into(),
        _ => action.into(),
    }
}

pub(super) fn request(action: &str, args: &Value, live: bool) -> Result<(String, Value), String> {
    validate_action(action, args, std::iter::empty())?;
    let cmd = command(action, args);
    let mut fields = args.as_object().cloned().unwrap_or_default();
    match action {
        "set-waveform" => {
            fields.remove("waveform");
            let selected = fields.remove("advanced_mode");
            let mode = selected.as_ref().and_then(Value::as_str).unwrap_or("cw");
            fields.entry("load").or_insert(json!("50"));
            if mode != "cw" {
                fields.insert("verify_readback".into(), json!(true));
            }
            if !nested_fields(mode).is_empty() {
                let burst = matches!(mode, "counted" | "gated");
                let mut config = if burst {
                    json!({"mode":mode})
                } else {
                    json!({})
                };
                for &key in nested_fields(mode) {
                    if let Some(value) = fields.remove(key) {
                        config[key] = if key == "count" {
                            json!(value.as_f64().unwrap() as u64)
                        } else {
                            value
                        };
                    }
                }
                fields.insert(if burst { "burst" } else { mode }.into(), config);
            }
        }
        "readback" => {
            fields.remove("kind");
        }
        "status" if cmd == "dual-channel-status" => fields.clear(),
        "output-on" | "output-off" => {
            fields.insert("enabled".into(), json!(action == "output-on"));
        }
        "sync-on" | "sync-off" => {
            fields.insert(
                "state".into(),
                json!(if action == "sync-on" { "on" } else { "off" }),
            );
        }
        _ => {}
    }
    if live && matches!(action, "output-on" | "sync-on") {
        fields.insert("confirm_output".into(), json!(true));
    }
    Ok((cmd, Value::Object(fields)))
}
