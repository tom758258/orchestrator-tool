use super::*;

#[derive(Default)]
struct FixtureV3 {
    run_id: String,
    features: serde_json::Value,
    urls: serde_json::Value,
    current_path: String,
    current_body: serde_json::Value,
    jobs: HashMap<String, (String, String)>,
    ready_seen: bool,
    summary_seen: bool,
}

fn fixture_context() -> &'static Mutex<FixtureV3> {
    static STATE: OnceLock<Mutex<FixtureV3>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(FixtureV3::default()))
}

fn fake_error(value: serde_json::Value) -> serde_json::Value {
    if value.is_null() {
        return value;
    }
    if value.get("category").is_some() && value.get("details").is_some() {
        return value;
    }
    json!({"category":"execution",
        "code":value["code"].as_str().unwrap_or("fixture_failed"),
        "message":value["message"].as_str().unwrap_or("fixture failure"),
        "details":{}})
}

pub(super) fn fixture_event_json(line: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(line) else {
        return line.to_owned();
    };
    if !value.is_object()
        || (value["event"] == "ready"
            && value["timestamp_utc"].is_string()
            && value["features"].is_object())
    {
        return line.to_owned();
    }
    let mut state = fixture_context().lock().unwrap();
    if value["event"] == "ready" {
        state.ready_seen = true;
        state.run_id = value["run_id"].as_str().unwrap_or("fixture-run").to_owned();
        state.urls = json!({"status_url":value["status_url"],
            "command_url":value["command_url"],"stop_url":value["stop_url"]});
        state.features = if state.run_id.contains("meter") || state.run_id == "run-123" {
            json!({})
        } else {
            json!({"common.async_jobs":{"contract_version":1}})
        };
        value["features"] = state.features.clone();
    }
    if value["event"] == "status" {
        let state_str = value
            .get("worker_state")
            .and_then(serde_json::Value::as_str)
            .or_else(|| value.get("status").and_then(serde_json::Value::as_str))
            .unwrap_or("running");
        value["worker_state"] = json!(if state_str == "error" {
            "failed"
        } else if matches!(state_str, "starting" | "running" | "stopping") {
            state_str
        } else {
            "running"
        });
        if value.get("fatal_error").is_none() {
            value["fatal_error"] = json!(null);
        }
        if state.features.get("common.async_jobs").is_some() {
            if value.get("active_job").is_none() {
                value["active_job"] = json!(null);
            }
            if value.get("last_job").is_none() {
                value["last_job"] = json!(null);
            }
        }
    }
    if value["event"] == "summary" {
        state.summary_seen = true;
    }
    value["schema_version"] = json!(3);
    value["timestamp_utc"] = json!(FIXTURE_UTC);
    if value.get("run_id").is_none() && state.ready_seen {
        value["run_id"] = json!(state.run_id);
    }
    if value["event"] == "summary" {
        value["ok"] = value.get("ok").cloned().unwrap_or(json!(true));
        value["fatal_error"] = value.get("fatal_error").cloned().unwrap_or(json!(null));
        value["exit_code"] = value.get("exit_code").cloned().unwrap_or(json!(0));
    }
    if value["event"] == "error" {
        if value.get("scope").is_none() {
            value["scope"] = json!("worker");
        }
        if value.get("fatal").is_none() {
            value["fatal"] = json!(true);
        }
        let detail = value
            .get("error")
            .cloned()
            .unwrap_or_else(|| json!({"code":"startup_error","message":value["message"]}));
        value["error"] = fake_error(detail);
    }
    if value["event"] == "job_finished" {
        let worker_id = value["worker_job_id"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        if value.get("job_id").is_none() {
            if let Some((client, _)) = state.jobs.get(&worker_id) {
                value["job_id"] = json!(client);
            } else {
                value["job_id"] = json!(null);
            }
        }
        if value.get("command").is_none()
            && let Some((_, command)) = state.jobs.get(&worker_id)
        {
            value["command"] = json!(command);
        }
        if value.get("result").is_none() {
            value["result"] = json!(null);
        }
        let error = value.get("error").cloned().unwrap_or(json!(null));
        value["error"] = fake_error(error);
    }
    value.to_string()
}

pub(super) fn fixture_summary() {
    let should_emit = {
        let state = fixture_context().lock().unwrap();
        state.ready_seen && !state.summary_seen
    };
    if should_emit {
        print_json_line(r#"{"event":"summary","ok":true,"fatal_error":null,"exit_code":0}"#);
    }
}

fn fixture_status(value: &mut serde_json::Value, state: &FixtureV3) {
    value["schema_version"] = json!(3);
    value["timestamp_utc"] = json!(FIXTURE_UTC);
    value["run_id"] = json!(state.run_id);
    for key in ["status_url", "command_url", "stop_url"] {
        value[key] = state.urls[key].clone();
    }
    value["features"] = state.features.clone();
    let failed = value["status"] == "error" || value["worker_state"] == "failed";
    value["worker_state"] = json!(if failed { "failed" } else { "running" });
    if value.get("fatal_error").is_none() {
        value["fatal_error"] = json!(null);
    } else if !value["fatal_error"].is_null() {
        value["fatal_error"] = fake_error(value["fatal_error"].clone());
    }
    if value["fatal_error"].is_null() && failed {
        value["fatal_error"] = json!({"category":"worker",
            "code":"fixture_failure","message":"fixture failed","details":{}});
    }
    if state.features.get("common.async_jobs").is_some() {
        if value.get("active_job").is_none() {
            value["active_job"] = json!(null);
        }
        if value.get("last_job").is_none() {
            value["last_job"] = json!(null);
        }
        for name in ["active_job", "last_job"] {
            if value[name].is_null() {
                continue;
            }
            let job_id = value[name]["worker_job_id"]
                .as_str()
                .unwrap_or("unknown-job")
                .to_owned();
            let old = value[name]
                .get("status")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned);
            if let Some(old) = old {
                let mapped = if old == "accepted" { "queued" } else { &old };
                value[name]["state"] = json!(mapped);
            }
            let current_state = value[name]["state"]
                .as_str()
                .unwrap_or("running")
                .to_owned();
            value[name]["timestamp_utc"] = json!(FIXTURE_UTC);
            if let Some((client, command)) = state.jobs.get(&job_id) {
                value[name]["job_id"] = json!(client);
                value[name]["command"] = json!(command);
            } else {
                value[name]["job_id"] = json!(null);
                value[name]["command"] = json!("fixture-other-job");
            }
            if matches!(current_state.as_str(), "succeeded" | "failed" | "cancelled") {
                value[name]["ok"] = json!(current_state == "succeeded");
                if value[name].get("result").is_none() {
                    value[name]["result"] = json!(null);
                }
                value[name]["error"] = if current_state == "failed" {
                    fake_error(
                        value[name]
                            .get("error")
                            .cloned()
                            .unwrap_or(json!({"message":"fixture job failed"})),
                    )
                } else {
                    json!(null)
                };
            }
        }
    }
}

fn fixture_http_json(status_code: u16, body: &str) -> String {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(body) else {
        if body.trim().is_empty() {
            return if status_code == 200 || status_code == 202 {
                let state = fixture_context().lock().unwrap();
                json!({"schema_version":3,"run_id":state.run_id,
                    "status":"accepted","error":null})
                .to_string()
            } else {
                body.to_owned()
            };
        }
        return body.to_owned();
    };
    let mut state = fixture_context().lock().unwrap();
    if !value.is_object() {
        return body.to_owned();
    }
    let current_path = state.current_path.clone();
    match current_path.as_str() {
        "/status" if status_code == 200 => fixture_status(&mut value, &state),
        "/stop" if status_code == 200 || status_code == 202 => {
            value = json!({"schema_version":3,"run_id":state.run_id,
                "status":"accepted","error":null});
        }
        "/command" if status_code == 202 && state.current_body.get("command").is_some() => {
            let request = state.current_body.clone();
            let command = request["command"]
                .as_str()
                .unwrap_or("fixture-command")
                .to_owned();
            let client = value
                .get("job_id")
                .and_then(serde_json::Value::as_str)
                .or_else(|| request["job_id"].as_str())
                .unwrap_or("fixture-client")
                .to_owned();
            let worker = value["worker_job_id"].as_str().unwrap_or("").to_owned();
            let kind = if command == "software_trigger" {
                "control"
            } else {
                "async_job"
            };
            if kind == "async_job" && !worker.is_empty() {
                state
                    .jobs
                    .insert(worker.clone(), (client.clone(), command.clone()));
            }
            let run_id = value["run_id"].as_str().unwrap_or(&state.run_id);
            value = json!({"schema_version":3,"run_id":run_id,
                "status":"accepted","error":null,"command":command,"job_id":client,
                "kind":kind,"worker_job_id":if kind == "control" {
                    json!(null)
                } else { json!(worker) }});
        }
        "/command" if matches!(status_code, 400 | 409 | 429 | 500) => {
            value["schema_version"] = json!(3);
            value["run_id"] = json!(state.run_id);
            value["command"] = state.current_body["command"].clone();
            value["job_id"] = state.current_body["job_id"].clone();
            if value.get("kind").is_none() {
                value["kind"] = json!("async_job");
            }
            value["worker_job_id"] = json!(null);
            value["error"] = json!({"category":"admission","code":"queue_full",
                "message":"queue_full","details":{}});
        }
        _ => {}
    }
    value.to_string()
}

pub(super) struct TestRequest {
    pub(super) stream: TcpStream,
    pub(super) method: String,
    pub(super) path: String,
    pub(super) content_type: Option<String>,
    pub(super) body: Vec<u8>,
}

pub(super) fn accept_request(listener: &TcpListener) -> TestRequest {
    let (stream, _) = listener.accept().unwrap();
    read_request(stream)
}

pub(super) fn read_request(stream: TcpStream) -> TestRequest {
    // Background fixtures accept from a nonblocking listener. On Windows the
    // accepted socket can also be nonblocking, but this parser reads synchronously.
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut request_parts = request_line.split_ascii_whitespace();
    let method = request_parts.next().unwrap().to_owned();
    let path = request_parts.next().unwrap().to_owned();
    let mut content_length = 0;
    let mut content_type = None;

    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" || line == "\n" {
            break;
        }

        let (name, value) = line.split_once(':').unwrap();
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.parse().unwrap();
        } else if name.eq_ignore_ascii_case("content-type") {
            content_type = Some(value.to_owned());
        }
    }

    let mut body = vec![0; content_length];
    reader.read_exact(&mut body).unwrap();

    {
        let mut state = fixture_context().lock().unwrap();
        state.current_path = path.clone();
        state.current_body = serde_json::from_slice(&body).unwrap_or(json!({}));
    }
    TestRequest {
        stream,
        method,
        path,
        content_type,
        body,
    }
}

