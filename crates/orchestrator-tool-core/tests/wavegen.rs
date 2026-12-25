//! Exercise the real CLI/Worker only when explicitly selected. Never opens VISA.
use orchestrator_tool::{
    config::Config,
    run::{ExecutionMode, run_workflow_with_events},
    run_preparation::prepare_worker_launch_specs,
    template::Template,
    workflow::{StepOutcome, WorkflowRunEvent},
    workflow_export::{page_csv, page_datasets, pages_xlsx},
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

#[path = "../../../tests/support/paths.rs"]
mod test_paths;

fn config() -> Config {
    Config::load(
        test_paths::from_env("ORCHESTRATOR_SIM_CONFIG").expect("provide local config path"),
    )
    .unwrap()
}

fn run(template: &Template) {
    let config = config();
    let mode = ExecutionMode::Simulate;
    let specs = prepare_worker_launch_specs(template, mode, Path::new("."), &config).unwrap();
    let timeout = Duration::from_secs(15);
    let mut cleanup = vec![];
    let result =
        run_workflow_with_events(template, mode, &specs, timeout, timeout, timeout, |event| {
            if let WorkflowRunEvent::WavegenCleanup {
                instance,
                output,
                off_confirmed,
                failure,
            } = event
            {
                assert_eq!(failure, None);
                if off_confirmed {
                    cleanup.push((instance.to_string(), output));
                }
            }
        })
        .unwrap();
    for execution in result.step_executions() {
        if let StepOutcome::Failed { message } = execution.outcome() {
            panic!("{} {message}", execution.step_id());
        }
    }
    if template.name() == "Wavegen modes" {
        assert_eq!(cleanup.len(), 3);
    }
    if !template.workflow().output_pages().is_empty() {
        let data = page_datasets(template.workflow(), result.result_rows(), None).unwrap();
        assert!(!data[0].rows.is_empty());
        assert!(!page_csv(&data[0]).unwrap().is_empty());
        assert!(!pages_xlsx(&data).unwrap().is_empty());
    }
}

fn wavegen_examples() -> Vec<(String, Template)> {
    let mut examples = Vec::new();
    for entry in
        std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")).unwrap()
    {
        let entry = entry.unwrap();
        if !entry.file_type().unwrap().is_dir() {
            continue;
        }
        // Every official example directory must load successfully; don't
        // silently drop invalid templates or assume the ID names its tool.
        let template = Template::load_from_file(entry.path().join("template.json")).unwrap();
        if template
            .tool_instances()
            .iter()
            .any(|instance| instance.tool == orchestrator_tool::tool::ToolId::wavegen())
        {
            examples.push((entry.file_name().into_string().unwrap(), template));
        }
    }
    examples.sort_by(|a, b| a.0.cmp(&b.0));
    examples
}

#[test]
fn wavegen_examples_include_single_instrument_and_integration_examples() {
    let ids = wavegen_examples()
        .into_iter()
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "integration-02-wavegen-scopes",
            "integration-03-wavegen-meters",
            "wavegen-01-sine",
            "wavegen-02-pulse",
            "wavegen-03-output",
            "wavegen-04-readback",
            "wavegen-05-modulation",
            "wavegen-06-burst",
            "wavegen-07-sweep",
            "wavegen-08-list",
            "wavegen-09-dual",
            "wavegen-10-sync",
        ]
    );
}

#[test]
#[ignore = "requires installed Wavegen, Scopes and Meters CLIs and ORCHESTRATOR_SIM_CONFIG"]
fn wavegen_example_simulation() {
    let examples = wavegen_examples();
    assert_eq!(examples.len(), 12);
    for (id, template) in examples {
        println!("Running {id}");
        assert_eq!(
            Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
            template
        );
        run(&template);
    }
}

