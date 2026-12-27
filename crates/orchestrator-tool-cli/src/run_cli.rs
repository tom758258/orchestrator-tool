//! Terminal and automation interface for saved Templates.
mod output;

use clap::{Args, ValueEnum};
use orchestrator_tool::{
    adapters::{scopes, serial::send_files},
    background::{BackgroundCsvOptions, SharedBackgroundStore},
    background_export::{BackgroundExportFormat, check_background_output_names},
    config::{Config, ConfigError},
    diagnostics,
    discovery::current_application_dir,
    live_run::{
        LiveAccess, LiveTarget, LiveWarning, authorize_live, live_targets, prepare_confirmed_live,
        try_live_lock,
    },
    run::{ExecutionMode, RunOutput, WorkflowStop, run_prepared},
    run_failure::RunStage,
    run_preparation::{prepare_worker_launch_specs, validate_run_inputs},
    stream_csv::StreamCsvOptions,
    template::Template,
    tool::ToolId,
};
use output::Report;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc,
    time::Duration,
};

const APP_ID: &str = "io.github.tom758258.orchestrator-tool";

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Simulation,
    Live,
}

impl From<Mode> for ExecutionMode {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Simulation => Self::Simulate,
            Mode::Live => Self::Live,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum)]
enum Format {
    Csv,
    Xlsx,
    StreamCsv,
}

impl Format {
    fn background_export(self) -> Option<BackgroundExportFormat> {
        match self {
            Self::StreamCsv => None,
            Self::Csv => Some(BackgroundExportFormat::Csv),
            Self::Xlsx => Some(BackgroundExportFormat::Xlsx),
        }
    }
}

#[derive(Debug, Args)]
pub struct Validate {
    template: PathBuf,
    /// Also check mode-specific local inputs. Live prints the targets and approval code.
    #[arg(long)]
    mode: Option<Mode>,
    /// Print one JSON document on stdout.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
pub struct Run {
    template: PathBuf,
    /// Live requires an interactive confirmation or a previously approved code.
    #[arg(long)]
    mode: Mode,
    /// Root for a new, unique run directory.
    #[arg(long, default_value = "Results", value_name = "DIR")]
    output_dir: PathBuf,
    /// Export at completion or stream CSV during execution.
    #[arg(long, default_value = "csv")]
    format: Format,
    /// Also export raw bytes from Serial RX background datasets.
    #[arg(long)]
    serial_bin: bool,
    /// Print one JSON summary on stdout. Messages and prompts go to stderr.
    #[arg(long)]
    json: bool,
    /// Code from a reviewed validate --mode live preview. Live only.
    #[arg(long, value_name = "CODE")]
    confirm_live: Option<String>,
}

fn app_dir(base: Option<PathBuf>) -> Result<PathBuf, String> {
    base.map(|dir| dir.join(APP_ID))
        .ok_or_else(|| "User application directory unavailable".into())
}

fn load_config(path: Option<&Path>) -> Result<Config, String> {
    if let Some(path) = path {
        return Config::load(path).map_err(|e| e.to_string());
    }
    match Config::load(app_dir(dirs::config_dir())?.join("orchestrator.toml")) {
        Ok(config) => Ok(config),
        Err(ConfigError::Read { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            Ok(Config::default())
        }
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Serialize)]
struct Review {
    targets: Vec<LiveTarget>,
    confirmation_code: String,
}

impl Review {
    fn new(template: &Template, config: &Config) -> Result<Self, String> {
        let targets = live_targets(template, config)?;
        // Canonical JSON object ordering, document order for steps and file digests.
        let mut definition: Value =
            serde_json::from_str(&template.to_json_string().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        definition.sort_all_objects();
        let mut digest = Sha256::new();
        digest.update(serde_json::to_vec(&(definition, &targets)).map_err(|e| e.to_string())?);
        for (id, path) in send_files(template) {
            let error = |e| format!("Step {id}, {path}: {e}");
            let mut file = File::open(&path).map_err(error)?;
            let mut contents = Sha256::new();
            let mut buffer = [0; 16384];
            loop {
                let size = file.read(&mut buffer).map_err(error)?;
                if size == 0 {
                    break;
                }
                contents.update(&buffer[..size]);
            }
            digest.update(contents.finalize());
        }
        let mut confirmation_code = String::with_capacity(64);
        for byte in digest.finalize() {
            use std::fmt::Write;
            write!(confirmation_code, "{byte:02x}").unwrap();
        }
        Ok(Self {
            targets,
            confirmation_code,
        })
    }

    fn display(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "Live may change equipment state. Check every target and the saved workflow."
        )?;
        for target in &self.targets {
            writeln!(
                out,
                "{} ({}), {} via {}\n  {}",
                target.id,
                target.tool,
                target.resource,
                json!(target.backend).as_str().unwrap_or_default(),
                target.executable.display()
            )?;
            if let Some(identity) = &target.identity {
                writeln!(out, "  Saved identity: {}", json!(identity))?;
            }
            for warning in &target.warnings {
                writeln!(
                    out,
                    "  Warning: {}",
                    match warning {
                        LiveWarning::PowersOutput =>
                            "Power outputs may change. Verify wiring and limits.",
                        LiveWarning::WavegenOn =>
                            "Wavegen Output or Sync may turn ON. Verify wiring, load and voltage limits.",
                        LiveWarning::LoadInputOn =>
                            "Electronic Load Input may turn ON. Verify source and DUT limits and independent cutoff.",
                        LiveWarning::Meters10A =>
                            "Verify the meter's 10 A input terminal and wiring.",
                    }
                )?;
            }
        }
        Ok(())
    }

    fn approve(&self, code: Option<&str>, stop: &WorkflowStop) -> Result<bool, String> {
        if let Some(code) = code {
            return if self.confirmation_code == code {
                Ok(true)
            } else {
                Err("Live approval does not match. Review validate --mode live again.".into())
            };
        }
        if !(io::stdin().is_terminal() && io::stderr().is_terminal()) {
            return Err(
                "Non-interactive Live requires --confirm-live with a previously approved code"
                    .into(),
            );
        }
        #[cfg(unix)]
        crate::require_writable(io::stderr()).map_err(|e| e.to_string())?;
        self.display(io::stderr()).map_err(|e| e.to_string())?;
        // The operator must see the approval prompt before any Live action.
        write!(
            io::stderr(),
            "Type YES to run Live, or press Enter to cancel: "
        )
        .map_err(|e| e.to_string())?;
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = sender.send(
                io::stdin()
                    .read_line(&mut line)
                    .map(|_| line.trim() == "YES"),
            );
        });
        while !stop.is_requested() {
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(reply) => return reply.map_err(|e| e.to_string()),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("Live confirmation input failed".into()),
            }
        }
        Ok(false)
    }
}

