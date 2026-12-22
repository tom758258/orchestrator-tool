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
    fn scan(instance: &ToolInstance, steps: &[Step]) -> Self {
        let mut controls = Self::default();
        if let ToolSetup::Wavegen(setup) = &instance.setup {
            for args in setup.channels() {
                controls.include("set-output", args);
            }
        }
        controls.visit(&instance.id, steps);
        controls
    }

    fn visit(&mut self, id: &ToolInstanceId, steps: &[Step]) {
        for step in steps {
            match step.kind() {
                StepKind::ToolAction {
                    target,
                    action,
                    arguments,
                    ..
                } if target == id => self.include(action.as_str(), arguments),
                StepKind::For { body, .. } | StepKind::While { body, .. } => self.visit(id, body),
                StepKind::If {
                    then_steps,
                    else_steps,
                    ..
                } => {
                    self.visit(id, then_steps);
                    self.visit(id, else_steps);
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
        && Controls::scan(instance, steps).writes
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

pub(crate) struct ForegroundWavegen {
    mode: ExecutionMode,
    context: Value,
    caps: Value,
    connection: Option<(&'static str, &'static str)>,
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
            let transport = transport(
                arg("--resource").ok_or("Missing Wavegen resource")?,
                backend,
                Some(model),
            )?;
            (model, Some((backend_name(backend), transport)))
        } else {
            if context["planning_model_id"] != SIMULATION_MODEL {
                return Err("Wavegen simulation requires 33512B".into());
            }
            (SIMULATION_MODEL, None)
        };
        Ok(Self {
            mode,
            context: context.clone(),
            caps: capabilities(spec.executable(), model)?,
            connection,
            outputs: [Responsibility::None; 3],
            synchronized: true,
            last_terminal: None,
        })
    }

    fn channel_count(&self) -> usize {
        self.caps["capabilities"]["channel_count"].as_u64().unwrap() as usize
    }

    pub(crate) fn setup(
        &mut self,
        session: &WorkerSession,
        instance: &ToolInstance,
        steps: &[Step],
        timeout: Duration,
        stop: &WorkflowStop,
    ) -> Result<(), String> {
        let controls = Controls::scan(instance, steps);
        self.submit(session, "identify", &json!({}), timeout)?;
        for (i, controlled) in controls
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
        if controls.sync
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
        let targets: &[usize] = match cmd {
            "sync-output" => &[2],
            "output" if args["channel"] == "all" => &[0, 1],
            "output" if args["channel"] == 2 => &[1],
            "output" => &[0],
            _ => &[],
        };
        let on = args["enabled"] == true || args["state"] == "on";
        let prior = self.outputs;
        for &i in targets {
            self.outputs[i] = if on {
                Responsibility::NeedsOff
            } else {
                Responsibility::Unconfirmed
            };
        }
        // No further instrument commands until admission, terminal and idle agree.
        self.synchronized = false;
        let mut rejection = None;
        let terminal = match session.run_async_job_with_rejection(
            cmd,
            args,
            Some(self.context.clone()),
            &format!("wavegen-{}", NEXT_JOB.fetch_add(1, Ordering::Relaxed)),
            timeout,
            |status, reply| rejection = Some((status, reply["error"].clone())),
        ) {
            Ok(t) => t,
            Err(error) => {
                if let Some((status, detail)) = rejection {
                    if on {
                        self.outputs = prior;
                    }
                    self.synchronized = status == 400
                        && super::super::wait_idle(session, self.last_terminal.as_ref(), deadline)
                            .is_ok();
                    return Err(format!("{error}. Wavegen rejection: {detail}"));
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
            return Err(format!("Wavegen {cmd} failed: {error}"));
        }
        let result = &terminal["result"];
        if result["identity"]["canonical_model_id"] != self.caps["model"]["model_id"]
            || self.connection.is_some_and(|(backend, transport)| {
                result["backend"] != backend || result["transport"] != transport
            })
        {
            return Err(format!(
                "Wavegen {cmd} missing or mismatched model/connection evidence"
            ));
        }
        self.synchronized = true;
        let state = if on { "on" } else { "off" };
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
            }
        }
        if !confirmed || !valid_result(cmd, args, result) {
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
    ) -> Vec<WorkflowRunEvent> {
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
            events.push(WorkflowRunEvent::WavegenCleanup {
                instance: id.clone(),
                output: name.to_string(),
                off_confirmed: result == Ok(true),
                failure: result.err().map(|e| {
                    format!("{id} {name} OFF unconfirmed. Check the physical output. {e}")
                }),
            });
        }
        events
    }
}

fn valid_result(cmd: &str, args: &Value, r: &Value) -> bool {
    let state = |v: &Value| matches!(v.as_str(), Some("on" | "off"));
    let selected = r["channel"] == args["channel"];
    if args["verify_readback"] == true && r["readback_verified"] != true {
        return false;
    }
    match cmd {
        "identify" => {
            r["identity"]["model_supported"] == true && r["identity"]["manufacturer"].is_string()
        }
        "status" => {
            selected
                && state(&r["output_state"])
                && r["function"].is_string()
                && r["load"].is_string()
                && r["offset_v"].is_number()
                && ["frequency_hz", "amplitude", "bandwidth_hz", "bit_rate_bps"]
                    .iter()
                    .all(|key| r.get(*key).is_some_and(|v| v.is_null() || v.is_number()))
        }
        "dual-channel-status" => ["1", "2"].iter().all(|ch| {
            state(&r["channel_status"][*ch]["output_state"])
                && r["channel_status"][*ch]["function"].is_string()
        }),
        "readback-advanced" => {
            selected && r["settings"].is_object() && r["advanced_mode"].is_string()
        }
        "readback-sync" => {
            state(&r["settings"]["sync_state"])
                && matches!(r["source_channel"].as_u64(), Some(1 | 2))
        }
        "readback-output" | "readback-waveform" => {
            selected
                && state(&r["settings"]["output_state"])
                && r["settings"]["load"].is_string()
                && (cmd != "readback-waveform" || r["function"].is_string())
        }
        "configure-sync" => {
            r["readback_verified"] == true
                && r["source_channel"] == args["source_channel"]
                && r["sync_state"] == "off"
                && r["sync_mode"] == args["mode"]
                && r["polarity"] == args["polarity"]
        }
        "phase-sync" => r["executed"] == true && r["phase_settings_preserved"] == true,
        "output" | "sync-output" => true, // Per-output evidence checked separately.
        "trigger" => r["identity"]["model_supported"] == true,
        "configure-output" => {
            selected
                && r["output_state"] == "off"
                && args.as_object().is_some_and(|fields| {
                    fields.iter().all(|(key, value)| match key.as_str() {
                        "load" => r[key].is_string(),
                        "voltage_limit_low" | "voltage_limit_high" => r[key].is_number(),
                        _ => r[key] == *value,
                    })
                })
        }
        _ => {
            selected
                && r["output_state"] == "off"
                && r["load"].is_string()
                && (if cmd == "configure-dc" {
                    r["voltage_v"].is_number()
                } else {
                    r["amplitude_vpp"].is_number()
                        && r["offset_v"].is_number()
                        && match cmd {
                            "configure-noise" => r["bandwidth_hz"].is_number(),
                            "configure-prbs" => r["bit_rate_bps"].is_number(),
                            c if c.ends_with("-list-sweep") => {
                                r["frequencies_hz"].as_array().is_some_and(|list| {
                                    list.len()
                                        == args["frequencies_hz"].as_array().map_or(0, Vec::len)
                                        && list.iter().all(Value::is_number)
                                })
                            }
                            c if c.ends_with("-sweep") => {
                                r["start_frequency_hz"].is_number()
                                    && r["stop_frequency_hz"].is_number()
                            }
                            _ => r["frequency_hz"].is_number(),
                        }
                })
                && ["am", "fm", "pm", "fsk", "bpsk", "sum", "pwm", "burst"]
                    .iter()
                    .all(|key| !args[*key].is_object() || r[*key].is_object())
        }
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