#[test]
#[ignore = "requires installed Wavegen CLI and ORCHESTRATOR_SIM_CONFIG"]
fn wavegen_mode_simulation() {
    let mut steps = Vec::new();
    let mut add = |action: &str, args: Value| {
        steps.push(json!({"id":format!("step-{}",steps.len()+1),"type":"tool-action","target":"fg","action":action,"arguments":args}));
    };
    for (wave, mut args) in [
        ("sine", json!({"frequency_hz":1000})),
        (
            "square",
            json!({"frequency_hz":1000,"duty_cycle_percent":40}),
        ),
        ("ramp", json!({"frequency_hz":1000,"symmetry_percent":70})),
        ("triangle", json!({"frequency_hz":1000})),
        (
            "pulse",
            json!({"frequency_hz":1000,"pulse_width_s":0.0002,"leading_edge_s":1e-8,"trailing_edge_s":1e-8}),
        ),
        ("dc", json!({"voltage_v":1})),
        ("noise", json!({"bandwidth_hz":1000000})),
        ("prbs", json!({"bit_rate_bps":1000})),
    ] {
        args["waveform"] = json!(wave);
        args["channel"] = json!(1);
        if wave != "dc" {
            args["amplitude_vpp"] = json!(1);
        }
        add("set-waveform", args);
    }
    for (mode, mut args) in [
        (
            "am",
            json!({"modulation_frequency_hz":10,"depth_percent":50,"am_type":"dssc"}),
        ),
        (
            "fm",
            json!({"modulation_frequency_hz":10,"deviation_hz":100}),
        ),
        (
            "pm",
            json!({"modulation_frequency_hz":10,"deviation_deg":45}),
        ),
        ("fsk", json!({"hop_frequency_hz":2000,"rate_hz":10})),
        ("bpsk", json!({"phase_shift_deg":90,"rate_hz":10})),
        (
            "sum",
            json!({"modulation_frequency_hz":10,"amplitude_percent":20}),
        ),
        (
            "pwm",
            json!({"modulation_frequency_hz":10,"deviation_s":0.00001,"pulse_width_s":0.0002}),
        ),
        (
            "counted",
            json!({"count":3,"trigger_source":"timer","trigger_timer_s":0.1,"trigger_delay_s":0}),
        ),
        ("gated", json!({"polarity":"normal","start_phase_deg":10})),
    ] {
        args["waveform"] = json!(if mode == "pwm" { "pulse" } else { "sine" });
        args["advanced_mode"] = json!(mode);
        args["frequency_hz"] = json!(1000);
        args["amplitude_vpp"] = json!(1);
        args["channel"] = json!(1);
        add("set-waveform", args);
    }
    for wave in ["sine", "square", "triangle", "ramp"] {
        add(
            "set-waveform",
            json!({"channel":2,"waveform":wave,"advanced_mode":"sweep","spacing":"linear","start_frequency_hz":100,"stop_frequency_hz":1000,"sweep_time_s":1,"trigger_source":"external","trigger_slope":"negative","trigger_delay_s":0,"amplitude_vpp":1}),
        );
        add(
            "set-waveform",
            json!({"channel":2,"waveform":wave,"advanced_mode":"list-sweep","frequencies_hz":[100,200,100],"dwell_s":0.1,"amplitude_vpp":1}),
        );
    }
    add("output-on", json!({"channel":"all"}));
    add("sync-on", json!({}));
    let template=Template::from_json_str(&json!({"name":"Wavegen modes","tool_instances":[{"id":"fg","tool":"wavegen","setup":{}}],
        "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":steps}}).to_string()).unwrap();
    run(&template);
}

#[test]
#[ignore = "requires an installed Wavegen CLI and ORCHESTRATOR_SIM_CONFIG"]
fn wavegen_simulation_keeps_instances_separate_and_cleans_up_after_stop() {
    use orchestrator_tool::run::{RunOptions, run_workflow_streaming_controlled};
    let config = config();
    let mut t: Value = serde_json::from_str(include_str!(
        "../../../examples/wavegen-01-sine/template.json"
    ))
    .unwrap();
    t["tool_instances"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"second","tool":"wavegen","setup":{}}));
    let steps = t["workflow"]["steps"].as_array_mut().unwrap();
    steps.truncate(3);
    steps[0]["arguments"]
        .as_object_mut()
        .unwrap()
        .remove("frequency_hz");
    steps[0]["bindings"] = json!({"frequency_hz":{"source":"expression","operator":"multiply","left":{"source":"literal","value":3},"right":{"source":"literal","value":500}}});
    steps.push(json!({"type":"tool-action","id":"other","target":"second","action":"status","arguments":{"channel":1}}));
    steps.push(json!({"type":"wait","id":"skip","duration_ms":10000}));
    let template = Template::from_json_str(&t.to_string()).unwrap();
    let specs =
        prepare_worker_launch_specs(&template, ExecutionMode::Simulate, Path::new("."), &config)
            .unwrap();
    let options = RunOptions::default();
    let stop = options.workflow_stop.clone();
    let timeout = Duration::from_secs(15);
    let mut cleaned = vec![];
    let mut observed = vec![];
    let summary = run_workflow_streaming_controlled(
        &template,
        ExecutionMode::Simulate,
        &specs,
        timeout,
        timeout,
        timeout,
        None,
        options,
        |event| match event {
            WorkflowRunEvent::StepCompleted(step) => {
                if let StepOutcome::Succeeded { output } = step.outcome() {
                    match step.step_id().as_str() {
                        "observe" | "other" => {
                            observed.push((
                                output["frequency_hz"].as_f64().unwrap(),
                                output["output_state"].clone(),
                            ));
                            if observed.len() == 2 {
                                stop.request();
                            }
                        }
                        "skip" => panic!("Stop ignored"),
                        _ => {}
                    }
                }
            }
            WorkflowRunEvent::WavegenCleanup {
                instance,
                output,
                off_confirmed,
                failure,
            } => {
                assert!(failure.is_none());
                if off_confirmed {
                    cleaned.push((instance.to_string(), output));
                }
            }
            _ => {}
        },
        |_| false,
    )
    .unwrap();
    assert!(summary.stopped(), "{summary:?}");
    assert_eq!(observed, [(1500.0, json!("on")), (1000.0, json!("off"))]);
    assert_eq!(cleaned, [("fg".to_string(), "CH1".to_string())]);
}

