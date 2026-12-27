//! Run-scoped streaming ownership and authoritative in-memory captures.
use crate::{
    output_file::{OutputFile, OutputWriter},
    run_failure::{RunFailure, RunStage},
    template::Template,
    tool_instance::ToolInstanceId,
    worker::{WorkerEventError, WorkerLaunchSpec, WorkerSession, start_worker},
    workflow::{ResultRow, WorkflowOutput},
    workflow_csv::ResultRowsCsvWriter,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const MONITOR_POINTS: usize = 1_000;
pub const SERIAL_MONITOR_BYTES: usize = 64 * 1024;
pub const QUERY_LIMIT: usize = 1_000;
pub const CHART_POINTS: usize = 2_000;
pub const CHART_RAW_LIMIT: usize = 25_000;
const CHART_SCAN_BATCH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundAction {
    WorkerOn,
    WorkerOff,
    CaptureOn,
    CaptureOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundXAxis {
    Elapsed,
    Timestamp,
    Index,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundChartSource {
    pub kind: BackgroundSourceKind,
    pub background_id: String,
    pub field: String,
    pub x_axis: BackgroundXAxis,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundSourceKind {
    Background,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackgroundChartType {
    Line,
    Scatter,
    Column,
    Area,
    Bar,
}

fn default_value_field() -> String {
    "value".into()
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChartRange {
    pub min: f64,
    pub max: f64,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundChartQuery {
    #[serde(default = "default_value_field")]
    pub field: String,
    pub x_axis: BackgroundXAxis,
    pub chart_type: BackgroundChartType,
    pub range: Option<ChartRange>,
    pub point_budget: usize,
    pub raw: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackgroundChartPoint {
    pub x: f64,
    pub value: f64,
    pub sample_index: u64,
    pub timestamp_utc: String,
    pub elapsed_s: f64,
    pub unit: String,
}

#[derive(Debug, Serialize)]
pub struct BackgroundChartSeries {
    pub total_count: usize,
    pub visible_count: usize,
    pub returned_count: usize,
    pub sampled: bool,
    pub raw_limit: usize,
    pub raw_limit_exceeded: bool,
    pub domain: Option<ChartRange>,
    pub points: Vec<BackgroundChartPoint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundConfig {
    #[serde(default)]
    pub command_trigger: bool,
    pub id: String,
    pub tool_instance_id: ToolInstanceId,
    #[serde(default)]
    pub live_monitor: bool,
    /// Simple sample limit or Custom trigger limit; null selects native infinite acquisition.
    pub limit_count: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer_interval_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes_measurements: Vec<ScopesMeasurement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scopes_interval_seconds: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopesMeasurement {
    pub id: String,
    pub channel: u32,
    pub item: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_channel: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_s: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScopesExportMode {
    #[default]
    ValuesOnly,
    ValuesQuality,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundCsvOptions {
    pub output_folder: PathBuf,
    /// None selects every configured background.
    pub background_id: Option<String>,
    #[serde(default)]
    pub scopes_format: ScopesExportMode,
    #[serde(default)]
    pub serial_format: crate::serial_text::SerialDataFormat,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct FieldStatistics {
    pub valid: usize,
    pub invalid: usize,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub avg: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DatasetMetadata {
    pub id: String,
    pub background_id: String,
    pub worker_run_id: String,
    pub started_ms: u64,
    pub finished_ms: Option<u64>,
    pub status: String,
    pub quality: String,
    pub row_count: usize,
    pub tool_kind: String,
    pub rx_bytes: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_stats: BTreeMap<String, FieldStatistics>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub avg: Option<f64>,
    pub csv_path: Option<String>,
    #[serde(skip)]
    pub csv_rows: usize,
    #[serde(skip)]
    pub csv_file: Option<OutputFile>,
    pub error: Option<String>,
}

pub struct Dataset {
    pub metadata: DatasetMetadata,
    // Never serialized wholesale; readers request bounded windows.
    pub(crate) samples: Vec<Value>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackgroundStatus {
    pub id: String,
    pub state: String,
    pub stream_state: Option<String>,
    pub live_monitor: bool,
    pub error: Option<String>,
    #[serde(skip)]
    monitor: VecDeque<Value>,
}

#[derive(Default)]
pub struct BackgroundStore {
    pub datasets: Vec<Dataset>,
    /// Files created before Capture ON could finish writing its header.
    pub partial_csv: Vec<OutputFile>,
    pub workers: Vec<BackgroundStatus>,
    chart_query_gate: Arc<Mutex<()>>,
}

pub type SharedBackgroundStore = Arc<Mutex<BackgroundStore>>;

#[cfg(not(test))]
type CsvDestination = OutputWriter;
// Keep fault injection private to unit tests; production uses the file writer directly.
#[cfg(test)]
type CsvDestination = Box<dyn std::io::Write + Send>;

impl BackgroundStore {
    pub fn dataset(&self, id: &str) -> Result<&Dataset, String> {
        self.datasets
            .iter()
            .find(|d| d.metadata.id == id)
            .ok_or_else(|| "Unknown background dataset".into())
    }
    pub fn metadata(&self) -> Vec<DatasetMetadata> {
        self.datasets.iter().map(|d| d.metadata.clone()).collect()
    }
    pub fn rows(&self, id: &str, offset: usize, limit: usize) -> Result<Vec<Value>, String> {
        Ok(self
            .dataset(id)?
            .samples
            .iter()
            .skip(offset)
            .take(limit.min(QUERY_LIMIT))
            .cloned()
            .collect())
    }
    pub fn monitor(&self, id: &str) -> Vec<Value> {
        self.workers
            .iter()
            .find(|w| w.id == id && w.live_monitor)
            .map(|w| w.monitor.iter().cloned().collect())
            .unwrap_or_default()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Query a stable prefix without copying the Dataset or holding its writer lock
/// for an entire scan. Samples are append-only during a run.
pub fn query_chart(
    store: &SharedBackgroundStore,
    background_id: &str,
    dataset_id: &str,
    query: &BackgroundChartQuery,
) -> Result<BackgroundChartSeries, String> {
    if !(4..=CHART_POINTS).contains(&query.point_budget) {
        return Err(format!(
            "Chart point budget must be between 4 and {CHART_POINTS}"
        ));
    }
    if query
        .range
        .is_some_and(|r| !r.min.is_finite() || !r.max.is_finite() || r.min > r.max)
    {
        return Err("Chart range must contain finite, ordered bounds".into());
    }
    if query.raw && !matches!(query.chart_type, BackgroundChartType::Line) {
        return Err("Show All Raw Data is available for Line only".into());
    }
    // Multiple charts share one scan at a time, leaving the sample writer free
    // to acquire the store between batches. This gate never guards writes.
    let gate = store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .chart_query_gate
        .clone();
    let _query = gate.lock().unwrap_or_else(|e| e.into_inner());
    let total_count = {
        let store = store.lock().unwrap_or_else(|e| e.into_inner());
        let dataset = store.dataset(dataset_id)?;
        if dataset.metadata.tool_kind == "serial" {
            return Err("Serial RX data is not a numeric Chart source".into());
        }
        if dataset.metadata.background_id != background_id {
            return Err("Dataset does not belong to the selected Background".into());
        }
        if !dataset.metadata.fields.is_empty() {
            if !dataset.metadata.fields.contains(&query.field) {
                return Err("Unknown Scopes Measurement Field".into());
            }
        } else if query.field != "value" {
            return Err("Meters charts require field value".into());
        }
        dataset.samples.len()
    };
    let scan = |visit: &mut dyn FnMut(usize, &BackgroundChartPoint)| -> Result<(), String> {
        for start in (0..total_count).step_by(CHART_SCAN_BATCH) {
            let batch = {
                let store = store.lock().unwrap_or_else(|e| e.into_inner());
                let samples = &store.dataset(dataset_id)?.samples;
                samples[start..(start + CHART_SCAN_BATCH).min(total_count)]
                    .iter()
                    .filter_map(|sample| {
                        let reading = if query.field == "value" {
                            sample
                        } else {
                            &sample["values"][&query.field]
                        };
                        if reading.get("valid") == Some(&Value::Bool(false)) {
                            return None;
                        }
                        Some(BackgroundChartPoint {
                            x: 0.0,
                            value: reading["value"].as_f64().unwrap_or(f64::NAN),
                            sample_index: sample["captured"].as_u64().unwrap_or_default(),
                            timestamp_utc: sample["timestamp_utc"]
                                .as_str()
                                .unwrap_or_default()
                                .into(),
                            elapsed_s: sample["elapsed_s"].as_f64().unwrap_or(f64::NAN),
                            unit: reading["unit"].as_str().unwrap_or_default().into(),
                        })
                    })
                    .collect::<Vec<_>>()
            };
            // Parse and select outside the writer lock. Copy only a bounded batch
            // of chart fields, never the full Dataset or its JSON objects.
            for mut point in batch {
                point.x = match query.x_axis {
                    BackgroundXAxis::Elapsed => Some(point.elapsed_s),
                    BackgroundXAxis::Index => Some(point.sample_index as f64),
                    BackgroundXAxis::Timestamp => {
                        chrono::DateTime::parse_from_rfc3339(&point.timestamp_utc)
                            .ok()
                            .map(|t| t.timestamp_millis() as f64)
                    }
                }
                .filter(|v| v.is_finite())
                .ok_or("Sample has an invalid chart X value")?;
                if !point.value.is_finite() {
                    return Err("Sample has an invalid numeric value".into());
                }
                visit(point.sample_index.saturating_sub(1) as usize, &point);
            }
        }
        Ok(())
    };
    let visible = |x: f64| query.range.is_none_or(|r| x >= r.min && x <= r.max);
    let mut domain: Option<ChartRange> = None;
    let mut visible_count = 0;
    scan(&mut |_, point| {
        let x = point.x;
        domain = Some(match domain {
            Some(r) => ChartRange {
                min: r.min.min(x),
                max: r.max.max(x),
            },
            None => ChartRange { min: x, max: x },
        });
        if visible(x) {
            visible_count += 1;
        }
    })?;
    let raw_limit_exceeded = query.raw && visible_count > CHART_RAW_LIMIT;
    let budget = if query.raw {
        CHART_RAW_LIMIT
    } else {
        query.point_budget
    };
    let mut chosen: Vec<(usize, BackgroundChartPoint)> =
        Vec::with_capacity(visible_count.min(budget));
    if visible_count > 0 && !raw_limit_exceeded {
        let min_max = !query.raw
            && visible_count > budget
            && matches!(
                query.chart_type,
                BackgroundChartType::Line | BackgroundChartType::Area
            );
        let buckets = (budget - 2) / 2;
        type IndexedPoint = (usize, BackgroundChartPoint);
        let mut extrema: Vec<Option<(IndexedPoint, IndexedPoint)>> = vec![None; buckets];
        let mut ordinal = 0;
        let mut target = 0;
        scan(&mut |index, point| {
            if !visible(point.x) {
                return;
            }
            if visible_count <= budget {
                chosen.push((index, point.clone()));
            } else if min_max {
                if ordinal == 0 || ordinal + 1 == visible_count {
                    chosen.push((index, point.clone()));
                } else {
                    let bucket = (ordinal - 1) * buckets / (visible_count - 2);
                    match &mut extrema[bucket] {
                        None => {
                            let entry = (index, point.clone());
                            extrema[bucket] = Some((entry.clone(), entry));
                        }
                        Some((min, max)) => {
                            if point.value < min.1.value {
                                *min = (index, point.clone());
                            }
                            if point.value > max.1.value {
                                *max = (index, point.clone());
                            }
                        }
                    }
                }
            } else if target < budget && ordinal == target * (visible_count - 1) / (budget - 1) {
                // Discrete charts retain actual representative observations, never aggregates.
                chosen.push((index, point.clone()));
                target += 1;
            }
            ordinal += 1;
        })?;
        for (min, max) in extrema.into_iter().flatten() {
            chosen.extend([min, max]);
        }
        chosen.sort_unstable_by_key(|(index, _)| *index);
        chosen.dedup_by_key(|(index, _)| *index);
    }
    let points: Vec<_> = chosen.into_iter().map(|(_, point)| point).collect();
    Ok(BackgroundChartSeries {
        total_count,
        visible_count,
        returned_count: points.len(),
        sampled: !raw_limit_exceeded && points.len() < visible_count,
        raw_limit: CHART_RAW_LIMIT,
        raw_limit_exceeded,
        domain,
        points,
    })
}

pub const SAMPLE_COLUMNS: [&str; 5] = ["timestamp_utc", "elapsed_s", "captured", "value", "unit"];

/// One projection for both streaming and manual CSV/XLSX.
pub const SERIAL_COLUMNS: [&str; 5] =
    ["timestamp_utc", "elapsed_s", "captured", "data", "rx_bytes"];
pub fn serial_columns() -> Vec<String> {
    SERIAL_COLUMNS
        .iter()
        .map(|name| (*name).to_owned())
        .collect()
}
fn serial_sample_row(
    sample: &Value,
    format: crate::serial_text::SerialDataFormat,
    decoder: &mut crate::serial_text::SerialTextDecoder,
) -> Result<ResultRow, String> {
    Ok(ResultRow::new(
        serial_columns()
            .into_iter()
            .zip(crate::serial_text::serial_cells(sample, format, decoder)?)
            .map(|(name, value)| WorkflowOutput::new(name, value))
            .collect(),
        None,
    ))
}
pub fn sample_columns(fields: &[String], mode: ScopesExportMode) -> Vec<String> {
    if fields.is_empty() {
        return SAMPLE_COLUMNS.iter().map(|name| (*name).into()).collect();
    }
    let mut columns = vec![
        "timestamp_utc".into(),
        "elapsed_s".into(),
        "captured".into(),
    ];
    for field in fields {
        columns.push(field.clone());
        columns.push(format!("{field}_unit"));
        if mode == ScopesExportMode::ValuesQuality {
            columns.push(format!("{field}_valid"));
            columns.push(format!("{field}_reason"));
        }
    }
    columns
}

pub fn sample_cells(sample: &Value, fields: &[String], mode: ScopesExportMode) -> Vec<Value> {
    if fields.is_empty() {
        return SAMPLE_COLUMNS
            .iter()
            .map(|name| sample[*name].clone())
            .collect();
    }
    let mut cells = vec![
        sample["timestamp_utc"].clone(),
        sample["elapsed_s"].clone(),
        sample["captured"].clone(),
    ];
    for id in fields {
        let reading = &sample["values"][id];
        cells.push(reading["value"].clone());
        cells.push(reading["unit"].clone());
        if mode == ScopesExportMode::ValuesQuality {
            cells.push(reading["valid"].clone());
            cells.push(reading["reason"].clone());
        }
    }
    cells
}

fn sample_row(value: &Value, fields: &[String], mode: ScopesExportMode) -> ResultRow {
    let cells = sample_cells(value, fields, mode);
    ResultRow::new(
        sample_columns(fields, mode)
            .into_iter()
            .zip(cells)
            .map(|(name, value)| WorkflowOutput::new(name, value))
            .collect(),
        None,
    )
}

pub(crate) fn capture_id(background: &str, index: usize) -> String {
    format!("{background}-capture-{index}")
}

pub(crate) fn stream_stem(id: &str) -> String {
    format!("{}-{id}", now_ms())
}

pub(crate) fn output_name(stem: &str, extension: &str, suffix: u64) -> String {
    if suffix == 0 {
        format!("{stem}.{extension}")
    } else {
        format!("{stem}-{suffix}.{extension}")
    }
}

/// Atomically reserve an unused name. Streaming and manual exports share this rule.
pub(crate) fn unique_file(
    folder: &Path,
    stem: &str,
    extension: &str,
) -> Result<(OutputFile, OutputWriter), String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut compact = None;
    let mut suffix = 0_u64;
    loop {
        let stem = compact.as_deref().unwrap_or(stem);
        let path = folder.join(output_name(stem, extension, suffix));
        match OutputFile::create(&path) {
            Ok(file) => return Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => suffix += 1,
            // A later XLSX part or collision suffix can outgrow the first name.
            // Keep the capture and part numbers and still reserve atomically.
            Err(e) if e.kind() == std::io::ErrorKind::InvalidFilename && compact.is_none() => {
                let Some((prefix, tail)) = stem.rsplit_once("-capture-") else {
                    return Err(e.to_string());
                };
                compact = Some(format!("{prefix:.24}...-capture-{tail}"));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Classifies Scopes source evidence separately from Worker termination.
fn scopes_completion(
    summary: &Value,
    received: usize,
    expected: Option<usize>,
    exit_ok: bool,
    stop_accepted: bool,
) -> Result<bool, String> {
    if summary["completed_cycles"].as_u64() != Some(received as u64)
        || summary.get("expected_cycles") != Some(&json!(expected))
        || !matches!(
            summary["data_integrity"].as_str(),
            Some("incomplete" | "no_loss_detected" | "unknown")
        )
    {
        return Err("Scopes stream summary does not match received cycles".into());
    }
    let reason = summary["stop_reason"].as_str();
    let full = expected == Some(received);
    let controlled = stop_accepted && reason == Some("stop_requested");
    if !exit_ok || !(reason == Some("stop_requested") || (reason == Some("count_reached") && full))
    {
        return Err("Scopes Background termination evidence is invalid".into());
    }
    if expected.is_some_and(|count| received > count) {
        return Err("Scopes Background exceeded finite count".into());
    }
    let finite_shortfall = expected.is_some_and(|count| received < count);
    if (finite_shortfall && !controlled)
        || (summary["data_integrity"] == "incomplete" && !(controlled && finite_shortfall))
    {
        return Err("Scopes Background stream is incomplete".into());
    }
    Ok(controlled && !full)
}

enum Command {
    Interaction(
        u64,
        crate::interaction::BackgroundCommand,
        Value,
        Instant,
        mpsc::SyncSender<Result<(), String>>,
    ),
    Action(
        BackgroundAction,
        bool,
        Instant,
        mpsc::SyncSender<Result<(), String>>,
    ),
    Cleanup(bool, bool, mpsc::SyncSender<Result<(), String>>),
}
fn quarantined_runtimes() -> &'static Mutex<std::collections::HashSet<String>> {
    static KEYS: std::sync::OnceLock<Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    KEYS.get_or_init(Default::default)
}

fn runtime_safety_key(spec: &WorkerLaunchSpec) -> String {
    let option = |flag: &str| {
        spec.arguments()
            .windows(2)
            .find(|args| args[0] == flag)
            .map(|args| args[1].to_string_lossy().into_owned())
    };
    let serial = spec
        .manifest()
        .is_some_and(|m| m.tool_id() == &crate::tool::ToolId::serial())
        || option("--baud").is_some()
        || option("--transport").as_deref() == Some("tcp");
    if serial {
        if let Some(port) = option("--port") {
            return format!(
                "serial:{}",
                crate::serial_setup::resource_identity(
                    crate::serial_setup::SerialTransport::Serial,
                    &port
                )
                .unwrap_or(port)
            );
        }
        if let (Some(host), Some(port)) = (option("--host"), option("--tcp-port")) {
            let resource = if host.contains(':') {
                format!("[{host}]:{port}")
            } else {
                format!("{host}:{port}")
            };
            return format!(
                "serial:{}",
                crate::serial_setup::resource_identity(
                    crate::serial_setup::SerialTransport::Tcp,
                    &resource
                )
                .unwrap_or(resource)
            );
        }
        if option("--mode").as_deref() == Some("simulate")
            && (option("--baud").is_some() || option("--transport").as_deref() == Some("tcp"))
        {
            return format!("serial:simulate:{:?}", spec.executable());
        }
    }
    spec.arguments()
        .windows(2)
        .find(|args| args[0] == "--resource")
        .map(|args| {
            // SIM keeps the original resource identity; only known Live VISA
            // address forms share the existing preparation normalization.
            if !spec.arguments().iter().any(|arg| arg == "--simulate")
                && option("--mode").as_deref() != Some("simulate")
                && let Some(resource) = args[1].to_str()
                && let Some(key) = crate::run_preparation::canonical_usb_resource(resource)
                    .or_else(|| crate::run_preparation::canonical_tcpip_resource(resource))
            {
                return format!("resource:{key:?}");
            }
            format!("resource:{:?}", args[1])
        })
        .unwrap_or_else(|| format!("simulate:{:?}:{:?}", spec.executable(), spec.arguments()))
}

pub(crate) fn check_runtime_reuse(spec: &WorkerLaunchSpec) -> Result<(), String> {
    if quarantined_runtimes()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&runtime_safety_key(spec))
    {
        return Err("Background Runtime reuse blocked: previous Worker shutdown is unconfirmed; verify the external tool before restarting the application".into());
    }
    Ok(())
}

pub(crate) const COMMAND_ADMISSION_TIMEOUT: &str = "Command admission deadline expired";

struct Runtime {
    sender: mpsc::SyncSender<Command>,
    thread: JoinHandle<()>,
}

#[derive(Clone)]
enum BackgroundSetup {
    Meters(crate::meters_setup::MetersSetup),
    Scopes(crate::scopes_setup::ScopesSetup),
    Serial,
}

pub struct BackgroundManager {
    pub interaction: crate::interaction::InteractionCore,
    interaction_enabled: bool,
    buffer_fail_run: bool,
    configs: Vec<(BackgroundConfig, BackgroundSetup)>,
    specs: HashMap<ToolInstanceId, WorkerLaunchSpec>,
    runtimes: HashMap<String, Runtime>,
    pub store: SharedBackgroundStore,
    pub failure: RunFailure,
    csv: Option<BackgroundCsvOptions>,
    startup: Duration,
    shutdown: Duration,
    action_timeout: Duration,
    workflow_stop: crate::run::WorkflowStop,
}

impl BackgroundManager {
    fn check_interaction_failure(&self) -> Result<(), String> {
        self.failure.check()?;
        if let Some(error) = self.interaction.snapshot().failure {
            self.failure.fail(error);
            // The dispatcher can publish the shared evidence between our
            // first check and the interaction notification. Return the
            // latched cause rather than a second presentation of it.
            return self.failure.check();
        }
        Ok(())
    }

    fn check_interaction(&self) -> Result<(), String> {
        self.check_interaction_failure()?;
        if self.workflow_stop.is_requested() {
            return Err("Workflow stopped".into());
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
        &mut self,
        background: &str,
        command: crate::interaction::BackgroundCommand,
        arguments: Value,
        interest: bool,
        wait: bool,
        deadline: Instant,
    ) -> Result<u64, String> {
        use crate::interaction::CommandState;
        if !self.interaction_enabled {
            return Err("FG/BG Interaction is disabled".into());
        }
        loop {
            let snapshot = self.interaction.snapshot();
            self.check_interaction()?;
            if self.interaction.is_active(background)? {
                break;
            }
            if Instant::now() >= deadline {
                return Err("BG Command timed out waiting for Active".into());
            }
            self.interaction
                .wait_for_change(snapshot.revision, deadline);
        }
        if self.interaction.snapshot().commands.iter().any(|v| {
            v.background_id == background
                && !matches!(v.state, CommandState::Completed | CommandState::Failed)
        }) {
            return Err(
                "Background Command is busy; wait for its completion before dispatching again"
                    .into(),
            );
        }
        let runtime = self.runtimes.get(background).ok_or("Worker is OFF")?;
        let id = self.interaction.reserve(background, interest)?;
        let generation = self.interaction.command(id)?.generation;
        let (tx, rx) = mpsc::sync_channel(1);
        if runtime
            .sender
            .try_send(Command::Interaction(id, command, arguments, deadline, tx))
            .is_err()
        {
            self.interaction.rejected(id);
            return Err("Background dispatcher is busy or unavailable".into());
        }
        let result = (|| {
            loop {
                match rx.recv_timeout(
                    deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(10)),
                ) {
                    Ok(result) => {
                        result?;
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        self.interaction.observe(
                            id,
                            generation,
                            CommandState::DispatchOutcomeUnknown,
                            Some("Background dispatcher ended during admission".into()),
                        );
                        return Err("Background dispatcher ended during admission".into());
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if Instant::now() >= deadline {
                            self.interaction.observe(
                                id,
                                generation,
                                CommandState::DispatchOutcomeUnknown,
                                Some(format!(
                                    "Dispatch Outcome Unknown: {COMMAND_ADMISSION_TIMEOUT}"
                                )),
                            );
                            return Err(format!(
                                "{background}: Dispatch Outcome Unknown: {COMMAND_ADMISSION_TIMEOUT}"
                            ));
                        }
                        self.check_interaction()?;
                    }
                }
            }
            if wait {
                loop {
                    let snapshot = self.interaction.snapshot();
                    self.check_interaction()?;
                    if self.interaction.command(id)?.state == CommandState::Completed {
                        break;
                    }
                    if Instant::now() >= deadline {
                        return Err("BG Command completion timed out".into());
                    }
                    self.interaction
                        .wait_for_change(snapshot.revision, deadline);
                }
            }
            Ok(id)
        })();
        self.interaction.finish_dispatch(id);
        result
    }

    pub fn get_buffer_data(
        &self,
        background: &str,
        mode: crate::interaction::BufferReadMode,
        count: Option<usize>,
    ) -> Result<Value, String> {
        self.check_interaction()?;
        self.interaction.buffer_data(background, mode, count)
    }

    pub fn get_buffer_status(&self, background: &str) -> Result<Value, String> {
        self.check_interaction()?;
        self.interaction.buffer_status(background)
    }

    pub fn get_data(
        &self,
        background: &str,
        operation: &crate::interaction::InteractionOperation,
        command: Option<u64>,
        deadline: Instant,
    ) -> Result<Value, String> {
        use crate::interaction::InteractionOperation;
        self.check_interaction()?;
        if matches!(operation, InteractionOperation::GetLatest {}) {
            return self.interaction.latest(background);
        }
        let next = if matches!(operation, InteractionOperation::WaitNext {}) {
            Some(self.interaction.next(background)?)
        } else {
            None
        };
        loop {
            let snapshot = self.interaction.snapshot();
            self.check_interaction()?;
            let value = if let Some(next) = &next {
                next.poll()?
            } else {
                self.interaction.take_result(
                    command.ok_or("Source BG Command Step did not execute in this scope")?,
                )?
            };
            if let Some(value) = value {
                return Ok(value);
            }
            if Instant::now() >= deadline {
                return Err("Background data Step timed out".into());
            }
            self.interaction
                .wait_for_change(snapshot.revision, deadline);
        }
    }

    pub fn wait_commands(&self, background: Option<&str>, deadline: Instant) -> Result<(), String> {
        use crate::interaction::CommandState;
        loop {
            let snapshot = self.interaction.snapshot();
            self.check_interaction_failure()?;
            if snapshot.commands.iter().all(|c| {
                background.is_some_and(|b| b != c.background_id)
                    || matches!(c.state, CommandState::Completed | CommandState::Failed)
            }) {
                return Ok(());
            }
            self.check_interaction()?;
            if Instant::now() >= deadline {
                return Err("Timed out waiting for outstanding Background Commands".into());
            }
            self.interaction
                .wait_for_change(snapshot.revision, deadline);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        template: &Template,
        specs: &HashMap<ToolInstanceId, WorkerLaunchSpec>,
        store: SharedBackgroundStore,
        failure: RunFailure,
        csv: Option<BackgroundCsvOptions>,
        startup: Duration,
        shutdown: Duration,
        action_timeout: Duration,
        workflow_stop: crate::run::WorkflowStop,
    ) -> Self {
        let configs = template.backgrounds();
        {
            let mut data = store.lock().unwrap_or_else(|e| e.into_inner());
            data.workers = configs
                .iter()
                .map(|c| BackgroundStatus {
                    id: c.id.clone(),
                    state: "off".into(),
                    stream_state: None,
                    live_monitor: c.live_monitor,
                    error: None,
                    monitor: VecDeque::new(),
                })
                .collect();
        }
        Self {
            interaction: crate::interaction::InteractionCore::with_buffer(
                template.workflow().interaction().max_active_command_status,
                template
                    .workflow()
                    .interaction()
                    .buffer
                    .enabled
                    .then_some(template.workflow().interaction().buffer.mode),
            )
            .expect("validated capacity"),
            interaction_enabled: template.workflow().interaction().enabled,
            buffer_fail_run: template.workflow().interaction().buffer.enabled
                && template.workflow().interaction().buffer.overflow_policy
                    == crate::interaction::OverflowPolicy::FailRun,
            configs: configs
                .iter()
                .map(|config| {
                    let instance = template
                        .tool_instances()
                        .iter()
                        .find(|instance| instance.id == config.tool_instance_id)
                        .expect("Background Tool Instance was validated");
                    let setup = if let Some(meters) = instance.meters_setup() {
                        BackgroundSetup::Meters(meters.clone())
                    } else if instance.serial_setup().is_some() {
                        BackgroundSetup::Serial
                    } else {
                        BackgroundSetup::Scopes(
                            instance
                                .scopes_setup()
                                .expect("validated Scopes Background")
                                .clone(),
                        )
                    };
                    (config.clone(), setup)
                })
                .collect(),
            specs: specs.clone(),
            runtimes: HashMap::new(),
            store,
            failure,
            csv,
            startup,
            shutdown,
            action_timeout,
            workflow_stop,
        }
    }

    pub fn action(
        &mut self,
        id: &str,
        action: BackgroundAction,
        capture: bool,
    ) -> Result<(), String> {
        self.action_with_evidence(id, action, capture)
            .map_err(|(message, _)| message)
    }

    // Preserve the identity of an error already recorded by the named
    // dispatcher. Callers rendering a failed step can report that evidence
    // once, without collapsing a different error that has similar text.
    pub(crate) fn action_with_evidence(
        &mut self,
        id: &str,
        action: BackgroundAction,
        capture: bool,
    ) -> Result<(), (String, Option<String>)> {
        self.failure
            .check()
            .map_err(|error| (error.clone(), Some(error)))?;
        self.action_inner(id, action, capture)
            .map_err(|error| self.failure.background_step_error(id, error))
    }

    fn action_inner(
        &mut self,
        id: &str,
        action: BackgroundAction,
        capture: bool,
    ) -> Result<(), String> {
        if action == BackgroundAction::WorkerOn {
            if self.runtimes.contains_key(id) {
                return Err(format!(
                    "{id}: Worker already ON; release it before restarting"
                ));
            }
            let (config, setup) = self
                .configs
                .iter()
                .find(|(c, _)| c.id == id)
                .cloned()
                .ok_or("Unknown Background ID")?;
            let scopes = matches!(&setup, BackgroundSetup::Scopes(_));
            let serial = matches!(&setup, BackgroundSetup::Serial);
            let sample_count = match &setup {
                BackgroundSetup::Meters(meters) if meters.trigger_mode.is_custom() => {
                    meters.sample_count
                }
                _ => 1,
            };
            let expected_readings = config
                .limit_count
                .map(|count| {
                    count
                        .checked_mul(sample_count)
                        .ok_or_else(|| format!("{}: expected reading count overflow", config.id))
                })
                .transpose()?;
            if let Some(worker) = self
                .store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .workers
                .iter_mut()
                .find(|w| w.id == id)
            {
                worker.monitor.clear();
                worker.stream_state = None;
                worker.error = None;
            }
            let spec = self
                .specs
                .get(&config.tool_instance_id)
                .cloned()
                .ok_or("Missing Background launch specification")?;
            let expected_tool = if scopes {
                crate::tool::ToolId::scopes()
            } else if serial {
                crate::tool::ToolId::serial()
            } else {
                crate::tool::ToolId::meters()
            };
            let manifest = match spec.manifest() {
                Some(manifest) => manifest.clone(),
                None => crate::adapters::probe_existing_worker_integration(
                    spec.executable(),
                    &expected_tool,
                )?,
            };
            if manifest.tool_id() != &expected_tool
                || manifest.feature("common.streaming").is_none()
            {
                return Err("Background Unsupported by selected Worker Manifest".into());
            }
            if config.command_trigger
                && manifest.command_kind("software_trigger") != Some("control")
            {
                return Err("Selected Worker does not support Software Trigger control".into());
            }
            // Every mode must honor an existing interaction quarantine. Only
            // command-trigger lifecycles create that guard; ordinary capture
            // quality errors keep their existing restart behavior.
            let safety_key = config.command_trigger.then(|| runtime_safety_key(&spec));
            check_runtime_reuse(&spec)?;
            let spec = spec.with_manifest(manifest);
            let (sender, receiver) = mpsc::sync_channel(1);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let generation = self.interaction.worker_on(id)?;
            let mut dispatcher = Dispatcher {
                event_errors: Vec::new(),
                report_buffer_overflow: self.buffer_fail_run,
                stopping: false,
                interaction: self.interaction.clone(),
                generation,
                pending_command: None,
                command_source_active: false,
                safety_key,
                runtime_key: runtime_safety_key(&spec),
                jobs: None,
                next_job_poll: Instant::now(),
                config: config.clone(),
                expected_readings,
                custom: matches!(&setup, BackgroundSetup::Meters(meters) if meters.trigger_mode.is_custom()),
                scopes,
                serial,
                timer: if scopes || serial || config.command_trigger {
                    None
                } else {
                    config_timer(&config, sample_count, self.startup, self.action_timeout)?
                },
                workflow_stop: self.workflow_stop.clone(),
                store: self.store.clone(),
                failure: self.failure.clone(),
                csv: self.csv.clone(),
                current: None,
                writer: None,
                serial_decoder: Default::default(),
                auto_closed: false,
                stream_state: None,
                total: 0,
                summary: None,
                ended: false,
                first_sample_ms: None,
            };
            let startup = self.startup;
            let action_timeout = self.action_timeout;
            let shutdown = self.shutdown;
            let thread = thread::Builder::new()
                .name(format!("background-{id}"))
                .spawn(move || {
                    let mut rejected_session = None;
                    let prepared: Result<WorkerSession, String> = (|| {
                        if capture {
                            dispatcher.capture_on("")?;
                        }
                        let session = start_worker(&spec.clone().with_bounded_events(), startup)
                            .map_err(|e| e.to_string())?;
                        dispatcher.jobs = Some(session.shared_job_tracker());
                        let adoption = &session.ready().features()["common.streaming"];
                        let expected_lifecycle = if scopes {
                            "deferred_start"
                        } else {
                            "run_bound"
                        };
                        if adoption["contract_version"] != 1
                            || adoption["lifecycles"] != json!([expected_lifecycle])
                            || session
                                .ready()
                                .stream()
                                .and_then(|s| s["lifecycle"].as_str())
                                != Some(expected_lifecycle)
                        {
                            rejected_session = Some(session);
                            return Err("Unsupported Background streaming lifecycle".into());
                        }
                        if let BackgroundSetup::Scopes(scopes_setup) = &setup {
                            let mode = if spec.arguments().iter().any(|arg| arg == "--simulate") {
                                crate::run::ExecutionMode::Simulate
                            } else {
                                crate::run::ExecutionMode::Live
                            };
                            let result = crate::adapters::scopes::validate_session(
                                &session,
                                mode,
                                &spec,
                                action_timeout,
                            )
                            .and_then(|()| {
                                crate::adapters::scopes::apply_setup(
                                    &session,
                                    scopes_setup,
                                    action_timeout,
                                )
                            })
                            .and_then(|()| {
                                crate::adapters::scopes::start_background_stream(
                                    &session,
                                    &dispatcher.config.scopes_measurements,
                                    dispatcher.config.limit_count,
                                    dispatcher.config.scopes_interval_seconds.unwrap_or(1.0),
                                    startup,
                                )
                            });
                            if let Err(error) = result {
                                rejected_session = Some(session);
                                return Err(error);
                            }
                        }
                        if let Some(index) = dispatcher.current {
                            dispatcher
                                .store
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .datasets[index]
                                .metadata
                                .worker_run_id = session.ready().run_id().into();
                        }
                        dispatcher.state("on", None);
                        Ok(session)
                    })();
                    match prepared {
                        Ok(session) => {
                            let _ = ready_tx.send(Ok(()));
                            dispatcher.run(session, receiver, shutdown);
                        }
                        Err(error) => {
                            dispatcher.fail(&error);
                            if let Some(session) = rejected_session {
                                dispatcher.shutdown_rejected(session, shutdown);
                            }
                            dispatcher.finish("failed", "incomplete");
                            let _ = ready_tx.send(Err(error));
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            let ready = if scopes {
                // Scopes bounds startup, status, each Setup job and stream start.
                ready_rx.recv().map_err(|e| e.to_string())
            } else {
                ready_rx
                    .recv_timeout(self.startup + self.shutdown + Duration::from_secs(1))
                    .map_err(|e| e.to_string())
            };
            if matches!(ready, Ok(Err(_))) {
                // An explicit startup failure is terminal. The dispatcher will
                // never read a Cleanup command, even if its receiver is still alive.
                if thread.join().is_err() {
                    self.failure
                        .record(RunStage::Cleanup, format!("{id}: dispatcher panicked"));
                }
            } else {
                // A timeout leaves the worker state unknown. Retain it for cleanup.
                self.runtimes.insert(id.into(), Runtime { sender, thread });
            }
            return ready?;
        }
        let deadline = Instant::now() + self.action_timeout;
        if action == BackgroundAction::WorkerOff {
            self.wait_commands(Some(id), deadline)?;
        }
        let runtime = self
            .runtimes
            .get(id)
            .ok_or_else(|| format!("{id}: Worker is OFF"))?;
        let (tx, rx) = mpsc::sync_channel(1);
        runtime
            .sender
            .send(Command::Action(action, capture, deadline, tx))
            .map_err(|e| e.to_string())?;
        let result = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| e.to_string())?;
        if action == BackgroundAction::WorkerOff && result.is_ok() {
            let runtime = self.runtimes.remove(id).unwrap();
            runtime
                .thread
                .join()
                .map_err(|_| "Background dispatcher panicked")?;
        }
        result
    }

    /// Internal cleanup is idempotent, and attempts every background after failure.
    pub fn cleanup(&mut self) -> Result<(), String> {
        self.cleanup_after_workflow(false, false)
            .map_err(|errors| errors.join("; "))
    }

    pub(crate) fn cleanup_after_workflow(
        &mut self,
        stopping: bool,
        stopped: bool,
    ) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        for (id, runtime) in self.runtimes.drain() {
            let (tx, rx) = mpsc::sync_channel(1);
            if runtime
                .sender
                .send(Command::Cleanup(stopping, stopped, tx))
                .is_ok()
            {
                match rx.recv_timeout(self.action_timeout + self.shutdown + Duration::from_secs(1))
                {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => errors.push(format!("{id}: {e}")),
                    Err(e) => errors.push(format!("{id}: {e}")),
                }
            }
            if runtime.thread.join().is_err() {
                errors.push(format!("{id}: dispatcher panicked"));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl Drop for BackgroundManager {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

/// One in-flight measurement; only validated source samples advance it.
struct SoftwareTimer {
    interval: Duration,
    batch_size: usize,
    batch_timeout: Duration,
    control_timeout: Duration,
    next_at: Instant,
    pending: Option<(usize, Instant)>,
    ready_deadline: Instant,
    end_deadline: Option<Instant>,
    stopping: bool,
}

fn config_timer(
    config: &BackgroundConfig,
    batch_size: usize,
    startup: Duration,
    action: Duration,
) -> Result<Option<SoftwareTimer>, String> {
    config
        .timer_interval_ms
        .map(|interval| {
            let now = Instant::now();
            let batch_timeout = u32::try_from(batch_size)
                .ok()
                .and_then(|n| action.checked_mul(n))
                .filter(|timeout| now.checked_add(*timeout).is_some())
                .ok_or("Software measurement timeout is too large")?;
            Ok(SoftwareTimer {
                interval: Duration::from_millis(interval),
                batch_size,
                batch_timeout,
                control_timeout: action,
                next_at: now,
                pending: None,
                ready_deadline: now
                    .checked_add(startup)
                    .ok_or("Software startup timeout is too large")?,
                end_deadline: None,
                stopping: false,
            })
        })
        .transpose()
}

impl SoftwareTimer {
    fn sample(&mut self, now: Instant) -> Result<(), String> {
        if self.stopping {
            return Ok(());
        }
        let (remaining, deadline) = self
            .pending
            .as_mut()
            .ok_or("Software sample received without an outstanding trigger")?;
        if now >= *deadline {
            return Err(
                "Software Background timed out waiting for the complete measurement".into(),
            );
        }
        *remaining -= 1;
        if *remaining == 0 {
            self.pending = None;
            self.next_at = now
                .checked_add(self.interval)
                .ok_or("Timer Interval is too large")?;
        }
        Ok(())
    }
}

fn append_error(target: &mut Option<String>, error: &str) {
    match target {
        Some(prior) if prior == error => {}
        Some(prior) => {
            prior.push_str("; ");
            prior.push_str(error);
        }
        None => *target = Some(error.to_owned()),
    }
}

struct Dispatcher {
    event_errors: Vec<String>,
    stopping: bool,
    interaction: crate::interaction::InteractionCore,
    generation: u64,
    pending_command: Option<u64>,
    report_buffer_overflow: bool,
    command_source_active: bool,
    safety_key: Option<String>,
    runtime_key: String,
    jobs: Option<Arc<Mutex<crate::common_job::JobTracker>>>,
    next_job_poll: Instant,
    config: BackgroundConfig,
    expected_readings: Option<usize>,
    custom: bool,
    scopes: bool,
    serial: bool,
    timer: Option<SoftwareTimer>,
    workflow_stop: crate::run::WorkflowStop,
    store: SharedBackgroundStore,
    failure: RunFailure,
    csv: Option<BackgroundCsvOptions>,
    current: Option<usize>,
    writer: Option<ResultRowsCsvWriter<CsvDestination>>,
    serial_decoder: crate::serial_text::SerialTextDecoder,
    auto_closed: bool,
    stream_state: Option<String>,
    total: usize,
    summary: Option<Value>,
    ended: bool,
    first_sample_ms: Option<i64>,
}

impl Dispatcher {
    fn dispatch_command(
        &mut self,
        session: Option<&WorkerSession>,
        id: u64,
        command: crate::interaction::BackgroundCommand,
        arguments: Value,
        deadline: Instant,
    ) -> Result<(), String> {
        use crate::interaction::CommandState;
        let serial_tx = command != crate::interaction::BackgroundCommand::SoftwareTrigger;
        let reject = if (serial_tx && !self.serial) || (!serial_tx && !self.config.command_trigger)
        {
            Some("BG Command is unsupported by this Background")
        } else if serial_tx
            && !session.is_some_and(|s| s.supports_async_command(command.native_name()))
        {
            Some("Worker does not support the Serial Async Job")
        } else if self.pending_command.is_some() {
            Some("Background Command is busy")
        } else if Instant::now() >= deadline {
            Some("BG Command expired before dispatch")
        } else if self.workflow_stop.is_requested() || self.failure.check().is_err() {
            Some("Workflow is stopping")
        } else if session.is_none() || !self.command_source_active {
            Some("Background Source is not active")
        } else {
            None
        };
        if let Some(error) = reject {
            self.interaction.rejected(id);
            return Err(error.into());
        }
        let session = session.unwrap();
        if serial_tx {
            self.retire_serial_jobs(false);
        }
        let client_id = format!("interaction-{id}");
        let native_command = command.native_name();
        let request = json!({"schema_version":3,"command":native_command,"job_id":client_id,
            "arguments":if serial_tx { arguments } else { json!({"metadata":{"orchestrator_command_id":id.to_string()}}) }});
        if serial_tx {
            session
                .job_tracker()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .register(&client_id, native_command)?;
            // Arm before the first possible TX, including lost or malformed ACKs.
            self.safety_key = Some(self.runtime_key.clone());
        }
        // HTTP admission must not own the dispatcher while Stop or a failure
        // needs it. Only this dispatcher consumes JSONL and updates Core. The
        // transport task sends once, has the original deadline, and cannot
        // publish late evidence into a stopped/replaced runtime.
        let client = crate::worker_http::WorkerClient::new(session.ready());
        let (tx, rx) = mpsc::sync_channel(1);
        if let Err(error) = thread::Builder::new()
            .name("background-admission".into())
            .spawn(move || {
                if Instant::now() >= deadline {
                    return;
                }
                let response = client.command_with_rejection_timeout(
                    &request,
                    deadline.saturating_duration_since(Instant::now()),
                );
                let _ = tx.send(response);
            })
        {
            if serial_tx {
                session
                    .job_tracker()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .retire(&client_id);
            }
            self.interaction.rejected(id);
            return Err(error.to_string());
        }
        self.pending_command = Some(id);
        let response = loop {
            if self.workflow_stop.is_requested() || self.failure.check().is_err() {
                // Cancellation is not a rejection. Keep the reservation and
                // resource guard until Worker OFF has actually been verified.
                if let Some(key) = &self.safety_key {
                    quarantined_runtimes()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(key.clone());
                }
                return Err("Workflow stopping before command acceptance".into());
            }
            match rx.recv_timeout(Duration::from_millis(5)) {
                Ok(response) => {
                    break response.map_err(|error| match error {
                        // The HTTP task has exactly this command's admission
                        // deadline. Its typed timeout and the caller deadline
                        // are two observations of the same failed admission.
                        crate::worker_http::WorkerHttpError::Request(ureq::Error::Timeout(_)) => {
                            COMMAND_ADMISSION_TIMEOUT.into()
                        }
                        other => other.to_string(),
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    break Err(if Instant::now() >= deadline {
                        COMMAND_ADMISSION_TIMEOUT.into()
                    } else {
                        "Command admission transport ended".into()
                    });
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() >= deadline {
                break Err(COMMAND_ADMISSION_TIMEOUT.into());
            }
            match session.recv_background_event(Duration::from_millis(1)) {
                Ok(event) => {
                    let result = self.event(event);
                    self.active_event_failed(result);
                }
                Err(WorkerEventError::Timeout(_)) => {}
                Err(error) => break Err(error.to_string()),
            }
        };
        let admitted = match response {
            Ok((code, reply)) if code != 202 => {
                match crate::common_v3::command_rejected(
                    &reply,
                    code,
                    session.ready().run_id(),
                    native_command,
                    &client_id,
                ) {
                    Ok(reason)
                        if self
                            .interaction
                            .command(id)
                            .is_ok_and(|status| status.state == CommandState::Dispatching) =>
                    {
                        self.pending_command = None;
                        if serial_tx {
                            session
                                .job_tracker()
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .retire(&client_id);
                        }
                        self.interaction.rejected(id);
                        return Err(format!("BG Command rejected: {reason}"));
                    }
                    Ok(_) => Err("Command rejection contradicts observed execution".into()),
                    Err(error) => Err(error),
                }
            }
            Ok((code, reply)) => crate::common_v3::command_accepted(
                &reply,
                code,
                session.ready().run_id(),
                native_command,
                &client_id,
                if serial_tx { "async_job" } else { "control" },
            )
            .and_then(|worker_id| {
                if serial_tx {
                    let worker_id =
                        worker_id.ok_or("Serial Async Job ACK missing worker_job_id")?;
                    if session
                        .job_tracker()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .accepted(&client_id, native_command, &worker_id)?
                        == crate::common_job::JobObservation::Conflict
                    {
                        session.retain_background_protocol_error(
                            "Serial Async Job ACK identity conflict",
                        );
                        return Err("Serial Async Job ACK identity conflict".into());
                    }
                }
                Ok(())
            }),
            Err(error) => Err(error),
        };
        match admitted {
            Ok(()) => {
                self.interaction
                    .observe(id, self.generation, CommandState::Accepted, None);
                Ok(())
            }
            Err(error) => {
                let error = format!("Dispatch Outcome Unknown: {error}");
                if let Some(key) = &self.safety_key {
                    quarantined_runtimes()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(key.clone());
                }
                let evidence = format!("{}: {error}", self.config.id);
                self.failure.record_additional(evidence.clone());
                self.interaction.observe(
                    id,
                    self.generation,
                    CommandState::DispatchOutcomeUnknown,
                    Some(error),
                );
                Err(evidence)
            }
        }
    }

    fn state(&self, state: &str, error: Option<String>) {
        let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let worker = data
            .workers
            .iter_mut()
            .find(|w| w.id == self.config.id)
            .unwrap();
        worker.stream_state = self.stream_state.clone();
        if let Some(error) = error {
            worker.error = Some(error);
        } else if worker.error.is_some() {
            return;
        }
        worker.state = state.into();
    }

    // Ready was received, but the stream was never adopted. Verify shutdown
    // without requiring stream end events or sending a second stop.
    fn shutdown_rejected(&self, session: WorkerSession, timeout: Duration) {
        let message = match session.shutdown(timeout) {
            Ok(status) if status.success() => return,
            Ok(status) => format!("Worker exited with {status}"),
            Err(source) => format!("Worker shutdown failed: {source}"),
        };
        self.failure
            .record(RunStage::Shutdown, format!("{}: {message}", self.config.id));
    }

    // A sample can fail both validation and export, and the same failure
    // can recur during shutdown. Keep distinct causes until this Worker ends.
    fn remember_error(&mut self, error: &str) -> bool {
        if self.event_errors.iter().any(|prior| prior == error) {
            return false;
        }
        self.event_errors.push(error.to_owned());
        true
    }

    fn record_event_error(&mut self, error: &str) {
        if self.remember_error(error) {
            // A fatal event takes precedence over loss in this Worker's buffer,
            // including events drained later during shutdown.
            self.report_buffer_overflow = false;
            self.failure
                .record_additional(format!("{}: {error}", self.config.id));
        }
    }

    fn fail(&mut self, error: &str) {
        self.record_event_error(error);
        self.finish_recorded_failure(error);
    }

    fn finish_recorded_failure(&mut self, error: &str) {
        self.remember_error(error);
        if let Some(id) = self.pending_command.take() {
            self.interaction.observe(
                id,
                self.generation,
                crate::interaction::CommandState::Failed,
                Some(error.into()),
            );
        }
        if let Some(writer) = &mut self.writer
            && let Err(error) = writer.finish()
        {
            let message = format!("{}: Background CSV final flush: {error}", self.config.id);
            self.failure.record(RunStage::Stream, message.clone());
            self.remember_error(&message);
        }
        let message = self.event_errors.join("; ");
        // Keep accepting valid tail samples until bounded shutdown completes.
        if let Some(index) = self.current {
            let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let metadata = &mut data.datasets[index].metadata;
            if let Some(writer) = &self.writer {
                metadata.csv_rows = writer.rows_written();
            }
            metadata.status = "failed".into();
            metadata.quality = "incomplete".into();
            metadata.error = Some(message.clone());
        }
        self.writer = None;
        self.state("failed", Some(message));
    }
    fn csv_error(&self, error: impl std::fmt::Display) -> String {
        let message = format!("Background CSV: {error}");
        self.failure
            .record(RunStage::Stream, format!("{}: {message}", self.config.id));
        message
    }

    fn row_write_error(&mut self, error: impl std::fmt::Display) -> String {
        // Retain the Capture error without treating it as an invalid event.
        let message = self.csv_error(error);
        self.remember_error(&message);
        message
    }

    fn capture_on(&mut self, worker_run_id: &str) -> Result<(), String> {
        self.serial_decoder = Default::default();
        if self.ended || self.stream_state.as_deref() == Some("ended") {
            return Err("Cannot Capture ON an ended stream; release Worker first".into());
        }
        if self.current.is_some() {
            return Err("Capture already ON".into());
        }
        let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let id = capture_id(&self.config.id, data.datasets.len() + 1);
        let mut metadata = DatasetMetadata {
            id: id.clone(),
            background_id: self.config.id.clone(),
            worker_run_id: worker_run_id.into(),
            started_ms: now_ms(),
            finished_ms: None,
            status: "recording".into(),
            quality: "unknown".into(),
            row_count: 0,
            tool_kind: if self.serial {
                "serial"
            } else if self.scopes {
                "scopes"
            } else {
                "meters"
            }
            .into(),
            rx_bytes: 0,
            fields: self
                .config
                .scopes_measurements
                .iter()
                .map(|item| item.id.clone())
                .collect(),
            field_stats: BTreeMap::new(),
            min: None,
            max: None,
            avg: None,
            csv_path: None,
            csv_rows: 0,
            csv_file: None,
            error: None,
        };
        if let Some(options) = &self.csv
            && options
                .background_id
                .as_ref()
                .is_none_or(|id| id == &self.config.id)
        {
            let (output, file) = unique_file(&options.output_folder, &stream_stem(&id), "csv")
                .map_err(|error| self.csv_error(error))?;
            metadata.csv_path = Some(output.path.display().to_string());
            #[cfg(test)]
            let file = Box::new(file) as CsvDestination;
            let columns = if self.serial {
                serial_columns()
            } else {
                sample_columns(&metadata.fields, options.scopes_format)
            };
            match ResultRowsCsvWriter::new(file, columns) {
                Ok(writer) => self.writer = Some(writer),
                Err(error) => {
                    data.partial_csv.push(output);
                    return Err(self.csv_error(error));
                }
            }
            metadata.csv_file = Some(output);
        }
        self.current = Some(data.datasets.len());
        self.auto_closed = false;
        data.datasets.push(Dataset {
            metadata,
            samples: Vec::new(),
        });
        Ok(())
    }
    fn finish(&mut self, status: &str, quality: &str) {
        let quality = if quality == "no_loss_detected" {
            self.summary
                .as_ref()
                .and_then(|s| {
                    if self.scopes {
                        s["stream_summary"]["data_integrity"].as_str()
                    } else {
                        s["data_integrity"].as_str()
                    }
                })
                .unwrap_or("unknown")
        } else {
            quality
        };
        let flush_error = self
            .writer
            .as_mut()
            .and_then(|writer| writer.finish().err())
            .map(|e| format!("{}: Background CSV final flush: {e}", self.config.id));
        if let Some(error) = &flush_error {
            self.failure.record(RunStage::Stream, error.clone());
        }
        if let Some(index) = self.current.take() {
            let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
            let metadata = &mut data.datasets[index].metadata;
            if let Some(writer) = &self.writer {
                metadata.csv_rows = writer.rows_written();
            }
            if metadata.status != "failed" {
                metadata.status = if flush_error.is_some() {
                    "failed"
                } else {
                    status
                }
                .into();
                metadata.quality = quality.into();
            }
            if let Some(error) = flush_error {
                append_error(&mut metadata.error, &error);
                metadata.status = "failed".into();
                metadata.quality = "incomplete".into();
            }
            metadata.finished_ms = Some(now_ms());
        }
        self.writer = None;
    }
    fn capture_off(&mut self) -> Result<(), String> {
        if self.current.is_none() {
            if self.auto_closed {
                self.auto_closed = false;
                return Ok(());
            }
            return Err("Capture already OFF".into());
        }
        self.finish("completed", "unknown");
        self.failure.check()
    }
    // False is a sticky Serial identity conflict already recorded at its
    // original Worker/ACK receipt, not another failure occurrence.
    // Preserve the existing active-event fail/cleanup path without adding
    // a second RunFailure entry or publishing an ambiguous terminal.
    fn active_event_failed(&mut self, result: Result<bool, String>) -> bool {
        match result {
            Ok(true) => false,
            Ok(false) => {
                self.finish_recorded_failure("Conflicting Serial Job terminal identity");
                true
            }
            Err(error) => {
                self.fail(&error);
                true
            }
        }
    }

    fn event(&mut self, native: Value) -> Result<bool, String> {
        // Capture adds derived columns. Interaction must see the original Worker event.
        let captured = match native["event"].as_str() {
            Some("sample") => self.record_sample(native.clone()),
            Some("rx") if self.serial => self.serial_rx(native.clone()),
            Some("rx") => Err("Serial RX event from a non-Serial worker".into()),
            _ => return self.control_event(native),
        };
        let (validation, correlation, write) = match captured {
            Ok(row) => {
                let write = self.write_capture_row(&row);
                let validation = self.validate_sample_sequence(&row);
                let correlation = self.validate_sample_command(&row);
                (validation, correlation, write)
            }
            Err(error) => (Err(error), Ok(()), Ok(())),
        };

        // Record every independent failure before waking interaction observers.
        for check in [&validation, &correlation] {
            if let Err(reason) = check {
                self.record_event_error(reason);
            }
        }
        let write = write.map_err(|error| self.row_write_error(error));
        let valid = validation.and(correlation);
        self.publish_data(&native, &valid);

        // A failed write still fails the run and cannot complete a pending command.
        valid?;
        write?;
        if self.config.command_trigger {
            let id = self.pending_command.unwrap(); // Validated before publication.
            self.interaction.result(id, self.generation, Ok(native));
            self.interaction.observe(
                id,
                self.generation,
                crate::interaction::CommandState::Completed,
                None,
            );
            self.pending_command = None;
        }
        Ok(true)
    }

    fn publish_data(&mut self, native: &Value, valid: &Result<(), String>) {
        let quality = valid.clone().and_then(|()| {
            if self.scopes
                && native["values"]
                    .as_object()
                    .is_some_and(|v| v.values().any(|v| v["valid"] != true))
            {
                Err("Latest Scopes event contains invalid measurements".into())
            } else {
                Ok(native.clone())
            }
        });
        let overflow = self
            .interaction
            .data(&self.config.id, self.generation, quality);
        if overflow && self.report_buffer_overflow {
            self.report_buffer_overflow = false;
            self.failure.record_additional(format!(
                "{}: Data Buffer overflow (data lost)",
                self.config.id
            ));
        }
    }

    fn serial_job_event(&mut self, event: &Value) -> Result<bool, String> {
        if !matches!(event["event"].as_str(), Some("status" | "job_finished")) {
            return Ok(true);
        }
        let Some(jobs) = &self.jobs else {
            return Ok(true);
        };
        let terminals: Vec<_> = {
            let mut jobs = jobs.lock().unwrap_or_else(|e| e.into_inner());
            if event["event"] == "status"
                && jobs.snapshot(event)? == crate::common_job::JobObservation::Conflict
            {
                return Err("Conflicting Serial Job terminal identity".into());
            }
            if jobs.has_conflicts() {
                // The sticky tracker conflict has already been observed by
                // Worker receipt/command handling. Never publish an
                // ambiguous terminal; shutdown independently checks tracker
                // conflicts and retained protocol evidence. A later valid
                // Status cannot manufacture another copy of that error.
                return Ok(false);
            }
            jobs.jobs()
                .filter_map(|(client, job)| {
                    let id = client.strip_prefix("interaction-")?.parse::<u64>().ok()?;
                    Some((id, job.terminal()?.clone()))
                })
                .collect()
        };
        for (id, terminal) in terminals {
            let evidence = if event["event"] == "status" {
                &event["last_job"]
            } else {
                event
            };
            if evidence["job_id"].as_str() == terminal.job_id.as_deref()
                && evidence["result"] != terminal.result
            {
                return Err("Contradictory Serial Job result".into());
            }
            if event["event"] == "job_finished"
                && event["job_id"].as_str() == terminal.job_id.as_deref()
            {
                // Never publish a last_job snapshot as an original JSONL event.
                self.interaction
                    .result(id, self.generation, Ok(event.clone()));
            }
            if terminal.state != "succeeded" {
                let error = format!(
                    "Serial {} Job {}: {}",
                    terminal.command, terminal.state, terminal.error
                );
                let first_failure = self
                    .interaction
                    .command(id)
                    .is_ok_and(|status| status.state != crate::interaction::CommandState::Failed);
                if first_failure {
                    self.failure
                        .record_additional(format!("{}: {error}", self.config.id));
                }
                self.interaction.observe(
                    id,
                    self.generation,
                    crate::interaction::CommandState::Failed,
                    Some(error.clone()),
                );
                if self.pending_command == Some(id) {
                    self.pending_command = None;
                }
                // A valid failed Job fails the Run, but is not evidence that a
                // subsequent, fully verified Worker OFF was unconfirmed.
                if first_failure {
                    self.finish_recorded_failure(&error);
                }
                continue;
            }
            if !terminal.result.is_object() {
                return Err("Serial Job success result must be an object".into());
            }
            // Settle before publishing Completed: the executor may immediately
            // release Loop interest and reserve the next iteration's result.
            self.interaction.settle_result_identity(id, self.generation);
            self.interaction.observe(
                id,
                self.generation,
                crate::interaction::CommandState::Completed,
                None,
            );
            if self.pending_command == Some(id) {
                self.pending_command = None;
            }
        }
        Ok(true)
    }

    fn retire_serial_jobs(&self, keep_latest: bool) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        let mut jobs = jobs.lock().unwrap_or_else(|e| e.into_inner());
        let latest = jobs
            .jobs()
            .filter_map(|(client, job)| {
                job.terminal()?;
                client.strip_prefix("interaction-")?.parse::<u64>().ok()
            })
            .max();
        let settled: Vec<_> = jobs
            .jobs()
            .filter_map(|(client, job)| {
                job.terminal()?;
                let id = client.strip_prefix("interaction-")?.parse::<u64>().ok()?;
                if keep_latest && latest == Some(id) {
                    return None;
                }
                if let Ok(status) = self.interaction.command(id)
                    && matches!(status.result, crate::interaction::ResultState::Pending)
                {
                    return None;
                }
                Some(client.to_owned())
            })
            .collect();
        for client in settled {
            jobs.retire(&client);
        }
    }

    fn validate_sample_command(&self, sample: &Value) -> Result<(), String> {
        if !self.config.command_trigger {
            return Ok(());
        }
        let id = self
            .pending_command
            .ok_or("Uncorrelated Meters sample without a pending BG Command")?;
        if sample["trigger_metadata"]["orchestrator_command_id"].as_str()
            != Some(id.to_string().as_str())
        {
            return Err("Meters result Command ID mismatch; result was not assigned".into());
        }
        Ok(())
    }

    fn control_event(&mut self, event: Value) -> Result<bool, String> {
        if self.serial && !self.serial_job_event(&event)? {
            return Ok(false);
        }
        match event["event"].as_str().unwrap_or("") {
            "status" => {
                self.stream_state = event["stream"]["state"].as_str().map(str::to_owned);
                self.command_source_active = self.stream_state.as_deref() == Some("active")
                    && event["worker_state"] == "running";
                if self.stream_state.as_deref() == Some("active") {
                    self.interaction
                        .source_active(&self.config.id, self.generation);
                } else if self.stream_state.as_deref() == Some("ended") {
                    self.interaction
                        .source_ended(&self.config.id, self.generation);
                    if self.pending_command.is_some() && !self.stopping {
                        return Err("Source ended before Command completion".into());
                    }
                }
                if event["worker_state"] == "stopping"
                    && let Some(timer) = &mut self.timer
                {
                    timer.stopping = true;
                }
                self.state("on", None);
                if event["worker_state"] == "failed" || !event["fatal_error"].is_null() {
                    return Err(format!("Worker failed: {event}"));
                }
            }
            "summary" => self.summary = Some(event),
            "error" => {
                return Err(format!("Worker fatal error: {event}"));
            }
            _ => {}
        }
        Ok(true)
    }

    fn record_sample(&mut self, mut event: Value) -> Result<Value, String> {
        if self.serial {
            return Err("Serial worker emitted numeric sample".into());
        }
        if self.stream_state.as_deref() != Some("active") {
            return Err("Sample outside active stream".into());
        }
        if self.scopes {
            crate::adapters::scopes::validate_background_sample(
                &event,
                &self.config.scopes_measurements,
            )?;
            event["captured"] = event["index"].clone();
            event["elapsed_s"] = event["elapsed_seconds"].clone();
        } else {
            crate::adapters::meters::validate_background_sample(&event)?;
        }
        let timestamp =
            chrono::DateTime::parse_from_rfc3339(event["timestamp_utc"].as_str().unwrap())
                .map_err(|e| e.to_string())?
                .timestamp_millis();
        if !self.scopes {
            let first = *self.first_sample_ms.get_or_insert(timestamp);
            event["elapsed_s"] = json!((timestamp - first) as f64 / 1000.0);
        }
        self.total += 1;
        {
            let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
            if self.config.live_monitor {
                let monitor = &mut data
                    .workers
                    .iter_mut()
                    .find(|w| w.id == self.config.id)
                    .unwrap()
                    .monitor;
                if monitor.len() == MONITOR_POINTS {
                    monitor.pop_front();
                }
                monitor.push_back(event.clone());
            }
            if let Some(index) = self.current {
                let dataset = &mut data.datasets[index];
                let m = &mut dataset.metadata;
                m.row_count += 1;
                if self.scopes {
                    for field in &m.fields {
                        let result = &event["values"][field];
                        let stats = m.field_stats.entry(field.clone()).or_default();
                        if result["valid"] == true {
                            let value = result["value"].as_f64().expect("validated Scopes Sample");
                            stats.valid += 1;
                            stats.min = Some(stats.min.map_or(value, |v| v.min(value)));
                            stats.max = Some(stats.max.map_or(value, |v| v.max(value)));
                            stats.avg = Some(
                                stats
                                    .avg
                                    .map_or(value, |avg| avg + (value - avg) / stats.valid as f64),
                            );
                        } else {
                            stats.invalid += 1;
                        }
                    }
                } else {
                    let value = event["value"].as_f64().unwrap();
                    m.min = Some(m.min.map_or(value, |v| v.min(value)));
                    m.max = Some(m.max.map_or(value, |v| v.max(value)));
                    m.avg = Some(
                        m.avg
                            .map_or(value, |avg| avg + (value - avg) / m.row_count as f64),
                    );
                }
                dataset.samples.push(event.clone());
            }
        }
        Ok(event)
    }

    fn validate_sample_sequence(&mut self, event: &Value) -> Result<(), String> {
        if self.serial {
            return Ok(());
        }
        if event["captured"].as_u64() != Some(self.total as u64) {
            return Err(
                "Background sample sequence gap or duplicate; received values retained".into(),
            );
        }
        if self
            .expected_readings
            .is_some_and(|count| self.total > count)
        {
            return Err("Background produced more samples than configured".into());
        }
        if let Some(timer) = &mut self.timer {
            timer.sample(Instant::now())?;
        }
        Ok(())
    }

    fn serial_rx(&mut self, mut event: Value) -> Result<Value, String> {
        if self.stream_state.as_deref() != Some("active") {
            return Err("Serial RX outside active stream".into());
        }
        let size = crate::adapters::serial::validate_rx(&event)?;
        let stamp = chrono::DateTime::parse_from_rfc3339(
            event["timestamp_utc"]
                .as_str()
                .ok_or("Serial RX timestamp missing")?,
        )
        .map_err(|e| e.to_string())?
        .timestamp_millis();
        let first = *self.first_sample_ms.get_or_insert(stamp);
        self.total += 1;
        event["captured"] = json!(self.total);
        event["elapsed_s"] = json!((stamp - first) as f64 / 1000.0);
        {
            let mut data = self.store.lock().unwrap_or_else(|e| e.into_inner());
            if self.config.live_monitor {
                let monitor = &mut data
                    .workers
                    .iter_mut()
                    .find(|w| w.id == self.config.id)
                    .expect("registered background")
                    .monitor;
                let mut view = event.clone();
                let hex = view["rx_hex"].as_str().expect("validated RX hex");
                if hex.len() > SERIAL_MONITOR_BYTES * 2 {
                    view["rx_hex"] = json!(&hex[hex.len() - SERIAL_MONITOR_BYTES * 2..]);
                    view["rx_bytes"] = json!(SERIAL_MONITOR_BYTES);
                }
                monitor.push_back(view);
                let mut monitored: usize = monitor
                    .iter()
                    .map(|s| s["rx_bytes"].as_u64().unwrap_or(0) as usize)
                    .sum();
                while monitor.len() > MONITOR_POINTS || monitored > SERIAL_MONITOR_BYTES {
                    if let Some(old) = monitor.pop_front() {
                        monitored = monitored
                            .saturating_sub(old["rx_bytes"].as_u64().unwrap_or(0) as usize);
                    } else {
                        break;
                    }
                }
            }
            if let Some(index) = self.current {
                let dataset = &mut data.datasets[index];
                dataset.metadata.row_count += 1;
                dataset.metadata.rx_bytes = dataset
                    .metadata
                    .rx_bytes
                    .checked_add(size)
                    .ok_or("Serial RX dataset byte count overflow")?;
                dataset.samples.push(event.clone());
            }
        }
        Ok(event)
    }

    fn write_capture_row(&mut self, event: &Value) -> Result<(), String> {
        let Some(writer) = &mut self.writer else {
            return Ok(());
        };
        let row = if self.serial {
            let format = self
                .csv
                .as_ref()
                .map_or(crate::serial_text::SerialDataFormat::Hex, |options| {
                    options.serial_format
                });
            serial_sample_row(event, format, &mut self.serial_decoder)?
        } else {
            sample_row(
                event,
                &self
                    .config
                    .scopes_measurements
                    .iter()
                    .map(|m| m.id.clone())
                    .collect::<Vec<_>>(),
                self.csv
                    .as_ref()
                    .map_or(ScopesExportMode::ValuesOnly, |o| o.scopes_format),
            )
        };
        writer.write_row(&row).map_err(|error| error.to_string())
    }

    fn stop(
        &mut self,
        session: WorkerSession,
        shutdown: Duration,
        stopping: bool,
        stopped: bool,
    ) -> Result<bool, String> {
        let mut shutdown_confirmed = false;
        let result = self.stop_inner(
            session,
            shutdown,
            stopping,
            stopped,
            &mut shutdown_confirmed,
        );
        if let Some(key) = &self.safety_key {
            let mut keys = quarantined_runtimes()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if result.is_ok() || shutdown_confirmed {
                keys.remove(key);
            } else {
                keys.insert(key.clone());
            }
        }
        if let Err(primary) = &result {
            self.interaction
                .worker_off(&self.config.id, self.generation, false);
            self.finish_recorded_failure(primary);
        }
        result
    }

    fn stop_inner(
        &mut self,
        session: WorkerSession,
        shutdown: Duration,
        stopping: bool,
        stopped: bool,
        shutdown_confirmed: &mut bool,
    ) -> Result<bool, String> {
        self.stopping = stopping;
        if let Some(timer) = &mut self.timer {
            timer.stopping = true;
        }
        let worker_run_id = session.ready().run_id().to_owned();
        let mut event_error = None;
        let result = session.shutdown_background_with_events(shutdown, |event| {
            if let Err(error) = self.event(event) {
                self.record_event_error(&error);
                event_error.get_or_insert(error);
            }
        });
        let (status, stop_accepted) = match result {
            Ok(evidence) => evidence,
            Err(error) => {
                let mut recorded = self.failure.details();
                let error = error.background_report(|event| {
                    let context = match event["event"].as_str() {
                        Some("status") => "Worker failed",
                        Some("error") => "Worker fatal error",
                        _ => return false,
                    };
                    let report = format!("{}: {context}: {event}", self.config.id);
                    // Consume one exact report per actual event occurrence.
                    // Another identical event in the stream remains visible.
                    if let Some(index) = recorded.iter().position(|detail| detail == &report) {
                        recorded.swap_remove(index);
                        true
                    } else {
                        false
                    }
                });
                self.failure
                    .record(RunStage::Shutdown, format!("{}: {error}", self.config.id));
                return Err(event_error.unwrap_or(error));
            }
        };
        // A complete process shutdown can still lack terminal stream evidence.
        // Preserve an earlier drain error and the independent terminal defect
        // without weakening the terminal checks or confirming shutdown.
        let terminal_error = |terminal: &str| {
            self.failure.record(
                RunStage::Shutdown,
                format!("{}: {terminal}", self.config.id),
            );
            event_error.clone().unwrap_or_else(|| terminal.to_owned())
        };
        if self.stream_state.as_deref() != Some("ended") {
            return Err(terminal_error("Background ended evidence missing"));
        }
        let summary = self
            .summary
            .as_ref()
            .ok_or_else(|| terminal_error("Background summary missing"))?;
        if (self.scopes || stopped) && summary["exit_code"].as_i64() != status.code().map(i64::from)
        {
            return Err(terminal_error(
                "Background summary exit code does not match the process",
            ));
        }
        let source_summary = if self.scopes {
            &summary["stream_summary"]
        } else {
            summary
        };
        if stopped && !stop_accepted && source_summary["stop_reason"] == "stop_requested" {
            return Err(terminal_error(
                "Background stopped without accepting this workflow's stop request",
            ));
        }
        // Command Trigger isolation protects against unconfirmed shutdown,
        // not against ordinary sample quality failures. Require the same
        // terminal protocol / EOF / actual process evidence first.
        if self.config.command_trigger
            && !self.serial
            && !self.scopes
            && summary["fatal_error"].is_null()
            && summary["exit_code"].as_i64() == status.code().map(i64::from)
            && matches!(status.code(), Some(0 | 3))
            && matches!(source_summary["stop_reason"].as_str(),
                Some("completed" | "max_samples_reached") |
                Some("stop_requested") if stop_accepted ||
                    source_summary["stop_reason"] != "stop_requested")
        {
            *shutdown_confirmed = true;
        }
        let incomplete = if self.serial {
            crate::adapters::serial::validate_stop_summary(summary, status.success()).map(|()| false)
        } else if self.scopes {
            scopes_completion(
                source_summary,
                self.total,
                self.expected_readings,
                status.success(),
                stopped && stop_accepted && self.failure.check().is_ok(),
            )
        } else if stopped && stop_accepted && self.failure.check().is_ok() {
            crate::adapters::meters::validate_stopped_background_summary(
                summary,
                self.total,
                status.code(),
                self.expected_readings,
                self.custom,
            )
        } else if !status.success() {
            Err(format!("Background Worker exit {status}"))
        } else {
            crate::adapters::meters::validate_background_summary(summary, self.total).and_then(|()| {
                if self.expected_readings.is_some_and(|count| count != self.total) {
                    return Err("Meters ended before the configured sample count; use Stop Workflow to retain partial data".into());
                }
                Ok(false)
            })
        }.map_err(|error| terminal_error(&error))?;
        if let Some(error) = event_error {
            return Err(error);
        }
        let quality = if self.serial {
            Some("unknown")
        } else if self.scopes {
            self.summary.as_ref().unwrap()["stream_summary"]["data_integrity"].as_str()
        } else {
            self.summary.as_ref().unwrap()["data_integrity"].as_str()
        }
        .unwrap_or("unknown");
        for dataset in &mut self
            .store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .datasets
        {
            if dataset.metadata.worker_run_id == worker_run_id
                && dataset.metadata.background_id == self.config.id
                && dataset.metadata.status != "failed"
                && !((self.scopes || incomplete) && dataset.metadata.status == "completed")
            {
                dataset.metadata.quality = quality.into();
            }
        }
        Ok(incomplete)
    }
    fn tick(&mut self, session: &WorkerSession, allow_trigger: bool) -> Result<bool, String> {
        if self.serial {
            self.retire_serial_jobs(true);
            if self.pending_command.is_some()
                && Instant::now() >= self.next_job_poll
                && !self.workflow_stop.is_requested()
                && self.failure.check().is_ok()
            {
                self.next_job_poll = Instant::now() + Duration::from_millis(100);
                if let Some(mut status) =
                    session.background_job_status(Duration::from_millis(100))?
                {
                    status["event"] = json!("status");
                    let apply = self.serial_job_event(&status)?;
                    if status["worker_state"] == "failed" || !status["fatal_error"].is_null() {
                        return Err(format!("Serial Worker failed: {status}"));
                    }
                    if !apply {
                        return Ok(false);
                    }
                }
            }
        }
        let Some(timer) = &mut self.timer else {
            return Ok(true);
        };
        if timer.stopping
            || self.workflow_stop.is_requested()
            || self.failure.check().is_err()
            || self.ended
            || self.stream_state.as_deref() == Some("ended")
            || self.summary.is_some()
        {
            return Ok(true);
        }
        let now = Instant::now();
        if self.stream_state.as_deref() != Some("active") {
            return if now >= timer.ready_deadline {
                Err("Software Background timed out waiting to become active".into())
            } else {
                Ok(true)
            };
        }
        if let Some((_, deadline)) = timer.pending {
            return if now >= deadline {
                Err("Software Background timed out waiting for the complete measurement".into())
            } else {
                Ok(true)
            };
        }
        if self.expected_readings == Some(self.total) {
            let deadline = timer
                .end_deadline
                .get_or_insert(now + timer.control_timeout);
            return if now >= *deadline {
                Err("Software Background timed out waiting for source completion".into())
            } else {
                Ok(true)
            };
        }
        if allow_trigger && now >= timer.next_at {
            crate::adapters::meters::trigger_background(session, timer.control_timeout)?;
            timer.pending = Some((timer.batch_size, Instant::now() + timer.batch_timeout));
        }
        Ok(true)
    }

    fn run(
        &mut self,
        session: WorkerSession,
        receiver: mpsc::Receiver<Command>,
        shutdown: Duration,
    ) {
        let mut session = Some(session);
        loop {
            match receiver.try_recv() {
                Ok(Command::Interaction(id, command, arguments, deadline, reply)) => {
                    let result =
                        self.dispatch_command(session.as_ref(), id, command, arguments, deadline);
                    let _ = reply.send(result);
                }
                Ok(Command::Action(action, capture, deadline, reply)) => {
                    let result = match action {
                        BackgroundAction::CaptureOn => self
                            .capture_on(session.as_ref().map(|s| s.ready().run_id()).unwrap_or("")),
                        BackgroundAction::CaptureOff => self.capture_off(),
                        BackgroundAction::WorkerOff => {
                            if capture && self.current.is_none() && !self.auto_closed {
                                Err("Capture already OFF; uncheck simultaneous Capture OFF".into())
                            } else if !capture && self.current.is_some() {
                                Err("Capture is ON; switch it OFF before Worker OFF".into())
                            } else {
                                if let Some(session) = session.take()
                                    && let Err(e) = self.stop(
                                        session,
                                        shutdown.min(
                                            deadline.saturating_duration_since(Instant::now()),
                                        ),
                                        false,
                                        false,
                                    )
                                {
                                    self.finish("failed", "incomplete");
                                    // No further commands can be serviced after this exit.
                                    drop(receiver);
                                    let _ = reply.send(Err(e));
                                    return;
                                }
                                self.auto_closed = false;
                                let quality = if self.serial {
                                    "unknown"
                                } else {
                                    "no_loss_detected"
                                };
                                self.finish("completed", quality);
                                self.interaction
                                    .worker_off(&self.config.id, self.generation, true);
                                self.state("off", None);
                                self.failure.check()
                            }
                        }
                        BackgroundAction::WorkerOn => Err("Worker already ON".into()),
                    };
                    let done = action == BackgroundAction::WorkerOff && result.is_ok();
                    let _ = reply.send(result);
                    if done {
                        return;
                    }
                }
                Ok(Command::Cleanup(stopping, stopped, reply)) => {
                    let result = session
                        .take()
                        .map(|s| self.stop(s, shutdown, stopping, stopped))
                        .unwrap_or(Ok(false));
                    if result.is_err() {
                        self.finish("failed", "incomplete");
                    } else {
                        let quality = if self.serial {
                            "unknown"
                        } else {
                            "no_loss_detected"
                        };
                        self.finish(
                            if result == Ok(true) {
                                "incomplete"
                            } else {
                                "completed"
                            },
                            quality,
                        );
                        self.state("off", None);
                    }
                    self.interaction
                        .worker_off(&self.config.id, self.generation, result.is_ok());
                    let _ = reply.send(result.map(|_| ()));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if let Some(session) = session.take() {
                        let _ = self.stop(session, shutdown, false, false);
                    }
                    self.finish("incomplete", "unknown");
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
            // Observe queued stop/end evidence before triggering, but yield after a
            // bounded batch so continuous status events cannot starve the timer.
            let mut idle = false;
            for _ in 0..64 {
                let Some(active) = &session else {
                    break;
                };
                match active.recv_background_event(Duration::from_millis(1)) {
                    Ok(event) => {
                        let result = self.event(event).and_then(|processed| {
                            if processed {
                                self.tick(active, false)
                            } else {
                                Ok(false)
                            }
                        });
                        if self.active_event_failed(result) {
                            if let Some(s) = session.take() {
                                let _ = self.stop(s, shutdown, false, false);
                            }
                            self.finish("failed", "incomplete");
                        }
                    }
                    Err(WorkerEventError::Timeout(_)) => {
                        idle = true;
                        break;
                    }
                    Err(WorkerEventError::Disconnected) => {
                        let result = self.stop(session.take().unwrap(), shutdown, false, false);
                        self.ended = true;
                        match result {
                            Ok(_) => {
                                self.auto_closed = self.current.is_some();
                                let quality = if self.serial {
                                    "unknown"
                                } else {
                                    "no_loss_detected"
                                };
                                self.finish("completed", quality);
                                self.state("pending-release", None);
                            }
                            Err(_) => self.finish("failed", "incomplete"),
                        }
                    }
                    Err(error) => {
                        self.fail(&error.to_string());
                        if let Some(s) = session.take() {
                            let _ = self.stop(s, shutdown, false, false);
                        }
                        self.finish("failed", "incomplete");
                    }
                }
            }
            if let Some(active) = &session {
                let result = self.tick(active, true);
                if self.active_event_failed(result) {
                    if let Some(s) = session.take() {
                        let _ = self.stop(s, shutdown, false, false);
                    }
                    self.finish("failed", "incomplete");
                }
            }
            if idle || session.is_none() {
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    #[test]
    fn reported_serial_ack_conflict_does_not_become_a_new_active_or_draining_error() {
        use crate::common_job::{JobObservation, JobTracker};
        let config = BackgroundConfig {
            id: "bg".into(),
            tool_instance_id: ToolInstanceId::new("serial").unwrap(),
            command_trigger: false,
            live_monitor: false,
            limit_count: None,
            timer_interval_ms: None,
            scopes_measurements: Vec::new(),
            scopes_interval_seconds: None,
        };
        let store = SharedBackgroundStore::default();
        store.lock().unwrap().workers.push(BackgroundStatus {
            id: config.id.clone(),
            state: "on".into(),
            stream_state: Some("active".into()),
            live_monitor: false,
            error: None,
            monitor: VecDeque::new(),
        });
        let interaction = crate::interaction::InteractionCore::new(2).unwrap();
        let generation = interaction.worker_on(&config.id).unwrap();
        let mut tracker = JobTracker::new("run").unwrap();
        tracker.require_matching_job_evidence();
        tracker.register("interaction-1", "send").unwrap();
        let terminal = json!({"event":"job_finished","schema_version":3,
            "run_id":"run","timestamp_utc":"2026-10-23T10:00:00Z",
            "worker_job_id":"early","job_id":"interaction-1","command":"send",
            "state":"succeeded","ok":true,"result":{"tx_hex":"01","tx_bytes":1},"error":null});
        assert_eq!(tracker.event(&terminal).unwrap(), JobObservation::Confirmed);
        let jobs = Arc::new(Mutex::new(tracker));
        let failure = RunFailure::default();
        let mut dispatcher = Dispatcher {
            event_errors: Vec::new(),
            report_buffer_overflow: false,
            stopping: false,
            interaction,
            generation,
            pending_command: None,
            command_source_active: true,
            safety_key: None,
            runtime_key: String::new(),
            jobs: Some(jobs.clone()),
            next_job_poll: Instant::now(),
            config,
            expected_readings: None,
            custom: false,
            scopes: false,
            serial: true,
            timer: None,
            workflow_stop: crate::run::WorkflowStop::default(),
            store: store.clone(),
            failure: failure.clone(),
            csv: None,
            current: None,
            writer: None,
            serial_decoder: Default::default(),
            auto_closed: false,
            stream_state: Some("active".into()),
            total: 0,
            summary: None,
            ended: false,
            first_sample_ms: None,
        };
        let valid = json!({"event":"status","schema_version":3,"run_id":"run",
            "timestamp_utc":"2026-10-23T10:00:00Z","worker_state":"running",
            "stream":{"state":"active"},"active_job":null,"last_job":null,"fatal_error":null});
        assert!(dispatcher.event(valid.clone()).unwrap());
        assert_eq!(
            jobs.lock()
                .unwrap()
                .accepted("interaction-1", "send", "late")
                .unwrap(),
            JobObservation::Conflict
        );
        // The original ACK handler owns this failure record. Advance
        // events in exact order, independently of subprocess scheduling.
        let original = "bg: Dispatch Outcome Unknown: Serial Async Job ACK identity conflict";
        failure.record_additional(original);
        dispatcher.capture_on("run").unwrap();
        let received = dispatcher.event(valid.clone());
        assert!(matches!(received, Ok(false)));
        assert!(
            dispatcher.active_event_failed(received),
            "active path still initiates cleanup"
        );
        assert_eq!(failure.details(), [original]);
        assert_eq!(store.lock().unwrap().workers[0].state, "failed");
        assert_eq!(store.lock().unwrap().datasets[0].metadata.status, "failed");
        assert!(!dispatcher.event(valid.clone()).unwrap());
        assert!(!dispatcher.event(terminal.clone()).unwrap());
        assert_eq!(failure.details(), [original]);
        let mut new_conflict = valid;
        new_conflict["last_job"] = terminal;
        new_conflict["last_job"]["worker_job_id"] = json!("different");
        assert!(
            dispatcher.event(new_conflict).is_err(),
            "a new conflicting snapshot must not be treated as sticky"
        );
        let tracked = jobs.lock().unwrap();
        assert!(tracked.has_conflicts());
        assert_eq!(
            tracked.job("interaction-1").unwrap().worker_job_id(),
            Some("early")
        );
    }

    #[test]
    fn scopes_completion_requires_explicit_count_reason_and_accepted_stop() {
        for (expected, reason, stop, quality, outcome) in [
            (
                Some(2),
                "count_reached",
                false,
                "no_loss_detected",
                Some(false),
            ),
            (
                Some(2),
                "stop_requested",
                true,
                "no_loss_detected",
                Some(false),
            ),
            (
                Some(30000),
                "stop_requested",
                true,
                "incomplete",
                Some(true),
            ),
            (None, "stop_requested", true, "no_loss_detected", Some(true)),
            (Some(30000), "stop_requested", false, "incomplete", None),
            (Some(30000), "count_reached", true, "incomplete", None),
            (Some(1), "stop_requested", true, "incomplete", None),
            (None, "error", true, "incomplete", None),
        ] {
            let mut summary = json!({"completed_cycles":2, "expected_cycles":expected,
                "stop_reason":reason, "data_integrity":quality});
            assert_eq!(
                scopes_completion(&summary, 2, expected, true, stop).ok(),
                outcome
            );
            assert!(scopes_completion(&summary, 2, expected, false, stop).is_err());
            summary.as_object_mut().unwrap().remove("expected_cycles");
            assert!(scopes_completion(&summary, 2, expected, true, stop).is_err());
        }
    }
    #[test]
    fn visa_resource_guard_uses_same_known_identity_for_equivalent_addresses() {
        for (left, right, other) in [
            (
                "USB0::0x1234::0x5678::PROBE40::INSTR",
                "usb00::4660::22136::PROBE40::0::instr",
                "USB0::0x1234::0x5678::PROBE41::INSTR",
            ),
            (
                "TCPIP::Probe40.invalid::INSTR",
                "TCPIP0::probe40.invalid::inst0::INSTR",
                "TCPIP0::probe40.invalid::inst1::INSTR",
            ),
        ] {
            let make = |resource: &str| WorkerLaunchSpec::new("fake", ["--resource", resource]);
            let sim = |resource: &str| {
                WorkerLaunchSpec::new("fake", ["--resource", resource, "--simulate"])
            };
            assert_ne!(
                runtime_safety_key(&sim(left)),
                runtime_safety_key(&sim(right))
            );
            let key = runtime_safety_key(&make(left));
            assert_eq!(key, runtime_safety_key(&make(right)));
            quarantined_runtimes().lock().unwrap().insert(key.clone());
            for equivalent in [
                right.to_owned(),
                format!(" {right}"),
                format!("{right} "),
                format!(" {right} "),
            ] {
                assert!(check_runtime_reuse(&make(&equivalent)).is_err());
                assert_eq!(
                    runtime_safety_key(&sim(&equivalent)),
                    format!("resource:{equivalent:?}")
                );
            }
            assert!(check_runtime_reuse(&make(other)).is_ok());
            for distinct in [
                "USB0::0x1234::0x5678::PROBE40::1::INSTR",
                "TCPIP0::probe40.invalid::5025::SOCKET",
            ] {
                assert!(check_runtime_reuse(&make(distinct)).is_ok());
            }
            quarantined_runtimes().lock().unwrap().remove(&key);
            assert!(check_runtime_reuse(&make(right)).is_ok());
        }
    }
    #[test]
    fn serial_resource_guard_uses_same_endpoint_for_fg_and_bg() {
        use crate::{
            run::ExecutionMode,
            serial_setup::{SerialSetup, SerialTransport},
        };
        let setup = SerialSetup::default();
        let fg = crate::adapters::serial::foreground_worker_launch_spec(
            Path::new("one/serial-tool"),
            ExecutionMode::Live,
            Some("com42"),
            &setup,
        )
        .unwrap();
        let bg = crate::adapters::serial::background_worker_launch_spec(
            Path::new("two/serial-tool"),
            ExecutionMode::Live,
            Some("COM42"),
            &setup,
        )
        .unwrap();
        assert_eq!(runtime_safety_key(&fg), runtime_safety_key(&bg));
        let tcp = SerialSetup {
            transport: SerialTransport::Tcp,
            ..setup.clone()
        };
        for (left, right) in [
            ("Device.Local:5025", "device.local:05025"),
            ("[2001:0db8:0:0::1]:5025", "[2001:db8::1]:5025"),
        ] {
            let fg = crate::adapters::serial::foreground_worker_launch_spec(
                Path::new("one/serial-tool"),
                ExecutionMode::Live,
                Some(left),
                &tcp,
            )
            .unwrap();
            let bg = crate::adapters::serial::background_worker_launch_spec(
                Path::new("two/serial-tool"),
                ExecutionMode::Live,
                Some(right),
                &tcp,
            )
            .unwrap();
            assert_eq!(runtime_safety_key(&fg), runtime_safety_key(&bg));
            let key = runtime_safety_key(&bg);
            quarantined_runtimes().lock().unwrap().insert(key.clone());
            assert!(
                check_runtime_reuse(&fg)
                    .unwrap_err()
                    .contains("reuse blocked")
            );
            quarantined_runtimes().lock().unwrap().remove(&key);
        }
        let sim = crate::adapters::serial::background_worker_launch_spec(
            Path::new("one/serial-tool"),
            ExecutionMode::Simulate,
            None,
            &setup,
        )
        .unwrap();
        assert_ne!(runtime_safety_key(&sim), runtime_safety_key(&fg));
    }
    use crate::{
        run::{ExecutionMode, RunOptions, run_workflow_streaming_controlled},
        template::Template,
        workflow::WorkflowRunEvent,
    };
    use serde_json::json;
    use std::{
        io::{self, Write},
        sync::atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn chart_queries_bound_data_preserve_extrema_and_validate_sources() {
        let count = CHART_RAW_LIMIT + 1;
        let store = SharedBackgroundStore::default();
        store.lock().unwrap().datasets.push(Dataset {
            metadata: DatasetMetadata {
                id: "capture".into(),
                background_id: "background-1".into(),
                worker_run_id: "worker".into(),
                started_ms: 0,
                finished_ms: None,
                status: "recording".into(),
                quality: "unknown".into(),
                row_count: count,
                tool_kind: "meters".into(),
                rx_bytes: 0,
                fields: Vec::new(),
                field_stats: BTreeMap::new(),
                min: None,
                max: None,
                avg: None,
                csv_path: None,
                csv_rows: 0,
                csv_file: None,
                error: None,
            },
            samples: (0..count)
                .map(|i| {
                    json!({"timestamp_utc":"2026-10-28T00:00:00.125Z",
                "captured": i + 10, "elapsed_s": i as f64 * 0.003,
                "value": if i == 17 { 100.0 } else if i == 19 { -100.0 } else { 1.0 }, "unit":"V"})
                })
                .collect(),
        });
        let mut query = BackgroundChartQuery {
            field: "value".into(),
            x_axis: BackgroundXAxis::Elapsed,
            chart_type: BackgroundChartType::Line,
            range: None,
            point_budget: 50,
            raw: false,
        };
        for chart_type in [
            BackgroundChartType::Line,
            BackgroundChartType::Area,
            BackgroundChartType::Scatter,
            BackgroundChartType::Column,
            BackgroundChartType::Bar,
        ] {
            query.chart_type = chart_type;
            let result = query_chart(&store, "background-1", "capture", &query).unwrap();
            assert!(result.returned_count <= 50 && result.sampled);
            assert_eq!(result.visible_count, count);
            assert_eq!(result.points[0].sample_index, 10);
            assert_eq!(
                result.points.last().unwrap().sample_index,
                (count + 9) as u64
            );
            if matches!(
                chart_type,
                BackgroundChartType::Line | BackgroundChartType::Area
            ) {
                assert!(result.points.iter().any(|point| point.value == 100.0));
                assert!(result.points.iter().any(|point| point.value == -100.0));
            }
        }
        query.chart_type = BackgroundChartType::Line;
        query.raw = true;
        let result = query_chart(&store, "background-1", "capture", &query).unwrap();
        assert!(result.raw_limit_exceeded && !result.sampled && result.points.is_empty());
        query.range = Some(ChartRange {
            min: 0.003,
            max: 0.06,
        });
        let result = query_chart(&store, "background-1", "capture", &query).unwrap();
        assert_eq!(result.returned_count, 20);
        assert_eq!(result.points[0].x, 0.003);
        assert!(!result.sampled && !result.raw_limit_exceeded);
        query.x_axis = BackgroundXAxis::Index;
        query.range = Some(ChartRange {
            min: 11.0,
            max: 12.0,
        });
        let result = query_chart(&store, "background-1", "capture", &query).unwrap();
        assert_eq!(
            result.points.iter().map(|p| p.x).collect::<Vec<_>>(),
            [11.0, 12.0]
        );
        query.x_axis = BackgroundXAxis::Timestamp;
        query.raw = false;
        query.range = None;
        let result = query_chart(&store, "background-1", "capture", &query).unwrap();
        assert_eq!(result.points[0].x, 1_793_145_600_125.0);
        assert!(query_chart(&store, "other", "capture", &query).is_err());
        assert!(query_chart(&store, "background-1", "missing", &query).is_err());
        query.point_budget = CHART_POINTS + 1;
        assert!(query_chart(&store, "background-1", "capture", &query).is_err());
        assert_eq!(store.lock().unwrap().datasets[0].samples.len(), count);
    }

    struct FailingFile {
        file: File,
        armed: Arc<AtomicBool>,
        flush_failure: bool,
    }
    impl Write for FailingFile {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.armed.load(Ordering::Relaxed) && !self.flush_failure {
                return Err(io::Error::other("injected CSV write failure"));
            }
            self.file.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            if self.armed.load(Ordering::Relaxed) && self.flush_failure {
                return Err(io::Error::other("injected CSV flush failure"));
            }
            self.file.flush()
        }
    }

    #[test]
    fn csv_write_and_final_flush_failures_keep_samples_and_fail_the_workflow() {
        use crate::interaction::{BufferMode, BufferReadMode, InteractionCore};

        for flush_failure in [false, true] {
            let folder = std::env::temp_dir().join(format!(
                "orchestrator-bg-csv-fault-{}-{flush_failure}",
                std::process::id()
            ));
            let config = BackgroundConfig {
                command_trigger: false,
                id: "background-1".into(),
                tool_instance_id: ToolInstanceId::new("meter").unwrap(),
                live_monitor: false,
                limit_count: Some(10),
                timer_interval_ms: None,
                scopes_measurements: Vec::new(),
                scopes_interval_seconds: None,
            };
            let store = SharedBackgroundStore::default();
            let failure = RunFailure::default();
            store.lock().unwrap().workers.push(BackgroundStatus {
                id: config.id.clone(),
                state: "on".into(),
                stream_state: Some("active".into()),
                live_monitor: false,
                error: None,
                monitor: VecDeque::new(),
            });
            let interaction = InteractionCore::with_buffer(4096, Some(BufferMode::Fifo)).unwrap();
            let source = config.id.clone();
            let generation = interaction.worker_on(&source).unwrap();
            let mut dispatcher = Dispatcher {
                event_errors: Vec::new(),
                report_buffer_overflow: false,
                stopping: false,
                interaction: interaction.clone(),
                generation,
                pending_command: None,
                command_source_active: false,
                safety_key: None,
                runtime_key: String::new(),
                jobs: None,
                next_job_poll: Instant::now(),
                config,
                expected_readings: Some(10),
                custom: true,
                scopes: false,
                serial: false,
                timer: None,
                workflow_stop: crate::run::WorkflowStop::default(),
                store: store.clone(),
                failure: failure.clone(),
                csv: Some(BackgroundCsvOptions {
                    output_folder: folder.clone(),
                    background_id: None,
                    scopes_format: ScopesExportMode::ValuesOnly,
                    serial_format: Default::default(),
                }),
                current: None,
                writer: None,
                serial_decoder: Default::default(),
                auto_closed: false,
                stream_state: Some("active".into()),
                total: 0,
                summary: None,
                ended: false,
                first_sample_ms: None,
            };
            dispatcher.capture_on("worker").unwrap();
            let path = store.lock().unwrap().metadata()[0]
                .csv_path
                .clone()
                .unwrap();
            dispatcher.writer = None;
            let armed = Arc::new(AtomicBool::new(false));
            dispatcher.writer = Some(
                ResultRowsCsvWriter::new(
                    Box::new(FailingFile {
                        file: File::create(&path).unwrap(),
                        armed: armed.clone(),
                        flush_failure,
                    }) as CsvDestination,
                    SAMPLE_COLUMNS.map(str::to_owned).to_vec(),
                )
                .unwrap(),
            );
            let sample = |captured| {
                json!({"event":"sample", "captured":captured, "value":captured as f64, "unit":"V",
                "status":"ok", "timestamp_utc":"2026-10-27T00:00:00Z",
                "trigger_metadata":{"note":"數據"}})
            };
            dispatcher.event(sample(1)).unwrap();
            let partial = fs::read_to_string(&path).unwrap();
            assert_eq!(
                csv::Reader::from_reader(partial.as_bytes())
                    .records()
                    .count(),
                1
            );
            let template = Template::from_json_str(&json!({"name":"CSV failure", "tool_instances":[],
                "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[{"type":"for","id":"loop","variable":"i","range":{"start":"0","stop":"2","step":"1"},
                    "steps":[{"type":"output","id":"out","name":"value","page":"Results","value":{"source":"literal","value":1}}]},
                    {"type":"wait","id":"after-loop","duration_ms":0}]}}).to_string()).unwrap();
            let next = interaction.next(&source).unwrap();
            let mut latest_on_failure = None;
            let mut committed = Vec::new();
            let mut completed = Vec::new();
            let mut graceful_stop_called = false;
            let result = run_workflow_streaming_controlled(
                &template,
                ExecutionMode::Simulate,
                &HashMap::new(),
                Duration::from_secs(1),
                Duration::from_secs(1),
                Duration::from_secs(1),
                None,
                RunOptions {
                    failure: failure.clone(),
                    ..Default::default()
                },
                |event| {
                    if let WorkflowRunEvent::StepCompleted(step) = &event {
                        completed.push(step.step_id().as_str().to_owned());
                    }
                    if let WorkflowRunEvent::ResultRowCommitted(row) = event {
                        committed.push(row);
                        armed.store(true, Ordering::Relaxed);
                        if flush_failure {
                            assert!(
                                dispatcher
                                    .capture_off()
                                    .unwrap_err()
                                    .contains("CSV final flush")
                            );
                        } else {
                            let error = dispatcher.event(sample(2)).unwrap_err();
                            assert!(error.contains("injected CSV write failure"));
                            latest_on_failure = Some(interaction.latest(&source));
                            dispatcher.fail(&error);
                            // Shutdown can deliver more data before the foreground reads Next.
                            dispatcher.event(sample(3)).unwrap();
                            dispatcher.finish("failed", "incomplete");
                        }
                    }
                },
                |_| {
                    graceful_stop_called = true;
                    false
                },
            );
            assert!(result.unwrap_err().to_string().contains(if flush_failure {
                "CSV final flush"
            } else {
                "CSV:"
            }));
            assert_eq!(committed.len(), 1);
            assert_eq!(completed.iter().filter(|id| *id == "out").count(), 1);
            assert!(!completed.iter().any(|id| id == "after-loop"));
            assert!(!graceful_stop_called);
            if !flush_failure {
                assert_eq!(latest_on_failure, Some(Ok(sample(2))));
                assert_eq!(next.poll().unwrap(), Some(sample(2)));
                assert_eq!(interaction.latest(&source).unwrap(), sample(3));
                let batch = interaction
                    .buffer_data(&source, BufferReadMode::Peek, None)
                    .unwrap();
                let expected = [sample(1), sample(2), sample(3)];
                let bytes: usize = expected
                    .iter()
                    .map(|event| serde_json::to_vec(event).unwrap().len())
                    .sum();
                assert_eq!(batch["data"], json!(expected));
                assert_eq!(batch["status"]["buffered_bytes"], bytes);
                assert_eq!(batch["status"]["dropped_count"], 0);
                assert_eq!(failure.details().len(), 1);
            }
            let data = store.lock().unwrap();
            let metadata = &data.metadata()[0];
            assert_eq!(metadata.status, "failed");
            assert!(metadata.finished_ms.is_some());
            assert!(metadata.error.is_some());
            assert_eq!(
                data.rows(&metadata.id, 0, 10).unwrap().len(),
                if flush_failure { 1 } else { 3 }
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), partial);
            drop(data);
            drop(dispatcher);
            fs::remove_dir_all(folder).unwrap();
        }
    }
}
