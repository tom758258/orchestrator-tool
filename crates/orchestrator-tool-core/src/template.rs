use std::{collections::BTreeMap, error::Error, fmt, fs, io, path::Path};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{
    meters_setup::{MetersSetup, MetersSetupError},
    powers_setup::{PowersSetup, PowersSetupError},
    scopes_setup::{ScopesSetup, ScopesSetupError},
    serial_setup::SerialSetup,
    tool::{InvalidToolId, ToolId},
    tool_instance::{EmptySetup, ToolInstance, ToolInstanceId, ToolSetup},
    workflow::{
        ActionId, Expression, ExpressionOperand, ExpressionOperator, InputValue, InvalidActionId,
        InvalidStepId, InvalidVariableId, MessageField, MessageFieldKind, MessageTarget,
        NumericRange, Step, StepId, StepKind, StepOutputReference, VariableId, Workflow,
        WorkflowError,
    },
};

const MAX_SAVED_CHARTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OutputViews {
    charts: Vec<SavedChart>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum SavedChartType {
    Line,
    Scatter,
    Column,
    Area,
    Bar,
    Combo,
    Histogram,
    Boxplot,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ScatterDisplay {
    Markers,
    Lines,
    LinesMarkers,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum LegendPosition {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ImageBackground {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum MarkerShape {
    Circle,
    Square,
    Diamond,
    Triangle,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ComboSeriesKind {
    Line,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum ComboAxis {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum HistogramMode {
    Auto,
    Count,
    Width,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AxisSettings {
    title: String,
    min: Option<f64>,
    max: Option<f64>,
    interval: Option<f64>,
    show_labels: bool,
    show_ticks: bool,
    show_major_grid: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScatterSettings {
    display: ScatterDisplay,
    marker_size: f64,
    line_width: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineSeriesSettings {
    markers: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkerStyleSettings {
    shape: MarkerShape,
    size: f64,
    fill_color: Option<String>,
    border_color: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ComboSeriesSettings {
    kind: ComboSeriesKind,
    axis: ComboAxis,
    markers: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ZoomSettings {
    enabled: bool,
    show_slider: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HistogramSettings {
    mode: HistogramMode,
    value: Option<f64>,
    show_normal_curve: bool,
    mean: Option<f64>,
    std_dev: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedChart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<crate::background::BackgroundChartSource>,
    title: String,
    outputs: Vec<String>,
    #[serde(rename = "type")]
    chart_type: SavedChartType,
    scatter_x_output: Option<String>,
    scatter: ScatterSettings,
    line: SavedLineSettings,
    marker_styles: BTreeMap<String, MarkerStyleSettings>,
    series_colors: BTreeMap<String, String>,
    show_legend: bool,
    legend_position: LegendPosition,
    image_background: ImageBackground,
    show_all_raw_data: bool,
    zoom: ZoomSettings,
    x_axis: AxisSettings,
    y_axis: AxisSettings,
    combo: SavedComboSettings,
    histogram: HistogramSettings,
    box_plot: SavedBoxPlotSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedLineSettings {
    series: BTreeMap<String, LineSeriesSettings>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedComboSettings {
    series: BTreeMap<String, ComboSeriesSettings>,
    right_axis: AxisSettings,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedBoxPlotSettings {
    show_outliers: bool,
}

/// A persisted workflow template.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    backgrounds: Vec<crate::background::BackgroundConfig>,
    name: String,
    tool_instances: Vec<ToolInstance>,
    workflow: Workflow,
    output_views: Option<OutputViews>,
}

/// One known channel conflict in a parsed Simulation draft.
#[derive(Debug, Serialize)]
pub struct WavegenChannelConflict {
    pub instance_id: String,
    pub model_id: &'static str,
    pub model_name: &'static str,
    pub step_id: Option<String>,
    pub action: String,
    pub field: &'static str,
    pub value: Value,
}

impl fmt::Display for WavegenChannelConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let requested = match (self.field, &self.value) {
            ("source_channel", _) => "Sync source CH2",
            (_, value) if value == "all" => "All channels",
            _ => "CH2",
        };
        write!(
            f,
            "Wavegen instance {} uses {}, which supports CH1 only. ",
            self.instance_id, self.model_name
        )?;
        if let Some(id) = &self.step_id {
            write!(f, "Step {id} ({}) requests {requested}. ", self.action)?;
        } else {
            write!(f, "Output Setup requests {requested}. ")?;
        }
        write!(f, "Select CH1 or choose a dual-channel model.")
    }
}

impl Template {
    /// Creates a template.
    pub fn new(
        name: String,
        tool_instances: Vec<ToolInstance>,
        workflow: Workflow,
    ) -> Result<Self, TemplateError> {
        Self::new_with_backgrounds(name, tool_instances, workflow, Vec::new())
    }

    pub fn new_with_backgrounds(
        name: String,
        mut tool_instances: Vec<ToolInstance>,
        workflow: Workflow,
        backgrounds: Vec<crate::background::BackgroundConfig>,
    ) -> Result<Self, TemplateError> {
        let mut ids = std::collections::HashSet::new();
        for instance in &mut tool_instances {
            instance.display_name = instance
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned);
            let model = crate::simulation_model::resolve(
                instance.tool.as_str(),
                instance.simulation_model_id.as_deref(),
            )
            .map_err(TemplateError::Instance)?;
            instance.simulation_model_id = model.map(|m| m.id.to_owned());
            if !ids.insert(&instance.id) {
                return Err(TemplateError::Instance(format!(
                    "duplicate tool instance ID {}",
                    instance.id
                )));
            }
            match &instance.setup {
                ToolSetup::Meters(setup) if instance.tool == ToolId::meters() => {
                    setup
                        .validate()
                        .map_err(|source| TemplateError::MetersSetup {
                            instance: instance.id.clone(),
                            source,
                        })?
                }
                ToolSetup::Powers(setup) if instance.tool == ToolId::powers() => {
                    setup
                        .validate()
                        .map_err(|source| TemplateError::PowersSetup {
                            instance: instance.id.clone(),
                            source,
                        })?
                }
                ToolSetup::Scopes(setup) if instance.tool == ToolId::scopes() => {
                    setup
                        .validate()
                        .map_err(|source| TemplateError::ScopesSetup {
                            instance: instance.id.clone(),
                            source,
                        })?
                }
                ToolSetup::Serial(setup) if instance.tool == ToolId::serial() => {
                    setup.validate().map_err(|error| {
                        TemplateError::Instance(format!("{} Serial setup: {error}", instance.id))
                    })?;
                }
                ToolSetup::Wavegen(setup) if instance.tool == ToolId::wavegen() => {
                    setup.validate().map_err(|err| {
                        TemplateError::Instance(format!("{} Wavegen setup: {err}", instance.id))
                    })?;
                }
                ToolSetup::ElectronicLoad(setup) if instance.tool == ToolId::electronicload() => {
                    setup.validate().map_err(|error| {
                        TemplateError::Instance(format!(
                            "{} Electronic Load setup: {error}",
                            instance.id
                        ))
                    })?;
                }
                ToolSetup::Empty(_)
                    if !matches!(
                        instance.tool.as_str(),
                        "meters" | "powers" | "scopes" | "serial" | "electronicload" | "wavegen"
                    ) => {}
                _ => {
                    return Err(TemplateError::Instance(format!(
                        "invalid setup for {} ({})",
                        instance.id, instance.tool
                    )));
                }
            }
        }
        visit_steps(workflow.steps(), &mut |step| {
            if let StepKind::ToolAction { target, .. } = step.kind()
                && !ids.contains(target)
            {
                return Err(TemplateError::Instance(format!(
                    "unknown tool instance target {target}"
                )));
            }
            Ok(())
        })?;
        fn validate_scopes_files(
            steps: &[Step],
            instances: &[ToolInstance],
        ) -> Result<(), TemplateError> {
            visit_steps(steps, &mut |step| {
                match step.kind() {
                    StepKind::ToolAction {
                        target,
                        action,
                        arguments,
                        bindings,
                    } if matches!(action.as_str(), "capture" | "screenshot")
                        && instances.iter().any(|instance| {
                            &instance.id == target && instance.tool == ToolId::scopes()
                        }) =>
                    {
                        for key in ["csv", "meta", "plot", "output", "query_hardcopy"] {
                            if arguments.get(key).is_some() || bindings.contains_key(key) {
                                return Err(TemplateError::Instance(format!(
                                    "Scopes step {}: {key} is managed by Scopes File Output and cannot be saved in a Template",
                                    step.id()
                                )));
                            }
                        }
                    }
                    _ => {}
                }
                Ok(())
            })
        }
        validate_scopes_files(workflow.steps(), &tool_instances)?;
        validate_tool_action_parameters(workflow.steps(), &tool_instances)?;
        validate_output_views(&workflow, None, &backgrounds)?;
        let template = Self {
            backgrounds,
            name,
            tool_instances,
            workflow,
            output_views: None,
        };
        template.validate_backgrounds()?;
        crate::interaction::validate_template(&template).map_err(TemplateError::Instance)?;
        Ok(template)
    }

    /// Returns the template name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the logical tool instances.
    pub fn tool_instances(&self) -> &[ToolInstance] {
        &self.tool_instances
    }

    pub fn backgrounds(&self) -> &[crate::background::BackgroundConfig] {
        &self.backgrounds
    }

    pub fn is_background_instance(&self, id: &ToolInstanceId) -> bool {
        self.backgrounds.iter().any(|b| &b.tool_instance_id == id)
    }

    /// Returns referenced instances in first-use order.
    pub fn referenced_tool_instances(&self) -> Vec<&ToolInstance> {
        let mut instances = Vec::new();
        let _: Result<(), std::convert::Infallible> =
            visit_steps(self.workflow.steps(), &mut |step| {
                if let StepKind::ToolAction { target, .. } = step.kind() {
                    let instance = self
                        .tool_instances
                        .iter()
                        .find(|i| &i.id == target)
                        .expect("template targets are validated");
                    if !instances.contains(&instance) {
                        instances.push(instance);
                    }
                }
                Ok(())
            });
        for background in &self.backgrounds {
            let instance = self
                .tool_instances
                .iter()
                .find(|i| i.id == background.tool_instance_id)
                .expect("validated background instance");
            if !instances.contains(&instance) {
                instances.push(instance);
            }
        }
        instances
    }

    /// Explicit Simulation-only check of known Wavegen channel limits.
    /// Parsing, saving and Live validation intentionally remain independent.
    pub fn wavegen_simulation_channel_conflict(&self) -> Option<WavegenChannelConflict> {
        use crate::adapters::wavegen::{channel_conflict, channels};
        let check =
            |instance: &ToolInstance, step_id: Option<String>, action: &str, args: &Value| {
                let model = instance.simulation_model()?;
                let count = channels(model.id).expect("validated Wavegen simulation model");
                let field = channel_conflict(count, args)?;
                Some(WavegenChannelConflict {
                    instance_id: instance.id.to_string(),
                    model_id: model.id,
                    model_name: model.name,
                    step_id,
                    action: action.to_owned(),
                    field,
                    value: args[field].clone(),
                })
            };
        for instance in self.referenced_tool_instances() {
            if let ToolSetup::Wavegen(setup) = &instance.setup {
                for args in setup.channels() {
                    if let Some(conflict) = check(instance, None, "set-output", args) {
                        return Some(conflict);
                    }
                }
            }
        }
        visit_steps(self.workflow.steps(), &mut |step| {
            if let StepKind::ToolAction {
                target,
                action,
                arguments,
                ..
            } = step.kind()
            {
                let instance = self
                    .tool_instances
                    .iter()
                    .find(|i| &i.id == target)
                    .expect("template targets are validated");
                if instance.tool == ToolId::wavegen()
                    && let Some(conflict) = check(
                        instance,
                        Some(step.id().to_string()),
                        action.as_str(),
                        arguments,
                    )
                {
                    return Err(Box::new(conflict));
                }
            }
            Ok(())
        })
        .err()
        .map(|conflict| *conflict)
    }

    /// Returns the workflow.
    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    /// Serializes the template to pretty JSON.
    pub fn to_json_string(&self) -> Result<String, TemplateError> {
        let wire = TemplateWire::from_template(self).map_err(TemplateError::Json)?;
        serde_json::to_string_pretty(&wire).map_err(TemplateError::Json)
    }

    /// Deserializes a template from JSON text.
    pub fn from_json_str(json: &str) -> Result<Self, TemplateError> {
        let wire: TemplateWire = serde_json::from_str(json).map_err(TemplateError::Json)?;
        let workflow = workflow_from_wire(wire.workflow)?;
        let instances = instances_from_wire(wire.tool_instances)?;
        let output_views = wire.output_views;
        validate_output_views(&workflow, output_views.as_ref(), &wire.backgrounds)?;
        let mut template =
            Self::new_with_backgrounds(wire.name, instances, workflow, wire.backgrounds)?;
        if let Some(views) = &output_views {
            for (index, chart) in views.charts.iter().enumerate() {
                if let Some(source) = &chart.source {
                    let serial = template
                        .backgrounds
                        .iter()
                        .find(|background| background.id == source.background_id)
                        .and_then(|background| {
                            template
                                .tool_instances
                                .iter()
                                .find(|instance| instance.id == background.tool_instance_id)
                        })
                        .is_some_and(|instance| instance.tool == ToolId::serial());
                    if serial {
                        return Err(TemplateError::OutputViews(format!(
                            "chart {} cannot use Serial RX as a numeric source",
                            index + 1
                        )));
                    }
                }
            }
        }
        template.output_views = output_views;
        Ok(template)
    }

    fn validate_backgrounds(&self) -> Result<(), TemplateError> {
        let invalid = |message: String| TemplateError::Instance(message);
        let mut ids = std::collections::HashSet::new();
        let mut owners = std::collections::HashSet::new();
        for background in &self.backgrounds {
            StepId::new(&background.id).map_err(|e| invalid(e.to_string()))?;
            if !ids.insert(&background.id) || !owners.insert(&background.tool_instance_id) {
                return Err(invalid(
                    "Duplicate Background ID or Tool Instance ownership".into(),
                ));
            }
            let instance = self
                .tool_instances
                .iter()
                .find(|i| i.id == background.tool_instance_id)
                .ok_or_else(|| invalid("Unknown Background Tool Instance".into()))?;
            let meters_setup = instance.meters_setup();
            let scopes_setup = instance.scopes_setup();
            let serial_setup = instance.serial_setup();
            if meters_setup.is_none() && scopes_setup.is_none() && serial_setup.is_none() {
                return Err(invalid(
                    "Background requires Meters, Scopes or Serial".into(),
                ));
            }
            if serial_setup.is_some() {
                if background.limit_count.is_some()
                    || background.timer_interval_ms.is_some()
                    || !background.scopes_measurements.is_empty()
                    || background.scopes_interval_seconds.is_some()
                {
                    return Err(invalid("Serial Background is native infinite RX; count, timer and Scopes fields are not allowed".into()));
                }
                continue;
            }
            if background
                .limit_count
                .is_some_and(|count| !(1..=1_000_000).contains(&count))
            {
                return Err(invalid(
                    "Background count must be 1..=1,000,000 or null for infinite acquisition"
                        .into(),
                ));
            }
            if let Some(setup) = meters_setup {
                if !background.scopes_measurements.is_empty()
                    || background.scopes_interval_seconds.is_some()
                {
                    return Err(invalid(
                        "Scopes fields are not valid for Meters Background".into(),
                    ));
                }
                if setup.trigger_mode.uses_software_trigger() && !background.command_trigger {
                    if background
                        .timer_interval_ms
                        .is_none_or(|interval| interval == 0)
                        || background.timer_interval_ms.is_some_and(|interval| {
                            std::time::Instant::now()
                                .checked_add(std::time::Duration::from_millis(interval))
                                .is_none()
                        })
                    {
                        return Err(invalid(
                            "Software Background requires a positive, representable Timer Interval"
                                .into(),
                        ));
                    }
                } else if background.timer_interval_ms.is_some() {
                    return Err(invalid(
                        "Timer Interval applies only to Software Background modes".into(),
                    ));
                }
                if setup.trigger_mode.is_custom() {
                    if background.limit_count.is_none() && !setup.allow_buffer_overflow_risk {
                        return Err(invalid(
                        "Infinite Custom requires explicit Allow Buffer Overflow Risk confirmation"
                            .into(),
                    ));
                    }
                    if let Some(count) = background.limit_count {
                        count.checked_mul(setup.sample_count).ok_or_else(|| {
                            invalid("Background expected reading count overflow".into())
                        })?;
                    }
                }
            } else {
                if background.timer_interval_ms.is_some() {
                    return Err(invalid(
                        "Meters Timer cannot be used by Scopes Background".into(),
                    ));
                }
                if background.scopes_measurements.is_empty() {
                    return Err(invalid(
                        "Scopes Background needs at least one Measurement".into(),
                    ));
                }
                let interval = background.scopes_interval_seconds.unwrap_or(1.0);
                if !interval.is_finite() || interval < 0.0 || interval > 86400.0 {
                    return Err(invalid("Scopes measurement interval must be finite, nonnegative, and at most 86400 seconds".into()));
                }
                let mut names = std::collections::HashSet::new();
                let mut columns: std::collections::HashMap<String, String> =
                    ["timestamp_utc", "elapsed_s", "captured"]
                        .into_iter()
                        .map(|name| (name.to_owned(), format!("fixed column {name}")))
                        .collect();
                for measurement in &background.scopes_measurements {
                    if measurement.id.is_empty()
                        || !measurement
                            .id
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                        || measurement.id == "value"
                        || !names.insert(&measurement.id)
                        || measurement.channel == 0
                        || measurement.item.trim().is_empty()
                        || measurement.reference_channel == Some(0)
                        || measurement.time_s.is_some_and(|v| !v.is_finite())
                        || measurement.level.is_some_and(|v| !v.is_finite())
                    {
                        return Err(invalid(
                            "Invalid Scopes Background Measurement configuration".into(),
                        ));
                    }
                    for column in crate::background::sample_columns(
                        std::slice::from_ref(&measurement.id),
                        crate::background::ScopesExportMode::ValuesQuality,
                    )
                    .into_iter()
                    .skip(3)
                    {
                        if let Some(previous) = columns
                            .insert(column.clone(), format!("Measurement {}", measurement.id))
                        {
                            return Err(invalid(format!(
                                "Scopes Background {}: Measurement {} conflicts with output column {column} from {previous}",
                                background.id, measurement.id
                            )));
                        }
                    }
                }
            }
        }
        fn check(
            steps: &[Step],
            ids: &std::collections::HashSet<&String>,
            owners: &std::collections::HashSet<&ToolInstanceId>,
            instances: &[ToolInstance],
        ) -> Result<(), String> {
            visit_steps(steps, &mut |step| {
                match step.kind() {
                    StepKind::Background {
                        background_id,
                        action,
                        capture,
                    } => {
                        if !ids.contains(background_id) {
                            return Err(format!("Unknown Background ID {background_id}"));
                        }
                        if *capture
                            && matches!(
                                action,
                                crate::background::BackgroundAction::CaptureOn
                                    | crate::background::BackgroundAction::CaptureOff
                            )
                        {
                            return Err(
                                "Capture combination is only valid for Worker ON/OFF".into()
                            );
                        }
                    }
                    StepKind::ToolAction { target, .. } if owners.contains(target) => {
                        return Err(format!(
                            "{target} cannot be used by both Foreground and Background"
                        ));
                    }
                    StepKind::ToolAction { target, action, .. }
                        if action.as_str() == "measure"
                            && instances
                                .iter()
                                .find(|i| &i.id == target)
                                .and_then(|i| i.meters_setup())
                                .is_some_and(|s| {
                                    s.trigger_mode
                                        != crate::meters_setup::MetersTriggerMode::Software
                                }) =>
                    {
                        return Err(format!(
                            "{target}: Foreground Meters requires Single; use Background for other modes"
                        ));
                    }
                    _ => {}
                }
                Ok(())
            })
        }
        check(self.workflow.steps(), &ids, &owners, &self.tool_instances).map_err(invalid)
    }

    /// Saves the template to a file as pretty JSON.
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<(), TemplateError> {
        let path = path.as_ref();
        let json = self.to_json_string()?;
        fs::write(path, json).map_err(|source| TemplateError::Io {
            path: path.to_path_buf(),
            source,
        })
    }

    /// Loads a template from a file.
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self, TemplateError> {
        let path = path.as_ref();
        let contents = fs::read_to_string(path).map_err(|source| TemplateError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_json_str(&contents)
    }
}

/// Visits every step in depth-first document order, stopping at the first error.
pub(crate) fn visit_steps<E>(
    steps: &[Step],
    visit: &mut impl FnMut(&Step) -> Result<(), E>,
) -> Result<(), E> {
    for step in steps {
        visit(step)?;
        match step.kind() {
            StepKind::For { body, .. } | StepKind::While { body, .. } => visit_steps(body, visit)?,
            StepKind::If {
                then_steps,
                else_steps,
                ..
            } => {
                visit_steps(then_steps, visit)?;
                visit_steps(else_steps, visit)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_tool_action_parameters(
    steps: &[Step],
    instances: &[ToolInstance],
) -> Result<(), TemplateError> {
    fn numeric_source(input: &InputValue, allow_result_and_time: bool) -> Result<(), &'static str> {
        match input {
            InputValue::Literal(value) if value.is_number() => Ok(()),
            InputValue::Literal(_) => Err("literal must be numeric"),
            InputValue::Variable(_) => Ok(()),
            InputValue::StepOutput(_) | InputValue::ElapsedTime if allow_result_and_time => Ok(()),
            InputValue::Timestamp if allow_result_and_time => {
                Err("Timestamp is not a numeric source")
            }
            InputValue::Expression(expression) => {
                if expression.operator().is_comparison() {
                    return Err("Calculation requires an arithmetic operator");
                }
                for operand in std::iter::once(expression.left()).chain(expression.right_operand())
                {
                    match operand {
                        ExpressionOperand::Literal(value) if value.is_number() => {}
                        ExpressionOperand::Variable(_) => {}
                        ExpressionOperand::StepOutput(_) if allow_result_and_time => {}
                        ExpressionOperand::Literal(_) if allow_result_and_time => {
                            return Err("Calculation literal must be numeric");
                        }
                        _ => {
                            return Err(
                                "Calculation operand must be a numeric literal or Variable",
                            );
                        }
                    }
                }
                Ok(())
            }
            _ => Err("source must be numeric literal, Variable, or Calculation"),
        }
    }

    for step in steps {
        match step.kind() {
            StepKind::For { body, .. } | StepKind::While { body, .. } => {
                validate_tool_action_parameters(body, instances)?;
            }
            StepKind::If {
                then_steps,
                else_steps,
                ..
            } => {
                validate_tool_action_parameters(then_steps, instances)?;
                validate_tool_action_parameters(else_steps, instances)?;
            }
            StepKind::ToolAction {
                target,
                action,
                arguments,
                bindings,
            } => {
                let tool = &instances
                    .iter()
                    .find(|instance| &instance.id == target)
                    .expect("template targets are validated")
                    .tool;
                let error = |parameter: &str, reason: &str| {
                    TemplateError::Instance(format!(
                        "Step {} ({tool}/{action}) parameter {parameter}: {reason}",
                        step.id()
                    ))
                };
                if *tool == ToolId::powers() && action.as_str() == "set-voltage" {
                    return Err(error("action", "obsolete Powers action; use set-output"));
                }
                if *tool == ToolId::wavegen() {
                    crate::adapters::wavegen::validate_action(
                        action.as_str(),
                        arguments,
                        bindings.keys().map(String::as_str),
                    )
                    .map_err(|reason| error("arguments", &reason))?;
                    for (key, input) in bindings {
                        if key == "frequencies_hz" {
                            if !matches!(input, InputValue::Variable(_) | InputValue::StepOutput(_))
                            {
                                return Err(error(
                                    key,
                                    "requires an array Variable or Step Output",
                                ));
                            }
                        } else {
                            numeric_source(input, true).map_err(|e| error(key, e))?;
                        }
                    }
                }
                if *tool == ToolId::electronicload() {
                    crate::adapters::electronicload::validate_action(
                        action.as_str(),
                        arguments,
                        bindings.keys().map(String::as_str),
                    )
                    .map_err(|reason| error("arguments", &reason))?;
                    if action.as_str() == "set-load" {
                        for (parameter, input) in bindings {
                            numeric_source(input, true).map_err(|e| error(parameter, e))?;
                        }
                    }
                }
                if *tool == ToolId::serial() {
                    crate::adapters::serial::validate_action(action.as_str(), arguments, bindings)
                        .map_err(|reason| error("arguments", &reason))?;
                }
                let numeric_parameters: &[&str] = if *tool == ToolId::scopes() {
                    match action.as_str() {
                        "channel-scale" => &["volts_per_division"],
                        "channel-offset" => &["volts"],
                        "timebase-scale" => &["seconds_per_division"],
                        "timebase-position" => &["seconds"],
                        "trigger-edge" => &["level"],
                        _ => &[],
                    }
                } else if *tool == ToolId::powers() {
                    match action.as_str() {
                        "set-output" => &["voltage", "current"],
                        _ => &[],
                    }
                } else {
                    &[]
                };
                for &parameter in numeric_parameters {
                    if let Some(input) = bindings.get(parameter) {
                        numeric_source(input, false).map_err(|e| error(parameter, e))?;
                    } else if let Some(value) = arguments.get(parameter)
                        && !value.is_number()
                    {
                        return Err(error(parameter, "fixed value must be numeric"));
                    } else if arguments.get(parameter).is_none() && action.as_str() != "set-output"
                    {
                        return Err(error(
                            parameter,
                            "required setpoint is missing from arguments and bindings",
                        ));
                    }
                }
                if *tool == ToolId::powers()
                    && action.as_str() == "set-output"
                    && !numeric_parameters.iter().any(|parameter| {
                        arguments.get(*parameter).is_some() || bindings.contains_key(*parameter)
                    })
                {
                    return Err(error(
                        "voltage or current",
                        "at least one setpoint is required; both are missing from arguments and bindings",
                    ));
                }
                if *tool == ToolId::powers() && action.as_str() == "measure" {
                    if !bindings.is_empty() {
                        return Err(error("bindings", "Power Measure does not accept bindings"));
                    }
                    let fields = arguments
                        .as_object()
                        .ok_or_else(|| error("arguments", "must be an object"))?;
                    if fields.keys().any(|key| key != "channel") {
                        return Err(error("arguments", "Power Measure accepts only channel"));
                    }
                    if !fields
                        .get("channel")
                        .and_then(Value::as_u64)
                        .is_some_and(|channel| channel > 0 && channel <= u32::MAX as u64)
                    {
                        return Err(error("channel", "must be a positive integer"));
                    }
                }
                if *tool == ToolId::scopes() {
                    if action.as_str() == "single-wait" {
                        if !bindings.is_empty() {
                            return Err(error(
                                "bindings",
                                "Single Wait parameters must be fixed; bindings are not supported",
                            ));
                        }
                        crate::adapters::scopes::validate_single_wait_arguments(arguments)
                            .map_err(|reason| error("arguments", &reason))?;
                    }
                    if action.as_str() == "autoscale" {
                        if !bindings.is_empty() {
                            return Err(error(
                                "bindings",
                                "AutoScale parameters must be fixed; bindings are not supported",
                            ));
                        }
                        let fields = arguments
                            .as_object()
                            .ok_or_else(|| error("arguments", "must be an object"))?;
                        for key in fields.keys() {
                            if !matches!(
                                key.as_str(),
                                "source_channel" | "acquire_mode" | "channels"
                            ) {
                                return Err(error(key, "unsupported AutoScale parameter"));
                            }
                        }
                        if let Some(sources) = fields.get("source_channel") {
                            let sources = sources
                                .as_array()
                                .filter(|values| !values.is_empty())
                                .ok_or_else(|| {
                                    error("source_channel", "must be a nonempty array of channels")
                                })?;
                            let mut seen = std::collections::HashSet::new();
                            for source in sources {
                                let channel = source
                                    .as_u64()
                                    .filter(|value| *value > 0 && *value <= u32::MAX as u64)
                                    .ok_or_else(|| {
                                        error(
                                            "source_channel",
                                            "channels must be positive integers",
                                        )
                                    })?;
                                if !seen.insert(channel) {
                                    return Err(error("source_channel", "duplicate channel"));
                                }
                            }
                        }
                        for (name, allowed) in [
                            ("acquire_mode", &["normal", "current"][..]),
                            ("channels", &["all", "displayed"][..]),
                        ] {
                            if let Some(value) = fields.get(name)
                                && !value.as_str().is_some_and(|text| allowed.contains(&text))
                            {
                                return Err(error(name, "unsupported AutoScale option"));
                            }
                        }
                    }
                    let choice = match action.as_str() {
                        "measure" => Some(("item", false)),
                        "trigger-edge" => Some(("slope", false)),
                        "capture" => Some(("points", true)),
                        _ => None,
                    };
                    if let Some((parameter, integer)) = choice {
                        if bindings.contains_key(parameter) {
                            return Err(error(
                                parameter,
                                "requires a fixed value; binding is not allowed",
                            ));
                        }
                        let value = arguments.get(parameter);
                        let valid = if integer {
                            value
                                .and_then(Value::as_u64)
                                .is_some_and(|number| number > 0)
                        } else {
                            value
                                .and_then(Value::as_str)
                                .is_some_and(|text| !text.trim().is_empty())
                        };
                        if !valid {
                            return Err(error(
                                parameter,
                                if integer {
                                    "fixed value must be a positive integer"
                                } else {
                                    "fixed value must be a nonempty string"
                                },
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn validate_output_views(
    workflow: &Workflow,
    output_views: Option<&OutputViews>,
    backgrounds: &[crate::background::BackgroundConfig],
) -> Result<(), TemplateError> {
    let chart_count = output_views.map_or(0, |views| views.charts.len());
    if chart_count > MAX_SAVED_CHARTS {
        return Err(TemplateError::OutputViews(format!(
            "at most {MAX_SAVED_CHARTS} charts can be saved with a template; Live Monitor is separate"
        )));
    }
    let Some(output_views) = output_views else {
        return Ok(());
    };

    fn validate_axis(label: &str, axis: &AxisSettings) -> Result<(), TemplateError> {
        if let (Some(min), Some(max)) = (axis.min, axis.max)
            && min >= max
        {
            return Err(TemplateError::OutputViews(format!(
                "{label} minimum must be less than maximum"
            )));
        }
        if axis.interval.is_some_and(|interval| interval <= 0.0) {
            return Err(TemplateError::OutputViews(format!(
                "{label} major unit must be greater than zero"
            )));
        }
        Ok(())
    }

    let mut chart_ids = std::collections::HashSet::new();
    for (index, chart) in output_views.charts.iter().enumerate() {
        let number = index + 1;
        if let Some(id) = &chart.id
            && (id.len() > 128 || StepId::new(id).is_err() || !chart_ids.insert(id))
        {
            return Err(TemplateError::OutputViews(format!(
                "chart {number} has an invalid or duplicate persistent ID {id:?}"
            )));
        }
        if let Some(source) = &chart.source {
            let background = backgrounds
                .iter()
                .find(|background| background.id == source.background_id)
                .ok_or_else(|| {
                    TemplateError::OutputViews(format!(
                        "chart {number} references unknown Background {:?}",
                        source.background_id
                    ))
                })?;
            let valid_field = if background.scopes_measurements.is_empty() {
                source.field == "value"
            } else {
                background
                    .scopes_measurements
                    .iter()
                    .any(|m| m.id == source.field)
            };
            if !valid_field
                || chart.outputs != ["value"]
                || chart.page.is_some()
                || chart.scatter_x_output.is_some()
            {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} Background source requires value only, without Page or Scatter X Output"
                )));
            }
            if !matches!(
                chart.chart_type,
                SavedChartType::Line
                    | SavedChartType::Scatter
                    | SavedChartType::Column
                    | SavedChartType::Area
                    | SavedChartType::Bar
            ) {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} Background supports Line, XY Scatter, Column, Area and Bar only"
                )));
            }
        } else {
            let page = workflow
                .output_pages()
                .iter()
                .find(|page| Some(page.name()) == chart.page.as_deref())
                .ok_or_else(|| {
                    TemplateError::OutputViews(format!(
                        "chart {number} references unknown Output Page {:?}",
                        chart.page
                    ))
                })?;

            if chart.outputs.is_empty() {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} requires at least one Output"
                )));
            }
            for output in &chart.outputs {
                if page
                    .headers()
                    .iter()
                    .zip(page.time_formats())
                    .any(|(name, format)| {
                        name == output
                            && matches!(
                                format,
                                Some(crate::output_time::OutputTimeFormat::Timestamp { .. })
                            )
                    })
                {
                    return Err(TemplateError::OutputViews(format!(
                        "chart {number} Timestamp Output {output:?} may only be used as Scatter X"
                    )));
                }
                if !page.headers().contains(output) {
                    return Err(TemplateError::OutputViews(format!(
                        "chart {number} references unknown Output {output:?} on Page {:?}",
                        chart.page
                    )));
                }
            }
            if chart.chart_type == SavedChartType::Scatter
                && let Some(output) = &chart.scatter_x_output
                && !page.headers().contains(output)
            {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} references unknown scatter X Output {output:?} on Page {:?}",
                    chart.page
                )));
            }
        }

        match chart.chart_type {
            SavedChartType::Histogram if chart.outputs.len() != 1 => {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} Histogram requires exactly one Output"
                )));
            }
            SavedChartType::Combo if chart.outputs.len() < 2 => {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} Combo requires at least two Outputs"
                )));
            }
            _ => {}
        }

        if chart.scatter.marker_size <= 0.0 {
            return Err(TemplateError::OutputViews(format!(
                "chart {number} marker size must be greater than zero"
            )));
        }
        if chart.scatter.line_width <= 0.0 {
            return Err(TemplateError::OutputViews(format!(
                "chart {number} line width must be greater than zero"
            )));
        }
        if chart.marker_styles.values().any(|style| style.size <= 0.0) {
            return Err(TemplateError::OutputViews(format!(
                "chart {number} marker style size must be greater than zero"
            )));
        }

        validate_axis(&format!("chart {number} X Axis"), &chart.x_axis)?;
        validate_axis(&format!("chart {number} Y Axis"), &chart.y_axis)?;
        validate_axis(
            &format!("chart {number} Right Y Axis"),
            &chart.combo.right_axis,
        )?;

        if chart.chart_type == SavedChartType::Histogram {
            match chart.histogram.mode {
                HistogramMode::Auto => {}
                HistogramMode::Count => {
                    let value = chart.histogram.value.ok_or_else(|| {
                        TemplateError::OutputViews(format!(
                            "chart {number} Histogram bin count is required"
                        ))
                    })?;
                    if value.fract() != 0.0 || !(1.0..=200.0).contains(&value) {
                        return Err(TemplateError::OutputViews(format!(
                            "chart {number} Histogram bin count must be an integer from 1 to 200"
                        )));
                    }
                }
                HistogramMode::Width => {
                    if !chart.histogram.value.is_some_and(|value| value > 0.0) {
                        return Err(TemplateError::OutputViews(format!(
                            "chart {number} Histogram bin width must be greater than zero"
                        )));
                    }
                }
            }
            if chart.histogram.std_dev.is_some_and(|value| value <= 0.0) {
                return Err(TemplateError::OutputViews(format!(
                    "chart {number} normal-curve standard deviation must be greater than zero"
                )));
            }
        }
    }
    Ok(())
}

// Decode only Setup for automatic capability checks; workflow validation belongs
// to explicit Validate/Run and the normal Template loader.
pub(crate) fn preflight_setup(json: &str) -> Result<Template, TemplateError> {
    #[derive(Deserialize)]
    struct SetupWire {
        tool_instances: Vec<ToolInstanceWire>,
    }
    let wire: SetupWire = serde_json::from_str(json).map_err(TemplateError::Json)?;
    Template::new(
        "Live Preflight".to_owned(),
        instances_from_wire(wire.tool_instances)?,
        Workflow::new(Vec::new()).map_err(TemplateError::Workflow)?,
    )
}

fn instances_from_wire(
    instances: Vec<ToolInstanceWire>,
) -> Result<Vec<ToolInstance>, TemplateError> {
    instances
        .into_iter()
        .map(|instance| {
            let tool =
                ToolId::new(&instance.tool).map_err(|source| TemplateError::InvalidToolId {
                    value: instance.tool,
                    source,
                })?;
            let invalid_setup =
                || TemplateError::Instance(format!("invalid setup for {} ({tool})", instance.id));
            let setup = if tool == ToolId::meters() {
                ToolSetup::Meters(
                    serde_json::from_value::<MetersSetup>(instance.setup)
                        .map_err(|_| invalid_setup())?,
                )
            } else if tool == ToolId::powers() {
                ToolSetup::Powers(
                    serde_json::from_value::<PowersSetup>(instance.setup)
                        .map_err(|_| invalid_setup())?,
                )
            } else if tool == ToolId::scopes() {
                ToolSetup::Scopes(
                    serde_json::from_value::<ScopesSetup>(instance.setup)
                        .map_err(|_| invalid_setup())?,
                )
            } else if tool == ToolId::wavegen() {
                ToolSetup::Wavegen(
                    serde_json::from_value(instance.setup).map_err(|_| invalid_setup())?,
                )
            } else if tool == ToolId::electronicload() {
                ToolSetup::ElectronicLoad(
                    serde_json::from_value(instance.setup).map_err(|_| invalid_setup())?,
                )
            } else if tool == ToolId::serial() {
                ToolSetup::Serial(
                    serde_json::from_value::<SerialSetup>(instance.setup)
                        .map_err(|_| invalid_setup())?,
                )
            } else {
                ToolSetup::Empty(
                    serde_json::from_value::<EmptySetup>(instance.setup)
                        .map_err(|_| invalid_setup())?,
                )
            };
            Ok(ToolInstance {
                display_name: instance.display_name,
                simulation_model_id: instance.simulation_model_id,
                id: instance.id,
                tool,
                setup,
            })
        })
        .collect::<Result<Vec<_>, TemplateError>>()
}

#[derive(Debug)]
pub enum TemplateError {
    Instance(String),
    MetersSetup {
        instance: ToolInstanceId,
        source: MetersSetupError,
    },
    ScopesSetup {
        instance: ToolInstanceId,
        source: ScopesSetupError,
    },
    PowersSetup {
        instance: ToolInstanceId,
        source: PowersSetupError,
    },
    InvalidVariableId {
        value: String,
        source: InvalidVariableId,
    },
    Io {
        path: std::path::PathBuf,
        source: io::Error,
    },
    Json(serde_json::Error),
    OutputViews(String),
    InvalidStepId {
        value: String,
        source: InvalidStepId,
    },
    InvalidActionId {
        value: String,
        source: InvalidActionId,
    },
    InvalidToolId {
        value: String,
        source: InvalidToolId,
    },
    Workflow(WorkflowError),
}

impl fmt::Display for TemplateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Instance(message) => formatter.write_str(message),
            Self::InvalidVariableId { value, source } => {
                write!(formatter, "invalid variable ID {value:?}: {source}")
            }
            Self::Io { path, source } => {
                write!(
                    formatter,
                    "template I/O error for {}: {source}",
                    path.display()
                )
            }
            Self::Json(source) => write!(formatter, "template JSON error: {source}"),
            Self::OutputViews(message) => {
                write!(formatter, "template output views error: {message}")
            }
            Self::InvalidStepId { value, source } => {
                write!(formatter, "invalid step ID {value:?}: {source}")
            }
            Self::InvalidActionId { value, source } => {
                write!(formatter, "invalid action ID {value:?}: {source}")
            }
            Self::InvalidToolId { value, source } => {
                write!(formatter, "invalid tool ID {value:?}: {source}")
            }
            Self::MetersSetup { instance, source } => {
                write!(formatter, "{instance} Meters setup error: {source}")
            }
            Self::ScopesSetup { instance, source } => {
                write!(formatter, "{instance} Scopes setup error: {source}")
            }
            Self::PowersSetup { instance, source } => {
                write!(formatter, "{instance} Powers setup error: {source}")
            }
            Self::Workflow(source) => write!(formatter, "template workflow error: {source}"),
        }
    }
}

