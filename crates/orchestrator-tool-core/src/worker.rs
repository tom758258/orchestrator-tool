use std::{
    collections::VecDeque,
    error::Error,
    ffi::OsString,
    fmt,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{ChildStderr, ChildStdout, ExitStatus},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    common_job::{JobObservation, JobTracker},
    common_v3::{self, LocalOrigin},
    manifest::{ToolManifest, supports_worker_schema_version},
    process::{ManagedProcess, spawn_with_piped_stdio},
    worker_http::{WorkerClient, WorkerHttpError},
};

const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(10);
const SHUTDOWN_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Generic launch details for an external Worker process.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerLaunchSpec {
    executable: PathBuf,
    arguments: Vec<OsString>,
    manifest: Option<ToolManifest>,
    bounded_events: bool,
    per_command_context: Option<Value>,
    pub(crate) powers_simulation_channels: Option<Vec<u32>>,
    versioned_stop_body: bool,
    pub(crate) expected_serial: Option<String>,
}

impl WorkerLaunchSpec {
    /// Creates a Worker launch specification.
    pub fn new<I, S>(executable: impl Into<PathBuf>, arguments: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<OsString>,
    {
        Self {
            executable: executable.into(),
            arguments: arguments.into_iter().map(Into::into).collect(),
            manifest: None,
            bounded_events: false,
            per_command_context: None,
            powers_simulation_channels: None,
            versioned_stop_body: false,
            expected_serial: None,
        }
    }

    /// Bind the validated Manifest from the selected executable to this launch.
    pub fn with_manifest(mut self, manifest: ToolManifest) -> Self {
        self.manifest = Some(manifest);
        self
    }

    pub fn manifest(&self) -> Option<&ToolManifest> {
        self.manifest.as_ref()
    }

    pub(crate) fn with_per_command_context(mut self, context: Value) -> Self {
        self.per_command_context = Some(context);
        self
    }

    pub(crate) fn with_versioned_stop_body(mut self) -> Self {
        self.versioned_stop_body = true;
        self
    }

    pub(crate) fn per_command_context(&self) -> Option<&Value> {
        self.per_command_context.as_ref()
    }

    pub(crate) fn add_argument(&mut self, argument: impl Into<OsString>) {
        self.arguments.push(argument.into());
    }

    /// Background dispatchers consume continuously; overflow is a fatal error.
    pub fn with_bounded_events(mut self) -> Self {
        self.bounded_events = true;
        self
    }

    /// Returns the Worker executable path.
    pub fn executable(&self) -> &Path {
        &self.executable
    }

    /// Returns the operating system arguments passed to the Worker.
    pub fn arguments(&self) -> &[OsString] {
        &self.arguments
    }
}

#[derive(Deserialize)]
struct RawWorkerEvent {
    event: String,
}

#[derive(Deserialize)]
struct RawWorkerReady {
    schema_version: u32,
    run_id: String,
    status_url: String,
    command_url: String,
    stop_url: String,
    #[serde(default)]
    cancel_url: Option<String>,
    features: Value,
    #[serde(default)]
    stream: Option<Value>,
}

/// Validated Common Worker ready information.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerReady {
    /// Original observation for domain adapters to check tool-specific fields.
    pub(crate) original: Arc<Value>,
    schema_version: u32,
    run_id: String,
    status_url: String,
    command_url: String,
    stop_url: String,
    cancel_url: Option<String>,
    features: Value,
    stream: Option<Value>,
    origin: LocalOrigin,
}

impl WorkerReady {
    /// Returns the Common Worker schema version.
    pub fn schema_version(&self) -> u32 {
        self.schema_version
    }

    /// Returns the Worker run identifier.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// Returns the status endpoint string.
    pub fn status_url(&self) -> &str {
        &self.status_url
    }

    /// Returns the command endpoint string.
    pub fn command_url(&self) -> &str {
        &self.command_url
    }

    /// Returns the stop endpoint string.
    pub fn stop_url(&self) -> &str {
        &self.stop_url
    }

    pub fn cancel_url(&self) -> Option<&str> {
        self.cancel_url.as_deref()
    }

    pub fn features(&self) -> &Value {
        &self.features
    }
    pub fn origin(&self) -> &LocalOrigin {
        &self.origin
    }
    pub fn stream(&self) -> Option<&Value> {
        self.stream.as_ref()
    }
}

enum ShutdownMode {
    Foreground,
    Background,
    Diagnostic,
}

/// An active Worker process with validated ready information.
pub struct WorkerSession {
    process: Option<ManagedProcess>,
    ready: WorkerReady,
    stdout_reader: Option<JoinHandle<io::Result<()>>>,
    stderr_reader: Option<JoinHandle<()>>,
    event_receiver: Option<Receiver<StdoutMessage>>,
    pending_events: Mutex<VecDeque<Value>>,
    manifest: Option<ToolManifest>,
    versioned_stop_body: bool,
    pub(crate) per_command_context: Option<Value>,
    pub(crate) powers_simulation_channels: Option<Vec<u32>>,
    // Tool-specific identity verified by the adapter at startup.
    pub(crate) startup_identity: OnceLock<Value>,
    jobs: Arc<Mutex<JobTracker>>,
    evidence: Mutex<RunEvidence>,
    // JSONL transitions only; HTTP Status can be a stale snapshot.
    stream_state: Mutex<Option<String>>,
    queue_overflow: Arc<AtomicBool>,
    queue_overflow_reported: AtomicBool,
}

/// Worker-level shutdown evidence; not a persistent run-history database.
#[derive(Debug, Default)]
struct RunEvidence {
    summary: Option<Value>,
    fatal: Vec<Value>,
    protocol_errors: Vec<ProtocolEvidence>,
    eof: bool,
}

#[derive(Debug)]
struct ProtocolEvidence {
    message: String,
    reported_by_background: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EventConsumer {
    Normal,
    Background,
    Shutdown,
}

// A conflicting Job observation already requires retained shutdown evidence.
// Keep that identity separate from other validation errors at receipt.
enum EventProtocolError {
    Message(String),
    AsyncJobConflict,
}

impl From<String> for EventProtocolError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<&str> for EventProtocolError {
    fn from(message: &str) -> Self {
        Self::Message(message.into())
    }
}

impl WorkerSession {
    /// Returns the operating system process identifier.
    pub fn process_id(&self) -> u32 {
        self.process
            .as_ref()
            .expect("WorkerSession process must exist")
            .id()
    }

    /// Returns the validated ready information.
    pub fn ready(&self) -> &WorkerReady {
        &self.ready
    }

    pub fn job_tracker(&self) -> &Mutex<JobTracker> {
        &self.jobs
    }

    pub(crate) fn shared_job_tracker(&self) -> Arc<Mutex<JobTracker>> {
        Arc::clone(&self.jobs)
    }

    pub(crate) fn supports_async_command(&self, command: &str) -> bool {
        self.ready.features().get("common.async_jobs").is_some()
            && self
                .manifest
                .as_ref()
                .is_some_and(|m| m.command_kind(command) == Some("async_job"))
    }

    pub(crate) fn job_status(&self, timeout: Duration) -> Result<Option<Value>, String> {
        self.job_status_for(timeout, EventConsumer::Normal)
    }