pub(super) fn write_response(mut stream: TcpStream, status: u16, body: &str) {
    let converted = fixture_http_json(status, body);
    let body = converted.as_str();
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        500 => "Internal Server Error",
        409 => "Conflict",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => unreachable!(),
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    stream.flush().unwrap();
}

pub(super) fn print_json_line(line: &str) {
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    let converted = fixture_event_json(line);
    writeln!(stdout, "{converted}").unwrap();
    stdout.flush().unwrap();
}

pub(super) fn fixture_manifest_json(scenario: &str) -> serde_json::Value {
    let name = if scenario.starts_with("serial-") {
        "serial"
    } else if scenario.starts_with("meters-") {
        "meters"
    } else if scenario.starts_with("scopes-") {
        "scopes"
    } else if scenario == "conformance-extra-tool" {
        "auxiliary"
    } else {
        "powers"
    };
    let (model, binding, features) = match name {
        "meters" => (
            "run_bound",
            "startup",
            json!({"common.streaming":{"contract_version":1,"lifecycles":["run_bound"]}}),
        ),
        "serial" => (
            "multi_job",
            "startup",
            json!({"common.async_jobs":{"contract_version":1},
                "common.streaming":{"contract_version":1,"lifecycles":["run_bound"]}}),
        ),
        "scopes" if scenario.starts_with("scopes-reject-") => (
            "multi_job",
            "startup",
            json!({"common.async_jobs":{"contract_version":1},
                "common.streaming":{"contract_version":1,"lifecycles":["deferred_start"]}}),
        ),
        "scopes" | "auxiliary" => (
            "multi_job",
            "startup",
            json!({"common.async_jobs":{"contract_version":1}}),
        ),
        _ => (
            "multi_job",
            "per_command",
            json!({"common.async_jobs":{"contract_version":1}}),
        ),
    };
    json!({
        "event":"tool_manifest","schema_version":2,"tool_id":name,
        "tool_version":"fixture","worker_protocol":{
            "compatibility_policy":"v3-only","schema_versions":[3]},
        "execution":{"model":model,"context_binding":binding},
        "features":features,
        "commands":if scenario.starts_with("meters-command-") {
            json!({"software_trigger":{"kind":"control"}})
        } else if name == "serial" {
            json!({
                "send":{"kind":"async_job"},
                "send-file":{"kind":"async_job"},
                "receive":{"kind":"async_job"},
                "query":{"kind":"async_job"},
                "run-sequence":{"kind":"async_job"}
            })
        } else {
            json!({})
        }
    })
}

