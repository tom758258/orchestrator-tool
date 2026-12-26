use super::{Format, Mode, Run};
use orchestrator_tool::{
    adapters::powers::PowersSafeOffResult,
    background::{DatasetMetadata, SharedBackgroundStore},
    background_export::{BackgroundExportFormat, DEFAULT_XLSX_ROWS, export_datasets},
    run::WorkflowStatus,
    stream_csv::StreamCsvStatus,
    template::Template,
    workflow::{OutputPage, ResultRow, WorkflowRunEvent},
    workflow_export::{page_datasets, pages_xlsx, write_page_csv},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{SystemTime, UNIX_EPOCH},
};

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
    path: PathBuf,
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
    pub output_dir: Option<PathBuf>,
    pages: Vec<Page>,
    backgrounds: Vec<Value>,
    files: Vec<Artifact>,
    cleanup: Vec<Value>,
    errors: Vec<Diagnostic>,
    #[serde(skip)]
    pub stage: &'static str,
    #[serde(skip)]
    pub cancelled: bool,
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
            cleanup: vec![],
            errors: vec![],
            stage: "validation",
            cancelled: false,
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
            WorkflowRunEvent::StepCompleted(_) => {}
            WorkflowRunEvent::MessageEmitted(message) => {
                let _ = write!(io::stderr(), "{}", message.text());
            }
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
                        if readback.output_off_confirmed == Some(true) && failure.is_none() =>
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

    fn artifact(&mut self, path: &Path, rows: Option<usize>, complete: bool) {
        let root = self.output_dir.as_ref().expect("run directory");
        if let Ok(relative) = path.strip_prefix(root)
            && path.is_file()
        {
            self.files.push(Artifact {
                path: relative.into(),
                rows,
                complete: complete && self.workflow_status == WorkflowStatus::Succeeded,
            });
        } else {
            self.error("export", format!("Missing result file: {}", path.display()));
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
            let path = dir.join("Results.xlsx");
            let bytes = pages_xlsx(&datasets)?;
            File::create_new(&path)
                .and_then(|mut f| f.write_all(&bytes))
                .map_err(|e| format!("Results.xlsx: {e}"))?;
            self.artifact(&path, Some(rows.len()), true);
        } else {
            for dataset in datasets {
                let path = dir.join(format!("{}.csv", dataset.page.name()));
                let result = File::create_new(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|file| write_page_csv(&dataset, file));
                match result {
                    Ok(()) => self.artifact(&path, Some(dataset.rows.len()), true),
                    Err(error) => self.error("export", format!("{}: {error}", path.display())),
                }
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
        match export_datasets(
            store,
            std::slice::from_ref(&data.id),
            dir,
            format,
            DEFAULT_XLSX_ROWS,
        ) {
            Ok(paths) => {
                let mut remaining = data.row_count;
                for path in paths {
                    let count = if matches!(format, BackgroundExportFormat::Xlsx) {
                        remaining.min(DEFAULT_XLSX_ROWS)
                    } else {
                        remaining
                    };
                    self.artifact(&path, Some(count), complete);
                    remaining -= count;
                }
            }
            Err(error) => self.error("export", format!("{}: {error}", data.id)),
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
            for (page, count) in status.page_rows {
                self.artifact(
                    &Path::new(&status.path).join(format!("{page}.csv")),
                    Some(count),
                    status.finished && status.error.is_none(),
                );
            }
        } else if args.format != Format::StreamCsv
            && let Err(error) = self.foreground(template, dir, rows, args.format)
        {
            self.error("export", error);
        }
        let datasets = store.lock().unwrap_or_else(|e| e.into_inner()).metadata();
        for data in datasets {
            self.backgrounds.push(json!({
                "id": data.id, "background_id": data.background_id, "tool": data.tool_kind,
                "status": data.status, "quality": data.quality, "rows": data.row_count, "error": data.error,
            }));
            if let Some(path) = &data.csv_path {
                self.artifact(
                    Path::new(path),
                    Some(data.csv_rows),
                    data.csv_rows == data.row_count
                        && data.status == "completed"
                        && data.quality != "incomplete",
                );
            }
            if data.row_count == 0 {
                continue;
            }
            match args.format {
                Format::StreamCsv => {}
                Format::Csv => self.dataset(dir, store, &data, BackgroundExportFormat::Csv),
                Format::Xlsx => self.dataset(dir, store, &data, BackgroundExportFormat::Xlsx),
            }
            if args.serial_bin && data.tool_kind == "serial" {
                self.dataset(dir, store, &data, BackgroundExportFormat::Bin);
            }
        }
        // Native Scopes files and incomplete files left by a failed writer have no row count.
        if let Err(e) = self.inventory(dir, dir) {
            self.error("inventory", e.to_string());
        }
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
    }

    fn inventory(&mut self, root: &Path, dir: &Path) -> io::Result<()> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let path = item.path();
            let kind = item.file_type()?;
            if kind.is_dir() {
                self.inventory(root, &path)?;
            } else if kind.is_file() && !self.files.iter().any(|f| root.join(&f.path) == path) {
                self.artifact(&path, None, path.starts_with(root.join("Scopes")));
            }
        }
        Ok(())
    }

    pub fn finish(mut self, json: bool) -> ExitCode {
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
        if json {
            println!("{}", json!(self));
        } else {
            println!(
                "Run {status} (workflow: {:?}, mode: {:?})",
                self.workflow_status, self.mode
            );
            if let Some(dir) = &self.output_dir {
                println!("Results: {}", dir.display());
            }
            for page in &self.pages {
                println!("{}: {} committed rows", page.name, page.committed_rows);
            }
            for data in &self.backgrounds {
                println!(
                    "Dataset {}: {} rows, {} ({})",
                    data["id"], data["rows"], data["status"], data["quality"]
                );
            }
            for file in &self.files {
                println!(
                    "  {}{}{}",
                    file.path.display(),
                    file.rows.map_or(String::new(), |n| format!(" ({n} rows)")),
                    if file.complete { "" } else { " [partial]" }
                );
            }
            for item in &self.cleanup {
                println!("Cleanup: {item}");
            }
            for error in self.errors {
                eprintln!("{}: {}", error.stage, error.message);
            }
        }
        ExitCode::from(code)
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