    pub(crate) fn background_job_status(&self, timeout: Duration) -> Result<Option<Value>, String> {
        self.job_status_for(timeout, EventConsumer::Background)
    }

    fn job_status_for(
        &self,
        timeout: Duration,
        consumer: EventConsumer,
    ) -> Result<Option<Value>, String> {
        // A lost read-only poll is not evidence of command failure. The Workflow
        // deadline still bounds waiting, and the sole JSONL reader keeps running.
        let status = match WorkerClient::new(&self.ready).status_with_timeout(timeout) {
            Ok(status) => status,
            Err(crate::worker_http::WorkerHttpError::Request(_)) => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        common_v3::status(
            &status,
            self.ready.run_id(),
            self.ready.origin(),
            self.manifest.as_ref(),
            self.ready.features(),
            false,
        )?;
        if self.ready.features().get("common.async_jobs").is_some() {
            let (observation, conflicted) = {
                let mut jobs = self.jobs.lock().map_err(|_| "poisoned Job Tracker")?;
                (jobs.snapshot(&status)?, jobs.has_conflicts())
            };
            if observation == JobObservation::Conflict
                || (conflicted && consumer != EventConsumer::Background)
            {
                // A new conflicting HTTP observation is its own occurrence;
                // the remembered tracker state is not another event.
                // Background receives a valid status to distinguish the
                // already-reported conflict from independent fatal evidence.
                if consumer == EventConsumer::Background && observation == JobObservation::Conflict
                {
                    self.retain_background_protocol_error("conflicting async Job snapshot");
                    // The same HTTP observation can independently report a
                    // Worker failure. Return both before stopping; the poll
                    // caller will not receive this status on the error path.
                    if status["worker_state"] == "failed" || !status["fatal_error"].is_null() {
                        return Err(format!(
                            "conflicting async Job snapshot; Serial Worker failed: {status}"
                        ));
                    }
                }
                return Err("conflicting async Job snapshot".into());
            }
        }
        Ok(Some(status))
    }

    fn mark_job_unconfirmed(&self, job_id: &str, reason: &str) -> Result<(), String> {
        self.jobs
            .lock()
            .map_err(|_| "poisoned Job Tracker")?
            .mark_unconfirmed(job_id, reason)
    }

    /// Shared async job path for Tools supporting `common.async_jobs`.
    /// Domain commands and their results stay with their thin adapter.
    pub fn run_async_job(
        &self,
        command: &str,
        arguments: &Value,
        context: Option<Value>,
        job_id: &str,
        timeout: Duration,
    ) -> Result<Value, String> {
        self.run_async_job_with_rejection(command, arguments, context, job_id, timeout, |_, _| {})
    }

    pub(crate) fn run_async_job_with_rejection(
        &self,
        command: &str,
        arguments: &Value,
        context: Option<Value>,
        job_id: &str,
        timeout: Duration,
        on_rejection: impl FnOnce(u16, &Value),
    ) -> Result<Value, String> {
        if self.ready.features().get("common.async_jobs").is_none() {
            return Err("Worker did not adopt common.async_jobs".into());
        }
        if let Some(manifest) = self.manifest.as_ref() {
            if let Some(kind) = manifest.command_kind(command)
                && kind != "async_job"
            {
                return Err(format!("Manifest command {command} is not an Async Job"));
            }
            if manifest.context_binding() == Some("startup") && context.is_some() {
                return Err("startup-bound Worker forbids per-command context".into());
            }
            if manifest.context_binding() == Some("per_command") && context.is_none() {
                return Err("per-command Worker requires context".into());
            }
        }
        let deadline = Instant::now() + timeout;
        self.jobs
            .lock()
            .map_err(|_| "poisoned Job Tracker")?
            .register(job_id, command)?;
        let client = WorkerClient::new(&self.ready);
        let mut request = json!({"schema_version":3,"command":command,
            "arguments":arguments,"job_id":job_id});
        if let Some(context) = context {
            request["context"] = context;
        }
        let mut lost_response: Option<String> = None;
        // Keep part of the operation deadline available for observing a
        // terminal if the HTTP acceptance response is lost. Never resend.
        let admission_timeout = timeout.min(Duration::from_secs(3));
        match client.command_with_rejection_timeout(&request, admission_timeout) {
            Ok((code, reply)) => {
                if code != 202 {
                    let reason = common_v3::command_rejected(
                        &reply,
                        code,
                        self.ready.run_id(),
                        command,
                        job_id,
                    )?;
                    on_rejection(code, &reply);
                    return Err(format!("Worker async command HTTP {code}: {reason}"));
                }
                let worker_id = common_v3::command_accepted(
                    &reply,
                    code,
                    self.ready.run_id(),
                    command,
                    job_id,
                    "async_job",
                )?
                .ok_or("accepted Async Job missing worker_job_id")?;
                if self
                    .jobs
                    .lock()
                    .map_err(|_| "poisoned Job Tracker")?
                    .accepted(job_id, command, &worker_id)?
                    == JobObservation::Conflict
                {
                    return Err("conflicting async HTTP Accepted identity".into());
                }
            }
            Err(error) => lost_response = Some(error.to_string()),
        }
        loop {
            // Check both terminal and conflicts under a *single* short-lived
            // lock. A temporary MutexGuard in an if-let scrutinee survives
            // into its body and a second lock here deadlocks on a completed Job.
            let (confirmed, conflicts) = {
                let tracker = self.jobs.lock().map_err(|_| "poisoned Job Tracker")?;
                (
                    tracker
                        .job(job_id)
                        .and_then(|j| j.terminal().map(|terminal| terminal.original.clone())),
                    tracker.has_conflicts(),
                )
            };
            if conflicts {
                return Err("Worker terminal identity or semantics conflict".into());
            }
            if let Some(terminal) = confirmed {
                return Ok(terminal);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.mark_job_unconfirmed(job_id, "job timed out without valid terminal")?;
                return Err(format!(
                    "unconfirmed Job {job_id}: {}",
                    lost_response.unwrap_or_else(|| "no terminal".into())
                ));
            }
            match self.recv_event(remaining.min(Duration::from_millis(30))) {
                Ok(event) if event["event"] == "job_finished" => {
                    if self
                        .jobs
                        .lock()
                        .map_err(|_| "poisoned Job Tracker")?
                        .event(&event)?
                        == JobObservation::Conflict
                    {
                        return Err("conflicting Job terminal".into());
                    }
                }
                Ok(event) if event["event"] == "summary" => {
                    self.mark_job_unconfirmed(job_id, "Worker summary before job terminal")?;
                    return Err(format!("Worker summary before Job {job_id} completion"));
                }
                Ok(event) if event["event"] == "error" && event["fatal"] == true => {
                    self.mark_job_unconfirmed(job_id, "fatal Worker error before job terminal")?;
                    return Err(format!(
                        "fatal Worker error during Job {job_id}: {}",
                        event["error"]
                    ));
                }
                Ok(event)
                    if event["event"] == "status"
                        && (event["worker_state"] == "failed"
                            || !event["fatal_error"].is_null()) =>
                {
                    self.mark_job_unconfirmed(job_id, "Worker failed before job terminal")?;
                    return Err(format!("Worker failed during Job {job_id}: {event}"));
                }
                Ok(_) | Err(WorkerEventError::Timeout(_)) => {}
                Err(e) => {
                    self.mark_job_unconfirmed(job_id, "Worker event channel ended")?;
                    return Err(format!("unconfirmed Job {job_id}: {e}"));
                }
            }
            // A full terminal snapshot is sufficient when JSONL was missed.
            match client.status_with_timeout(
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(300)),
            ) {
                Ok(status) => {
                    common_v3::status(
                        &status,
                        self.ready.run_id(),
                        self.ready.origin(),
                        self.manifest.as_ref(),
                        self.ready.features(),
                        false,
                    )?;
                    if self.ready.features().get("common.async_jobs").is_some()
                        && self
                            .jobs
                            .lock()
                            .map_err(|_| "poisoned Job Tracker")?
                            .snapshot(&status)?
                            == JobObservation::Conflict
                    {
                        return Err("conflicting Job HTTP snapshot".into());
                    }
                    if status["worker_state"] == "failed" || !status["fatal_error"].is_null() {
                        self.mark_job_unconfirmed(
                            job_id,
                            "Worker HTTP failure before job terminal",
                        )?;
                        return Err(format!(
                            "Worker failed while waiting for Job {job_id}: {status}"
                        ));
                    }
                }
                // Transport loss is not proof the Job was never executed.
                Err(crate::worker_http::WorkerHttpError::Request(_)) => {}
                Err(error) => {
                    self.mark_job_unconfirmed(job_id, "invalid Worker Job status")?;
                    return Err(format!("invalid Worker Job status: {error}"));
                }
            }
        }
    }

