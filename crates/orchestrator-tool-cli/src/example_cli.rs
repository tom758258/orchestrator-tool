use std::{
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
};

use clap::{Args, Subcommand};
use orchestrator_tool::{
    diagnostics,
    example::{self, Example, Mode, Report},
};

#[derive(Debug, Args)]
pub(crate) struct ExampleArgs {
    #[command(subcommand)]
    command: ExampleCommand,
}

#[derive(Debug, Subcommand)]
enum ExampleCommand {
    /// Initialize a new editable source directory.
    Init {
        destination: PathBuf,
        #[arg(long)]
        id: String,
        #[arg(long)]
        title: String,
        /// Optional standalone Template to import.
        #[arg(long)]
        template: Option<PathBuf>,
        /// Confirm copying known local Send File dependencies.
        #[arg(long, requires = "template")]
        import_resources: bool,
    },
    /// Validate an Example archive or source directory without running it.
    Validate {
        source: PathBuf,
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        json: bool,
    },
    /// Write a validated Example archive.
    Pack {
        source: PathBuf,
        destination: PathBuf,
        #[arg(long)]
        strict: bool,
        /// Explicitly replace an existing archive after validation.
        #[arg(long)]
        overwrite: bool,
    },
    /// Extract a validated Example into a new source directory.
    Unpack {
        source: PathBuf,
        destination: PathBuf,
    },
    /// Inspect a validated Example's manifest and diagnostics.
    Inspect { source: PathBuf },
    /// Export a standalone Template with permanent execution resources.
    ExtractTemplate {
        source: PathBuf,
        destination: PathBuf,
    },
    /// Export a self-contained, offline HTML document.
    ExportHtml {
        source: PathBuf,
        destination: PathBuf,
        /// Explicitly replace an existing HTML file.
        #[arg(long)]
        overwrite: bool,
    },
}

fn mode(strict: bool) -> Mode {
    if strict { Mode::Strict } else { Mode::Normal }
}

fn print_report(report: &Report, json: bool) -> io::Result<ExitCode> {
    let mut stdout = io::stdout();
    if json {
        writeln!(
            stdout,
            "{}",
            serde_json::json!({
                "valid": report.valid(),
                "diagnostics": report.diagnostics
            })
        )?;
    } else {
        for diagnostic in &report.diagnostics {
            writeln!(stdout, "{:?}: {diagnostic}", diagnostic.severity)?;
        }
        writeln!(
            stdout,
            "{}",
            if report.valid() {
                "Example is valid."
            } else {
                "Example is invalid."
            }
        )?;
    }
    if report.valid() {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

fn print_diagnostics(report: &Report) {
    for diagnostic in &report.diagnostics {
        diagnostics::emit(&format!("{:?}: {diagnostic}\n", diagnostic.severity));
    }
}

impl ExampleArgs {
    #[cfg(unix)]
    pub(crate) fn writes_stdout(&self) -> bool {
        matches!(
            self.command,
            ExampleCommand::Validate { .. } | ExampleCommand::Inspect { .. }
        )
    }

    pub(crate) fn run(self) -> io::Result<ExitCode> {
        let result = match self.command {
            ExampleCommand::Init {
                destination,
                id,
                title,
                template,
                import_resources,
            } => example::init_from_template(
                &destination,
                &id,
                &title,
                template.as_deref(),
                import_resources,
            ),
            ExampleCommand::Validate {
                source,
                strict,
                json,
            } => {
                return print_report(&example::validate(&source, mode(strict)), json);
            }
            ExampleCommand::Pack {
                source,
                destination,
                strict,
                overwrite,
            } => match Example::open(&source, mode(strict)) {
                Ok(example) => {
                    print_diagnostics(&example.report);
                    if !example.report.valid() {
                        return Ok(ExitCode::FAILURE);
                    }
                    // The ZIP writer may emit a diagnostic without a trailing newline.
                    if let Err(error) = example.pack(&destination, overwrite) {
                        diagnostics::emit(&format!("\n{error}\n"));
                        return Ok(ExitCode::FAILURE);
                    }
                    Ok(())
                }
                Err(error) => Err(error),
            },
            ExampleCommand::Unpack {
                source,
                destination,
            } => Example::open(&source, Mode::Normal).and_then(|example| {
                print_diagnostics(&example.report);
                example.unpack(&destination)
            }),
            ExampleCommand::Inspect { source } => {
                return match Example::open(&source, Mode::Normal) {
                    Ok(example) => {
                        writeln!(
                            io::stdout(),
                            "{}",
                            serde_json::to_string_pretty(&example.manifest)
                                .expect("manifest serialization is infallible")
                        )?;
                        print_report(&example.report, false)
                    }
                    Err(error) => print_report(&Report::from_error(error), false),
                };
            }
            ExampleCommand::ExtractTemplate {
                source,
                destination,
            } => Example::open(&source, Mode::Normal).and_then(|example| {
                print_diagnostics(&example.report);
                example.extract_template(&destination)
            }),
            ExampleCommand::ExportHtml {
                source,
                destination,
                overwrite,
            } => Example::open(&source, Mode::Normal).and_then(|example| {
                print_diagnostics(&example.report);
                example.export_html(&destination, overwrite)
            }),
        };
        match result {
            Ok(()) => Ok(ExitCode::SUCCESS),
            Err(error) => {
                diagnostics::emit(&format!("{error}\n"));
                Ok(ExitCode::FAILURE)
            }
        }
    }
}
