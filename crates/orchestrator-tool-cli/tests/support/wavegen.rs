//! Common Worker fixture with independently observable CH1, CH2 and Sync commands.
use super::*;
use orchestrator_tool::{
    adapters::wavegen::identify_resource,
    config::{Config, VisaBackend},
    error_queue::{ErrorQueueStatus, read_and_drain_errors},
    live_resources::list_live_resources,
    run_preparation::prepare_worker_launch_specs,
};
use serde_json::Value;

const MODEL: &str = "keysight-33512b";
const PREFIX: &str = "wavegen-fixture-";

pub(super) fn fixture(args: &[OsString]) -> bool {
    let exe = env::current_exe().unwrap();
    let Some(scenario) = exe
        .file_stem()
        .and_then(OsStr::to_str)
        .and_then(|name| name.strip_prefix(PREFIX))
    else {
        return false;
    };
    let commands="identify status dual-channel-status readback-waveform readback-output readback-advanced readback-sync configure-sine configure-square configure-ramp configure-triangle configure-dc configure-noise configure-prbs configure-pulse configure-sine-sweep configure-square-sweep configure-triangle-sweep configure-ramp-sweep configure-sine-list-sweep configure-square-list-sweep configure-triangle-list-sweep configure-ramp-list-sweep configure-output output configure-sync sync-output trigger phase-sync".split_whitespace();
    match args[0].to_str().unwrap() {
        "manifest" => {
            let mut m = fixture_manifest_json("powers");
            m["tool_id"] = json!("wavegen");
            for key in commands {
                m["commands"][key] = json!({"kind":"async_job"});
            }
            println!("{m}");
        }
        "capabilities" => {
            assert_eq!(args[2], MODEL);
            let mut ops = json!({});
            for key in commands {
                ops[key] = json!({"simulate":true,"product_live":"admitted"});
            }
            println!(
                "{}",
                json!({"event":"capabilities","schema_version":2,"tool_id":"wavegen","selection":{"requested_model":MODEL},
                "model":{"model_id":MODEL},"capabilities":{"channel_count":2},"settings_metadata":{
                    "product_live_model":true,"operations":ops,"waveforms":["sine"],"advanced_modes_by_waveform":{"sine":["am"]},"modulation_shapes":["sine"],
                    "parameter_units":{"frequency_hz":"Hz"},"parameter_choices":{"source_channel":[1,2],"waveform_load":["50"],"polarity":["normal"],"sync_mode":["normal"],"prbs_pattern":["PN7"]},
                    "trigger_sources":{"counted_burst":["immediate","bus"],"sweep":["immediate","bus"],"list_sweep":["immediate","bus"]},
                    "limits":{"frequency_hz":[0.000001,20000000],"ramp_triangle_max_frequency_hz":200000,
                    "modulation_frequency_hz_by_shape":{"sine":[0.000001,20000000]},"am_depth_percent":[0,100],
                    "voltage_by_load":{"50":{"amplitude_vpp":[0.001,10],"peak_limit_v":5}}}}})
            );
        }
        "list-resources" => {
            assert_eq!(args[1], "--live-only");
            assert_eq!(args[2], "--json");
            if args.len() != 3 {
                assert_eq!(args[3..], ["--backend", "@py"].map(OsString::from));
            }
            println!(
                "{}",
                json!({"success":true,"simulated":false,"resources":[{"resource":"TCPIP0::fake::INSTR","model_id":MODEL}]})
            );
        }
        "identify" => {
            assert_eq!(
                args[1..],
                [
                    "--resource",
                    "TCPIP0::fake::INSTR",
                    "--backend",
                    "system",
                    "--json"
                ]
                .map(OsString::from)
            );
            println!(
                "{}",
                json!({"success":true,"backend":"system","transport":"tcpip","canonical_model_id":MODEL,"model_supported":true,"manufacturer":"Keysight","model":"33512B","serial":"device-1"})
            );
        }
        "read-errors" => {
            assert_eq!(
                args[1..],
                [
                    "--max-reads",
                    "20",
                    "--json",
                    "--resource",
                    "TCPIP0::fake::INSTR",
                    "--backend",
                    "system"
                ]
                .map(OsString::from)
            );
            if exe.with_extension("drained").exists() {
                println!(
                    "{}",
                    json!({"action":"read-errors","backend":"@py","transport":"usb","model":"33521B","success":true,"errors":[{"code":-200}],"has_errors":true,"read_count":2,"max_reads":20,"empty_confirmed":true,"limit_reached":false})
                );
                return true;
            }
            fs::write(exe.with_extension("drained"), "yes").unwrap();
            println!(
                "{}",
                json!({"action":"read-errors","backend":"system","transport":"tcpip","model":"33512B","success":true,"errors":[],"has_errors":false,"read_count":1,"max_reads":20,"empty_confirmed":true,"limit_reached":false})
            );
        }
        "worker" => {
            if scenario.starts_with("live-") {
                assert_eq!(args[2], "live");
                assert!(args.iter().any(|a| a == "TCPIP0::fake::INSTR"));
            } else {
                assert_eq!(
                    args,
                    ["worker", "--mode", "simulate", "--control-port", "0"].map(OsString::from)
                );
            }
            serve(scenario, &exe.with_extension("log"));
            if scenario != "no-summary" {
                fixture_summary();
            }
            if scenario == "exit" {
                process::exit(9);
            }
        }
        _ => panic!("unexpected {args:?}"),
    }
    true
}