    fn record_event(&self, event: &Value) -> Result<(), EventProtocolError> {
        common_v3::event_envelope(event, self.ready.run_id())?;
        if event["event"] == "status" {
            common_v3::async_status_snapshots(event, self.ready.features())?;
        }
        let observation = match event["event"].as_str() {
            Some("status") if self.ready.features().get("common.async_jobs").is_some() => self
                .jobs
                .lock()
                .map_err(|_| "poisoned Job Tracker")?
                .snapshot(event)?,
            Some("job_accepted" | "job_started" | "job_finished") => self
                .jobs
                .lock()
                .map_err(|_| "poisoned Job Tracker")?
                .event(event)?,
            _ => JobObservation::Ignored,
        };
        let mut evidence = self.evidence.lock().map_err(|_| "poisoned run evidence")?;
        if (event["event"] == "error" && event["fatal"] == true)
            || (event["event"] == "status"
                && (event["worker_state"] == "failed" || !event["fatal_error"].is_null()))
        {
            evidence.fatal.push(event.clone());
        }
        if observation == JobObservation::Conflict {
            return Err(EventProtocolError::AsyncJobConflict);
        }
        if event["event"] == "summary" {
            if evidence.summary.is_some() {
                evidence.protocol_errors.push(ProtocolEvidence {
                    message: "duplicate Worker summary".into(),
                    reported_by_background: false,
                });
            } else {
                evidence.summary = Some(event.clone());
            }
        }
        drop(evidence);
        if event["event"] == "status"
            && self.ready.features().get("common.streaming").is_none()
            && event.get("stream").is_some_and(|value| !value.is_null())
        {
            return Err("JSONL stream status without runtime feature adoption".into());
        }
        if event["event"] == "status" && self.ready.features().get("common.streaming").is_some() {
            let stream = &event["stream"];
            if stream["lifecycle"] != self.ready.features()["common.streaming"]["lifecycles"][0] {
                return Err("JSONL stream lifecycle differs from Ready adoption".into());
            }
            let current = common_v3::required_string(stream, "state")?;
            if !matches!(current, "waiting" | "active" | "ended") {
                return Err("invalid JSONL stream.state".into());
            }
            let mut previous = self
                .stream_state
                .lock()
                .map_err(|_| "poisoned Stream state")?;
            common_v3::stream_transition(previous.as_deref(), current)?;
            *previous = Some(current.to_owned());
        }
        Ok(())
    }

    /// Observe the Worker channel during source readiness without discarding
    /// samples or domain events needed by the existing Meters adapter.
    fn observe_stream_wait_events(&self) -> Result<(), String> {
        for _ in 0..64 {
            match self.recv_worker_event(Duration::from_millis(1), EventConsumer::Normal) {
                Ok(event) => {
                    if event["event"] == "summary"
                        || (event["event"] == "error" && event["scope"] == "worker")
                        || (event["event"] == "status"
                            && (event["worker_state"] == "failed"
                                || event["worker_state"] == "stopping"
                                || !event["fatal_error"].is_null()
                                || event["stream"]["state"] == "ended"))
                    {
                        return Err(format!(
                            "Worker source ended or failed before active: {event}"
                        ));
                    }
                    self.pending_events
                        .lock()
                        .map_err(|_| "poisoned pending Worker events")?
                        .push_back(event);
                }
                Err(WorkerEventError::Timeout(_)) => break,
                Err(error) => return Err(format!("Worker source readiness: {error}")),
            }
        }
        Ok(())
    }

    /// Only called for a runtime that explicitly adopted streaming.
    /// Read-only status polling never starts acquisition or instrument I/O.
    pub fn wait_for_stream_active(&self, timeout: Duration) -> Result<(), String> {
        if self.ready.features().get("common.streaming").is_none() {
            return Ok(());
        }
        let client = WorkerClient::new(&self.ready);
        let deadline = Instant::now() + timeout;
        loop {
            self.observe_stream_wait_events()?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("stream source readiness timed out".into());
            }
            let status = client
                .status_with_timeout(remaining.min(Duration::from_millis(300)))
                .map_err(|error| error.to_string())?;
            let ready = common_v3::stream_source_ready(&status)?;
            // JSONL transitions have a defined order, but HTTP snapshots may
            // be stale. Never regress an active JSONL state to HTTP waiting.
            self.observe_stream_wait_events()?;
            let jsonl_active = {
                let last = self
                    .stream_state
                    .lock()
                    .map_err(|_| "poisoned stream state")?;
                match last.as_deref() {
                    Some("ended") => return Err("stream ended before source readiness".into()),
                    Some("active") => true,
                    _ => false,
                }
            };
            if ready || (jsonl_active && status["worker_state"] == "running") {
                return Ok(());
            }
            thread::sleep(
                Duration::from_millis(30).min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }

    /// Deferred sources may finish immediately (for example Count=1).
    /// Observe the first ordered JSONL 'active' transition, not a possibly
    /// already-ended HTTP snapshot, and preserve every event for the dispatcher.
    pub fn wait_for_deferred_stream_start(&self, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("deferred stream source start timed out".into());
            }
            let event = match self.recv_worker_event(
                remaining.min(Duration::from_millis(300)),
                EventConsumer::Normal,
            ) {
                Ok(event) => event,
                Err(WorkerEventError::Timeout(_)) => continue,
                Err(error) => return Err(format!("deferred stream source start: {error}")),
            };
            let active = event["event"] == "status"
                && event["worker_state"] == "running"
                && event["stream"]["state"] == "active";
            let failed = (event["event"] == "status"
                && (event["worker_state"] == "failed"
                    || event["stream"]["state"] == "ended"
                    || !event["fatal_error"].is_null()))
                || event["event"] == "error"
                || event["event"] == "summary";
            self.pending_events
                .lock()
                .map_err(|_| "poisoned pending Worker events")?
                .push_back(event.clone());
            if active {
                return Ok(());
            }
            if failed {
                return Err(format!("deferred stream did not become active: {event}"));
            }
        }
    }

