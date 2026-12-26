//! Manual exports borrow bounded windows from the authoritative memory store.
use crate::serial_text::{SerialDataFormat, SerialTextDecoder, raw_bytes, serial_cells};
use crate::{
    background::{
        BackgroundAction, ScopesExportMode, SharedBackgroundStore, capture_id, output_name,
        sample_cells, sample_columns, serial_columns, stream_stem, unique_file,
    },
    output_file::OutputFile,
    workflow::{ResultRow, Step, StepKind, Workflow, WorkflowOutput},
    workflow_csv::{ResultRowsCsvWriter, export_cell},
};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

fn export_cells(
    sample: &serde_json::Value,
    metadata: &crate::background::DatasetMetadata,
    serial_mode: SerialDataFormat,
    scopes_mode: ScopesExportMode,
    decoder: &mut SerialTextDecoder,
) -> Result<Vec<serde_json::Value>, String> {
    if metadata.tool_kind == "serial" {
        serial_cells(sample, serial_mode, decoder)
    } else {
        Ok(sample_cells(sample, &metadata.fields, scopes_mode))
    }
}

pub const DEFAULT_XLSX_ROWS: usize = 300_000;
pub const EXCEL_DATA_ROWS: usize = 1_048_575;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundExportFormat {
    Csv,
    Xlsx,
    Bin,
}

impl BackgroundExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
            Self::Bin => "bin",
        }
    }
}

fn part_stem(id: &str, part: usize) -> String {
    format!("{id}-part-{part}")
}

// Capture numbers are run-wide. Visit each step once and move the indices in
// a loop body to its last possible iteration without expanding the loop.
fn capture_numbers<'a>(
    steps: &'a [Step],
    start: usize,
    iterations: usize,
    names: &mut Vec<(&'a str, usize)>,
) -> usize {
    let first = names.len();
    let mut count = start;
    for step in steps {
        match step.kind() {
            StepKind::Background {
                background_id,
                action,
                capture,
            } if *action == BackgroundAction::CaptureOn
                || (*action == BackgroundAction::WorkerOn && *capture) =>
            {
                count = count.saturating_add(1);
                names.push((background_id, count));
            }
            StepKind::If {
                then_steps,
                else_steps,
                ..
            } => {
                count = capture_numbers(then_steps, count, 1, names)
                    .max(capture_numbers(else_steps, count, 1, names));
            }
            StepKind::For { body, range, .. } => {
                count = capture_numbers(body, count, range.iteration_count(), names);
            }
            StepKind::While {
                body,
                max_iterations,
                ..
            } => {
                count = capture_numbers(body, count, max_iterations.unwrap_or(usize::MAX), names);
            }
            _ => {}
        }
    }
    let extra = (count - start).saturating_mul(iterations.saturating_sub(1));
    for (_, number) in &mut names[first..] {
        *number = number.saturating_add(extra);
    }
    count.saturating_add(extra)
}

// Page CSVs are written first. Look up the capture numbers named by pages,
// including earlier loop iterations, without enumerating the captures.
fn longest_csv_collision(workflow: &Workflow, captures: &[(&str, usize)]) -> Option<String> {
    let pages: std::collections::HashSet<_> = workflow
        .output_pages()
        .iter()
        .map(|page| format!("{}.csv", page.name().to_ascii_lowercase()))
        .collect();
    pages
        .iter()
        .filter_map(|name| {
            let stem = name.strip_suffix(".csv")?;
            let (id, number) = stem.strip_suffix("-part-1")?.rsplit_once("-capture-")?;
            let index = number.parse::<usize>().ok()?;
            if index == 0
                || number != index.to_string()
                || !captures
                    .iter()
                    .any(|(source, max)| source.eq_ignore_ascii_case(id) && index <= *max)
            {
                return None;
            }
            (1..)
                .map(|n| output_name(stem, "csv", n))
                .find(|candidate| !pages.contains(candidate))
        })
        .max_by_key(String::len)
}

