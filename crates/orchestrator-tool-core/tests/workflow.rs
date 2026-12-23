use std::{collections::HashMap, time::Duration};

use orchestrator_tool::{
    run::run_simulated_workflow,
    template::{Template, TemplateError},
    tool::ToolId,
    tool_instance::{ToolInstance, ToolInstanceId, ToolSetup},
    workflow::{
        ActionId, Expression, ExpressionOperand, ExpressionOperator, InputValue,
        OutputProjectionError, Step, StepId, StepKind, StepOutcome, StepResult, VariableId,
        Workflow, WorkflowError,
    },
};
use serde_json::json;

#[test]
fn comparison_expression_flows_through_simulated_workflow() {
    let template = Template::from_json_str(
        &json!({
            "tool_instances": [],
            "name": "Comparison integration",
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                {
                    "type": "set-variable", "id": "set-threshold", "variable": "threshold",
                    "value": { "source": "literal", "value": 3 }
                },
                {
                    "type": "output", "id": "measurement", "name": "measurement", "page": "Results",
                    "value": { "source": "literal", "value": { "value": 5 } }
                },
                {
                    "type": "set-variable", "id": "set-passed", "variable": "passed",
                    "value": {
                        "source": "expression",
                        "left": { "source": "step-output", "step_id": "measurement", "pointer": "/value" },
                        "operator": "greater-than",
                        "right": { "source": "variable", "variable": "threshold" }
                    }
                },
                {
                    "type": "output", "id": "output-passed", "name": "output-passed", "page": "Results",
                    "value": { "source": "variable", "variable": "passed" }
                }
            ] }
        })
        .to_string(),
    )
    .unwrap();
    let run = run_simulated_workflow(
        &template,
        &HashMap::new(),
        Duration::from_secs(5),
        Duration::from_secs(5),
        Duration::from_secs(5),
    )
    .unwrap();
    let results = run
        .step_executions()
        .iter()
        .map(|execution| execution.result().clone())
        .collect::<Vec<_>>();

    let outputs = template.workflow().project_outputs(&results).unwrap();
    assert_eq!(
        outputs
            .iter()
            .map(|output| output.name())
            .collect::<Vec<_>>(),
        ["measurement", "output-passed"]
    );
    assert_eq!(outputs[1].value(), &json!(true));
    let saved: serde_json::Value =
        serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
    assert!(saved.get("schema_version").is_none());
    assert_eq!(saved["workflow"]["steps"][1]["name"], "measurement");
    assert_eq!(
        Template::from_json_str(&saved.to_string()).unwrap(),
        template
    );

    assert_eq!(results.len(), 4);
    for (result, (id, output)) in results.iter().zip([
        ("set-threshold", json!(3)),
        ("measurement", json!({ "value": 5 })),
        ("set-passed", json!(true)),
        ("output-passed", json!(true)),
    ]) {
        assert_eq!(result.step_id().as_str(), id);
        assert_eq!(result.outcome(), &StepOutcome::Succeeded { output });
    }
}

#[test]
fn workflow_template_step_result_integration() {
    let workflow = Workflow::new(vec![
        Step::new(
            StepId::new("power-set-1").unwrap(),
            StepKind::ToolAction {
                target: ToolInstanceId::new("powers-1").unwrap(),
                action: ActionId::new("set-output").unwrap(),
                arguments: json!({ "channel": 1, "voltage": 5.0 }),
                bindings: Default::default(),
            },
        ),
        Step::new(
            StepId::new("wait-1").unwrap(),
            StepKind::Wait { duration_ms: 500 },
        ),
        Step::new(
            StepId::new("meter-read-1").unwrap(),
            StepKind::ToolAction {
                target: ToolInstanceId::new("meters-1").unwrap(),
                action: ActionId::new("measure").unwrap(),
                arguments: json!({}),
                bindings: Default::default(),
            },
        ),
    ])
    .unwrap();

    let template = Template::new(
        "Workflow Integration".to_owned(),
        vec![
            ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("powers-1").unwrap(),
                tool: ToolId::powers(),
                setup: ToolSetup::Powers(orchestrator_tool::powers_setup::PowersSetup::default()),
            },
            ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("meters-1").unwrap(),
                tool: ToolId::meters(),
                setup: ToolSetup::Meters(
                    serde_json::from_value(json!({
                        "measurement": "voltage-dc", "range_mode": "auto", "manual_range": null,
                        "nplc": 1.0, "auto_zero": "on", "dcv_input_impedance": null,
                        "current_terminal": null
                    }))
                    .unwrap(),
                ),
            },
        ],
        workflow,
    )
    .unwrap();
    let json = template.to_json_string().unwrap();
    let restored = Template::from_json_str(&json).unwrap();

    assert_eq!(restored, template);

    let meter_step = restored
        .workflow()
        .steps()
        .iter()
        .find(|step| step.id().as_str() == "meter-read-1")
        .unwrap();

    let output = json!({ "value": 3.3012, "unit": "V" });
    let result = StepResult::new(
        meter_step.id().clone(),
        StepOutcome::Succeeded {
            output: output.clone(),
        },
    );

    assert_eq!(result.step_id(), meter_step.id());
    assert_eq!(
        result.outcome(),
        &StepOutcome::Succeeded {
            output: output.clone()
        }
    );
}

