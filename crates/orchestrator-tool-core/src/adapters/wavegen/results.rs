//! Validate native result shapes without reinterpreting instrument tolerances.
use serde_json::Value;

fn state(v: &Value) -> bool {
    matches!(v.as_str(), Some("on" | "off"))
}

fn numbers(v: &Value, fields: &[&str]) -> bool {
    fields.iter().all(|key| v[*key].is_number())
}

fn numeric_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|a| !a.is_empty() && a.iter().all(Value::is_number))
}

fn waveform_settings(function: &Value, s: &Value) -> bool {
    if !state(&s["output_state"]) || !s["load"].is_string() || !s["offset_v"].is_number() {
        return false;
    }
    if function == "DC" {
        return s["voltage_v"].is_number();
    }
    if !numbers(s, &["amplitude", "high_level_v", "low_level_v"])
        || !s["amplitude_unit"].is_string()
    {
        return false;
    }
    match function.as_str() {
        Some("NOIS") => s["bandwidth_hz"].is_number(),
        Some("PRBS") => numbers(s, &["bit_rate_bps", "edge_time_s"]) && s["pattern"].is_string(),
        Some("SIN" | "SQU" | "RAMP" | "TRI" | "PULS") => {
            numbers(s, &["frequency_hz", "phase_deg"])
                && s["phase_unit"].is_string()
                && match function.as_str() {
                    Some("SQU") => s["duty_cycle_percent"].is_number(),
                    Some("RAMP") => s["symmetry_percent"].is_number(),
                    Some("PULS") => {
                        numbers(s, &["pulse_width_s", "leading_edge_s", "trailing_edge_s"])
                    }
                    _ => true,
                }
        }
        _ => false,
    }
}

fn trigger(s: &Value) -> bool {
    s["trigger_delay_s"].is_number()
        && match s["trigger_source"].as_str() {
            Some("timer") => s["trigger_timer_s"].is_number(),
            Some("external") => s["trigger_slope"].is_string(),
            Some("immediate" | "bus") => true,
            _ => false,
        }
}

fn advanced_settings(r: &Value, channels: usize) -> bool {
    let s = &r["settings"];
    let field = match r["advanced_mode"].as_str() {
        Some("CW") => return s.as_object().is_some_and(|o| o.is_empty()),
        Some("BURST") => {
            return match s["burst_mode"].as_str() {
                Some("gated") => {
                    s["gate_polarity"].is_string()
                        && s.get("phase_deg").is_none_or(Value::is_number)
                }
                Some("counted") => {
                    trigger(s)
                        && s["phase_deg"].is_number()
                        && (s["count"].is_u64() || s["count"] == "infinite")
                        && (s["trigger_source"] != "immediate" || s["period_s"].is_number())
                }
                _ => false,
            };
        }
        Some("SWEEP") => {
            return trigger(s)
                && s["spacing"].is_string()
                && numbers(
                    s,
                    &[
                        "start_frequency_hz",
                        "stop_frequency_hz",
                        "sweep_time_s",
                        "hold_time_s",
                        "return_time_s",
                    ],
                );
        }
        Some("LIST") => {
            return numeric_list(&s["frequencies_hz"])
                && s["trigger_source"].is_string()
                && (s["trigger_source"] != "immediate" || s["dwell_s"].is_number());
        }
        Some("AM" | "AM-DSSC") => "depth_percent",
        Some("FM") => "deviation_hz",
        Some("PM") => "deviation_deg",
        Some("FSK") => "hop_frequency_hz",
        Some("BPSK") => "phase_shift_deg",
        Some("PWM") => "deviation_s",
        Some("SUM") => "amplitude_percent",
        _ => return false,
    };
    let keyed = matches!(r["advanced_mode"].as_str(), Some("FSK" | "BPSK"));
    s[field].is_number()
        && match s["source"].as_str() {
            Some("internal") if keyed => s["rate_hz"].is_number(),
            Some("internal") => {
                s["internal_frequency_hz"].is_number()
                    && s["internal_function"].is_string()
                    && s.get("shape").is_none_or(Value::is_string)
            }
            Some("external") => true,
            Some("ch1") => !keyed && channels == 2 && r["channel"] == 2,
            Some("ch2") => !keyed && channels == 2 && r["channel"] == 1,
            _ => false,
        }
}

// A configuration result contains normalized settings. Numeric settings may
// have been rounded by the Tool. Choice tokens and ordered lists are exact.
fn configured(args: &Value, r: &Value) -> bool {
    r.is_object()
        && args.as_object().is_some_and(|fields| {
            fields.iter().all(|(key, value)| {
                let actual = &r[key];
                match key.as_str() {
                    "verify_readback" => r["readback_verified"] == true,
                    "mode" if matches!(value.as_str(), Some("counted" | "gated")) => true, // burst is untagged in results
                    "load" if value.is_number() => {
                        // Wavegen formats numeric output loads with 15 significant
                        // digits. Round only the request, never a mismatched reply.
                        let requested = value.as_f64().unwrap();
                        actual
                            .as_str()
                            .and_then(|v| v.parse::<f64>().ok())
                            .is_some_and(|load| {
                                load == requested || format!("{requested:.14e}").parse() == Ok(load)
                            })
                    }
                    "high_level_v" | "low_level_v" => numbers(r, &["amplitude_vpp", "offset_v"]),
                    "frequencies_hz" => {
                        numeric_list(actual)
                            && actual
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(Value::as_f64)
                                .eq(value.as_array().into_iter().flatten().map(Value::as_f64))
                    }
                    _ if value.is_object() => configured(value, actual),
                    _ if value.is_number() => actual.is_number(),
                    _ => actual == value,
                }
            })
        })
}

