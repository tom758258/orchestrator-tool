use super::*;
use orchestrator_tool::{
    config::Config,
    run::{RunOptions, run_workflow_streaming_controlled},
    run_preparation::prepare_worker_launch_specs,
};
use serde_json::Value;

const PREFIX: &str = "load-fixture-";
const CAPABILITIES: &str =
    include_str!("../../../../tests/fixtures/electronicload/capabilities.json");

pub(super) fn run_fixture_if_selected(args: &[OsString]) -> bool {
    let executable = env::current_exe().unwrap();
    let Some(scenario) = executable
        .file_stem()
        .and_then(OsStr::to_str)
        .and_then(|name| name.strip_prefix(PREFIX))
    else {
        return false;
    };
    if args.first().is_some_and(|arg| arg == "manifest") {
        let caps: Value = serde_json::from_str(CAPABILITIES).unwrap();
        let commands = caps["support"]
            .as_object()
            .unwrap()
            .keys()
            .filter(|name| !matches!(name.as_str(), "measure" if scenario == "old-manifest"))
            .map(|name| (name.clone(), json!({"kind":"async_job"})))
            .collect::<serde_json::Map<_, _>>();
        println!(
            "{}",
            json!({
                "event":"tool_manifest","schema_version":2,"tool_id":"electronicload","tool_version":"1.0.0",
                "worker_protocol":{"compatibility_policy":"v3-only","schema_versions":[3]},
                "execution":{"model":"multi_job","context_binding":"per_command"},
                "features":{"common.async_jobs":{"contract_version":1}}, "commands":commands
            })
        );
    } else if args.first().is_some_and(|arg| arg == "capabilities") {
        assert_eq!(
            &args[1..],
            ["--model", "itech-it8812c", "--json"].map(OsString::from)
        );
        print!("{CAPABILITIES}");
    } else if args.first().is_some_and(|arg| arg == "list-resources") {
        assert_eq!(&args[1..], ["--json", "--live-only"].map(OsString::from));
        assert!(matches!(scenario, "discovery" | "old-discovery"));
        let supported = |resource: &str, transport: &str| {
            json!({
                "resource":resource,"transport":transport,"backend":"system",
                "manufacturer":"ITECH","model":"IT8812C","canonical_model":"IT8812C",
                "model_id":"itech-it8812c","identity_status":"identified","product_supported":true
            })
        };
        // A released older CLI accepts the same flags but only scans USB.
        // Its successful response is not evidence that ASRL was probed.
        if scenario == "old-discovery" {
            println!(
                "{}",
                json!({"ok":true,"command":"list-resources","mode":"live","result":{
                    "backend":"system","live_only":true,"count":1,
                    "resources":[supported("USB0::0x0001::0x0002::LOAD1::INSTR", "usb")],
                    "probe_errors":[]
                }})
            );
            return true;
        }
        let mut unsupported = supported("ASRL5::INSTR", "asrl");
        unsupported["product_supported"] = json!(false);
        unsupported["manufacturer"] = json!("Other");
        unsupported["model"] = json!("Unknown");
        unsupported["model_id"] = Value::Null;
        unsupported["canonical_model"] = Value::Null;
        let resources = [
            supported("USB0::0x0001::0x0002::LOAD1::INSTR", "usb"),
            supported("ASRL4::INSTR", "asrl"),
            unsupported,
            supported("ASRL7::INSTR", "usb"),
        ];
        println!(
            "{}",
            json!({"ok":true,"command":"list-resources","mode":"live","result":{
                "backend":"system","live_only":true,"count":resources.len(),"resources":resources,
                "probe_errors":[{"resource":"ASRL6::INSTR","code":"probe_failed"},
                    {"resource":"ASRL8::INSTR","code":"discovery_budget_exhausted"}]
            }})
        );
    } else {
        assert_eq!(
            args,
            ["worker", "--mode", "simulate", "--control-port", "0"].map(OsString::from)
        );
        serve(scenario, &executable.with_extension("commands"));
        fixture_summary();
    }
    true
}

