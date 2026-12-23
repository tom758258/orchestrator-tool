use std::{env, time::Duration};

use orchestrator_tool::{
    config::Config,
    error_queue::{ErrorQueueStatus, read_and_drain_errors},
    run::{ExecutionMode, run_simulated_workflow},
    run_preparation::prepare_worker_launch_specs,
    template::Template,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    workflow::StepOutcome,
    workflow_csv::serialize_result_rows_csv,
};
use serde_json::{Value, json};

#[path = "../../../tests/support/paths.rs"]
mod test_paths;

const MEASUREMENT: &str = include_str!("../../../tests/fixtures/electronicload/measure.json");

#[test]
fn electronicload_template_validates_parameter_bindings_and_round_trips() {
    let parsed = Template::from_json_str(MEASUREMENT).unwrap();
    // Round trip tool-specific setup and the numeric Variable binding.
    let json = parsed.to_json_string().unwrap();
    let again = Template::from_json_str(&json).unwrap();
    assert_eq!(parsed, again);
    let source: Value = serde_json::from_str(MEASUREMENT).unwrap();
    for (key, value) in [
        ("rise_slew", Value::Null),
        ("mode", json!("CR")),
        ("range", json!("other")),
        ("unexpected", json!(1)),
    ] {
        let mut broken = source.clone();
        broken["workflow"]["steps"][1]["arguments"][key] = value;
        assert!(
            Template::from_json_str(&broken.to_string()).is_err(),
            "{key}"
        );
    }
    let mut timestamp = source.clone();
    timestamp["workflow"]["steps"][1]["bindings"]["current"] = json!({"source":"timestamp"});
    let error = Template::from_json_str(&timestamp.to_string()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Timestamp is not a numeric source")
    );

    let mut invalid = source.clone();
    for value in [json!("0.1"), json!(true), Value::Null, json!([]), json!({})] {
        invalid["workflow"]["steps"][1]["bindings"]["current"] =
            json!({"source":"literal","value":value});
        let error = Template::from_json_str(&invalid.to_string()).unwrap_err();
        let message = error.to_string();
        assert!(message.contains("literal must be numeric"), "{message}");
    }
    let literal = json!({"source":"literal","value":0.1});
    for operator in [
        "equal",
        "not-equal",
        "greater-than",
        "greater-than-or-equal",
        "less-than",
        "less-than-or-equal",
    ] {
        invalid["workflow"]["steps"][1]["bindings"]["current"] =
            json!({"source":"expression","left":literal,"operator":operator,"right":literal});
        let error = Template::from_json_str(&invalid.to_string()).unwrap_err();
        let message = error.to_string();
        let expected = "Calculation requires an arithmetic operator";
        assert!(message.contains(expected), "{message}");
    }
    let text_operand = json!({"source":"literal","value":"0.1"});
    for binding in [
        json!({"source":"expression","left":text_operand,"operator":"add","right":literal}),
        json!({"source":"expression","left":literal,"operator":"multiply","right":text_operand}),
        json!({"source":"expression","left":text_operand,"operator":"round"}),
    ] {
        invalid["workflow"]["steps"][1]["bindings"]["current"] = binding;
        let error = Template::from_json_str(&invalid.to_string()).unwrap_err();
        let message = error.to_string();
        let expected = "Calculation literal must be numeric";
        assert!(message.contains(expected), "{message}");
    }

    let mut numeric = source.clone();
    for binding in [
        json!({"source":"elapsed-time"}),
        literal.clone(),
        json!({"source":"expression","left":literal,"operator":"add","right":literal}),
        json!({"source":"expression","left":literal,"operator":"round"}),
    ] {
        numeric["workflow"]["steps"][1]["bindings"]["current"] = binding;
        Template::from_json_str(&numeric.to_string()).unwrap();
    }

    numeric["workflow"]["steps"][1]["bindings"]["current"] =
        json!({"source":"step-output","step_id":"previous-measure","pointer":"/current_a"});
    numeric["workflow"]["steps"]
        .as_array_mut()
        .unwrap()
        .insert(
            1,
            json!({"type":"tool-action","id":"previous-measure","target":"load-1","action":"measure","arguments":{}}),
        );
    Template::from_json_str(&numeric.to_string()).unwrap();
    let previous =
        json!({"source":"step-output","step_id":"previous-measure","pointer":"/current_a"});
    numeric["workflow"]["steps"][2]["bindings"]["current"] =
        json!({"source":"expression","left":previous,"operator":"multiply","right":literal});
    Template::from_json_str(&numeric.to_string()).unwrap();

    let mut advanced = source;
    advanced["workflow"]["steps"][2]["action"] = json!("trace-start");
    assert!(Template::from_json_str(&advanced.to_string()).is_err());
}

fn sim_environment() -> Config {
    let mut config = Config::default();
    configure(
        &mut config,
        ToolId::electronicload(),
        "ORCHESTRATOR_TEST_ELECTRONICLOAD_EXE",
    );
    config
}

