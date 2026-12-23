//! On-demand resource discovery through the supported external tools.

use std::{path::Path, time::Duration};

use serde::Serialize;
use serde_json::Value;

use crate::{
    config::{Config, VisaBackend},
    discovery::{ExecutableStatus, built_in_tool_definitions},
    inspection::inspect_tool,
    manifest::WorkerCompatibility,
    manifest_probe::probe_manifest,
    process::{CaptureError, run_output_with_timeout},
    tool::ToolId,
};

/// Discovery-time resource address and device presentation metadata.
#[derive(Debug, Serialize)]
pub struct LiveResourceCandidate {
    pub resource: String,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub model_id: Option<String>,
    pub serial: Option<String>,
    pub identity: Option<String>,
}

/// Lists live resources without changing configuration or selecting a resource.
pub fn list_live_resources(
    application_dir: &Path,
    config: &Config,
    tool: &ToolId,
    backend: VisaBackend,
) -> Result<Vec<LiveResourceCandidate>, String> {
    if tool == &ToolId::serial() {
        return list_serial_ports(application_dir, config);
    }
    resource_field(tool)?;
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == tool)
        .expect("supported discovery tool is built in");
    let inspection = inspect_tool(application_dir, config, &definition)
        .map_err(|error| format!("{tool} executable inspection failed: {error}"))?;
    let executable = inspection
        .resolved()
        .path()
        .ok_or_else(|| format!("{tool} executable is not configured"))?;
    match inspection.status() {
        ExecutableStatus::Available => {}
        status => {
            let reason = match status {
                ExecutableStatus::Missing => "missing",
                _ => "not a file",
            };
            return Err(format!(
                "{tool} executable is {reason}: {}",
                executable.display()
            ));
        }
    }
    let probe = probe_manifest(executable, tool)
        .map_err(|error| format!("{tool} manifest probe failed: {error}"))?;
    if probe.manifest().worker_compatibility() != WorkerCompatibility::Compatible {
        return Err(format!("{tool} Worker protocol is incompatible"));
    }
    let mut arguments = vec!["list-resources", "--live-only", "--json"];
    if backend == VisaBackend::Py {
        arguments.extend([
            if matches!(tool.as_str(), "powers" | "wavegen") {
                "--backend"
            } else {
                "--visa-library"
            },
            "@py",
        ]);
    }
    let output = run_output_with_timeout(executable, arguments, Duration::from_secs(60)).map_err(
        |error| match error {
            CaptureError::Io(error) => format!("{tool} resource discovery failed: {error}"),
            CaptureError::Timeout => {
                format!("{tool} resource discovery timed out after 60 seconds")
            }
        },
    )?;
    if !output.status.success() {
        if tool == &ToolId::wavegen()
            && let Ok(reply) = serde_json::from_slice::<Value>(&output.stdout)
        {
            return Err(format!("Wavegen discovery failed: {}", reply["error"]));
        }
        if tool == &ToolId::scopes() {
            let detail =
                crate::adapters::scopes::cli_error_detail("list-resources", &output.stdout)
                    .unwrap_or_else(|| String::from_utf8_lossy(&output.stderr).trim().to_owned());
            return Err(format!(
                "scopes resource discovery failed with {}: {detail}",
                output.status
            ));
        }
        if tool == &ToolId::powers() {
            let detail = powers_error_detail(&output.stdout).or_else(|| {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                (!stderr.is_empty()).then_some(stderr)
            });
            return Err(match detail {
                Some(detail) => format!("{tool} resource discovery failed: {detail}"),
                None => format!("{tool} resource discovery failed with {}", output.status),
            });
        }
        return Err(format!(
            "{tool} resource discovery failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_resources(tool, &output.stdout)
}

fn list_serial_ports(
    application_dir: &Path,
    config: &Config,
) -> Result<Vec<LiveResourceCandidate>, String> {
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|d| d.id() == &ToolId::serial())
        .expect("Serial is registered");
    let inspection = inspect_tool(application_dir, config, &definition)
        .map_err(|error| format!("Serial executable inspection failed: {error}"))?;
    if inspection.status() != ExecutableStatus::Available {
        return Err("Serial executable is not configured or unavailable".into());
    }
    let executable = inspection
        .resolved()
        .path()
        .ok_or("Serial executable is unavailable")?;
    let bytes = run_output_with_timeout(
        executable,
        ["list-ports", "--json"],
        Duration::from_secs(30),
    )
    .map_err(|e| match e {
        CaptureError::Io(error) => format!("Serial port discovery failed: {error}"),
        CaptureError::Timeout => "Serial port discovery timed out".to_owned(),
    })?;
    if !bytes.status.success() {
        return Err(format!("Serial port discovery exited {}", bytes.status));
    }
    let json: Value = serde_json::from_slice(&bytes.stdout)
        .map_err(|e| format!("Invalid Serial port discovery JSON: {e}"))?;
    if json["event"] != "list-ports" || json["schema_version"] != 2 || json["ok"] != true {
        return Err("Serial list-ports returned an incompatible result".into());
    }
    let ports = json["ports"]
        .as_array()
        .ok_or("Serial list-ports has no port array")?;
    ports
        .iter()
        .map(|p| {
            let port = p["port"]
                .as_str()
                .filter(|v| !v.trim().is_empty())
                .ok_or("Serial list-ports returned an invalid port")?;
            Ok(LiveResourceCandidate {
                resource: port.to_owned(),
                manufacturer: p["manufacturer"].as_str().map(str::to_owned),
                model: p["product"].as_str().map(str::to_owned),
                model_id: None,
                serial: p["serial_number"].as_str().map(str::to_owned),
                identity: p["type"].as_str().map(str::to_owned),
            })
        })
        .collect()
}

fn resource_field(tool: &ToolId) -> Result<&'static str, String> {
    match tool.as_str() {
        "meters" | "scopes" | "wavegen" => Ok("resource"),
        "powers" => Ok("name"),
        _ => Err(format!("{tool} live resource discovery is not supported")),
    }
}

