mod cli_help;
mod example_cli;
mod run_cli;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use clap::{Parser, Subcommand};
use orchestrator_tool::{
    PRODUCT_NAME, VERSION,
    adapters::{electronicload, meters, powers, wavegen},
    config::{Config, ConfigError},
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
        /// Tool ID to check.
        tool_id: String,
    },
}

fn dispatch(cli: Cli) -> ExitCode {
    let Cli { config, command } = cli;

    match command {
        CliCommand::Validate(args) => args.execute(config.as_deref()),
        CliCommand::Run(args) => args.execute(config.as_deref()),
        CliCommand::UserGuide(args) => args.run(),
        CliCommand::Example(args) => args.run(),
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

fn tools_worker_check(config_path: Option<&Path>, raw_tool_id: &str) -> ExitCode {
    let tool_id = match raw_tool_id {
        "meters" => ToolId::meters(),
        "powers" => ToolId::powers(),
        "wavegen" => ToolId::wavegen(),
        "electronicload" => ToolId::electronicload(),
        _ => {
            eprintln!("{PRODUCT_NAME}: worker check is not supported for tool {raw_tool_id:?}");
            return ExitCode::FAILURE;
        }
    };
    let definition = built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
        .expect("Worker check tool must be built in");
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    if inspection.status() != ExecutableStatus::Available {
        eprintln!(
            "{PRODUCT_NAME}: {tool_id} executable is {}: {}",
            executable_status_label(inspection.status()),
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        );
        return ExitCode::FAILURE;
    }

    let smoke_error = match raw_tool_id {
        "meters" => meters::run_worker_smoke(
            inspection
                .resolved()
                .path()
                .expect("available executable has a path"),
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err()
        .map(|error| error.to_string()),
        "powers" => powers::run_worker_smoke(
            inspection
                .resolved()
                .path()
                .expect("available executable has a path"),
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err()
        .map(|error| error.to_string()),
        "wavegen" => wavegen::run_worker_smoke(
            inspection.resolved().path().expect("available executable"),
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        "electronicload" => electronicload::run_worker_smoke(
            inspection
                .resolved()
                .path()
                .expect("available executable has a path"),
            WORKER_STARTUP_TIMEOUT,
            WORKER_ACTION_TIMEOUT,
            WORKER_SHUTDOWN_TIMEOUT,
        )
        .err(),
        _ => unreachable!(),
    };
    if let Some(error) = smoke_error {
        eprintln!("{PRODUCT_NAME}: {error}");
        return ExitCode::FAILURE;
    }

    println!("{tool_id}\n");
    println!("  executable: available");
    println!("  manifest: compatible");
    println!("  worker-check: passed\n");
    println!("Worker check passed.");
    ExitCode::SUCCESS
}

fn doctor(config_path: Option<&Path>) -> ExitCode {
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("{PRODUCT_NAME} {VERSION}\n");

    println!("Application");
    println!("  directory: {}", application_dir.display());
    println!("  status: ok\n");

    println!("Configuration");
    match config_path {
        Some(path) => {
            println!("  path: {}", path.display());
            println!("  status: ok\n");
        }
        None => println!("  status: not specified\n"),
    }

    println!("External tools");
    let mut available = 0;
    let mut missing = 0;
    let mut not_file = 0;
    let mut not_configured = 0;

    let inspections = match inspect_built_in_tools(&application_dir, &config) {
        Ok(inspections) => inspections,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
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
        println!(
            "  {:<11}{}",
            doctor_status_label(status),
            inspection.resolved().tool_id()
        );
    }

    println!("\nSummary");
    println!("  available: {available}");
    println!("  missing: {missing}");
    println!("  not-file: {not_file}");
    println!("  not-configured: {not_configured}");

    ExitCode::SUCCESS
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

fn tools_list(config_path: Option<&Path>) -> ExitCode {
    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let inspections = match inspect_built_in_tools(&application_dir, &config) {
        Ok(inspections) => inspections,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    for inspection in &inspections {
        println!(
            "{}\n  status: {}\n  source: {}\n  path: {}\n",
            inspection.resolved().tool_id(),
            executable_status_label(inspection.status()),
            executable_source_label(inspection.resolved().source()),
            inspection
                .resolved()
                .path()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "not configured".to_owned())
        );
    }

    ExitCode::SUCCESS
}

fn tools_inspect(config_path: Option<&Path>, raw_tool_id: &str) -> ExitCode {
    let tool_id = match ToolId::new(raw_tool_id) {
        Ok(id) => id,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: invalid tool ID {raw_tool_id:?}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let definition = match built_in_tool_definitions()
        .into_iter()
        .find(|definition| definition.id() == &tool_id)
    {
        Some(definition) => definition,
        None => {
            eprintln!("{PRODUCT_NAME}: unknown tool ID {tool_id}");
            return ExitCode::FAILURE;
        }
    };

    let (config, application_dir) = match diagnostic_context(config_path) {
        Ok(context) => context,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let inspection = match inspect_tool(&application_dir, &config, &definition) {
        Ok(inspection) => inspection,
        Err(error) => {
            eprintln!("{PRODUCT_NAME}: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("{}", inspection.resolved().tool_id());
    println!();
    println!("  executable");
    println!(
        "    status: {}",
        executable_status_label(inspection.status())
    );
    println!(
        "    source: {}",
        executable_source_label(inspection.resolved().source())
    );
    println!(
        "    path: {}",
        inspection
            .resolved()
            .path()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "not configured".to_owned())
    );
    println!();

    if inspection.status() != ExecutableStatus::Available {
        println!("  manifest");
        println!("    status: not-probed");
        return ExitCode::SUCCESS;
    }

    match probe_manifest(
        inspection
            .resolved()
            .path()
            .expect("available executable has a path"),
        &tool_id,
    ) {
        Ok(probe) => {
            println!("  manifest");
            println!("    tool-id: {}", probe.manifest().tool_id());
            println!("    tool-version: {}", probe.manifest().tool_version());
            println!("    schema-version: {}", probe.manifest().schema_version());
            println!();
            println!("  worker-protocol");
            println!(
                "    policy: {}",
                probe.manifest().worker_protocol().compatibility_policy()
            );
            let versions = probe
                .manifest()
                .worker_protocol()
                .schema_versions()
                .iter()
                .map(|version| version.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            println!("    schema-versions: {versions}");
            println!();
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
            println!("  compatibility: {label}");
            if let Some(reason) = integration_issue {
                println!("  reason: {reason}");
            }

            let stderr = probe.stderr().trim();
            if !stderr.is_empty() {
                println!();
                println!("  manifest stderr:");
                println!("    {stderr}");
            }

            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("  manifest");
            println!("    status: error");
            println!("    reason: {error}");
            ExitCode::FAILURE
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

fn main() -> ExitCode {
    dispatch(Cli::parse())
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
        for expected in ["powers", "meters", "electronicload", "wavegen"] {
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
