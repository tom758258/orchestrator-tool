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
    inspection::{inspect_built_in_tools, inspect_tool},
    manifest::WorkerCompatibility,
    manifest_probe::probe_manifest,
    tool::ToolId,
};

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
    Doctor,
    /// Manages external tools.
    Tools {
        #[command(subcommand)]
        command: ToolsCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ToolsCommand {
    /// Lists external tools.
    List,
    /// Inspects a single external tool.
    Inspect {
        /// Tool ID to inspect.
        tool_id: String,
    },
    /// Runs a Worker diagnostic for one external tool.
    WorkerCheck {
        /// Simulation tool ID: meters, powers, scopes, serial, wavegen or electronicload.
        tool_id: String,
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
        CliCommand::Doctor => doctor(config.as_deref()),
        CliCommand::Tools {
            command: ToolsCommand::List,
        } => tools_list(config.as_deref()),
        CliCommand::Tools {
            command: ToolsCommand::Inspect { tool_id },
        } => tools_inspect(config.as_deref(), &tool_id),
        CliCommand::Tools {
            command: ToolsCommand::WorkerCheck { tool_id },
        } => tools_worker_check(config.as_deref(), &tool_id),
    }
}

const WORKER_STARTUP_TIMEOUT: Duration = Duration::from_secs(10);
const WORKER_ACTION_TIMEOUT: Duration = Duration::from_secs(10);
const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(5);

fn tools_worker_check(config_path: Option<&Path>, raw_tool_id: &str) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    let tool_id = match raw_tool_id {
        "meters" => ToolId::meters(),
        "powers" => ToolId::powers(),
        "scopes" => ToolId::scopes(),
        "serial" => ToolId::serial(),
        "wavegen" => ToolId::wavegen(),
        "electronicload" => ToolId::electronicload(),
        _ => {
            diagnostics::emit(&format!(
                "{PRODUCT_NAME}: worker check is not supported for tool {raw_tool_id:?}\n"
            ));
            return Ok(ExitCode::FAILURE);
        }
    };
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
        .expect("Worker check tool must be built in");
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };
    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    if inspection.status() != ExecutableStatus::Available {
        diagnostics::emit(&format!(
            "{PRODUCT_NAME}: {tool_id} executable is {}: {}\n",
            executable_status_label(inspection.status()),
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        ));
        return Ok(ExitCode::FAILURE);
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
        diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
        return Ok(ExitCode::FAILURE);
    }

    writeln!(stdout, "{tool_id}\n")?;
    writeln!(stdout, "  executable: available")?;
    writeln!(stdout, "  manifest: compatible")?;
    writeln!(stdout, "  worker-check: passed\n")?;
    writeln!(stdout, "Worker check passed.")?;
    Ok(ExitCode::SUCCESS)
}

fn doctor(config_path: Option<&Path>) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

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
    let mut available = 0;
    let mut missing = 0;
    let mut not_file = 0;
    let mut not_configured = 0;

    let inspections = match inspect_built_in_tools(&application_dir, &config) {
        Ok(inspections) => inspections,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    for inspection in &inspections {
        let status = inspection.status();

        match status {
            ExecutableStatus::NotConfigured => not_configured += 1,
            ExecutableStatus::Available => available += 1,
            ExecutableStatus::Missing => missing += 1,
            ExecutableStatus::NotFile => not_file += 1,
        }
        writeln!(
            stdout,
            "  {:<11}{}",
            doctor_status_label(status),
            inspection.resolved().tool_id()
        )?;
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

fn tools_list(config_path: Option<&Path>) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    let inspections = match inspect_built_in_tools(&application_dir, &config) {
        Ok(inspections) => inspections,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    for inspection in &inspections {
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

fn tools_inspect(config_path: Option<&Path>, raw_tool_id: &str) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    let tool_id = match ToolId::new(raw_tool_id) {
        Ok(id) => id,
        Err(error) => {
            diagnostics::emit(&format!(
                "{PRODUCT_NAME}: invalid tool ID {raw_tool_id:?}: {error}\n"
            ));
            return Ok(ExitCode::FAILURE);
        }
    };

    let definition = match built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
    {
        Some(definition) => definition,
        None => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: unknown tool ID {tool_id}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => {
            diagnostics::emit(&format!("{PRODUCT_NAME}: {error}\n"));
            return Ok(ExitCode::FAILURE);
        }
    };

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

    if inspection.status() != ExecutableStatus::Available {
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
            let label = if compatibility == WorkerCompatibility::Compatible
                && integration_issue.is_none()
            {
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
    fn doctor_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "doctor"]).unwrap();

        assert!(cli.config.is_none());
        assert!(matches!(cli.command, CliCommand::Doctor));
    }

    #[test]
    fn doctor_command_parses_with_config() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "--config", "example.toml", "doctor"])
            .unwrap();

        assert_eq!(cli.config.as_deref(), Some(Path::new("example.toml")));
        assert!(matches!(cli.command, CliCommand::Doctor));
    }

    #[test]
    fn tools_list_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "tools", "list"]).unwrap();

        assert!(cli.config.is_none());
        assert!(matches!(
            cli.command,
            CliCommand::Tools {
                command: ToolsCommand::List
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
                command: ToolsCommand::List
            }
        ));
    }

    #[test]
    fn tools_inspect_command_parses() {
        let cli = Cli::try_parse_from(["orchestrator-tool", "tools", "inspect", "meters"]).unwrap();

        assert!(cli.config.is_none());
        match cli.command {
            CliCommand::Tools {
                command: ToolsCommand::Inspect { tool_id },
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
                    command: ToolsCommand::WorkerCheck { tool_id },
                } => assert_eq!(tool_id, expected),
                _ => panic!("unexpected command"),
            }
        }
    }
}