impl Error for TemplateError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidVariableId { source, .. } => Some(source),
            Self::Io { source, .. } => Some(source),
            Self::Json(source) => Some(source),
            Self::Instance(_) | Self::OutputViews(_) => None,
            Self::InvalidStepId { source, .. } => Some(source),
            Self::InvalidActionId { source, .. } => Some(source),
            Self::InvalidToolId { source, .. } => Some(source),
            Self::MetersSetup { source, .. } => Some(source),
            Self::PowersSetup { source, .. } => Some(source),
            Self::ScopesSetup { source, .. } => Some(source),
            Self::Workflow(source) => Some(source),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateWire {
    name: String,
    tool_instances: Vec<ToolInstanceWire>,
    workflow: WorkflowWire,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    backgrounds: Vec<crate::background::BackgroundConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_views: Option<OutputViews>,
}

impl TemplateWire {
    fn from_template(template: &Template) -> Result<Self, serde_json::Error> {
        Ok(Self {
            backgrounds: template.backgrounds.clone(),
            name: template.name.clone(),
            tool_instances: template
                .tool_instances
                .iter()
                .map(|instance| {
                    Ok(ToolInstanceWire {
                        id: instance.id.clone(),
                        display_name: instance.display_name.clone(),
                        simulation_model_id: instance.simulation_model_id.clone(),
                        tool: instance.tool.as_str().to_owned(),
                        setup: serde_json::to_value(&instance.setup)?,
                    })
                })
                .collect::<Result<_, serde_json::Error>>()?,
            workflow: WorkflowWire::from_workflow(template.workflow()),
            output_views: template.output_views.clone(),
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToolInstanceWire {
    id: ToolInstanceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    tool: String,
    setup: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    simulation_model_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowWire {
    interaction: crate::interaction::InteractionSettings,
    steps: Vec<StepWire>,
}

impl WorkflowWire {
    fn from_workflow(workflow: &Workflow) -> Self {
        Self {
            interaction: workflow.interaction().clone(),
            steps: workflow.steps().iter().map(StepWire::from_step).collect(),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum StepWire {
    BgInteraction {
        id: String,
        background_id: String,
        operation: crate::interaction::InteractionOperation,
        timeout_ms: Option<u64>,
    },
    Background {
        id: String,
        background_id: String,
        action: crate::background::BackgroundAction,
        #[serde(default)]
        capture: bool,
    },
    While {
        id: String,
        left: ExpressionOperandWire,
        operator: ExpressionOperator,
        right: ExpressionOperandWire,
        max_iterations: RequiredNullableUsize,
        steps: Vec<StepWire>,
    },
    If {
        id: String,
        left: ExpressionOperandWire,
        operator: ExpressionOperator,
        right: ExpressionOperandWire,
        then_steps: Vec<StepWire>,
        else_steps: Vec<StepWire>,
    },
    Assert {
        id: String,
        left: ExpressionOperandWire,
        operator: ExpressionOperator,
        right: ExpressionOperandWire,
        message: String,
    },
    SetVariable {
        id: String,
        variable: String,
        value: InputValueWire,
    },
    StringProcess {
        id: String,
        operation: crate::data_processing::StringOperation,
        arguments: BTreeMap<String, ExpressionOperandWire>,
    },
    ByteProcess {
        id: String,
        operation: crate::data_processing::ByteOperation,
        arguments: BTreeMap<String, ExpressionOperandWire>,
    },
    ArrayProcess {
        id: String,
        operation: crate::data_processing::ArrayOperation,
        arguments: BTreeMap<String, ExpressionOperandWire>,
    },
    Output {
        id: String,
        name: String,
        page: String,
        value: InputValueWire,
        #[serde(skip_serializing_if = "Option::is_none")]
        time_format: Option<crate::output_time::OutputTimeFormat>,
    },
    Wait {
        id: String,
        duration_ms: u64,
    },
    ToolAction {
        id: String,
        target: ToolInstanceId,
        action: String,
        arguments: Value,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        bindings: BTreeMap<String, InputValueWire>,
    },
    For {
        id: String,
        variable: String,
        range: NumericRangeWire,
        steps: Vec<StepWire>,
    },
    ShowMessage {
        id: String,
        target: MessageTarget,
        fields: Vec<MessageFieldWire>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum MessageFieldWire {
    Text {
        text: String,
        #[serde(default)]
        newline: bool,
    },
    Output {
        step_id: String,
        #[serde(default)]
        pointer: String,
        #[serde(default)]
        newline: bool,
    },
}

impl MessageFieldWire {
    fn from_field(field: &MessageField) -> Self {
        match field.kind() {
            MessageFieldKind::Text(text) => Self::Text {
                text: text.clone(),
                newline: field.newline(),
            },
            MessageFieldKind::Output(reference) => Self::Output {
                step_id: reference.step_id().as_str().to_owned(),
                pointer: reference.pointer().to_owned(),
                newline: field.newline(),
            },
        }
    }
}

#[derive(Serialize)]
#[serde(transparent)]
struct RequiredNullableUsize(Option<usize>);

impl<'de> Deserialize<'de> for RequiredNullableUsize {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let limit = serde_json::from_value(value).map_err(serde::de::Error::custom)?;
        Ok(Self(limit))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NumericRangeWire {
    start: String,
    stop: String,
    step: String,
}

impl StepWire {
    fn from_step(step: &Step) -> Self {
        match step.kind() {
            StepKind::Interaction {
                background_id,
                operation,
                timeout_ms,
            } => Self::BgInteraction {
                id: step.id().as_str().into(),
                background_id: background_id.clone(),
                operation: operation.clone(),
                timeout_ms: *timeout_ms,
            },
            StepKind::Background {
                background_id,
                action,
                capture,
            } => Self::Background {
                id: step.id().as_str().into(),
                background_id: background_id.clone(),
                action: *action,
                capture: *capture,
            },
            StepKind::While {
                condition,
                max_iterations,
                body,
            } => Self::While {
                id: step.id().as_str().to_owned(),
                left: ExpressionOperandWire::from_operand(condition.left()),
                operator: condition.operator(),
                right: ExpressionOperandWire::from_operand(condition.right()),
                max_iterations: RequiredNullableUsize(*max_iterations),
                steps: body.iter().map(StepWire::from_step).collect(),
            },
            StepKind::If {
                condition,
                then_steps,
                else_steps,
            } => Self::If {
                id: step.id().as_str().to_owned(),
                left: ExpressionOperandWire::from_operand(condition.left()),
                operator: condition.operator(),
                right: ExpressionOperandWire::from_operand(condition.right()),
                then_steps: then_steps.iter().map(StepWire::from_step).collect(),
                else_steps: else_steps.iter().map(StepWire::from_step).collect(),
            },
            StepKind::Assert { condition, message } => Self::Assert {
                id: step.id().as_str().to_owned(),
                left: ExpressionOperandWire::from_operand(condition.left()),
                operator: condition.operator(),
                right: ExpressionOperandWire::from_operand(condition.right()),
                message: message.clone(),
            },
            StepKind::SetVariable { variable, value } => Self::SetVariable {
                id: step.id().as_str().to_owned(),
                variable: variable.as_str().to_owned(),
                value: InputValueWire::from_input(value),
            },
            StepKind::StringProcess {
                operation,
                arguments,
            } => Self::StringProcess {
                id: step.id().as_str().to_owned(),
                operation: *operation,
                arguments: arguments
                    .iter()
                    .map(|(key, value)| (key.clone(), ExpressionOperandWire::from_operand(value)))
                    .collect(),
            },
            StepKind::ByteProcess {
                operation,
                arguments,
            } => Self::ByteProcess {
                id: step.id().as_str().to_owned(),
                operation: *operation,
                arguments: arguments
                    .iter()
                    .map(|(key, value)| (key.clone(), ExpressionOperandWire::from_operand(value)))
                    .collect(),
            },
            StepKind::ArrayProcess {
                operation,
                arguments,
            } => Self::ArrayProcess {
                id: step.id().as_str().to_owned(),
                operation: *operation,
                arguments: arguments
                    .iter()
                    .map(|(key, value)| (key.clone(), ExpressionOperandWire::from_operand(value)))
                    .collect(),
            },
            StepKind::Output { name, value } => Self::Output {
                name: name.clone(),
                page: step.output_page().to_owned(),
                time_format: step.output_time_format(),
                id: step.id().as_str().to_owned(),
                value: InputValueWire::from_input(value),
            },
            StepKind::Wait { duration_ms } => Self::Wait {
                id: step.id().as_str().to_owned(),
                duration_ms: *duration_ms,
            },
            StepKind::ToolAction {
                target,
                action,
                arguments,
                bindings,
            } => Self::ToolAction {
                id: step.id().as_str().to_owned(),
                target: target.clone(),
                action: action.as_str().to_owned(),
                arguments: arguments.clone(),
                bindings: bindings
                    .iter()
                    .map(|(key, input)| (key.clone(), InputValueWire::from_input(input)))
                    .collect(),
            },
            StepKind::For {
                variable,
                range,
                body,
            } => Self::For {
                id: step.id().as_str().to_owned(),
                variable: variable.as_str().to_owned(),
                range: NumericRangeWire {
                    start: range.start().to_string(),
                    stop: range.stop().to_string(),
                    step: range.step().to_string(),
                },
                steps: body.iter().map(StepWire::from_step).collect(),
            },
            StepKind::ShowMessage { target, fields } => Self::ShowMessage {
                id: step.id().as_str().to_owned(),
                target: *target,
                fields: fields.iter().map(MessageFieldWire::from_field).collect(),
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "kebab-case", deny_unknown_fields)]
enum InputValueWire {
    ElapsedTime,
    Timestamp,
    Literal {
        value: Value,
    },
    Variable {
        variable: String,
    },
    StepOutput {
        step_id: String,
        pointer: String,
    },
    Expression {
        left: ExpressionOperandWire,
        operator: ExpressionOperator,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_present_expression_operand"
        )]
        right: Option<ExpressionOperandWire>,
    },
}

/// Reuse the FG InputValue wire contract inside BG command operations.
pub(crate) mod optional_bindings_wire {
    use super::*;

    pub fn serialize<S: serde::Serializer>(
        value: &Option<BTreeMap<String, InputValue>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value
            .as_ref()
            .map(|bindings| {
                bindings
                    .iter()
                    .map(|(key, input)| (key, InputValueWire::from_input(input)))
                    .collect::<BTreeMap<_, _>>()
            })
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<BTreeMap<String, InputValue>>, D::Error> {
        BTreeMap::<String, InputValueWire>::deserialize(deserializer)?
            .into_iter()
            .map(|(key, value)| {
                input_from_wire(value)
                    .map(|input| (key, input))
                    .map_err(serde::de::Error::custom)
            })
            .collect::<Result<BTreeMap<_, _>, _>>()
            .map(Some)
    }
}

pub(crate) mod expression_operand_wire {
    use super::*;

    pub fn serialize<S: serde::Serializer>(
        value: &ExpressionOperand,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        ExpressionOperandWire::from_operand(value).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<ExpressionOperand, D::Error> {
        operand_from_wire(ExpressionOperandWire::deserialize(deserializer)?)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "kebab-case", deny_unknown_fields)]
enum ExpressionOperandWire {
    Literal { value: Value },
    Variable { variable: String },
    StepOutput { step_id: String, pointer: String },
}

// A missing right operand is valid only for unary expressions. An explicitly
// present null must not silently become None and bypass the Template contract.
fn deserialize_present_expression_operand<'de, D>(
    deserializer: D,
) -> Result<Option<ExpressionOperandWire>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    ExpressionOperandWire::deserialize(deserializer).map(Some)
}

impl ExpressionOperandWire {
    fn from_operand(operand: &ExpressionOperand) -> Self {
        match operand {
            ExpressionOperand::Literal(value) => Self::Literal {
                value: value.clone(),
            },
            ExpressionOperand::Variable(variable) => Self::Variable {
                variable: variable.as_str().to_owned(),
            },
            ExpressionOperand::StepOutput(reference) => Self::StepOutput {
                step_id: reference.step_id().as_str().to_owned(),
                pointer: reference.pointer().to_owned(),
            },
        }
    }
}

fn operand_from_wire(wire: ExpressionOperandWire) -> Result<ExpressionOperand, TemplateError> {
    match wire {
        ExpressionOperandWire::Literal { value } => Ok(ExpressionOperand::Literal(value)),
        ExpressionOperandWire::Variable { variable } => {
            let variable =
                VariableId::new(&variable).map_err(|source| TemplateError::InvalidVariableId {
                    value: variable,
                    source,
                })?;
            Ok(ExpressionOperand::Variable(variable))
        }
        ExpressionOperandWire::StepOutput { step_id, pointer } => {
            let step_id = StepId::new(&step_id).map_err(|source| TemplateError::InvalidStepId {
                value: step_id,
                source,
            })?;
            Ok(ExpressionOperand::StepOutput(StepOutputReference::new(
                step_id, pointer,
            )))
        }
    }
}

impl InputValueWire {
    fn from_input(input: &InputValue) -> Self {
        match input {
            InputValue::ElapsedTime => Self::ElapsedTime,
            InputValue::Timestamp => Self::Timestamp,
            InputValue::Expression(expression) => Self::Expression {
                left: ExpressionOperandWire::from_operand(expression.left()),
                operator: expression.operator(),
                right: expression
                    .right_operand()
                    .map(ExpressionOperandWire::from_operand),
            },
            InputValue::Literal(value) => Self::Literal {
                value: value.clone(),
            },
            InputValue::Variable(variable) => Self::Variable {
                variable: variable.as_str().to_owned(),
            },
            InputValue::StepOutput(reference) => Self::StepOutput {
                step_id: reference.step_id().as_str().to_owned(),
                pointer: reference.pointer().to_owned(),
            },
        }
    }
}

fn input_from_wire(wire: InputValueWire) -> Result<InputValue, TemplateError> {
    match wire {
        InputValueWire::ElapsedTime => Ok(InputValue::ElapsedTime),
        InputValueWire::Timestamp => Ok(InputValue::Timestamp),
        InputValueWire::Expression {
            left,
            operator,
            right,
        } => {
            let left = operand_from_wire(left)?;
            let expression = if operator.is_unary() {
                if right.is_some() {
                    return Err(TemplateError::Instance(
                        "unary Calculation must not have a right operand".into(),
                    ));
                }
                Expression::unary(left, operator)
            } else {
                let right = right.ok_or_else(|| {
                    TemplateError::Instance("binary Calculation requires a right operand".into())
                })?;
                Expression::new(left, operator, operand_from_wire(right)?)
            };
            Ok(InputValue::Expression(expression))
        }
        InputValueWire::Literal { value } => Ok(InputValue::Literal(value)),
        InputValueWire::Variable { variable } => {
            let variable =
                VariableId::new(&variable).map_err(|source| TemplateError::InvalidVariableId {
                    value: variable,
                    source,
                })?;
            Ok(InputValue::Variable(variable))
        }
        InputValueWire::StepOutput { step_id, pointer } => {
            let step_id = StepId::new(&step_id).map_err(|source| TemplateError::InvalidStepId {
                value: step_id,
                source,
            })?;
            Ok(InputValue::StepOutput(StepOutputReference::new(
                step_id, pointer,
            )))
        }
    }
}

fn workflow_from_wire(wire: WorkflowWire) -> Result<Workflow, TemplateError> {
    let mut steps = Vec::with_capacity(wire.steps.len());

    for step_wire in wire.steps {
        let step = step_from_wire(step_wire)?;
        steps.push(step);
    }

    Workflow::new(steps)
        .map_err(TemplateError::Workflow)?
        .with_interaction(wire.interaction)
        .map_err(TemplateError::Instance)
}

fn step_from_wire(wire: StepWire) -> Result<Step, TemplateError> {
    match wire {
        StepWire::BgInteraction {
            id,
            background_id,
            operation,
            timeout_ms,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::Interaction {
                    background_id,
                    operation,
                    timeout_ms,
                },
            ))
        }
        StepWire::Background {
            id,
            background_id,
            action,
            capture,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::Background {
                    background_id,
                    action,
                    capture,
                },
            ))
        }
        StepWire::While {
            id,
            left,
            operator,
            right,
            max_iterations,
            steps,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::While {
                    condition: Expression::new(
                        operand_from_wire(left)?,
                        operator,
                        operand_from_wire(right)?,
                    ),
                    max_iterations: max_iterations.0,
                    body: steps
                        .into_iter()
                        .map(step_from_wire)
                        .collect::<Result<_, _>>()?,
                },
            ))
        }
        StepWire::If {
            id,
            left,
            operator,
            right,
            then_steps,
            else_steps,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::If {
                    condition: Expression::new(
                        operand_from_wire(left)?,
                        operator,
                        operand_from_wire(right)?,
                    ),
                    then_steps: then_steps
                        .into_iter()
                        .map(step_from_wire)
                        .collect::<Result<_, _>>()?,
                    else_steps: else_steps
                        .into_iter()
                        .map(step_from_wire)
                        .collect::<Result<_, _>>()?,
                },
            ))
        }
        StepWire::Assert {
            id,
            left,
            operator,
            right,
            message,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::Assert {
                    condition: Expression::new(
                        operand_from_wire(left)?,
                        operator,
                        operand_from_wire(right)?,
                    ),
                    message,
                },
            ))
        }
        StepWire::SetVariable {
            id,
            variable,
            value,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let variable =
                VariableId::new(&variable).map_err(|source| TemplateError::InvalidVariableId {
                    value: variable,
                    source,
                })?;
            Ok(Step::new(
                step_id,
                StepKind::SetVariable {
                    variable,
                    value: input_from_wire(value)?,
                },
            ))
        }
        StepWire::StringProcess {
            id,
            operation,
            arguments,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let arguments = arguments
                .into_iter()
                .map(|(key, value)| Ok((key, operand_from_wire(value)?)))
                .collect::<Result<_, TemplateError>>()?;
            Ok(Step::new(
                step_id,
                StepKind::StringProcess {
                    operation,
                    arguments,
                },
            ))
        }
        StepWire::ByteProcess {
            id,
            operation,
            arguments,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let arguments = arguments
                .into_iter()
                .map(|(key, value)| Ok((key, operand_from_wire(value)?)))
                .collect::<Result<_, TemplateError>>()?;
            Ok(Step::new(
                step_id,
                StepKind::ByteProcess {
                    operation,
                    arguments,
                },
            ))
        }
        StepWire::ArrayProcess {
            id,
            operation,
            arguments,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let arguments = arguments
                .into_iter()
                .map(|(key, value)| Ok((key, operand_from_wire(value)?)))
                .collect::<Result<_, TemplateError>>()?;
            Ok(Step::new(
                step_id,
                StepKind::ArrayProcess {
                    operation,
                    arguments,
                },
            ))
        }
        StepWire::Output {
            id,
            name,
            page,
            value,
            time_format,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(
                step_id,
                StepKind::Output {
                    name,
                    value: input_from_wire(value)?,
                },
            )
            .with_output_page(page)
            .with_output_time_format(time_format))
        }
        StepWire::Wait { id, duration_ms } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            Ok(Step::new(step_id, StepKind::Wait { duration_ms }))
        }
        StepWire::ToolAction {
            id,
            target,
            action,
            arguments,
            bindings,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let action_id =
                ActionId::new(&action).map_err(|source| TemplateError::InvalidActionId {
                    value: action,
                    source,
                })?;
            Ok(Step::new(
                step_id,
                StepKind::ToolAction {
                    target,
                    action: action_id,
                    arguments,
                    bindings: bindings
                        .into_iter()
                        .map(|(key, input)| Ok((key, input_from_wire(input)?)))
                        .collect::<Result<_, TemplateError>>()?,
                },
            ))
        }
        StepWire::For {
            id,
            variable,
            range,
            steps,
        } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let variable =
                VariableId::new(&variable).map_err(|source| TemplateError::InvalidVariableId {
                    value: variable,
                    source,
                })?;
            let parse = |field: &str, value: &str| {
                rust_decimal::Decimal::from_str_exact(value).map_err(|source| {
                    TemplateError::Workflow(WorkflowError::InvalidRange(format!(
                        "invalid range {field} decimal {value:?}: {source}"
                    )))
                })
            };
            let range = NumericRange::new(
                parse("start", &range.start)?,
                parse("stop", &range.stop)?,
                parse("step", &range.step)?,
            )
            .map_err(|source| {
                TemplateError::Workflow(WorkflowError::InvalidRange(source.to_string()))
            })?;
            let body = steps
                .into_iter()
                .map(step_from_wire)
                .collect::<Result<_, _>>()?;
            Ok(Step::new(
                step_id,
                StepKind::For {
                    variable,
                    range,
                    body,
                },
            ))
        }
        StepWire::ShowMessage { id, target, fields } => {
            let step_id = StepId::new(&id)
                .map_err(|source| TemplateError::InvalidStepId { value: id, source })?;
            let fields = fields
                .into_iter()
                .map(|field| match field {
                    MessageFieldWire::Text { text, newline } => {
                        Ok(MessageField::text(text, newline))
                    }
                    MessageFieldWire::Output {
                        step_id,
                        pointer,
                        newline,
                    } => {
                        let referenced = StepId::new(&step_id).map_err(|source| {
                            TemplateError::InvalidStepId {
                                value: step_id,
                                source,
                            }
                        })?;
                        Ok(MessageField::output(
                            StepOutputReference::new(referenced, pointer),
                            newline,
                        ))
                    }
                })
                .collect::<Result<Vec<_>, TemplateError>>()?;
            Ok(Step::new(step_id, StepKind::ShowMessage { target, fields }))
        }
    }
}

#[cfg(test)]
mod tests;