pub(super) fn fixture_manifest(scenario: &str) -> ToolManifest {
    let document = fixture_manifest_json(scenario);
    let expected = ToolId::new(document["tool_id"].as_str().unwrap()).unwrap();
    parse_manifest(&document.to_string(), &expected).unwrap()
}

pub(super) fn fixture_spec(scenario: &str) -> WorkerLaunchSpec {
    WorkerLaunchSpec::new(
        env::current_exe().unwrap(),
        [OsString::from(FIXTURE_ARGUMENT), OsString::from(scenario)],
    )
    .with_manifest(fixture_manifest(scenario))
}

pub(super) fn run_extra_v3_tool_fixture() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    print_json_line(
        &json!({"schema_version":3,"event":"ready",
        "timestamp_utc":FIXTURE_UTC,"run_id":"extra-tool-run",
        "features":{"common.async_jobs":{"contract_version":1}},
        "status_url":format!("{base}/status"),
        "command_url":format!("{base}/command"),
        "stop_url":format!("{base}/stop")})
        .to_string(),
    );
    // Explicitly new Tool identity, but no production Common parser changes.
    {
        let mut context = fixture_context().lock().unwrap();
        context.ready_seen = true;
        context.run_id = "extra-tool-run".into();
        context.urls = json!({"status_url":format!("{base}/status"),
            "command_url":format!("{base}/command"),
            "stop_url":format!("{base}/stop")});
        context.features = json!({"common.async_jobs":{"contract_version":1}});
    }
    let request = accept_request(&listener);
    assert_eq!(request.path, "/command");
    let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(body["command"], "do-work");
    write_response(
        request.stream,
        202,
        &json!({
            "schema_version":3,"run_id":"extra-tool-run",
            "status":"accepted","command":"do-work","kind":"async_job",
            "job_id":body["job_id"],"worker_job_id":"extra-w1","error":null
        })
        .to_string(),
    );
    print_json_line(
        &json!({"schema_version":3,"event":"job_finished",
            "run_id":"extra-tool-run","timestamp_utc":FIXTURE_UTC,
            "worker_job_id":"extra-w1","job_id":body["job_id"],"command":"do-work",
            "state":"succeeded","ok":true,"result":{"answer":42},"error":null
        })
        .to_string(),
    );
    // The orchestrator may poll read-only status before observing JSONL.
    // Both a complete terminal snapshot and the terminal event are valid.
    loop {
        let request = accept_request(&listener);
        match request.path.as_str() {
            "/status" => write_response(
                request.stream,
                200,
                &json!({
                    "schema_version":3,
                    "timestamp_utc":FIXTURE_UTC,
                    "run_id":"extra-tool-run",
                    "worker_state":"running",
                    "fatal_error":null,
                    "features":{"common.async_jobs":{"contract_version":1}},
                    "status_url":format!("{base}/status"),
                    "command_url":format!("{base}/command"),
                    "stop_url":format!("{base}/stop"),
                    "active_job":null,
                    "last_job":{
                        "timestamp_utc":FIXTURE_UTC,
                        "worker_job_id":"extra-w1",
                        "job_id":body["job_id"],
                        "command":"do-work",
                        "state":"succeeded",
                        "ok":true,
                        "result":{"answer":42},
                        "error":null
                    }
                })
                .to_string(),
            ),
            "/stop" => {
                write_response(request.stream, 200, r#"{"ok":true}"#);
                break;
            }
            other => panic!("unexpected additional v3 HTTP path: {other}"),
        }
    }
}