fn waveform(cmd: &str, args: &Value, r: &Value) -> bool {
    if !configured(args, r) || r["output_state"] != "off" || r["load"] != args["load"] {
        return false;
    }
    if cmd == "configure-dc" {
        return r["voltage_v"].is_number();
    }
    if !numbers(r, &["amplitude_vpp", "offset_v"]) {
        return false;
    }
    for key in ["am", "fm", "pm", "pwm", "sum", "fsk", "bpsk", "burst"] {
        if args[key].is_null() && !r[key].is_null() {
            return false;
        }
        if args[key].is_object()
            && matches!(key, "am" | "fm" | "pm" | "pwm" | "sum")
            && (r[key]["source"] != "internal" || !r[key]["shape"].is_string())
        {
            return false;
        }
    }
    match cmd {
        "configure-noise" => r["bandwidth_hz"].is_number(),
        "configure-prbs" => {
            numbers(r, &["bit_rate_bps", "edge_time_s"]) && r["pattern"].is_string()
        }
        _ => {
            (cmd.ends_with("-sweep") || r["frequency_hz"].is_number())
                && (!cmd.starts_with("configure-square") || r["duty_cycle_percent"].is_number())
                && (!cmd.starts_with("configure-ramp") || r["symmetry_percent"].is_number())
                && (cmd != "configure-pulse"
                    || numbers(r, &["pulse_width_s", "leading_edge_s", "trailing_edge_s"]))
        }
    }
}

pub(super) fn valid_result(cmd: &str, args: &Value, r: &Value, channels: usize) -> bool {
    let selected = r["channel"] == args["channel"];
    let s = &r["settings"];
    if r.get("executed").is_some_and(|v| v != true)
        || r.get("action").is_some_and(|action| action != cmd)
        || r["identity"]
            .get("model_supported")
            .is_some_and(|v| v != true)
    {
        return false;
    }
    match cmd {
        "identify" => {
            r["identity"]["model_supported"] == true && r["identity"]["manufacturer"].is_string()
        }
        "status" => {
            selected
                && state(&r["output_state"])
                && r["function"].is_string()
                && r["load"].is_string()
                && r["offset_v"].is_number()
                && ["frequency_hz", "amplitude", "bandwidth_hz", "bit_rate_bps"]
                    .iter()
                    .all(|key| r.get(*key).is_some_and(|v| v.is_null() || v.is_number()))
        }
        "dual-channel-status" => {
            channels == 2
                && ["1", "2"].iter().all(|ch| {
                    let v = &r["channel_status"][*ch];
                    state(&v["output_state"])
                        && v["function"].is_string()
                        && v["load"].is_string()
                        && v["offset_v"].is_number()
                        && v["autorange_enabled"].is_boolean()
                        && v["polarity"].is_string()
                        && v["amplitude_vpp"].is_number()
                        && ["frequency_hz", "phase_deg"]
                            .iter()
                            .all(|k| v.get(*k).is_some_and(|v| v.is_number() || v.is_null()))
                })
        }
        "readback-advanced" => selected && advanced_settings(r, channels),
        "readback-sync" => {
            state(&s["sync_state"])
                && s["sync_mode"].is_string()
                && s["polarity"].is_string()
                && r["source_channel"]
                    .as_u64()
                    .is_some_and(|n| (1..=channels as u64).contains(&n))
        }
        "readback-waveform" => selected && waveform_settings(&r["function"], s),
        "readback-output" => {
            selected
                && state(&s["output_state"])
                && s["load"].is_string()
                && s["polarity"].is_string()
                && numbers(s, &["voltage_limit_low", "voltage_limit_high"])
                && s["autorange_enabled"].is_boolean()
                && s["voltage_limits_enabled"].is_boolean()
        }
        "configure-sync" => {
            r["readback_verified"] == true
                && r["source_channel"] == args["source_channel"]
                && r["sync_state"] == "off"
                && r["sync_mode"] == args["mode"]
                && r["polarity"] == args["polarity"]
        }
        "phase-sync" => r["executed"] == true && r["phase_settings_preserved"] == true,
        "output" if args["channel"] == "all" => {
            let requested = if args["enabled"] == true { "on" } else { "off" };
            r["executed"] == true
                && r["requested_output_state"] == requested
                && r["output_state"] == requested
                && r["channel"] == "all"
                && r["output_states"].is_object()
        }
        "output" => r
            .get("requested_output_state")
            .is_none_or(|v| v == &r["output_state"]),
        "sync-output" => true, // Individual output evidence checked by the owner.
        "trigger" => r["identity"]["model_supported"] == true,
        "configure-output" => {
            selected
                && r["output_state"] == "off"
                && configured(args, r)
                && ["autorange_enabled", "voltage_limits_enabled"]
                    .iter()
                    .all(|k| r[*k].is_null() || r[*k].is_boolean())
                && ["polarity", "load"]
                    .iter()
                    .all(|k| r[*k].is_null() || r[*k].is_string())
                && ["voltage_limit_low", "voltage_limit_high"]
                    .iter()
                    .all(|k| r[*k].is_null() || r[*k].is_number())
        }
        _ => selected && waveform(cmd, args, r),
    }
}
