//! Opt-in real Tool simulation through Orchestrator's public run boundary.
use orchestrator_tool::{
    adapters::{meters, powers, scopes},
    config::Config,
    error_queue::{ErrorQueueStatus, read_and_drain_errors_for_model},
    run::{ExecutionMode, RunOptions, run_workflow_streaming_controlled},
    run_preparation::prepare_worker_launch_specs,
    template::Template,
    tool::ToolId,
    workflow::WorkflowRunEvent,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

#[path = "../../../tests/support/paths.rs"]
mod test_paths;

fn config() -> Config {
    Config::load(
        test_paths::from_env("ORCHESTRATOR_SIM_CONFIG").expect("local simulation config required"),
    )
    .unwrap()
}

fn template(instances: Value, steps: Value, backgrounds: Value) -> Template {
    Template::from_json_str(&json!({
        "name":"Selected simulation models","tool_instances":instances,"backgrounds":backgrounds,
        "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":steps}
    }).to_string()).unwrap()
}

fn run(t: &Template, config: &Config) -> (Vec<WorkflowRunEvent>, Vec<String>) {
    let specs =
        prepare_worker_launch_specs(t, ExecutionMode::Simulate, Path::new("."), config).unwrap();
    let options = RunOptions::default();
    let store = options.backgrounds.clone();
    let mut events = vec![];
    let timeout = Duration::from_secs(15);
    let summary = run_workflow_streaming_controlled(
        t,
        ExecutionMode::Simulate,
        &specs,
        timeout,
        timeout,
        timeout,
        None,
        options,
        |event| events.push(event),
        |_| false,
    )
    .unwrap();
    assert!(summary.succeeded(), "{summary:?}");
    let rows = store
        .lock()
        .unwrap()
        .metadata()
        .iter()
        .map(|m| {
            assert!(m.row_count > 0, "{m:?}");
            m.tool_kind.clone()
        })
        .collect();
    (events, rows)
}

#[test]
#[ignore = "requires four external Tool CLIs and ORCHESTRATOR_SIM_CONFIG"]
fn alternate_models_foreground_and_safe_off() {
    let config = config();
    let meters =
        meters::get_capabilities(Path::new("."), &config, Some("keysight-34460a")).unwrap();
    assert_eq!(meters.model_id, "keysight-34460a");
    let scope = scopes::get_capabilities_for_mode(
        Path::new("."),
        &config,
        ExecutionMode::Simulate,
        Some("tektronix-tbs1052b"),
    )
    .unwrap();
    assert_eq!(scope.analog_channels, 2);
    assert!(!scope.autoscale_supported);
    let mut instances = vec![
        json!({"id":"meter","tool":"meters","simulation_model_id":"keysight-34460a","setup":{"measurement":"voltage-dc","range_mode":"auto","nplc":1.0,"auto_zero":"on"}}),
        json!({"id":"scope","tool":"scopes","simulation_model_id":"tektronix-tbs1052b","setup":{}}),
    ];
    let mut steps = vec![
        json!({"type":"tool-action","id":"meter-read","target":"meter","action":"measure","arguments":{}}),
        json!({"type":"tool-action","id":"scope-read","target":"scope","action":"measure","arguments":{"channel":2,"item":"vpp"}}),
    ];
    for (instance, model, channel) in [
        ("supply-two", "keysight-e3646a", 2),
        ("supply-one", "gw-instek-psm-2010", 1),
    ] {
        let caps = powers::get_capabilities_for_mode(
            Path::new("."),
            &config,
            ExecutionMode::Simulate,
            Some(model),
        )
        .unwrap();
        assert_eq!(caps.channels, (1..=channel).collect::<Vec<_>>());
        instances
            .push(json!({"id":instance,"tool":"powers","simulation_model_id":model,"setup":{}}));
        steps.extend([
            json!({"type":"tool-action","id":format!("{instance}-set"),"target":instance,"action":"set-output","arguments":{"channel":channel,"voltage":1.0,"current":0.1}}),
            json!({"type":"tool-action","id":format!("{instance}-on"),"target":instance,"action":"output-on","arguments":{"channel":channel}}),
        ]);
    }
    for (instance, model, channel) in [
        ("wave-one", "keysight-33521b", 1),
        ("wave-two", "keysight-33510b", 2),
    ] {
        instances
            .push(json!({"id":instance,"tool":"wavegen","simulation_model_id":model,"setup":{}}));
        steps.extend([
            json!({"type":"tool-action","id":format!("{instance}-set"),"target":instance,"action":"set-waveform","arguments":{"channel":channel,"waveform":"sine","frequency_hz":1000,"amplitude_vpp":1}}),
            json!({"type":"tool-action","id":format!("{instance}-on"),"target":instance,"action":"output-on","arguments":{"channel":channel}}),
            json!({"type":"tool-action","id":format!("{instance}-read"),"target":instance,"action":"status","arguments":{"channel":channel}}),
        ]);
    }
    let t = template(json!(instances), json!(steps), json!([]));
    let (events, _) = run(&t, &config);
    for instance in t.tool_instances() {
        if instance.tool == ToolId::powers() {
            assert!(events.iter().any(|event| matches!(event, WorkflowRunEvent::PowersCleanup { instance:id, result:Some(powers::PowersSafeOffResult::Simulated),failure:None } if id == &instance.id)));
        }
        if instance.tool == ToolId::wavegen() {
            assert!(events.iter().any(|event| matches!(event, WorkflowRunEvent::WavegenCleanup { instance:id, off_confirmed:true,failure:None,.. } if id == &instance.id)));
        }
        let queue = read_and_drain_errors_for_model(
            Path::new("."),
            &config,
            &instance.tool,
            &instance.id,
            ExecutionMode::Simulate,
            instance.simulation_model_id.as_deref(),
        );
        if instance.tool == ToolId::scopes() && !scope.check_error_supported {
            assert!(queue.is_err());
        } else {
            let queue = queue.unwrap();
            assert_ne!(queue.status, ErrorQueueStatus::Failed, "{queue:?}");
        }
    }
}