#[test]
#[ignore = "requires installed Wavegen and Scopes CLIs and ORCHESTRATOR_SIM_CONFIG"]
fn scopes_failure_keeps_completed_rows_and_cleans_up_wavegen() {
    let config = config();
    let mut t: Value = serde_json::from_str(include_str!(
        "../../../examples/integration-02-wavegen-scopes/template.json"
    ))
    .unwrap();
    let steps = t["workflow"]["steps"].as_array_mut().unwrap();
    steps.push(json!({"type":"tool-action","id":"reenable","target":"fg","action":"output-on","arguments":{"channel":1}}));
    steps.push(json!({"type":"tool-action","id":"invalid-channel","target":"probe","action":"measure","arguments":{"channel":99,"item":"vpp"}}));
    let template = Template::from_json_str(&t.to_string()).unwrap();
    let mode = ExecutionMode::Simulate;
    let specs = prepare_worker_launch_specs(&template, mode, Path::new("."), &config).unwrap();
    let timeout = Duration::from_secs(15);
    let mut cleaned = vec![];
    let result = run_workflow_with_events(
        &template,
        mode,
        &specs,
        timeout,
        timeout,
        timeout,
        |event| {
            if let WorkflowRunEvent::WavegenCleanup {
                instance,
                output,
                off_confirmed: true,
                failure: None,
            } = event
            {
                cleaned.push((instance.to_string(), output));
            }
        },
    )
    .unwrap();
    let last = result.step_executions().last().unwrap();
    assert_eq!(last.step_id().as_str(), "invalid-channel");
    assert!(
        matches!(last.outcome(), StepOutcome::Failed { .. }),
        "{last:?}"
    );
    assert_eq!(cleaned, [("fg".to_string(), "CH1".to_string())]);
    let data = page_datasets(template.workflow(), result.result_rows(), None).unwrap();
    assert_eq!(data[0].rows.len(), 3);
    assert!(!page_csv(&data[0]).unwrap().is_empty());
    assert!(!pages_xlsx(&data).unwrap().is_empty());
}

#[test]
#[ignore = "requires installed Wavegen CLI and ORCHESTRATOR_SIM_CONFIG"]
fn wavegen_offline_models_and_simulated_manual_diagnostics() {
    use orchestrator_tool::{
        adapters::wavegen::capabilities,
        error_queue::{ErrorQueueStatus, read_and_drain_errors},
        tool::ToolId,
        tool_instance::ToolInstanceId,
    };
    let config = config();
    let tool = ToolId::wavegen();
    let exe = config.executable_path(&tool).unwrap();
    for (id, count, maximum) in [
        ("keysight-33510b", 2, 20e6),
        ("keysight-33512b", 2, 20e6),
        ("keysight-33521b", 1, 30e6),
    ] {
        let caps = capabilities(exe, id).unwrap();
        assert_eq!(caps["capabilities"]["channel_count"], count);
        assert_eq!(
            caps["settings_metadata"]["limits"]["frequency_hz"][1].as_f64(),
            Some(maximum)
        );
    }
    let queue = read_and_drain_errors(
        Path::new("."),
        &config,
        &tool,
        &ToolInstanceId::new("fg").unwrap(),
        ExecutionMode::Simulate,
    )
    .unwrap();
    assert_eq!(queue.status, ErrorQueueStatus::QueueEmpty);
}