    /// Receives the next runtime JSON event from the Worker with a bounded timeout.
    ///
    /// The startup `ready` event is consumed during `start_worker` and is not
    /// returned by this method. Events are generic `serde_json::Value` objects.
    pub fn recv_event(&self, timeout: Duration) -> Result<serde_json::Value, WorkerEventError> {
        self.recv_event_for(timeout, EventConsumer::Normal)
    }

    // Both active Background call sites report returned errors before stop.
    pub(crate) fn recv_background_event(
        &self,
        timeout: Duration,
    ) -> Result<Value, WorkerEventError> {
        self.recv_event_for(timeout, EventConsumer::Background)
    }

    fn recv_event_for(
        &self,
        timeout: Duration,
        consumer: EventConsumer,
    ) -> Result<Value, WorkerEventError> {
        if let Some(event) = self
            .pending_events
            .lock()
            .map_err(|_| {
                self.receive_error(
                    WorkerEventError::Protocol("poisoned pending Worker events".into()),
                    consumer,
                    false,
                )
            })?
            .pop_front()
        {
            return Ok(event);
        }
        self.recv_worker_event(timeout, consumer)
    }

    // Each actual event/receive failure enters the retained evidence once.
    // A Background caller consumes that occurrence in its main error; the
    // shutdown collector retains independent failures even when text matches.
    /// A Background command/status handler recorded an actual new protocol
    /// conflict in the shared Job Tracker and reports that occurrence itself.
    pub(crate) fn retain_background_protocol_error(&self, message: &str) {
        self.evidence
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .protocol_errors
            .push(ProtocolEvidence {
                message: message.into(),
                reported_by_background: true,
            });
    }

    fn receive_error(
        &self,
        error: WorkerEventError,
        consumer: EventConsumer,
        retain_protocol: bool,
    ) -> WorkerEventError {
        let message = match &error {
            WorkerEventError::Protocol(message) if retain_protocol => Some(message.clone()),
            _ if consumer == EventConsumer::Shutdown => Some(error.to_string()),
            _ => None,
        };
        if let Some(message) = message {
            self.evidence
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .protocol_errors
                .push(ProtocolEvidence {
                    message,
                    reported_by_background: consumer == EventConsumer::Background,
                });
        }
        error
    }

