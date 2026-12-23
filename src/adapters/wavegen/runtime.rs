use super::*;
use crate::{
    run::WorkflowStop,
    tool_instance::{ToolInstance, ToolSetup},
    worker::WorkerSession,
    workflow::{Step, StepKind, WorkflowRunEvent},
};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};

#[derive(Default)]
struct Controls {
    main: [bool; 2],
    sync: bool,
    writes: bool,
}

impl Controls {
    fn scan(instance: &ToolInstance, steps: &[Step], mut check: impl FnMut(&str, &Value)) -> Self {
        let mut controls = Self::default();
        if let ToolSetup::Wavegen(setup) = &instance.setup {
            for args in setup.channels() {
                check("set-output", args);
                controls.include("set-output", args);
            }
        }
        controls.visit(&instance.id, steps, &mut check);
        controls
    }

    fn visit(&mut self, id: &ToolInstanceId, steps: &[Step], check: &mut impl FnMut(&str, &Value)) {
        for step in steps {
            match step.kind() {
                StepKind::ToolAction {
                    target,
                    action,
                    arguments,
                    bindings,
                } if target == id => {
                    self.include(action.as_str(), arguments);
                    if bindings.is_empty() {
                        check(action.as_str(), arguments);
                    } else {
                        let mut fixed = arguments.clone();
                        if let Some(fields) = fixed.as_object_mut() {
                            fields.retain(|key, _| !bindings.contains_key(key));
                        }
                        check(action.as_str(), &fixed);
                    }
                }
                StepKind::For { body, .. } | StepKind::While { body, .. } => {
                    self.visit(id, body, check)
                }
                StepKind::If {
                    then_steps,
                    else_steps,
                    ..
                } => {
                    self.visit(id, then_steps, check);
                    self.visit(id, else_steps, check);
                }
                _ => {}
            }
        }
    }

    fn include(&mut self, action: &str, args: &Value) {
        match action {
            "readback" | "status" => return,
            "sync-on" | "sync-off" | "set-sync" => self.sync = true,
            "trigger" | "phase-sync" => self.main = [true; 2],
            _ => match args["channel"].as_u64() {
                Some(1) => self.main[0] = true,
                Some(2) => self.main[1] = true,
                _ => self.main = [true; 2],
            },
        }
        self.writes |= !matches!(action, "output-off" | "sync-off");
    }
}

