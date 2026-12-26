use std::{
    collections::HashMap,
    error::Error,
    fmt,
    path::Path,
    process::ExitStatus,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use crate::run_failure::{RunIssue, RunStage};
use crate::stream_csv::{StreamCsvOptions, StreamCsvStatus, run_streaming_with_stream};
use serde::{Deserialize, Serialize};

use crate::{
    adapters::electronicload::ForegroundLoad,
    adapters::powers::{
        PowersActionError, PowersSafeOffResult, apply_protection_setup, protection_status_all,
        safe_off_all,
    },
    executor::{WorkflowExecutionError, execute_workflow_internal, notify_progress},
    manifest::WorkerCompatibility,
    manifest_probe::probe_manifest,
    template::Template,
    tool::ToolId,
    tool_instance::ToolInstanceId,
    worker::{
        WorkerLaunchSpec, WorkerSession, WorkerShutdownError, WorkerStartError, start_worker,
    },
    workflow::{
        Step, StepId, StepKind, StepOutcome, WorkflowRunEvent, WorkflowRunResult,
        WorkflowRunSummary,
    },
};

/// Runtime execution mode for a workflow run.
///
/// The mode is chosen by the caller at run time. It is never persisted in a
/// workflow, template, or configuration file.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ExecutionMode {
    Simulate,
    Live,
}

impl fmt::Display for ExecutionMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Simulate => formatter.write_str("simulate"),
            Self::Live => formatter.write_str("live"),
        }
    }
}

/// Runs a workflow while managing its referenced supported Workers.
pub fn run_workflow(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
) -> Result<WorkflowRunResult, WorkflowRunError> {
    run_workflow_with_events(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        |_| {},
    )
}

/// Observes workflow execution while preserving Worker cleanup and shutdown handling.
pub fn run_workflow_with_events(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    on_event: impl FnMut(WorkflowRunEvent),
) -> Result<WorkflowRunResult, WorkflowRunError> {
    run_workflow_with_loop_stop(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        on_event,
        |_| false,
    )
}