    fn recv_worker_event(
        &self,
        timeout: Duration,
        consumer: EventConsumer,
    ) -> Result<Value, WorkerEventError> {
        if self.queue_overflow.load(Ordering::Acquire)
            && !self.queue_overflow_reported.swap(true, Ordering::AcqRel)
        {
            let message = "Worker event queue overflow; data incomplete".to_owned();
            // Signal immediately, then allow the sole shutdown consumer to
            // retain events that were successfully queued before overflow.
            return Err(self.receive_error(WorkerEventError::Protocol(message), consumer, true));
        }
        let Some(receiver) = self.event_receiver.as_ref() else {
            return Err(WorkerEventError::Disconnected);
        };

        let deadline = Instant::now() + timeout;

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            // A zero timeout polls the channel without blocking.
            if !timeout.is_zero() && remaining.is_zero() {
                return Err(WorkerEventError::Timeout(timeout));
            }

            match receiver.recv_timeout(remaining) {
                Ok(StdoutMessage::Line(line)) => {
                    if line.iter().all(|byte| byte.is_ascii_whitespace()) {
                        continue;
                    }
                    match serde_json::from_slice::<serde_json::Value>(&line) {
                        Ok(value) => {
                            self.record_event(&value).map_err(|error| match error {
                                EventProtocolError::AsyncJobConflict => self.receive_error(
                                    WorkerEventError::Protocol(
                                        "conflicting async Job evidence".into(),
                                    ),
                                    consumer,
                                    true,
                                ),
                                EventProtocolError::Message(message) => self.receive_error(
                                    WorkerEventError::Protocol(message),
                                    consumer,
                                    false,
                                ),
                            })?;
                            return Ok(value);
                        }
                        Err(error) => {
                            return Err(self.receive_error(
                                WorkerEventError::InvalidJson(error),
                                consumer,
                                false,
                            ));
                        }
                    }
                }
                Ok(StdoutMessage::Eof) => {
                    self.evidence.lock().unwrap_or_else(|e| e.into_inner()).eof = true;
                    return Err(WorkerEventError::Disconnected);
                }
                Ok(StdoutMessage::Error(error)) => {
                    return Err(self.receive_error(WorkerEventError::Io(error), consumer, false));
                }
                Err(RecvTimeoutError::Timeout) => return Err(WorkerEventError::Timeout(timeout)),
                Err(RecvTimeoutError::Disconnected) => return Err(WorkerEventError::Disconnected),
            }
        }
    }

    /// Requests a graceful stop and waits within the caller-provided timeout.
    pub fn shutdown(self, timeout: Duration) -> Result<ExitStatus, WorkerShutdownError> {
        self.shutdown_with_events(timeout, |_| {})
    }

    /// The sole consumer retains samples emitted during stop and final drain.
    pub fn shutdown_with_events(
        self,
        timeout: Duration,
        on_event: impl FnMut(Value),
    ) -> Result<ExitStatus, WorkerShutdownError> {
        self.shutdown_events(timeout, on_event, ShutdownMode::Foreground)
            .map(|(status, _)| status)
    }

    // Background adapters may classify a nonzero exit only after all common
    // protocol, fatal-error, EOF and summary evidence has also been checked.
    pub(crate) fn shutdown_background_with_events(
        self,
        timeout: Duration,
        on_event: impl FnMut(Value),
    ) -> Result<(ExitStatus, bool), WorkerShutdownError> {
        self.shutdown_events(timeout, on_event, ShutdownMode::Background)
    }

    pub(crate) fn shutdown_diagnostic(
        self,
        timeout: Duration,
    ) -> Result<ExitStatus, WorkerShutdownError> {
        self.shutdown_events(timeout, |_| {}, ShutdownMode::Diagnostic)
            .map(|(status, _)| status)
    }

    fn shutdown_events(
        mut self,
        timeout: Duration,
        mut on_event: impl FnMut(Value),
        mode: ShutdownMode,
    ) -> Result<(ExitStatus, bool), WorkerShutdownError> {
        let check_nonzero_evidence = matches!(mode, ShutdownMode::Background);
        if let Some(status) = self
            .process_mut()
            .try_wait()
            .map_err(WorkerShutdownError::ProcessIo)?
        {
            return self
                .finish_exited_process(status, timeout, &mut on_event, check_nonzero_evidence)
                .map(|status| (status, false));
        }

        let deadline = Instant::now() + timeout;

        // stdout EOF is evidence that the Worker is naturally terminating.
        // The OS exit status can lag behind EOF (notably on Windows). Avoid
        // sending /stop to an already-closed HTTP endpoint: doing so can use
        // the entire shutdown budget before try_wait observes the exit.
        let stdout_eof = self
            .evidence
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .eof;
        if stdout_eof {
            loop {
                if let Some(status) = self
                    .process_mut()
                    .try_wait()
                    .map_err(WorkerShutdownError::ProcessIo)?
                {
                    return self
                        .finish_exited_process(
                            status,
                            timeout,
                            &mut on_event,
                            check_nonzero_evidence,
                        )
                        .map(|status| (status, false));
                }

                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    self.force_cleanup(&mut on_event)?;
                    return Err(WorkerShutdownError::GracefulTimeout(timeout));
                }
                thread::sleep(SHUTDOWN_POLL_INTERVAL.min(remaining));
            }
        }

        let now = Instant::now();
        if now >= deadline {
            self.force_cleanup(&mut on_event)?;
            return Err(WorkerShutdownError::GracefulTimeout(timeout));
        }

        let client = WorkerClient::new(&self.ready);
        if let Err(error) = client.stop_with_timeout(
            deadline.saturating_duration_since(now),
            self.versioned_stop_body,
        ) {
            loop {
                if let Some(status) = self
                    .process_mut()
                    .try_wait()
                    .map_err(WorkerShutdownError::ProcessIo)?
                {
                    let drained = self.finish_exited_process(
                        status,
                        timeout,
                        &mut on_event,
                        check_nonzero_evidence,
                    );
                    // Natural exit can close the endpoint before Stop reaches it.
                    // A received rejection or malformed reply is separate evidence.
                    if matches!(mode, ShutdownMode::Diagnostic)
                        && !matches!(error, WorkerHttpError::Request(_))
                    {
                        let stop = WorkerShutdownError::Stop(error);
                        return Err(match drained {
                            Ok(exit) if exit.success() => stop,
                            Ok(exit) => WorkerShutdownError::Contract(format!(
                                "{stop}. Worker exited with {exit}"
                            )),
                            Err(other) => WorkerShutdownError::Contract(format!("{stop}. {other}")),
                        });
                    }
                    return drained.map(|status| (status, false));
                }

                let now = Instant::now();
                if now >= deadline {
                    self.force_cleanup(&mut on_event)?;
                    return Err(WorkerShutdownError::Stop(error));
                }

                thread::sleep(SHUTDOWN_POLL_INTERVAL.min(deadline.saturating_duration_since(now)));
            }
        }

        loop {
            if let Some(status) = self
                .process_mut()
                .try_wait()
                .map_err(WorkerShutdownError::ProcessIo)?
            {
                return self
                    .finish_exited_process(status, timeout, &mut on_event, check_nonzero_evidence)
                    .map(|status| (status, true));
            }

            let now = Instant::now();
            if now >= deadline {
                self.force_cleanup(&mut on_event)?;
                return Err(WorkerShutdownError::GracefulTimeout(timeout));
            }

            match self.recv_event_for(
                SHUTDOWN_POLL_INTERVAL.min(deadline.saturating_duration_since(now)),
                EventConsumer::Shutdown,
            ) {
                Ok(event) => on_event(event),
                Err(WorkerEventError::Timeout(_) | WorkerEventError::Disconnected) => {}
                Err(_) => thread::sleep(SHUTDOWN_POLL_INTERVAL),
            }
        }
    }

    fn process_mut(&mut self) -> &mut ManagedProcess {
        self.process
            .as_mut()
            .expect("WorkerSession process must exist")
    }

    fn finish_exited_process(
        &mut self,
        status: ExitStatus,
        timeout: Duration,
        on_event: &mut dyn FnMut(Value),
        check_nonzero_evidence: bool,
    ) -> Result<ExitStatus, WorkerShutdownError> {
        self.process.take();
        // Process exit and stdout EOF are separate observations. Consume all
        // events already queued by the stdout reader before classifying exit.
        let deadline = Instant::now() + timeout;
        while !self.evidence.lock().unwrap_or_else(|e| e.into_inner()).eof {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            match self.recv_event_for(
                remaining.min(Duration::from_millis(100)),
                EventConsumer::Shutdown,
            ) {
                Ok(event) => on_event(event),
                Err(WorkerEventError::Timeout(_)) => {}
                Err(WorkerEventError::Disconnected) => break,
                Err(_) => {}
            }
        }
        drop(self.event_receiver.take());
        self.join_stdout_reader()?;
        self.join_stderr_reader();

        // A non-zero actual process exit is independently conclusive failure.
        // Return the real exit status so callers preserve its numeric evidence;
        // summary validation below is required before declaring exit 0 successful.
        let evidence = self.evidence.lock().unwrap_or_else(|e| e.into_inner());
        let summary_exit = evidence
            .summary
            .as_ref()
            .and_then(|summary| summary["exit_code"].as_i64());
        let exit_mismatch = summary_exit.filter(|intended| {
            status
                .code()
                .is_some_and(|actual| *intended != i64::from(actual))
        });
        if let (Some(intended), Some(actual)) = (exit_mismatch, status.code()) {
            crate::diagnostics::emit(&format!(
                "Worker {} Summary intended exit {intended}, actual exit {actual}\n",
                self.ready.run_id()
            ));
        }
        let protocol_errors: Vec<_> = evidence
            .protocol_errors
            .iter()
            .filter(|entry| !check_nonzero_evidence || !entry.reported_by_background)
            .map(|entry| entry.message.clone())
            .collect();
        if !evidence.fatal.is_empty() {
            return Err(WorkerShutdownError::FatalEvents {
                events: evidence.fatal.clone(),
                status,
                eof: evidence.eof,
                protocol_errors,
                summary_exit_mismatch: exit_mismatch,
            });
        }
        if !status.success() && !check_nonzero_evidence {
            return Ok(status);
        }
        if !evidence.eof && (!check_nonzero_evidence || evidence.protocol_errors.is_empty()) {
            return Err(WorkerShutdownError::Contract(
                "stdout EOF not confirmed".into(),
            ));
        }
        if !evidence.protocol_errors.is_empty() {
            let reported = evidence.protocol_errors.len() - protocol_errors.len();
            let mut details = protocol_errors;
            if reported > 0 {
                details.push(format!("{reported} event(s) already reported"));
            }
            let mut message = format!("Worker protocol errors: {} ({status})", details.join("; "));
            if let Some(intended) = exit_mismatch {
                message.push_str(&format!("; Summary intended exit {intended}"));
            }
            if !evidence.eof {
                message.push_str("; stdout EOF not confirmed");
            }
            return Err(WorkerShutdownError::Contract(message));
        }
        if self
            .jobs
            .lock()
            .map_err(|_| WorkerShutdownError::Contract("poisoned Job Tracker".into()))?
            .has_conflicts()
        {
            return Err(WorkerShutdownError::Contract(
                "async Job terminal conflict survived until shutdown".into(),
            ));
        }
        let summary = evidence
            .summary
            .as_ref()
            .ok_or_else(|| WorkerShutdownError::Contract("Worker summary missing".into()))?;
        if (status.success() && summary["ok"] != true) || !summary["fatal_error"].is_null() {
            return Err(WorkerShutdownError::Contract(format!(
                "Worker summary reported failure: {summary}"
            )));
        }
        // Actual exit code is still returned to the caller for independent
        // checking; a successful summary never overrides non-zero exit.
        Ok(status)
    }

    fn force_cleanup(
        &mut self,
        on_event: &mut dyn FnMut(Value),
    ) -> Result<(), WorkerShutdownError> {
        let process = self.process_mut();
        match process.try_wait().map_err(WorkerShutdownError::ProcessIo)? {
            Some(_) => {}
            None => {
                if let Err(kill_error) = process.kill() {
                    if process
                        .try_wait()
                        .map_err(WorkerShutdownError::ProcessIo)?
                        .is_none()
                    {
                        return Err(WorkerShutdownError::ProcessIo(kill_error));
                    }
                } else {
                    process.wait().map_err(WorkerShutdownError::ProcessIo)?;
                }
            }
        }

        self.process.take();
        // Neither sender blocks. Join first so even lines flushed while /stop
        // timed out are in the queue, then consume them without another wait.
        let result = self.join_stdout_reader();
        loop {
            match self.recv_event(Duration::ZERO) {
                Ok(event) => on_event(event),
                Err(WorkerEventError::Disconnected | WorkerEventError::Timeout(_)) => break,
                // A bad line must not hide subsequent Job evidence.
                Err(_) => continue,
            }
        }
        drop(self.event_receiver.take());
        self.join_stderr_reader();
        result
    }

    fn join_stdout_reader(&mut self) -> Result<(), WorkerShutdownError> {
        let Some(reader) = self.stdout_reader.take() else {
            return Ok(());
        };

        match reader.join() {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(WorkerShutdownError::Reader(error)),
            Err(_) => Err(WorkerShutdownError::Reader(io::Error::other(
                "Worker stdout reader thread panicked",
            ))),
        }
    }

    fn join_stderr_reader(&mut self) {
        // Stderr is best-effort diagnostics: a drain failure must not fail shutdown.
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

impl Drop for WorkerSession {
    fn drop(&mut self) {
        drop(self.process.take());
        drop(self.event_receiver.take());
        if let Some(reader) = self.stdout_reader.take() {
            let _ = reader.join();
        }
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
    }
}

/// Errors produced while starting a Worker process.
#[derive(Debug)]
pub enum WorkerStartError {
    Spawn(io::Error),
    ProcessIo(io::Error),
    Reader(io::Error),
    StartupTimeout(Duration),
    ExitedBeforeReady {
        status: ExitStatus,
        diagnostic: Option<String>,
    },
    InvalidReady(serde_json::Error),
    InvalidContract(String),
    UnsupportedSchemaVersion(u32),
}

impl fmt::Display for WorkerStartError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(formatter, "failed to spawn Worker: {error}"),
            Self::ProcessIo(error) => write!(formatter, "Worker process I/O error: {error}"),
            Self::Reader(error) => write!(formatter, "Worker stream reader error: {error}"),
            Self::StartupTimeout(timeout) => {
                write!(formatter, "Worker startup timed out after {timeout:?}")
            }
            Self::ExitedBeforeReady { status, diagnostic } => match diagnostic {
                Some(diagnostic) => write!(
                    formatter,
                    "Worker exited before ready with {status}: {diagnostic}"
                ),
                None => write!(formatter, "Worker exited before ready with {status}"),
            },
            Self::InvalidReady(error) => write!(formatter, "invalid Worker ready payload: {error}"),
            Self::InvalidContract(message) => {
                write!(formatter, "invalid Worker v3 ready: {message}")
            }
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "unsupported Worker schema version {version}")
            }
        }
    }
}