fn parse_resources(tool: &ToolId, stdout: &[u8]) -> Result<Vec<LiveResourceCandidate>, String> {
    let field = resource_field(tool)?;
    let response: Value = serde_json::from_slice(stdout)
        .map_err(|error| format!("{tool} resource discovery returned invalid JSON: {error}"))?;
    let unexpected =
        || format!("{tool} resource discovery returned an unexpected list-resources success shape");
    if tool == &ToolId::wavegen() {
        if response["success"] != true || response["simulated"] == true {
            return Err(unexpected());
        }
        return response["resources"]
            .as_array()
            .ok_or_else(unexpected)?
            .iter()
            .map(|row| {
                let resource = row["resource"]
                    .as_str()
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(unexpected)?;
                Ok(LiveResourceCandidate {
                    resource: resource.to_owned(),
                    manufacturer: row["manufacturer"].as_str().map(str::to_owned),
                    model: row["model"].as_str().map(str::to_owned),
                    model_id: row["model_id"].as_str().map(str::to_owned),
                    serial: None,
                    identity: None,
                })
            })
            .collect();
    }
    if response["schema_version"].as_u64() != Some(2) {
        return Err(unexpected());
    }
    // Meters uses a discovery event; Powers and Scopes use CLI envelopes.
    let resources = if tool == &ToolId::meters() {
        if response["event"] != "list-resources"
            || response["live_only"] != true
            || response["verify"] != true
        {
            return Err(unexpected());
        }
        &response["resources"]
    } else if tool == &ToolId::scopes() {
        if response["ok"] != true
            || response["command"] != "list-resources"
            || response["result"]["live_only"] != true
        {
            return Err(unexpected());
        }
        &response["result"]["live_resources"]
    } else {
        if response["ok"] != true
            || response["status"] != "ok"
            || response["command"]["name"] != "list-resources"
        {
            return Err(unexpected());
        }
        &response["data"]["resources"]
    };
    resources
        .as_array()
        .ok_or_else(unexpected)?
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let resource = row[field]
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| {
                    format!(
                        "{tool} resource discovery item {index} has no non-empty {field} string"
                    )
                })?;
            let mut candidate = LiveResourceCandidate {
                resource,
                manufacturer: None,
                model: None,
                model_id: None,
                serial: None,
                identity: None,
            };
            if tool == &ToolId::meters() {
                candidate.identity = row["detail"].as_str().map(str::to_owned);
                parse_meters_identity(&mut candidate);
            } else {
                let idn = &row["idn"];
                candidate.model_id = row["model_id"]
                    .as_str()
                    .filter(|value| !value.trim().is_empty())
                    .map(str::to_owned);
                candidate.manufacturer = idn[if tool == &ToolId::scopes() {
                    "vendor"
                } else {
                    "manufacturer"
                }]
                .as_str()
                .map(str::to_owned);
                candidate.model = idn["model"].as_str().map(str::to_owned);
                candidate.serial = idn["serial"].as_str().map(str::to_owned);
                candidate.identity = idn["raw"].as_str().map(str::to_owned);
            }
            Ok(candidate)
        })
        .collect()
}

