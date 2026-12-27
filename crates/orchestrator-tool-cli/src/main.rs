mod cli_help;
mod docs_cli;
mod example_cli;
mod run_cli;

use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{Parser, Subcommand};
use orchestrator_tool::{
    PRODUCT_NAME, VERSION,
    adapters::{electronicload, meters, powers, scopes, serial, wavegen},
    config::{Config, ConfigError},
    diagnostics,
    discovery::{
        ExecutablePathSource, ExecutableStatus, built_in_tool_definitions, current_application_dir,
    },
    inspection::{ToolInspection, inspect_built_in_tools, inspect_tool},
    manifest::WorkerCompatibility,
    manifest_probe::probe_manifest,
    tool::ToolId,
};
use serde_json::{Value, json};

/// Coordinates external tools.
#[derive(Debug, Parser)]
#[command(name = PRODUCT_NAME, version = VERSION)]
struct Cli {
    /// Path to the orchestrator configuration file.
    #[arg(long, global = true, value_name = "PATH")]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: CliCommand,
}

#[derive(Debug, Subcommand)]
enum CliCommand {
    /// Validate an existing Template without starting external programs.
    Validate(run_cli::Validate),
    /// Run a saved Template without opening Desktop.
    Run(run_cli::Run),
    /// Open the bundled offline CLI user guide.
    UserGuide(cli_help::UserGuideArgs),
    /// Creates, validates and packages Example source directories.
    Example(example_cli::ExampleArgs),
    /// Export offline authoring guides, schemas and official Examples.
    #[command(subcommand)]
    Docs(docs_cli::Docs),
    /// Checks the orchestrator environment.
    Doctor {
        /// Print one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Manages external tools.
    Tools {
        #[command(subcommand)]
        command: ToolsCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ToolsCommand {
    /// Lists external tools.
    List {
        /// Print one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Inspects a single external tool.
    Inspect {
        /// Tool ID to inspect.
        tool_id: String,
        /// Print one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
    /// Runs a Worker diagnostic for one external tool.
    WorkerCheck {
        /// Simulation tool ID: meters, powers, scopes, serial, wavegen or electronicload.
        tool_id: String,
        /// Print one JSON document on stdout.
        #[arg(long)]
        json: bool,
    },
}

// Rust's standard streams can treat EBADF as a successful write. Check the
// access mode without writing a probe byte or waiting on a full pipe.
#[cfg(unix)]
fn require_writable(fd: impl std::os::fd::AsFd) -> io::Result<()> {
    use nix::fcntl::{FcntlArg::F_GETFL, OFlag, fcntl};

    let mode = fcntl(fd, F_GETFL)? & OFlag::O_ACCMODE.bits();
    if mode != OFlag::O_WRONLY.bits() && mode != OFlag::O_RDWR.bits() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "output descriptor is not writable",
        ));
    }
    Ok(())
}

fn dispatch(cli: Cli) -> io::Result<ExitCode> {
    let Cli { config, command } = cli;

    #[cfg(unix)]
    if !matches!(&command, CliCommand::Example(args) if !args.writes_stdout()) {
        require_writable(io::stdout())?;
    }

    match command {
        CliCommand::Validate(args) => args.execute(config.as_deref()),
        CliCommand::Run(args) => args.execute(config.as_deref()),
        CliCommand::UserGuide(args) => args.run(),
        CliCommand::Example(args) => args.run(),
        CliCommand::Docs(command) => command.run(),
        CliCommand::Doctor { json } => inventory(config.as_deref(), json, Inventory::Doctor),
        CliCommand::Tools {
            command: ToolsCommand::List { json },
        } => inventory(config.as_deref(), json, Inventory::List),
        CliCommand::Tools {
            command: ToolsCommand::Inspect { tool_id, json },
        } => tools_inspect(config.as_deref(), &tool_id, json),
        CliCommand::Tools {
            command: ToolsCommand::WorkerCheck { tool_id, json },
        } => tools_worker_check(config.as_deref(), &tool_id, json),
    }
}

const WORKER_STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const WORKER_ACTION_TIMEOUT: Duration = Duration::from_secs(10);
const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

// Send the newline with the document. Formatting directly into Rust's line
// buffer can leave a failed write queued for another flush at process exit.
fn write_json_line(out: &mut impl Write, data: &Value) -> io::Result<()> {
    out.write_all(format!("{data}\n").as_bytes())
}

fn diagnostic_json(
    mut data: Value,
    stage: Option<&str>,
    message: Option<String>,
) -> io::Result<ExitCode> {
    data["error_stage"] = json!(stage);
    data["diagnostics"] = json!(message.into_iter().collect::<Vec<_>>());
    write_json_line(&mut io::stdout().lock(), &data)?;
    Ok(if stage.is_some() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn failure(json: bool, data: Value, stage: &str, message: String) -> io::Result<ExitCode> {
    if json {
        return diagnostic_json(data, Some(stage), Some(message));
    }
    diagnostics::emit(&format!("{PRODUCT_NAME}: {message}\n"));
    Ok(ExitCode::FAILURE)
}

fn tools_worker_check(
    config_path: Option<&Path>,
    raw_tool_id: &str,
    json: bool,
) -> io::Result<ExitCode> {
    let failed = |stage, message| {
        failure(
            json,
            json!({"tool": raw_tool_id, "mode": "simulation", "passed": false}),
            stage,
            message,
        )
    };
    let tool_id = match raw_tool_id {
        "meters" => ToolId::meters(),
        "powers" => ToolId::powers(),
        "scopes" => ToolId::scopes(),
        "serial" => ToolId::serial(),
        "wavegen" => ToolId::wavegen(),
        "electronicload" => ToolId::electronicload(),
        _ => {
            return failed(
                "tool",
                format!("worker check is not supported for tool {raw_tool_id:?}"),
            );
        }
    };
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
        .expect("Worker check tool must be built in");
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => return failed("context", error),
    };
    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => return failed("inspection", error.to_string()),
    };

    if inspection.status() != ExecutableStatus::Available {
        return failed(
            "executable",
            format!(
                "{tool_id} executable is {}: {}",
                executable_status_label(inspection.status()),
                inspection
                    .resolved()
                    .path()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "not configured".to_owned())
            ),
        );
    }

    let path = inspection.resolved().path().expect("available executable");
    let smoke_error = match raw_tool_id {
        "meters" => meters::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err()
        .map(|e| e.to_string()),
        "powers" => powers::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err()
        .map(|e| e.to_string()),
        "scopes" => scopes::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        "serial" => serial::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        "wavegen" => wavegen::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        "electronicload" => electronicload::run_worker_smoke(
            path,
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        _ => unreachable!(),
    };
    if let Some(error) = smoke_error {
        return failed("worker-check", error);
    }
    if json {
        return diagnostic_json(
            json!({"tool": raw_tool_id, "mode": "simulation", "passed": true}),
            None,
            None,
        );
    }
    let mut stdout = io::stdout();
    writeln!(stdout, "{tool_id}\n")?;
    writeln!(stdout, "  executable: available")?;
    writeln!(stdout, "  manifest: compatible")?;
    writeln!(stdout, "  worker-check: passed\n")?;
    writeln!(stdout, "Worker check passed.")?;
    Ok(ExitCode::SUCCESS)
}

fn executable_fields(tool: &str, inspection: Option<&ToolInspection>) -> Value {
    json!({
        "tool": tool,
        "executable_status": inspection.map(|i| executable_status_label(i.status())),
        "source": inspection.map(|i| executable_source_label(i.resolved().source())),
        "path": inspection.and_then(|i| i.resolved().path()).map(|p| p.display().to_string()),
    })
}

enum Inventory {
    Doctor,
    List,
}

fn inventory(config_path: Option<&Path>, json: bool, command: Inventory) -> io::Result<ExitCode> {
    let doctor = matches!(command, Inventory::Doctor);
    let mut stdout = io::stdout();
    let mut data = if doctor {
        json!({
            "version": VERSION,
            "application_dir": null,
            "config_path": config_path.map(|p| p.display().to_string()),
            "tools": null,
            "summary": null,
        })
    } else {
        json!({"tools":null})
    };
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => return failure(json, data, "context", error),
    };
    if doctor && json {
        data["application_dir"] = json!(application_dir.display().to_string());
    }
    if doctor && !json {
        writeln!(stdout, "{PRODUCT_NAME} {VERSION}\n")?;

        writeln!(stdout, "Application")?;
        writeln!(stdout, "  directory: {}", application_dir.display())?;
        writeln!(stdout, "  status: ok\n")?;

        writeln!(stdout, "Configuration")?;
        match config_path {
            Some(path) => {
                writeln!(stdout, "  path: {}", path.display())?;
                writeln!(stdout, "  status: ok\n")?;
            }
            None => writeln!(stdout, "  status: not specified\n")?,
        }

        writeln!(stdout, "External tools")?;
    }
    let mut available = 0;
    let mut missing = 0;
    let mut not_file = 0;
    let mut not_configured = 0;

    let inspections = match inspect_built_in_tools(&application_dir, &config) {
        Ok(inspections) => inspections,
        Err(error) => return failure(json, data, "inspection", error.to_string()),
    };
    if !doctor {
        if json {
            data["tools"] = Value::Array(
                inspections
                    .iter()
                    .map(|i| executable_fields(i.resolved().tool_id().as_str(), Some(i)))
                    .collect(),
            );
            return diagnostic_json(data, None, None);
        }
        return print_tools(&inspections);
    }
    let mut tools = Vec::new();
    for inspection in &inspections {
        let status = inspection.status();

        match status {
            ExecutableStatus::NotConfigured => not_configured += 1,
            ExecutableStatus::Available => available += 1,
            ExecutableStatus::Missing => missing += 1,
            ExecutableStatus::NotFile => not_file += 1,
        }
        if json {
            tools.push(json!({
                "tool": inspection.resolved().tool_id().as_str(),
                "executable_status": executable_status_label(status),
            }));
            continue;
        }
        writeln!(
            stdout,
            "  {:<11}{}",
            doctor_status_label(status),
            inspection.resolved().tool_id()
        )?;
    }

    if json {
        data["tools"] = Value::Array(tools);
        data["summary"] = json!({
            "available": available, "missing": missing,
            "not-file": not_file, "not-configured": not_configured,
        });
        return diagnostic_json(data, None, None);
    }
    writeln!(stdout, "\nSummary")?;
    writeln!(stdout, "  available: {available}")?;
    writeln!(stdout, "  missing: {missing}")?;
    writeln!(stdout, "  not-file: {not_file}")?;
    writeln!(stdout, "  not-configured: {not_configured}")?;

    Ok(ExitCode::SUCCESS)
}

fn diagnostic_context(config_path: Option<&Path>) -> Result<(Config, std::path::PathBuf), String> {
    let config = load_config(config_path).map_err(|error| error.to_string())?;
    let application_dir = current_application_dir()
        .map_err(|error| format!("could not determine application directory: {error}"))?;
    Ok((config, application_dir))
}

fn load_config(config_path: Option<&Path>) -> Result<Config, ConfigError> {
    match config_path {
        Some(path) => Config::load(path),
        None => Ok(Config::default()),
    }
}

fn print_tools(inspections: &[ToolInspection]) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    for inspection in inspections {
        writeln!(
            stdout,
            "{}\n  status: {}\n  source: {}\n  path: {}\n",
            inspection.resolved().tool_id(),
            executable_status_label(inspection.status()),
            executable_source_label(inspection.resolved().source()),
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        )?;
    }