#[test]
#[ignore = "requires external Meters and Scopes CLIs and ORCHESTRATOR_SIM_CONFIG"]
fn alternate_models_finite_background() {
    let config = config();
    let t = template(
        json!([
            {"id":"meter","tool":"meters","simulation_model_id":"keysight-34460a","setup":{"measurement":"voltage-dc","range_mode":"auto","nplc":1.0,"auto_zero":"on","trigger_mode":"software"}},
            {"id":"scope","tool":"scopes","simulation_model_id":"tektronix-tbs2074","setup":{}}
        ]),
        json!([
            {"type":"background","id":"meter-on","background_id":"meter-bg","action":"worker-on","capture":true},
            {"type":"background","id":"scope-on","background_id":"scope-bg","action":"worker-on","capture":true},
            {"type":"wait","id":"collect","duration_ms":1500},
            {"type":"background","id":"meter-off","background_id":"meter-bg","action":"worker-off","capture":true},
            {"type":"background","id":"scope-off","background_id":"scope-bg","action":"worker-off","capture":true}
        ]),
        json!([
            {"id":"meter-bg","tool_instance_id":"meter","limit_count":5,"timer_interval_ms":100},
            {"id":"scope-bg","tool_instance_id":"scope","limit_count":5,"scopes_measurements":[{"id":"vpp","channel":1,"item":"vpp"}],"scopes_interval_seconds":0.1}
        ]),
    );
    let (_, rows) = run(&t, &config);
    assert!(rows.iter().any(|tool| tool == "meters"));
    assert!(rows.iter().any(|tool| tool == "scopes"));
}