fn serve(scenario: &str, log: &Path) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    print_json_line(
        &json!({"event":"ready","run_id":"wavegen-test","status_url":format!("{url}/status"),
        "command_url":format!("{url}/command"),"stop_url":format!("{url}/stop")})
        .to_string(),
    );
    let mut last = Value::Null;
    let mut ch1_off_id = Value::Null;
    let mut trace = vec![];
    loop {
        let request = accept_request(&listener);
        match request.path.as_str() {
            "/status" => write_response(
                request.stream,
                200,
                &json!({"last_job":last,"active_job":null}).to_string(),
            ),
            "/stop" => {
                match scenario {
                    "late-conflict" | "late-explicit" | "late-same" | "late-setup"
                    | "late-rejected" | "stall-conflict" | "crossed-off" => {
                        last["event"] = json!("job_finished");
                        if scenario == "crossed-off" {
                            // CH2's terminal names CH1's previously confirmed OFF.
                            last["worker_job_id"] = ch1_off_id;
                        }
                        if scenario != "late-same" {
                            last["result"]["output_state"] = json!("on");
                        }
                        print_json_line(&last.to_string());
                    }
                    "tail-id" | "tail-conflict" | "fatal-before" | "fatal-after" => {
                        let mut event =
                            json!({"event":"status","worker_state":"stopping","last_job":last});
                        if scenario.starts_with("fatal") {
                            if scenario == "fatal-after" {
                                fixture_summary();
                            }
                            event["worker_state"] = json!("error");
                            event["fatal_error"] = json!({"category":"worker","code":"shutdown","message":"fatal at stop","details":{}});
                        } else if scenario == "tail-id" {
                            event["last_job"]["worker_job_id"] = json!("different");
                        } else {
                            event["last_job"]["result"]["output_state"] = json!("on");
                        }
                        print_json_line(&event.to_string());
                    }
                    _ => {}
                }
                trace.push("stop".to_owned());
                fs::write(log, trace.join(" ")).unwrap();
                if scenario == "stall-conflict" {
                    thread::sleep(Duration::from_secs(5));
                }
                write_response(request.stream, 202, "{}");
                return;
            }
            "/command" => {
                let job: Value = serde_json::from_slice(&request.body).unwrap();
                assert_eq!(
                    job["context"],
                    if scenario.starts_with("live-") {
                        json!({"mode":"live","expected_model_id":MODEL})
                    } else {
                        json!({"mode":"simulate","planning_model_id":MODEL})
                    }
                );
                let cmd = job["command"].as_str().unwrap();
                let args = &job["arguments"];
                let ch = &args["channel"];
                let enabling = args["enabled"] == true;
                let tag = match cmd {
                    "status" => format!("status{ch}"),
                    "output" if ch == "all" => {
                        if enabling {
                            "onall".into()
                        } else {
                            "offall".into()
                        }
                    }
                    "output" => format!("{}{ch}", if enabling { "on" } else { "off" }),
                    "sync-output" => format!("sync-{}", args["state"].as_str().unwrap()),
                    _ => cmd.into(),
                };
                trace.push(tag);
                fs::write(log, trace.join(" ")).unwrap();
                let id = format!("job-{}", trace.len());
                if enabling && ch == 1 && scenario.starts_with("prior-") {
                    let active = json!({"command":cmd,"job_id":job["job_id"],"worker_job_id":id,
                        "state":"running","timestamp_utc":FIXTURE_UTC});
                    match scenario {
                        "prior-started" => {
                            for event in ["job_accepted", "job_started"] {
                                print_json_line(
                                    &json!({"event":event,"command":cmd,
                                    "job_id":job["job_id"],"worker_job_id":id})
                                    .to_string(),
                                );
                            }
                        }
                        "prior-active" => print_json_line(
                            &json!({"event":"status",
                            "active_job":active,"last_job":last})
                            .to_string(),
                        ),
                        _ => {}
                    }
                    write_response(request.stream, 400, r#"{"status":"error"}"#);
                    continue;
                }
                if scenario == "late-rejected"
                    && enabling
                    && last["result"]["output_state"] == "off"
                    && last["command"] == "output"
                {
                    write_response(request.stream, 400, r#"{"status":"error"}"#);
                    continue;
                }
                if enabling && matches!(scenario, "busy" | "stopping") {
                    write_response(
                        request.stream,
                        if scenario == "busy" { 429 } else { 409 },
                        r#"{"status":"rejected"}"#,
                    );
                    continue;
                }
                if enabling && scenario == "wrong-kind" {
                    write_response(
                        request.stream,
                        400,
                        r#"{"status":"error","kind":"control"}"#,
                    );
                    continue;
                }
                let mut fault = Value::Null;
                let mut result = match cmd {
                    "identify" => json!({}),
                    "status" => json!({"channel":ch,"function":"SIN","offset_v":0,"load":"50",
                        "frequency_hz":if scenario == "bad-status" {json!("1000")}else{json!(1000)},
                        "amplitude":0.1,"bandwidth_hz":null,"bit_rate_bps":null,"output_state":match scenario{
                        "initial"|"readonly"=>"on","other-on"|"preserve" if ch==2=>"on","unknown"=>"unknown",_=>"off"
                    }}),
                    "readback-sync" => {
                        json!({"settings":{"sync_state":"off","sync_mode":"normal","polarity":"normal"},"source_channel":1})
                    }
                    "output" if ch == "all" => {
                        let state = if enabling { "on" } else { "off" };
                        let mut r = json!({"channel":"all","executed":true,"output_state":state,"requested_output_state":state,"output_states":{"1":state,"2":state}});
                        if !enabling && scenario == "partial-off" {
                            r["output_states"].as_object_mut().unwrap().remove("2");
                        }
                        if !enabling && scenario == "ambiguous-off" {
                            r["executed"] = json!(false);
                            r["output_state"] = json!("on");
                        }
                        r
                    }
                    "output" => {
                        if !enabling && ch == 1 {
                            ch1_off_id = json!(id);
                        }
                        json!({"channel":ch,"output_state":if enabling||scenario=="bad-off"||scenario=="both-fail"{"on"}else{"off"}})
                    }
                    "sync-output" => json!({"sync_state":args["state"],"readback_verified":true}),
                    "configure-output" => {
                        assert_eq!(args, &json!({"channel":1,"load":"high-z"}));
                        json!({"channel":1,"load":"high-z","output_state":"on"})
                    }
                    "configure-sine" => {
                        assert_eq!(args["verify_readback"], true);
                        let mut v = json!({"channel":1,"output_state":"off","frequency_hz":1000,"amplitude_vpp":1,"offset_v":0,"load":"50","am":args["am"]});
                        v["am"]["source"] = json!("internal");
                        v["am"]["shape"] = json!("sine");
                        v["am"]["am_type"] = json!("normal");
                        if scenario == "malformed-am" {
                            v["readback_verified"] = json!(true);
                            v["am"] = json!({});
                        }
                        if scenario == "false" {
                            v["readback_verified"] = json!(false);
                        }
                        if scenario == "wrong" {
                            v["readback_verified"] = json!("true");
                        }
                        v
                    }
                    "trigger" => {
                        fault = json!({"category":"execution","code":if scenario=="untrusted"{"transport_error"}else{"waveform_parameter_error"},"message":"injected trigger fault","details":{}});
                        json!({})
                    }
                    _ => panic!("unexpected {cmd}"),
                };
                result["identity"] = json!({"model_supported":true,"manufacturer":"Keysight","canonical_model_id":MODEL});
                if scenario.starts_with("live-") {
                    let off = cmd == "output" && !enabling;
                    result["resource"] = if (off && scenario == "live-off")
                        || (cmd == "identify" && scenario == "live-identify")
                    {
                        json!("TCPIP0::other::INSTR")
                    } else {
                        json!("TCPIP0::fake::INSTR")
                    };
                    result["backend"] = json!("system");
                    result["transport"] = json!("tcpip");
                    result["identity"]["serial"] =
                        if (off && scenario == "live-serial") || scenario == "live-replaced" {
                            json!("other")
                        } else {
                            json!("device-1")
                        };
                }
                if scenario == "tracking" && cmd == "output" && !enabling {
                    fault = json!({"category":"execution","code":"waveform_parameter_error","message":"tracking requires joint operation","details":{}});
                }
                if scenario == "bad-result" && enabling {
                    result["channel"] = json!(2);
                }
                if enabling && scenario == "exit-early" {
                    process::exit(7);
                }
                if enabling && matches!(scenario, "early" | "rejected-terminal") {
                    print_json_line(&json!({"event":"job_finished","command":cmd,"job_id":job["job_id"],"worker_job_id":id,
                        "state":"succeeded","ok":true,"result":result,"error":null}).to_string());
                }
                if (enabling || args["state"] == "on")
                    && matches!(
                        scenario,
                        "rejected-terminal" | "server-error" | "server-sync" | "invalid-args"
                    )
                {
                    let status = if scenario.starts_with("server") {
                        500
                    } else {
                        400
                    };
                    write_response(request.stream, status, r#"{"status":"error"}"#);
                    continue;
                }
                let mut reply = json!({"worker_job_id":id});
                if enabling && scenario == "wrong-run" {
                    reply["run_id"] = json!("another-run");
                }
                if enabling && scenario == "wrong-job" {
                    reply["job_id"] = json!("other");
                }
                if scenario == "late-setup" && cmd == "configure-output" {
                    write_response(request.stream, 500, r#"{"status":"error"}"#);
                } else {
                    write_response(request.stream, 202, &reply.to_string());
                }
                if enabling && scenario == "timeout" {
                    continue;
                }
                last = json!({"worker_job_id":id,"job_id":job["job_id"],"command":cmd,"ok":fault.is_null(),"timestamp_utc":FIXTURE_UTC,"state":if fault.is_null(){"succeeded"}else{"failed"},
                    "result":if fault.is_null(){result}else{Value::Null},"error":fault});
            }
            _ => panic!("unexpected request"),
        }
    }
}

pub(super) fn contract() {
    let root = tempfile::tempdir().unwrap();
    let run = |scenario: &str, actions: &[&str], expected: &str, diagnostic: &str| {
        let exe = root
            .path()
            .join(format!("{PREFIX}{scenario}{}", env::consts::EXE_SUFFIX));
        let own = env::current_exe().unwrap();
        if fs::hard_link(&own, &exe).is_err() {
            fs::copy(&own, &exe).unwrap();
        }
        let mut config = Config::default();
        config.set_executable_path(&ToolId::wavegen(), &exe);
        if scenario == "readonly" {
            let instance = ToolInstanceId::new("fg").unwrap();
            let resource = "TCPIP0::fake::INSTR";
            let identity = identify_resource(&exe, resource, VisaBackend::System).unwrap();
            let mut stale = identity.clone();
            stale.serial = Some("another-device".into());
            config.set_live_resource_with_identity(&instance, resource, Some(stale));
            let drain = |config: &Config| {
                read_and_drain_errors(
                    root.path(),
                    config,
                    &ToolId::wavegen(),
                    &instance,
                    ExecutionMode::Live,
                )
            };
            assert!(drain(&config).unwrap_err().contains("target changed"));
            assert!(!exe.with_extension("drained").exists());
            config.set_live_resource_with_identity(&instance, resource, Some(identity));
            assert_eq!(drain(&config).unwrap().status, ErrorQueueStatus::QueueEmpty);
            assert!(exe.with_extension("drained").exists());
            let mismatch = drain(&config).unwrap();
            assert_eq!(mismatch.status, ErrorQueueStatus::Failed);
            assert_eq!(mismatch.entries[0].code, "-200");
            assert!(mismatch.error.unwrap().contains("unconfirmed"));
            for backend in [VisaBackend::System, VisaBackend::Py] {
                let found =
                    list_live_resources(root.path(), &config, &ToolId::wavegen(), backend).unwrap();
                assert_eq!(found[0].model_id.as_deref(), Some(MODEL));
            }
        }
        let mut t: Value = serde_json::from_str(include_str!(
            "../../../../examples/wavegen-01-sine/template.json"
        ))
        .unwrap();
        if matches!(scenario, "setup" | "late-setup") {
            t["tool_instances"][0]["setup"] =
                json!({"output":{"channels":[{"channel":1,"load":"high-z"}]}});
        }
        t["workflow"]["steps"]=Value::Array(actions.iter().enumerate().map(|(i,&action)|{
            let args=match action{
                "set-waveform"=>json!({"waveform":"sine","channel":1,"advanced_mode":"am","amplitude_vpp":1,"frequency_hz":1000,"modulation_frequency_hz":10,"depth_percent":50}),
                "sync-on"|"trigger"|"phase-sync"=>json!({}),
                "status" if scenario=="preserve" => json!({"channel":2}),
                "output-on" if scenario.starts_with("prior-") && i == 0 => json!({"channel":2}),
                _=>json!({"channel":if matches!(scenario,"all"|"crossed-off"|"server-error"|"ambiguous-off"|"partial-off"){json!("all")}else{json!(1)}})
            };
            json!({"type":"tool-action","id":format!("step-{i}"),"target":"fg","action":action,"arguments":args})
        }).collect());
        let template = Template::from_json_str(&t.to_string()).unwrap();
        let mode = if scenario.starts_with("live-") {
            let identity =
                identify_resource(&exe, "TCPIP0::fake::INSTR", VisaBackend::System).unwrap();
            config.set_live_resource_with_identity(
                &ToolInstanceId::new("fg").unwrap(),
                "TCPIP0::fake::INSTR",
                Some(identity),
            );
            ExecutionMode::Live
        } else {
            ExecutionMode::Simulate
        };
        let specs = prepare_worker_launch_specs(&template, mode, root.path(), &config).unwrap();
        let timeout = Duration::from_secs(3);
        let mut cleanup = vec![];
        let mut warnings = vec![];
        let mut errors = vec![];
        let result = run_workflow_with_events(
            &template,
            mode,
            &specs,
            timeout,
            Duration::from_millis(800),
            if scenario == "stall-conflict" {
                Duration::from_millis(500)
            } else {
                timeout
            },
            |event| {
                if let WorkflowRunEvent::WavegenCleanup {
                    output,
                    off_confirmed,
                    failure,
                    ..
                } = event
                {
                    if off_confirmed {
                        cleanup.push(output.clone());
                    }
                    if failure.is_some() {
                        assert!(!off_confirmed);
                        warnings.push(output);
                    }
                }
            },
        );
        match result {
            Err(e) => errors.push(e.to_string()),
            Ok(run) => {
                for step in run.step_executions() {
                    if let StepOutcome::Failed { message } = step.outcome() {
                        errors.push(message.clone());
                    }
                }
            }
        }
        let actual = fs::read_to_string(exe.with_extension("log")).unwrap_or_default();
        assert_eq!(
            actual,
            format!("identify {expected}"),
            "{scenario} {errors:?}"
        );
        assert_eq!(
            errors.is_empty(),
            diagnostic.is_empty(),
            "{scenario} {errors:?}"
        );
        if !diagnostic.is_empty() && diagnostic != "fail" {
            assert!(
                errors.join(" ").contains(diagnostic),
                "{scenario} {errors:?}"
            );
        }
        match scenario {
            "setup" | "late-setup" | "late-conflict" | "late-explicit" | "tail-id"
            | "tail-conflict" | "live-off" | "live-serial" | "rejected-terminal"
            | "late-rejected" | "stall-conflict" => {
                assert_eq!(warnings, ["CH1"], "{scenario}")
            }
            "partial-off" => assert_eq!(warnings, ["CH2"]),
            "prior-started" | "prior-active" | "crossed-off" => {
                assert_eq!(warnings, ["CH1", "CH2"], "{scenario}")
            }
            "prior-rejected" => {
                assert!(warnings.is_empty());
                assert_eq!(cleanup, ["CH2"]);
            }
            "server-error" | "ambiguous-off" => assert_eq!(warnings, ["CH1", "CH2"]),
            "server-sync" => assert_eq!(warnings, ["Sync"]),
            "wrong-kind" => assert_eq!(warnings, ["CH1"]),
            "invalid-args" | "busy" | "stopping" => assert!(warnings.is_empty()),
            "fatal-before" | "fatal-after" | "late-same" => assert_eq!(cleanup, ["CH1"]),
            _ => {}
        }
        if scenario == "both-fail" {
            assert!(errors.join(" ").contains("injected trigger fault"));
        }
        if scenario == "all" {
            assert_eq!(cleanup, ["CH1", "CH2", "Sync"]);
        }
        println!("Wavegen {scenario} passed");
    };
    run(
        "crossed-off",
        &["output-on"],
        "status1 status2 onall off1 off2 stop",
        "OFF unconfirmed",
    );
    run(
        "stall-conflict",
        &["output-on"],
        "status1 on1 off1 stop",
        "OFF unconfirmed",
    );
    run(
        "late-rejected",
        &["output-on", "output-off", "output-on"],
        "status1 on1 off1 on1 stop",
        "OFF unconfirmed",
    );
    for scenario in ["prior-started", "prior-active"] {
        run(
            scenario,
            &["output-on", "output-on"],
            "status1 status2 on2 on1 stop",
            "OFF unconfirmed",
        );
    }
    run(
        "prior-rejected",
        &["output-on", "output-on"],
        "status1 status2 on2 on1 off2 stop",
        "HTTP 400",
    );
    for scenario in ["live-identify", "live-replaced"] {
        run(scenario, &["output-on"], "stop", "mismatched");
    }
    for scenario in [
        "live-off",
        "live-serial",
        "late-conflict",
        "tail-id",
        "tail-conflict",
    ] {
        run(
            scenario,
            &["output-on"],
            "status1 on1 off1 stop",
            "OFF unconfirmed",
        );
    }
    run(
        "late-explicit",
        &["output-on", "output-off"],
        "status1 on1 off1 stop",
        "OFF unconfirmed",
    );
    run("late-same", &["output-on"], "status1 on1 off1 stop", "");
    for scenario in ["fatal-before", "fatal-after"] {
        run(
            scenario,
            &["output-on"],
            "status1 on1 off1 stop",
            "fatal at stop",
        );
    }
    run(
        "server-error",
        &["output-on"],
        "status1 status2 onall stop",
        "OFF unconfirmed",
    );
    run(
        "server-sync",
        &["sync-on"],
        "readback-sync sync-on stop",
        "OFF unconfirmed",
    );
    run(
        "invalid-args",
        &["output-on"],
        "status1 on1 stop",
        "HTTP 400",
    );
    run(
        "rejected-terminal",
        &["output-on"],
        "status1 on1 stop",
        "OFF unconfirmed",
    );
    for scenario in ["partial-off", "ambiguous-off"] {
        run(
            scenario,
            &["output-on", "output-off"],
            "status1 status2 onall offall stop",
            "OFF unconfirmed",
        );
    }
    run("readonly", &["status"], "status1 stop", "");
    run("bad-status", &["output-on"], "status1 stop", "unconfirmed");
    run("initial", &["output-on"], "status1 stop", "initial OFF");
    run("unknown", &["output-on"], "status1 stop", "unconfirmed");
    for scenario in ["setup", "late-setup"] {
        run(
            scenario,
            &["output-on"],
            "status1 configure-output stop",
            "OFF unconfirmed",
        );
    }
    run(
        "other-on",
        &["phase-sync"],
        "status1 status2 stop",
        "initial OFF",
    );
    run(
        "preserve",
        &["output-on", "status"],
        "status1 on1 status2 off1 stop",
        "",
    );
    run(
        "tracking",
        &["output-on"],
        "status1 on1 off1 stop",
        "tracking requires joint operation",
    );
    run("early", &["output-on"], "status1 on1 off1 stop", "");
    run(
        "explicit",
        &["output-on", "output-off"],
        "status1 on1 off1 stop",
        "",
    );
    run(
        "all",
        &["output-on", "sync-on"],
        "status1 status2 readback-sync onall sync-on off1 off2 sync-off stop",
        "",
    );
    run(
        "wrong-kind",
        &["output-on"],
        "status1 on1 stop",
        "OFF unconfirmed",
    );
    for scenario in ["missing", "false", "wrong", "malformed-am"] {
        run(
            scenario,
            &["set-waveform"],
            "status1 configure-sine stop",
            "unconfirmed",
        );
    }
    for scenario in ["busy", "stopping"] {
        run(scenario, &["output-on"], "status1 on1 stop", "queue_full");
    }
    for scenario in ["timeout", "wrong-job", "wrong-run"] {
        run(
            scenario,
            &["output-on"],
            "status1 on1 stop",
            "OFF unconfirmed",
        );
    }
    run(
        "bad-result",
        &["output-on"],
        "status1 on1 off1 stop",
        "unconfirmed",
    );
    run(
        "bad-off",
        &["output-off"],
        "status1 off1 stop",
        "OFF unconfirmed",
    );
    run(
        "trusted",
        &["output-on", "trigger"],
        "status1 status2 on1 trigger off1 stop",
        "injected trigger fault",
    );
    run(
        "untrusted",
        &["output-on", "trigger"],
        "status1 status2 on1 trigger stop",
        "OFF unconfirmed",
    );
    run(
        "both-fail",
        &["output-on", "trigger"],
        "status1 status2 on1 trigger off1 stop",
        "OFF unconfirmed",
    );
    run(
        "exit-early",
        &["output-on"],
        "status1 on1",
        "OFF unconfirmed",
    );
    for scenario in ["no-summary", "exit"] {
        run(scenario, &["status"], "status1 stop", "fail");
    }
}