fn parse_meters_identity(candidate: &mut LiveResourceCandidate) {
    let Some(identity) = candidate.identity.as_deref() else {
        return;
    };
    let fields: Vec<_> = identity.split(',').map(str::trim).collect();
    if let [manufacturer, model, serial, _firmware] = fields.as_slice()
        && !manufacturer.is_empty()
        && !model.is_empty()
    {
        candidate.manufacturer = Some((*manufacturer).to_owned());
        candidate.model = Some((*model).to_owned());
        candidate.serial = (!serial.is_empty()).then(|| (*serial).to_owned());
    }
}

fn powers_error_detail(stdout: &[u8]) -> Option<String> {
    let response: Value = serde_json::from_slice(stdout).ok()?;
    if response["schema_version"].as_u64() != Some(2)
        || response["ok"] != false
        || response["status"] != "error"
        || response["command"]["name"] != "list-resources"
    {
        return None;
    }
    let code = response["error"]["code"].as_str()?.trim();
    let message = response["error"]["message"].as_str()?.trim();
    if code.is_empty() || message.is_empty() {
        return None;
    }
    Some(format!("{code}: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn response(tool: &ToolId) -> Value {
        if tool == &ToolId::meters() {
            json!({"schema_version": 2, "event": "list-resources", "verify": true,
                "live_only": true, "resources": [{"resource": " USB0::Meter Serial::INSTR ",
                "live": true, "status": "live", "detail": "meter"}], "diagnostic_hints": []})
        } else {
            json!({"schema_version": 2, "ok": true, "status": "ok",
                "command": {"name": "list-resources"}, "data": {"resources": [
                {"name": " USB0::Power Serial::INSTR ", "reachable": true}], "count": 1},
                "warnings": [], "error": null})
        }
    }

    #[test]
    fn discovery_uses_selected_backend_and_reports_failure_without_fallback() {
        use std::{
            fs,
            time::{SystemTime, UNIX_EPOCH},
        };
        let dir = std::env::temp_dir().join(format!(
            "orchestrator-discovery-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        for tool in [ToolId::meters(), ToolId::scopes(), ToolId::powers()] {
            let manifest = json!({"schema_version":2,"event":"tool_manifest","tool_id":tool.as_str(),"tool_version":"test",
                "worker_protocol":{"compatibility_policy":"v3-only","schema_versions":[3]},
                "execution":{"model":"multi_job","context_binding":"per_command"},
                "features":{"common.async_jobs":{"contract_version":1}}});
            let resources = if tool == ToolId::scopes() {
                json!({"schema_version":2,"ok":true,"command":"list-resources",
                    "result":{"live_only":true,"live_resources":[{"resource":"opaque::Exact"}]}})
            } else {
                response(&tool)
            };
            let log = dir.join("arguments.txt");
            let fail = dir.join("fail");
            #[cfg(windows)]
            let executable = {
                let path = dir.join("discovery.cmd");
                fs::write(&path, format!("@echo off\r\nif \"%1\"==\"manifest\" goto manifest\r\necho %*>>\"{}\"\r\nif exist \"{}\" goto fail\r\necho {resources}\r\nexit /b 0\r\n:manifest\r\necho {manifest}\r\nexit /b 0\r\n:fail\r\necho backend unavailable 1>&2\r\nexit /b 1\r\n", log.display(), fail.display())).unwrap();
                path
            };
            #[cfg(unix)]
            let executable = {
                use std::os::unix::fs::PermissionsExt;
                let path = dir.join("discovery");
                fs::write(&path, format!("#!/bin/sh\nif [ \"$1\" = manifest ]; then printf '%s\\n' '{manifest}'; exit 0; fi\nprintf '%s\\n' \"$*\" >> '{}'\nif [ -f '{}' ]; then echo 'backend unavailable' >&2; exit 1; fi\nprintf '%s\\n' '{resources}'\n", log.display(), fail.display())).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
                path
            };
            let mut config = Config::default();
            config.set_executable_path(&tool, executable);
            for backend in [VisaBackend::System, VisaBackend::Py] {
                fs::write(&log, "").unwrap();
                assert_eq!(
                    list_live_resources(&dir, &config, &tool, backend)
                        .unwrap()
                        .len(),
                    1
                );
                let suffix = if backend == VisaBackend::System {
                    ""
                } else if tool == ToolId::powers() {
                    " --backend @py"
                } else {
                    " --visa-library @py"
                };
                assert_eq!(
                    fs::read_to_string(&log).unwrap().trim(),
                    format!("list-resources --live-only --json{suffix}")
                );
            }
            fs::write(&fail, "").unwrap();
            fs::write(&log, "").unwrap();
            assert!(
                list_live_resources(&dir, &config, &tool, VisaBackend::Py)
                    .unwrap_err()
                    .contains("backend unavailable")
            );
            let invocations = fs::read_to_string(&log).unwrap();
            assert_eq!(invocations.lines().count(), 1);
            assert!(invocations.contains("@py"));
            fs::remove_file(&fail).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tool_contracts_preserve_exact_addresses_and_accept_additive_fields() {
        for (tool, expected) in [
            (ToolId::meters(), " USB0::Meter Serial::INSTR "),
            (ToolId::powers(), " USB0::Power Serial::INSTR "),
        ] {
            let mut value = response(&tool);
            value["future_field"] = json!({"anything": true});
            assert_eq!(
                parse_resources(&tool, value.to_string().as_bytes()).unwrap()[0].resource,
                expected
            );
            let rows = if tool == ToolId::meters() {
                &mut value["resources"]
            } else {
                &mut value["data"]["resources"]
            };
            *rows = json!([]);
            assert!(
                parse_resources(&tool, value.to_string().as_bytes())
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn powers_preserves_identity_without_supported_model_metadata() {
        let mut value = response(&ToolId::powers());
        value["data"]["resources"] = json!([{
            "name": "USB0::POWER::INSTR", "reachable": true,
            "vendor_id": null, "model_id": null,
            "idn": {"manufacturer": "KEYSIGHT", "model": "E36312A",
                "serial": "MY123", "raw": "KEYSIGHT,E36312A,MY123,1.0",
                "firmware": "1.0", "future_field": true}
        }]);
        let candidates = parse_resources(&ToolId::powers(), value.to_string().as_bytes()).unwrap();
        assert_eq!(candidates.len(), 1);
        let candidate = &candidates[0];
        assert_eq!(candidate.resource, "USB0::POWER::INSTR");
        assert_eq!(candidate.manufacturer.as_deref(), Some("KEYSIGHT"));
        assert_eq!(candidate.model.as_deref(), Some("E36312A"));
        assert!(candidate.model_id.is_none());
        assert_eq!(candidate.serial.as_deref(), Some("MY123"));
        assert_eq!(
            candidate.identity.as_deref(),
            Some("KEYSIGHT,E36312A,MY123,1.0")
        );

        value["data"]["resources"][0]["idn"] = Value::Null;
        let candidates = parse_resources(&ToolId::powers(), value.to_string().as_bytes()).unwrap();
        assert_eq!(candidates[0].resource, "USB0::POWER::INSTR");
        assert!(candidates[0].manufacturer.is_none());
        assert!(candidates[0].model.is_none());
        assert!(candidates[0].model_id.is_none());
        assert!(candidates[0].serial.is_none());
        assert!(candidates[0].identity.is_none());
    }

    #[test]
    fn powers_preserves_canonical_model_id_from_discovery() {
        let mut value = response(&ToolId::powers());
        value["data"]["resources"][0]["model_id"] = json!("keysight-e36312a");
        let candidates = parse_resources(&ToolId::powers(), value.to_string().as_bytes()).unwrap();
        assert_eq!(candidates[0].model_id.as_deref(), Some("keysight-e36312a"));
    }

    #[test]
    fn meters_parses_trimmed_identity_and_optional_serial() {
        for (identity, serial) in [
            ("Keysight Technologies,34461A,MY456,1.0", Some("MY456")),
            (
                " Keysight Technologies , 34461A , MY456 , 1.0 ",
                Some("MY456"),
            ),
            ("Keysight Technologies,34461A,,1.0", None),
        ] {
            let mut value = response(&ToolId::meters());
            value["resources"][0]["resource"] = json!("USB0::METER::INSTR");
            value["resources"][0]["detail"] = json!(identity);
            let candidates =
                parse_resources(&ToolId::meters(), value.to_string().as_bytes()).unwrap();
            let candidate = &candidates[0];
            assert_eq!(candidate.resource, "USB0::METER::INSTR");
            assert_eq!(
                candidate.manufacturer.as_deref(),
                Some("Keysight Technologies")
            );
            assert_eq!(candidate.model.as_deref(), Some("34461A"));
            assert_eq!(candidate.serial.as_deref(), serial);
            assert_eq!(candidate.identity.as_deref(), Some(identity));
        }
    }

    #[test]
    fn malformed_meters_identity_preserves_resource_and_raw_detail() {
        for identity in [
            "unexpected identity",
            "",
            ",34461A,MY456,1.0",
            "Keysight, ,MY456,1.0",
            "Keysight,34461A",
            "A,B,C,D,E",
        ] {
            let mut value = response(&ToolId::meters());
            value["resources"][0]["detail"] = json!(identity);
            let candidates =
                parse_resources(&ToolId::meters(), value.to_string().as_bytes()).unwrap();
            let candidate = &candidates[0];
            assert_eq!(candidate.resource, " USB0::Meter Serial::INSTR ");
            assert_eq!(candidate.identity.as_deref(), Some(identity));
            assert!(candidate.manufacturer.is_none());
            assert!(candidate.model.is_none());
            assert!(candidate.serial.is_none());
        }
    }

    #[test]
    fn powers_structured_error_extracts_code_and_message() {
        let mut value = json!({"schema_version": 2, "ok": false, "status": "error",
            "command": {"name": "list-resources"}, "data": null,
            "error": {"type": "connection", "code": "resource_list_failed",
                "message": "Could not list VISA resources: backend unavailable", "retryable": true},
            "future_field": true});
        assert_eq!(
            powers_error_detail(value.to_string().as_bytes()).as_deref(),
            Some("resource_list_failed: Could not list VISA resources: backend unavailable")
        );
        for invalid in [Value::Null, json!(" "), json!(42)] {
            value["error"]["message"] = invalid;
            assert!(powers_error_detail(value.to_string().as_bytes()).is_none());
        }
        for bytes in [b"not json".as_slice(), b"{}", b""] {
            assert!(powers_error_detail(bytes).is_none());
        }
        assert!(powers_error_detail(response(&ToolId::powers()).to_string().as_bytes()).is_none());
    }

    #[test]
    fn malformed_and_unexpected_responses_are_rejected() {
        for tool in [ToolId::meters(), ToolId::powers()] {
            for bytes in [b"not json".as_slice(), b"{}", b"[]"] {
                assert!(parse_resources(&tool, bytes).is_err());
            }
            for invalid in [
                Value::Null,
                json!({}),
                json!([{}]),
                json!([{"resource": "", "name": " \t"}]),
            ] {
                let mut value = response(&tool);
                if tool == ToolId::meters() {
                    value["resources"] = invalid;
                } else {
                    value["data"]["resources"] = invalid;
                }
                assert!(parse_resources(&tool, value.to_string().as_bytes()).is_err());
            }
            for (field, invalid) in [
                ("schema_version", json!(2.0)),
                ("schema_version", json!(1)),
                (
                    if tool == ToolId::meters() {
                        "event"
                    } else {
                        "ok"
                    },
                    json!(false),
                ),
            ] {
                let mut value = response(&tool);
                value[field] = invalid;
                assert!(parse_resources(&tool, value.to_string().as_bytes()).is_err());
            }
        }
    }

    #[test]
    fn unsupported_tools_are_rejected_before_inspection() {
        for tool in [
            ToolId::new("unknown").unwrap(),
            ToolId::new("unsupported").unwrap(),
        ] {
            assert!(
                list_live_resources(
                    Path::new("unused"),
                    &Config::default(),
                    &tool,
                    VisaBackend::System
                )
                .unwrap_err()
                .contains("not supported")
            );
        }
    }
    #[test]
    fn scopes_discovery_preserves_opaque_resources_and_unknown_models() {
        let value = serde_json::json!({"schema_version":2,"ok":true,"command":"list-resources",
            "result":{"live_only":true,"live_resources":[
                {"resource":"vendor::Opaque/Case","model_id":"tektronix-tds2024b",
                    "idn":{"vendor":"TEKTRONIX","model":"TDS2024B","serial":"123","raw":"TEKTRONIX,TDS2024B,123,1"}},
                {"resource":"unknown::Exact","model_id":null,"idn":{"model":"Unknown"}}]}});
        let rows = parse_resources(&ToolId::scopes(), value.to_string().as_bytes()).unwrap();
        assert_eq!(rows[0].resource, "vendor::Opaque/Case");
        assert_eq!(rows[0].manufacturer.as_deref(), Some("TEKTRONIX"));
        assert_eq!(rows[0].model_id.as_deref(), Some("tektronix-tds2024b"));
        assert_eq!(rows[1].model_id, None);
        assert_eq!(rows[1].resource, "unknown::Exact");
        let mut invalid = value;
        invalid["ok"] = serde_json::json!(false);
        assert!(parse_resources(&ToolId::scopes(), invalid.to_string().as_bytes()).is_err());
    }
}