impl Error for WorkerStartError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Spawn(source) | Self::ProcessIo(source) | Self::Reader(source) => Some(source),
            Self::InvalidReady(source) => Some(source),
            Self::StartupTimeout(_)
            | Self::ExitedBeforeReady { .. }
            | Self::UnsupportedSchemaVersion(_)
            | Self::InvalidContract(_) => None,
        }
    }
}

/// Errors produced while shutting down a Worker session.
#[derive(Debug)]
pub enum WorkerShutdownError {
    Stop(WorkerHttpError),
    GracefulTimeout(Duration),
    ProcessIo(io::Error),
    Reader(io::Error),
    Contract(String),
    FatalEvents {
        events: Vec<Value>,
        status: ExitStatus,
        eof: bool,
        protocol_errors: Vec<String>,
        summary_exit_mismatch: Option<i64>,
    },
}

impl WorkerShutdownError {
    /// Background dispatch already reports some concrete JSONL fatal events.
    /// Retain the shutdown outcome and only elide copies explicitly identified
    /// by the caller, not arbitrary equal text or later distinct events.
    pub(crate) fn background_report(&self, mut reported: impl FnMut(&Value) -> bool) -> String {
        let Self::FatalEvents {
            events,
            status,
            eof,
            protocol_errors,
            summary_exit_mismatch,
        } = self
        else {
            return self.to_string();
        };
        let remaining: Vec<_> = events
            .iter()
            .filter(|event| !reported(event))
            .map(Value::to_string)
            .collect();
        let copies = events.len() - remaining.len();
        let mut detail = if remaining.is_empty() {
            format!("Worker fatal errors: {copies} event(s) already reported")
        } else if copies == 0 {
            format!("Worker fatal errors: {}", remaining.join("; "))
        } else {
            format!(
                "Worker fatal errors: {}; {copies} event(s) already reported",
                remaining.join("; ")
            )
        };
        detail.push_str(&format!(" ({status})"));
        if let Some(intended) = summary_exit_mismatch {
            detail.push_str(&format!("; Summary intended exit {intended}"));
        }
        if !eof {
            detail.push_str("; stdout EOF not confirmed");
        }
        if !protocol_errors.is_empty() {
            detail.push_str(&format!(
                "; Worker protocol errors: {}",
                protocol_errors.join("; ")
            ));
        }
        format!("Worker v3 shutdown: {detail}")
    }
}

impl fmt::Display for WorkerShutdownError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stop(error) => write!(formatter, "failed to stop Worker: {error}"),
            Self::GracefulTimeout(timeout) => {
                write!(formatter, "Worker did not stop within {timeout:?}")
            }
            Self::ProcessIo(error) => write!(formatter, "Worker process I/O error: {error}"),
            Self::Reader(error) => write!(formatter, "Worker stdout reader error: {error}"),
            Self::Contract(message) => write!(formatter, "Worker v3 shutdown: {message}"),
            Self::FatalEvents { events, status, .. } => write!(
                formatter,
                "Worker v3 shutdown: Worker fatal errors: {} ({status})",
                events
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        }
    }
}

impl Error for WorkerShutdownError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Stop(source) => Some(source),
            Self::ProcessIo(source) | Self::Reader(source) => Some(source),
            Self::GracefulTimeout(_) | Self::Contract(_) | Self::FatalEvents { .. } => None,
        }
    }
}

/// Errors produced while receiving a runtime Worker event.
#[derive(Debug)]
pub enum WorkerEventError {
    Timeout(Duration),
    Disconnected,
    Io(io::Error),
    InvalidJson(serde_json::Error),
    Protocol(String),
}

impl fmt::Display for WorkerEventError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout(timeout) => {
                write!(
                    formatter,
                    "Worker event receive timed out after {timeout:?}"
                )
            }
            Self::Disconnected => write!(formatter, "Worker event channel disconnected"),
            Self::Io(error) => write!(formatter, "Worker event I/O error: {error}"),
            Self::InvalidJson(error) => {
                write!(formatter, "Worker event contained invalid JSON: {error}")
            }
            Self::Protocol(message) => write!(formatter, "Worker event protocol error: {message}"),
        }
    }
}