struct Validation {
    review: Option<Review>,
    referenced_tools: Vec<String>,
}

impl Validate {
    fn check(&self, path: Option<&Path>) -> Result<Validation, String> {
        let template = Template::load_from_file(&self.template).map_err(|e| e.to_string())?;
        if let Some(mode) = self.mode {
            validate_run_inputs(&template, mode.into())?;
        }
        let mut referenced_tools = Vec::new();
        for instance in template.referenced_tool_instances() {
            let tool = instance.tool.as_str();
            if !referenced_tools.iter().any(|id| id == tool) {
                referenced_tools.push(tool.to_owned());
            }
        }
        let review = if self.mode == Some(Mode::Live) {
            let config = if path.is_none() && referenced_tools.is_empty() {
                Config::default()
            } else {
                load_config(path)?
            };
            Some(Review::new(&template, &config)?)
        } else {
            if path.is_some() {
                load_config(path)?;
            }
            None
        };
        Ok(Validation {
            review,
            referenced_tools,
        })
    }

    pub fn execute(self, path: Option<&Path>) -> io::Result<ExitCode> {
        let result = self.check(path);
        let scope = match self.mode {
            None => "template",
            Some(Mode::Simulation) => "simulation",
            Some(Mode::Live) => "live",
        };
        let mut stdout = io::stdout().lock();
        if self.json {
            let mut data = json!({
                "valid": result.is_ok(),
                "referenced_tools": result.as_ref().ok().map(|v| &v.referenced_tools),
                "scope": scope,
                "diagnostics": result.as_ref().err().into_iter().collect::<Vec<_>>()
            });
            if let Ok(Validation {
                review: Some(review),
                ..
            }) = &result
            {
                data["live"] = json!(review);
            }
            crate::write_json_line(&mut stdout, &data)?;
        } else {
            match &result {
                Ok(Validation { review, .. }) => {
                    writeln!(stdout, "Valid ({scope} checks, no external tools started).")?;
                    if let Some(review) = review {
                        review.display(&mut stdout)?;
                        writeln!(
                            stdout,
                            "Live confirmation code: {}",
                            review.confirmation_code
                        )?;
                    }
                }
                Err(e) => diagnostics::emit(&format!("{e}\n")),
            }
        }
        Ok(if result.is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        })
    }
}

impl Run {
    pub fn execute(self, path: Option<&Path>) -> io::Result<ExitCode> {
        let mut report = Report::new(self.mode);
        if let Err(error) = self.run(path, &mut report) {
            report.error(report.stage, error);
        }
        report.finish(self.json)
    }