fn configure(config: &mut Config, tool: ToolId, key: &str) {
    let executable =
        test_paths::from_env(key).unwrap_or_else(|| panic!("Set {key} to the external CLI"));
    config.set_executable_path(&tool, executable.canonicalize().unwrap());
}

fn verify_workflow(template: Template, config: &Config) {
    let directory = env::current_dir().unwrap();
    let specs = prepare_worker_launch_specs(&template, ExecutionMode::Simulate, &directory, config)
        .unwrap();
    let run = run_simulated_workflow(
        &template,
        &specs,
        Duration::from_secs(10),
        Duration::from_secs(10),
        Duration::from_secs(5),
    )
    .unwrap();
    for step in run.step_executions() {
        assert!(
            matches!(step.outcome(), StepOutcome::Succeeded { .. }),
            "{step:?}"
        );
    }
    assert_eq!(run.result_rows().len(), 1);
    let csv = serialize_result_rows_csv(run.result_rows()).unwrap();
    assert!(csv.contains("Voltage (V),Current (A),Power (W)"), "{csv}");
}

#[test]
#[ignore = "requires the explicitly supplied Electronic Load executable; SIM only"]
fn electronicload_real_simulation() {
    let config = sim_environment();
    let mut wire: Value = serde_json::from_str(MEASUREMENT).unwrap();
    let steps = wire["workflow"]["steps"].as_array_mut().unwrap();
    for (mode, arguments) in [
        ("cv", json!({"mode":"CV","range":"auto","voltage":2})),
        ("cw", json!({"mode":"CW","power":1})),
        ("cr", json!({"mode":"CR","range":"auto","resistance":2})),
        (
            "cr-led",
            json!({"mode":"CR-LED","range":"auto","resistance":2,"vdrop":1}),
        ),
    ] {
        steps.extend([
            json!({"id":format!("set-{mode}"),"type":"tool-action","target":"load-1","action":"set-load","arguments":arguments}),
            json!({"id":format!("read-{mode}"),"type":"tool-action","target":"load-1","action":"readback","arguments":{}}),
        ]);
    }
    verify_workflow(Template::from_json_str(&wire.to_string()).unwrap(), &config);
    let result = read_and_drain_errors(
        &env::current_dir().unwrap(),
        &config,
        &ToolId::electronicload(),
        &ToolInstanceId::new("load-1").unwrap(),
        ExecutionMode::Simulate,
    )
    .unwrap();
    assert_eq!(result.status, ErrorQueueStatus::QueueEmpty);
}

#[test]
#[ignore = "requires explicitly supplied Electronic Load, Powers and Meters executables; SIM only"]
fn electronicload_cross_tool_simulation() {
    let mut config = sim_environment();
    configure(
        &mut config,
        ToolId::powers(),
        "ORCHESTRATOR_TEST_POWERS_EXE",
    );
    configure(
        &mut config,
        ToolId::meters(),
        "ORCHESTRATOR_TEST_METERS_EXECUTABLE",
    );
    let mut wire: Value = serde_json::from_str(MEASUREMENT).unwrap();
    wire["tool_instances"].as_array_mut().unwrap().extend([
        json!({"id":"supply","tool":"powers","setup":{}}),
        json!({"id":"meter","tool":"meters","setup":{
            "measurement":"voltage-dc","range_mode":"auto","manual_range":null,
            "nplc":1,"auto_zero":"on","dcv_input_impedance":null,"current_terminal":null
        }}),
    ]);
    let steps = wire["workflow"]["steps"].as_array_mut().unwrap();
    steps.splice(0..0, [
        json!({"type":"tool-action","id":"supply-set","target":"supply","action":"set-output","arguments":{"channel":1,"voltage":5.0}}),
        json!({"type":"tool-action","id":"supply-on","target":"supply","action":"output-on","arguments":{"channel":1}}),
        json!({"type":"tool-action","id":"supply-read","target":"supply","action":"measure","arguments":{"channel":1}}),
        json!({"type":"tool-action","id":"meter-read","target":"meter","action":"measure","arguments":{}}),
    ]);
    steps.extend([
        json!({"type":"assert","id":"compare","left":{"source":"step-output","step_id":"read","pointer":"/voltage_v"},
            "operator":"not-equal","right":{"source":"step-output","step_id":"supply-read","pointer":"/data/measurements/voltage"},
            "message":"Independent simulators produce distinct voltages"}),
        json!({"type":"output","id":"meter-volts","name":"DMM (V)","page":"Results",
            "value":{"source":"step-output","step_id":"meter-read","pointer":"/value"}}),
        json!({"type":"tool-action","id":"supply-off","target":"supply","action":"output-off","arguments":{"channel":1}}),
    ]);
    verify_workflow(Template::from_json_str(&wire.to_string()).unwrap(), &config);
}