impl Error for WorkerEventError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            Self::InvalidJson(source) => Some(source),
            Self::Timeout(_) | Self::Disconnected | Self::Protocol(_) => None,
        }
    }
}

enum StdoutMessage {
    Line(Vec<u8>),
    Eof,
    Error(io::Error),
}

enum EventSender {
    Unbounded(mpsc::Sender<StdoutMessage>),
    Bounded(mpsc::SyncSender<StdoutMessage>, Arc<AtomicBool>),
}

impl EventSender {
    fn send(&self, message: StdoutMessage) -> Result<(), ()> {
        match self {
            Self::Unbounded(sender) => sender.send(message).map_err(|_| ()),
            Self::Bounded(sender, overflow) => sender.try_send(message).map_err(|error| {
                if matches!(error, mpsc::TrySendError::Full(_)) {
                    overflow.store(true, Ordering::Release);
                }
            }),
        }
    }
}

fn read_and_drain_stdout(stdout: ChildStdout, sender: EventSender) -> io::Result<()> {
    let mut reader = BufReader::new(stdout);
    let mut line = Vec::new();

    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) => {
                let _ = sender.send(StdoutMessage::Eof);
                return Ok(());
            }
            Ok(_) => {
                if sender
                    .send(StdoutMessage::Line(std::mem::take(&mut line)))
                    .is_err()
                {
                    break;
                }
            }
            Err(error) => {
                let _ = sender.send(StdoutMessage::Error(error));
                return Ok(());
            }
        }
    }

    io::copy(&mut reader, &mut io::sink())?;
    Ok(())
}

fn parse_ready(line: &[u8]) -> Result<Option<WorkerReady>, WorkerStartError> {
    if line.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(None);
    }

    let event: RawWorkerEvent =
        serde_json::from_slice(line).map_err(WorkerStartError::InvalidReady)?;
    if event.event != "ready" {
        return Ok(None);
    }

    let parsed: Value = serde_json::from_slice(line).map_err(WorkerStartError::InvalidReady)?;
    let origin = common_v3::ready(&parsed, None).map_err(WorkerStartError::InvalidContract)?;
    let raw: RawWorkerReady =
        serde_json::from_slice(line).map_err(WorkerStartError::InvalidReady)?;

    if !supports_worker_schema_version(raw.schema_version) {
        return Err(WorkerStartError::UnsupportedSchemaVersion(
            raw.schema_version,
        ));
    }

    Ok(Some(WorkerReady {
        original: Arc::new(parsed),
        schema_version: raw.schema_version,
        run_id: raw.run_id,
        status_url: raw.status_url,
        command_url: raw.command_url,
        stop_url: raw.stop_url,
        cancel_url: raw.cancel_url,
        features: raw.features,
        stream: raw.stream,
        origin,
    }))
}

#[derive(Deserialize)]
struct RawWorkerErrorEvent {
    event: String,
    message: Option<String>,
    error: Option<Value>,
}

/// Best-effort extraction of a Common Worker startup `event:"error"` message.
///
/// Returns `None` for malformed JSON, non-error events, or missing/empty
/// messages. Never alters the existing `parse_ready()` error contract:
/// callers must still run `parse_ready()` first so malformed lines keep
/// producing `WorkerStartError::InvalidReady`.
fn startup_error_message(line: &[u8]) -> Option<String> {
    let event: RawWorkerErrorEvent = serde_json::from_slice(line).ok()?;
    if event.event != "error" {
        return None;
    }
    let message = event
        .error
        .as_ref()
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .or(event.message.as_deref())?
        .trim()
        .to_owned();
    if message.is_empty() {
        None
    } else {
        Some(message)
    }
}

fn disconnected_reader_error() -> WorkerStartError {
    WorkerStartError::Reader(io::Error::other(
        "Worker stdout reader stopped before reporting ready",
    ))
}

/// Recent stderr bytes kept for startup diagnostics.
const MAX_STARTUP_STDERR_BYTES: usize = 8 * 1024;

#[derive(Debug, Default)]
struct StderrTail {
    bytes: Mutex<Vec<u8>>,
}

impl StderrTail {
    fn push(&self, chunk: &[u8]) {
        let mut bytes = self
            .bytes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if chunk.len() >= MAX_STARTUP_STDERR_BYTES {
            bytes.clear();
            bytes.extend_from_slice(&chunk[chunk.len() - MAX_STARTUP_STDERR_BYTES..]);
        } else {
            let overflow = bytes
                .len()
                .saturating_add(chunk.len())
                .saturating_sub(MAX_STARTUP_STDERR_BYTES);
            if overflow > 0 {
                bytes.drain(..overflow);
            }
            bytes.extend_from_slice(chunk);
        }
    }

    fn diagnostic(&self) -> Option<String> {
        let bytes = self
            .bytes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let text = String::from_utf8_lossy(&bytes).trim().to_owned();
        if text.is_empty() { None } else { Some(text) }
    }
}