fn output_step(id: &str, name: &str, value: InputValue) -> Step {
    Step::new(
        StepId::new(id).unwrap(),
        StepKind::Output {
            name: name.to_owned(),
            value,
        },
    )
}

#[test]
fn named_outputs_project_in_workflow_order_and_ignore_other_steps() {
    let workflow = Workflow::new(vec![
        Step::new(
            StepId::new("wait").unwrap(),
            StepKind::Wait { duration_ms: 0 },
        ),
        output_step("read-voltage", "voltage", InputValue::Literal(json!(5))),
        Step::new(
            StepId::new("set-x").unwrap(),
            StepKind::SetVariable {
                variable: VariableId::new("x").unwrap(),
                value: InputValue::Literal(json!(9)),
            },
        ),
        output_step("check-passed", "passed", InputValue::Literal(json!(true))),
    ])
    .unwrap();
    let template = Template::new("Named outputs".to_owned(), Default::default(), workflow).unwrap();
    let restored = Template::from_json_str(&template.to_json_string().unwrap()).unwrap();
    assert_eq!(restored, template);
    let workflow = restored.workflow();
    let run = run_simulated_workflow(
        &template,
        &HashMap::new(),
        Duration::from_secs(5),
        Duration::from_secs(5),
        Duration::from_secs(5),
    )
    .unwrap();
    let mut results = run
        .step_executions()
        .iter()
        .map(|execution| execution.result().clone())
        .collect::<Vec<_>>();
    results.reverse();
    let outputs = workflow.project_outputs(&results).unwrap();
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].name(), "voltage");
    assert_eq!(outputs[0].value(), &json!(5));
    assert_eq!(outputs[1].name(), "passed");
    assert_eq!(outputs[1].value(), &json!(true));
}

#[test]
fn invalid_and_duplicate_output_names_are_rejected() {
    for name in ["", " \t"] {
        assert!(matches!(
            Workflow::new(vec![output_step(
                "out",
                name,
                InputValue::Literal(json!(5))
            )]),
            Err(WorkflowError::InvalidOutputName(_))
        ));
    }
    assert!(matches!(Workflow::new(vec![
        output_step("first", "voltage", InputValue::Literal(json!(5))),
        output_step("second", "voltage", InputValue::Literal(json!(true))),
    ]), Err(WorkflowError::DuplicateOutputName(name)) if name == "voltage"));
}

#[test]
fn projection_rejects_missing_failed_and_cancelled_outputs() {
    let workflow = Workflow::new(vec![
        Step::new(
            StepId::new("set-x").unwrap(),
            StepKind::SetVariable {
                variable: VariableId::new("x").unwrap(),
                value: InputValue::Expression(Expression::new(
                    ExpressionOperand::Literal(json!(1)),
                    ExpressionOperator::Divide,
                    ExpressionOperand::Literal(json!(0)),
                )),
            },
        ),
        output_step(
            "out",
            "voltage",
            InputValue::Variable(VariableId::new("x").unwrap()),
        ),
    ])
    .unwrap();
    let run = run_simulated_workflow(
        &Template::new("Test".to_owned(), vec![], workflow.clone()).unwrap(),
        &HashMap::new(),
        Duration::from_secs(5),
        Duration::from_secs(5),
        Duration::from_secs(5),
    )
    .unwrap();
    let results = run
        .step_executions()
        .iter()
        .map(|execution| execution.result().clone())
        .collect::<Vec<_>>();
    assert_eq!(results.len(), 1);
    assert!(matches!(workflow.project_outputs(&results),
        Err(OutputProjectionError::MissingStepResult(id)) if id.as_str() == "out"));
    for outcome in [
        StepOutcome::Failed {
            message: "unresolved variable x".to_owned(),
        },
        StepOutcome::Cancelled,
    ] {
        let results = [StepResult::new(
            StepId::new("out").unwrap(),
            outcome.clone(),
        )];
        assert!(matches!(workflow.project_outputs(&results),
            Err(OutputProjectionError::UnsuccessfulStep { step_id, outcome: actual })
                if step_id.as_str() == "out" && actual == outcome));
    }
}