/// Runs with graceful loop stopping while preserving Worker cleanup and shutdown.
#[allow(clippy::too_many_arguments)]
pub fn run_workflow_with_loop_stop(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    on_event: impl FnMut(WorkflowRunEvent),
    should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunResult, WorkflowRunError> {
    match run_workflow_internal(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        on_event,
        should_stop_after_iteration,
        true,
        None,
        RunOptions::default(),
        &mut RunEvidence::default(),
    )? {
        RunCompletion::Full(result) => Ok(result),
        RunCompletion::Streaming(_) => unreachable!(),
    }
}

/// Runs with graceful loop stopping while the caller retains results from events.
#[allow(clippy::too_many_arguments)]
pub fn run_workflow_streaming_with_loop_stop(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    on_event: impl FnMut(WorkflowRunEvent),
    should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunSummary, WorkflowRunError> {
    run_workflow_streaming_with_loop_stop_and_scopes_output(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        None,
        on_event,
        should_stop_after_iteration,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_workflow_streaming_with_loop_stop_and_scopes_output(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    scopes_output_folder: Option<&Path>,
    on_event: impl FnMut(WorkflowRunEvent),
    should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunSummary, WorkflowRunError> {
    run_workflow_streaming_controlled(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        scopes_output_folder,
        RunOptions::default(),
        on_event,
        should_stop_after_iteration,
    )
}

/// A cooperative stop request shared with one Run. Create a fresh signal for each Run.
#[derive(Clone, Default)]
pub struct WorkflowStop(Arc<AtomicBool>);

impl WorkflowStop {
    pub fn request(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_requested(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

#[derive(Clone, Default)]
pub struct RunOptions {
    pub backgrounds: crate::background::SharedBackgroundStore,
    pub failure: crate::run_failure::RunFailure,
    pub background_csv: Option<crate::background::BackgroundCsvOptions>,
    pub workflow_stop: WorkflowStop,
}

#[allow(clippy::too_many_arguments)]
pub fn run_workflow_streaming_controlled(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    scopes_output_folder: Option<&Path>,
    options: RunOptions,
    on_event: impl FnMut(WorkflowRunEvent),
    should_stop_after_iteration: impl FnMut(&StepId) -> bool,
) -> Result<WorkflowRunSummary, WorkflowRunError> {
    match run_workflow_internal(
        template,
        execution_mode,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
        on_event,
        should_stop_after_iteration,
        false,
        scopes_output_folder,
        options,
        &mut RunEvidence::default(),
    )? {
        RunCompletion::Streaming(summary) => Ok(summary),
        RunCompletion::Full(_) => unreachable!(),
    }
}

pub const RUN_STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
pub const RUN_ACTION_TIMEOUT: Duration = Duration::from_secs(10);
pub const RUN_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

/// Only bounded step evidence is needed for the final verdict, even in an unbounded loop.
#[derive(Default)]
pub struct StepCompletion {
    failed: bool,
    roots: std::collections::HashSet<StepId>,
}

impl StepCompletion {
    pub fn observe(&mut self, step: &crate::workflow::StepExecution) {
        self.failed |= !matches!(step.outcome(), StepOutcome::Succeeded { .. });
        if step.for_iteration().is_none() && step.while_iteration().is_none() {
            self.roots.insert(step.step_id().clone());
        }
    }

    pub fn complete(&self, template: &Template) -> bool {
        !self.failed
            && template
                .workflow()
                .steps()
                .iter()
                .all(|step| self.roots.contains(step.id()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowStatus {
    NotStarted,
    Succeeded,
    Stopped,
    Failed,
}

pub struct RunOutput<'a> {
    pub application_dir: &'a Path,
    pub scopes_folder: Option<&'a Path>,
    pub foreground_csv: Option<&'a StreamCsvOptions>,
    pub background_csv: Option<crate::background::BackgroundCsvOptions>,
}

#[derive(Debug)]
pub struct PreparedRunError {
    pub message: String,
    pub issues: Vec<RunIssue>,
}

#[derive(Default)]
struct RunEvidence {
    issues: Vec<RunIssue>,
    commands_completed: bool,
}

/// Preserve workflow completion separately from stream errors during final writes.
#[allow(clippy::too_many_arguments)]
pub fn run_prepared(
    template: &Template,
    mode: ExecutionMode,
    specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    output: RunOutput<'_>,
    backgrounds: crate::background::SharedBackgroundStore,
    stop: WorkflowStop,
    mut on_status: impl FnMut(StreamCsvStatus),
    mut on_event: impl FnMut(WorkflowRunEvent),
    stop_loop: impl FnMut(&StepId) -> bool,
) -> (WorkflowStatus, Result<(), PreparedRunError>) {
    let mut evidence = RunEvidence::default();
    let mut flush_errors = Vec::new();
    let mut completion = StepCompletion::default();
    let mut verdict = WorkflowStatus::NotStarted;
    let result = run_streaming_with_stream(
        template,
        output.foreground_csv,
        output.application_dir,
        |status| {
            flush_errors.clone_from(&status.final_errors);
            on_status(status);
        },
        &mut on_event,
        |emit, failure| {
            verdict = WorkflowStatus::Failed;
            let RunCompletion::Streaming(summary) = run_workflow_internal(
                template,
                mode,
                specs,
                RUN_STARTUP_TIMEOUT,
                RUN_ACTION_TIMEOUT,
                RUN_SHUTDOWN_TIMEOUT,
                |event| {
                    if let WorkflowRunEvent::StepCompleted(step) = &event {
                        completion.observe(step);
                    }
                    emit(event);
                },
                stop_loop,
                false,
                output.scopes_folder,
                RunOptions {
                    backgrounds,
                    failure,
                    workflow_stop: stop,
                    background_csv: output.background_csv.map(|mut options| {
                        options.output_folder = output.application_dir.join(options.output_folder);
                        options
                    }),
                },
                &mut evidence,
            )
            .map_err(|error| error.to_string())?
            else {
                unreachable!()
            };
            if summary.stopped() {
                verdict = WorkflowStatus::Stopped;
            } else if summary.succeeded() {
                if !completion.complete(template) {
                    let error = "Incomplete workflow execution";
                    evidence
                        .issues
                        .push(RunIssue::new(RunStage::Execution, error));
                    return Err(error.into());
                }
                verdict = WorkflowStatus::Succeeded;
            }
            Ok(summary)
        },
        WorkflowRunSummary::succeeded,
    )
    .and_then(|summary| match summary.failure() {
        Some(error) => Err(error.to_owned()),
        None => Ok(()),
    });
    // Step events already record whether all roots finished, including loops
    // and explicit Worker OFF. A CSV failure at commit or during automatic
    // cleanup must not undo that evidence or hide an unfinished command.
    let mut issues = evidence.issues;
    if evidence.commands_completed
        && !issues.is_empty()
        && completion.complete(template)
        && issues.iter().all(|issue| issue.stage == RunStage::Stream)
    {
        verdict = WorkflowStatus::Succeeded;
    }
    issues.extend(
        flush_errors
            .into_iter()
            .map(|error| RunIssue::new(RunStage::Stream, error)),
    );
    let result = result.map_err(|message| {
        if issues.is_empty() {
            let stage = if verdict == WorkflowStatus::NotStarted {
                RunStage::Stream
            } else {
                RunStage::Execution
            };
            issues.push(RunIssue::new(stage, &message));
        }
        PreparedRunError { message, issues }
    });
    (verdict, result)
}

enum RunCompletion {
    Full(WorkflowRunResult),
    Streaming(WorkflowRunSummary),
}

impl RunCompletion {
    fn failure(&self) -> Option<String> {
        match self {
            Self::Streaming(summary) => summary.failure().map(str::to_owned),
            Self::Full(result) => result
                .step_executions()
                .iter()
                .find_map(step_execution_failure),
        }
    }
}

fn contains_scope_autoscale(steps: &[Step], target: &ToolInstanceId) -> bool {
    steps.iter().any(|step| match step.kind() {
        StepKind::ToolAction {
            target: step_target,
            action,
            ..
        } => step_target == target && action.as_str() == "autoscale",
        StepKind::For { body, .. } | StepKind::While { body, .. } => {
            contains_scope_autoscale(body, target)
        }
        StepKind::If {
            then_steps,
            else_steps,
            ..
        } => {
            contains_scope_autoscale(then_steps, target)
                || contains_scope_autoscale(else_steps, target)
        }
        _ => false,
    })
}

#[allow(clippy::too_many_arguments)]
fn run_workflow_internal(
    template: &Template,
    execution_mode: ExecutionMode,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    mut on_event: impl FnMut(WorkflowRunEvent),
    mut should_stop_after_iteration: impl FnMut(&StepId) -> bool,
    retain_results: bool,
    scopes_output_folder: Option<&Path>,
    options: RunOptions,
    evidence: &mut RunEvidence,
) -> Result<RunCompletion, WorkflowRunError> {
    let issues = &mut evidence.issues;
    if let Some(csv) = &options.background_csv
        && let Some(id) = &csv.background_id
        && !template.backgrounds().iter().any(|b| &b.id == id)
    {
        return Err(WorkflowRunError::Background(format!(
            "Unknown CSV Background ID {id}"
        )));
    }
    let invalid_files = crate::adapters::serial::send_file_path_errors(template);
    if !invalid_files.is_empty() {
        return Err(WorkflowRunError::Background(format!(
            "Serial Send File preflight failed:\n{}",
            invalid_files.join("\n")
        )));
    }
    let referenced_instances = template
        .referenced_tool_instances()
        .into_iter()
        .filter(|instance| crate::run_preparation::supported_tool(&instance.tool))
        .filter(|instance| !template.is_background_instance(&instance.id))
        .map(|instance| instance.id.clone())
        .collect::<Vec<_>>();
    let referenced_specs = referenced_instances
        .into_iter()
        .map(|instance| {
            let spec =
                launch_specs
                    .get(&instance)
                    .ok_or_else(|| WorkflowRunError::MissingLaunchSpec {
                        instance: instance.clone(),
                    })?;
            Ok((instance, spec))
        })
        .collect::<Result<Vec<_>, WorkflowRunError>>()?;

    // Templates have no Live model ID. Enforce Orchestrator's Keysight-only
    // AutoScale policy against the actual Worker launch, including direct Core runs.
    for (instance, spec) in &referenced_specs {
        let is_scopes = template
            .tool_instances()
            .iter()
            .any(|item| item.id == *instance && item.tool == ToolId::scopes());
        if !is_scopes || !contains_scope_autoscale(template.workflow().steps(), instance) {
            continue;
        }
        let model = spec
            .arguments()
            .windows(2)
            .find(|pair| pair[0] == "--model")
            .and_then(|pair| pair[1].to_str())
            .unwrap_or(match execution_mode {
                ExecutionMode::Simulate => crate::adapters::scopes::DEFAULT_SIMULATED_MODEL_ID,
                ExecutionMode::Live => "",
            });
        if !crate::adapters::scopes::autoscale_supported_model(model) {
            return Err(WorkflowRunError::ScopesSetup {
                instance: instance.clone(),
                detail: format!(
                    "AutoScale is available only for registered Keysight models (Worker model: {model:?})"
                ),
            });
        }
    }

    let mut sessions = Vec::with_capacity(referenced_specs.len());
    let mut loads = HashMap::new();
    let mut waves = HashMap::new();
    for (instance, spec) in referenced_specs {
        if options.workflow_stop.is_requested() {
            break;
        }
        let declared_tool = template
            .tool_instances()
            .iter()
            .find(|item| item.id == instance)
            .map(|item| item.tool.clone())
            .ok_or_else(|| WorkflowRunError::WorkerStartup {
                instance: instance.clone(),
                source: WorkerStartError::InvalidContract("missing Tool instance".into()),
            })?;
        // Already-prepared launches carry the probed Manifest; direct public
        // launch specifications must probe the actual executable before use.
        let manifest_result = match spec.manifest() {
            Some(manifest) => Ok(manifest.clone()),
            None => probe_manifest(spec.executable(), &declared_tool)
                .map(|probe| probe.manifest().clone())
                .map_err(|err| {
                    WorkerStartError::InvalidContract(format!(
                        "Manifest preflight of selected executable failed: {err}"
                    ))
                }),
        };
        let launch_result = manifest_result.and_then(|manifest| {
            crate::background::check_runtime_reuse(spec)
                .map_err(WorkerStartError::InvalidContract)?;
            if manifest.tool_id() != &declared_tool
                || manifest.worker_compatibility() != WorkerCompatibility::Compatible
            {
                return Err(WorkerStartError::InvalidContract(format!(
                    "{} Worker v3 Manifest incompatible",
                    declared_tool
                )));
            }
            crate::adapters::validate_existing_worker_integration(&declared_tool, &manifest)
                .map_err(WorkerStartError::InvalidContract)?;
            if declared_tool == ToolId::wavegen() {
                let mut wave =
                    crate::adapters::wavegen::ForegroundWavegen::prepare(spec, execution_mode)
                        .map_err(WorkerStartError::InvalidContract)?;
                let target = template
                    .tool_instances()
                    .iter()
                    .find(|t| t.id == instance)
                    .expect("referenced Wavegen");
                wave.preflight(target, template.workflow().steps())
                    .map_err(WorkerStartError::InvalidContract)?;
                waves.insert(instance.clone(), wave);
            }
            if declared_tool == ToolId::electronicload() {
                let load = ForegroundLoad::prepare(spec, execution_mode)
                    .map_err(WorkerStartError::InvalidContract)?;
                loads.insert(instance.clone(), load);
            }
            start_worker(&spec.clone().with_manifest(manifest), startup_timeout)
        });
        match launch_result {
            Ok(session) => sessions.push((instance, session)),
            Err(source) => {
                let startup = WorkflowRunError::WorkerStartup { instance, source };
                issues.push(RunIssue::new(RunStage::Execution, startup.to_string()));
                let (cleanup, shutdown) = cleanup_and_shutdown_workers(
                    template,
                    sessions,
                    execution_mode,
                    action_timeout,
                    shutdown_timeout,
                    &mut on_event,
                    issues,
                );
                let error = match cleanup {
                    Some((instance, source)) => WorkflowRunError::SafetyCleanup {
                        instance,
                        prior_failure: Some(startup.to_string()),
                        source,
                    },
                    None => startup,
                };
                return Err(with_output_shutdown_evidence(error, shutdown));
            }
        }
    }

    let session_refs: HashMap<ToolInstanceId, &WorkerSession> = sessions
        .iter()
        .map(|(instance, session)| (instance.clone(), session))
        .collect();
    let setup_result = (|| -> Result<(), WorkflowRunError> {
        for (id, session) in &sessions {
            if options.workflow_stop.is_requested() {
                break;
            }
            if let Some(wave) = waves.get_mut(id) {
                let instance = template
                    .tool_instances()
                    .iter()
                    .find(|item| item.id == *id)
                    .expect("referenced Wavegen");
                wave.setup(session, instance, action_timeout, &options.workflow_stop)
                    .map_err(|detail| WorkflowRunError::WavegenSetup {
                        instance: id.clone(),
                        detail,
                    })?;
                continue;
            }
            if let Some(load) = loads.get_mut(id) {
                let instance = template
                    .tool_instances()
                    .iter()
                    .find(|instance| instance.id == *id)
                    .expect("referenced Electronic Load");
                load.setup(
                    session,
                    instance,
                    template.workflow().steps(),
                    action_timeout,
                    &options.workflow_stop,
                )
                .map_err(|detail| WorkflowRunError::ElectronicLoadSetup {
                    instance: id.clone(),
                    detail,
                })?;
                continue;
            }
            if let Some(instance) = template
                .tool_instances()
                .iter()
                .find(|instance| instance.id == *id && instance.tool == ToolId::scopes())
            {
                crate::adapters::scopes::validate_session(
                    session,
                    execution_mode,
                    &launch_specs[id],
                    action_timeout,
                )
                .and_then(|()| {
                    if options.workflow_stop.is_requested() {
                        return Ok(());
                    }
                    crate::adapters::scopes::apply_setup(
                        session,
                        instance
                            .scopes_setup()
                            .unwrap_or(&crate::scopes_setup::ScopesSetup::default()),
                        action_timeout,
                    )
                })
                .map_err(|detail| WorkflowRunError::ScopesSetup {
                    instance: id.clone(),
                    detail,
                })?;
                continue;
            }
            let Some(protection) = template
                .tool_instances()
                .iter()
                .find(|instance| instance.id == *id && instance.tool == ToolId::powers())
                .and_then(|instance| instance.powers_setup())
                .and_then(|setup| setup.protection.as_ref())
            else {
                continue;
            };
            safe_off_all(session, execution_mode, action_timeout).map_err(|source| {
                WorkflowRunError::ProtectionSetup {
                    instance: id.clone(),
                    detail: format!("pre-run Safe-Off failed: {source}"),
                }
            })?;
            if options.workflow_stop.is_requested() {
                break;
            }
            let tripped = protection_status_all(session, execution_mode, action_timeout).map_err(
                |source| WorkflowRunError::ProtectionSetup {
                    instance: id.clone(),
                    detail: format!("Protection Status failed: {source}"),
                },
            )?;
            if tripped {
                return Err(WorkflowRunError::ProtectionSetup {
                    instance: id.clone(),
                    detail: "Protection is already tripped and must be cleared before running."
                        .into(),
                });
            }
            for record in &protection.channels {
                if options.workflow_stop.is_requested() {
                    break;
                }
                apply_protection_setup(session, record, execution_mode, action_timeout).map_err(
                    |source| WorkflowRunError::ProtectionSetup {
                        instance: id.clone(),
                        detail: format!(
                            "Protection Set failed for channel {}: {source}",
                            record.channel
                        ),
                    },
                )?;
            }
        }
        Ok(())
    })();
    if let Err(error) = setup_result {
        issues.push(RunIssue::new(RunStage::Execution, error.to_string()));
        drop(session_refs);
        let pending = sessions
            .iter()
            .filter_map(|(id, session)| {
                waves
                    .get_mut(id)
                    .map(|wave| wave.cleanup(id, session, action_timeout))
            })
            .collect();
        let (cleanup, mut shutdown) = cleanup_and_shutdown_workers(
            template,
            sessions,
            execution_mode,
            action_timeout,
            shutdown_timeout,
            &mut on_event,
            issues,
        );
        shutdown.finish_waves(pending, &mut on_event, issues);
        let error = match cleanup {
            Some((instance, source)) => WorkflowRunError::SafetyCleanup {
                instance,
                prior_failure: Some(error.to_string()),
                source,
            },
            None => error,
        };
        return Err(with_output_shutdown_evidence(error, shutdown));
    }
    let mut background = crate::background::BackgroundManager::new(
        template,
        launch_specs,
        options.backgrounds,
        options.failure.clone(),
        options.background_csv,
        startup_timeout,
        shutdown_timeout,
        action_timeout,
        options.workflow_stop.clone(),
    );
    let mut reported_failure = None;
    let mut execution = execute_workflow_internal(
        template,
        &session_refs,
        execution_mode,
        action_timeout,
        &mut on_event,
        &mut should_stop_after_iteration,
        retain_results,
        scopes_output_folder,
        options.failure.clone(),
        Some(&mut background),
        options.workflow_stop.clone(),
        &mut loads,
        &mut waves,
    )
    .map(|result| {
        reported_failure = result.reported_failure;
        if retain_results {
            RunCompletion::Full(WorkflowRunResult::new(
                result.executions.unwrap(),
                result.rows.unwrap(),
            ))
        } else {
            RunCompletion::Streaming(WorkflowRunSummary::with_stop(
                result.failure,
                result.stopped,
            ))
        }
    });
    drop(session_refs);

    let execution_failure = match &execution {
        Err(error) => Some(error.to_string()),
        Ok(results) => results.failure(),
    };
    let mut output_failures = Vec::new();
    let mut pending = Vec::new();
    for (id, session) in &sessions {
        if let Some(wave) = waves.get_mut(id) {
            pending.push(wave.cleanup(id, session, action_timeout));
        }
        let Some(load) = loads.get_mut(id) else {
            continue;
        };
        let (off_confirmed, failure) = match load.cleanup(session, action_timeout) {
            Ok(confirmed) => (confirmed, None),
            Err(error) => {
                let message = format!("{id} Electronic Load safety cleanup failed: {error}");
                issues.push(RunIssue::new(RunStage::Cleanup, &message));
                output_failures.push(message);
                (false, Some(error))
            }
        };
        notify_progress(
            &mut on_event,
            WorkflowRunEvent::ElectronicLoadCleanup {
                instance: id.clone(),
                off_confirmed,
                failure,
            },
        );
    }
    let mut stopped =
        matches!(&execution, Ok(RunCompletion::Streaming(summary)) if summary.stopped());
    if execution_failure.is_none()
        && !stopped
        && options.failure.check().is_ok()
        && let Err(error) =
            background.wait_commands(None, std::time::Instant::now() + action_timeout)
    {
        if options.workflow_stop.is_requested() && options.failure.check().is_ok() {
            stopped = true;
            if matches!(execution, Ok(RunCompletion::Streaming(_))) {
                execution = Ok(RunCompletion::Streaming(WorkflowRunSummary::with_stop(
                    None, true,
                )));
            }
        } else {
            options.failure.fail(error);
        }
    }
    let failed = execution_failure.is_some() || options.failure.check().is_err();
    // Wavegen or Load cleanup can overlap the last background writes. The
    // shared failure flag controls shutdown, but cannot tell us whether an
    // asynchronous command was still pending when the writer failed.
    evidence.commands_completed = !stopped && background.interaction.commands_completed();
    let background_cleanup =
        background.cleanup_after_workflow(stopped || failed, stopped && !failed);
    let (cleanup, mut shutdown) = cleanup_and_shutdown_workers(
        template,
        sessions,
        execution_mode,
        action_timeout,
        shutdown_timeout,
        &mut on_event,
        issues,
    );
    shutdown.finish_waves(pending, &mut on_event, issues);
    let shutdown_error = shutdown.other;
    // A failed step may already include its dispatcher's error. Keep the step
    // context and the original stage, without parsing the formatted message.
    let mut causes = options.failure.details_for_final_report();
    if let Some(message) = execution_failure {
        let stage = causes
            .iter()
            .find(|issue| {
                issue.message == message || reported_failure.as_ref() == Some(&issue.message)
            })
            .map_or(RunStage::Execution, |issue| issue.stage);
        causes.retain(|issue| {
            issue.message != message && reported_failure.as_ref() != Some(&issue.message)
        });
        causes.insert(0, RunIssue::new(stage, message));
    }
    if let Err(errors) = &background_cleanup {
        for error in errors {
            if !causes.iter().any(|issue| &issue.message == error)
                && reported_failure.as_ref() != Some(error)
            {
                causes.push(RunIssue::new(RunStage::Cleanup, error));
            }
        }
    }
    let mut prior: Vec<_> = causes.iter().map(|issue| issue.message.clone()).collect();
    issues.splice(..0, causes);
    if !output_failures.is_empty() || !shutdown.outputs.is_empty() {
        let mut failures = prior;
        failures.extend(output_failures);
        if let Some((instance, source)) = cleanup {
            failures.push(
                WorkflowRunError::SafetyCleanup {
                    instance,
                    source,
                    prior_failure: None,
                }
                .to_string(),
            );
        }
        failures.extend(shutdown_error.map(|error| error.to_string()));
        failures.extend(shutdown.outputs);
        return Err(output_cleanup_error(failures, shutdown.wavegen_failed));
    }
    if let Some((instance, source)) = cleanup {
        prior.extend(shutdown_error.map(|e| e.to_string()));
        return Err(WorkflowRunError::SafetyCleanup {
            instance,
            prior_failure: (!prior.is_empty()).then(|| prior.join("\n")),
            source,
        });
    }
    if !prior.is_empty()
        && let Some(error) = shutdown_error
    {
        prior.push(error.to_string());
        return Err(WorkflowRunError::Multiple(prior));
    }
    if options.failure.check().is_err() || background_cleanup.is_err() {
        return Err(WorkflowRunError::Background(prior.join("; ")));
    }
    match (execution, shutdown_error) {
        (Err(error), _) => Err(WorkflowRunError::WorkflowExecution(error)),
        (Ok(_), Some(error)) => Err(error),
        (Ok(results), None) => Ok(results),
    }
}

fn step_execution_failure(result: &crate::workflow::StepExecution) -> Option<String> {
    match result.outcome() {
        StepOutcome::Failed { message } => Some(match result.for_iteration() {
            Some(iteration) => format!(
                "step {} (For {} iteration {}) failed: {message}",
                result.step_id(),
                iteration.for_step_id(),
                iteration.iteration_index(),
            ),
            None => match result.while_iteration() {
                Some(iteration) => format!(
                    "step {} (While {} iteration {}) failed: {message}",
                    result.step_id(),
                    iteration.while_step_id(),
                    iteration.iteration_index()
                ),
                None => format!("step {} failed: {message}", result.step_id()),
            },
        }),
        _ => None,
    }
}

/// Runs a workflow while managing its referenced supported simulate Workers.
pub fn run_simulated_workflow(
    template: &Template,
    launch_specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
    startup_timeout: Duration,
    action_timeout: Duration,
    shutdown_timeout: Duration,
) -> Result<WorkflowRunResult, WorkflowRunError> {
    run_workflow(
        template,
        ExecutionMode::Simulate,
        launch_specs,
        startup_timeout,
        action_timeout,
        shutdown_timeout,
    )
}

type PowersCleanupFailure = (ToolInstanceId, PowersActionError);

#[derive(Default)]
struct WorkerShutdownFailures {
    other: Option<WorkflowRunError>,
    outputs: Vec<String>,
    wavegen_failed: bool,
}

impl WorkerShutdownFailures {
    fn finish_waves(
        &mut self,
        pending: Vec<crate::adapters::wavegen::PendingCleanup>,
        on_event: &mut impl FnMut(WorkflowRunEvent),
        issues: &mut Vec<RunIssue>,
    ) {
        for report in pending {
            for event in report.finish() {
                if let WorkflowRunEvent::WavegenCleanup {
                    failure: Some(error),
                    ..
                } = &event
                {
                    issues.push(RunIssue::new(RunStage::Cleanup, error));
                    self.wavegen_failed = true;
                    self.outputs.push(error.clone());
                }
                notify_progress(on_event, event);
            }
        }
    }
}

fn output_cleanup_error(failures: Vec<String>, wavegen_failed: bool) -> WorkflowRunError {
    if wavegen_failed {
        WorkflowRunError::WavegenCleanup(failures)
    } else {
        WorkflowRunError::ElectronicLoadCleanup(failures)
    }
}

fn with_output_shutdown_evidence(
    error: WorkflowRunError,
    shutdown: WorkerShutdownFailures,
) -> WorkflowRunError {
    if shutdown.outputs.is_empty() {
        return match shutdown.other {
            Some(other) => WorkflowRunError::Multiple(vec![error.to_string(), other.to_string()]),
            None => error,
        };
    }
    output_cleanup_error(
        std::iter::once(error.to_string())
            .chain(shutdown.other.map(|other| other.to_string()))
            .chain(shutdown.outputs)
            .collect(),
        shutdown.wavegen_failed,
    )
}

fn cleanup_and_shutdown_workers(
    template: &Template,
    sessions: Vec<(ToolInstanceId, WorkerSession)>,
    execution_mode: ExecutionMode,
    action_timeout: Duration,
    shutdown_timeout: Duration,
    on_event: &mut impl FnMut(WorkflowRunEvent),
    issues: &mut Vec<RunIssue>,
) -> (Option<PowersCleanupFailure>, WorkerShutdownFailures) {
    let mut first_error = None;
    let mut additional_errors = Vec::new();
    let mut events = Vec::new();
    for (id, session) in &sessions {
        if !template
            .tool_instances()
            .iter()
            .any(|instance| &instance.id == id && instance.tool == ToolId::powers())
        {
            continue;
        }
        let (result, failure) = match safe_off_all(session, execution_mode, action_timeout) {
            Ok(result) => (Some(result), None),
            Err(error) => {
                let failure = error.to_string();
                issues.push(RunIssue::new(
                    RunStage::Cleanup,
                    format!("{id} Power safety cleanup failed: {failure}"),
                ));
                let result = match &error {
                    PowersActionError::SafeOffFailed {
                        readback: Some(readback),
                        ..
                    } => Some(PowersSafeOffResult::Live(readback.as_ref().clone())),
                    _ => None,
                };
                if first_error.is_none() {
                    first_error = Some((id.clone(), error));
                } else {
                    additional_errors.push(format!("{id} Powers safety cleanup failed: {failure}"));
                }
                (result, Some(failure))
            }
        };
        events.push(WorkflowRunEvent::PowersCleanup {
            instance: id.clone(),
            result,
            failure,
        });
    }
    let mut shutdown_error = shutdown_workers(template, sessions, shutdown_timeout, issues);
    if !additional_errors.is_empty() {
        additional_errors.extend(shutdown_error.other.take().map(|error| error.to_string()));
        shutdown_error.other = Some(WorkflowRunError::Multiple(additional_errors));
    }
    for event in events {
        notify_progress(on_event, event);
    }
    (first_error, shutdown_error)
}

fn shutdown_workers(
    template: &Template,
    sessions: Vec<(ToolInstanceId, WorkerSession)>,
    shutdown_timeout: Duration,
    issues: &mut Vec<RunIssue>,
) -> WorkerShutdownFailures {
    let mut failures = WorkerShutdownFailures::default();
    for (instance, session) in sessions {
        let tool = template
            .tool_instances()
            .iter()
            .find(|item| item.id == instance)
            .map(|item| item.tool.as_str());
        let error = match session.shutdown(shutdown_timeout) {
            Ok(status) if status.success() => continue,
            Ok(status) => WorkflowRunError::WorkerExit { instance, status },
            Err(source) => WorkflowRunError::WorkerShutdown { instance, source },
        };
        issues.push(RunIssue::new(RunStage::Shutdown, error.to_string()));
        if matches!(tool, Some("electronicload" | "wavegen")) {
            failures.wavegen_failed |= tool == Some("wavegen");
            failures.outputs.push(error.to_string());
        } else {
            failures.other = Some(match failures.other.take() {
                None => error,
                Some(prior) => {
                    WorkflowRunError::Multiple(vec![prior.to_string(), error.to_string()])
                }
            });
        }
    }

    failures
}

/// Errors produced while managing a workflow run.
#[derive(Debug)]
pub enum WorkflowRunError {
    Multiple(Vec<String>),
    Background(String),
    WavegenSetup {
        instance: ToolInstanceId,
        detail: String,
    },
    ElectronicLoadSetup {
        instance: ToolInstanceId,
        detail: String,
    },
    ElectronicLoadCleanup(Vec<String>),
    WavegenCleanup(Vec<String>),
    ScopesSetup {
        instance: ToolInstanceId,
        detail: String,
    },
    ProtectionSetup {
        instance: ToolInstanceId,
        detail: String,
    },
    SafetyCleanup {
        instance: ToolInstanceId,
        prior_failure: Option<String>,
        source: PowersActionError,
    },
    MissingLaunchSpec {
        instance: ToolInstanceId,
    },
    WorkerStartup {
        instance: ToolInstanceId,
        source: WorkerStartError,
    },
    WorkflowExecution(WorkflowExecutionError),
    WorkerShutdown {
        instance: ToolInstanceId,
        source: WorkerShutdownError,
    },
    WorkerExit {
        instance: ToolInstanceId,
        status: ExitStatus,
    },
}

impl fmt::Display for WorkflowRunError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Background(message) => formatter.write_str(message),
            Self::WavegenSetup { instance, detail } => {
                write!(formatter, "{instance} Wavegen setup failed: {detail}")
            }
            Self::ElectronicLoadSetup { instance, detail } => write!(
                formatter,
                "{instance} Electronic Load Setup failed: {detail}"
            ),
            Self::Multiple(failures)
            | Self::ElectronicLoadCleanup(failures)
            | Self::WavegenCleanup(failures) => formatter.write_str(&failures.join("\n")),
            Self::ScopesSetup { instance, detail } => {
                write!(formatter, "{instance} Scopes Setup failed: {detail}")
            }
            Self::ProtectionSetup { instance, detail } => write!(
                formatter,
                "{instance} Powers Protection Setup failed: {detail}"
            ),
            Self::SafetyCleanup {
                instance,
                prior_failure,
                source,
            } => {
                if let Some(prior) = prior_failure {
                    write!(formatter, "{prior}; ")?;
                }
                write!(
                    formatter,
                    "{instance} Power safety cleanup failed: {source}"
                )
            }
            Self::MissingLaunchSpec { instance } => {
                write!(
                    formatter,
                    "missing Worker launch spec for instance {instance}"
                )
            }
            Self::WorkerStartup { instance, source } => {
                write!(formatter, "{instance} Worker startup failed: {source}")
            }
            Self::WorkflowExecution(error) => {
                write!(formatter, "workflow execution failed: {error}")
            }
            Self::WorkerShutdown { instance, source } => {
                write!(formatter, "{instance} Worker shutdown failed: {source}")
            }
            Self::WorkerExit { instance, status } => {
                write!(formatter, "{instance} Worker exited with {status}")
            }
        }
    }
}

impl Error for WorkflowRunError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ProtectionSetup { .. }
            | Self::ScopesSetup { .. }
            | Self::Background(_)
            | Self::WavegenSetup { .. }
            | Self::ElectronicLoadSetup { .. }
            | Self::ElectronicLoadCleanup(_)
            | Self::Multiple(_)
            | Self::WavegenCleanup(_) => None,
            Self::WorkerStartup { source, .. } => Some(source),
            Self::WorkflowExecution(source) => Some(source),
            Self::WorkerShutdown { source, .. } => Some(source),
            Self::SafetyCleanup { source, .. } => Some(source),
            Self::MissingLaunchSpec { .. } | Self::WorkerExit { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashMap, time::Duration};

    use super::{ExecutionMode, WorkflowRunError, run_workflow};
    use crate::{
        tool_instance::ToolInstanceId,
        workflow::{ActionId, Step, StepId, StepKind, StepOutcome, Workflow},
    };

    #[test]
    fn execution_mode_wire_values_are_strict_and_lowercase() {
        assert_eq!(
            serde_json::from_str::<ExecutionMode>(r#""simulate""#).unwrap(),
            ExecutionMode::Simulate
        );
        assert_eq!(
            serde_json::from_str::<ExecutionMode>(r#""live""#).unwrap(),
            ExecutionMode::Live
        );
        for invalid in [r#""Simulation""#, r#""LIVE""#, r#""unknown""#] {
            assert!(serde_json::from_str::<ExecutionMode>(invalid).is_err());
        }
    }

    #[test]
    fn simulate_mode_runs_workerless_workflow() {
        let workflow = Workflow::new(vec![Step::new(
            StepId::new("wait-1").unwrap(),
            StepKind::Wait { duration_ms: 0 },
        )])
        .unwrap();

        let run = run_workflow(
            &test_template(&workflow),
            ExecutionMode::Simulate,
            &HashMap::new(),
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .unwrap();
        let results = run.step_executions();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].step_id().as_str(), "wait-1");
        assert_eq!(run.result_rows().len(), 1);
        assert!(run.result_rows()[0].outputs().is_empty());
        assert!(run.result_rows()[0].for_iteration().is_none());
        assert!(matches!(
            results[0].outcome(),
            StepOutcome::Succeeded { .. }
        ));
    }

    #[test]
    fn observer_panic_does_not_interrupt_workerless_run() {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("first").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            ),
            Step::new(
                StepId::new("later").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            ),
        ])
        .unwrap();
        let template = test_template(&workflow);
        let expected = run_workflow(
            &template,
            ExecutionMode::Simulate,
            &HashMap::new(),
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .unwrap();
        let mut observed = 0;
        let actual = super::run_workflow_with_events(
            &template,
            ExecutionMode::Simulate,
            &HashMap::new(),
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(5),
            |_| {
                observed += 1;
                panic!("observer unavailable");
            },
        )
        .unwrap();
        assert_eq!(actual, expected);
        assert_eq!(observed, 3);
    }

    #[test]
    fn scopes_autoscale_direct_core_run_rejects_tektronix_before_startup() {
        let mut value = serde_json::json!({
            "name":"Scope AutoScale policy",
            "tool_instances":[{"id":"scopes-1","tool":"scopes","setup":{}}],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[{"type":"tool-action","id":"autoscale",
                "target":"scopes-1","action":"autoscale","arguments":{}}]}
        });
        let autoscale = value["workflow"]["steps"][0].clone();
        let cases = [
            ("root", value["workflow"]["steps"].clone()),
            (
                "if-then-for",
                serde_json::json!([{
                    "type":"if","id":"branch",
                    "left":{"source":"literal","value":true},"operator":"equal",
                    "right":{"source":"literal","value":true},
                    "then_steps":[{
                        "type":"for","id":"repeat","variable":"index",
                        "range":{"start":"1","stop":"1","step":"1"},
                        "steps":[autoscale.clone()]
                    }],
                    "else_steps":[]
                }]),
            ),
            (
                "if-else-while",
                serde_json::json!([{
                    "type":"if","id":"branch",
                    "left":{"source":"literal","value":false},"operator":"equal",
                    "right":{"source":"literal","value":true},
                    "then_steps":[],
                    "else_steps":[{
                        "type":"while","id":"repeat","max_iterations":1,
                        "left":{"source":"literal","value":0},"operator":"less-than",
                        "right":{"source":"literal","value":1},
                        "steps":[autoscale]
                    }]
                }]),
            ),
        ];
        let mut specs = HashMap::new();
        specs.insert(
            ToolInstanceId::new("scopes-1").unwrap(),
            crate::worker::WorkerLaunchSpec::new(
                "unavailable-scopes",
                ["worker", "--simulate", "--model", "tektronix-tbs2074"],
            ),
        );
        for (case, steps) in cases {
            value["workflow"]["steps"] = steps;
            let template = crate::template::Template::from_json_str(&value.to_string()).unwrap();
            for mode in [ExecutionMode::Simulate, ExecutionMode::Live] {
                let error = run_workflow(
                    &template,
                    mode,
                    &specs,
                    Duration::from_secs(1),
                    Duration::from_secs(1),
                    Duration::from_secs(1),
                )
                .unwrap_err();
                assert!(
                    error.to_string().contains("registered Keysight"),
                    "{case}: {error}"
                );
            }
        }
    }

    #[test]
    fn live_mode_requires_referenced_launch_specs() {
        let workflow = Workflow::new(vec![Step::new(
            StepId::new("power-set-1").unwrap(),
            StepKind::ToolAction {
                target: ToolInstanceId::new("powers-1").unwrap(),
                action: ActionId::new("set-output").unwrap(),
                arguments: serde_json::json!({ "channel": 1, "voltage": 5.0 }),
                bindings: Default::default(),
            },
        )])
        .unwrap();

        let error = run_workflow(
            &test_template(&workflow),
            ExecutionMode::Live,
            &HashMap::new(),
            Duration::from_secs(5),
            Duration::from_secs(5),
            Duration::from_secs(5),
        )
        .unwrap_err();

        assert!(matches!(error, WorkflowRunError::MissingLaunchSpec { .. }));
        assert!(error.to_string().contains("missing Worker launch spec"));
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