/// Probe the destination before starting Workers. None selects streaming CSV.
/// Validated IDs and suffixes are ASCII, so an equally long temporary name
/// exercises the same component and path limits without reserving a result.
/// An optional Serial BIN has the same length as CSV or is shorter.
pub fn check_background_output_names(
    workflow: &Workflow,
    folder: &Path,
    format: Option<BackgroundExportFormat>,
) -> Result<(), String> {
    let mut names = Vec::new();
    capture_numbers(workflow.steps(), 0, 1, &mut names);
    let Some(id) = names
        .iter()
        .map(|&(id, n)| capture_id(id, n))
        .max_by_key(String::len)
    else {
        return Ok(());
    };
    let mut name = match format {
        Some(format) => output_name(&part_stem(&id, 1), format.extension(), 0),
        None => output_name(&stream_stem(&id), "csv", 0),
    };
    if matches!(format, Some(BackgroundExportFormat::Csv))
        && let Some(collision) = longest_csv_collision(workflow, &names)
        && collision.len() > name.len()
    {
        name = collision;
    }
    tempfile::Builder::new()
        .prefix(".")
        .rand_bytes(name.len() - 1)
        .tempfile_in(folder)
        .and_then(|file| file.close())
        .map_err(|err| format!("Cannot prepare Background output {name}: {err}"))
}

pub fn export_datasets(
    store: &SharedBackgroundStore,
    dataset_ids: &[String],
    folder: &Path,
    format: BackgroundExportFormat,
    rows_per_file: usize,
) -> Result<Vec<PathBuf>, String> {
    export_datasets_with_scopes_mode(
        store,
        dataset_ids,
        folder,
        format,
        rows_per_file,
        ScopesExportMode::ValuesOnly,
    )
}

pub fn export_datasets_with_scopes_mode(
    store: &SharedBackgroundStore,
    dataset_ids: &[String],
    folder: &Path,
    format: BackgroundExportFormat,
    rows_per_file: usize,
    scopes_mode: ScopesExportMode,
) -> Result<Vec<PathBuf>, String> {
    export_datasets_with_serial_format(
        store,
        dataset_ids,
        folder,
        format,
        rows_per_file,
        scopes_mode,
        SerialDataFormat::Hex,
    )
}

pub fn export_datasets_with_serial_format(
    store: &SharedBackgroundStore,
    dataset_ids: &[String],
    folder: &Path,
    format: BackgroundExportFormat,
    rows_per_file: usize,
    scopes_mode: ScopesExportMode,
    serial_mode: SerialDataFormat,
) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    write_datasets(
        store,
        dataset_ids,
        folder,
        format,
        rows_per_file,
        scopes_mode,
        serial_mode,
        &mut files,
    )?;
    Ok(files.into_iter().map(|file| file.output.path).collect())
}

pub struct DatasetFile {
    pub output: OutputFile,
    /// Set only after the complete part was written.
    pub rows: Option<usize>,
}