pub(super) fn run_stream_readiness_fixture(scenario: &str) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let run_id = format!("{scenario}-run");
    let features = json!({"common.streaming":{"contract_version":1,"lifecycles":["run_bound"]}});
    {
        let mut state = fixture_context().lock().unwrap();
        state.ready_seen = true;
        state.run_id = run_id.clone();
        state.features = features.clone();
        state.urls = json!({"status_url":format!("{base}/status"),
            "command_url":format!("{base}/command"),
            "stop_url":format!("{base}/stop")});
    }
    print_json_line(
        &json!({"event":"ready","schema_version":3,"timestamp_utc":FIXTURE_UTC,
            "run_id":run_id,"features":features,
            "status_url":format!("{base}/status"),
            "command_url":format!("{base}/command"),
            "stop_url":format!("{base}/stop"),
            "stream":{"lifecycle":"run_bound"}})
        .to_string(),
    );
    let state = if scenario == "meters-stream-ended" {
        "ended"
    } else {
        "active"
    };
    print_json_line(
        &json!({"event":"status","run_id":run_id,
            "worker_state":"running","fatal_error":null,
            "stream":{"lifecycle":"run_bound","state":state}})
        .to_string(),
    );
    match scenario {
        "meters-stream-active" | "meters-stream-stale-status" => print_json_line(
            &json!({"event":"sample","run_id":run_id,"value":12.3,"unit":"V"}).to_string(),
        ),
        "meters-stream-fatal" => print_json_line(
            &json!({"event":"error","run_id":run_id,"scope":"worker","fatal":true,
                "error":{"category":"worker","code":"source_failed",
                    "message":"source failed","details":{}}})
            .to_string(),
        ),
        "meters-stream-ended" => {}
        _ => panic!("unknown stream fixture {scenario}"),
    }
    let http_state = if scenario == "meters-stream-stale-status" {
        "waiting"
    } else {
        "active"
    };
    loop {
        let request = accept_request(&listener);
        match request.path.as_str() {
            "/status" => write_response(
                request.stream,
                200,
                &json!({"worker_state":"running","fatal_error":null,
                    "stream":{"lifecycle":"run_bound","state":http_state}})
                .to_string(),
            ),
            "/stop" => {
                write_response(request.stream, 200, r#"{"ok":true}"#);
                break;
            }
            other => panic!("unexpected stream readiness request {other}"),
        }
    }
}