fn serve(scenario: &str, log: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    print_json_line(&json!({
        "event":"ready","run_id":format!("{scenario}-run"),
        "status_url":format!("{url}/status"), "command_url":format!("{url}/command"), "stop_url":format!("{url}/stop"),
    }).to_string());
    let mut commands = Vec::new();
    let mut last = Value::Null;
    let mut active = Value::Null;
    let mut input = if scenario.starts_with("initial-on") || scenario == "readonly-failure" {
        "ON"
    } else {
        "OFF"
    };
    loop {
        let request = accept_request(&listener);
        match request.path.as_str() {
            "/status" => write_response(
                request.stream,
                200,
                &json!({"last_job":last,"active_job":active}).to_string(),
            ),
            "/stop" => {
                assert_eq!(
                    serde_json::from_slice::<Value>(&request.body).unwrap(),
                    json!({"schema_version":3})
                );
                commands.push("stop".to_owned());
                fs::write(log, commands.join("\n")).unwrap();
                write_response(request.stream, 202, "{}");
                return;
            }
            "/command" => {
                let payload: Value = serde_json::from_slice(&request.body).unwrap();
                assert_eq!(payload["schema_version"], 3);
                assert_eq!(
                    payload["context"],
                    json!({"mode":"simulate","planning_model_id":"itech-it8812c"})
                );
                let command = payload["command"].as_str().unwrap();
                commands.push(command.to_owned());
                let worker_id = format!("fixture-job-{}", commands.len());
                let reply =
                    json!({"status":"accepted","command":command,"worker_job_id":worker_id});
                let mut fault = Value::Null;
                let data = match command {
                    "identify" => {
                        json!({"model_id":"itech-it8812c","canonical_model":"IT8812C","manufacturer":"ITECH"})
                    }
                    "input-state" => {
                        json!({"input_state":if scenario == "initial-unknown" {"UNKNOWN"} else {input}})
                    }
                    "set-cc" if scenario == "invalid-setting-result" => {
                        json!({"input_state":"OFF","function_mode":"FIX","function":"CURR",
                            "current_a":1.0,"range":"low","range_readback_a":-1.0})
                    }
                    "input-on" => {
                        assert_eq!(payload["arguments"], json!({"confirm_input_on":true}));
                        input = "ON";
                        json!({"input_state":"ON"})
                    }
                    "input-off" => {
                        if scenario == "drain" {
                            // Hold automatic OFF until the Serial row reaches the file limit.
                            let root = log.parent().unwrap().join("drain");
                            let run = root.read_dir().unwrap().next().unwrap().unwrap().path();
                            let csv = run
                                .read_dir()
                                .unwrap()
                                .flatten()
                                .find(|file| file.path().is_file())
                                .unwrap()
                                .path();
                            fs::write(log.with_file_name("input-off"), "").unwrap();
                            let deadline = Instant::now() + Duration::from_secs(5);
                            while csv.metadata().unwrap().len() < 512 {
                                assert!(Instant::now() < deadline, "missing Serial row");
                                thread::sleep(Duration::from_millis(5));
                            }
                        }
                        if matches!(scenario, "off-unconfirmed" | "off-only-unconfirmed") {
                            fault = json!({"category":"execution","code":"query_failed","message":"OFF read failed",
                                "details":{"input_off_attempted":true,"observed_input_state":"ON"}});
                        }
                        input = "OFF";
                        json!({"input_state":"OFF"})
                    }
                    "set-average" if scenario == "invalid-average-result" => {
                        assert_eq!(payload["arguments"], json!({"count":4}));
                        json!({"average_count":17})
                    }
                    "set-von" if scenario == "von-setup-failure" => {
                        fault = json!({"category":"execution","code":"argument_error",
                            "message":"VON requires Fixed CC","details":{"phase":"execution"}});
                        Value::Null
                    }
                    "measure" => {
                        if matches!(
                            scenario,
                            "untrusted"
                                | "trusted-failure"
                                | "off-invalidated"
                                | "readonly-failure"
                        ) {
                            let code = if scenario != "trusted-failure" {
                                "query_failed"
                            } else {
                                "readback_mismatch"
                            };
                            fault = json!({"category":"execution","code":code,"message":"original failure","details":{"phase":"readback"}});
                        }
                        json!({"voltage_v":12.0,"current_a":0.1,"power_w":1.2})
                    }
                    other => panic!("unexpected fixture command {other}"),
                };
                // The active job remains unresolved until Stop in this scenario.
                if scenario == "terminal-missing" && command == "input-on" {
                    active = json!({"worker_job_id":worker_id,"state":"running"});
                    write_response(request.stream, 202, &reply.to_string());
                    continue;
                }
                let stop_during_on = scenario == "stop-active" && command == "input-on";
                if stop_during_on {
                    write_response(request.stream, 202, &reply.to_string());
                    fs::write(log.with_extension("active"), "").unwrap();
                    wait_for_file(&log.with_extension("stop-requested"));
                } else {
                    if scenario == "early-terminal" && command == "measure" {
                        print_json_line(&json!({
                            "event":"job_finished","command":command,"job_id":payload["job_id"],"worker_job_id":worker_id,
                            "state":"succeeded","ok":true,"error":null,"result":data,
                        }).to_string());
                    }
                    write_response(request.stream, 202, &reply.to_string());
                }
                let ok = fault.is_null();
                last = json!({"worker_job_id":worker_id,"state":if ok {"succeeded"} else {"failed"},
                              "result":if ok {data} else {Value::Null},"error":fault});
            }
            other => panic!("unexpected fixture path {other}"),
        }
    }
}