#[test]
#[ignore = "requires external Tool CLIs for offline manifests; never starts Live Workers"]
fn selected_simulation_models_do_not_change_live_launch_arguments() {
    use orchestrator_tool::{config::ResourceIdentity, tool_instance::ToolInstanceId};
    let mut config = config();
    let mut wire = serde_json::to_value(json!({
        "name":"Offline Live isolation",
        "tool_instances":[
            {"id":"meter","tool":"meters","simulation_model_id":"keysight-34460a","setup":{"measurement":"voltage-dc","range_mode":"auto","nplc":1.0,"auto_zero":"on"}},
            {"id":"supply","tool":"powers","simulation_model_id":"gw-instek-psm-2010","setup":{}},
            {"id":"scope","tool":"scopes","simulation_model_id":"tektronix-tbs1052b","setup":{}},
            {"id":"wave","tool":"wavegen","simulation_model_id":"keysight-33521b","setup":{}}
        ],
        "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
          "steps":[
             {"type":"tool-action","id":"meter-read","target":"meter","action":"measure","arguments":{}},
             {"type":"tool-action","id":"power-read","target":"supply","action":"measure","arguments":{"channel":1}},
             {"type":"tool-action","id":"scope-read","target":"scope","action":"measure","arguments":{"channel":1,"item":"vpp"}},
             {"type":"tool-action","id":"wave-read","target":"wave","action":"status","arguments":{"channel":1}}
          ]}
    })).unwrap();
    for (id, model, resource) in [
        ("meter", "keysight-34461a", "TCPIP0::192.0.2.1::INSTR"),
        ("supply", "keysight-e36312a", "TCPIP0::192.0.2.2::INSTR"),
        ("scope", "keysight-dsox4024a", "TCPIP0::192.0.2.3::INSTR"),
        ("wave", "keysight-33512b", "TCPIP0::192.0.2.4::INSTR"),
    ] {
        config.set_live_resource_with_identity(
            &ToolInstanceId::new(id).unwrap(),
            resource,
            Some(ResourceIdentity {
                model_id: Some(model.into()),
                ..Default::default()
            }),
        );
    }
    let selected = Template::from_json_str(&wire.to_string()).unwrap();
    let selected_specs =
        prepare_worker_launch_specs(&selected, ExecutionMode::Live, Path::new("."), &config)
            .unwrap();
    for instance in wire["tool_instances"].as_array_mut().unwrap() {
        instance
            .as_object_mut()
            .unwrap()
            .remove("simulation_model_id");
    }
    let defaults = Template::from_json_str(&wire.to_string()).unwrap();
    let default_specs =
        prepare_worker_launch_specs(&defaults, ExecutionMode::Live, Path::new("."), &config)
            .unwrap();
    assert_eq!(selected_specs, default_specs);
}

#[test]
#[ignore = "requires Powers CLI and ORCHESTRATOR_SIM_CONFIG"]
fn powers_manual_operations_confirm_selected_model_capabilities() {
    let config = config();
    let executable = config.executable_path(&ToolId::powers()).unwrap();
    let timeout = Duration::from_secs(15);
    for (model, channels) in [
        ("keysight-e36312a", vec![1, 2, 3]),
        ("keysight-edu36311a", vec![1, 2, 3]),
        ("gw-instek-psm-2010", vec![1]),
    ] {
        let spec = powers::simulate_worker_launch_spec_for_model(
            executable,
            Path::new("."),
            &config,
            Some(model),
        )
        .unwrap();
        let manifest = orchestrator_tool::adapters::probe_existing_worker_integration(
            executable,
            &ToolId::powers(),
        )
        .unwrap();
        let session =
            orchestrator_tool::worker::start_worker(&spec.with_manifest(manifest), timeout)
                .unwrap();
        let status =
            powers::normalized_protection_status_all(&session, ExecutionMode::Simulate, timeout)
                .unwrap();
        assert_eq!(
            status
                .channels
                .iter()
                .map(|c| c.channel)
                .collect::<Vec<_>>(),
            channels
        );
        assert_eq!(
            powers::safe_off_all(&session, ExecutionMode::Simulate, timeout).unwrap(),
            powers::PowersSafeOffResult::Simulated
        );
        powers::clear_protection(&session, channels[0], ExecutionMode::Simulate, timeout).unwrap();
        let status =
            powers::normalized_protection_status_all(&session, ExecutionMode::Simulate, timeout)
                .unwrap();
        assert!(status.channels.iter().all(|ch| !ch.output_enabled));
        assert!(session.shutdown(timeout).unwrap().success());
    }
}