// Shared wire fixture also protects While template parsing and serialization.
fn while_wire(limit: usize, stop: usize) -> serde_json::Value {
    json!({
        "name": "While counter", "tool_instances": [],
        "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
            { "type": "set-variable", "id": "init", "variable": "x",
              "value": { "source": "literal", "value": 0 } },
            { "type": "while", "id": "repeat", "max_iterations": limit,
              "left": { "source": "variable", "variable": "x" }, "operator": "less-than",
              "right": { "source": "literal", "value": stop }, "steps": [
                { "type": "set-variable", "id": "increment", "variable": "x", "value": {
                    "source": "expression", "left": { "source": "variable", "variable": "x" },
                    "operator": "add", "right": { "source": "literal", "value": 1 } } },
                { "type": "output", "id": "out", "name": "x", "page": "Results",
                  "value": { "source": "step-output", "step_id": "increment", "pointer": "" } }
              ] },
            { "type": "set-variable", "id": "after", "variable": "final",
              "value": { "source": "variable", "variable": "x" } }
        ] }
    })
}

fn execute_while_wire(
    wire: &serde_json::Value,
) -> (
    orchestrator_tool::workflow::WorkflowRunResult,
    Vec<orchestrator_tool::workflow::WorkflowRunEvent>,
) {
    let template = Template::from_json_str(&wire.to_string()).unwrap();
    let mut events = Vec::new();
    let result = orchestrator_tool::executor::execute_workflow_with_events(
        &template,
        &HashMap::new(),
        orchestrator_tool::run::ExecutionMode::Simulate,
        Duration::from_secs(1),
        |event| events.push(event),
    )
    .unwrap();
    (result, events)
}

#[test]
fn while_limits_round_trip_and_validate() {
    for limit in [json!(1000), json!(1), json!(null)] {
        let mut wire = while_wire(1000, 0);
        wire["workflow"]["steps"][1]["max_iterations"] = limit.clone();
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        let serialized = template.to_json_string().unwrap();
        let saved: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(saved["workflow"]["steps"][1]["max_iterations"], limit);
        assert!(
            saved["workflow"]["steps"][1]
                .get("max_iterations")
                .is_some()
        );
        assert_eq!(Template::from_json_str(&serialized).unwrap(), template);
    }
}

#[test]
fn while_template_rejects_missing_max_iterations() {
    let mut wire = while_wire(1000, 0);
    wire["workflow"]["steps"][1]
        .as_object_mut()
        .unwrap()
        .remove("max_iterations");

    let error = Template::from_json_str(&wire.to_string()).unwrap_err();
    assert!(error.to_string().contains("max_iterations"));
}

#[test]
fn unlimited_while_false_condition_runs_no_iterations() {
    let mut wire = while_wire(1, 0);
    wire["workflow"]["steps"][1]["max_iterations"] = json!(null);
    let (run, _) = execute_while_wire(&wire);
    assert_eq!(run.step_executions().len(), 3);
    assert!(run.result_rows().is_empty());
    assert!(
        run.step_executions()
            .iter()
            .all(|execution| matches!(execution.outcome(), StepOutcome::Succeeded { .. }))
    );
}

#[test]
fn unlimited_while_stops_after_two_committed_iterations() {
    use orchestrator_tool::workflow::WorkflowRunEvent;
    use std::cell::Cell;
    let mut wire = while_wire(1, 1);
    wire["workflow"]["steps"][1]["max_iterations"] = json!(null);
    wire["workflow"]["steps"][1]["left"] = json!({ "source": "literal", "value": 0 });
    let template = Template::from_json_str(&wire.to_string()).unwrap();
    let commits = Cell::new(0);
    let mut stop_checks = 0;
    let run = orchestrator_tool::executor::execute_workflow_with_loop_stop(
        &template,
        &HashMap::new(),
        orchestrator_tool::run::ExecutionMode::Simulate,
        Duration::from_secs(1),
        |event| {
            if matches!(event, WorkflowRunEvent::ResultRowCommitted(_)) {
                commits.set(commits.get() + 1);
            }
        },
        |id| {
            assert_eq!(id.as_str(), "repeat");
            stop_checks += 1;
            assert_eq!(commits.get(), stop_checks);
            stop_checks == 2
        },
    )
    .unwrap();
    assert_eq!(stop_checks, 2);
    assert_eq!(run.result_rows().len(), 2);
    for (index, row) in run.result_rows().iter().enumerate() {
        assert_eq!(row.while_iteration().unwrap().iteration_index(), index);
        assert_eq!(row.outputs()[0].value(), &json!((index + 1) as f64));
    }
    assert!(
        run.step_executions()
            .iter()
            .all(|execution| matches!(execution.outcome(), StepOutcome::Succeeded { .. }))
    );
    assert_eq!(
        run.step_executions().last().unwrap().step_id().as_str(),
        "after"
    );
}

