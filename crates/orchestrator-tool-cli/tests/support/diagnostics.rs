use super::*;
use serde_json::Value;

// Only the CLI's child process inherits this selector.
pub(super) fn fixture(args: &[OsString]) -> bool {
    let Ok(case) = env::var("ORCH_DIAGNOSTIC_CASE") else {
        return false;
    };
    let scopes = case.starts_with("scopes-");
    if args[0] == "manifest" {
        let mut manifest = fixture_manifest_json(&case);
        if case.ends_with("-incompatible") {
            manifest["execution"]["context_binding"] = json!("per_command");
        }
        println!("{manifest}");
        return true;
    }
    let mut log = fs::File::create_new(env::var_os("ORCH_DIAGNOSTIC_LOG").unwrap()).unwrap();
    writeln!(log, "{args:?}").unwrap();
    if case.ends_with("-startup") {
        return true;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let mut identity = if scopes {
        json!({"service":"scopes-tool","mode":"simulate","model":"keysight-dsox4024a"})
    } else {
        json!({"service":"serial-tool","mode":"simulate","transport":"serial",
            "simulation_profile_id":"loopback-v1","serial_settings":{"baud_rate":115200,
            "data_bits":8,"parity":"none","stop_bits":1,"flow_control":"none","timeout_ms":1000}})
    };
    let mut ready = identity.clone();
    ready["event"] = json!("ready");
    ready["run_id"] = json!("diagnostic");
    for endpoint in ["command", "status", "stop"] {
        ready[format!("{endpoint}_url")] = json!(format!("{base}/{endpoint}"));
    }
    match case.as_str() {
        "serial-ready-identity" => ready["simulation_profile_id"] = json!("periodic-rx-v1"),
        "serial-status-identity" => identity["serial_settings"]["baud_rate"] = json!(9600),
        "scopes-identity" => identity["model"] = json!("other"),
        _ => {}
    }
    print_json_line(&ready.to_string());
    let mut late = None;
    loop {
        let req = accept_request(&listener);
        match req.path.as_str() {
            "/status" => {
                identity["status"] = json!("ready");
                write_response(req.stream, 200, &identity.to_string());
            }
            "/command" => {
                let body: Value = serde_json::from_slice(&req.body).unwrap();
                writeln!(log, "{body}").unwrap();
                write_response(req.stream, 202, r#"{"worker_job_id":"probe"}"#);
                if case.ends_with("-no-terminal") {
                    continue;
                }
                let mut result = if scopes {
                    json!({"operation":"query","type":"average"})
                } else {
                    json!({"tx_bytes":2,"tx_hex":"4F4B","rx_bytes":2,"rx_hex":"4f4b"})
                };
                match case.as_str() {
                    "scopes-set" => result["operation"] = json!("set"),
                    "scopes-invalid" => result["type"] = json!("unknown"),
                    "serial-short" => {
                        result["rx_bytes"] = json!(1);
                        result["rx_hex"] = json!("4f");
                    }
                    "serial-wrong"
                    | "serial-wrong-exit"
                    | "serial-wrong-stop500"
                    | "serial-wrong-short-stop" => result["rx_hex"] = json!("4f4c"),
                    "serial-wrong-tx" => result["tx_hex"] = json!("0000"),
                    "serial-conflict" => result["timed_out"] = json!(true),
                    _ => {}
                }
                let mut event = json!({
                "event":"job_finished","worker_job_id":"probe","state":"succeeded",
                "ok":true,"exit_code":0,"result":result
                });
                if case == "serial-timeout" {
                    event["state"] = json!("failed");
                    event["ok"] = json!(false);
                    event["exit_code"] = json!(3);
                    event["error"] = json!({
                    "category":"execution","code":"serial_error","message":"timeout",
                    "details":{"reason":"read_timeout"}
                    });
                }
                if case == "scopes-wrong-job" {
                    event["worker_job_id"] = json!("other");
                    event["job_id"] = body["job_id"].clone();
                    event["command"] = body["command"].clone();
                }
                if case == "serial-ok" {
                    // Serial success can omit the optional exit code.
                    event.as_object_mut().unwrap().remove("exit_code");
                }
                print_json_line(&event.to_string());
                if case.ends_with("-late-code") {
                    event["exit_code"] = json!(7);
                    late = Some(event.to_string());
                }
                if case == "serial-contradiction" {
                    event["result"]["rx_hex"] = json!("4242");
                    print_json_line(&event.to_string());
                }
            }
            "/stop" => {
                writeln!(log, "stop").unwrap();
                if case.ends_with("-short-stop") {
                    // A successful status line followed by EOF inside the body.
                    let mut stream = req.stream;
                    stream
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\nConnection: close\r\n\r\n{}",
                        )
                        .unwrap();
                } else if case.ends_with("-stop500") {
                    write_response(
                        req.stream,
                        500,
                        r#"{"schema_version":3,"run_id":"diagnostic","status":"error","error":{"category":"worker","code":"stop_failed","message":"denied","details":{}}}"#,
                    );
                } else {
                    write_response(req.stream, 200, r#"{"ok":true}"#);
                }
                if let Some(event) = late {
                    print_json_line(&event);
                }
                fixture_summary();
                if case.ends_with("-exit") {
                    process::exit(7)
                }
                return true;
            }
            other => panic!("unexpected request {other}"),
        }
    }
}

pub(super) fn contract() {
    let root = tempfile::tempdir().unwrap();
    let cfg = root.path().join("tools.toml");
    let exe = env::current_exe().unwrap();
    fs::write(
        &cfg,
        format!("[tools]\nscopes = {exe:?}\nserial = {exe:?}\n"),
    )
    .unwrap();
    for case in [
        "scopes-ok",
        "scopes-late-code",
        "scopes-stop500",
        "scopes-short-stop",
        "serial-short-stop",
        "serial-wrong-short-stop",
        "serial-late-code",
        "serial-ready-identity",
        "serial-status-identity",
        "serial-wrong-stop500",
        "scopes-set",
        "scopes-invalid",
        "scopes-identity",
        "scopes-wrong-job",
        "scopes-incompatible",
        "serial-ok",
        "serial-wrong",
        "serial-wrong-tx",
        "serial-short",
        "serial-contradiction",
        "serial-timeout",
        "serial-conflict",
        "serial-startup",
        "serial-exit",
        "serial-wrong-exit",
        "serial-incompatible",
    ] {
        let tool = case.split_once('-').unwrap().0;
        let log = root.path().join(case);
        let out = process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .env("ORCH_DIAGNOSTIC_CASE", case)
            .env("ORCH_DIAGNOSTIC_LOG", &log)
            .arg("--config")
            .arg(&cfg)
            .args(["tools", "worker-check", tool])
            .output()
            .unwrap();
        let ok = case.ends_with("-ok");
        assert_eq!(
            out.status.code(),
            Some(if ok { 0 } else { 1 }),
            "{case}: {out:?}"
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).contains("worker-check: passed"),
            ok
        );
        if case.ends_with("-incompatible") {
            assert!(!log.exists());
            continue;
        }
        let lines = fs::read_to_string(log).unwrap();
        let mut trace = lines.lines();
        let args: Vec<String> = serde_json::from_str(trace.next().unwrap()).unwrap();
        let flag = |key: &str, value: &str| args.windows(2).any(|p| p == [key, value]);
        if tool == "serial" {
            assert!(
                flag("--mode", "simulate")
                    && flag("--simulation-profile-id", "loopback-v1")
                    && flag("--baud", "115200")
            );
            assert!(!args.iter().any(|a| matches!(
                a.as_str(),
                "--streaming" | "--port" | "--host" | "--tcp-port"
            )));
        } else {
            assert!(
                args.iter().any(|a| a == "--simulate") && flag("--model", "keysight-dsox4024a")
            );
        }
        if case == "serial-startup" {
            assert_eq!(trace.next(), None);
            continue;
        }
        if !case.ends_with("-identity") {
            let body: Value = serde_json::from_str(trace.next().unwrap()).unwrap();
            assert!(body.get("context").is_none());
            if tool == "serial" {
                assert_eq!(body["command"], "query");
                assert_eq!(
                    body["arguments"],
                    json!({"tx_hex":"4f4b","receive_mode":"fixed","expected_bytes":2})
                );
            } else {
                assert_eq!(body["command"], "acquisition");
                assert_eq!(body["arguments"], json!({"query":true}));
            }
        }
        assert_eq!(trace.next(), Some("stop"), "{case}: {out:?}");
        assert_eq!(trace.next(), None);
        if case.ends_with("-stop500") || case.ends_with("-short-stop") {
            let status = if case.ends_with("-stop500") {
                "500"
            } else {
                "200"
            };
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(
                err.contains(status) && (!case.contains("wrong") || err.contains("loopback")),
                "{err}"
            );
        }
        if case == "serial-wrong-exit" {
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains("loopback") && err.contains("7"), "{err}");
        }
    }
    for (case, expected) in [
        ("serial-ok", &[][..]),
        ("scopes-stop500", &["500"]),
        ("serial-wrong-short-stop", &["loopback", "200"]),
        ("serial-wrong-exit", &["loopback", "7"]),
        ("serial-late-code", &["conflicting"]),
    ] {
        let tool = case.split_once('-').unwrap().0;
        let log = root.path().join(format!("{case}.log"));
        let out = process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .env("ORCH_DIAGNOSTIC_CASE", case)
            .env("ORCH_DIAGNOSTIC_LOG", &log)
            .arg("--config")
            .arg(&cfg)
            .args(["tools", "worker-check", tool, "--json"])
            .output()
            .unwrap();
        let passed = expected.is_empty();
        assert_eq!(
            out.status.code(),
            Some(if passed { 0 } else { 1 }),
            "{case}: {out:?}"
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["tool"], tool);
        assert_eq!(report["mode"], "simulation");
        assert_eq!(report["passed"], passed);
        if passed {
            assert_eq!(report.get("error_stage"), Some(&Value::Null));
            assert_eq!(report["diagnostics"], json!([]));
        } else {
            assert_eq!(report["error_stage"], "worker-check");
            let messages = report["diagnostics"].as_array().unwrap();
            for part in expected {
                assert!(
                    messages.iter().any(|m| m.as_str().unwrap().contains(part)),
                    "{report}"
                );
            }
        }
        let trace = fs::read_to_string(log).unwrap();
        assert_eq!(trace.lines().count(), 3);
        assert_eq!(trace.lines().last(), Some("stop"));
    }
    println!("Scopes and Serial CLI diagnostic checks passed");
}