    Ok(ExitCode::SUCCESS)
}

fn inspect_fields(tool: &str, inspection: Option<&ToolInspection>) -> Value {
    let mut data = executable_fields(tool, inspection);
    data["manifest_status"] = json!("not-probed");
    data["tool_version"] = Value::Null;
    data["manifest_schema_version"] = Value::Null;
    data["worker_protocol"] = Value::Null;
    data["compatible"] = Value::Null;
    data
}

fn tools_inspect(
    config_path: Option<&Path>,
    raw_tool_id: &str,
    json: bool,
) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    let failed = |stage, message| failure(json, inspect_fields(raw_tool_id, None), stage, message);
    let tool_id = match ToolId::new(raw_tool_id) {
        Ok(id) => id,
        Err(error) => return failed("tool", format!("invalid tool ID {raw_tool_id:?}: {error}")),
    };

    let definition = match built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
    {
        Some(definition) => definition,
        None => return failed("tool", format!("unknown tool ID {tool_id}")),
    };

    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => return failed("context", error),
    };

    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => return failed("inspection", error.to_string()),
    };

    if !json {
        writeln!(stdout, "{}", inspection.resolved().tool_id())?;
        writeln!(stdout)?;
        writeln!(stdout, "  executable")?;
        writeln!(
            stdout,
            "    status: {}",
            executable_status_label(inspection.status())
        )?;
        writeln!(
            stdout,
            "    source: {}",
            executable_source_label(inspection.resolved().source())
        )?;
        writeln!(
            stdout,
            "    path: {}",
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        )?;
        writeln!(stdout)?;
    }
    let fields = || inspect_fields(raw_tool_id, Some(&inspection));
    if inspection.status() != ExecutableStatus::Available {
        if json {
            return diagnostic_json(fields(), None, None);
        }
        writeln!(stdout, "  manifest")?;
        writeln!(stdout, "    status: not-probed")?;
        return Ok(ExitCode::SUCCESS);
    }

    match probe_manifest(
        inspection
            .resolved()
            .path()
            .expect("available executable has a path"),
        &tool_id,
    ) {
        Ok(probe) => {
            if !json {
                writeln!(stdout, "  manifest")?;
                writeln!(stdout, "    tool-id: {}", probe.manifest().tool_id())?;
                writeln!(
                    stdout,
                    "    tool-version: {}",
                    probe.manifest().tool_version()
                )?;
                writeln!(
                    stdout,
                    "    schema-version: {}",
                    probe.manifest().schema_version()
                )?;
                writeln!(stdout)?;
                writeln!(stdout, "  worker-protocol")?;
                writeln!(
                    stdout,
                    "    policy: {}",
                    probe.manifest().worker_protocol().compatibility_policy()
                )?;
                let versions = probe
                    .manifest()
                    .worker_protocol()
                    .schema_versions()
                    .iter()
                    .map(|version| version.to_string())
                    .collect::<Vec<_>>()
                    .join(", ");
                writeln!(stdout, "    schema-versions: {versions}")?;
                writeln!(stdout)?;
            }
            let compatibility = probe.manifest().worker_compatibility();
            let integration_issue = if matches!(tool_id.as_str(), "electronicload" | "wavegen")
                && compatibility == WorkerCompatibility::Compatible
            {
                (if tool_id == ToolId::wavegen() {
                    wavegen::validate_integration
                } else {
                    electronicload::validate_integration
                })(
                    inspection
                        .resolved()
                        .path()
                        .expect("available executable has a path"),
                    probe.manifest(),
                )
                .err()
            } else {
                None
            };
            let compatible =
                compatibility == WorkerCompatibility::Compatible && integration_issue.is_none();
            if json {
                let mut data = fields();
                let manifest = probe.manifest();
                data["manifest_status"] = json!("success");
                data["tool_version"] = json!(manifest.tool_version());
                data["manifest_schema_version"] = json!(manifest.schema_version());
                data["worker_protocol"] = match manifest.worker_protocol().schema_versions() {
                    [version] => json!(version),
                    _ => Value::Null,
                };
                data["compatible"] = json!(compatible);
                if !probe.stderr().trim().is_empty() {
                    diagnostics::emit(probe.stderr());
                }
                return diagnostic_json(data, None, integration_issue);
            }
            let label = if compatible {
                "compatible"
            } else {
                "incompatible"
            };
            writeln!(stdout, "  compatibility: {label}")?;
            if let Some(reason) = integration_issue {
                writeln!(stdout, "  reason: {reason}")?;
            }

            let stderr = probe.stderr().trim();
            if !stderr.is_empty() {
                writeln!(stdout)?;
                writeln!(stdout, "  manifest stderr:")?;
                writeln!(stdout, "    {stderr}")?;
            }

            Ok(ExitCode::SUCCESS)
        }
        Err(error) => {
            if json {
                let mut data = fields();
                data["manifest_status"] = json!("error");
                return diagnostic_json(data, Some("manifest"), Some(error.to_string()));
            }
            writeln!(stdout, "  manifest")?;
            writeln!(stdout, "    status: error")?;
            writeln!(stdout, "    reason: {error}")?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn executable_status_label(status: ExecutableStatus) -> &'static str {
    match status {
        ExecutableStatus::NotConfigured => "not-configured",
        ExecutableStatus::Available => "available",
        ExecutableStatus::Missing => "missing",
        ExecutableStatus::NotFile => "not-file",
    }
}

fn executable_source_label(source: ExecutablePathSource) -> &'static str {
    match source {
        ExecutablePathSource::Configured => "configured",
        ExecutablePathSource::NotConfigured => "not-configured",
    }
}