/// Retain created files on a failed export, including any completed parts.
pub fn export_dataset_files(
    store: &SharedBackgroundStore,
    id: &str,
    folder: &Path,
    format: BackgroundExportFormat,
    files: &mut Vec<DatasetFile>,
) -> Result<(), String> {
    write_datasets(
        store,
        &[id.to_owned()],
        folder,
        format,
        DEFAULT_XLSX_ROWS,
        ScopesExportMode::ValuesOnly,
        SerialDataFormat::Hex,
        files,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_datasets(
    store: &SharedBackgroundStore,
    dataset_ids: &[String],
    folder: &Path,
    format: BackgroundExportFormat,
    rows_per_file: usize,
    scopes_mode: ScopesExportMode,
    serial_mode: SerialDataFormat,
    files: &mut Vec<DatasetFile>,
) -> Result<(), String> {
    if matches!(format, BackgroundExportFormat::Bin) {
        // Validate all selections before creating any files.
        for id in dataset_ids {
            let data = store.lock().unwrap_or_else(|e| e.into_inner());
            let meta = &data.dataset(id)?.metadata;
            if meta.tool_kind != "serial" {
                return Err("BIN export is only supported for Serial RX datasets".into());
            }
            if meta.status == "recording" {
                return Err("Switch Capture OFF before manual export".into());
            }
        }
    }
    if matches!(format, BackgroundExportFormat::Xlsx)
        && (rows_per_file == 0 || rows_per_file > EXCEL_DATA_ROWS)
    {
        return Err(format!("Rows per file must be 1..={EXCEL_DATA_ROWS}"));
    }
    for id in dataset_ids {
        let metadata = store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dataset(id)?
            .metadata
            .clone();
        if metadata.status == "recording" {
            return Err("Switch Capture OFF before manual export".into());
        }
        let columns = if metadata.tool_kind == "serial" {
            serial_columns()
        } else {
            sample_columns(&metadata.fields, scopes_mode)
        };
        let mut serial_decoder = SerialTextDecoder::default();
        if columns.len() > 16_384 {
            return Err("Scopes Background exceeds XLSX column limit".into());
        }
        let chunks = match format {
            BackgroundExportFormat::Csv | BackgroundExportFormat::Bin => 1,
            BackgroundExportFormat::Xlsx => metadata.row_count.max(1).div_ceil(rows_per_file),
        };
        for part in 0..chunks {
            let (start, end) = match format {
                BackgroundExportFormat::Csv | BackgroundExportFormat::Bin => {
                    (0, metadata.row_count)
                }
                BackgroundExportFormat::Xlsx => (
                    part * rows_per_file,
                    ((part + 1) * rows_per_file).min(metadata.row_count),
                ),
            };
            let (output, file) = unique_file(
                folder,
                &part_stem(&metadata.id, part + 1),
                format.extension(),
            )?;
            files.push(DatasetFile { output, rows: None });
            match format {
                BackgroundExportFormat::Csv => {
                    let mut writer = ResultRowsCsvWriter::new(file, columns.clone())
                        .map_err(|e| e.to_string())?;
                    for offset in (start..end).step_by(1_000) {
                        for sample in store.lock().unwrap_or_else(|e| e.into_inner()).rows(
                            id,
                            offset,
                            (end - offset).min(1_000),
                        )? {
                            let cells = export_cells(
                                &sample,
                                &metadata,
                                serial_mode,
                                scopes_mode,
                                &mut serial_decoder,
                            )?;
                            let row = ResultRow::new(
                                columns
                                    .iter()
                                    .cloned()
                                    .zip(cells)
                                    .map(|(name, value)| WorkflowOutput::new(name, value))
                                    .collect(),
                                None,
                            );
                            writer.write_row(&row).map_err(|e| e.to_string())?;
                        }
                    }
                    writer.finish().map_err(|e| e.to_string())?;
                }
                BackgroundExportFormat::Xlsx => {
                    let mut workbook = rust_xlsxwriter::Workbook::new();
                    let sheet = workbook.add_worksheet_with_constant_memory();
                    for (column, name) in columns.iter().enumerate() {
                        sheet
                            .write_string(0, column as u16, name)
                            .map_err(|e| e.to_string())?;
                    }
                    for offset in (start..end).step_by(1_000) {
                        let samples = store.lock().unwrap_or_else(|e| e.into_inner()).rows(
                            id,
                            offset,
                            (end - offset).min(1_000),
                        )?;
                        for (index, sample) in samples.iter().enumerate() {
                            let row = (offset - start + index + 1) as u32;
                            let cells = export_cells(
                                sample,
                                &metadata,
                                serial_mode,
                                scopes_mode,
                                &mut serial_decoder,
                            )?;
                            for (column, value) in cells.iter().enumerate() {
                                match value
                                    .as_number()
                                    .and_then(crate::workflow_export::excel_number)
                                {
                                    Some(number) => sheet.write_number(row, column as u16, number),
                                    None => {
                                        sheet.write_string(row, column as u16, export_cell(value))
                                    }
                                }
                                .map_err(|e| e.to_string())?;
                            }
                        }
                    }
                    workbook.save_to_writer(file).map_err(|e| e.to_string())?;
                }
                BackgroundExportFormat::Bin => {
                    let mut file = file;
                    for offset in (start..end).step_by(1_000) {
                        for sample in store.lock().unwrap_or_else(|e| e.into_inner()).rows(
                            id,
                            offset,
                            (end - offset).min(1_000),
                        )? {
                            let bytes = raw_bytes(
                                sample["rx_hex"].as_str().ok_or("Missing Serial RX hex")?,
                            )?;
                            file.write_all(&bytes).map_err(|e| e.to_string())?;
                        }
                    }
                    file.flush().map_err(|e| e.to_string())?;
                }
            }
            files.last_mut().unwrap().rows = Some(end - start);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::{BackgroundStore, Dataset, DatasetMetadata};
    use calamine::{Data, Reader, Xlsx};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[test]
    fn background_name_check_matches_the_destination_and_leaves_no_outputs() {
        let dir = tempfile::tempdir().unwrap();
        for (format, limit, suffix) in [
            (Some(BackgroundExportFormat::Csv), 234, "-part-1.csv"),
            (Some(BackgroundExportFormat::Xlsx), 233, "-part-1.xlsx"),
            (None, 227, ".csv"),
        ] {
            for length in [limit, limit + 1] {
                let id = "a".repeat(length);
                let prefix = if format.is_none() {
                    "1700000000000-"
                } else {
                    ""
                };
                let path = dir.path().join(format!("{prefix}{id}-capture-1{suffix}"));
                let fits = std::fs::File::create_new(&path).is_ok();
                if fits {
                    std::fs::remove_file(path).unwrap();
                }
                let step = Step::new(
                    crate::workflow::StepId::new("on").unwrap(),
                    StepKind::Background {
                        background_id: id,
                        action: BackgroundAction::CaptureOn,
                        capture: false,
                    },
                );
                let workflow = Workflow::new(vec![step]).unwrap();
                assert_eq!(
                    check_background_output_names(&workflow, dir.path(), format).is_ok(),
                    fits
                );
                assert!(dir.path().read_dir().unwrap().next().is_none());
            }
        }
    }

    #[test]
    fn growing_part_and_collision_numbers_keep_existing_background_files() {
        let dir = tempfile::tempdir().unwrap();
        let id = format!("{}-capture-1", "a".repeat(233));
        let mut paths = Vec::new();
        for part in [9, 9, 10, 10] {
            let (output, mut writer) =
                unique_file(dir.path(), &part_stem(&id, part), "xlsx").unwrap();
            writer.write_all(&[part as u8]).unwrap();
            assert!(
                output
                    .path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .contains(&format!("-capture-1-part-{part}"))
            );
            assert!(!paths.contains(&output.path));
            paths.push(output.path);
        }
        for (path, part) in paths.iter().zip([9, 9, 10, 10]) {
            assert_eq!(std::fs::read(path).unwrap(), [part]);
        }
    }

    #[test]
    fn serial_bin_and_csv_preserve_event_rows_and_raw_bytes() {
        let folder = std::env::temp_dir().join(format!(
            "orchestrator-serial-export-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&folder).unwrap();
        let store = Arc::new(Mutex::new(BackgroundStore::default()));
        let events = [("00ff", 2), ("0d", 1), ("0a68", 2)];
        store.lock().unwrap().datasets.push(Dataset {
            metadata: DatasetMetadata {
                id: "serial-capture".into(),
                background_id: "background-1".into(),
                worker_run_id: "run".into(),
                started_ms: 0,
                finished_ms: Some(1),
                status: "completed".into(),
                quality: "unknown".into(),
                row_count: events.len(),
                tool_kind: "serial".into(),
                rx_bytes: 5,
                fields: Vec::new(),
                field_stats: Default::default(),
                min: None,
                max: None,
                avg: None,
                csv_path: None,
                csv_rows: 0,
                csv_file: None,
                error: None,
            },
            samples: events
                .iter()
                .enumerate()
                .map(|(i, (hex, bytes))| {
                    json!({"timestamp_utc":"2026-11-02T00:00:00Z",
                    "elapsed_s":i as f64, "captured":i+1,
                    "rx_hex":hex, "rx_bytes":bytes})
                })
                .collect(),
        });
        let ids = vec!["serial-capture".to_owned()];
        let bin = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Bin,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        assert_eq!(std::fs::read(&bin[0]).unwrap(), [0, 255, 13, 10, 104]);
        let csv = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Csv,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        let mut reader = csv::Reader::from_path(&csv[0]).unwrap();
        let rows = reader.records().map(|r| r.unwrap()).collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        assert_eq!(&rows[0][3], "00 FF");
        assert_eq!(&rows[2][3], "0A 68");
        let xlsx = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Xlsx,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        let mut book: Xlsx<_> = calamine::open_workbook(&xlsx[0]).unwrap();
        let sheet = book.worksheet_range("Sheet1").unwrap();
        assert_eq!(sheet.height(), 4);
        assert_eq!(sheet.get((1, 3)), Some(&Data::String("00 FF".into())));

        let text_csv = export_datasets_with_serial_format(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Csv,
            DEFAULT_XLSX_ROWS,
            ScopesExportMode::ValuesOnly,
            SerialDataFormat::Text,
        )
        .unwrap();
        let mut reader = csv::Reader::from_path(&text_csv[0]).unwrap();
        let text_rows = reader.records().map(|row| row.unwrap()).collect::<Vec<_>>();
        assert_eq!(&text_rows[0][3], "\\u{0}�");
        assert_eq!(&text_rows[1][3], "\\r");
        assert_eq!(&text_rows[2][3], "\\nh");
        // All selected datasets must be valid for BIN before creating any file.
        {
            let mut data = store.lock().unwrap();
            let mut other = data.datasets[0].metadata.clone();
            other.id = "meters-capture".into();
            other.tool_kind = "meters".into();
            data.datasets.push(Dataset {
                metadata: other,
                samples: Vec::new(),
            });
        }
        let invalid_ids = vec!["serial-capture".to_owned(), "meters-capture".to_owned()];
        assert!(
            export_datasets(
                &store,
                &invalid_ids,
                &folder,
                BackgroundExportFormat::Bin,
                DEFAULT_XLSX_ROWS,
            )
            .unwrap_err()
            .contains("only supported")
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "large manual export contract; run explicitly without instruments"]
    fn large_xlsx_splits_at_default_and_preserves_all_rows() {
        let count = DEFAULT_XLSX_ROWS + 1;
        let store = Arc::new(Mutex::new(BackgroundStore::default()));
        store.lock().unwrap().datasets.push(Dataset {
            metadata:DatasetMetadata {id:"background-1-capture-1".into(),background_id:"background-1".into(),worker_run_id:"worker".into(),
                started_ms:0,finished_ms:Some(1),status:"completed".into(),quality:"no_loss_detected".into(),row_count:count,tool_kind:"meters".into(),rx_bytes:0,fields:Vec::new(),field_stats:Default::default(),
                min:None,max:None,avg:None,csv_path:None,csv_rows:0,csv_file:None,error:None},
            samples:(1..=count).map(|i| json!({"timestamp_utc":"2026-10-27T00:00:00Z","captured":i,"elapsed_s":i as f64/1000.0,"value":10.600000000000001_f64,"unit":"V"})).collect(),
        });
        {
            let data = store.lock().unwrap();
            assert_eq!(
                data.rows("background-1-capture-1", 0, usize::MAX)
                    .unwrap()
                    .len(),
                crate::background::QUERY_LIMIT
            );
        }
        let folder =
            std::env::temp_dir().join(format!("orchestrator-large-export-{}", std::process::id()));
        let ids = vec!["background-1-capture-1".into()];
        let paths = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Xlsx,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        assert_eq!(paths.len(), 2);
        for (part, path) in paths.iter().enumerate() {
            let mut book: Xlsx<_> = calamine::open_workbook(path).unwrap();
            let sheet = book.worksheet_range("Sheet1").unwrap();
            assert_eq!(
                sheet.height(),
                if part == 0 { DEFAULT_XLSX_ROWS + 1 } else { 2 }
            );
            if part == 1 {
                assert_eq!(sheet.get((1, 2)), Some(&Data::Float(count as f64)));
            }
        }
        let csv = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Csv,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        let mut reader = csv::Reader::from_path(&csv[0]).unwrap();
        let mut received = 0;
        for record in reader.records() {
            let record = record.unwrap();
            received += 1;
            assert_eq!(record[2].parse::<usize>().unwrap(), received);
            assert_eq!(&record[3], "10.600000000000001");
        }
        assert_eq!(received, count);
        let again = export_datasets(
            &store,
            &ids,
            &folder,
            BackgroundExportFormat::Csv,
            DEFAULT_XLSX_ROWS,
        )
        .unwrap();
        assert_ne!(csv, again);
        assert!(
            export_datasets(
                &store,
                &ids,
                &folder,
                BackgroundExportFormat::Xlsx,
                EXCEL_DATA_ROWS + 1
            )
            .is_err()
        );
        std::fs::remove_dir_all(folder).unwrap();
    }
}