pub(super) fn wait_for_file(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.is_file() {
        assert!(Instant::now() < deadline, "missing {}", path.display());
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn executable_for(root: &Path, scenario: &str) -> std::path::PathBuf {
    let executable = root.join(format!("{PREFIX}{scenario}{}", env::consts::EXE_SUFFIX));
    let own = env::current_exe().unwrap();
    if fs::hard_link(&own, &executable).is_err() {
        fs::copy(&own, &executable).unwrap();
    }
    executable
}

fn action(id: &str, target: &str, command: &str) -> Value {
    json!({"type":"tool-action","id":id,"target":target,"action":command,"arguments":{}})
}

fn load_template(instances: Value, steps: Vec<Value>) -> Template {
    Template::from_json_str(
        &json!({
            "name":"Electronic Load Safety", "tool_instances":instances,
            "workflow":{"steps":steps, "interaction":{"enabled":false,"max_active_command_status":4096,
                "buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}},
        })
        .to_string(),
    )
    .unwrap()
}

fn load_specs(
    template: &Template,
    root: &Path,
    executable: &Path,
) -> Result<HashMap<ToolInstanceId, WorkerLaunchSpec>, String> {
    let mut config = Config::default();
    config.set_executable_path(&ToolId::electronicload(), executable);
    prepare_worker_launch_specs(template, ExecutionMode::Simulate, root, &config)
}

pub(super) fn discovery_contract() {
    let root = env::temp_dir().join(format!("orchestrator-load-discovery-{}", process::id()));
    fs::create_dir_all(&root).unwrap();
    let mut config = Config::default();
    let executable = executable_for(&root, "discovery");
    config.set_executable_path(&ToolId::electronicload(), &executable);
    let result = orchestrator_tool::adapters::electronicload::discover(&config).unwrap();
    assert_eq!(result.resources.len(), 3);
    assert_eq!(result.resources[0].transport.as_deref(), Some("usb"));
    assert_eq!(result.resources[1].resource, "ASRL4::INSTR");
    assert_eq!(result.resources[1].product_supported, Some(true));
    assert_eq!(result.resources[2].product_supported, Some(false));
    assert_eq!(result.probe_errors[0]["resource"], "ASRL6::INSTR");
    assert_eq!(result.probe_errors[1]["resource"], "ASRL8::INSTR");
    assert_eq!(result.probe_errors[1]["code"], "discovery_budget_exhausted");

    let executable = executable_for(&root, "old-discovery");
    config.set_executable_path(&ToolId::electronicload(), &executable);
    let legacy = orchestrator_tool::adapters::electronicload::discover(&config).unwrap();
    assert_eq!(legacy.resources.len(), 1);
    assert_eq!(legacy.resources[0].transport.as_deref(), Some("usb"));
    assert!(legacy.probe_errors.is_empty());
    fs::remove_dir_all(root).unwrap();
}

pub(super) fn safety_contract() {
    let root = env::temp_dir().join(format!("orchestrator-load-safety-{}", process::id()));
    fs::create_dir_all(&root).unwrap();
    let timeout = Duration::from_secs(3);
    let run_case = |scenario: &str, actions: &[&str]| {
        let executable = executable_for(&root, scenario);
        let mut steps: Vec<_> = actions
            .iter()
            .enumerate()
            .map(|(index, command)| {
                let mut step = action(&format!("step-{index}"), "load-1", command);
                if *command == "set-load" {
                    step["arguments"] = json!({"mode":"CC","current":1.0,"range":"low"});
                }
                step
            })
            .collect();
        let setup = match scenario {
            "von-setup-failure" => json!({"von":{"voltage":0,"latch":"off"}}),
            "initial-on-setup" | "invalid-average-result" => json!({"average":4}),
            "initial-on-nested-control" => {
                let literal = json!({"source":"literal","value":true});
                steps.push(json!({"type":"if","id":"branch","left":literal,"operator":"equal",
                    "right":literal,"then_steps":[],"else_steps":[
                        {"type":"while","id":"loop","left":literal,"operator":"equal","right":literal,
                        "max_iterations":1,"steps":[action("nested-on","load-1","input-on")]}
                    ]}));
                json!({})
            }
            _ => json!({}),
        };
        let template = load_template(
            json!([{"id":"load-1","tool":"electronicload","setup":setup}]),
            steps,
        );
        let specs = load_specs(&template, &root, &executable);
        let mut events = Vec::new();
        let result = match specs {
            Ok(specs) if scenario == "stop-active" => {
                let options = RunOptions::default();
                let stop = options.workflow_stop.clone();
                let active = executable.with_extension("active");
                let release = executable.with_extension("stop-requested");
                let request = thread::spawn(move || {
                    wait_for_file(&active);
                    stop.request();
                    fs::write(release, "").unwrap();
                });
                let summary = run_workflow_streaming_controlled(
                    &template,
                    ExecutionMode::Simulate,
                    &specs,
                    timeout,
                    timeout,
                    timeout,
                    None,
                    options,
                    |event| events.push(event),
                    |_| false,
                );
                request.join().unwrap();
                let summary = summary.unwrap();
                assert!(summary.stopped());
                assert!(summary.failure().is_none());
                Ok(orchestrator_tool::workflow::WorkflowRunResult::new(
                    Vec::new(),
                    Vec::new(),
                ))
            }
            Ok(specs) => run_workflow_with_events(
                &template,
                ExecutionMode::Simulate,
                &specs,
                timeout,
                Duration::from_millis(800),
                timeout,
                |event| events.push(event),
            )
            .map_err(|error| error.to_string()),
            Err(error) => Err(error),
        };
        let cleanup = events.iter().find_map(|event| match event {
            WorkflowRunEvent::ElectronicLoadCleanup {
                instance,
                off_confirmed,
                failure,
            } => {
                assert_eq!(instance.as_str(), "load-1");
                Some((*off_confirmed, failure.is_some()))
            }
            _ => None,
        });
        match scenario {
            "early-terminal" | "stop-active" | "trusted-failure" => {
                assert_eq!(cleanup, Some((true, false)));
            }
            "explicit-off"
            | "initial-on-readonly"
            | "readonly-failure"
            | "invalid-setting-result" => {
                assert_eq!(cleanup, Some((false, false)));
            }
            "untrusted"
            | "off-unconfirmed"
            | "off-only-unconfirmed"
            | "off-invalidated"
            | "terminal-missing" => {
                assert_eq!(cleanup, Some((false, true)));
            }
            _ => assert_eq!(cleanup, None),
        }
        let log = fs::read_to_string(executable.with_extension("commands")).unwrap_or_default();
        (result, log)
    };
    for (scenario, actions, expected, diagnostic) in [
        (
            "initial-on-readonly",
            &["measure"][..],
            "identify\ninput-state\nmeasure\nstop",
            None,
        ),
        (
            "initial-on-control",
            &["input-on"],
            "identify\ninput-state\nstop",
            Some("initial Input OFF"),
        ),
        (
            "initial-on-nested-control",
            &["measure"],
            "identify\ninput-state\nstop",
            Some("initial Input OFF"),
        ),
        (
            "initial-on-setup",
            &["measure"],
            "identify\ninput-state\nstop",
            Some("initial Input OFF"),
        ),
        (
            "von-setup-failure",
            &["measure"],
            "identify\ninput-state\nset-von\nstop",
            Some("VON requires Fixed CC"),
        ),
        (
            "invalid-average-result",
            &["input-on"],
            "identify\ninput-state\nset-average\nstop",
            Some("set-average returned malformed or unconfirmed result"),
        ),
        (
            "readonly-failure",
            &["measure"],
            "identify\ninput-state\nmeasure\nstop",
            None,
        ),
        (
            "initial-unknown",
            &["measure"],
            "identify\ninput-state\nstop",
            Some("unconfirmed result"),
        ),
        (
            "early-terminal",
            &["input-on", "measure"],
            "identify\ninput-state\ninput-on\nmeasure\ninput-off\nstop",
            None,
        ),
        (
            "explicit-off",
            &["input-on", "input-off"],
            "identify\ninput-state\ninput-on\ninput-off\nstop",
            None,
        ),
        (
            "trusted-failure",
            &["input-on", "measure"],
            "identify\ninput-state\ninput-on\nmeasure\ninput-off\nstop",
            None,
        ),
        (
            "untrusted",
            &["input-on", "measure"],
            "identify\ninput-state\ninput-on\nmeasure\nstop",
            Some("physical cutoff"),
        ),
        (
            "off-unconfirmed",
            &["input-on", "input-off"],
            "identify\ninput-state\ninput-on\ninput-off\nstop",
            Some("input_off_attempted"),
        ),
        (
            "off-only-unconfirmed",
            &["input-off"],
            "identify\ninput-state\ninput-off\nstop",
            Some("physical cutoff"),
        ),
        (
            "off-invalidated",
            &["input-on", "input-off", "measure"],
            "identify\ninput-state\ninput-on\ninput-off\nmeasure\nstop",
            Some("physical cutoff"),
        ),
        (
            "stop-active",
            &["input-on", "measure"],
            "identify\ninput-state\ninput-on\ninput-off\nstop",
            None,
        ),
        (
            "terminal-missing",
            &["input-on"],
            "identify\ninput-state\ninput-on\nstop",
            Some("unconfirmed Job"),
        ),
        (
            "invalid-setting-result",
            &["set-load", "input-on"],
            "identify\ninput-state\nset-cc\nstop",
            None,
        ),
        (
            "old-manifest",
            &["measure"],
            "",
            Some("requires async command measure"),
        ),
    ] {
        let (result, log) = run_case(scenario, actions);
        assert_eq!(log, expected, "{scenario}: {result:?}");
        if let Some(diagnostic) = diagnostic {
            let error = result.unwrap_err();
            assert!(error.contains(diagnostic), "{scenario}: {error}");
            if scenario == "untrusted" {
                assert!(
                    error.contains("original failure") && error.contains("query_failed"),
                    "{error}"
                );
            }
        } else if scenario == "invalid-setting-result" {
            assert!(matches!(
                result.unwrap().step_executions().last().unwrap().outcome(),
                StepOutcome::Failed { message } if message.contains("malformed or unconfirmed result")
            ));
        } else if matches!(scenario, "trusted-failure" | "readonly-failure") {
            let code = if scenario == "trusted-failure" {
                "readback_mismatch"
            } else {
                "query_failed"
            };
            assert!(
                matches!(result.unwrap().step_executions().last().unwrap().outcome(),
                StepOutcome::Failed { message } if message.contains(code))
            );
        } else {
            assert!(
                result
                    .unwrap()
                    .step_executions()
                    .iter()
                    .all(|step| matches!(step.outcome(), StepOutcome::Succeeded { .. }))
            );
        }
    }
    // Isolate CLI fixtures from Workflow fixtures that use the same scenario names.
    let cli = root.join("cli");
    fs::create_dir(&cli).unwrap();
    for (scenario, compatible) in [("old-manifest", false), ("cli-smoke", true)] {
        let executable = executable_for(&cli, scenario);
        let config = cli.join(format!("{scenario}.toml"));
        fs::write(
            &config,
            format!(
                "[tools]\nelectronicload = {:?}\n",
                executable.to_string_lossy()
            ),
        )
        .unwrap();
        let inspect = process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .arg("--config")
            .arg(&config)
            .args(["tools", "inspect", "electronicload"])
            .output()
            .unwrap();
        assert!(inspect.status.success());
        let stdout = String::from_utf8_lossy(&inspect.stdout);
        assert!(
            stdout.contains(if compatible {
                "compatibility: compatible"
            } else {
                "compatibility: incompatible"
            }),
            "{stdout}"
        );
        let report = process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .arg("--config")
            .arg(&config)
            .args(["tools", "inspect", "electronicload", "--json"])
            .output()
            .unwrap();
        assert_eq!(report.status.code(), Some(0));
        let data: Value = serde_json::from_slice(&report.stdout).unwrap();
        assert_eq!(data["manifest_status"], "success");
        assert_eq!(data["manifest_schema_version"], 2);
        assert_eq!(data["worker_protocol"], 3);
        assert_eq!(data["compatible"], compatible);
        assert_eq!(
            data["diagnostics"].as_array().unwrap().is_empty(),
            compatible
        );
        let smoke = process::Command::new(env!("CARGO_BIN_EXE_orchestrator-tool"))
            .arg("--config")
            .arg(&config)
            .args(["tools", "worker-check", "electronicload"])
            .output()
            .unwrap();
        assert_eq!(smoke.status.success(), compatible, "{smoke:?}");
        if compatible {
            assert_eq!(
                fs::read_to_string(executable.with_extension("commands")).unwrap(),
                "identify\nmeasure\nstop"
            );
        }
    }
    let template = load_template(
        json!([
            {"id":"load-1","tool":"electronicload","setup":{}},
            {"id":"load-2","tool":"electronicload","setup":{}},
            {"id":"load-3","tool":"electronicload","setup":{}}
        ]),
        vec![
            action("observe", "load-1", "measure"),
            action("enable-first", "load-2", "input-on"),
            action("enable-second", "load-3", "input-on"),
            action("fail-first", "load-2", "measure"),
        ],
    );
    let mut specs = HashMap::new();
    let checks = [
        (
            "load-1",
            "initial-on-independent",
            "identify\ninput-state\nmeasure\nstop",
        ),
        (
            "load-2",
            "untrusted",
            "identify\ninput-state\ninput-on\nmeasure\nstop",
        ),
        (
            "load-3",
            "independent-cleanup",
            "identify\ninput-state\ninput-on\ninput-off\nstop",
        ),
    ];
    let multi = root.join("multi");
    fs::create_dir(&multi).unwrap();
    let logs: Vec<_> = checks
        .into_iter()
        .map(|(id, scenario, expected)| {
            let exe = executable_for(&multi, scenario);
            let id = ToolInstanceId::new(id).unwrap();
            specs.insert(
                id.clone(),
                load_specs(&template, &multi, &exe)
                    .unwrap()
                    .remove(&id)
                    .unwrap(),
            );
            (exe.with_extension("commands"), expected)
        })
        .collect();
    let error = run_simulated_workflow(&template, &specs, timeout, timeout, timeout)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("query_failed") && error.contains("physical cutoff"),
        "{error}"
    );
    for (log, expected) in logs {
        assert_eq!(fs::read_to_string(log).unwrap(), expected);
    }
    fs::remove_dir_all(root).unwrap();
    println!("Electronic Load Foreground safety scenarios passed");
}