#[test]
fn while_commits_successful_iterations_and_orders_progress() {
    use orchestrator_tool::workflow::WorkflowRunEvent;
    let wire = while_wire(10, 3);
    let template = Template::from_json_str(&wire.to_string()).unwrap();
    assert_eq!(
        Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
        template
    );
    let (run, events) = execute_while_wire(&wire);
    assert_eq!(run.step_executions().len(), 9);
    assert_eq!(run.result_rows().len(), 3);
    assert!(
        run.step_executions()
            .iter()
            .all(|e| matches!(e.outcome(), StepOutcome::Succeeded { .. }))
    );
    for (index, row) in run.result_rows().iter().enumerate() {
        assert_eq!(row.outputs()[0].value().as_f64(), Some((index + 1) as f64));
        let iteration = row.while_iteration().unwrap();
        assert_eq!(iteration.while_step_id().as_str(), "repeat");
        assert_eq!(iteration.iteration_index(), index);
        assert!(row.for_iteration().is_none());
        for offset in 0..2 {
            let execution = &run.step_executions()[1 + index * 2 + offset];
            assert_eq!(execution.while_iteration(), Some(iteration));
            assert!(execution.for_iteration().is_none());
            assert_eq!(
                events[1 + index * 3 + offset],
                WorkflowRunEvent::StepCompleted(execution.clone())
            );
        }
        assert_eq!(
            events[3 + index * 3],
            WorkflowRunEvent::ResultRowCommitted(row.clone())
        );
    }
    let aggregate = &run.step_executions()[7];
    assert_eq!(aggregate.step_id().as_str(), "repeat");
    assert_eq!(
        aggregate.outcome(),
        &StepOutcome::Succeeded {
            output: json!(null)
        }
    );
    assert!(aggregate.for_iteration().is_none() && aggregate.while_iteration().is_none());
    assert_eq!(
        events[10],
        WorkflowRunEvent::StepCompleted(aggregate.clone())
    );
    assert_eq!(events.len(), 12);
    assert_eq!(
        run.step_executions()[8].outcome(),
        &StepOutcome::Succeeded { output: json!(3.0) }
    );
}

#[test]
fn while_precondition_and_guard_allow_exactly_the_limit() {
    let (zero, _) = execute_while_wire(&while_wire(2, 0));
    assert_eq!(zero.step_executions().len(), 3);
    assert!(zero.result_rows().is_empty());
    assert!(
        zero.step_executions()
            .iter()
            .all(|e| matches!(e.outcome(), StepOutcome::Succeeded { .. }))
    );
    let (exact, _) = execute_while_wire(&while_wire(2, 2));
    assert_eq!(exact.result_rows().len(), 2);
    assert!(
        exact
            .step_executions()
            .iter()
            .all(|e| matches!(e.outcome(), StepOutcome::Succeeded { .. }))
    );
    let (limited, _) = execute_while_wire(&while_wire(2, 3));
    assert_eq!(limited.result_rows().len(), 2);
    assert_eq!(limited.step_executions().len(), 6);
    let aggregate = limited.step_executions().last().unwrap();
    assert_eq!(aggregate.step_id().as_str(), "repeat");
    assert!(
        matches!(aggregate.outcome(), StepOutcome::Failed { message }
        if message == "While reached max_iterations while condition is still true")
    );
    let mut unresolved = while_wire(2, 3);
    unresolved["workflow"]["steps"][1]["left"]["variable"] = json!("missing");
    assert!(matches!(Template::from_json_str(&unresolved.to_string()),
        Err(TemplateError::Workflow(WorkflowError::InvalidVariableReference { step_id, .. }))
            if step_id.as_str() == "repeat"));
    // Value-dependent condition failures still use the runtime fail-fast path.
    unresolved["workflow"]["steps"][1]["left"] = json!({"source":"literal","value":"text"});
    let (failed, _) = execute_while_wire(&unresolved);
    assert_eq!(failed.step_executions().len(), 2);
    assert!(matches!(
        failed.step_executions()[1].outcome(),
        StepOutcome::Failed { .. }
    ));
    assert!(failed.result_rows().is_empty());
}

