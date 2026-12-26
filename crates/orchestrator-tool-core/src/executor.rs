use std::{
    collections::{BTreeMap, HashMap},
    error::Error,
    fmt,
    path::Path,
    thread,
    time::Duration,
};

use rust_decimal::Decimal;
use serde_json::Value;

use crate::{
    adapters::electronicload::ForegroundLoad,
    adapters::wavegen::ForegroundWavegen,
    data_context::DataContext,
    run::ExecutionMode,
    template::Template,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    worker::WorkerSession,
    workflow::{
        ForIteration, InputValue, MAX_MESSAGE_CHARS, MESSAGE_TRUNCATION_MARKER, MessageFieldKind,
        MessageRecord, MessageTarget, ResultRow, Step, StepExecution, StepId, StepKind,
        StepOutcome, StepResult, WhileIteration, WorkflowOutput, WorkflowRunEvent,
        WorkflowRunResult, WorkflowRunSummary,
    },
};

/// Errors that prevent a workflow from starting execution.
#[derive(Debug)]
pub enum WorkflowExecutionError {
    EmptyWorkflow,
}

impl fmt::Display for WorkflowExecutionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyWorkflow => write!(formatter, "workflow is empty"),
        }
    }
}

impl Error for WorkflowExecutionError {}

/// Executes root steps and loop bodies sequentially with fail-fast semantics.
///
/// `sessions` must contain already-started `WorkerSession` references for
/// referenced Powers, Meters, Scopes and Serial instances. The executor does not start or shut down workers.
pub fn execute_workflow(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
) -> Result<WorkflowRunResult, WorkflowExecutionError> {
    execute_workflow_with_events(template, sessions, execution_mode, action_timeout, |_| {})
}

/// Observes completed executions and committed rows synchronously.
/// Observer panics that unwind are ignored so execution and safety cleanup can continue.
pub fn execute_workflow_with_events(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    on_event: impl FnMut(WorkflowRunEvent),
) -> Result<WorkflowRunResult, WorkflowExecutionError> {
    execute_workflow_with_loop_stop(
        template,
        sessions,
        execution_mode,
        action_timeout,
        on_event,
        |_| false,
    )
}