/// The application calls this only for the Live Run the operator confirmed.
pub fn authorize_live_writes(spec: &mut WorkerLaunchSpec, instance: &ToolInstance, steps: &[Step]) {
    if spec
        .per_command_context()
        .is_some_and(|c| c["mode"] == "live")
        && Controls::scan(instance, steps, |_, _| {}).writes
    {
        spec.add_argument("--allow-output-writes");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Responsibility {
    None,
    NeedsOff,
    Unconfirmed,
}

struct LiveConnection {
    resource: String,
    backend: &'static str,
    transport: &'static str,
    serial: Option<String>,
}

impl LiveConnection {
    fn matches(&mut self, cmd: &str, result: &Value) -> bool {
        if result["backend"] != self.backend
            || result["transport"] != self.transport
            || result["resource"] != self.resource
        {
            return false;
        }
        let serial = &result["identity"]["serial"];
        // Joint operations carry a compact identity. Check every supplied serial.
        if let Some(known) = &self.serial {
            if cmd == "identify" || !serial.is_null() {
                return serial == known;
            }
        } else if cmd == "identify" {
            self.serial = serial.as_str().map(str::to_owned);
        }
        serial.is_null() || serial.is_string()
    }
}

pub(crate) struct ForegroundWavegen {
    mode: ExecutionMode,
    context: Value,
    caps: Value,
    controls: Controls,
    connection: Option<LiveConnection>,
    // Keep the last confirmed OFF and subsequent writes that might contradict it.
    output_jobs: [Vec<String>; 3],
    // CH1, CH2 and the instrument-wide Sync connector.
    outputs: [Responsibility; 3],
    synchronized: bool,
    last_terminal: Option<Value>,
}

impl ForegroundWavegen {
    pub(crate) fn prepare(spec: &WorkerLaunchSpec, mode: ExecutionMode) -> Result<Self, String> {
        let context = spec
            .per_command_context()
            .ok_or("Missing Wavegen context")?;
        let arg = |key: &str| {
            spec.arguments()
                .windows(2)
                .find(|p| p[0] == key)
                .and_then(|p| p[1].to_str())
        };
        if context["mode"] != mode.to_string() || arg("--mode") != Some(mode.to_string().as_str()) {
            return Err("Wavegen mode mismatch".into());
        }
        let (model, connection) = if mode == ExecutionMode::Live {
            let model = context["expected_model_id"]
                .as_str()
                .ok_or("Missing Wavegen model guard")?;
            let backend = match arg("--backend") {
                Some("system") => VisaBackend::System,
                Some("@py") => VisaBackend::Py,
                _ => return Err("Invalid Wavegen backend".into()),
            };
            let resource = arg("--resource").ok_or("Missing Wavegen resource")?;
            (
                model,
                Some(LiveConnection {
                    resource: resource.into(),
                    backend: backend_name(backend),
                    transport: transport(resource, backend, Some(model))?,
                    serial: spec.expected_serial.clone(),
                }),
            )
        } else {
            let model = context["planning_model_id"]
                .as_str()
                .ok_or("Missing Wavegen simulation model")?;
            let model =
                crate::simulation_model::resolve("wavegen", Some(model))?.expect("Wavegen model");
            (model.id, None)
        };
        Ok(Self {
            mode,
            context: context.clone(),
            caps: capabilities(spec.executable(), model)?,
            controls: Controls::default(),
            connection,
            output_jobs: Default::default(),
            outputs: [Responsibility::None; 3],
            synchronized: true,
            last_terminal: None,
        })
    }

    fn channel_count(&self) -> usize {
        self.caps["capabilities"]["channel_count"].as_u64().unwrap() as usize
    }

    pub(crate) fn preflight(
        &mut self,
        instance: &ToolInstance,
        steps: &[Step],
    ) -> Result<(), String> {
        let mut checked = Ok(());
        self.controls = Controls::scan(instance, steps, |action, args| {
            if checked.is_ok() {
                checked = validate_capability(action, args, &self.caps, self.mode);
            }
        });
        checked
    }

    pub(crate) fn setup(
        &mut self,
        session: &WorkerSession,
        instance: &ToolInstance,
        timeout: Duration,
        stop: &WorkflowStop,
    ) -> Result<(), String> {
        session
            .job_tracker()
            .lock()
            .map_err(|_| "poisoned Job Tracker")?
            .require_matching_job_evidence();
        self.submit(session, "identify", &json!({}), timeout)?;
        for (i, controlled) in self
            .controls
            .main
            .into_iter()
            .take(self.channel_count())
            .enumerate()
        {
            if controlled && !stop.is_requested() {
                let status = self.submit(session, "status", &json!({"channel":i+1}), timeout)?;
                if status["output_state"] != "off" {
                    return Err(format!("Wavegen CH{} control requires initial OFF", i + 1));
                }
            }
        }
        if self.controls.sync
            && !stop.is_requested()
            && self.submit(session, "readback-sync", &json!({}), timeout)?["settings"]["sync_state"]
                != "off"
        {
            return Err("Wavegen Sync control requires initial OFF".into());
        }
        if let ToolSetup::Wavegen(setup) = &instance.setup {
            for args in setup.channels() {
                if stop.is_requested() {
                    break;
                }
                self.action(session, "set-output", args, timeout)?;
            }
        }
        Ok(())
    }

    pub(crate) fn action(
        &mut self,
        session: &WorkerSession,
        action: &str,
        args: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        let (cmd, request) = actions::request(action, args, self.mode == ExecutionMode::Live)?;
        validate_capability(action, args, &self.caps, self.mode)?;
        self.submit(session, &cmd, &request, timeout)
    }

    fn submit(
        &mut self,
        session: &WorkerSession,
        cmd: &str,
        args: &Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        static NEXT_JOB: AtomicU64 = AtomicU64::new(1);
        if !self.synchronized || !session.supports_async_command(cmd) {
            return Err(format!("Wavegen Worker unavailable for {cmd}"));
        }
        let deadline = Instant::now() + timeout;
        // HTTP may have confirmed the previous job ahead of JSONL. Consume
        // already queued evidence before allowing another instrument command.
        self.synchronized = false;
        loop {
            if Instant::now() >= deadline {
                return Err("Wavegen action deadline expired before submission".into());
            }
            match session.recv_event(Duration::ZERO) {
                Err(crate::worker::WorkerEventError::Timeout(_)) => break,
                Err(error) => return Err(error.to_string()),
                Ok(event)
                    if event["event"] == "summary"
                        || event["fatal"] == true
                        || (event["event"] == "status"
                            && (event["worker_state"] != "running"
                                || !event["fatal_error"].is_null())) =>
                {
                    return Err(format!("Wavegen Worker unavailable: {event}"));
                }
                Ok(_) => {}
            }
        }
        let targets: &[usize] = match cmd {
            "sync-output" => &[2],
            "output" if args["channel"] == "all" => &[0, 1],
            "output" if args["channel"] == 2 => &[1],
            "output" => &[0],
            _ => &[],
        };
        let on = args["enabled"] == true || args["state"] == "on";
        let job_id = format!("wavegen-{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed));
        // A configuration may report unexpected ON even when its terminal
        // arrives only during shutdown, or the idle check subsequently fails.
        if cmd.starts_with("configure-") {
            let index = match cmd {
                "configure-sync" => 2,
                _ if args["channel"] == 2 => 1,
                _ => 0,
            };
            self.output_jobs[index].push(job_id.clone());
        }
        let prior = self.outputs;
        for &i in targets {
            self.outputs[i] = if on {
                self.output_jobs[i].push(job_id.clone());
                Responsibility::NeedsOff
            } else {
                Responsibility::Unconfirmed
            };
        }
        // No further instrument commands until admission, terminal and idle agree.
        let mut rejection = None;
        let terminal = match session.run_async_job_with_rejection(
            cmd,
            args,
            Some(self.context.clone()),
            &job_id,
            deadline.saturating_duration_since(Instant::now()),
            |status, reply| rejection = Some((status, reply.clone())),
        ) {
            Ok(t) => t,
            Err(error) => {
                if let Some((status, reply)) = rejection {
                    // HTTP 500 and a mismatched kind say nothing about execution.
                    if matches!(status, 400 | 409 | 429) && reply["kind"] == "async_job" {
                        session
                            .job_tracker()
                            .lock()
                            .map_err(|_| "poisoned Job Tracker")?
                            .rejected(&job_id)?;
                        // A busy or stopping Worker cannot take cleanup commands.
                        // Still check for an active_job contradicting the rejection.
                        let check_until = if status == 400 {
                            deadline
                        } else {
                            deadline.min(Instant::now() + Duration::from_millis(300))
                        };
                        let idle = super::super::wait_idle(
                            session,
                            self.last_terminal.as_ref(),
                            check_until,
                        );
                        self.synchronized = status == 400 && idle.is_ok();
                        if on
                            && session
                                .job_tracker()
                                .lock()
                                .map_err(|_| "poisoned Job Tracker")?
                                .job(&job_id)
                                .is_some_and(|job| job.conflicts().is_empty())
                        {
                            // Keep the Job ID for any late JSONL admission evidence.
                            self.outputs = prior;
                        }
                    }
                    return Err(format!("{error}. Wavegen rejection: {}", reply["error"]));
                }
                return Err(error);
            }
        };
        super::super::wait_idle(session, Some(&terminal), deadline)
            .map_err(|e| format!("{e} after {cmd}: {terminal}"))?;
        self.last_terminal = Some(terminal);
        let terminal = self.last_terminal.as_ref().unwrap();
        if terminal["state"] != "succeeded" || terminal["ok"] != true {
            let error = &terminal["error"];
            self.synchronized = matches!(
                error["code"].as_str(),
                Some("waveform_parameter_error" | "waveform_verification_error")
            ) && error["details"]["domain_error"]
                .get("cleanup_errors")
                .is_none();
            if terminal["state"] == "cancelled" && error.is_null() {
                return Err(format!("Wavegen {cmd} cancelled"));
            }
            return Err(format!("Wavegen {cmd} failed: {error}"));
        }
        let result = &terminal["result"];
        if result["identity"]["canonical_model_id"] != self.caps["model"]["model_id"]
            || result
                .get("canonical_model_id")
                .is_some_and(|id| id != &self.caps["model"]["model_id"])
            || self
                .connection
                .as_mut()
                .is_some_and(|c| !c.matches(cmd, result))
        {
            return Err(format!(
                "Wavegen {cmd} missing or mismatched model/connection evidence. Check the resource and serial, then identify again."
            ));
        }
        self.synchronized = true;
        let state = if on { "on" } else { "off" };
        if !super::results::valid_result(cmd, args, result, self.channel_count()) {
            return Err(format!(
                "Malformed or unconfirmed Wavegen {cmd} result: {result}"
            ));
        }
        let mut confirmed = true;
        for &i in targets {
            let matches = if i == 2 {
                result["sync_state"] == state && result["readback_verified"] == true
            } else if args["channel"] == "all" {
                result["channel"] == "all" && result["output_states"][(i + 1).to_string()] == state
            } else {
                result["channel"] == args["channel"] && result["output_state"] == state
            };
            if !matches {
                confirmed = false;
            } else if !on {
                self.outputs[i] = Responsibility::None;
                self.output_jobs[i].clear();
                self.output_jobs[i].push(job_id.clone());
            }
        }
        if !confirmed {
            return Err(format!(
                "Malformed or unconfirmed Wavegen {cmd} result: {result}"
            ));
        }
        Ok(result.clone())
    }

    pub(crate) fn cleanup(
        &mut self,
        id: &ToolInstanceId,
        session: &WorkerSession,
        timeout: Duration,
    ) -> PendingCleanup {
        let mut events = Vec::new();
        for (i, name) in ["CH1", "CH2", "Sync"].iter().enumerate() {
            if i == 1 && self.channel_count() == 1 {
                continue;
            }
            let result = match self.outputs[i] {
                Responsibility::None => Ok(false),
                Responsibility::NeedsOff if self.synchronized => {
                    let deadline = Instant::now() + timeout;
                    super::super::wait_idle(session, self.last_terminal.as_ref(), deadline)
                        .inspect_err(|_| self.synchronized = false)
                        .and_then(|()| {
                            let remaining = deadline.saturating_duration_since(Instant::now());
                            if i == 2 {
                                self.submit(
                                    session,
                                    "sync-output",
                                    &json!({"state":"off"}),
                                    remaining,
                                )
                            } else {
                                self.submit(
                                    session,
                                    "output",
                                    &json!({"channel":i+1,"enabled":false}),
                                    remaining,
                                )
                            }
                        })
                        .map(|_| true)
                }
                _ => Err("Admission, communication or OFF evidence is uncertain".into()),
            };
            events.push((std::mem::take(&mut self.output_jobs[i]), *name, result));
        }
        PendingCleanup {
            instance: id.clone(),
            jobs: session.shared_job_tracker(),
            events,
        }
    }
}

// OFF commands run before Worker Stop. Publish their verdicts only once the
// JSONL stream has been drained, including late repeats of HTTP last_job.
pub(crate) struct PendingCleanup {
    instance: ToolInstanceId,
    jobs: std::sync::Arc<std::sync::Mutex<crate::common_job::JobTracker>>,
    events: Vec<(Vec<String>, &'static str, Result<bool, String>)>,
}

impl PendingCleanup {
    pub(crate) fn finish(self) -> Vec<WorkflowRunEvent> {
        let jobs = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        self.events
            .into_iter()
            .map(|(job_ids, name, mut result)| {
                for job in job_ids.iter().filter_map(|id| jobs.job(id)) {
                    if result.is_err() {
                        break;
                    }
                    if !job.conflicts().is_empty() {
                        result = Err(format!(
                            "Contradictory Worker evidence: {}",
                            job.conflicts().join("; ")
                        ));
                    } else if let Some(t) = job.terminal()
                        && t.command.starts_with("configure-")
                        && t.result[if t.command == "configure-sync" {
                            "sync_state"
                        } else {
                            "output_state"
                        }] == "on"
                    {
                        result = Err(format!("{} unexpectedly reported ON", t.command));
                    }
                }
                WorkflowRunEvent::WavegenCleanup {
                    instance: self.instance.clone(),
                    output: name.to_string(),
                    off_confirmed: result == Ok(true),
                    failure: result.err().map(|e| {
                        format!(
                            "{} {name} OFF unconfirmed. Check the physical output. {e}",
                            self.instance
                        )
                    }),
                }
            })
            .collect()
    }
}

pub fn run_worker_smoke(
    executable: &Path,
    startup: Duration,
    timeout: Duration,
    shutdown: Duration,
) -> Result<(), String> {
    let manifest = super::super::probe_existing_worker_integration(executable, &ToolId::wavegen())?;
    let spec = launch_spec(executable, None).with_manifest(manifest);
    let mut wave = ForegroundWavegen::prepare(&spec, ExecutionMode::Simulate)?;
    let session = crate::worker::start_worker(&spec, startup).map_err(|e| e.to_string())?;
    let result = wave
        .submit(&session, "identify", &json!({}), timeout)
        .and_then(|_| wave.submit(&session, "status", &json!({"channel":1}), timeout));
    let stopped = session
        .shutdown(shutdown)
        .map_err(|e| e.to_string())
        .and_then(|s| {
            if s.success() {
                Ok(())
            } else {
                Err(format!("Worker exited with {s}"))
            }
        });
    match (result, stopped) {
        (Err(e), Err(stop)) => Err(format!("{e}. Worker shutdown: {stop}")),
        (Err(e), _) => Err(e),
        (_, stop) => stop,
    }
}