    fn run(&self, path: Option<&Path>, report: &mut Report) -> Result<(), String> {
        if self.confirm_live.is_some() && self.mode != Mode::Live {
            return Err("--confirm-live requires --mode live".into());
        }
        let template = Template::load_from_file(&self.template).map_err(|e| e.to_string())?;
        let mode = self.mode.into();
        validate_run_inputs(&template, mode)?;
        if self.serial_bin
            && !template.backgrounds().iter().any(|b| {
                template
                    .tool_instances()
                    .iter()
                    .any(|i| i.id == b.tool_instance_id && i.tool == ToolId::serial())
            })
        {
            return Err("--serial-bin requires a Serial RX background".into());
        }
        report.stage = "configuration";
        let mut config = load_config(path)?;
        let app = current_application_dir().map_err(|e| e.to_string())?;
        let stop = WorkflowStop::default();
        let signal = stop.clone();
        ctrlc::set_handler(move || signal.request()).map_err(|e| e.to_string())?;

        let mut guard = None;
        let mut authorizations = Vec::new();
        let specs = if self.mode == Mode::Live {
            report.stage = "confirmation";
            let review = Review::new(&template, &config)?;
            if !review.approve(self.confirm_live.as_deref(), &stop)? {
                report.cancelled = true;
                return Ok(());
            }
            report.stage = "live_lock";
            guard = Some(try_live_lock(
                &app_dir(dirs::data_local_dir())?,
                LiveAccess::Exclusive,
            )?);
            report.stage = "confirmation";
            config = load_config(path)?;
            if Review::new(&template, &config)?.confirmation_code != review.confirmation_code {
                return Err("Live inputs changed after confirmation. Review the run again.".into());
            }
            report.stage = "preparation";
            let mut specs = prepare_confirmed_live(&template, &app, &config, &review.targets)?;
            report.stage = "authorization";
            authorizations =
                authorize_live(
                    &template,
                    &config,
                    &mut specs,
                    || app_dir(dirs::cache_dir()),
                )?;
            specs
        } else {
            report.stage = "preparation";
            prepare_worker_launch_specs(&template, mode, &app, &config)?
        };
        if stop.is_requested() {
            report.cancelled = true;
            return Ok(());
        }
        // ctrlc has already spawned its handler thread. Leave SIGINT to that
        // thread during execution. A second interrupt on a timed socket can
        // break an in-flight safety command even with SA_RESTART.
        #[cfg(unix)]
        {
            use nix::sys::signal::{SigSet, Signal};
            let mut interrupts = SigSet::empty();
            interrupts.add(Signal::SIGINT);
            interrupts.thread_block().map_err(|e| e.to_string())?;
        }
        report.stage = "output";
        let dir = output::create_dir(&self.output_dir)
            .map_err(|e| format!("{}: {e}", self.output_dir.display()))?;
        report.output_dir = Some(dir.display().to_string());
        check_background_output_names(template.workflow(), &dir, self.format.background_export())?;
        let streaming = self.format == Format::StreamCsv;
        let pages = template.workflow().output_pages();
        output::check_foreground(&dir, pages, self.format)?;
        let scopes = dir.join("Scopes");
        scopes::check_output_paths(&template, &scopes)?;
        let csv = (streaming && !pages.is_empty()).then(|| StreamCsvOptions::all_pages(&dir));
        let background_csv =
            (streaming && !template.backgrounds().is_empty()).then(|| BackgroundCsvOptions {
                output_folder: dir.clone(),
                ..Default::default()
            });
        let backgrounds = SharedBackgroundStore::default();
        let mut rows = Vec::new();
        let mut stream = None;
        report.init_pages(pages);
        diagnostics::emit(&format!(
            "Running {} in {}\n",
            template.name(),
            dir.display()
        ));
        let (workflow, result) = run_prepared(
            &template,
            mode,
            &specs,
            RunOutput {
                application_dir: &app,
                foreground_csv: csv.as_ref(),
                background_csv,
                scopes_folder: Some(&scopes),
            },
            backgrounds.clone(),
            stop,
            |status| stream = Some(status),
            |event| report.observe(event, (!streaming).then_some(&mut rows)),
            |_| false,
        );
        for file in authorizations {
            if let Err(error) = file.close() {
                report.error("cleanup", error);
            }
        }
        drop(guard);
        report.workflow_status = workflow;
        if let Err(error) = result {
            for issue in error.issues {
                let stage = match issue.stage {
                    RunStage::Execution => "execution",
                    RunStage::Stream => "stream",
                    RunStage::Cleanup => "cleanup",
                    RunStage::Shutdown => "shutdown",
                };
                report.error(stage, issue.message);
            }
        }
        report.export(&template, &dir, &rows, &backgrounds, stream, self);
        Ok(())
    }
}