#[test]
fn while_failure_discards_only_the_current_staged_row() {
    use orchestrator_tool::workflow::WorkflowRunEvent;
    let mut wire = while_wire(10, 3);
    wire["workflow"]["steps"][1]["max_iterations"] = json!(null);
    wire["workflow"]["steps"][1]["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "type": "assert", "id": "check", "left": { "source": "variable", "variable": "x" },
            "operator": "less-than", "right": { "source": "literal", "value": 2 }, "message": "stop"
        }));
    let (run, events) = execute_while_wire(&wire);
    assert_eq!(run.result_rows().len(), 1);
    assert_eq!(run.result_rows()[0].outputs()[0].value(), &json!(1.0));
    assert_eq!(run.step_executions().len(), 8);
    assert!(matches!(
        run.step_executions()[6].outcome(),
        StepOutcome::Failed { .. }
    ));
    assert!(matches!(
        run.step_executions()[7].outcome(),
        StepOutcome::Failed { .. }
    ));
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, WorkflowRunEvent::ResultRowCommitted(_)))
            .count(),
        1
    );
    assert_eq!(
        events.last(),
        Some(&WorkflowRunEvent::StepCompleted(
            run.step_executions()[7].clone()
        ))
    );
}

#[test]
fn while_validation_rejects_invalid_conditions_and_guards() {
    let base = while_wire(10, 3);
    for (field, value, diagnostic) in [
        ("operator", json!("add"), "comparison operator"),
        ("max_iterations", json!(0), "positive max_iterations"),
    ] {
        let mut wire = base.clone();
        wire["workflow"]["steps"][1][field] = value;
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains(diagnostic)
        );
    }
    let for_step = json!({ "type": "for", "id": "outer", "variable": "i",
        "range": { "start": "1", "stop": "2", "step": "1" }, "steps": [] });
    // Both loop kinds accept finite nesting.
    for (mut outer, inner) in [
        (for_step.clone(), base["workflow"]["steps"][1].clone()),
        (base["workflow"]["steps"][1].clone(), for_step),
    ] {
        outer["steps"] = json!([inner]);
        let mut wire = base.clone();
        wire["workflow"]["steps"] = json!([base["workflow"]["steps"][0], outer]);
        assert!(Template::from_json_str(&wire.to_string()).is_ok());
    }
}

#[test]
fn unlimited_while_rejects_empty_body_but_finite_while_allows_it() {
    let mut wire = while_wire(10, 0);
    wire["workflow"]["steps"][1]["steps"] = json!([]);
    assert!(Template::from_json_str(&wire.to_string()).is_ok());

    wire["workflow"]["steps"][1]["max_iterations"] = json!(null);
    let error = Template::from_json_str(&wire.to_string())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("While step repeat") && error.contains("empty body"),
        "{error}"
    );
}

#[test]
fn while_step_output_scope_and_row_scope_follow_loop_boundaries() {
    let base = while_wire(3, 2);
    for (pointer, target) in [
        ("/workflow/steps/1/left", "increment"),
        ("/workflow/steps/1/steps/0/value", "out"),
        ("/workflow/steps/2/value", "increment"),
    ] {
        let mut wire = base.clone();
        *wire.pointer_mut(pointer).unwrap() =
            json!({ "source": "step-output", "step_id": target, "pointer": "" });
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains("not an earlier step")
        );
    }
    let mut wire = base.clone();
    wire["workflow"]["steps"][1]["right"] =
        json!({ "source": "step-output", "step_id": "init", "pointer": "" });
    assert!(Template::from_json_str(&wire.to_string()).is_ok());
    let mut root_output = base.clone();
    root_output["workflow"]["steps"].as_array_mut().unwrap().push(json!({
        "type": "output", "id": "root-output", "name": "root", "page": "Results", "value": { "source": "literal", "value": 1 }
    }));
    assert!(
        Template::from_json_str(&root_output.to_string())
            .unwrap_err()
            .to_string()
            .contains("loop paths")
    );
    let mut two_scopes = base.clone();
    two_scopes["workflow"]["steps"].as_array_mut().unwrap().push(json!({
        "type": "for", "id": "sweep", "variable": "i",
        "range": { "start": "1", "stop": "2", "step": "1" }, "steps": [
            { "type": "output", "id": "out-i", "name": "i", "page": "Results", "value": { "source": "variable", "variable": "i" } }
        ]
    }));
    assert!(
        Template::from_json_str(&two_scopes.to_string())
            .unwrap_err()
            .to_string()
            .contains("loop paths")
    );
    wire = base;
    wire["workflow"]["steps"][1]["steps"]
        .as_array_mut()
        .unwrap()
        .pop();
    let (no_outputs, _) = execute_while_wire(&wire);
    assert_eq!(no_outputs.result_rows().len(), 1);
    assert!(no_outputs.result_rows()[0].while_iteration().is_none());
}

