use super::{Format, Mode, Run};
use orchestrator_tool::{
    adapters::powers::PowersSafeOffResult,
    background::{DatasetMetadata, SharedBackgroundStore},
    background_export::{BackgroundExportFormat, export_dataset_files},
    diagnostics,
    output_file::{OutputFile, OutputWriter},
    run::WorkflowStatus,
    stream_csv::StreamCsvStatus,
    template::Template,
    workflow::{OutputPage, ResultRow, StepOutcome, WorkflowRunEvent},
    workflow_export::{page_datasets, pages_xlsx, write_page_csv},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const WORKBOOK: &str = "Results.xlsx";

fn csv_path(dir: &Path, page: &OutputPage) -> PathBuf {
    dir.join(format!("{}.csv", page.name()))
}

pub(super) fn check_foreground(
    dir: &Path,
    pages: &[OutputPage],
    format: Format,
) -> Result<(), String> {
    match format {
        Format::Csv => pages
            .iter()
            .try_for_each(|page| OutputFile::probe(&csv_path(dir, page))),
        Format::Xlsx if !pages.is_empty() => OutputFile::probe(&dir.join(WORKBOOK)),
        // Streaming opens its actual writers and flushes headers before startup.
        Format::StreamCsv | Format::Xlsx => Ok(()),
    }
}

pub(super) fn create_dir(root: &Path) -> io::Result<PathBuf> {
    let root = std::path::absolute(root)?;
    if root.to_str().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Output directory must be valid UTF-8",
        ));
    }
    fs::create_dir_all(&root)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for index in 1u64.. {
        let path = root.join(format!("run-{stamp}-{index}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

#[derive(Serialize)]
struct Page {
    name: String,
    committed_rows: usize,
}

#[derive(Serialize)]
struct Artifact {
    path: String,
    rows: Option<usize>,
    complete: bool,
}

struct PendingFile {
    output: OutputFile,
    rows: Option<usize>,
    complete: bool,
}

#[derive(Serialize)]
struct Diagnostic {
    stage: &'static str,
    message: String,
}

#[derive(Serialize)]
pub(super) struct Report {
    status: &'static str,
    pub workflow_status: WorkflowStatus,
    mode: Mode,
    pub output_dir: Option<String>,
    pages: Vec<Page>,
    backgrounds: Vec<Value>,
    files: Vec<Artifact>,
    #[serde(skip)]
    pending: Vec<Vec<PendingFile>>,
    cleanup: Vec<Value>,
    errors: Vec<Diagnostic>,
    #[serde(skip)]
    pub stage: &'static str,
    #[serde(skip)]
    pub cancelled: bool,
    #[serde(skip)]
    finished_steps: u64,
    #[serde(skip)]
    last_progress: Instant,
}

impl Report {
    pub fn new(mode: Mode) -> Self {
        Self {
            status: "failed",
            workflow_status: WorkflowStatus::NotStarted,
            mode,
            output_dir: None,
            pages: vec![],
            backgrounds: vec![],
            files: vec![],
            pending: vec![],
            cleanup: vec![],
            errors: vec![],
            stage: "validation",
            cancelled: false,
            finished_steps: 0,
            last_progress: Instant::now(),
        }
    }

    pub fn error(&mut self, stage: &'static str, message: String) {
        self.errors.push(Diagnostic { stage, message });
    }

    pub fn init_pages(&mut self, pages: &[OutputPage]) {
        self.pages = pages
            .iter()
            .map(|page| Page {
                name: page.name().into(),
                committed_rows: 0,
            })
            .collect();
    }

    pub fn observe(&mut self, event: WorkflowRunEvent, rows: Option<&mut Vec<ResultRow>>) {
        match event {
            WorkflowRunEvent::StepCompleted(step) => {
                self.finished_steps += 1;
                if self.last_progress.elapsed() >= Duration::from_millis(250) {
                    let rows: usize = self.pages.iter().map(|p| p.committed_rows).sum();
                    diagnostics::emit(&format!(
                        "Progress: steps finished={}, rows committed={rows}\n",
                        self.finished_steps
                    ));
                    self.last_progress = Instant::now();
                }
                if !step.files().is_empty() {
                    let mut group = Vec::new();
                    // A failed action already reports its own delivery error.
                    // Keep partial files visible without reporting it twice.
                    let inspect = if matches!(step.outcome(), StepOutcome::Succeeded { .. }) {
                        OutputFile::delivered
                    } else {
                        OutputFile::snapshot
                    };
                    for path in step.files() {
                        match inspect(path) {
                            Ok(output) => group.push(PendingFile {
                                output,
                                rows: None,
                                complete: true,
                            }),
                            Err(error) => {
                                self.error("export", format!("{}: {error}", path.display()))
                            }
                        }
                    }
                    if group.len() != step.files().len() {
                        for file in &mut group {
                            file.complete = false;
                        }
                    }
                    self.pending.push(group);
                }
            }
            WorkflowRunEvent::MessageEmitted(message) => diagnostics::emit(message.text()),
            WorkflowRunEvent::ResultRowCommitted(row) => {
                if let Some(page) = self.pages.iter_mut().find(|p| p.name == row.page()) {
                    page.committed_rows += 1;
                    if let Some(rows) = rows {
                        rows.push(row);
                    }
                }
            }
            WorkflowRunEvent::PowersCleanup {
                instance,
                result,
                failure,
            } => {
                let state = match result {
                    Some(PowersSafeOffResult::Live(readback))
                        if readback.output_off_confirmed == Some(true) =>
                    {
                        "confirmed"
                    }
                    Some(PowersSafeOffResult::Simulated) => "simulated",
                    _ => "unconfirmed",
                };
                self.cleanup.push(
                    json!({"instance":instance,"tool":"powers","off":state,"failure":failure}),
                );
            }
            WorkflowRunEvent::WavegenCleanup {
                instance,
                output,
                off_confirmed,
                failure,
            } => {
                self.cleanup
                    .push(json!({"instance":instance,"tool":"wavegen","output":output,
                    "off":off_status(off_confirmed, failure.is_some()),"failure":failure}));
            }
            WorkflowRunEvent::ElectronicLoadCleanup {
                instance,
                off_confirmed,
                failure,
            } => {
                self.cleanup
                    .push(json!({"instance":instance,"tool":"electronicload",
                    "off":off_status(off_confirmed, failure.is_some()),"failure":failure}));
            }
        }
    }

    fn artifact(&mut self, output: OutputFile, rows: Option<usize>, complete: bool) {
        self.pending.push(vec![PendingFile {
            output,
            rows,
            complete,
        }]);
    }

    fn verify_files(&mut self, dir: &Path) {
        for group in std::mem::take(&mut self.pending) {
            let start = self.files.len();
            let mut complete = self.workflow_status == WorkflowStatus::Succeeded;
            for file in group {
                let path = &file.output.path;
                let Some(relative) = path.strip_prefix(dir).ok().and_then(Path::to_str) else {
                    self.error("export", format!("Invalid result path: {}", path.display()));
                    complete = false;
                    continue;
                };
                let rows = match file.output.intact() {
                    Ok(true) => file.rows,
                    Ok(false) => {
                        self.error("export", format!("Result file changed: {}", path.display()));
                        complete = false;
                        None
                    }
                    Err(error) => {
                        self.error("export", format!("{}: {error}", path.display()));
                        complete = false;
                        continue;
                    }
                };
                self.files.push(Artifact {
                    path: relative.into(),
                    rows,
                    complete: file.complete,
                });
            }
            // A waveform and its metadata form one capture.
            if !complete {
                for file in &mut self.files[start..] {
                    file.complete = false;
                }
            }
        }
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
    }

    fn write_foreground(
        &mut self,
        path: &Path,
        rows: usize,
        write: impl FnOnce(OutputWriter) -> Result<(), String>,
    ) {
        let result = OutputFile::create(path)
            .map_err(|error| error.to_string())
            .and_then(|(output, file)| {
                let result = write(file);
                self.artifact(output, result.is_ok().then_some(rows), result.is_ok());
                result
            });
        if let Err(error) = result {
            self.error("export", format!("{}: {error}", path.display()));
        }
    }

    fn foreground(
        &mut self,
        template: &Template,
        dir: &Path,
        rows: &[ResultRow],
        format: Format,
    ) -> Result<(), String> {
        if rows.is_empty() {
            return Ok(());
        }
        let datasets = page_datasets(template.workflow(), rows, None)?;
        if format == Format::Xlsx {
            let path = dir.join(WORKBOOK);
            let bytes = pages_xlsx(&datasets)?;
            self.write_foreground(&path, rows.len(), |mut file| {
                file.write_all(&bytes).map_err(|e| e.to_string())
            });
        } else {
            for dataset in datasets {
                let path = csv_path(dir, dataset.page);
                self.write_foreground(&path, dataset.rows.len(), |file| {
                    write_page_csv(&dataset, file)
                });
            }
        }
        Ok(())
    }

    fn dataset(
        &mut self,
        dir: &Path,
        store: &SharedBackgroundStore,
        data: &DatasetMetadata,
        format: BackgroundExportFormat,
    ) {
        let complete = data.status == "completed" && data.quality != "incomplete";
        let mut files = Vec::new();
        if let Err(error) = export_dataset_files(store, &data.id, dir, format, &mut files) {
            self.error("export", format!("{}: {error}", data.id));
        }
        for file in files {
            self.artifact(file.output, file.rows, complete && file.rows.is_some());
        }
    }

    pub fn export(
        &mut self,
        template: &Template,
        dir: &Path,
        rows: &[ResultRow],
        store: &SharedBackgroundStore,
        stream: Option<StreamCsvStatus>,
        args: &Run,
    ) {
        if let Some(status) = stream {
            for (output, count) in status.page_files.into_values() {
                self.artifact(
                    output,
                    Some(count),
                    status.finished && status.error.is_none(),
                );
            }
        } else if args.format != Format::StreamCsv
            && let Err(error) = self.foreground(template, dir, rows, args.format)
        {
            self.error("export", error);
        }
        let datasets = {
            let data = store.lock().unwrap_or_else(|e| e.into_inner());
            for output in &data.partial_csv {
                self.artifact(output.clone(), Some(0), false);
            }
            data.metadata()
        };
        for data in datasets {
            self.backgrounds.push(json!({
                "id": data.id, "background_id": data.background_id, "tool": data.tool_kind,
                "status": data.status, "quality": data.quality, "rows": data.row_count, "error": data.error,
            }));
            if let Some(output) = &data.csv_file {
                self.artifact(
                    output.clone(),
                    Some(data.csv_rows),
                    data.csv_rows == data.row_count
                        && data.status == "completed"
                        && data.quality != "incomplete",
                );
            }
            if data.row_count == 0 {
                continue;
            }
            if let Some(format) = args.format.background_export() {
                self.dataset(dir, store, &data, format);
            }
            if args.serial_bin && data.tool_kind == "serial" {
                self.dataset(dir, store, &data, BackgroundExportFormat::Bin);
            }
        }
        self.verify_files(dir);
    }

    pub fn finish(mut self, json: bool) -> io::Result<ExitCode> {
        let (status, code) = if !self.errors.is_empty() {
            ("failed", 1)
        } else if self.cancelled {
            ("cancelled", 3)
        } else if self.workflow_status == WorkflowStatus::Stopped {
            ("stopped", 3)
        } else if self.workflow_status == WorkflowStatus::Succeeded {
            ("succeeded", 0)
        } else {
            ("failed", 1)
        };
        self.status = status;
        let mut stdout = io::stdout().lock();
        if json {
            serde_json::to_writer(&mut stdout, &self)?;
            writeln!(stdout)?;
        } else {
            writeln!(
                stdout,
                "Run {status} (workflow: {:?}, mode: {:?})",
                self.workflow_status, self.mode
            )?;
            if let Some(dir) = &self.output_dir {
                writeln!(stdout, "Results: {dir}")?;
            }
            for page in &self.pages {
                writeln!(
                    stdout,
                    "{}: {} committed rows",
                    page.name, page.committed_rows
                )?;
            }
            for data in &self.backgrounds {
                writeln!(
                    stdout,
                    "Dataset {}: {} rows, {} ({})",
                    data["id"], data["rows"], data["status"], data["quality"]
                )?;
            }
            for file in &self.files {
                writeln!(
                    stdout,
                    "  {}{}{}",
                    file.path,
                    file.rows.map_or(String::new(), |n| format!(" ({n} rows)")),
                    if file.complete { "" } else { " [partial]" }
                )?;
            }
            for item in &self.cleanup {
                writeln!(stdout, "Cleanup: {item}")?;
            }
            for error in self.errors {
                diagnostics::emit(&format!("{}: {}\n", error.stage, error.message));
            }
        }
        Ok(ExitCode::from(code))
    }
}

fn off_status(confirmed: bool, failed: bool) -> &'static str {
    if failed {
        "unconfirmed"
    } else if confirmed {
        "confirmed"
    } else {
        "not_requested"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_check_keeps_truncated_csv_as_partial_and_excludes_same_size_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let mut report = Report::new(Mode::Simulation);
        report.workflow_status = WorkflowStatus::Succeeded;
        for name in ["truncated.csv", "replaced.csv"] {
            let path = dir.path().join(name);
            let (output, mut file) = OutputFile::create(&path).unwrap();
            file.write_all(b"n\n7\n").unwrap();
            if name == "truncated.csv" {
                fs::write(&path, b"").unwrap();
                // A later row must not hide the missing prefix.
                file.write_all(b"8\n").unwrap();
                report.artifact(output, Some(2), true);
            } else {
                drop(file);
                report.artifact(output, Some(1), true);
                fs::rename(&path, dir.path().join("old.csv")).unwrap();
                fs::write(&path, b"x\n9\n").unwrap();
            }
        }
        report.verify_files(dir.path());
        assert_eq!(report.errors.len(), 2);
        assert!(report.errors.iter().all(|error| error.stage == "export"));
        assert_eq!(report.files.len(), 1);
        assert_eq!(report.files[0].path, "truncated.csv");
        assert!(!report.files[0].complete);
        assert_eq!(report.files[0].rows, None);
    }
}