// Isolate Live settings and lock files with XDG, and limit only the child CLI's
// output file size for the real write failure cases.
#[cfg(target_os = "linux")]
pub(super) fn cli_failure_reports() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let exe = env::current_exe().unwrap();
    let load_exe = electronicload_tests::executable_for(dir, "drain");
    let config = format!(
        "[tools]\nelectronicload='{1}'\npowers='{0}'\nscopes='{0}'\nserial='{0}'\nmeters='{0}'\n[live_resources]\nps='USB::FAKE'\n[live_resource_identities.ps]\nmodel_id='keysight-e36312a'\n",
        exe.display(),
        load_exe.display()
    );
    fs::write(dir.join("lab.toml"), config).unwrap();
    let marker = dir.join("actions");
    let prepare = |scenario: &str,
                   command: &str,
                   approval: Option<&str>,
                   limit: bool,
                   output: Option<(&str, &Path)>| {
        let mut cli = if limit {
            let mut child = process::Command::new("sh");
            child.args([
                "-c",
                "trap '' XFSZ && ulimit -f \"$1\" && shift && exec \"$@\"",
                "sh",
                if scenario == "serial-header" {
                    "0"
                } else {
                    "1"
                },
                env!("CARGO_BIN_EXE_orchestrator-tool"),
            ]);
            child
        } else {
            process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
        };
        let mode = if scenario.starts_with("live-") {
            "live"
        } else {
            "simulation"
        };
        cli.current_dir(dir)
            .env("XDG_DATA_HOME", dir)
            .env("XDG_CACHE_HOME", dir)
            .env("ORCHESTRATOR_TEST_CLI_WORKER", scenario)
            .env(CLEANUP_MARKER_ENV, &marker)
            .args([
                command,
                "input.json",
                "--mode",
                mode,
                "--config",
                "lab.toml",
                "--json",
            ]);
        if let Some(code) = approval {
            cli.args(["--confirm-live", code]);
        }
        if let Some((format, root)) = output {
            cli.args(["--format", format, "--output-dir"]).arg(root);
        } else if command == "run"
            && (!scenario.starts_with("scopes-") || scenario.starts_with("scopes-reject-"))
        {
            cli.args(["--format", "stream-csv"]);
        }
        cli
    };
    let invoke = |scenario: &str,
                  command: &str,
                  approval: Option<&str>,
                  limit,
                  output: Option<(&str, &Path)>| {
        let output = prepare(scenario, command, approval, limit, output)
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(if command == "run" { 1 } else { 0 }),
            "{output:?}"
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let call = |scenario: &str, command: &str, approval: Option<&str>, limit| {
        invoke(scenario, command, approval, limit, None)
    };
    let stages = |report: &serde_json::Value| {
        report["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["stage"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut input: serde_json::Value = serde_json::from_slice(
        &fs::read("examples/serial-05-background-tx-rx/template.json").unwrap(),
    )
    .unwrap();
    let steps = &mut input["workflow"]["steps"];
    *steps = json!([
        steps[0],
        steps[1],
        steps.as_array().unwrap().last().unwrap()
    ]);
    fs::write(dir.join("input.json"), input.to_string()).unwrap();
    let header = call("serial-header", "run", None, true);
    assert_eq!(stages(&header), ["stream"], "{header}");
    assert!(!marker.exists());
    assert_eq!(header["files"][0]["rows"], 0);
    assert_eq!(header["files"][0]["complete"], false);
    // With a 255-byte component limit the first nine names fit, but the
    // tenth does not. No Worker should have started, even for the first one.
    let mut long = input.clone();
    let id = "a".repeat(227);
    long["backgrounds"][0]["id"] = json!(id);
    let steps = &mut long["workflow"]["steps"];
    for step in steps.as_array_mut().unwrap() {
        step["background_id"] = json!(id);
    }
    *steps = json!([{"type":"for","id":"loop","variable":"i",
        "range":{"start":"1","stop":"10","step":"1"},"steps":steps}]);
    fs::write(dir.join("input.json"), long.to_string()).unwrap();
    let rejected = call("serial-exit", "run", None, false);
    assert_eq!(stages(&rejected), ["output"], "{rejected}");
    assert_eq!(rejected["workflow_status"], "not_started");
    assert_eq!(rejected["files"], json!([]));
    assert!(!marker.exists());
    fs::write(dir.join("input.json"), input.to_string()).unwrap();
    let exit = call("serial-exit", "run", None, false);
    assert_eq!(stages(&exit), ["shutdown"], "{exit}");
    assert!(marker.exists());
    for automatic in [true, false] {
        let mut drain = input.clone();
        let steps = drain["workflow"]["steps"].as_array_mut().unwrap();
        steps.remove(1); // No Wait Next. RX events arrive only during stop.
        if automatic {
            steps.pop();
        }
        fs::write(dir.join("input.json"), drain.to_string()).unwrap();
        let report = call("serial-drain", "run", None, true);
        assert_eq!(stages(&report), ["stream"], "{report}");
        assert_eq!(report["status"], "failed");
        assert_eq!(
            report["workflow_status"],
            if automatic { "succeeded" } else { "failed" },
            "{report}"
        );
        assert_eq!(report["backgrounds"][0]["rows"], 1);
        assert_eq!(report["files"][0]["rows"], 0);
        assert_eq!(report["files"][0]["complete"], false);

        for (scenario, expected) in [
            ("serial-csv-first-drain", ["stream", "execution"]),
            ("serial-rx-first-drain", ["execution", "stream"]),
        ] {
            let report = call(scenario, "run", None, true);
            assert_eq!(stages(&report), expected, "{report}");
            assert_eq!(report["workflow_status"], "failed", "{report}");
            let data = &report["backgrounds"][0];
            assert_eq!(data["rows"], 1);
            assert_eq!(data["quality"], "incomplete");
            for message in ["Background CSV", "Serial RX byte count mismatch"] {
                assert_eq!(
                    data["error"].as_str().unwrap().matches(message).count(),
                    1,
                    "{report}"
                );
            }
        }
    }
    // The Worker sends 1,025 valid RX events on automatic stop. Hit the file
    // limit either on the foreground commit or while writing the RX rows.
    let mut buffered = input.clone();
    for (capture, value) in [(false, "Z".repeat(2048)), (true, "ok".to_owned())] {
        buffered["workflow"]["steps"] = json!([input["workflow"]["steps"][0],
            {"type":"output","id":"out","page":"Page","name":"n",
                "value":{"source":"literal","value":value}}
        ]);
        buffered["workflow"]["steps"][0]["capture"] = json!(capture);
        for policy in ["fail-run", "continue"] {
            buffered["workflow"]["interaction"]["buffer"]["overflow_policy"] = json!(policy);
            fs::write(dir.join("input.json"), buffered.to_string()).unwrap();
            let report = call("serial-buffer-overflow-tail-valid", "run", None, true);
            assert_eq!(report["pages"][0]["committed_rows"], 1);
            if capture {
                assert_eq!(report["backgrounds"][0]["rows"], 1025);
                assert_eq!(report["backgrounds"][0]["quality"], "incomplete");
            } else {
                assert_eq!(report["files"][0]["rows"], 0);
                assert_eq!(report["files"][0]["complete"], false);
            }
            if policy == "fail-run" {
                assert_eq!(stages(&report), ["stream", "execution"], "{report}");
                assert_eq!(report["workflow_status"], "failed");
                let message = report["errors"][1]["message"].as_str().unwrap();
                assert!(message.contains("serial-rx") && message.contains("Data Buffer overflow"));
            } else {
                assert_eq!(stages(&report), ["stream"], "{report}");
                assert_eq!(report["workflow_status"], "succeeded");
            }
        }
    }
    // Fail the background writer during automatic Load OFF, before Serial stop.
    let mut load = input.clone();
    load["tool_instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"load","tool":"electronicload","setup":{}}));
    load["workflow"]["steps"] = json!([input["workflow"]["steps"][0],
        {"type":"tool-action","id":"activate","target":"load","action":"input-on","arguments":{}},
        {"type":"output","id":"out","name":"n","page":"Page","value":{"source":"literal","value":7}}
    ]);
    fs::write(dir.join("input.json"), load.to_string()).unwrap();
    let report = invoke(
        "serial-load-drain",
        "run",
        None,
        true,
        Some(("stream-csv", &dir.join("drain"))),
    );
    assert_eq!(stages(&report), ["stream"], "{report}");
    assert_eq!(report["cleanup"][0]["off"], "confirmed");
    assert_eq!(report["backgrounds"][0]["rows"], 1);
    assert_eq!(report["workflow_status"], "succeeded", "{report}");
    assert!(report["files"].as_array().unwrap().iter().any(|f| {
        f["path"].as_str().unwrap().ends_with("/Page.csv")
            && f["rows"] == 1
            && f["complete"] == true
    }));
    let mut meters = input.clone();
    meters["tool_instances"][0]["tool"] = json!("meters");
    meters["tool_instances"][0]["setup"] = json!(MetersSetup {
        trigger_mode: MetersTriggerMode::ImmediateCustom,
        allow_buffer_overflow_risk: true,
        ..Default::default()
    });
    fs::write(dir.join("input.json"), meters.to_string()).unwrap();
    let exit = call("meters-exit", "run", None, false);
    assert_eq!(stages(&exit), ["shutdown"], "{exit}");

    meters["workflow"]["steps"] = json!([meters["workflow"]["steps"][0]]);
    fs::write(dir.join("input.json"), meters.to_string()).unwrap();
    let check_sample_failure = |scenario, reason, rows: usize| {
        let report = call(scenario, "run", None, true);
        let mut errors = stages(&report);
        errors.sort();
        assert_eq!(errors, ["execution", "stream"], "{report}");
        assert_eq!(report["workflow_status"], "failed");
        let data = &report["backgrounds"][0];
        assert_eq!(data["rows"], rows);
        assert_eq!(data["quality"], "incomplete");
        for (stage, message) in [("execution", reason), ("stream", "Background CSV")] {
            let issue = report["errors"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["stage"] == stage)
                .unwrap();
            assert!(
                issue["message"].as_str().unwrap().contains(message),
                "{report}"
            );
            assert_eq!(
                data["error"].as_str().unwrap().matches(message).count(),
                1,
                "{report}"
            );
        }
        assert_eq!(report["files"][0]["rows"], rows - 1);
        assert_eq!(report["files"][0]["complete"], false);
    };
    check_sample_failure("meters-duplicate-drain", "sequence gap or duplicate", 2);

    meters["tool_instances"][0]["setup"] = json!(MetersSetup {
        trigger_mode: MetersTriggerMode::Software,
        ..Default::default()
    });
    meters["backgrounds"][0]["command_trigger"] = json!(true);
    meters["workflow"]["steps"] = json!([meters["workflow"]["steps"][0],
        {"type":"bg-interaction","id":"send","background_id":meters["backgrounds"][0]["id"],
         "operation":{"kind":"command","command":"software-trigger","wait_for_completion":true}}
    ]);
    fs::write(dir.join("input.json"), meters.to_string()).unwrap();
    check_sample_failure("meters-command-extra", "Uncorrelated Meters sample", 2);
    check_sample_failure("meters-command-mismatch", "Command ID mismatch", 1);

    input["workflow"]["steps"][2] = json!({"type":"assert","id":"fail",
        "left":{"source":"literal","value":false},"operator":"equal",
        "right":{"source":"literal","value":true},"message":"injection"});
    fs::write(dir.join("input.json"), input.to_string()).unwrap();
    let both = call("serial-exit", "run", None, false);
    assert_eq!(stages(&both), ["execution", "shutdown"], "{both}");

    fs::copy(
        "examples/scopes-06-background-cycles/template.json",
        dir.join("input.json"),
    )
    .unwrap();
    for (scenario, expected) in [
        ("scopes-reject-clean", vec!["execution"]),
        ("scopes-reject-exit", vec!["execution", "shutdown"]),
        (
            "scopes-reject-missing-summary",
            vec!["execution", "shutdown"],
        ),
    ] {
        let report = call(scenario, "run", None, false);
        assert_eq!(stages(&report), expected, "{report}");
        assert!(
            report["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("409")
        );
        assert_eq!(report["files"][0]["rows"], 0);
        assert_eq!(report["files"][0]["complete"], false);
    }
    // Both directory levels fit, but appending the output name exceeds PATH_MAX.
    let run_name = Path::new(header["output_dir"].as_str().unwrap())
        .file_name()
        .unwrap();
    let too_long = |scenario: &str, format: &str, available: usize| {
        let length = nix::libc::PATH_MAX as usize - run_name.len() - 3 - available;
        let mut root = dir.to_owned();
        while length - root.as_os_str().len() > 240 {
            root.push("x".repeat(199));
        }
        root.push("x".repeat(length - root.as_os_str().len() - 1));
        let report = invoke(scenario, "run", None, false, Some((format, &root)));
        assert_eq!(stages(&report), ["output"], "{report}");
        assert_eq!(report["workflow_status"], "not_started");
        let folder = Path::new(report["output_dir"].as_str().unwrap());
        assert!(folder.read_dir().unwrap().next().is_none());
    };
    let mut page = input.clone();
    page["tool_instances"] = json!([]);
    page["backgrounds"] = json!([]);
    page["workflow"]["steps"] = json!([{"type":"output","id":"out","name":"v","page":"Data",
        "value":{"source":"literal","value":7}}]);
    fs::write(dir.join("input.json"), page.to_string()).unwrap();
    too_long("scopes-files", "csv", "Data.csv".len() - 1);
    too_long("scopes-files", "xlsx", "Results.xlsx".len() - 1);
    // The page takes the first name. Only the extra "-1" exceeds PATH_MAX.
    let mut collision = input.clone();
    collision["workflow"]["steps"][2] = json!({"type":"output","id":"out","name":"n",
        "page":"serial-rx-capture-1-part-1","value":{"source":"literal","value":7}});
    fs::write(dir.join("input.json"), collision.to_string()).unwrap();
    fs::remove_file(&marker).unwrap();
    too_long(
        "serial-exit",
        "csv",
        "serial-rx-capture-1-part-1.csv".len() + 1,
    );
    assert!(!marker.exists());
    fs::copy(
        "tests/fixtures/scopes/capture-screenshot.json",
        dir.join("input.json"),
    )
    .unwrap();
    too_long("scopes-files", "csv", 32);
    for scenario in [
        "scopes-files",
        "scopes-files-replaced",
        "scopes-files-truncated",
    ] {
        let report = call(scenario, "run", None, false);
        assert_eq!(report["workflow_status"], "succeeded", "{report}");
        assert_eq!(stages(&report), ["export"]);
        let files = report["files"].as_array().unwrap();
        assert!(
            files
                .iter()
                .any(|f| f["complete"] == false
                    && f["path"].as_str().unwrap().ends_with("-meta.json"))
        );
        assert!(
            files
                .iter()
                .any(|f| f["complete"] == true && f["path"].as_str().unwrap().ends_with(".png"))
        );
        assert!(files.iter().all(|file| {
            let path = file["path"].as_str().unwrap();
            path.starts_with("Scopes/scopes-")
                && Path::new(report["output_dir"].as_str().unwrap())
                    .join(path)
                    .is_file()
        }));
        // Only the second of two captures is disturbed.
        let mut waveforms: Vec<_> = files
            .iter()
            .filter(|file| file["path"].as_str().unwrap().ends_with(".csv"))
            .map(|file| file["complete"].as_bool().unwrap())
            .collect();
        waveforms.sort();
        if scenario == "scopes-files-truncated" {
            assert_eq!(waveforms, [false, true], "{report}");
        } else {
            assert_eq!(waveforms, [true], "{report}");
        }
    }
    // Empty at job_finished, before any shutdown-time change to a file.
    for key in ["csv", "meta", "output"] {
        let report = call(&format!("scopes-files-empty-{key}"), "run", None, false);
        assert_eq!(stages(&report), ["execution"], "{report}");
        assert_eq!(report["workflow_status"], "failed");
        let error = report["errors"][0]["message"].as_str().unwrap();
        assert!(error.contains("empty") && error.contains(key), "{error}");
        assert!(!report["files"].as_array().unwrap().is_empty());
        assert!(
            report["files"]
                .as_array()
                .unwrap()
                .iter()
                .all(|f| f["complete"] == false)
        );
    }
    let double = call("scopes-failed", "run", None, false);
    assert_eq!(stages(&double), ["execution", "shutdown"], "{double}");
    for (scenario, limit, in_loop, off, expected) in [
        (
            "live-queue-failure",
            false,
            false,
            "confirmed",
            vec!["cleanup"],
        ),
        (
            "live-readback-failure",
            false,
            false,
            "unconfirmed",
            vec!["cleanup"],
        ),
        (
            "live-both-failed",
            false,
            false,
            "unconfirmed",
            vec!["execution", "cleanup"],
        ),
        ("live-success", true, false, "confirmed", vec!["stream"]),
        ("live-success", true, true, "confirmed", vec!["stream"]),
        (
            "live-cleanup-failure",
            true,
            false,
            "unconfirmed",
            vec!["stream", "cleanup"],
        ),
    ] {
        let mut out = json!({"type":"output","id":"out","name":"data","page":"A",
            "value":{"source":"literal","value":"x".repeat(2048)}});
        if in_loop {
            out = json!({"type":"for","id":"loop","variable":"i","range":{"start":"0","stop":"3","step":"1"},"steps":[out]});
        }
        let input = json!({"name":"Run","tool_instances":[{"id":"ps","tool":"powers","setup":{}}],
        "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
        "steps":[
            {"type":"tool-action","id":"set","target":"ps","action":"set-output","arguments":{"channel":1,"voltage":5.0}},
            {"type":"tool-action","id":"on","target":"ps","action":"output-on","arguments":{"channel":1}},
            {"type":"tool-action","id":"off","target":"ps","action":"output-off","arguments":{"channel":1}},out
        ]}});
        fs::write(dir.join("input.json"), input.to_string()).unwrap();
        fs::write(&marker, "").unwrap();
        let preview = call(scenario, "validate", None, false);
        let report = call(
            scenario,
            "run",
            preview["live"]["confirmation_code"].as_str(),
            limit,
        );
        assert_eq!(stages(&report), expected, "{scenario}: {report}");
        assert_eq!(report["cleanup"][0]["off"], off);
        assert_eq!(report["status"], "failed");
        if limit {
            assert_eq!(report["pages"][0]["committed_rows"], 1);
            assert_eq!(report["files"][0]["rows"], 0);
            assert_eq!(report["files"][0]["complete"], false);
            assert_eq!(
                fs::read_to_string(&marker).unwrap(),
                "set\noutput-on\noutput-off\nsafe-off\nstop\n"
            );
            if scenario == "live-success" {
                assert_eq!(
                    report["workflow_status"],
                    if in_loop { "failed" } else { "succeeded" }
                );
            }
        }
    }

    // Exercise both paths independently. Leave the stderr pipe open and
    // completely unread until after the process has exited.
    for scenario in [
        "live-stop-success",
        "live-stop-stderr",
        "live-stop-cleanup-failure",
    ] {
        let mut steps = vec![
            json!({"type":"tool-action","id":"set","target":"ps","action":"set-output","arguments":{"channel":1,"voltage":5.0}}),
        ];
        if scenario != "live-stop-stderr" {
            steps.push(json!({"type":"for","id":"loop","variable":"i","range":{"start":"0","stop":"2048","step":"1"},
                "steps":[{"type":"show-message","id":"show","target":"message-1",
                    "fields":vec![json!({"kind":"text","text":"M".repeat(256),"newline":true}); 4]}]}));
        }
        steps.push(json!({"type":"tool-action","id":"on","target":"ps","action":"output-on","arguments":{"channel":1}}));
        steps.push(json!({"type":"wait","id":"wait","duration_ms":15000}));
        let input = json!({"name":"Stop","tool_instances":[{"id":"ps","tool":"powers","setup":{}}],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
            "steps":steps}});
        fs::write(dir.join("input.json"), input.to_string()).unwrap();
        fs::write(&marker, "").unwrap();
        let preview = call(scenario, "validate", None, false);
        let cli = prepare(
            scenario,
            "run",
            preview["live"]["confirmation_code"].as_str(),
            false,
            None,
        );
        stop_with_unread_stderr(cli, &marker, scenario == "live-stop-cleanup-failure");
    }
}

#[cfg(target_os = "linux")]
fn stop_with_unread_stderr(mut cli: process::Command, marker: &Path, cleanup_failed: bool) {
    use nix::{
        sys::signal::{Signal, kill},
        unistd::Pid,
    };
    let mut child = cli
        .stdout(process::Stdio::piped())
        .stderr(process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut sent = false;
    let deadline = Instant::now() + Duration::from_secs(8);
    while child.try_wait().unwrap().is_none() {
        if !sent && fs::read_to_string(marker).unwrap().contains("output-on\n") {
            let pid = Pid::from_raw(child.id() as i32);
            kill(pid, Signal::SIGINT).unwrap();
            thread::sleep(Duration::from_millis(5));
            kill(pid, Signal::SIGINT).unwrap();
            sent = true;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            child.wait().unwrap();
            panic!(
                "unread stderr blocked Live: {:?}",
                fs::read_to_string(marker)
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(sent);
    assert_eq!(
        fs::read_to_string(marker).unwrap(),
        "set\noutput-on\nsafe-off\nstop\n"
    );
    let output = child.wait_with_output().unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    if cleanup_failed {
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(report["status"], "failed");
        assert_eq!(report["errors"][0]["stage"], "cleanup");
        assert_eq!(report["cleanup"][0]["off"], "unconfirmed");
    } else {
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(report["status"], "stopped");
        assert_eq!(report["cleanup"][0]["off"], "confirmed");
    }
}