#[test]
fn while_string_condition_and_if_empty_else_execute_without_workers() {
    let workflow = Template::from_json_str(
        &json!({
            "name":"String and If","tool_instances":[],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[
                {"type":"set-variable","id":"set-status","variable":"status",
                    "value":{"source":"literal","value":"WAITING"}},
                {"type":"while","id":"wait-ready","max_iterations":2,
                    "left":{"source":"variable","variable":"status"},"operator":"not-equal",
                    "right":{"source":"literal","value":"READY"},
                    "steps":[{"type":"set-variable","id":"mark-ready","variable":"status",
                        "value":{"source":"literal","value":"READY"}}]},
                {"type":"if","id":"skip","left":{"source":"variable","variable":"status"},
                    "operator":"not-equal","right":{"source":"literal","value":"READY"},
                    "then_steps":[{"type":"assert","id":"must-not-run",
                        "left":{"source":"literal","value":false},"operator":"equal",
                        "right":{"source":"literal","value":true},"message":"unexpected"}],
                    "else_steps":[]},
                {"type":"output","id":"done","name":"done","page":"Results",
                    "value":{"source":"variable","variable":"status"}}
            ]}
        })
        .to_string(),
    )
    .unwrap();
    let run = run_simulated_workflow(
        &workflow,
        &HashMap::new(),
        Duration::from_secs(1),
        Duration::from_secs(1),
        Duration::from_secs(1),
    )
    .unwrap();
    assert_eq!(run.result_rows().len(), 1);
    assert_eq!(run.result_rows()[0].outputs()[0].value(), &json!("READY"));
    assert!(
        !run.step_executions()
            .iter()
            .any(|step| step.step_id().as_str() == "must-not-run")
    );
}

#[test]
fn if_branch_error_fails_without_running_other_branch_or_later_steps() {
    let workflow = Template::from_json_str(&json!({
        "name":"Failed If","tool_instances":[],
        "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[
            {"type":"if","id":"decision","left":{"source":"literal","value":true},
                "operator":"equal","right":{"source":"literal","value":true},
                "then_steps":[{"type":"assert","id":"fail","left":{"source":"literal","value":1},
                    "operator":"equal","right":{"source":"literal","value":2},"message":"expected"}],
                "else_steps":[{"type":"wait","id":"unselected","duration_ms":0}]},
            {"type":"wait","id":"later","duration_ms":0}
        ]}
    }).to_string()).unwrap();
    let run = run_simulated_workflow(
        &workflow,
        &HashMap::new(),
        Duration::from_secs(1),
        Duration::from_secs(1),
        Duration::from_secs(1),
    )
    .unwrap();
    let ids: Vec<_> = run
        .step_executions()
        .iter()
        .map(|step| step.step_id().as_str())
        .collect();
    assert_eq!(ids, vec!["fail", "decision"]);
    assert!(matches!(
        run.step_executions()[1].outcome(),
        StepOutcome::Failed { .. }
    ));
}