fn doctor_status_label(status: ExecutableStatus) -> &'static str {
    match status {
        ExecutableStatus::NotConfigured => "not-configured",
        ExecutableStatus::Available => "[OK]",
        ExecutableStatus::Missing => "[MISSING]",
        ExecutableStatus::NotFile => "[NOT-FILE]",
    }
}

fn execute() -> io::Result<ExitCode> {
    match Cli::try_parse() {
        Ok(cli) => dispatch(cli),
        Err(error) if error.use_stderr() => {
            diagnostics::emit(&error.to_string());
            Ok(ExitCode::from(error.exit_code() as u8))
        }
        // Help and version text are the requested output.
        Err(error) => {
            #[cfg(unix)]
            require_writable(io::stdout())?;
            error.print()?;
            Ok(ExitCode::from(error.exit_code() as u8))
        }
    }
}

fn main() -> ExitCode {
    let result = execute().and_then(|code| {
        io::stdout().flush()?;
        Ok(code)
    });
    if let Err(error) = &result {
        diagnostics::emit(&format!("Could not write CLI output: {error}\n"));
    }
    // Cleanup is finished. Allow a short drain without depending on stderr.
    diagnostics::drain(Duration::from_millis(100));
    result.unwrap_or(ExitCode::FAILURE)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clap::Parser;

    use super::{Cli, CliCommand, ToolsCommand};

    #[test]
    fn user_guide_language_parses() {
        for args in [
            vec!["orchestrator-tool", "user-guide"],
            vec!["orchestrator-tool", "user-guide", "--lang", "en"],
            vec!["orchestrator-tool", "user-guide", "--lang", "zh-TW"],
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert!(matches!(cli.command, CliCommand::UserGuide(_)));
        }
        assert!(Cli::try_parse_from(["orchestrator-tool", "user-guide", "--lang", "fr"]).is_err());
    }

    #[test]
    fn failed_json_is_not_replayed_when_the_line_buffer_closes() {
        use std::io::{self, LineWriter, Write};

        #[derive(Default)]
        struct BrokenPipe(usize);
        impl Write for BrokenPipe {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                self.0 += 1;
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let mut pipe = BrokenPipe::default();
        let result = super::write_json_line(
            &mut LineWriter::new(&mut pipe),
            &serde_json::json!({"tools": []}),
        );
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(pipe.0, 1);
    }

    #[test]
    fn diagnostic_json_is_local_to_the_subcommand() {
        for args in [
            vec!["doctor"],
            vec!["tools", "list"],
            vec!["tools", "inspect", "serial"],
            vec!["tools", "worker-check", "serial"],
        ] {
            assert!(
                Cli::try_parse_from(
                    ["orchestrator-tool"]
                        .into_iter()
                        .chain(args.iter().copied())
                        .chain(["--json"])
                )
                .is_ok()
            );
            assert!(
                Cli::try_parse_from(["orchestrator-tool", "--json"].into_iter().chain(args))
                    .is_err()
            );
        }
    }

    #[test]
    fn doctor_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "doctor"]).unwrap();

        assert!(cli.config.is_none());
        assert!(matches!(cli.command, CliCommand::Doctor { json: false }));
    }

    #[test]
    fn doctor_command_parses_with_config() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "--config", "example.toml", "doctor"])
            .unwrap();

        assert_eq!(cli.config.as_deref(), Some(Path::new("example.toml")));
        assert!(matches!(cli.command, CliCommand::Doctor { json: false }));
    }

    #[test]
    fn tools_list_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "tools", "list"]).unwrap();

        assert!(cli.config.is_none());
        assert!(matches!(
            cli.command,
            CliCommand::Tools {
                command: ToolsCommand::List { json: false }
            }
        ));
    }

    #[test]
    fn tools_list_command_parses_with_config() {
        let cli = Cli::try_parse_from([
            "orchestrator-tool",
            "--config",
            "example.toml",
            "tools",
            "list",
        ])
        .unwrap();

        assert_eq!(cli.config.as_deref(), Some(Path::new("example.toml")));
        assert!(matches!(
            cli.command,
            CliCommand::Tools {
                command: ToolsCommand::List { json: false }
            }
        ));
    }

    #[test]
    fn tools_inspect_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "tools", "inspect", "meters"]).unwrap();

        assert!(cli.config.is_none());
        match cli.command {
            CliCommand::Tools {
                command:
                    ToolsCommand::Inspect {
                        tool_id,
                        json: false,
                    },
            } => assert_eq!(tool_id, "meters"),
            _ => panic!("unexpected command"),
        }
    }

    #[test]
    fn tools_worker_check_commands_parse() {
        for expected in [
            "powers",
            "meters",
            "electronicload",
            "wavegen",
            "scopes",
            "serial",
        ] {
            let cli = Cli::try_parse_from(["orchestrator-tool", "tools", "worker-check", expected])
                .unwrap();

            assert!(cli.config.is_none());
            match cli.command {
                CliCommand::Tools {
                    command:
                        ToolsCommand::WorkerCheck {
                            tool_id,
                            json: false,
                        },
                } => assert_eq!(tool_id, expected),
                _ => panic!("unexpected command"),
            }
        }
    }
}