/// Checks active loop targets at each successful innermost iteration commit point.
pub fn execute_workflow_with_loop_stop(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    mut on_event: impl FnMut(WorkflowRunEvent),
    mut should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunResult, WorkflowExecutionError> {
    let execution = execute_workflow_internal(
        template,
        sessions,
        execution_mode,
        action_timeout,
        &mut on_event,
        &mut should_stop_after_iteration,
        true,
        None,
        crate::run_failure::RunFailure::default(),
        None,
        crate::run::WorkflowStop::default(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    )?;
    Ok(WorkflowRunResult::new(
        execution.executions.expect("retained executions"),
        execution.rows.expect("retained rows"),
    ))
}

/// Executes a workflow without retaining completed executions or committed rows.
///
/// Full runtime values remain available through `DataContext` while the workflow runs. Callers
/// that select this path own any durable result storage through `on_event`.
pub fn execute_workflow_streaming_with_loop_stop(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    on_event: impl FnMut(WorkflowRunEvent),
    should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunSummary, WorkflowExecutionError> {
    execute_workflow_streaming_with_loop_stop_and_scopes_output(
        template,
        sessions,
        execution_mode,
        action_timeout,
        None,
        on_event,
        should_stop_after_iteration,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn execute_workflow_streaming_with_loop_stop_and_scopes_output(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    scopes_output_folder: Option<&Path>,
    mut on_event: impl FnMut(WorkflowRunEvent),
    mut should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunSummary, WorkflowExecutionError> {
    let execution = execute_workflow_internal(
        template,
        sessions,
        execution_mode,
        action_timeout,
        &mut on_event,
        &mut should_stop_after_iteration,
        false,
        scopes_output_folder,
        crate::run_failure::RunFailure::default(),
        None,
        crate::run::WorkflowStop::default(),
        &mut HashMap::new(),
        &mut HashMap::new(),
    )?;
    Ok(WorkflowRunSummary::with_stop(
        execution.failure,
        execution.stopped,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_workflow_internal(
    template: &Template,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    on_event: &mut dyn FnMut(WorkflowRunEvent),
    should_stop_after_iteration: &mut dyn FnMut(&StepId) -> bool,
    retain_results: bool,
    scopes_output_folder: Option<&Path>,
    failure_signal: crate::run_failure::RunFailure,
    background: Option<&mut crate::background::BackgroundManager>,
    workflow_stop: crate::run::WorkflowStop,
    loads: &mut HashMap<ToolInstanceId, ForegroundLoad>,
    waves: &mut HashMap<ToolInstanceId, ForegroundWavegen>,
) -> Result<ExecutionResult, WorkflowExecutionError> {
    let workflow = template.workflow();
    if workflow.steps().is_empty() {
        return Err(WorkflowExecutionError::EmptyWorkflow);
    }

    let mut execution = Execution {
        template,
        sessions,
        execution_mode,
        action_timeout,
        scopes_output_folder,
        on_event,
        should_stop: should_stop_after_iteration,
        command_bindings: HashMap::new(),
        data: DataContext::new(),
        executions: retain_results.then(Vec::new),
        rows: retain_results.then(Vec::new),
        failure: None,
        reported_failure: None,
        failure_signal,
        background,
        workflow_stop,
        loads,
        waves,
    };
    let stopped = matches!(
        execution.scope(workflow.steps(), &[], None),
        Ok(ControlFlow::WorkflowStopped)
    );
    execution.release_commands(workflow.steps());
    Ok(ExecutionResult {
        executions: execution.executions,
        rows: execution.rows,
        failure: execution.failure,
        reported_failure: execution.reported_failure,
        stopped,
    })
}

pub(crate) struct ExecutionResult {
    pub executions: Option<Vec<StepExecution>>,
    pub rows: Option<Vec<ResultRow>>,
    pub failure: Option<String>,
    pub reported_failure: Option<String>,
    pub stopped: bool,
}

#[derive(Clone)]
enum Iteration {
    For(ForIteration),
    While(WhileIteration),
}

struct Execution<'a> {
    template: &'a Template,
    sessions: &'a HashMap<ToolInstanceId, &'a WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    scopes_output_folder: Option<&'a Path>,
    on_event: &'a mut dyn FnMut(WorkflowRunEvent),
    should_stop: &'a mut dyn FnMut(&StepId) -> bool,
    command_bindings: HashMap<String, u64>,
    data: DataContext,
    executions: Option<Vec<StepExecution>>,
    rows: Option<Vec<ResultRow>>,
    failure: Option<String>,
    reported_failure: Option<String>,
    failure_signal: crate::run_failure::RunFailure,
    background: Option<&'a mut crate::background::BackgroundManager>,
    workflow_stop: crate::run::WorkflowStop,
    loads: &'a mut HashMap<ToolInstanceId, ForegroundLoad>,
    waves: &'a mut HashMap<ToolInstanceId, ForegroundWavegen>,
}

enum ControlFlow {
    Continue,
    LoopStop(StepId),
    WorkflowStopped,
}

impl Execution<'_> {
    fn release_commands(&mut self, steps: &[Step]) {
        for step in steps {
            if let Some(id) = self.command_bindings.remove(step.id().as_str())
                && let Some(manager) = &self.background
            {
                manager.interaction.release_interest(id);
            }
            match step.kind() {
                StepKind::For { body, .. } | StepKind::While { body, .. } => {
                    self.release_commands(body)
                }
                StepKind::If {
                    then_steps,
                    else_steps,
                    ..
                } => {
                    self.release_commands(then_steps);
                    self.release_commands(else_steps);
                }
                _ => {}
            }
        }
    }

    // Loop stops unwind to their owner; workflow stops always unwind to the root.
    fn scope(
        &mut self,
        steps: &[Step],
        path: &[StepId],
        iteration: Option<&Iteration>,
    ) -> Result<ControlFlow, String> {
        let mut staged = Vec::<(String, Vec<WorkflowOutput>)>::new();
        let flow = self.run_steps(steps, path, iteration, &mut staged)?;
        if !matches!(flow, ControlFlow::Continue) {
            return Ok(flow);
        }
        // No synthetic rows for zero-iteration pages. Retain the existing no-Output root row.
        if path.is_empty() && self.template.workflow().output_pages().is_empty() {
            staged.push(("Results".to_owned(), Vec::new()));
        }
        for (page, outputs) in staged {
            // Every committed row has the declared Page columns, even when an
            // unselected If branch did not produce its Output.
            let outputs = if let Some(declared) = self
                .template
                .workflow()
                .output_pages()
                .iter()
                .find(|definition| definition.name() == page)
            {
                declared
                    .headers()
                    .iter()
                    .map(|name| {
                        outputs
                            .iter()
                            .find(|output| output.name() == name)
                            .cloned()
                            .unwrap_or_else(|| WorkflowOutput::new(name.clone(), Value::Null))
                    })
                    .collect()
            } else if outputs.is_empty() && self.template.workflow().output_pages().is_empty() {
                outputs
            } else {
                return Err(format!("Unknown Output Page {page:?}"));
            };
            let row = match iteration {
                Some(Iteration::For(i)) => ResultRow::new(outputs, Some(i.clone())),
                Some(Iteration::While(i)) => ResultRow::in_while(outputs, i.clone()),
                None => ResultRow::new(outputs, None),
            }
            .with_page(page.clone());
            if let Some(rows) = &mut self.rows {
                rows.push(row.clone());
            }
            notify_progress(self.on_event, WorkflowRunEvent::ResultRowCommitted(row));
            if let Err(message) = self.failure_signal.check() {
                self.failure.get_or_insert(message.clone());
                return Err(message);
            }
        }
        // Only a fully successful scope reaches its safe point. Ancestors are checked here,
        // so stopping one never requires finishing remaining descendant iterations.
        for id in path {
            if !self.workflow_stop.is_requested() && (self.should_stop)(id) {
                return Ok(ControlFlow::LoopStop(id.clone()));
            }
        }
        Ok(ControlFlow::Continue)
    }

    // Runs ordered steps without committing a new row scope. If branches use
    // their caller's staged row; loops still commit their own iteration rows.
    fn run_steps(
        &mut self,
        steps: &[Step],
        path: &[StepId],
        iteration: Option<&Iteration>,
        staged: &mut Vec<(String, Vec<WorkflowOutput>)>,
    ) -> Result<ControlFlow, String> {
        for step in steps {
            if self.failure_signal.check().is_ok() && self.workflow_stop.is_requested() {
                return Ok(ControlFlow::WorkflowStopped);
            }
            let mut observed_failure = None;
            let mut files = Vec::new();
            let (outcome, unwind) = if let Err(message) = self.failure_signal.check() {
                observed_failure = Some(message.clone());
                (StepOutcome::Failed { message }, ControlFlow::Continue)
            } else {
                match step.kind() {
                    StepKind::Interaction {
                        background_id,
                        operation,
                        timeout_ms,
                    } => {
                        use crate::interaction::InteractionOperation;
                        let deadline = std::time::Instant::now()
                            + timeout_ms
                                .map(Duration::from_millis)
                                .unwrap_or(self.action_timeout);
                        let interest = command_result_referenced(
                            self.template.workflow().steps(),
                            step.id().as_str(),
                        );
                        let result = self
                            .background
                            .as_mut()
                            .ok_or("BG Interaction requires the Run controller".to_owned())
                            .and_then(|manager| {
                                if let InteractionOperation::Command {
                                    command,
                                    arguments,
                                    bindings,
                                    wait_for_completion,
                                } = operation
                                {
                                    let native_arguments = if *command
                                        == crate::interaction::BackgroundCommand::SoftwareTrigger
                                    {
                                        Value::Null
                                    } else {
                                        let config = self
                                            .template
                                            .backgrounds()
                                            .iter()
                                            .find(|b| &b.id == background_id)
                                            .unwrap();
                                        let bindings =
                                            bindings.as_ref().cloned().unwrap_or_default();
                                        let mut arguments = resolve_tool_arguments(
                                            arguments.as_ref().unwrap(),
                                            &bindings,
                                            &self.data,
                                        )?;
                                        truncate_dynamic_integer_argument(
                                            &mut arguments,
                                            &bindings,
                                            self.template,
                                            &config.tool_instance_id,
                                            &crate::workflow::ActionId::new(command.native_name())
                                                .unwrap(),
                                        )?;
                                        crate::adapters::serial::worker_arguments(
                                            command.native_name(),
                                            &arguments,
                                        )?
                                    };
                                    let id = manager.dispatch(
                                        background_id,
                                        *command,
                                        native_arguments,
                                        interest,
                                        *wait_for_completion,
                                        deadline,
                                    )?;
                                    self.command_bindings.insert(step.id().to_string(), id);
                                    Ok(Value::Null)
                                } else if let InteractionOperation::GetBufferData {
                                    read_mode,
                                    selection,
                                } = operation
                                {
                                    use crate::interaction::BufferSelection;
                                    let count = match selection {
                                        BufferSelection::All {} => None,
                                        BufferSelection::Count { count } => {
                                            Some(crate::interaction::buffer_count(
                                                &self
                                                    .data
                                                    .resolve_expression_operand(count)
                                                    .map_err(|e| e.to_string())?,
                                            )?)
                                        }
                                    };
                                    manager.get_buffer_data(background_id, *read_mode, count)
                                } else if matches!(
                                    operation,
                                    InteractionOperation::GetBufferStatus {}
                                ) {
                                    manager.get_buffer_status(background_id)
                                } else {
                                    let id = match operation {
                                        InteractionOperation::GetCommandResult { source_step } => {
                                            self.command_bindings.get(source_step).copied()
                                        }
                                        _ => None,
                                    };
                                    manager.get_data(background_id, operation, id, deadline)
                                }
                            });
                        match result {
                            Ok(output) => {
                                (StepOutcome::Succeeded { output }, ControlFlow::Continue)
                            }
                            Err(_)
                                if self.workflow_stop.is_requested()
                                    && self.failure_signal.check().is_ok() =>
                            {
                                (StepOutcome::Cancelled, ControlFlow::WorkflowStopped)
                            }
                            Err(message) => {
                                // Interaction can surface the same fatal record returned by
                                // the active dispatcher or shared failure signal.
                                let admission_timeout =
                                    matches!(operation, InteractionOperation::Command { .. })
                                        && message
                                            == format!(
                                                "{background_id}: Dispatch Outcome Unknown: {}",
                                                crate::background::COMMAND_ADMISSION_TIMEOUT
                                            );
                                let (message, evidence) = if admission_timeout
                                    || self.failure_signal.check().as_ref().err() == Some(&message)
                                {
                                    (message.clone(), Some(message))
                                } else {
                                    self.failure_signal
                                        .background_step_error(background_id, message)
                                };
                                observed_failure = evidence;
                                (StepOutcome::Failed { message }, ControlFlow::Continue)
                            }
                        }
                    }
                    StepKind::Background {
                        background_id,
                        action,
                        capture,
                    } => {
                        let result = self
                            .background
                            .as_mut()
                            .ok_or_else(|| {
                                (
                                    "Background actions require the Run controller".to_owned(),
                                    None,
                                )
                            })
                            .and_then(|manager| {
                                manager.action_with_evidence(background_id, *action, *capture)
                            });
                        (
                            match result {
                                Ok(()) => StepOutcome::Succeeded {
                                    output: Value::Null,
                                },
                                Err((message, evidence)) => {
                                    observed_failure = evidence;
                                    StepOutcome::Failed { message }
                                }
                            },
                            ControlFlow::Continue,
                        )
                    }
                    StepKind::Wait { duration_ms } => {
                        let deadline =
                            std::time::Instant::now() + Duration::from_millis(*duration_ms);
                        loop {
                            if let Err(error) = self.failure_signal.check() {
                                observed_failure = Some(error.clone());
                                break (
                                    StepOutcome::Failed { message: error },
                                    ControlFlow::Continue,
                                );
                            }
                            let remaining =
                                deadline.saturating_duration_since(std::time::Instant::now());
                            if remaining.is_zero() {
                                break (
                                    StepOutcome::Succeeded {
                                        output: Value::Null,
                                    },
                                    ControlFlow::Continue,
                                );
                            }
                            if self.workflow_stop.is_requested() {
                                break (StepOutcome::Cancelled, ControlFlow::WorkflowStopped);
                            }
                            thread::sleep(remaining.min(Duration::from_millis(10)));
                        }
                    }
                    StepKind::If {
                        condition,
                        then_steps,
                        else_steps,
                    } => {
                        let result = self
                            .data
                            .resolve(&InputValue::Expression(condition.clone()))
                            .map_err(|error| error.to_string())
                            .and_then(|value| match value {
                                Value::Bool(true) => {
                                    self.run_branch(then_steps, path, iteration, staged)
                                }
                                Value::Bool(false) => {
                                    self.run_branch(else_steps, path, iteration, staged)
                                }
                                _ => Err("If condition must resolve to a boolean".to_owned()),
                            });
                        match result {
                            Ok(flow) => (
                                if matches!(&flow, ControlFlow::WorkflowStopped) {
                                    StepOutcome::Cancelled
                                } else {
                                    StepOutcome::Succeeded {
                                        output: Value::Null,
                                    }
                                },
                                flow,
                            ),
                            Err(message) => {
                                (StepOutcome::Failed { message }, ControlFlow::Continue)
                            }
                        }
                    }
                    StepKind::For { .. } | StepKind::While { .. } => {
                        match self.run_loop(step, path) {
                            Ok(target) => (
                                if matches!(target, ControlFlow::WorkflowStopped) {
                                    StepOutcome::Cancelled
                                } else {
                                    StepOutcome::Succeeded {
                                        output: Value::Null,
                                    }
                                },
                                target,
                            ),
                            Err(message) => {
                                (StepOutcome::Failed { message }, ControlFlow::Continue)
                            }
                        }
                    }
                    _ => (
                        execute_non_loop_step(
                            step,
                            self.template,
                            &mut self.data,
                            self.sessions,
                            self.execution_mode,
                            self.action_timeout,
                            self.scopes_output_folder,
                            &mut files,
                            self.loads,
                            self.waves,
                        ),
                        ControlFlow::Continue,
                    ),
                }
            };
            if let StepOutcome::Succeeded { output } = &outcome {
                self.data.set_step_output(step.id().clone(), output.clone());
                // A Show Message record is emitted only after the step actually succeeded.
                if let (Some(target), Value::String(text)) = (show_message_target(step), output) {
                    notify_progress(
                        self.on_event,
                        WorkflowRunEvent::MessageEmitted(MessageRecord::new(target, text.clone())),
                    );
                }
                if let StepKind::Output { name, .. } = step.kind() {
                    let index = staged
                        .iter()
                        .position(|(page, _)| page == step.output_page())
                        .unwrap_or_else(|| {
                            staged.push((step.output_page().to_owned(), Vec::new()));
                            staged.len() - 1
                        });
                    staged[index]
                        .1
                        .push(WorkflowOutput::new(name.clone(), output.clone()));
                }
            }
            let failure = match &outcome {
                StepOutcome::Failed { message } => {
                    Some(format!("body step {} failed: {message}", step.id()))
                }
                _ => None,
            };
            // The raw message of a failed step, before adding its context,
            // identifies the RunFailure evidence it already displays.
            if self.failure.is_none() {
                self.reported_failure = observed_failure;
            }
            let result = StepResult::new(step.id().clone(), outcome);
            let mut completed = match iteration {
                Some(Iteration::For(i)) => StepExecution::new(result, Some(i.clone())),
                Some(Iteration::While(i)) => StepExecution::in_while(result, i.clone()),
                None => StepExecution::new(result, None),
            };
            completed.files = files;
            if let Some(executions) = &mut self.executions {
                executions.push(completed.clone());
            }
            notify_progress(self.on_event, WorkflowRunEvent::StepCompleted(completed));
            if let Some(message) = failure {
                if self.failure.is_none() {
                    self.failure = Some(message.clone());
                }
                return Err(message);
            }
            if !matches!(unwind, ControlFlow::Continue) {
                return Ok(unwind);
            }
        }
        Ok(ControlFlow::Continue)
    }

    fn run_branch(
        &mut self,
        steps: &[Step],
        path: &[StepId],
        iteration: Option<&Iteration>,
        staged: &mut Vec<(String, Vec<WorkflowOutput>)>,
    ) -> Result<ControlFlow, String> {
        let inherited = self.data.variable_scope();
        let result = self.run_steps(steps, path, iteration, staged);
        self.data.leave_variable_scope(&inherited);
        clear_branch_step_outputs(steps, &mut self.data);
        result
    }

    fn run_loop(&mut self, step: &Step, ancestors: &[StepId]) -> Result<ControlFlow, String> {
        let (body, variable) = match step.kind() {
            StepKind::For { body, variable, .. } => (body, Some(variable)),
            StepKind::While { body, .. } => (body, None),
            _ => unreachable!(),
        };
        let previous = variable.and_then(|variable| self.data.variable(variable).cloned());
        let mut path = ancestors.to_vec();
        path.push(step.id().clone());
        let result = (|| {
            let mut index = 0;
            loop {
                let occurrence = match step.kind() {
                    StepKind::For {
                        variable, range, ..
                    } => {
                        let Some(value) = range.value_at(index) else {
                            return Ok(ControlFlow::Continue);
                        };
                        self.data
                            .set_variable(variable.clone(), decimal_to_json_value(value)?);
                        Iteration::For(ForIteration::new(step.id().clone(), index))
                    }
                    StepKind::While { condition, .. } => {
                        match self
                            .data
                            .resolve(&InputValue::Expression(condition.clone()))
                            .map_err(|e| e.to_string())?
                        {
                            Value::Bool(false) => return Ok(ControlFlow::Continue),
                            Value::Bool(true) => {}
                            _ => return Err("While condition must resolve to a boolean".to_owned()),
                        }
                        Iteration::While(WhileIteration::new(step.id().clone(), index))
                    }
                    _ => unreachable!(),
                };
                self.failure_signal.check().inspect_err(|message| {
                    self.failure.get_or_insert(message.clone());
                })?;
                if self.workflow_stop.is_requested() {
                    return Ok(ControlFlow::WorkflowStopped);
                }
                if let StepKind::While {
                    max_iterations: Some(limit),
                    ..
                } = step.kind()
                    && index >= *limit
                {
                    return Err(
                        "While reached max_iterations while condition is still true".to_owned()
                    );
                }
                clear_body_step_outputs(body, &mut self.data);
                let inherited = self.data.variable_scope();
                let body_result = self.scope(body, &path, Some(&occurrence));
                self.release_commands(body);
                self.data.leave_variable_scope(&inherited);
                match body_result? {
                    ControlFlow::Continue => {}
                    ControlFlow::LoopStop(target) if target == *step.id() => {
                        return Ok(ControlFlow::Continue);
                    }
                    flow => return Ok(flow),
                }
                index += 1;
            }
        })();
        clear_body_step_outputs(body, &mut self.data);
        if let Some(variable) = variable {
            if let Some(value) = previous {
                self.data.set_variable(variable.clone(), value);
            } else {
                self.data.remove_variable(variable);
            }
        }
        result
    }
}

fn command_result_referenced(steps: &[Step], source: &str) -> bool {
    steps.iter().any(|step| match step.kind() {
        StepKind::Interaction {
            operation: crate::interaction::InteractionOperation::GetCommandResult { source_step },
            ..
        } => source_step == source,
        StepKind::For { body, .. } | StepKind::While { body, .. } => {
            command_result_referenced(body, source)
        }
        StepKind::If {
            then_steps,
            else_steps,
            ..
        } => {
            command_result_referenced(then_steps, source)
                || command_result_referenced(else_steps, source)
        }
        _ => false,
    })
}

pub(crate) fn notify_progress(
    on_event: &mut (impl FnMut(WorkflowRunEvent) + ?Sized),
    event: WorkflowRunEvent,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_event(event)));
}

// This is the sole boundary from exact range decimals to JSON runtime numbers.
fn decimal_to_json_value(value: Decimal) -> Result<Value, String> {
    value
        .to_string()
        .parse::<serde_json::Number>()
        .map(Value::Number)
        .map_err(|error| format!("cannot convert For value {value} to a JSON number: {error}"))
}

fn clear_body_step_outputs(body: &[Step], data_context: &mut DataContext) {
    for step in body {
        data_context.remove_step_output(step.id());
    }
}

fn clear_branch_step_outputs(steps: &[Step], data_context: &mut DataContext) {
    for step in steps {
        data_context.remove_step_output(step.id());
        if let StepKind::If {
            then_steps,
            else_steps,
            ..
        } = step.kind()
        {
            clear_branch_step_outputs(then_steps, data_context);
            clear_branch_step_outputs(else_steps, data_context);
        }
    }
}

fn execute_process(
    arguments: &BTreeMap<String, crate::workflow::ExpressionOperand>,
    data_context: &DataContext,
    process: impl FnOnce(&BTreeMap<String, Value>) -> Result<Value, String>,
) -> StepOutcome {
    let result = arguments
        .iter()
        .map(|(key, operand)| {
            data_context
                .resolve_expression_operand(operand)
                .map(|value| (key.clone(), value))
                .map_err(|error| error.to_string())
        })
        .collect::<Result<BTreeMap<_, _>, _>>()
        .and_then(|values| process(&values));
    match result {
        Ok(value) => StepOutcome::Succeeded {
            output: serde_json::json!({ "value": value }),
        },
        Err(message) => StepOutcome::Failed { message },
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_non_loop_step(
    step: &Step,
    template: &Template,
    data_context: &mut DataContext,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    scopes_output_folder: Option<&Path>,
    files: &mut Vec<std::path::PathBuf>,
    loads: &mut HashMap<ToolInstanceId, ForegroundLoad>,
    waves: &mut HashMap<ToolInstanceId, ForegroundWavegen>,
) -> StepOutcome {
    match step.kind() {
        StepKind::Assert { condition, message } => {
            match data_context.resolve(&InputValue::Expression(condition.clone())) {
                Ok(output) if output == Value::Bool(true) => StepOutcome::Succeeded { output },
                Ok(_) => StepOutcome::Failed {
                    message: if message.trim().is_empty() {
                        "Assertion failed.".to_owned()
                    } else {
                        message.clone()
                    },
                },
                Err(error) => StepOutcome::Failed {
                    message: error.to_string(),
                },
            }
        }
        StepKind::SetVariable { variable, value } => match data_context.resolve(value) {
            Ok(output) => {
                data_context.set_variable(variable.clone(), output.clone());
                StepOutcome::Succeeded { output }
            }
            Err(error) => StepOutcome::Failed {
                message: error.to_string(),
            },
        },
        StepKind::StringProcess {
            operation,
            arguments,
        } => execute_process(arguments, data_context, |values| operation.execute(values)),
        StepKind::ByteProcess {
            operation,
            arguments,
        } => execute_process(arguments, data_context, |values| operation.execute(values)),
        StepKind::ArrayProcess {
            operation,
            arguments,
        } => {
            let result = (|| {
                let input = data_context
                    .resolve_operand_ref(&arguments["input"])
                    .map_err(|e| e.to_string())?;
                let index = arguments
                    .get("index")
                    .map(|operand| data_context.resolve_operand_ref(operand))
                    .transpose()
                    .map_err(|e| e.to_string())?;
                operation.execute(input, index)
            })();
            match result {
                Ok(value) => StepOutcome::Succeeded {
                    output: serde_json::json!({ "value": value }),
                },
                Err(message) => StepOutcome::Failed { message },
            }
        }
        StepKind::Output { value, .. } => match data_context.resolve(value) {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(error) => StepOutcome::Failed {
                message: error.to_string(),
            },
        },
        StepKind::Wait { duration_ms } => {
            if *duration_ms > 0 {
                thread::sleep(Duration::from_millis(*duration_ms));
            }
            StepOutcome::Succeeded {
                output: Value::Null,
            }
        }
        StepKind::ToolAction {
            target,
            action,
            arguments,
            bindings,
        } => match resolve_tool_arguments(arguments, bindings, data_context).and_then(
            |mut arguments| {
                truncate_dynamic_integer_argument(
                    &mut arguments,
                    bindings,
                    template,
                    target,
                    action,
                )?;
                Ok(arguments)
            },
        ) {
            Ok(arguments) => dispatch_tool_action(
                template,
                target,
                action,
                &arguments,
                sessions,
                execution_mode,
                action_timeout,
                scopes_output_folder,
                files,
                loads,
                waves,
            ),
            Err(message) => StepOutcome::Failed { message },
        },
        StepKind::ShowMessage { fields, .. } => match compose_message(fields, data_context) {
            Ok(text) => StepOutcome::Succeeded {
                output: Value::String(text),
            },
            Err(message) => StepOutcome::Failed { message },
        },
        StepKind::If { .. }
        | StepKind::For { .. }
        | StepKind::While { .. }
        | StepKind::Background { .. }
        | StepKind::Interaction { .. } => {
            unreachable!("control steps execute through their respective handlers")
        }
    }
}

/// Concatenates Show Message fields in order, appending a newline after every
/// field flagged for one and always terminating the record with a single newline.
fn compose_message(
    fields: &[crate::workflow::MessageField],
    data_context: &DataContext,
) -> Result<String, String> {
    let last = fields.len().saturating_sub(1);
    let mut text = String::new();
    for (index, field) in fields.iter().enumerate() {
        match field.kind() {
            MessageFieldKind::Text(value) => text.push_str(value),
            MessageFieldKind::Output(reference) => {
                let value = data_context
                    .resolve(&InputValue::StepOutput(reference.clone()))
                    .map_err(|error| error.to_string())?;
                text.push_str(&scalar_message_text(&value, reference.step_id())?);
            }
        }
        // The last field always ends the record, so its own flag must not add a blank line.
        if index < last && field.newline() {
            text.push('\n');
        }
    }
    Ok(bound_message(text))
}

/// One message is bounded so a long scalar Output cannot grow the buffer without limit.
/// The bound counts Unicode characters, never splits one, and keeps the single trailing newline.
fn bound_message(mut text: String) -> String {
    // A field may already end with LF or CRLF. Keep its inner line breaks,
    // but ensure one (and only one) final newline for each independent record.
    while text.ends_with('\n') || text.ends_with('\r') {
        text.pop();
    }
    text.push('\n');
    if text.chars().count() <= MAX_MESSAGE_CHARS {
        return text;
    }
    // Reserve the marker plus the single trailing newline from the budget.
    let keep = MAX_MESSAGE_CHARS - MESSAGE_TRUNCATION_MARKER.chars().count() - 1;
    let mut bounded: String = text.chars().take(keep).collect();
    // Do not leave a cut-point line break directly before the marker.
    while bounded.ends_with('\n') || bounded.ends_with('\r') {
        bounded.pop();
    }
    bounded.push_str(MESSAGE_TRUNCATION_MARKER);
    bounded.push('\n');
    bounded
}

/// Show Message displays a single scalar value; structured values are reported explicitly.
fn scalar_message_text(value: &Value, step_id: &StepId) -> Result<String, String> {
    match value {
        Value::String(text) => Ok(text.clone()),
        Value::Number(number) => Ok(number.to_string()),
        Value::Bool(value) => Ok(value.to_string()),
        Value::Null => Ok("null".to_owned()),
        Value::Array(_) | Value::Object(_) => Err(format!(
            "show-message Output {step_id} resolved to a {}; only a single scalar value is supported",
            match value {
                Value::Array(_) => "batch",
                _ => "structured value",
            }
        )),
    }
}

/// Returns the target of a Show Message step, used to route its emitted record.
fn show_message_target(step: &Step) -> Option<MessageTarget> {
    match step.kind() {
        StepKind::ShowMessage { target, .. } => Some(*target),
        _ => None,
    }
}

fn resolve_tool_arguments(
    arguments: &Value,
    bindings: &BTreeMap<String, InputValue>,
    data_context: &DataContext,
) -> Result<Value, String> {
    let mut arguments = arguments.clone();
    if !bindings.is_empty() {
        let object = arguments
            .as_object_mut()
            .ok_or("tool action arguments must be a JSON object when bindings are present")?;
        for (key, input) in bindings {
            let value = data_context
                .resolve(input)
                .map_err(|error| error.to_string())?;
            object.insert(key.clone(), value);
        }
    }
    Ok(arguments)
}

/// Convert only dynamically bound Serial Hex Byte values. Fixed literals still
/// require integer validation before Run; the DataContext value stays unchanged.
fn truncate_dynamic_integer_argument(
    arguments: &mut Value,
    bindings: &BTreeMap<String, InputValue>,
    template: &Template,
    target: &ToolInstanceId,
    action: &crate::workflow::ActionId,
) -> Result<(), String> {
    if !bindings.contains_key("tx_value")
        || !matches!(action.as_str(), "send" | "query")
        || arguments.get("tx_format").and_then(Value::as_str) != Some("hex-byte")
        || !template
            .tool_instances()
            .iter()
            .any(|instance| &instance.id == target && instance.tool == ToolId::serial())
    {
        return Ok(());
    }
    let value = arguments
        .get_mut("tx_value")
        .ok_or("Serial Hex Byte missing dynamic tx_value")?;
    let original = value.clone();
    let number = original
        .as_f64()
        .ok_or_else(|| format!("Serial Hex Byte tx_value must be numeric, received {original}"))?;
    let truncated = number.trunc();
    const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
    if !truncated.is_finite() || truncated < 0.0 || truncated > MAX_SAFE_INTEGER {
        return Err(format!(
            "Serial Hex Byte tx_value {original} truncates to {truncated}, outside the non-negative safe integer range"
        ));
    }
    *value = Value::from(truncated as u64);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn dispatch_tool_action(
    template: &Template,
    target: &ToolInstanceId,
    action: &crate::workflow::ActionId,
    arguments: &Value,
    sessions: &HashMap<ToolInstanceId, &WorkerSession>,
    execution_mode: ExecutionMode,
    timeout: Duration,
    scopes_output_folder: Option<&Path>,
    files: &mut Vec<std::path::PathBuf>,
    loads: &mut HashMap<ToolInstanceId, ForegroundLoad>,
    waves: &mut HashMap<ToolInstanceId, ForegroundWavegen>,
) -> StepOutcome {
    let Some(instance) = template
        .tool_instances()
        .iter()
        .find(|instance| &instance.id == target)
    else {
        return StepOutcome::Failed {
            message: format!("unknown tool instance target {target}"),
        };
    };
    let tool = &instance.tool;
    let is_powers = tool == &ToolId::powers();
    let is_meters = tool == &ToolId::meters();

    let is_scopes = tool == &ToolId::scopes();
    let is_serial = tool == &ToolId::serial();
    let is_load = tool == &ToolId::electronicload();
    let is_wavegen = tool == &ToolId::wavegen();
    if !is_wavegen && !is_powers && !is_meters && !is_scopes && !is_serial && !is_load {
        return StepOutcome::Failed {
            message: format!("unsupported tool {tool}"),
        };
    }

    let Some(session) = sessions.get(target) else {
        return StepOutcome::Failed {
            message: format!("missing WorkerSession for instance {target}"),
        };
    };

    if is_wavegen {
        match waves
            .get_mut(target)
            .ok_or_else(|| "Wavegen requires managed Run setup and cleanup".to_owned())
            .and_then(|wave| wave.action(session, action.as_str(), arguments, timeout))
        {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(message) => StepOutcome::Failed { message },
        }
    } else if is_load {
        match loads
            .get_mut(target)
            .ok_or_else(|| "Electronic Load requires managed Run setup and cleanup".to_owned())
            .and_then(|load| load.action(session, action.as_str(), arguments, timeout))
        {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(message) => StepOutcome::Failed { message },
        }
    } else if is_powers {
        match crate::adapters::powers::run_action(
            session,
            action,
            arguments,
            execution_mode,
            timeout,
        ) {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(error) => StepOutcome::Failed {
                message: error.to_string(),
            },
        }
    } else if is_serial {
        match crate::adapters::serial::run_action(session, action, arguments, timeout) {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(message) => StepOutcome::Failed { message },
        }
    } else if is_scopes {
        match crate::adapters::scopes::run_action_with_files(
            session,
            action,
            arguments,
            scopes_output_folder,
            timeout,
            files,
        ) {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(message) => StepOutcome::Failed { message },
        }
    } else {
        match crate::adapters::meters::run_action_with_setup(
            session,
            action,
            arguments,
            instance.meters_setup().expect("Meters setup was validated"),
            timeout,
        ) {
            Ok(output) => StepOutcome::Succeeded { output },
            Err(error) => StepOutcome::Failed {
                message: error.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fatal_observer_failure_preserves_commit_and_stops_next_steps() {
        use crate::{
            run::{RunOptions, run_workflow_streaming_controlled},
            run_failure::RunFailure,
        };
        let template=crate::template::Template::from_json_str(&serde_json::json!({"name":"CSV failure", "tool_instances":[],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[{"type":"for","id":"loop","variable":"i","range":{"start":"1","stop":"3","step":"1"},
                "steps":[{"type":"output","id":"value","name":"value","page":"Results","value":{"source":"literal","value":1}}]},
                {"type":"wait","id":"after","duration_ms":0}]}}).to_string()).unwrap();
        let failure = RunFailure::default();
        let stop = crate::run::WorkflowStop::default();
        let mut events = Vec::new();
        let mut graceful_stop_called = false;
        let result = run_workflow_streaming_controlled(
            &template,
            crate::run::ExecutionMode::Simulate,
            &Default::default(),
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(1),
            None,
            RunOptions {
                failure: failure.clone(),
                workflow_stop: stop.clone(),
                ..Default::default()
            },
            |event| {
                if matches!(
                    event,
                    crate::workflow::WorkflowRunEvent::ResultRowCommitted(_)
                ) {
                    failure.fail("CSV disk unavailable");
                    stop.request();
                }
                events.push(event);
            },
            |_| {
                graceful_stop_called = true;
                false
            },
        );
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("CSV disk unavailable")
        );
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, crate::workflow::WorkflowRunEvent::ResultRowCommitted(_)))
                .count(),
            1
        );
        assert!(!events.iter().any(|e| matches!(e,crate::workflow::WorkflowRunEvent::StepCompleted(step) if step.step_id().as_str()=="after")));
        assert!(!graceful_stop_called);
    }
    use std::{collections::HashMap, time::Duration};

    use serde_json::json;

    use super::{
        WorkflowExecutionError, execute_workflow, execute_workflow_streaming_with_loop_stop,
        execute_workflow_with_events,
    };
    use crate::workflow::{
        Expression, ExpressionOperator, MAX_MESSAGE_CHARS, MESSAGE_TRUNCATION_MARKER,
    };

    #[test]
    fn workflow_stop_unwinds_nested_scopes_without_committing_partial_rows() {
        use crate::run::{RunOptions, WorkflowStop, run_workflow_streaming_controlled};
        let template = crate::template::Template::from_json_str(&json!({
            "name": "Nested stop", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                {"type":"output","id":"root-value","name":"root","page":"Root","value":{"source":"literal","value":9}},
                {"type":"for","id":"outer","variable":"i","range":{"start":"1","stop":"3","step":"1"},"steps":[
                    {"type":"while","id":"inner","max_iterations":3,
                     "left":{"source":"literal","value":1},"operator":"equal","right":{"source":"literal","value":1},"steps":[
                        {"type":"output","id":"value","name":"value","page":"Results","value":{"source":"literal","value":42}},
                        {"type":"show-message","id":"message","target":"message-1","fields":[{"kind":"text","text":"kept","newline":false}]},
                        {"type":"wait","id":"body-end","duration_ms":0}
                    ]},
                    {"type":"wait","id":"outer-after","duration_ms":0}
                ]},
                {"type":"wait","id":"root-after","duration_ms":0}
            ]}
        }).to_string()).unwrap();
        let stop = WorkflowStop::default();
        let mut events = Vec::new();
        let mut messages = 0;
        let summary = run_workflow_streaming_controlled(
            &template,
            ExecutionMode::Simulate,
            &Default::default(),
            Duration::from_secs(1),
            Duration::from_secs(1),
            Duration::from_secs(1),
            None,
            RunOptions {
                workflow_stop: stop.clone(),
                ..Default::default()
            },
            |event| {
                if matches!(event, WorkflowRunEvent::MessageEmitted(_)) {
                    messages += 1;
                    if messages == 2 {
                        stop.request();
                    }
                }
                events.push(event);
            },
            |_| stop.is_requested(),
        )
        .unwrap();
        assert!(summary.stopped());
        assert!(!summary.succeeded());
        assert!(summary.failure().is_none());
        assert_eq!(messages, 2);
        let rows = events
            .iter()
            .filter_map(|event| match event {
                WorkflowRunEvent::ResultRowCommitted(row) => Some(row),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].page(), "Results");
        let steps = events
            .iter()
            .filter_map(|event| match event {
                WorkflowRunEvent::StepCompleted(step) => Some(step),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(
            !steps
                .iter()
                .any(|s| matches!(s.step_id().as_str(), "outer-after" | "root-after"))
        );
        assert_eq!(
            steps
                .iter()
                .filter(|s| s.step_id().as_str() == "body-end")
                .count(),
            1
        );
        for id in ["inner", "outer"] {
            assert_eq!(
                steps
                    .iter()
                    .find(|s| s.step_id().as_str() == id)
                    .unwrap()
                    .outcome(),
                &StepOutcome::Cancelled
            );
        }
    }

    #[test]
    fn workflow_stop_handles_startup_wait_and_late_requests() {
        use crate::run::{RunOptions, WorkflowStop, run_workflow_streaming_controlled};
        for timing in [
            "before-start",
            "during-wait",
            "between-iterations",
            "after-complete",
        ] {
            let mut wire = json!({
                "name":"Stop boundaries","tool_instances":[],
                "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[
                    {"type":"wait","id":"first","duration_ms":0},
                    {"type":"wait","id":"wait","duration_ms":if timing == "during-wait" { 30_000 } else { 0 }},
                    {"type":"output","id":"value","name":"value","page":"Results","value":{"source":"literal","value":1}}
                ]}
            });
            if timing == "between-iterations" {
                wire["workflow"]["steps"] = json!([{
                    "type":"while","id":"loop","max_iterations":1,
                    "left":{"source":"literal","value":1},"operator":"equal","right":{"source":"literal","value":1},
                    "steps":wire["workflow"]["steps"].clone()
                }]);
            }
            let template = crate::template::Template::from_json_str(&wire.to_string()).unwrap();
            let stop = WorkflowStop::default();
            if timing == "before-start" {
                stop.request();
            }
            let mut events = Vec::new();
            let mut requester = None;
            let started = std::time::Instant::now();
            let summary = run_workflow_streaming_controlled(
                &template, ExecutionMode::Simulate, &Default::default(),
                Duration::from_secs(1), Duration::from_secs(1), Duration::from_secs(1), None,
                RunOptions { workflow_stop: stop.clone(), ..Default::default() },
                |event| {
                    if timing == "during-wait" && matches!(&event, WorkflowRunEvent::StepCompleted(s) if s.step_id().as_str() == "first") {
                        let stop = stop.clone();
                        requester = Some(std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_millis(50));
                            stop.request();
                        }));
                    }
                    if matches!(timing, "after-complete" | "between-iterations") && matches!(event, WorkflowRunEvent::ResultRowCommitted(_)) { stop.request(); }
                    events.push(event);
                }, |_| false,
            ).unwrap();
            if let Some(requester) = requester {
                requester.join().unwrap();
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            assert_eq!(summary.stopped(), timing != "after-complete");
            assert_eq!(summary.succeeded(), timing == "after-complete");
            match timing {
                "before-start" => assert!(events.is_empty()),
                "during-wait" => {
                    assert!(events.iter().any(|e| matches!(e, WorkflowRunEvent::StepCompleted(s) if s.step_id().as_str() == "wait" && s.outcome() == &StepOutcome::Cancelled)));
                    assert!(
                        !events
                            .iter()
                            .any(|e| matches!(e, WorkflowRunEvent::ResultRowCommitted(_)))
                    );
                }
                _ => assert!(
                    events
                        .iter()
                        .any(|e| matches!(e, WorkflowRunEvent::ResultRowCommitted(_)))
                ),
            }
            assert!(!WorkflowStop::default().is_requested());
        }
    }

    #[test]
    fn streaming_execution_emits_full_runtime_values_without_retaining_a_run_result() {
        let output = Step::new(
            StepId::new("output").unwrap(),
            StepKind::Output {
                name: "value".to_owned(),
                value: InputValue::Literal(json!([1, 2, 3])),
            },
        );
        let workflow = Workflow::new(vec![output]).unwrap();
        let mut events = Vec::new();
        let summary = execute_workflow_streaming_with_loop_stop(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| events.push(event),
            |_| false,
        )
        .unwrap();

        assert!(summary.succeeded());
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[0],
            WorkflowRunEvent::StepCompleted(execution)
                if execution.outcome() == &StepOutcome::Succeeded { output: json!([1, 2, 3]) }
        ));
        assert!(matches!(
            &events[1],
            WorkflowRunEvent::ResultRowCommitted(_)
        ));
    }
    use crate::{
        run::ExecutionMode,
        tool_instance::ToolInstanceId,
        workflow::{
            ActionId, ExpressionOperand, InputValue, MessageField, MessageTarget, NumericRange,
            Step, StepId, StepKind, StepOutcome, StepOutputReference, VariableId, Workflow,
            WorkflowRunEvent,
        },
    };

    fn decimal(value: &str) -> rust_decimal::Decimal {
        rust_decimal::Decimal::from_str_exact(value).unwrap()
    }

    fn graceful_stop_run(is_while: bool, fail_body: bool) {
        use std::cell::RefCell;
        let body = json!([
            { "type": "output", "id": "out", "name": "value", "page": "Results",
              "value": { "source": "literal", "value": 42 } },
            { "type": "assert", "id": "body-last",
              "left": { "source": "literal", "value": if fail_body { 2 } else { 0 } },
              "operator": "less-than", "right": { "source": "literal", "value": 1 },
              "message": "body failed" }
        ]);
        let loop_step = if is_while {
            json!({ "type": "while", "id": "loop", "max_iterations": 1,
                "left": { "source": "literal", "value": 1 }, "operator": "greater-than-or-equal",
                "right": { "source": "literal", "value": 1 }, "steps": body })
        } else {
            json!({ "type": "for", "id": "loop", "variable": "x",
                "range": { "start": "1", "stop": "3", "step": "1" }, "steps": body })
        };
        let template = crate::template::Template::from_json_str(
            &json!({
                "name": "Stop", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [loop_step,
                    { "type": "wait", "id": "root-later", "duration_ms": 0 },
                    { "type": "for", "id": "later-loop", "variable": "y",
                      "range": { "start": "1", "stop": "2", "step": "1" }, "steps": [
                        { "type": "wait", "id": "later-body", "duration_ms": 0 }
                      ] }
                ] }
            })
            .to_string(),
        )
        .unwrap();
        let target = RefCell::new(None);
        let events = RefCell::new(Vec::new());
        let run = super::execute_workflow_with_loop_stop(
            &template,
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(1),
            |event| {
                if matches!(&event, WorkflowRunEvent::StepCompleted(execution)
                    if execution.step_id().as_str() == "out")
                {
                    *target.borrow_mut() = Some("loop".to_owned());
                }
                events.borrow_mut().push(event);
            },
            |id| {
                if target.borrow().as_deref() != Some(id.as_str()) {
                    return false;
                }
                assert!(matches!(
                    events.borrow().last(),
                    Some(WorkflowRunEvent::ResultRowCommitted(_))
                ));
                target.borrow_mut().take();
                true
            },
        )
        .unwrap();
        let executions = run.step_executions();
        assert_eq!(executions[0].step_id().as_str(), "out");
        assert_eq!(executions[1].step_id().as_str(), "body-last");
        assert_eq!(executions[2].step_id().as_str(), "loop");
        if fail_body {
            assert_eq!(executions.len(), 3);
            assert!(run.result_rows().is_empty());
            assert!(matches!(
                executions[2].outcome(),
                StepOutcome::Failed { .. }
            ));
            assert_eq!(target.borrow().as_deref(), Some("loop"));
        } else {
            assert_eq!(run.result_rows().len(), 1);
            assert!(
                executions
                    .iter()
                    .all(|execution| matches!(execution.outcome(), StepOutcome::Succeeded { .. }))
            );
            assert_eq!(executions[3].step_id().as_str(), "root-later");
            assert_eq!(
                executions
                    .iter()
                    .filter(|execution| execution.step_id().as_str() == "later-body")
                    .count(),
                2
            );
            assert!(target.borrow().is_none());
        }
    }

    #[test]
    fn for_graceful_stop_commits_iteration_and_continues_root_steps() {
        graceful_stop_run(false, false);
    }

    #[test]
    fn while_graceful_stop_at_limit_commits_iteration_and_continues_root_steps() {
        graceful_stop_run(true, false);
    }

    #[test]
    fn graceful_stop_does_not_hide_body_failure_or_commit_partial_row() {
        graceful_stop_run(false, true);
        graceful_stop_run(true, true);
    }

    #[test]
    fn successful_flat_run_commits_one_ordered_root_row() {
        let variable = VariableId::new("x").unwrap();
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("set-x").unwrap(),
                StepKind::SetVariable {
                    variable: variable.clone(),
                    value: InputValue::Literal(json!(5)),
                },
            ),
            Step::new(
                StepId::new("out-a").unwrap(),
                StepKind::Output {
                    name: "A".to_owned(),
                    value: InputValue::Variable(variable),
                },
            ),
            Step::new(
                StepId::new("out-b").unwrap(),
                StepKind::Output {
                    name: "B".to_owned(),
                    value: InputValue::Literal(json!(true)),
                },
            ),
        ])
        .unwrap();
        let mut events = Vec::new();
        let run = execute_workflow_with_events(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| events.push(event),
        )
        .unwrap();
        assert_eq!(run.step_executions().len(), 3);
        assert!(
            run.step_executions()
                .iter()
                .all(|execution| execution.for_iteration().is_none())
        );
        assert_eq!(run.result_rows().len(), 1);
        let row = &run.result_rows()[0];
        assert!(row.for_iteration().is_none());
        assert_eq!(
            row.outputs()
                .iter()
                .map(|output| (output.name(), output.value()))
                .collect::<Vec<_>>(),
            vec![("A", &json!(5)), ("B", &json!(true))]
        );
        let expected = run
            .step_executions()
            .iter()
            .cloned()
            .map(WorkflowRunEvent::StepCompleted)
            .chain(
                run.result_rows()
                    .iter()
                    .cloned()
                    .map(WorkflowRunEvent::ResultRowCommitted),
            )
            .collect::<Vec<_>>();
        assert_eq!(events, expected);
    }

    #[test]
    fn for_executes_all_iterations_with_stable_ids_and_completion_order() {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("sweep").unwrap(),
                StepKind::For {
                    variable: VariableId::new("x").unwrap(),
                    range: crate::workflow::NumericRange::new(1.into(), 3.into(), 1.into())
                        .unwrap(),
                    body: vec![Step::new(
                        StepId::new("body").unwrap(),
                        StepKind::Wait { duration_ms: 0 },
                    )],
                },
            ),
            Step::new(
                StepId::new("later").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            ),
        ])
        .unwrap();
        let mut events = Vec::new();
        let run = execute_workflow_with_events(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| events.push(event),
        )
        .unwrap();
        let executions = run.step_executions();
        assert_eq!(executions.len(), 5);
        for (index, execution) in executions[..3].iter().enumerate() {
            assert_eq!(execution.step_id().as_str(), "body");
            let occurrence = execution.for_iteration().unwrap();
            assert_eq!(occurrence.for_step_id().as_str(), "sweep");
            assert_eq!(occurrence.iteration_index(), index);
            assert_eq!(
                execution.outcome(),
                &StepOutcome::Succeeded {
                    output: json!(null)
                }
            );
        }
        assert_eq!(executions[3].step_id().as_str(), "sweep");
        assert!(executions[3].for_iteration().is_none());
        assert_eq!(
            executions[3].outcome(),
            &StepOutcome::Succeeded {
                output: json!(null)
            }
        );
        assert_eq!(executions[4].step_id().as_str(), "later");
        assert!(executions[4].for_iteration().is_none());
        assert_eq!(run.result_rows().len(), 1);
        assert!(run.result_rows()[0].outputs().is_empty());
        assert!(run.result_rows()[0].for_iteration().is_none());
        let expected = run
            .step_executions()
            .iter()
            .cloned()
            .map(WorkflowRunEvent::StepCompleted)
            .chain(
                run.result_rows()
                    .iter()
                    .cloned()
                    .map(WorkflowRunEvent::ResultRowCommitted),
            )
            .collect::<Vec<_>>();
        assert_eq!(events, expected);
    }

    #[test]
    fn for_restores_loop_variable_and_preserves_run_wide_mutations_in_root_row() {
        let template = crate::template::Template::from_json_str(&json!({
            "name": "For scope", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                { "type": "set-variable", "id": "set-x", "variable": "x",
                  "value": { "source": "literal", "value": 99 } },
                { "type": "set-variable", "id": "set-count", "variable": "count",
                  "value": { "source": "literal", "value": 0 } },
                { "type": "for", "id": "sweep", "variable": "x",
                  "range": { "start": "1", "stop": "3", "step": "1" }, "steps": [
                    { "type": "set-variable", "id": "increment", "variable": "count",
                      "value": { "source": "expression",
                        "left": { "source": "variable", "variable": "count" },
                        "operator": "add", "right": { "source": "literal", "value": 1 } } },
                    { "type": "assert", "id": "check-count",
                        "left": { "source": "variable", "variable": "count" },
                        "operator": "greater-than-or-equal",
                        "right": { "source": "variable", "variable": "x" }, "message": "Count must persist." }
                  ] },
                { "type": "output", "id": "out-x", "name": "x", "page": "Results",
                  "value": { "source": "variable", "variable": "x" } },
                { "type": "output", "id": "out-count", "name": "count", "page": "Results",
                  "value": { "source": "variable", "variable": "count" } },
                { "type": "set-variable", "id": "read-for", "variable": "aggregate",
                  "value": { "source": "step-output", "step_id": "sweep", "pointer": "" } }
            ] }
        }).to_string()).unwrap();
        let run = execute_workflow(
            &template,
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(
            run.step_executions()
                .iter()
                .all(|execution| matches!(execution.outcome(), StepOutcome::Succeeded { .. }))
        );
        assert_eq!(
            run.step_executions().last().unwrap().outcome(),
            &StepOutcome::Succeeded {
                output: json!(null)
            }
        );
        assert_eq!(run.result_rows().len(), 1);
        let row = &run.result_rows()[0];
        assert!(row.for_iteration().is_none());
        assert_eq!(
            row.outputs()
                .iter()
                .map(|output| (output.name(), output.value()))
                .collect::<Vec<_>>(),
            vec![("x", &json!(99)), ("count", &json!(3.0))]
        );
    }

    #[test]
    fn for_binds_exact_decimal_values_and_commits_ordered_iteration_rows() {
        let template = crate::template::Template::from_json_str(&json!({
            "name": "Decimal sweep", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                { "type": "set-variable", "id": "before", "variable": "baseline",
                  "value": { "source": "literal", "value": 42 } },
                { "type": "for", "id": "sweep", "variable": "voltage",
                  "range": { "start": "0", "stop": "0.3", "step": "0.1" }, "steps": [
                    { "type": "output", "id": "voltage-out", "name": "voltage", "page": "Results",
                      "value": { "source": "variable", "variable": "voltage" } },
                    { "type": "output", "id": "sibling-out", "name": "sibling", "page": "Results",
                      "value": { "source": "step-output", "step_id": "voltage-out", "pointer": "" } },
                    { "type": "output", "id": "root-out", "name": "baseline", "page": "Results",
                      "value": { "source": "step-output", "step_id": "before", "pointer": "" } }
                  ] }
            ] }
        }).to_string()).unwrap();
        let run = execute_workflow(
            &template,
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(run.result_rows().len(), 4);
        for (index, (row, expected)) in run
            .result_rows()
            .iter()
            .zip([0.0, 0.1, 0.2, 0.3])
            .enumerate()
        {
            let occurrence = row.for_iteration().unwrap();
            assert_eq!(occurrence.for_step_id().as_str(), "sweep");
            assert_eq!(occurrence.iteration_index(), index);
            assert_eq!(
                row.outputs()
                    .iter()
                    .map(|output| output.name())
                    .collect::<Vec<_>>(),
                ["voltage", "sibling", "baseline"]
            );
            assert!(row.outputs()[0].value().is_number());
            assert_eq!(row.outputs()[0].value().as_f64(), Some(expected));
            assert_eq!(row.outputs()[1].value(), row.outputs()[0].value());
            assert_eq!(row.outputs()[2].value(), &json!(42));
        }
    }

    #[test]
    fn failed_for_iteration_discards_only_current_staged_row_and_stops_execution() {
        let template = crate::template::Template::from_json_str(
            &json!({
                "name": "Failed sweep", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                    { "type": "for", "id": "sweep", "variable": "x",
                      "range": { "start": "1", "stop": "3", "step": "1" }, "steps": [
                        { "type": "output", "id": "out-x", "name": "x", "page": "Results",
                          "value": { "source": "variable", "variable": "x" } },
                        { "type": "assert", "id": "check-x",
                            "left": { "source": "variable", "variable": "x" },
                            "operator": "less-than", "right": { "source": "literal", "value": 2 },
                          "message": "x must be below 2." },
                        { "type": "wait", "id": "body-later", "duration_ms": 0 }
                      ] },
                    { "type": "wait", "id": "root-later", "duration_ms": 0 }
                ] }
            })
            .to_string(),
        )
        .unwrap();
        let mut events = Vec::new();
        let run = execute_workflow_with_events(
            &template,
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| events.push(event),
        )
        .unwrap();
        assert_eq!(run.result_rows().len(), 1);
        let row = &run.result_rows()[0];
        assert_eq!(row.outputs()[0].value(), &json!(1));
        assert_eq!(row.for_iteration().unwrap().for_step_id().as_str(), "sweep");
        assert_eq!(row.for_iteration().unwrap().iteration_index(), 0);
        let executions = run.step_executions();
        assert_eq!(
            executions
                .iter()
                .map(|execution| execution.step_id().as_str())
                .collect::<Vec<_>>(),
            [
                "out-x",
                "check-x",
                "body-later",
                "out-x",
                "check-x",
                "sweep"
            ]
        );
        assert_eq!(
            executions[3].outcome(),
            &StepOutcome::Succeeded { output: json!(2) }
        );
        assert_eq!(
            executions[4]
                .for_iteration()
                .unwrap()
                .for_step_id()
                .as_str(),
            "sweep"
        );
        assert_eq!(executions[4].for_iteration().unwrap().iteration_index(), 1);
        assert_eq!(
            executions[4].outcome(),
            &StepOutcome::Failed {
                message: "x must be below 2.".to_owned()
            }
        );
        assert!(executions[5].for_iteration().is_none());
        assert!(
            matches!(executions[5].outcome(), StepOutcome::Failed { message }
            if message.contains("check-x") && message.contains("x must be below 2."))
        );
        assert_eq!(
            events,
            vec![
                WorkflowRunEvent::StepCompleted(executions[0].clone()),
                WorkflowRunEvent::StepCompleted(executions[1].clone()),
                WorkflowRunEvent::StepCompleted(executions[2].clone()),
                WorkflowRunEvent::ResultRowCommitted(row.clone()),
                WorkflowRunEvent::StepCompleted(executions[3].clone()),
                WorkflowRunEvent::StepCompleted(executions[4].clone()),
                WorkflowRunEvent::StepCompleted(executions[5].clone()),
            ]
        );
    }

    #[test]
    fn bindings_override_literal_arguments_using_runtime_data() {
        let mut context = crate::data_context::DataContext::new();
        let variable = VariableId::new("x").unwrap();
        let step_id = StepId::new("meter-read-1").unwrap();
        context.set_variable(variable.clone(), json!(5.0));
        context.set_step_output(step_id.clone(), json!({ "value": 3.3 }));
        let arguments = json!({ "channel": 1, "voltage": 0 });
        let mut bindings = [("voltage".to_owned(), InputValue::Variable(variable.clone()))].into();
        assert_eq!(
            super::resolve_tool_arguments(&arguments, &bindings, &context).unwrap(),
            json!({ "channel": 1, "voltage": 5.0 })
        );
        bindings.insert(
            "measured".to_owned(),
            InputValue::StepOutput(StepOutputReference::new(step_id, "/value")),
        );
        assert_eq!(
            super::resolve_tool_arguments(&arguments, &bindings, &context).unwrap(),
            json!({ "channel": 1, "voltage": 5.0, "measured": 3.3 })
        );
        assert_eq!(arguments, json!({ "channel": 1, "voltage": 0 }));
        bindings.insert(
            "voltage".to_owned(),
            InputValue::Expression(Expression::new(
                ExpressionOperand::Variable(variable),
                ExpressionOperator::Multiply,
                ExpressionOperand::Literal(json!(2)),
            )),
        );
        assert_eq!(
            super::resolve_tool_arguments(&arguments, &bindings, &context).unwrap(),
            json!({ "channel": 1, "voltage": 10.0, "measured": 3.3 })
        );
        assert_eq!(
            super::resolve_tool_arguments(&json!([1]), &Default::default(), &context).unwrap(),
            json!([1])
        );
    }

    #[test]
    fn serial_hex_byte_truncates_dynamic_values_without_changing_variables() {
        let template = crate::template::Template::from_json_str(
            &json!({
                "name": "Serial test",
                "tool_instances": [{"id":"serial-1","tool":"serial","setup":{"transport":"serial","baud":115200}}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[
                    {"type":"set-variable","id":"set-x","variable":"x",
                     "value":{"source":"literal","value":3.75}},
                    {"type":"tool-action","id":"send","target":"serial-1","action":"send",
                     "arguments":{"tx_format":"hex-byte","tx_value":0},
                     "bindings":{"tx_value":{"source":"variable","variable":"x"}}}
                ]}
            })
            .to_string(),
        )
        .unwrap();
        let target = ToolInstanceId::new("serial-1").unwrap();
        let variable = VariableId::new("x").unwrap();
        let bindings = [(
            "tx_value".to_owned(),
            InputValue::Variable(variable.clone()),
        )]
        .into();
        let arguments = json!({"tx_format":"hex-byte","tx_value":0});
        let mut context = crate::data_context::DataContext::new();
        for action_name in ["send", "query"] {
            let action = crate::workflow::ActionId::new(action_name).unwrap();
            for (source, expected) in [
                (json!(3.75), json!(3)),
                (json!(2.5), json!(2)),
                (json!(256.9), json!(256)),
                (json!(0.99), json!(0)),
            ] {
                context.set_variable(variable.clone(), source.clone());
                let mut value =
                    super::resolve_tool_arguments(&arguments, &bindings, &context).unwrap();
                super::truncate_dynamic_integer_argument(
                    &mut value, &bindings, &template, &target, &action,
                )
                .unwrap();
                assert_eq!(value["tx_value"], expected);
                assert_eq!(context.variable(&variable), Some(&source));
            }
            for invalid in [
                json!(-3.75),
                json!("3.75"),
                json!(true),
                json!(9_007_199_254_740_992_u64),
            ] {
                context.set_variable(variable.clone(), invalid);
                let mut value =
                    super::resolve_tool_arguments(&arguments, &bindings, &context).unwrap();
                assert!(
                    super::truncate_dynamic_integer_argument(
                        &mut value, &bindings, &template, &target, &action,
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    fn binding_failures_stop_execution_before_dispatch() {
        for (arguments, expected) in [
            (json!({ "voltage": 0 }), "expression division by zero"),
            (
                json!([]),
                "tool action arguments must be a JSON object when bindings are present",
            ),
        ] {
            let workflow = Workflow::new(vec![
                Step::new(
                    StepId::new("power-set-1").unwrap(),
                    StepKind::ToolAction {
                        target: ToolInstanceId::new("powers-1").unwrap(),
                        action: ActionId::new("set-output").unwrap(),
                        arguments,
                        bindings: [(
                            "voltage".to_owned(),
                            InputValue::Expression(Expression::new(
                                ExpressionOperand::Literal(json!(1)),
                                ExpressionOperator::Divide,
                                ExpressionOperand::Literal(json!(0)),
                            )),
                        )]
                        .into(),
                    },
                ),
                Step::new(
                    StepId::new("later").unwrap(),
                    StepKind::Output {
                        name: "output-1".to_owned(),
                        value: InputValue::Literal(json!(5.0)),
                    },
                ),
            ])
            .unwrap();
            let run = execute_workflow(
                &test_template(&workflow),
                &HashMap::new(),
                ExecutionMode::Simulate,
                Duration::from_secs(5),
            )
            .unwrap();
            let results = run.step_executions();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].step_id().as_str(), "power-set-1");
            assert_eq!(
                results[0].outcome(),
                &StepOutcome::Failed {
                    message: expected.to_owned()
                }
            );
        }
    }

    #[test]
    fn variable_is_available_to_later_output() {
        let variable = VariableId::new("x").unwrap();
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("set-x").unwrap(),
                StepKind::SetVariable {
                    variable: variable.clone(),
                    value: InputValue::Literal(json!(5.0)),
                },
            ),
            Step::new(
                StepId::new("output-x").unwrap(),
                StepKind::Output {
                    name: "output-2".to_owned(),
                    value: InputValue::Variable(variable),
                },
            ),
        ])
        .unwrap();
        let run = execute_workflow(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();
        assert_eq!(results.len(), 2);
        for result in results {
            assert_eq!(
                result.outcome(),
                &StepOutcome::Succeeded { output: json!(5.0) }
            );
        }
    }

    #[test]
    fn successful_step_output_is_available_to_later_output() {
        let step_id = StepId::new("set-x").unwrap();
        let workflow = Workflow::new(vec![
            Step::new(
                step_id.clone(),
                StepKind::SetVariable {
                    variable: VariableId::new("x").unwrap(),
                    value: InputValue::Literal(json!(5.0)),
                },
            ),
            Step::new(
                StepId::new("output-x").unwrap(),
                StepKind::Output {
                    name: "output-3".to_owned(),
                    value: InputValue::StepOutput(StepOutputReference::new(step_id, "")),
                },
            ),
        ])
        .unwrap();
        let run = execute_workflow(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();
        assert_eq!(results.len(), 2);
        for result in results {
            assert_eq!(
                result.outcome(),
                &StepOutcome::Succeeded { output: json!(5.0) }
            );
        }
    }

    #[test]
    fn expressions_use_sequential_variable_results() {
        let variable = VariableId::new("x").unwrap();
        let doubled = VariableId::new("doubled").unwrap();
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("set-x").unwrap(),
                StepKind::SetVariable {
                    variable: variable.clone(),
                    value: InputValue::Literal(json!(5.0)),
                },
            ),
            Step::new(
                StepId::new("set-doubled").unwrap(),
                StepKind::SetVariable {
                    variable: doubled.clone(),
                    value: InputValue::Expression(Expression::new(
                        ExpressionOperand::Variable(variable),
                        ExpressionOperator::Multiply,
                        ExpressionOperand::Literal(json!(2)),
                    )),
                },
            ),
            Step::new(
                StepId::new("output-result").unwrap(),
                StepKind::Output {
                    name: "output-4".to_owned(),
                    value: InputValue::Expression(Expression::new(
                        ExpressionOperand::Variable(doubled),
                        ExpressionOperator::Add,
                        ExpressionOperand::Literal(json!(1)),
                    )),
                },
            ),
        ])
        .unwrap();
        let run = execute_workflow(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();

        assert_eq!(results.len(), 3);
        for (result, (step_id, expected)) in results.iter().zip([
            ("set-x", 5.0),
            ("set-doubled", 10.0),
            ("output-result", 11.0),
        ]) {
            assert_eq!(result.step_id().as_str(), step_id);
            assert_eq!(
                result.outcome(),
                &StepOutcome::Succeeded {
                    output: json!(expected)
                }
            );
        }
    }

    #[test]
    fn resolution_failure_stops_later_steps() {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("missing-output").unwrap(),
                StepKind::Output {
                    name: "output-5".to_owned(),
                    value: InputValue::Expression(Expression::new(
                        ExpressionOperand::Literal(json!(1)),
                        ExpressionOperator::Divide,
                        ExpressionOperand::Literal(json!(0)),
                    )),
                },
            ),
            Step::new(
                StepId::new("later-output").unwrap(),
                StepKind::Output {
                    name: "output-6".to_owned(),
                    value: InputValue::Literal(json!(5.0)),
                },
            ),
        ])
        .unwrap();
        let run = execute_workflow(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].step_id().as_str(), "missing-output");
        assert_eq!(
            results[0].outcome(),
            &StepOutcome::Failed {
                message: "expression division by zero".to_owned()
            }
        );
    }

    #[test]
    fn assert_success_stores_true_and_continues_in_both_modes() {
        let assertion_id = StepId::new("assert-1").unwrap();
        let template = crate::template::Template::new(
            "Assert".to_owned(),
            vec![],
            Workflow::new(vec![
                Step::new(
                    assertion_id.clone(),
                    StepKind::Assert {
                        condition: Expression::new(
                            ExpressionOperand::Literal(json!(0)),
                            ExpressionOperator::GreaterThanOrEqual,
                            ExpressionOperand::Literal(json!(0)),
                        ),
                        message: "Assertion failed.".to_owned(),
                    },
                ),
                Step::new(
                    StepId::new("output-1").unwrap(),
                    StepKind::Output {
                        name: "assert-result".to_owned(),
                        value: InputValue::StepOutput(StepOutputReference::new(assertion_id, "")),
                    },
                ),
            ])
            .unwrap(),
        )
        .unwrap();
        for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
            let run =
                execute_workflow(&template, &HashMap::new(), mode, Duration::from_secs(5)).unwrap();
            let results = run.step_executions();
            assert_eq!(results.len(), 2);
            for result in results {
                assert_eq!(
                    result.outcome(),
                    &StepOutcome::Succeeded {
                        output: json!(true)
                    }
                );
            }
        }
    }

    #[test]
    fn assert_false_uses_message_and_stops_later_steps() {
        for (message, expected) in [
            ("Voltage is below minimum.", "Voltage is below minimum."),
            ("", "Assertion failed."),
            ("  ", "Assertion failed."),
        ] {
            let workflow = Workflow::new(vec![
                Step::new(
                    StepId::new("assert-1").unwrap(),
                    StepKind::Assert {
                        condition: Expression::new(
                            ExpressionOperand::Literal(json!(4.8)),
                            ExpressionOperator::GreaterThanOrEqual,
                            ExpressionOperand::Literal(json!(4.9)),
                        ),
                        message: message.to_owned(),
                    },
                ),
                Step::new(
                    StepId::new("later").unwrap(),
                    StepKind::Wait { duration_ms: 0 },
                ),
            ])
            .unwrap();
            let run = execute_workflow(
                &test_template(&workflow),
                &HashMap::new(),
                ExecutionMode::Simulate,
                Duration::from_secs(5),
            )
            .unwrap();
            let results = run.step_executions();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].step_id().as_str(), "assert-1");
            assert!(run.result_rows().is_empty());
            assert_eq!(
                results[0].outcome(),
                &StepOutcome::Failed {
                    message: expected.to_owned()
                }
            );
        }
    }

    #[test]
    fn boolean_equality_assert_controls_workflow_outcome() {
        for (left, expected) in [
            (
                false,
                StepOutcome::Succeeded {
                    output: json!(true),
                },
            ),
            (
                true,
                StepOutcome::Failed {
                    message: "Boolean condition failed.".to_owned(),
                },
            ),
        ] {
            let workflow = Workflow::new(vec![
                Step::new(
                    StepId::new("assert-1").unwrap(),
                    StepKind::Assert {
                        condition: Expression::new(
                            ExpressionOperand::Literal(json!(left)),
                            ExpressionOperator::Equal,
                            ExpressionOperand::Literal(json!(false)),
                        ),
                        message: "Boolean condition failed.".to_owned(),
                    },
                ),
                Step::new(
                    StepId::new("later").unwrap(),
                    StepKind::Wait { duration_ms: 0 },
                ),
            ])
            .unwrap();
            let run = execute_workflow(
                &test_template(&workflow),
                &HashMap::new(),
                ExecutionMode::Simulate,
                Duration::from_secs(5),
            )
            .unwrap();
            let results = run.step_executions();
            assert_eq!(results[0].outcome(), &expected);
            assert_eq!(results.len(), if left { 1 } else { 2 });
        }
    }

    #[test]
    fn assert_resolution_errors_fail_without_running_later_steps() {
        for (left, expected) in [
            (
                ExpressionOperand::StepOutput(StepOutputReference::new(
                    StepId::new("prior").unwrap(),
                    "/absent",
                )),
                "missing step output target for step prior at JSON Pointer \"/absent\"",
            ),
            (
                ExpressionOperand::Literal(json!("5")),
                "expression operand must be a JSON number",
            ),
        ] {
            let workflow = Workflow::new(vec![
                Step::new(
                    StepId::new("prior").unwrap(),
                    StepKind::Wait { duration_ms: 0 },
                ),
                Step::new(
                    StepId::new("assert-1").unwrap(),
                    StepKind::Assert {
                        condition: Expression::new(
                            left,
                            ExpressionOperator::GreaterThan,
                            ExpressionOperand::Literal(json!(0)),
                        ),
                        message: "Do not hide the resolve error.".to_owned(),
                    },
                ),
                Step::new(
                    StepId::new("later").unwrap(),
                    StepKind::Wait { duration_ms: 0 },
                ),
            ])
            .unwrap();
            let run = execute_workflow(
                &test_template(&workflow),
                &HashMap::new(),
                ExecutionMode::Simulate,
                Duration::from_secs(5),
            )
            .unwrap();
            let results = run.step_executions();
            assert_eq!(results.len(), 2);
            assert_eq!(results[1].step_id().as_str(), "assert-1");
            assert_eq!(
                results[1].outcome(),
                &StepOutcome::Failed {
                    message: expected.to_owned()
                }
            );
        }
    }

    #[test]
    fn empty_workflow_is_rejected_for_execution() {
        let workflow = Workflow::new(Vec::new()).unwrap();
        let sessions = HashMap::new();
        let error = execute_workflow(
            &test_template(&workflow),
            &sessions,
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert!(matches!(error, WorkflowExecutionError::EmptyWorkflow));
    }

    #[test]
    fn executor_preserves_order_and_stops_after_failed_step() {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("wait-1").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            ),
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
                StepId::new("wait-2").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            ),
        ])
        .unwrap();

        let sessions = HashMap::new();
        let run = execute_workflow(
            &test_template(&workflow),
            &sessions,
            ExecutionMode::Simulate,
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();

        assert_eq!(results.len(), 2);
        assert_eq!(results[0].step_id().as_str(), "wait-1");
        assert_eq!(
            results[0].outcome(),
            &StepOutcome::Succeeded {
                output: serde_json::Value::Null
            }
        );
        assert_eq!(results[1].step_id().as_str(), "power-set-1");
        assert!(
            matches!(results[1].outcome(), StepOutcome::Failed { message } if message.contains("powers") || message.contains("session"))
        );
        // wait-2 must not have executed
        assert!(!results.iter().any(|r| r.step_id().as_str() == "wait-2"));
    }

    // Runs a workflow in Simulation mode and returns the emitted events.
    fn run_simulation(workflow: &Workflow) -> (super::WorkflowRunSummary, Vec<WorkflowRunEvent>) {
        let mut events = Vec::new();
        let summary = execute_workflow_streaming_with_loop_stop(
            &test_template(workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| events.push(event),
            |_| false,
        )
        .unwrap();
        (summary, events)
    }

    fn messages_of(events: &[WorkflowRunEvent]) -> Vec<(MessageTarget, String)> {
        events
            .iter()
            .filter_map(|event| match event {
                WorkflowRunEvent::MessageEmitted(record) => {
                    Some((record.target(), record.text().to_owned()))
                }
                _ => None,
            })
            .collect()
    }

    fn show_message(id: &str, target: MessageTarget, fields: Vec<MessageField>) -> Step {
        Step::new(
            StepId::new(id).unwrap(),
            StepKind::ShowMessage { target, fields },
        )
    }

    #[test]
    fn show_message_concatenates_fields_and_always_ends_with_one_newline() {
        let output = Step::new(
            StepId::new("double").unwrap(),
            StepKind::Output {
                name: "Double".to_owned(),
                value: InputValue::Literal(json!({ "Iteration": 3000, "Double": 6000 })),
            },
        );
        // The documented example: Iteration 3000 then Double 6000 on separate lines.
        let message = show_message(
            "show-message-1",
            MessageTarget::Message1,
            vec![
                MessageField::text("Iteration: ", false),
                MessageField::output(
                    StepOutputReference::new(output.id().clone(), "/Iteration"),
                    true,
                ),
                MessageField::text("Double: ", false),
                MessageField::output(
                    StepOutputReference::new(output.id().clone(), "/Double"),
                    false,
                ),
            ],
        );
        let (summary, events) = run_simulation(&Workflow::new(vec![output, message]).unwrap());

        assert!(summary.succeeded());
        assert_eq!(
            messages_of(&events),
            vec![(
                MessageTarget::Message1,
                "Iteration: 3000\nDouble: 6000\n".to_owned()
            )]
        );
        // Show Message keeps a normal StepExecution record and creates no Output Page.
        assert!(events.iter().any(|event| matches!(
            event,
            WorkflowRunEvent::StepCompleted(execution)
                if execution.step_id().as_str() == "show-message-1"
                    && execution.outcome() == &StepOutcome::Succeeded { output: json!("Iteration: 3000\nDouble: 6000\n") }
        )));
    }

    #[test]
    fn show_message_terminating_newline_never_produces_a_blank_line() {
        for last_newline in [false, true] {
            let message = show_message(
                "show-message-1",
                MessageTarget::Message1,
                vec![
                    MessageField::text("a", true),
                    MessageField::text("b", last_newline),
                ],
            );
            let (_, events) = run_simulation(&Workflow::new(vec![message]).unwrap());
            assert_eq!(
                messages_of(&events),
                vec![(MessageTarget::Message1, "a\nb\n".to_owned())],
                "last_newline={last_newline}"
            );
        }
    }

    #[test]
    fn show_message_routes_each_target_independently_in_emission_order() {
        let workflow = Workflow::new(vec![
            show_message(
                "m-1",
                MessageTarget::Message2,
                vec![MessageField::text("two-a", false)],
            ),
            show_message(
                "m-2",
                MessageTarget::Message1,
                vec![MessageField::text("one-a", false)],
            ),
            show_message(
                "m-3",
                MessageTarget::Message3,
                vec![MessageField::text("three-a", false)],
            ),
            show_message(
                "m-4",
                MessageTarget::Message1,
                vec![MessageField::text("one-b", false)],
            ),
        ])
        .unwrap();
        let (_, events) = run_simulation(&workflow);

        assert_eq!(
            messages_of(&events),
            vec![
                (MessageTarget::Message2, "two-a\n".to_owned()),
                (MessageTarget::Message1, "one-a\n".to_owned()),
                (MessageTarget::Message3, "three-a\n".to_owned()),
                (MessageTarget::Message1, "one-b\n".to_owned()),
            ]
        );
    }

    #[test]
    fn show_message_inside_a_loop_resolves_the_current_iteration_output() {
        // The Output reads the For variable, so a stale value would show the previous iteration.
        let body = vec![
            Step::new(
                StepId::new("iteration").unwrap(),
                StepKind::Output {
                    name: "Iteration".to_owned(),
                    value: InputValue::Variable(VariableId::new("i").unwrap()),
                },
            ),
            show_message(
                "report",
                MessageTarget::Message1,
                vec![
                    MessageField::text("Iteration: ", false),
                    MessageField::output(
                        StepOutputReference::new(StepId::new("iteration").unwrap(), ""),
                        false,
                    ),
                ],
            ),
        ];
        let workflow = Workflow::new(vec![Step::new(
            StepId::new("sweep").unwrap(),
            StepKind::For {
                variable: VariableId::new("i").unwrap(),
                range: NumericRange::new(decimal("1"), decimal("3"), decimal("1")).unwrap(),
                body,
            },
        )])
        .unwrap();
        let (summary, events) = run_simulation(&workflow);

        assert!(summary.succeeded());
        assert_eq!(
            messages_of(&events),
            vec![
                (MessageTarget::Message1, "Iteration: 1\n".to_owned()),
                (MessageTarget::Message1, "Iteration: 2\n".to_owned()),
                (MessageTarget::Message1, "Iteration: 3\n".to_owned()),
            ]
        );
    }

    #[test]
    fn show_message_renders_scalars_and_rejects_structured_values() {
        for (value, expected) in [
            (json!("text"), "text"),
            (json!(12.5), "12.5"),
            (json!(true), "true"),
            (json!(null), "null"),
        ] {
            let output = Step::new(
                StepId::new("value").unwrap(),
                StepKind::Output {
                    name: "Value".to_owned(),
                    value: InputValue::Literal(value.clone()),
                },
            );
            let message = show_message(
                "show-message-1",
                MessageTarget::Message1,
                vec![MessageField::output(
                    StepOutputReference::new(output.id().clone(), ""),
                    false,
                )],
            );
            let (summary, events) = run_simulation(&Workflow::new(vec![output, message]).unwrap());
            assert!(summary.succeeded(), "{value}");
            assert_eq!(
                messages_of(&events),
                vec![(MessageTarget::Message1, format!("{expected}\n"))]
            );
        }

        for value in [json!([1, 2]), json!({ "value": 1 })] {
            let output = Step::new(
                StepId::new("value").unwrap(),
                StepKind::Output {
                    name: "Value".to_owned(),
                    value: InputValue::Literal(value),
                },
            );
            let message = show_message(
                "show-message-1",
                MessageTarget::Message1,
                vec![MessageField::output(
                    StepOutputReference::new(output.id().clone(), ""),
                    false,
                )],
            );
            let wait = Step::new(
                StepId::new("wait-1").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            );
            let (summary, events) =
                run_simulation(&Workflow::new(vec![output, message, wait]).unwrap());

            // An unusable value fails explicitly and emits no message.
            assert!(!summary.succeeded());
            assert!(messages_of(&events).is_empty());
            assert!(events.iter().any(|event| matches!(
                event,
                WorkflowRunEvent::StepCompleted(execution)
                    if matches!(&execution.outcome(),
                        StepOutcome::Failed { message }
                            if message.contains("show-message Output value") && message.contains("scalar"))
            )));
        }
    }

    #[test]
    fn messages_produced_before_a_failure_are_still_emitted() {
        let failing = Step::new(
            StepId::new("assert-1").unwrap(),
            StepKind::Assert {
                condition: Expression::new(
                    ExpressionOperand::Literal(json!(false)),
                    ExpressionOperator::Equal,
                    ExpressionOperand::Literal(json!(true)),
                ),
                message: String::new(),
            },
        );
        let workflow = Workflow::new(vec![
            show_message(
                "before",
                MessageTarget::Message1,
                vec![MessageField::text("kept", false)],
            ),
            failing,
            show_message(
                "after",
                MessageTarget::Message1,
                vec![MessageField::text("lost", false)],
            ),
        ])
        .unwrap();
        let (summary, events) = run_simulation(&workflow);

        assert!(!summary.succeeded());
        assert_eq!(
            messages_of(&events),
            vec![(MessageTarget::Message1, "kept\n".to_owned())]
        );
    }

    #[test]
    fn messages_survive_a_graceful_loop_stop() {
        // The message is produced before the loop is stopped, so it must already be emitted.
        let workflow = Workflow::new(vec![
            show_message(
                "before",
                MessageTarget::Message1,
                vec![MessageField::text("kept", false)],
            ),
            Step::new(
                StepId::new("sweep").unwrap(),
                StepKind::For {
                    variable: VariableId::new("x").unwrap(),
                    range: NumericRange::new(decimal("1"), decimal("5"), decimal("1")).unwrap(),
                    body: vec![show_message(
                        "tick",
                        MessageTarget::Message1,
                        vec![MessageField::text("tick", false)],
                    )],
                },
            ),
        ])
        .unwrap();
        let mut events = Vec::new();
        let emitted_ticks = std::cell::Cell::new(0usize);
        let counter = &emitted_ticks;
        let summary = execute_workflow_streaming_with_loop_stop(
            &test_template(&workflow),
            &HashMap::new(),
            ExecutionMode::Simulate,
            Duration::from_secs(5),
            |event| {
                if matches!(&event, WorkflowRunEvent::MessageEmitted(record)
                    if record.text() == "tick\n")
                {
                    counter.set(counter.get() + 1);
                }
                events.push(event)
            },
            // Stop the loop once its first iteration has committed.
            |step_id| step_id.as_str() == "sweep" && emitted_ticks.get() >= 1,
        )
        .unwrap();

        // A graceful stop still completes the run successfully.
        assert!(summary.succeeded());
        assert_eq!(
            messages_of(&events),
            vec![
                (MessageTarget::Message1, "kept\n".to_owned()),
                (MessageTarget::Message1, "tick\n".to_owned()),
            ]
        );
    }

    #[test]
    fn show_message_output_with_trailing_line_breaks_has_one_terminal_newline() {
        for (value, expected) in [
            ("hello", "hello\n"),
            ("hello\n", "hello\n"),
            ("hello\n\n", "hello\n"),
            ("first\nsecond\r\n\r\n", "first\nsecond\n"),
        ] {
            let output = Step::new(
                StepId::new("value").unwrap(),
                StepKind::Output {
                    name: "Value".to_owned(),
                    value: InputValue::Literal(json!(value)),
                },
            );
            let message = show_message(
                "show-message-1",
                MessageTarget::Message1,
                vec![MessageField::output(
                    StepOutputReference::new(output.id().clone(), ""),
                    false,
                )],
            );
            let (_, events) = run_simulation(&Workflow::new(vec![output, message]).unwrap());
            assert_eq!(
                messages_of(&events),
                vec![(MessageTarget::Message1, expected.to_owned())],
                "input {value:?}"
            );
        }
        // A field's intentional internal newline is still preserved.
        let message = show_message(
            "show-message-2",
            MessageTarget::Message1,
            vec![
                MessageField::text("first\nsecond", true),
                MessageField::text("last\n", false),
            ],
        );
        let (_, events) = run_simulation(&Workflow::new(vec![message]).unwrap());
        assert_eq!(
            messages_of(&events),
            vec![(MessageTarget::Message1, "first\nsecond\nlast\n".to_owned())]
        );
    }

    #[test]
    fn show_message_bounds_one_very_long_message_and_keeps_its_trailing_newline() {
        let wide = char::from_u32(0x7d2).unwrap();
        let long: String = std::iter::repeat_n(wide, MAX_MESSAGE_CHARS * 2).collect();
        let output = Step::new(
            StepId::new("value").unwrap(),
            StepKind::Output {
                name: "Value".to_owned(),
                value: InputValue::Literal(json!(long)),
            },
        );
        let message = show_message(
            "show-message-1",
            MessageTarget::Message1,
            vec![MessageField::output(
                StepOutputReference::new(output.id().clone(), ""),
                false,
            )],
        );
        let (_, events) = run_simulation(&Workflow::new(vec![output, message]).unwrap());
        let (_, text) = messages_of(&events).pop().expect("one message");

        // The record is bounded, never splits a character, and still ends with one newline.
        assert_eq!(text.chars().count(), MAX_MESSAGE_CHARS);
        assert!(text.ends_with('\n'));
        assert_eq!(text.matches('\n').count(), 1);
        assert!(text.ends_with(&format!("{MESSAGE_TRUNCATION_MARKER}\n")));
        assert!(!text.contains('\u{fffd}'), "no split character");
        // A message within the bound is passed through untouched.
        let (_, events) = run_simulation(
            &Workflow::new(vec![show_message(
                "show-message-1",
                MessageTarget::Message1,
                vec![MessageField::text("short", false)],
            )])
            .unwrap(),
        );
        assert_eq!(
            messages_of(&events),
            vec![(MessageTarget::Message1, "short\n".to_owned())]
        );
    }

    #[test]
    fn a_show_message_only_workflow_keeps_the_existing_no_output_row_fallback() {
        // Show Message publishes no Output column and no Output Page of its own.
        let message = show_message(
            "show-message-1",
            MessageTarget::Message1,
            vec![MessageField::text("no outputs here", false)],
        );
        let workflow = Workflow::new(vec![message]).unwrap();
        assert!(workflow.output_pages().is_empty());

        let (summary, events) = run_simulation(&workflow);
        assert!(summary.succeeded());
        assert_eq!(
            messages_of(&events),
            vec![(MessageTarget::Message1, "no outputs here\n".to_owned())]
        );
        // The pre-existing fallback still commits one empty Results row.
        let rows: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                WorkflowRunEvent::ResultRowCommitted(row) => Some(row),
                _ => None,
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].page(), "Results");
        assert!(rows[0].outputs().is_empty());
        // Show Message itself never contributes a row or a column.
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    event, WorkflowRunEvent::ResultRowCommitted(row) if row.page() != "Results"
                ))
                .count(),
            0
        );
    }

    fn test_template(workflow: &Workflow) -> crate::template::Template {
        crate::template::Template::new(
            "Test".to_owned(),
            vec![crate::tool_instance::ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: crate::tool_instance::ToolInstanceId::new("powers-1").unwrap(),
                tool: crate::tool::ToolId::powers(),
                setup: crate::tool_instance::ToolSetup::Powers(
                    crate::powers_setup::PowersSetup::default(),
                ),
            }],
            workflow.clone(),
        )
        .unwrap()
    }
}
