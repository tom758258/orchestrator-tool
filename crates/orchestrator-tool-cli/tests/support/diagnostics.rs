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
    print_json_line(&json!({"event":"ready","run_id":"diagnostic","command_url":format!("{base}/command"),"status_url":format!("{base}/status"),"stop_url":format!("{base}/stop")}).to_string());
    loop {
        let req = accept_request(&listener);
        match req.path.as_str() {
            "/status" => {
                let model = if case.ends_with("-identity") {
                    "other"
                } else {
                    "keysight-dsox4024a"
                };
                let status = json!({"service":"scopes-tool","mode":"simulate","model":model});
                write_response(req.stream, 200, &status.to_string());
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
                    "serial-wrong" | "serial-wrong-exit" => result["rx_hex"] = json!("4f4c"),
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
                print_json_line(&event.to_string());
                if case == "serial-contradiction" {
                    event["result"]["rx_hex"] = json!("4242");
                    print_json_line(&event.to_string());
                }
            }
            "/stop" => {
                writeln!(log, "stop").unwrap();
                write_response(req.stream, 200, r#"{"ok":true}"#);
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
        if case != "scopes-identity" {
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
        if case == "serial-wrong-exit" {
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains("loopback") && err.contains("7"), "{err}");
        }
    }
    println!("Scopes and Serial CLI diagnostic checks passed");
}