/// Keep draining the Worker even when the parent cannot accept diagnostics.
/// The startup error tail is independent of best-effort forwarding.
fn drain_stderr(stderr: ChildStderr, tail: Arc<StderrTail>) {
    let mut pipe = stderr;
    let mut chunk = [0_u8; crate::diagnostics::CHUNK];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                tail.push(&chunk[..read]);
                crate::diagnostics::forward(&chunk[..read]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

enum WaitForReadyError {
    ProcessExited {
        status: ExitStatus,
        diagnostic: Option<String>,
    },
    Startup(WorkerStartError),
}

fn ready_or_diagnostic(
    line: &[u8],
    diagnostic: &mut Option<String>,
) -> Result<Option<WorkerReady>, WaitForReadyError> {
    let ready = parse_ready(line).map_err(WaitForReadyError::Startup)?;
    if ready.is_none()
        && let Some(message) = startup_error_message(line)
    {
        *diagnostic = Some(message);
    }
    Ok(ready)
}

fn wait_for_ready(
    process: &mut ManagedProcess,
    receiver: &Receiver<StdoutMessage>,
    startup_timeout: Duration,
) -> Result<WorkerReady, WaitForReadyError> {
    let deadline = Instant::now() + startup_timeout;
    let mut stdout_closed = false;
    // Latest non-empty structured `event:"error"` message seen so far.
    let mut diagnostic: Option<String> = None;

    loop {
        if !stdout_closed {
            match receiver.try_recv() {
                Ok(StdoutMessage::Line(line)) => {
                    if let Some(ready) = ready_or_diagnostic(&line, &mut diagnostic)? {
                        return Ok(ready);
                    }
                }
                Ok(StdoutMessage::Error(error)) => {
                    return Err(WaitForReadyError::Startup(WorkerStartError::Reader(error)));
                }
                Ok(StdoutMessage::Eof) => stdout_closed = true,
                Err(TryRecvError::Disconnected) => {
                    return Err(WaitForReadyError::Startup(disconnected_reader_error()));
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        if let Some(status) = process
            .try_wait()
            .map_err(|error| WaitForReadyError::Startup(WorkerStartError::ProcessIo(error)))?
        {
            if !stdout_closed {
                match receiver.recv_timeout(STARTUP_POLL_INTERVAL) {
                    Ok(StdoutMessage::Line(line)) => {
                        if let Some(ready) = ready_or_diagnostic(&line, &mut diagnostic)? {
                            return Ok(ready);
                        }
                        continue;
                    }
                    Ok(StdoutMessage::Error(error)) => {
                        return Err(WaitForReadyError::Startup(WorkerStartError::Reader(error)));
                    }
                    Ok(StdoutMessage::Eof)
                    | Err(RecvTimeoutError::Timeout)
                    | Err(RecvTimeoutError::Disconnected) => {}
                }
            }
            return Err(WaitForReadyError::ProcessExited { status, diagnostic });
        }

        let now = Instant::now();
        if now >= deadline {
            return Err(WaitForReadyError::Startup(
                WorkerStartError::StartupTimeout(startup_timeout),
            ));
        }

        let wait = STARTUP_POLL_INTERVAL.min(deadline.saturating_duration_since(now));
        if stdout_closed {
            thread::sleep(wait);
            continue;
        }

        match receiver.recv_timeout(wait) {
            Ok(StdoutMessage::Line(line)) => {
                if let Some(ready) = ready_or_diagnostic(&line, &mut diagnostic)? {
                    return Ok(ready);
                }
            }
            Ok(StdoutMessage::Error(error)) => {
                return Err(WaitForReadyError::Startup(WorkerStartError::Reader(error)));
            }
            Ok(StdoutMessage::Eof) => stdout_closed = true,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Err(WaitForReadyError::Startup(disconnected_reader_error()));
            }
        }
    }
}

/// Starts a Worker and waits for a valid Common Worker ready event.
pub fn start_worker(
    spec: &WorkerLaunchSpec,
    startup_timeout: Duration,
) -> Result<WorkerSession, WorkerStartError> {
    let (mut process, stdout, stderr) = spawn_with_piped_stdio(spec.executable(), spec.arguments())
        .map_err(WorkerStartError::Spawn)?;
    let queue_overflow = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = if spec.bounded_events {
        let (sender, receiver) = mpsc::sync_channel(8_192);
        (
            EventSender::Bounded(sender, queue_overflow.clone()),
            receiver,
        )
    } else {
        let (sender, receiver) = mpsc::channel();
        (EventSender::Unbounded(sender), receiver)
    };
    let stdout_reader = thread::Builder::new()
        .name("worker-stdout-reader".to_owned())
        .spawn(move || read_and_drain_stdout(stdout, sender))
        .map_err(WorkerStartError::Reader)?;
    let stderr_tail = Arc::new(StderrTail::default());
    let stderr_reader = match thread::Builder::new()
        .name("worker-stderr-reader".to_owned())
        .spawn({
            let tail = Arc::clone(&stderr_tail);
            move || drain_stderr(stderr, tail)
        }) {
        Ok(reader) => reader,
        Err(error) => {
            drop(process);
            let _ = stdout_reader.join();
            return Err(WorkerStartError::Reader(error));
        }
    };

    match wait_for_ready(&mut process, &receiver, startup_timeout) {
        Ok(ready) => {
            if let Some(manifest) = spec.manifest()
                && let Err(error) = manifest.validate_runtime_features(ready.features(), &[])
            {
                drop(process);
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(WorkerStartError::InvalidContract(error));
            }
            let tracker =
                JobTracker::new(ready.run_id()).map_err(WorkerStartError::InvalidContract)?;
            Ok(WorkerSession {
                manifest: spec.manifest().cloned(),
                per_command_context: spec.per_command_context.clone(),
                powers_simulation_channels: spec.powers_simulation_channels.clone(),
                versioned_stop_body: spec.versioned_stop_body,
                startup_identity: OnceLock::new(),
                jobs: Arc::new(Mutex::new(tracker)),
                evidence: Mutex::new(RunEvidence::default()),
                stream_state: Mutex::new(None),
                queue_overflow,
                queue_overflow_reported: AtomicBool::new(false),
                process: Some(process),
                ready,
                stdout_reader: Some(stdout_reader),
                stderr_reader: Some(stderr_reader),
                event_receiver: Some(receiver),
                pending_events: Mutex::new(VecDeque::new()),
            })
        }
        Err(WaitForReadyError::ProcessExited {
            status,
            mut diagnostic,
        }) => {
            // The child has exited, so both pipes will reach EOF; join readers
            // first to guarantee both tails are fully drained before the
            // startup error is built. The stdout reader has joined, so no new
            // sender writes can arrive; draining to Empty/Disconnected ends.
            drop(process);
            let _ = stdout_reader.join();
            // A late structured `event:"error"` line may still sit queued in
            // the channel; the newest one overwrites the earlier diagnostic.
            // Malformed queued lines are ignored here: any malformed line
            // seen during `wait_for_ready` already returned `InvalidReady`
            // through the existing `parse_ready()` path above.
            // A queued stdout I/O error keeps the existing Reader semantics
            // instead of being downgraded to an exit-code failure.
            let mut stdout_reader_error: Option<io::Error> = None;
            loop {
                match receiver.try_recv() {
                    Ok(StdoutMessage::Line(line)) => {
                        if let Some(message) = startup_error_message(&line) {
                            diagnostic = Some(message);
                        }
                    }
                    Ok(StdoutMessage::Error(error)) => {
                        stdout_reader_error = Some(error);
                        break;
                    }
                    Ok(StdoutMessage::Eof) => {}
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
            let _ = stderr_reader.join();
            if let Some(error) = stdout_reader_error {
                return Err(WorkerStartError::Reader(error));
            }
            let diagnostic = diagnostic.or_else(|| stderr_tail.diagnostic());
            Err(WorkerStartError::ExitedBeforeReady { status, diagnostic })
        }
        Err(WaitForReadyError::Startup(error)) => {
            // Ensure the child is terminated (or already exited) before joining
            // readers so neither thread waits on a pipe that never closes.
            drop(process);
            let _ = stdout_reader.join();
            let _ = stderr_reader.join();
            Err(error)
        }
    }
}

#[cfg(test)]
mod shutdown_report_tests {
    use super::*;

    #[test]
    fn fatal_shutdown_report_omits_only_reported_occurrence_and_keeps_independent_evidence() {
        let first = serde_json::json!({"event":"status","fatal_error":{"message":"same fault"}});
        let later =
            serde_json::json!({"event":"status","fatal_error":{"message":"distinct fault"}});
        let error = WorkerShutdownError::FatalEvents {
            events: vec![first.clone(), first.clone(), later.clone()],
            status: ExitStatus::default(),
            eof: false,
            protocol_errors: vec!["independent protocol fault".into()],
            summary_exit_mismatch: None,
        };
        let mut reported = Some(first.clone());
        let report = error.background_report(|event| {
            if reported.as_ref() == Some(event) {
                reported.take();
                true
            } else {
                false
            }
        });
        assert_eq!(report.matches(&first.to_string()).count(), 1);
        assert_eq!(report.matches(&later.to_string()).count(), 1);
        assert!(report.contains("1 event(s) already reported"), "{report}");
        assert!(report.contains("stdout EOF not confirmed"), "{report}");
        assert!(report.contains("independent protocol fault"), "{report}");
        assert!(
            report.contains(&ExitStatus::default().to_string()),
            "{report}"
        );
    }
}
