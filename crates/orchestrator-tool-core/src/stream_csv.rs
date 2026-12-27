use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    output_file::{OutputFile, OutputWriter},
    run_failure::{RunFailure, RunStage},
    template::Template,
    workflow::{OutputPage, WorkflowRunEvent, WorkflowRunSummary},
    workflow_csv::ResultRowsCsvWriter,
};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct StreamCsvOptions {
    pub output_folder: Option<String>,
    pub timestamp: String,
    #[serde(default)]
    pub page: Option<String>,
    #[serde(default)]
    pub all_pages: bool,
}

impl StreamCsvOptions {
    pub fn all_pages(folder: &Path) -> Self {
        let now: chrono::DateTime<chrono::Utc> = std::time::SystemTime::now().into();
        Self {
            output_folder: Some(folder.display().to_string()),
            timestamp: now.format("%Y-%m-%d-%H-%M-%S").to_string(),
            page: None,
            all_pages: true,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct StreamCsvStatus {
    pub path: String,
    pub rows: usize,
    #[serde(skip)]
    pub page_files: std::collections::BTreeMap<String, (OutputFile, usize)>,
    #[serde(skip)]
    pub final_errors: Vec<String>,
    pub error: Option<String>,
    pub finished: bool,
    pub workflow_succeeded: bool,
}

struct PageWriter<W: io::Write = OutputWriter> {
    page: String,
    writer: ResultRowsCsvWriter<W>,
}

fn stream_name(stem: &str, suffix: u64, extension: &str) -> String {
    let tail = if suffix == 1 {
        extension.to_owned()
    } else {
        format!("-{suffix}{extension}")
    };
    // Unix filesystems commonly limit each component to 255 bytes. Reserve
    // space for this attempt's suffix and keep the timestamp and valid UTF-8.
    #[cfg(unix)]
    let stem = &stem[..stem.floor_char_boundary(255 - tail.len())];
    format!("{stem}{tail}")
}

fn create_unique_csv(folder: &Path, stem: &str) -> io::Result<(OutputFile, OutputWriter)> {
    fs::create_dir_all(folder)?;
    for suffix in 1_u64.. {
        let path = folder.join(stream_name(stem, suffix, ".csv"));
        match OutputFile::create(&path) {
            Ok(file) => return Ok(file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

fn prepare_all_pages_with(
    folder: &Path,
    stem: &str,
    pages: &[OutputPage],
    mut create_writer: impl FnMut(&Path, &OutputPage) -> Result<PageWriter, String>,
) -> Result<(PathBuf, Vec<PageWriter>), String> {
    fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let mut suffix = 1;
    let path = loop {
        let candidate = folder.join(stream_name(stem, suffix, ""));
        match fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
            Err(error) => return Err(error.to_string()),
        }
    };
    let mut writers = Vec::new();
    for page in pages {
        match create_writer(&path, page) {
            Ok(writer) => writers.push(writer),
            Err(error) => {
                drop(writers);
                return Err(error);
            }
        }
    }
    Ok((path, writers))
}

fn create_page_writer(
    path: &Path,
    page: &OutputPage,
    created: &mut StreamCsvStatus,
) -> Result<PageWriter, String> {
    let (output, file) = OutputFile::create(&path.join(format!("{}.csv", page.name())))
        .map_err(|error| error.to_string())?;
    created.path = path.display().to_string();
    created
        .page_files
        .insert(page.name().to_owned(), (output, 0));
    let writer = ResultRowsCsvWriter::new(file, page.headers().to_vec())
        .map_err(|error| error.to_string())?;
    Ok(PageWriter {
        page: page.name().to_owned(),
        writer,
    })
}

fn prepare(
    template: &Template,
    options: &StreamCsvOptions,
    application_dir: &Path,
    on_status: &mut impl FnMut(StreamCsvStatus),
) -> Result<(Vec<PageWriter>, StreamCsvStatus), String> {
    let pages = template.workflow().output_pages();
    if pages.is_empty() {
        return Err("Streaming CSV requires at least one Output.".to_owned());
    }
    let selected = options.page.as_deref().unwrap_or(pages[0].name());
    if !options.all_pages && !pages.iter().any(|page| page.name() == selected) {
        return Err("Unknown streaming Output Page".to_owned());
    }
    let timestamp = &options.timestamp;
    if timestamp.len() != 19
        || !timestamp.bytes().enumerate().all(|(i, byte)| {
            if [4, 7, 10, 13, 16].contains(&i) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    {
        return Err("Invalid streaming CSV timestamp.".to_owned());
    }
    let name: String = template
        .name()
        .chars()
        .map(|ch| {
            if ch.is_control() || r#"<>:"/\|?*"#.contains(ch) || ch.is_whitespace() {
                '-'
            } else {
                ch
            }
        })
        .take(100)
        .collect();
    let name = name.trim_matches(['.', '-', ' ']);
    let name = if name.is_empty() { "workflow" } else { name };
    let folder = application_dir.join(options.output_folder.as_deref().unwrap_or("data"));
    let folder = std::path::absolute(&folder).map_err(|error| error.to_string())?;
    let stem = format!("{timestamp}_{name}");
    let mut writers;
    let path;
    let mut created = StreamCsvStatus::default();
    if options.all_pages {
        (path, writers) = prepare_all_pages_with(&folder, &stem, pages, |dir, page| {
            create_page_writer(dir, page, &mut created)
        })
        .inspect_err(|error| {
            if !created.page_files.is_empty() {
                created.error = Some(error.clone());
                created.finished = true;
                on_status(created.clone());
            }
        })?;
    } else {
        writers = Vec::new();
        let page = pages.iter().find(|page| page.name() == selected).unwrap();
        let (file_path, file) = create_unique_csv(&folder, &stem)
            .map_err(|e| format!("Could not create streaming CSV: {e}"))?;
        path = file_path.path.clone();
        created
            .page_files
            .insert(selected.to_owned(), (file_path, 0));
        let writer = ResultRowsCsvWriter::new(file, page.headers().to_vec())
            .map_err(|error| format!("Could not initialize streaming CSV: {error}"))?;
        writers.push(PageWriter {
            page: selected.to_owned(),
            writer,
        });
    }
    created.path = path.display().to_string();
    Ok((writers, created))
}

/// Opens and flushes the header before invoking any workflow execution.
pub fn run_streaming_with_stream(
    template: &Template,
    options: Option<&StreamCsvOptions>,
    application_dir: &Path,
    mut on_status: impl FnMut(StreamCsvStatus),
    on_event: impl FnMut(WorkflowRunEvent),
    run: impl FnOnce(&mut dyn FnMut(WorkflowRunEvent), RunFailure) -> Result<WorkflowRunSummary, String>,
    is_successful: impl FnOnce(&WorkflowRunSummary) -> bool,
) -> Result<WorkflowRunSummary, String> {
    let stream = options
        .map(|options| prepare(template, options, application_dir, &mut on_status))
        .transpose()?;
    run_prepared_stream(stream, on_status, on_event, run, is_successful, |summary| {
        summary.failure().map(str::to_owned)
    })
}

fn run_prepared_stream<T, W: io::Write>(
    mut stream: Option<(Vec<PageWriter<W>>, StreamCsvStatus)>,
    mut on_status: impl FnMut(StreamCsvStatus),
    mut on_event: impl FnMut(WorkflowRunEvent),
    run: impl FnOnce(&mut dyn FnMut(WorkflowRunEvent), RunFailure) -> Result<T, String>,
    is_successful: impl FnOnce(&T) -> bool,
    summary_failure: impl FnOnce(&T) -> Option<String>,
) -> Result<T, String> {
    if let Some((_, status)) = &stream {
        on_status(status.clone());
    }
    let failure = RunFailure::default();
    let result = run(
        &mut |event| {
            if let Some((writers, status)) = &mut stream
                && status.error.is_none()
                && let WorkflowRunEvent::ResultRowCommitted(row) = &event
                && let Some(writer) = writers.iter_mut().find(|writer| writer.page == row.page())
            {
                match writer.writer.write_row(row) {
                    Ok(()) => status.rows += 1,
                    Err(error) => {
                        failure.record(
                            RunStage::Stream,
                            format!("Foreground CSV {}: {error}", writer.page),
                        );
                        status.error = Some(error.to_string());
                        on_status(status.clone());
                    }
                }
            }
            on_event(event);
        },
        failure.clone(),
    );
    // Core marks evidence already incorporated into the completion result.
    // Keep independent unreported evidence and new final flushes separate,
    // without parsing or searching the error's display text.
    let prior_failed = failure.check().is_err();
    let unreported = failure.unreported_details();
    let mut final_errors = Vec::new();
    if let Some((mut writers, mut status)) = stream {
        for writer in &mut writers {
            if let Some((_, rows)) = status.page_files.get_mut(&writer.page) {
                *rows = writer.writer.rows_written();
            }
            if let Err(error) = writer.writer.finish() {
                final_errors.push(format!(
                    "Foreground CSV {} final flush: {error}",
                    writer.page
                ));
                let message = format!("{} final flush: {error}", writer.page);
                status.error = Some(match status.error.take() {
                    Some(prior) => format!("{prior}; {message}"),
                    None => message,
                });
            }
        }
        status.final_errors = final_errors.clone();
        status.finished = true;
        status.workflow_succeeded =
            !prior_failed && final_errors.is_empty() && result.as_ref().is_ok_and(is_successful);
        on_status(status);
    }
    if !prior_failed && final_errors.is_empty() {
        return result;
    }
    let mut errors = match result {
        Err(error) => vec![error],
        Ok(ref summary) => summary_failure(summary).into_iter().collect(),
    };
    errors.extend(unreported);
    errors.extend(final_errors);
    Err(errors.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{ResultRow, WorkflowOutput};
    use serde_json::json;
    use std::fs::File;

    fn unique_test_dir(prefix: &str) -> PathBuf {
        tempfile::Builder::new()
            .prefix(prefix)
            .tempdir()
            .unwrap()
            .keep()
    }

    fn template() -> Template {
        Template::from_json_str(
            &json!({
                "name": "test/name", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [{
                    "type": "output", "id": "out", "name": "value", "page": "Results",
                    "value": { "source": "literal", "value": 1 }
                }] }
            })
            .to_string(),
        )
        .unwrap()
    }

    fn options() -> StreamCsvOptions {
        StreamCsvOptions {
            output_folder: None,
            page: None,
            all_pages: false,
            timestamp: "2026-09-15-11-22-33".into(),
        }
    }

    fn run_test_stream(
        template: &Template,
        options: Option<&StreamCsvOptions>,
        application_dir: &Path,
        mut on_status: impl FnMut(StreamCsvStatus),
        on_event: impl FnMut(WorkflowRunEvent),
        run: impl FnOnce(&mut dyn FnMut(WorkflowRunEvent), RunFailure) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let stream = options
            .map(|options| prepare(template, options, application_dir, &mut on_status))
            .transpose()?;
        run_prepared_stream(
            stream,
            on_status,
            on_event,
            run,
            |succeeded| *succeeded,
            |_| None,
        )
    }

    fn row(name: &str) -> WorkflowRunEvent {
        WorkflowRunEvent::ResultRowCommitted(ResultRow::new(
            vec![WorkflowOutput::new(name.into(), json!(1))],
            None,
        ))
    }

    #[test]
    fn primary_and_multiple_final_flush_failures_remain_independent_with_partial_disk_rows() {
        use std::io::Write;
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        struct FaultFile {
            file: File,
            armed: Arc<AtomicBool>,
            label: &'static str,
        }
        impl Write for FaultFile {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.file.write(data)
            }
            fn flush(&mut self) -> io::Result<()> {
                if self.armed.load(Ordering::Relaxed) {
                    return Err(io::Error::other(format!("{} flush fault", self.label)));
                }
                self.file.flush()
            }
        }
        for failed_summary in [false, true] {
            let dir = unique_test_dir("stream-multiple");
            fs::create_dir_all(&dir).unwrap();
            let armed = Arc::new(AtomicBool::new(false));
            let paths = [dir.join("Results.csv"), dir.join("Other.csv")];
            let writers = ["Results", "Other"]
                .into_iter()
                .zip(paths.iter())
                .map(|(page, path)| PageWriter {
                    page: page.into(),
                    writer: ResultRowsCsvWriter::new(
                        FaultFile {
                            file: File::create(path).unwrap(),
                            armed: armed.clone(),
                            label: page,
                        },
                        vec!["value".into()],
                    )
                    .unwrap(),
                })
                .collect();
            let mut statuses = Vec::new();
            let status = StreamCsvStatus {
                path: dir.display().to_string(),
                rows: 0,
                page_files: Default::default(),
                final_errors: vec![],
                error: None,
                finished: false,
                workflow_succeeded: false,
            };
            let result = run_prepared_stream::<WorkflowRunSummary, _>(
                Some((writers, status)),
                |status| statuses.push(status),
                |_| {},
                |emit, _failure| {
                    emit(row("value"));
                    emit(row("wrong"));
                    armed.store(true, Ordering::Relaxed);
                    if failed_summary {
                        Ok(WorkflowRunSummary::new(Some(
                            "primary workflow error".into(),
                        )))
                    } else {
                        Err("primary workflow error".into())
                    }
                },
                WorkflowRunSummary::succeeded,
                |summary| summary.failure().map(str::to_owned),
            );
            let error = result.unwrap_err();
            for part in [
                "primary workflow error",
                "Foreground CSV Results:",
                "Foreground CSV Results final flush",
                "Foreground CSV Other final flush",
            ] {
                assert_eq!(error.matches(part).count(), 1, "{error}");
            }
            let last = statuses.last().unwrap();
            assert!(last.finished && !last.workflow_succeeded);
            assert_eq!(last.final_errors.len(), 2);
            assert_eq!(last.rows, 1);
            assert_eq!(fs::read_to_string(&paths[0]).unwrap(), "value\n1\n");
            assert_eq!(fs::read_to_string(&paths[1]).unwrap(), "value\n");
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn selected_and_all_pages_route_and_flush_only_their_rows() {
        let template = Template::from_json_str(&json!({
            "name": "pages", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                {"type":"output", "id":"a", "name":"a", "page":"Outer", "value":{"source":"literal", "value":1}},
                {"type":"output", "id":"b", "name":"b", "page":"Inner", "value":{"source":"literal", "value":2}}
            ]}
        }).to_string()).unwrap();
        for all_pages in [false, true] {
            let dir = unique_test_dir("stream-pages");
            let mut options = options();
            options.all_pages = all_pages;
            options.page = Some("Inner".into());
            let path = dir.join("data/2026-09-15-11-22-33_pages");
            let selected = path.with_extension("csv");
            let mut statuses = Vec::new();
            let result = run_test_stream(
                &template,
                Some(&options),
                &dir,
                |status| statuses.push(status),
                |_| {},
                |emit, _failure| {
                    for (page, name, value) in
                        [("Inner", "b", 2), ("Outer", "a", 1), ("Inner", "b", 3)]
                    {
                        emit(WorkflowRunEvent::ResultRowCommitted(
                            ResultRow::new(
                                vec![WorkflowOutput::new(name.into(), json!(value))],
                                None,
                            )
                            .with_page(page),
                        ));
                    }
                    let inner = if all_pages {
                        path.join("Inner.csv")
                    } else {
                        selected.clone()
                    };
                    assert_eq!(fs::read_to_string(inner).unwrap(), "b\n2\n3\n");
                    if all_pages {
                        assert_eq!(
                            fs::read_to_string(path.join("Outer.csv")).unwrap(),
                            "a\n1\n"
                        );
                    }
                    Err("later failure".into())
                },
            );
            assert!(result.is_err());
            let status = statuses.last().unwrap();
            assert!(status.finished && !status.workflow_succeeded);
            assert_eq!(status.rows, if all_pages { 3 } else { 2 });
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn collision_uses_next_suffix_without_overwriting() {
        let dir = unique_test_dir("stream-collision");
        fs::write(dir.join("name.csv"), "first").unwrap();
        fs::write(dir.join("name-2.csv"), "second").unwrap();
        let (output, file) = create_unique_csv(&dir, "name").unwrap();
        assert_eq!(output.path, dir.join("name-3.csv"));
        assert_eq!(fs::read_to_string(dir.join("name.csv")).unwrap(), "first");
        assert_eq!(
            fs::read_to_string(dir.join("name-2.csv")).unwrap(),
            "second"
        );
        drop(file);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn long_utf8_names_leave_room_for_stream_extensions_and_collision_suffixes() {
        let dir = tempfile::tempdir().unwrap();
        let mut value: serde_json::Value =
            serde_json::from_str(&template().to_json_string().unwrap()).unwrap();
        value["name"] = json!("測".repeat(100));
        let template = Template::from_json_str(&value.to_string()).unwrap();
        for all_pages in [true, false] {
            let mut options = options();
            options.all_pages = all_pages;
            for suffix in ["", "-2"] {
                let (_, status) = prepare(&template, &options, dir.path(), &mut |_| {}).unwrap();
                let path = Path::new(&status.path);
                let name = path.file_name().unwrap().to_str().unwrap();
                let tail = format!("{suffix}{}", if all_pages { "" } else { ".csv" });
                assert!(name.starts_with("2026-09-15-11-22-33_測"));
                assert!(name.ends_with(&tail));
                assert!(name.len() <= 255);
                assert!(path.exists());
            }
        }
    }

    #[test]
    fn file_creation_failure_prevents_execution() {
        let dir = unique_test_dir("stream-start-failure");
        fs::write(dir.join("data"), "blocks folder creation").unwrap();
        let mut started = false;
        let result = run_test_stream(
            &template(),
            Some(&options()),
            &dir,
            |_| {},
            |_| {},
            |_, _| {
                started = true;
                Ok(true)
            },
        );
        assert!(
            result
                .unwrap_err()
                .contains("Could not create streaming CSV")
        );
        assert!(!started);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn all_pages_prepare_failure_preserves_partial_csv_before_execution() {
        let template = Template::from_json_str(
            &json!({
                "name": "pages", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                    { "type": "output", "id": "one", "name": "one", "page": "One",
                      "value": { "source": "literal", "value": 1 } },
                    { "type": "output", "id": "two", "name": "two", "page": "Two",
                      "value": { "source": "literal", "value": 2 } }
                ] }
            })
            .to_string(),
        )
        .unwrap();
        let dir = unique_test_dir("stream-all-prepare-failure");
        let folder = dir.join("data");
        let run_folder = folder.join("run");
        let mut started = false;
        let result = prepare_all_pages_with(
            &folder,
            "run",
            template.workflow().output_pages(),
            |path, page| {
                if page.name() == "Two" {
                    return Err("injected header initialization failure".to_owned());
                }
                create_page_writer(path, page, &mut StreamCsvStatus::default())
            },
        )
        .map(|prepared| {
            drop(prepared);
            started = true;
        });

        assert_eq!(
            result.unwrap_err(),
            "injected header initialization failure"
        );
        assert!(!started);
        assert_eq!(
            fs::read_to_string(run_folder.join("One.csv")).unwrap(),
            "one\n"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn committed_row_is_flushed_before_failure_and_preserved() {
        let dir = unique_test_dir("stream-partial");
        let path = dir.join("data/2026-09-15-11-22-33_test-name.csv");
        let mut statuses = Vec::new();
        let result = run_test_stream(
            &template(),
            Some(&options()),
            &dir,
            |status| statuses.push(status),
            |_| {},
            |emit, _failure| {
                assert_eq!(fs::read_to_string(&path).unwrap(), "value\n");
                emit(row("value"));
                assert_eq!(fs::read_to_string(&path).unwrap(), "value\n1\n");
                Err("workflow failed".into())
            },
        );
        assert_eq!(result.unwrap_err(), "workflow failed");
        assert_eq!(fs::read_to_string(path).unwrap(), "value\n1\n");
        let status = statuses.last().unwrap();
        assert!(status.finished);
        assert!(!status.workflow_succeeded);
        assert_eq!(status.rows, 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_completion_preserves_committed_row() {
        let dir = unique_test_dir("stream-failed-result");
        let path = dir.join("data/2026-09-15-11-22-33_test-name.csv");
        let mut statuses = Vec::new();
        let result = run_test_stream(
            &template(),
            Some(&options()),
            &dir,
            |status| statuses.push(status),
            |_| {},
            |emit, _failure| {
                emit(row("value"));
                Ok(false)
            },
        )
        .unwrap();
        assert!(!result);
        assert_eq!(fs::read_to_string(path).unwrap(), "value\n1\n");
        let status = statuses.last().unwrap();
        assert!(status.finished);
        assert!(!status.workflow_succeeded);
        assert_eq!(status.rows, 1);
        assert_eq!(status.error, None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn streaming_error_fails_the_run_and_preserves_committed_rows() {
        let dir = unique_test_dir("stream-error");
        let mut statuses = Vec::new();
        let mut received = 0;
        let result = run_test_stream(
            &template(),
            Some(&options()),
            &dir,
            |status| statuses.push(status),
            |_| received += 1,
            |emit, failure| {
                emit(row("wrong"));
                assert!(failure.check().is_err());
                Ok(true)
            },
        );
        assert!(result.is_err());
        assert_eq!(received, 1);
        let status = statuses.last().unwrap();
        assert!(status.error.is_some());
        assert_eq!(status.rows, 0);
        assert_eq!(fs::read_to_string(&status.path).unwrap(), "value\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn absolute_custom_folder_writes_selected_page_directly() {
        let dir = unique_test_dir("stream-custom-absolute");
        let custom = dir.join("custom-absolute");
        std::fs::create_dir_all(&custom).unwrap();
        let mut options = options();
        options.output_folder = Some(custom.to_string_lossy().into_owned());
        let expected = custom.join("2026-09-15-11-22-33_test-name.csv");
        let mut statuses = Vec::new();
        let result = run_test_stream(
            &template(),
            Some(&options),
            &dir,
            |status| statuses.push(status),
            |_| {},
            |emit, _failure| {
                emit(row("value"));
                Ok(true)
            },
        );
        assert!(result.is_ok());
        assert_eq!(fs::read_to_string(&expected).unwrap(), "value\n1\n");
        let status = statuses.last().unwrap();
        assert_eq!(status.path, expected.display().to_string());
        assert!(!dir.join("data/2026-09-15-11-22-33_test-name.csv").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