fn process_template(steps: serde_json::Value) -> Result<Template, TemplateError> {
    Template::from_json_str(
        &json!({
            "name": "Data processing",
            "tool_instances": [],
            "workflow": {
                "interaction": {"enabled": false, "max_active_command_status": 4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
                "steps": steps
            }
        })
        .to_string(),
    )
}

#[test]
fn process_results_round_trip_and_feed_later_steps_without_workers() {
    let template = process_template(json!([
        {"type":"set-variable","id":"set-text","variable":"text",
            "value":{"source":"literal","value":"STATUS:PASS"}},
        {"type":"string-process","id":"extract","operation":"substring","arguments":{
            "input":{"source":"variable","variable":"text"},
            "start_index":{"source":"literal","value":7},
            "length":{"source":"literal","value":4}}},
        {"type":"string-process","id":"contains","operation":"contains","arguments":{
            "input":{"source":"step-output","step_id":"extract","pointer":"/value"},
            "search":{"source":"literal","value":"PASS"}}},
        {"type":"assert","id":"assert-pass","operator":"equal","message":"expected PASS",
            "left":{"source":"step-output","step_id":"contains","pointer":"/value"},
            "right":{"source":"literal","value":true}},
        {"type":"set-variable","id":"set-hex","variable":"rx",
            "value":{"source":"literal","value":"AA010CE400FF"}},
        {"type":"byte-process","id":"decode","operation":{"kind":"hex-to-number",
            "byte_order":"msb-first","number_format":"unsigned"},"arguments":{
            "input":{"source":"variable","variable":"rx"},
            "start_index":{"source":"literal","value":2},
            "byte_count":{"source":"literal","value":2}}},
        {"type":"set-variable","id":"set-voltage","variable":"voltage","value":{
            "source":"expression","operator":"divide",
            "left":{"source":"step-output","step_id":"decode","pointer":"/value"},
            "right":{"source":"literal","value":1000}}},
        {"type":"output","id":"out-voltage","page":"Results","name":"Voltage",
            "value":{"source":"variable","variable":"voltage"}},
        {"type":"byte-process","id":"invalid-text","operation":{"kind":"hex-to-text"},"arguments":{
            "input":{"source":"literal","value":"FF"}}},
        {"type":"set-variable","id":"set-null","variable":"missing",
            "value":{"source":"literal","value":null}},
        {"type":"if","id":"if-null","operator":"equal",
            "left":{"source":"step-output","step_id":"invalid-text","pointer":"/value"},
            "right":{"source":"variable","variable":"missing"},
            "then_steps":[{"type":"assert","id":"null-assert","operator":"not-equal","message":"",
                "left":{"source":"variable","variable":"missing"},
                "right":{"source":"literal","value":"null"}}],"else_steps":[]},
        {"type":"for","id":"loop-bytes","variable":"i","range":{"start":"0","stop":"2","step":"1"},
            "steps":[
                {"type":"byte-process","id":"pick","operation":{"kind":"get-byte"},"arguments":{
                    "input":{"source":"variable","variable":"rx"},
                    "byte_index":{"source":"variable","variable":"i"}}},
                {"type":"output","id":"out-byte","page":"Bytes","name":"Byte",
                    "value":{"source":"step-output","step_id":"pick","pointer":"/value"}}
            ]}
    ]))
    .unwrap();
    let restored = Template::from_json_str(&template.to_json_string().unwrap()).unwrap();
    assert_eq!(restored, template);
    let run = orchestrator_tool::executor::execute_workflow(
        &restored,
        &HashMap::new(),
        orchestrator_tool::run::ExecutionMode::Simulate,
        Duration::from_secs(1),
    )
    .unwrap();
    assert!(
        run.step_executions()
            .iter()
            .all(|result| matches!(result.outcome(), StepOutcome::Succeeded { .. }))
    );
    for (id, expected) in [
        ("extract", json!({"value":"PASS"})),
        ("contains", json!({"value":true})),
        ("decode", json!({"value":3300})),
        ("invalid-text", json!({"value":null})),
        ("out-voltage", json!(3.3)),
    ] {
        let result = run
            .step_executions()
            .iter()
            .find(|result| result.step_id().as_str() == id)
            .unwrap();
        assert_eq!(
            result.outcome(),
            &StepOutcome::Succeeded { output: expected }
        );
    }
    assert!(
        run.step_executions()
            .iter()
            .any(|result| result.step_id().as_str() == "null-assert")
    );
    let bytes: Vec<_> = run
        .step_executions()
        .iter()
        .filter(|result| result.step_id().as_str() == "out-byte")
        .map(|result| result.outcome().clone())
        .collect();
    assert_eq!(
        bytes,
        [170, 1, 12].map(|byte| StepOutcome::Succeeded {
            output: json!(byte)
        })
    );
}

#[test]
fn process_template_rejects_invalid_parameters_and_unavailable_sources() {
    let step = json!({"type":"byte-process","id":"pick","operation":{"kind":"get-byte"},"arguments":{
        "input":{"source":"literal","value":"AA"},
        "byte_index":{"source":"literal","value":0}
    }});
    for arguments in [
        json!({"input":{"source":"literal","value":"AA"}}),
        json!({"input":{"source":"literal","value":"AA"},
            "byte_index":{"source":"literal","value":0},"extra":{"source":"literal","value":1}}),
        json!({"input":{"source":"literal","value":"AA"},"byte_index":{"source":"variable","variable":"missing"}}),
        json!({"input":{"source":"literal","value":"AA"},
            "byte_index":{"source":"step-output","step_id":"later","pointer":"/value"}}),
        json!({"input":{"source":"literal","value":"AA"},"byte_index":{"source":"elapsed-time"}}),
    ] {
        let mut invalid = step.clone();
        invalid["arguments"] = arguments;
        assert!(process_template(json!([invalid])).is_err());
    }
}

#[test]
fn invalid_process_data_fails_without_publishing_a_successful_result() {
    let template = process_template(json!([
        {"type":"byte-process","id":"bad-hex","operation":{"kind":"byte-length"},
            "arguments":{"input":{"source":"literal","value":"A"}}},
        {"type":"output","id":"out","page":"Results","name":"Value",
            "value":{"source":"step-output","step_id":"bad-hex","pointer":"/value"}}
    ]))
    .unwrap();
    let run = orchestrator_tool::executor::execute_workflow(
        &template,
        &HashMap::new(),
        orchestrator_tool::run::ExecutionMode::Simulate,
        Duration::from_secs(1),
    )
    .unwrap();
    assert!(matches!(
        run.step_executions()[0].outcome(),
        StepOutcome::Failed { .. }
    ));
    assert!(run.result_rows().is_empty());
    assert!(!run.step_executions().iter().any(|result| {
        result.step_id().as_str() == "out"
            && matches!(result.outcome(), StepOutcome::Succeeded { .. })
    }));
}

#[test]
fn array_process_preserves_values_and_resolves_dynamic_indices() {
    let template = process_template(json!([
        {"type":"set-variable","id":"source","variable":"array","value":{"source":"literal","value":[null,{"rx_hex":"0102"},[1,2]]}},
        {"type":"array-process","id":"length","operation":"length","arguments":{"input":{"source":"variable","variable":"array"}}},
        {"type":"set-variable","id":"index","variable":"i","value":{"source":"literal","value":1}},
        {"type":"array-process","id":"item","operation":"get-item","arguments":{"input":{"source":"variable","variable":"array"},"index":{"source":"variable","variable":"i"}}},
        {"type":"byte-process","id":"byte","operation":{"kind":"get-byte"},"arguments":{"input":{"source":"step-output","step_id":"item","pointer":"/value/rx_hex"},"byte_index":{"source":"literal","value":1}}},
        {"type":"array-process","id":"null-item","operation":"get-item","arguments":{"input":{"source":"variable","variable":"array"},"index":{"source":"literal","value":0}}},
        {"type":"array-process","id":"nested","operation":"get-item","arguments":{"input":{"source":"variable","variable":"array"},"index":{"source":"step-output","step_id":"byte","pointer":"/value"}}},
        {"type":"array-process","id":"nested-length","operation":"length","arguments":{"input":{"source":"step-output","step_id":"nested","pointer":"/value"}}},
        {"type":"array-process","id":"unchanged","operation":"length","arguments":{"input":{"source":"variable","variable":"array"}}}
    ])).unwrap();
    let restored = Template::from_json_str(&template.to_json_string().unwrap()).unwrap();
    assert_eq!(restored, template);
    let run = orchestrator_tool::executor::execute_workflow(
        &restored,
        &HashMap::new(),
        orchestrator_tool::run::ExecutionMode::Simulate,
        Duration::from_secs(1),
    )
    .unwrap();
    for (id, expected) in [
        ("length", json!({"value":3})),
        ("item", json!({"value":{"rx_hex":"0102"}})),
        ("byte", json!({"value":2})),
        ("null-item", json!({"value":null})),
        ("nested", json!({"value":[1,2]})),
        ("nested-length", json!({"value":2})),
        ("unchanged", json!({"value":3})),
    ] {
        let step = run
            .step_executions()
            .iter()
            .find(|result| result.step_id().as_str() == id)
            .unwrap();
        assert_eq!(step.outcome(), &StepOutcome::Succeeded { output: expected });
    }
    assert!(
        process_template(
            json!([{"type":"array-process","id":"bad","operation":"length",
        "arguments":{"input":{"source":"literal","value":[]}}}])
        )
        .is_err()
    );
}
