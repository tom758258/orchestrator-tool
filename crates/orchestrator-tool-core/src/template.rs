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
    // Keep the original positional fields in their historical order.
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
        fn validate(
            steps: &[Step],
            ids: &std::collections::HashSet<&ToolInstanceId>,
        ) -> Option<ToolInstanceId> {
            for step in steps {
                match step.kind() {
                    StepKind::ToolAction { target, .. } if !ids.contains(target) => {
                        return Some(target.clone());
                    }
                    StepKind::For { body, .. } | StepKind::While { body, .. } => {
                        if let Some(target) = validate(body, ids) {
                            return Some(target);
                        }
                    }
                    StepKind::If {
                        then_steps,
                        else_steps,
                        ..
                    } => {
                        if let Some(target) =
                            validate(then_steps, ids).or_else(|| validate(else_steps, ids))
                        {
                            return Some(target);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        if let Some(target) = validate(workflow.steps(), &ids) {
            return Err(TemplateError::Instance(format!(
                "unknown tool instance target {target}"
            )));
        }
        fn validate_scopes_files(
            steps: &[Step],
            instances: &[ToolInstance],
        ) -> Result<(), TemplateError> {
            for step in steps {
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
                    StepKind::For { body, .. } | StepKind::While { body, .. } => {
                        validate_scopes_files(body, instances)?
                    }
                    StepKind::If {
                        then_steps,
                        else_steps,
                        ..
                    } => {
                        validate_scopes_files(then_steps, instances)?;
                        validate_scopes_files(else_steps, instances)?;
                    }
                    _ => {}
                }
            }
            Ok(())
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
        fn collect<'a>(
            steps: &[Step],
            template: &'a Template,
            instances: &mut Vec<&'a ToolInstance>,
        ) {
            for step in steps {
                match step.kind() {
                    StepKind::ToolAction { target, .. } => {
                        let instance = template
                            .tool_instances
                            .iter()
                            .find(|i| &i.id == target)
                            .expect("template targets are validated");
                        if !instances.contains(&instance) {
                            instances.push(instance);
                        }
                    }
                    StepKind::For { body, .. } | StepKind::While { body, .. } => {
                        collect(body, template, instances)
                    }
                    StepKind::If {
                        then_steps,
                        else_steps,
                        ..
                    } => {
                        collect(then_steps, template, instances);
                        collect(else_steps, template, instances);
                    }
                    _ => {}
                }
            }
        }
        collect(self.workflow.steps(), self, &mut instances);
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
                }
            }
        }
        fn check(
            steps: &[Step],
            ids: &std::collections::HashSet<&String>,
            owners: &std::collections::HashSet<&ToolInstanceId>,
            instances: &[ToolInstance],
        ) -> Result<(), String> {
            for step in steps {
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
                    StepKind::ToolAction { target, action, .. } if action.as_str() == "measure" => {
                        if instances
                            .iter()
                            .find(|i| &i.id == target)
                            .and_then(|i| i.meters_setup())
                            .is_some_and(|s| {
                                s.trigger_mode != crate::meters_setup::MetersTriggerMode::Software
                            })
                        {
                            return Err(format!(
                                "{target}: Foreground Meters requires Single; use Background for other modes"
                            ));
                        }
                    }
                    StepKind::For { body, .. } | StepKind::While { body, .. } => {
                        check(body, ids, owners, instances)?
                    }
                    StepKind::If {
                        then_steps,
                        else_steps,
                        ..
                    } => {
                        check(then_steps, ids, owners, instances)?;
                        check(else_steps, ids, owners, instances)?;
                    }
                    _ => {}
                }
            }
            Ok(())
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
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        process,
        sync::atomic::{AtomicU64, Ordering},
    };

    use serde_json::{Value, json};

    use super::{Template, TemplateError};
    use crate::{
        meters_setup::{
            AutoZero, DcvInputImpedance, MetersMeasurement, MetersSetup, MetersSetupError,
            RangeMode, VmCompSlope,
        },
        powers_setup::PowersSetup,
        tool::ToolId,
        tool_instance::{ToolInstance, ToolInstanceId, ToolSetup},
        workflow::{
            ActionId, Expression, ExpressionOperand, ExpressionOperator, InputValue,
            MessageFieldKind, MessageTarget, NumericRange, Step, StepId, StepKind,
            StepOutputReference, VariableId, Workflow, WorkflowError,
        },
    };

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn background_schema_validates_references_ownership_and_supported_sources() {
        let setup = crate::meters_setup::MetersSetup {
            trigger_mode: crate::meters_setup::MetersTriggerMode::ImmediateCustom,
            allow_buffer_overflow_risk: true,
            ..Default::default()
        };
        let wire = json!({"name":"Background", "tool_instances":[{"id":"meter","tool":"meters","setup":setup}],
            "backgrounds":[{"id":"background-1","tool_instance_id":"meter","live_monitor":false,"limit_count":null}],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":[{"type":"background","id":"on","background_id":"background-1","action":"worker-on","capture":true}]}});
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        assert_eq!(
            Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
            template
        );
        assert_eq!(template.referenced_tool_instances().len(), 1);
        for mode in [
            "software",
            "immediate",
            "external",
            "software-custom",
            "immediate-custom",
            "external-custom",
        ] {
            for limit in [json!(3), Value::Null] {
                let mut valid = wire.clone();
                valid["tool_instances"][0]["setup"]["trigger_mode"] = json!(mode);
                valid["backgrounds"][0]["limit_count"] = limit;
                if mode.starts_with("software") {
                    valid["backgrounds"][0]["timer_interval_ms"] = json!(1000);
                }
                let loaded = Template::from_json_str(&valid.to_string()).unwrap();
                assert_eq!(
                    Template::from_json_str(&loaded.to_json_string().unwrap()).unwrap(),
                    loaded
                );
                if mode.starts_with("software") {
                    for interval in [Value::Null, json!(0)] {
                        valid["backgrounds"][0]["timer_interval_ms"] = interval;
                        assert!(Template::from_json_str(&valid.to_string()).is_err());
                    }
                } else {
                    valid["backgrounds"][0]["timer_interval_ms"] = json!(1000);
                    assert!(Template::from_json_str(&valid.to_string()).is_err());
                }
            }
        }
        for case in [
            "obsolete-schema-field",
            "duplicate",
            "missing-target",
            "missing-background",
            "foreground",
            "unsupported",
            "wavegen",
            "count",
            "combination",
            "risk",
            "old-count",
        ] {
            let mut invalid = wire.clone();
            match case {
                "risk" => invalid["tool_instances"][0]["setup"]["allow_buffer_overflow_risk"]=json!(false),
                "old-count" => invalid["backgrounds"][0]["trigger_count"]=json!(3),
                "obsolete-schema-field" => invalid["schema_version"]=json!(2),
                "duplicate" => invalid["backgrounds"].as_array_mut().unwrap().push(wire["backgrounds"][0].clone()),
                "missing-target" => invalid["backgrounds"][0]["tool_instance_id"]=json!("missing"),
                "missing-background" => invalid["workflow"]["steps"][0]["background_id"]=json!("missing"),
                "foreground" => invalid["workflow"]["steps"].as_array_mut().unwrap().push(json!({"type":"tool-action","id":"measure","target":"meter","action":"measure","arguments":{}})),
                "wavegen" => {invalid["tool_instances"][0]["tool"]=json!("wavegen");invalid["tool_instances"][0]["setup"]=json!({});},
                "unsupported" => {invalid["tool_instances"][0]["tool"]=json!("scopes");invalid["tool_instances"][0]["setup"]=json!({});},
                "count" => invalid["backgrounds"][0]["limit_count"]=json!(0),
                "combination" => invalid["workflow"]["steps"][0]["action"]=json!("capture-off"),
                _ => unreachable!(),
            }
            assert!(
                Template::from_json_str(&invalid.to_string()).is_err(),
                "{case}"
            );
        }
    }

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let sequence = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "orchestrator-tool-template-test-{}-{sequence}",
                process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_template() -> Template {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("power-set-1").unwrap(),
                StepKind::ToolAction {
                    target: ToolInstanceId::new("powers-1").unwrap(),
                    action: ActionId::new("set-output").unwrap(),
                    arguments: json!({ "channel": 1, "voltage": 5.0 }),
                    bindings: Default::default(),
                },
            ),
            Step::new(
                StepId::new("wait-1").unwrap(),
                StepKind::Wait { duration_ms: 500 },
            ),
            Step::new(
                StepId::new("meter-read-1").unwrap(),
                StepKind::ToolAction {
                    target: ToolInstanceId::new("meters-1").unwrap(),
                    action: ActionId::new("measure").unwrap(),
                    arguments: json!({}),
                    bindings: Default::default(),
                },
            ),
        ])
        .unwrap();
        let meters_setup = vec![
            ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("meters-1").unwrap(),
                tool: ToolId::meters(),
                setup: ToolSetup::Meters(MetersSetup {
                    measurement: MetersMeasurement::VoltageDc,
                    range_mode: RangeMode::Manual,
                    manual_range: Some(10.0),
                    nplc: 1.0,
                    auto_zero: AutoZero::Once,
                    dcv_input_impedance: Some(DcvInputImpedance::TenMegohm),
                    current_terminal: None,
                    vm_comp_slope: Some(VmCompSlope::Pos),
                    ..MetersSetup::default()
                }),
            },
            ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("powers-1").unwrap(),
                tool: ToolId::powers(),
                setup: ToolSetup::Powers(PowersSetup::default()),
            },
        ];
        Template::new("Power and Meter Test".to_owned(), meters_setup, workflow).unwrap()
    }

    #[test]
    fn simulation_models_preserve_defaults_and_validate_explicit_ids() {
        let original = sample_template();
        let mut wire: Value = serde_json::from_str(&original.to_json_string().unwrap()).unwrap();
        assert_eq!(
            wire["tool_instances"][0]["simulation_model_id"],
            "keysight-34461a"
        );
        assert_eq!(
            wire["tool_instances"][1]["simulation_model_id"],
            "keysight-e36312a"
        );
        wire["tool_instances"][0]
            .as_object_mut()
            .unwrap()
            .remove("simulation_model_id");
        assert_eq!(
            Template::from_json_str(&wire.to_string()).unwrap(),
            original
        );
        for bad in ["", "unknown", "keysight-e36312a"] {
            wire["tool_instances"][0]["simulation_model_id"] = json!(bad);
            assert!(Template::from_json_str(&wire.to_string()).is_err());
        }
        wire["tool_instances"][0]["simulation_model_id"] = json!("keysight-34460a");
        wire["tool_instances"][1]["simulation_model_id"] = json!("keysight-e3646a");
        wire["tool_instances"].as_array_mut().unwrap().push(json!({
            "id":"powers-2","tool":"powers","setup":{},"simulation_model_id":"gw-instek-psm-2010"
        }));
        let loaded = Template::from_json_str(&wire.to_string()).unwrap();
        assert_eq!(
            loaded.tool_instances()[0].simulation_model().unwrap().id,
            "keysight-34460a"
        );
        assert_eq!(
            loaded.tool_instances()[1].simulation_model().unwrap().id,
            "keysight-e3646a"
        );
        assert_eq!(
            loaded.tool_instances()[2].simulation_model().unwrap().id,
            "gw-instek-psm-2010"
        );
        assert_eq!(
            Template::from_json_str(&loaded.to_json_string().unwrap()).unwrap(),
            loaded
        );
    }

    #[test]
    fn display_name_optional_field_can_be_omitted() {
        let original = sample_template();
        let json = original.to_json_string().unwrap();
        assert!(!json.contains("display_name"));
        let loaded = Template::from_json_str(&json).unwrap();
        assert!(
            loaded
                .tool_instances()
                .iter()
                .all(|instance| instance.display_name.is_none())
        );
        assert_eq!(loaded, original);
        assert_eq!(loaded.to_json_string().unwrap(), json);
    }

    #[test]
    fn display_name_all_tool_types_round_trip_without_changing_references() {
        let original = sample_template();
        let mut wire: Value = serde_json::from_str(&original.to_json_string().unwrap()).unwrap();
        wire["tool_instances"].as_array_mut().unwrap().extend([
            json!({"id": "scopes-1", "tool": "scopes", "setup": {}}),
            json!({"id": "wavegen-1", "tool": "wavegen", "setup": {}}),
        ]);
        let unnamed: Value = serde_json::from_str(
            &Template::from_json_str(&wire.to_string())
                .unwrap()
                .to_json_string()
                .unwrap(),
        )
        .unwrap();
        let names = [
            "DC Multimeter",
            "DUT Power Supply",
            "示波器 123",
            "Signal Generator",
        ];
        for (instance, name) in wire["tool_instances"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(names)
        {
            instance["display_name"] = json!(name);
        }
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        let validated = Template::new(
            template.name().to_owned(),
            template.tool_instances().to_vec(),
            template.workflow().clone(),
        )
        .unwrap();
        assert_eq!(validated, template);
        let directory = TestDir::new();
        let path = directory.path().join("display-name.json");
        template.save_to_file(&path).unwrap();
        let loaded = Template::load_from_file(&path).unwrap();
        assert_eq!(loaded, template);
        let mut saved: Value = serde_json::from_str(&loaded.to_json_string().unwrap()).unwrap();
        for (instance, name) in saved["tool_instances"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .zip(names)
        {
            assert_eq!(
                instance.as_object_mut().unwrap().remove("display_name"),
                Some(json!(name))
            );
        }
        assert_eq!(saved, unnamed);
    }

    #[test]
    fn display_name_trims_clears_and_allows_duplicate_names() {
        let original = sample_template();
        for name in ["  相同 Name 123  ", "", " \t\n "] {
            let mut instances = original.tool_instances().to_vec();
            for instance in &mut instances {
                instance.display_name = Some(name.to_owned());
            }
            let template = Template::new(
                original.name().to_owned(),
                instances,
                original.workflow().clone(),
            )
            .unwrap();
            let expected = if name.trim().is_empty() {
                None
            } else {
                Some(name.trim())
            };
            for instance in template.tool_instances() {
                assert_eq!(instance.display_name.as_deref(), expected);
            }
            let json = template.to_json_string().unwrap();
            assert_eq!(json.contains("display_name"), expected.is_some());
            assert_eq!(Template::from_json_str(&json).unwrap(), template);
        }
        let mut wire: Value = serde_json::from_str(&original.to_json_string().unwrap()).unwrap();
        wire["tool_instances"][0]["display_name"] = json!("   ");
        let loaded = Template::from_json_str(&wire.to_string()).unwrap();
        assert_eq!(loaded, original);
    }

    #[test]
    fn display_name_preserves_strict_unknown_field_and_type_validation() {
        let original = sample_template();
        let mut wire: Value = serde_json::from_str(&original.to_json_string().unwrap()).unwrap();
        wire["tool_instances"][0]["display_name"] = json!("Meter");
        wire["tool_instances"][0]["unknown"] = json!(true);
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
        wire["tool_instances"][0]
            .as_object_mut()
            .unwrap()
            .remove("unknown");
        wire["tool_instances"][0]["display_name"] = json!(123);
        assert!(Template::from_json_str(&wire.to_string()).is_err());
    }

    fn saved_chart_wire(chart_type: &str, outputs: Vec<&str>) -> Value {
        json!({
            "page": "Results",
            "title": "Voltage Response",
            "outputs": outputs,
            "type": chart_type,
            "scatter_x_output": null,
            "scatter": {"display": "markers", "marker_size": 4.0, "line_width": 2.0},
            "line": {"series": {}},
            "marker_styles": {},
            "series_colors": {},
            "show_legend": true,
            "legend_position": "top",
            "image_background": "light",
            "show_all_raw_data": false,
            "zoom": {"enabled": false, "show_slider": true},
            "x_axis": {
                "title": "Iteration", "min": null, "max": null, "interval": null,
                "show_labels": true, "show_ticks": true, "show_major_grid": false
            },
            "y_axis": {
                "title": "Voltage (V)", "min": 0.0, "max": 5.0, "interval": 1.0,
                "show_labels": true, "show_ticks": true, "show_major_grid": true
            },
            "combo": {
                "series": {},
                "right_axis": {
                    "title": "", "min": null, "max": null, "interval": null,
                    "show_labels": true, "show_ticks": true, "show_major_grid": false
                }
            },
            "histogram": {
                "mode": "auto", "value": null, "show_normal_curve": false,
                "mean": null, "std_dev": null
            },
            "box_plot": {"show_outliers": true}
        })
    }

    fn chart_template_wire() -> Value {
        json!({
            "name": "Chart Template",
            "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [
                {
                    "type": "output", "id": "voltage", "name": "Voltage", "page": "Results",
                    "value": {"source": "literal", "value": 3.3}
                },
                {
                    "type": "output", "id": "current", "name": "Current", "page": "Results",
                    "value": {"source": "literal", "value": 0.1}
                }
            ]},
            "output_views": {"charts": [saved_chart_wire("line", vec!["Voltage"])]}
        })
    }

    fn positional_saved_chart(chart: &Value) -> Value {
        json!([
            chart["page"],
            chart["source"],
            chart["title"],
            chart["outputs"],
            chart["type"],
            chart["scatter_x_output"],
            chart["scatter"],
            chart["line"],
            chart["marker_styles"],
            chart["series_colors"],
            chart["show_legend"],
            chart["legend_position"],
            chart["image_background"],
            chart["show_all_raw_data"],
            chart["zoom"],
            chart["x_axis"],
            chart["y_axis"],
            chart["combo"],
            chart["histogram"],
            chart["box_plot"],
        ])
    }

    #[test]
    fn saved_chart_persistent_id_is_optional_unique_and_preserved() {
        let mut wire = chart_template_wire();
        let old = Template::from_json_str(&wire.to_string()).unwrap();
        let saved: Value = serde_json::from_str(&old.to_json_string().unwrap()).unwrap();
        assert!(saved["output_views"]["charts"][0].get("id").is_none());

        let mut positional = wire.clone();
        positional["output_views"]["charts"][0] =
            positional_saved_chart(&wire["output_views"]["charts"][0]);
        let restored = Template::from_json_str(&positional.to_string()).unwrap();
        assert_eq!(restored, old);
        let mut nullable = wire.clone();
        nullable["output_views"]["charts"][0]["id"] = Value::Null;
        let restored = Template::from_json_str(&nullable.to_string()).unwrap();
        assert_eq!(restored, old);

        wire["output_views"]["charts"][0]["id"] = json!("chart-stable-1");
        let new = Template::from_json_str(&wire.to_string()).unwrap();
        let saved: Value = serde_json::from_str(&new.to_json_string().unwrap()).unwrap();
        assert_eq!(saved["output_views"]["charts"][0]["id"], "chart-stable-1");
        positional["output_views"]["charts"][0]
            .as_array_mut()
            .unwrap()
            .push(json!("chart-stable-1"));
        let restored = Template::from_json_str(&positional.to_string()).unwrap();
        assert_eq!(restored, new);
        let mut unknown = wire.clone();
        unknown["output_views"]["charts"][0]["unknown"] = json!(true);
        assert!(Template::from_json_str(&unknown.to_string()).is_err());

        let duplicate = wire["output_views"]["charts"][0].clone();
        wire["output_views"]["charts"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["output_views"]["charts"][1]["id"] = json!("../bad");
        assert!(Template::from_json_str(&wire.to_string()).is_err());
    }

    #[test]
    fn output_time_saved_chart_allows_timestamp_only_as_scatter_x() {
        let mut wire = chart_template_wire();
        wire["workflow"]["steps"][1]["value"] = json!({"source":"timestamp"});
        wire["workflow"]["steps"][1]["time_format"] =
            json!({"kind":"timestamp", "include_date":false, "include_utc_offset":true});
        wire["output_views"]["charts"][0] = saved_chart_wire("scatter", vec!["Voltage"]);
        wire["output_views"]["charts"][0]["scatter_x_output"] = json!("Current");
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        assert_eq!(
            Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
            template
        );
        for chart_type in ["scatter", "line", "histogram", "boxplot"] {
            wire["output_views"]["charts"][0] = saved_chart_wire(chart_type, vec!["Current"]);
            assert!(
                Template::from_json_str(&wire.to_string())
                    .unwrap_err()
                    .to_string()
                    .contains("may only be used as Scatter X")
            );
        }
    }

    #[test]
    fn template_json_round_trip_preserves_domain_and_wire_shape() {
        let original = sample_template();
        let json = original.to_json_string().unwrap();

        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["name"], "Power and Meter Test");
        assert_eq!(
            value["tool_instances"][0]["setup"],
            json!({
                "measurement": "voltage-dc",
                "range_mode": "manual",
                "manual_range": 10.0,
                "nplc": 1.0,
                "auto_zero": "once",
                "dcv_input_impedance": "ten-megohm",
                "current_terminal": null,
                "vm_comp_slope": "pos"
            })
        );
        assert_eq!(value["workflow"]["steps"][0]["type"], "tool-action");
        assert_eq!(value["workflow"]["steps"][0]["id"], "power-set-1");
        assert!(value["workflow"]["steps"][0].get("bindings").is_none());
        assert!(value["workflow"]["steps"][2].get("bindings").is_none());
        assert_eq!(value["workflow"]["steps"][1]["type"], "wait");
        assert_eq!(value["workflow"]["steps"][1]["duration_ms"], 500);
        assert_eq!(value["workflow"]["steps"][2]["type"], "tool-action");
        assert_eq!(value["tool_instances"][1]["setup"], json!({}));

        let restored = Template::from_json_str(&json).unwrap();
        assert_eq!(
            restored.tool_instances()[1].powers_setup(),
            Some(&PowersSetup::default())
        );
        assert!(restored.tool_instances()[1].meters_setup().is_none());
        assert_eq!(restored, original);
        assert_eq!(restored.name(), original.name());
        assert_eq!(restored.tool_instances(), original.tool_instances());
        assert_eq!(
            restored.workflow().steps()[0].kind(),
            original.workflow().steps()[0].kind()
        );
        assert_eq!(
            restored.workflow().steps()[1].kind(),
            original.workflow().steps()[1].kind()
        );
        assert_eq!(
            restored.workflow().steps()[2].kind(),
            original.workflow().steps()[2].kind()
        );
    }

    #[test]
    fn output_views_are_optional_and_round_trip_when_present() {
        let plain: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        assert!(plain.get("output_views").is_none());

        let wire = chart_template_wire();
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        let serialized: Value = serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
        assert_eq!(serialized["output_views"], wire["output_views"]);
        assert_eq!(
            Template::from_json_str(&serialized.to_string()).unwrap(),
            template
        );
    }

    #[test]
    fn saved_chart_limit_includes_backgrounds_but_not_monitors() {
        for (foreground, background, valid) in [
            (8, 0, true),
            (5, 3, true),
            (5, 4, false),
            (0, 8, true),
            (0, 9, false),
        ] {
            let mut wire = chart_template_wire();
            wire["tool_instances"] = json!([{"id":"meter", "tool":"meters", "setup":crate::meters_setup::MetersSetup {
                trigger_mode: crate::meters_setup::MetersTriggerMode::ImmediateCustom, ..Default::default()
            }}]);
            wire["backgrounds"] = json!([{"id":"background-1","tool_instance_id":"meter","live_monitor":true,"limit_count":10}]);
            let mut background_chart = saved_chart_wire("line", vec!["value"]);
            background_chart.as_object_mut().unwrap().remove("page");
            background_chart["source"] = json!({"kind":"background","background_id":"background-1","field":"value","x_axis":"elapsed"});
            wire["output_views"]["charts"] = json!(
                (0..foreground)
                    .map(|_| saved_chart_wire("line", vec!["Voltage"]))
                    .chain((0..background).map(|_| background_chart.clone()))
                    .collect::<Vec<_>>()
            );
            let result = Template::from_json_str(&wire.to_string());
            assert_eq!(
                result.is_ok(),
                valid,
                "Foreground={foreground}, Background={background}: {result:?}"
            );
            if let Ok(template) = result {
                let saved: Value =
                    serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
                assert_eq!(saved["output_views"], wire["output_views"]);
                assert_eq!(
                    Template::from_json_str(&saved.to_string()).unwrap(),
                    template
                );
            }
            if foreground == 5 && background == 3 {
                let expected = Template::from_json_str(&wire.to_string()).unwrap();
                let mut positional = wire.clone();
                let charts = positional["output_views"]["charts"].as_array_mut().unwrap();
                for chart in charts {
                    *chart = positional_saved_chart(chart);
                }
                let restored = Template::from_json_str(&positional.to_string()).unwrap();
                assert_eq!(restored, expected);

                let mut identified = wire.clone();
                identified["output_views"]["charts"][foreground]["id"] = json!("bg-chart-1");
                let saved = Template::from_json_str(&identified.to_string()).unwrap();
                let serialized: Value =
                    serde_json::from_str(&saved.to_json_string().unwrap()).unwrap();
                assert_eq!(serialized["output_views"], identified["output_views"]);
            }
            if foreground == 0 && background == 8 {
                for kind in ["line", "scatter", "column", "area", "bar"] {
                    wire["output_views"]["charts"][0]["type"] = json!(kind);
                    assert!(Template::from_json_str(&wire.to_string()).is_ok());
                }
                for (field, value) in [
                    ("type", json!("combo")),
                    ("type", json!("histogram")),
                    ("type", json!("boxplot")),
                    ("dataset_id", json!("runtime-only")),
                    ("page", json!("Results")),
                ] {
                    let mut invalid = wire.clone();
                    invalid["output_views"]["charts"][0][field] = value;
                    assert!(Template::from_json_str(&invalid.to_string()).is_err());
                }
                for (field, value) in [
                    ("background_id", "missing"),
                    ("field", "invalid"),
                    ("x_axis", "iteration"),
                    ("kind", "unknown"),
                ] {
                    let mut invalid = wire.clone();
                    invalid["output_views"]["charts"][0]["source"][field] = json!(value);
                    assert!(Template::from_json_str(&invalid.to_string()).is_err());
                }
                wire["backgrounds"][0]["chart"] = json!({"x_axis":"elapsed"});
                assert!(Template::from_json_str(&wire.to_string()).is_err());
            }
        }
    }

    #[test]
    fn output_views_reject_invalid_chart_references_and_constraints() {
        let mut unknown_page = chart_template_wire();
        unknown_page["output_views"]["charts"][0]["page"] = json!("Missing");
        assert!(
            Template::from_json_str(&unknown_page.to_string())
                .unwrap_err()
                .to_string()
                .contains("unknown Output Page")
        );

        let mut unknown_output = chart_template_wire();
        unknown_output["output_views"]["charts"][0]["outputs"] = json!(["Missing"]);
        assert!(
            Template::from_json_str(&unknown_output.to_string())
                .unwrap_err()
                .to_string()
                .contains("unknown Output")
        );

        let mut invalid_combo = chart_template_wire();
        invalid_combo["output_views"]["charts"][0]["type"] = json!("combo");
        assert!(
            Template::from_json_str(&invalid_combo.to_string())
                .unwrap_err()
                .to_string()
                .contains("Combo requires at least two Outputs")
        );

        let mut invalid_marker = chart_template_wire();
        invalid_marker["output_views"]["charts"][0]["scatter"]["marker_size"] = json!(0);
        assert!(
            Template::from_json_str(&invalid_marker.to_string())
                .unwrap_err()
                .to_string()
                .contains("marker size must be greater than zero")
        );

        let mut too_many = chart_template_wire();
        too_many["output_views"]["charts"] = Value::Array(
            (0..9)
                .map(|_| saved_chart_wire("line", vec!["Voltage"]))
                .collect(),
        );
        assert!(
            Template::from_json_str(&too_many.to_string())
                .unwrap_err()
                .to_string()
                .contains("at most 8 charts")
        );
    }

    #[test]
    fn invalid_setup_is_rejected_by_construction_and_load() {
        let original = sample_template();
        let mut setup = original.tool_instances().to_vec();
        let ToolSetup::Meters(meters) = &mut setup[0].setup else {
            unreachable!()
        };
        meters.manual_range = None;
        let error = Template::new(
            original.name().to_owned(),
            setup,
            original.workflow().clone(),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            TemplateError::MetersSetup { instance, source: MetersSetupError::MissingManualRange }
                if instance == ToolInstanceId::new("meters-1").unwrap()
        ));

        let mut wire: Value = serde_json::from_str(&original.to_json_string().unwrap()).unwrap();
        wire["tool_instances"][0]["setup"]["manual_range"] = Value::Null;
        let error = Template::from_json_str(&wire.to_string()).unwrap_err();
        assert!(matches!(
            error,
            TemplateError::MetersSetup { instance, source: MetersSetupError::MissingManualRange }
                if instance == ToolInstanceId::new("meters-1").unwrap()
        ));
    }

    #[test]
    fn invalid_powers_setup_identifies_the_instance() {
        let original = sample_template();
        let mut instances = original.tool_instances().to_vec();
        instances[1].setup = ToolSetup::Powers(
            serde_json::from_value(json!({
                "protection": {"channels": [{"channel": 1, "ocp": "on"},
                    {"channel": 1, "ocp": "off"}]}
            }))
            .unwrap(),
        );
        let error = Template::new(
            original.name().to_owned(),
            instances,
            original.workflow().clone(),
        )
        .unwrap_err();
        assert!(matches!(error, TemplateError::PowersSetup { instance, .. }
            if instance == ToolInstanceId::new("powers-1").unwrap()));
    }

    #[test]
    fn invalid_meters_setup_identifies_the_instance() {
        let original = sample_template();
        let mut instances = original.tool_instances().to_vec();
        let mut invalid = instances[0].clone();
        invalid.id = ToolInstanceId::new("meters-2").unwrap();
        let ToolSetup::Meters(setup) = &mut invalid.setup else {
            unreachable!()
        };
        setup.manual_range = None;

        instances.push(invalid);
        let error = Template::new(
            "Two meters".to_owned(),
            instances,
            Workflow::new(Vec::new()).unwrap(),
        )
        .unwrap_err();

        assert!(matches!(
            &error,
            TemplateError::MetersSetup {
                instance,
                source: MetersSetupError::MissingManualRange,
            } if instance.as_str() == "meters-2"
        ));
        assert!(error.to_string().contains("meters-2"));
        assert!(std::error::Error::source(&error).is_some());
    }

    #[test]
    fn meters_actions_require_setup() {
        for action in ["measure", "unsupported"] {
            let wire = json!({
                "name": "Missing setup",
                "tool_instances": [{"id": "meters-1", "tool": "meters", "setup": {}}],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [{
                    "type": "tool-action", "id": "read-1", "target": "meters-1",
                    "action": action, "arguments": {}
                }]}
            });
            let error = Template::from_json_str(&wire.to_string()).unwrap_err();
            assert!(matches!(error, TemplateError::Instance(_)));
            assert_eq!(error.to_string(), "invalid setup for meters-1 (meters)");
        }
    }

    #[test]
    fn setup_parsing_uses_tool_type_and_preserves_empty_shapes() {
        let mut wire: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        for tool in ["powers", "scopes", "wavegen"] {
            wire["tool_instances"] = json!([{
                "id": "tool-1", "tool": tool, "setup": {}
            }]);
            wire["workflow"]["steps"] = json!([]);
            let parsed = Template::from_json_str(&wire.to_string()).unwrap();
            assert_eq!(
                parsed.tool_instances()[0].powers_setup().is_some(),
                tool == "powers"
            );
            let serialized: Value =
                serde_json::from_str(&parsed.to_json_string().unwrap()).unwrap();
            assert_eq!(serialized["tool_instances"][0]["setup"], json!({}));
            assert_eq!(
                Template::from_json_str(&serialized.to_string()).unwrap(),
                parsed
            );
        }

        let meter_wire: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        wire["tool_instances"] = json!([{
            "id": "tool-1", "tool": "powers",
            "setup": meter_wire["tool_instances"][0]["setup"]
        }]);
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["tool_instances"][0]["tool"] = json!("meters");
        wire["tool_instances"][0]["setup"] = json!({});
        assert!(Template::from_json_str(&wire.to_string()).is_err());
    }

    #[test]
    fn construction_rejects_setup_tool_mismatches() {
        let original = sample_template();
        for (tool, setup) in [
            (ToolId::powers(), original.tool_instances()[0].setup.clone()),
            (ToolId::meters(), ToolSetup::Powers(PowersSetup::default())),
            (ToolId::powers(), ToolSetup::default()),
        ] {
            let instance = ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("tool-1").unwrap(),
                tool,
                setup,
            };
            assert!(matches!(
                Template::new(
                    "Mismatch".to_owned(),
                    vec![instance],
                    Workflow::new(vec![]).unwrap()
                ),
                Err(TemplateError::Instance(_))
            ));
        }
    }

    fn action_parameter_template(
        tool: &str,
        action: &str,
        arguments: Value,
        bindings: Value,
        nesting: &str,
    ) -> Value {
        let step = json!({"type":"tool-action","id":"setpoint","target":"device",
            "action":action,"arguments":arguments,"bindings":bindings});
        let mut steps = match nesting {
            "for" => json!([{"type":"for","id":"loop","variable":"index",
                "range":{"start":"0","stop":"1","step":"1"},"steps":[step]}]),
            "while" => json!([{"type":"while","id":"loop","max_iterations":1,
                "left":{"source":"literal","value":0},"operator":"less-than",
                "right":{"source":"literal","value":1},"steps":[step]}]),
            _ => json!([step]),
        };
        steps.as_array_mut().unwrap().insert(
            0,
            json!({"type":"tool-action","id":"previous","target":"device",
                "action":"inspect","arguments":{}}),
        );
        steps.as_array_mut().unwrap().insert(
            0,
            json!({"type":"set-variable", "id":"declare-value",
            "variable":"value", "value":{"source":"literal","value":1}}),
        );
        json!({"name":"Parameter validation",
            "tool_instances":[{"id":"device","tool":tool,"setup":{}}],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps":steps}})
    }

    fn check_action_parameters(wire: &Value, expected_reason: Option<(&str, &str)>) {
        let tool = wire["tool_instances"][0]["tool"].as_str().unwrap();
        let instance = ToolInstance {
            simulation_model_id: None,
            display_name: None,
            id: ToolInstanceId::new("device").unwrap(),
            tool: ToolId::new(tool).unwrap(),
            setup: match tool {
                "scopes" => ToolSetup::Scopes(crate::scopes_setup::ScopesSetup::default()),
                "powers" => ToolSetup::Powers(PowersSetup::default()),
                _ => ToolSetup::Empty(crate::tool_instance::EmptySetup {}),
            },
        };
        let workflow =
            super::workflow_from_wire(serde_json::from_value(wire["workflow"].clone()).unwrap())
                .unwrap();
        for result in [
            Template::new("Parameter validation".into(), vec![instance], workflow),
            Template::from_json_str(&wire.to_string()),
        ] {
            if let Some((parameter, reason)) = expected_reason {
                let error = result.unwrap_err().to_string();
                for text in ["setpoint", tool, parameter, reason] {
                    assert!(error.contains(text), "missing {text}: {error}");
                }
                let mut step = wire["workflow"]["steps"]
                    .as_array()
                    .unwrap()
                    .last()
                    .unwrap();
                if step["type"] != "tool-action" {
                    step = &step["steps"][0];
                }
                assert!(error.contains(step["action"].as_str().unwrap()), "{error}");
            } else {
                result.unwrap();
            }
        }
    }

    #[test]
    fn numeric_setpoint_parameters_validate_sources_in_root_for_and_while() {
        let number = json!({"source":"literal","value":2});
        let variable = json!({"source":"variable","variable":"value"});
        let result = json!({"source":"step-output","step_id":"previous","pointer":"/value"});
        for (tool, action, parameter) in [
            ("scopes", "channel-scale", "volts_per_division"),
            ("scopes", "channel-offset", "volts"),
            ("scopes", "timebase-scale", "seconds_per_division"),
            ("scopes", "timebase-position", "seconds"),
            ("scopes", "trigger-edge", "level"),
            ("powers", "set-output", "voltage"),
            ("powers", "set-output", "current"),
        ] {
            for nesting in ["root", "for", "while"] {
                let mut arguments = json!({"channel":1,"slope":"positive"});
                arguments[parameter] = json!(1.5);
                check_action_parameters(
                    &action_parameter_template(tool, action, arguments.clone(), json!({}), nesting),
                    None,
                );
                let missing = json!({"channel":1,"slope":"positive"});
                check_action_parameters(
                    &action_parameter_template(tool, action, missing.clone(), json!({}), nesting),
                    Some((
                        if action == "set-output" {
                            "voltage or current"
                        } else {
                            parameter
                        },
                        "missing",
                    )),
                );
                for input in [
                    number.clone(),
                    variable.clone(),
                    json!({"source":"expression","left":number,"operator":"add",
                        "right":variable}),
                ] {
                    check_action_parameters(
                        &action_parameter_template(
                            tool,
                            action,
                            missing.clone(),
                            json!({parameter:input}),
                            nesting,
                        ),
                        None,
                    );
                }
                let mut cases = vec![(number.clone(), None), (variable.clone(), None)];
                for operator in ["add", "subtract", "multiply", "divide"] {
                    cases.push((
                        json!({"source":"expression","left":number,"operator":operator,
                        "right":variable}),
                        None,
                    ));
                }
                for source in ["step-output", "elapsed-time", "timestamp"] {
                    let input = if source == "step-output" {
                        result.clone()
                    } else {
                        json!({"source":source})
                    };
                    cases.push((input, Some("source")));
                }
                for value in [json!("2"), json!(true), Value::Null, json!([]), json!({})] {
                    cases.push((json!({"source":"literal","value":value}), Some("numeric")));
                    for side in ["left", "right"] {
                        let mut expression = json!({"source":"expression","left":number,
                            "operator":"add","right":number});
                        expression[side] = json!({"source":"literal","value":value});
                        cases.push((expression, Some("operand")));
                    }
                }
                for side in ["left", "right"] {
                    let mut expression = json!({"source":"expression","left":number,
                        "operator":"add","right":number});
                    expression[side] = result.clone();
                    cases.push((expression, Some("operand")));
                }
                for operator in [
                    "equal",
                    "not-equal",
                    "greater-than",
                    "greater-than-or-equal",
                    "less-than",
                    "less-than-or-equal",
                ] {
                    cases.push((
                        json!({"source":"expression","left":number,"operator":operator,
                        "right":variable}),
                        Some("arithmetic"),
                    ));
                }
                for (input, reason) in cases {
                    let mut bindings = json!({});
                    bindings[parameter] = input;
                    check_action_parameters(
                        &action_parameter_template(
                            tool,
                            action,
                            arguments.clone(),
                            bindings,
                            nesting,
                        ),
                        reason.map(|reason| (parameter, reason)),
                    );
                }
                for value in [json!("1"), json!(true), Value::Null, json!([])] {
                    arguments[parameter] = value;
                    check_action_parameters(
                        &action_parameter_template(
                            tool,
                            action,
                            arguments.clone(),
                            json!({}),
                            nesting,
                        ),
                        Some((parameter, "numeric")),
                    );
                }
                // A binding replaces the stored argument; only the effective fixed value is checked.
                check_action_parameters(
                    &action_parameter_template(
                        tool,
                        action,
                        arguments.clone(),
                        json!({parameter:variable}),
                        nesting,
                    ),
                    None,
                );
            }
        }
    }

    #[test]
    fn powers_set_output_requires_at_least_one_setpoint_in_root_for_and_while() {
        let variable = json!({"source":"variable","variable":"value"});
        for nesting in ["root", "for", "while"] {
            for (arguments, bindings) in [
                (json!({"voltage":0}), json!({})),
                (json!({"current":0.2}), json!({})),
                (json!({"voltage":0,"current":0.2}), json!({})),
                (json!({}), json!({"voltage":variable})),
                (json!({}), json!({"current":variable})),
                (json!({}), json!({"voltage":variable,"current":variable})),
                (json!({"voltage":0}), json!({"current":variable})),
                (json!({"current":0.2}), json!({"voltage":variable})),
            ] {
                check_action_parameters(
                    &action_parameter_template(
                        "powers",
                        "set-output",
                        arguments,
                        bindings,
                        nesting,
                    ),
                    None,
                );
            }
        }
    }

    #[test]
    fn scopes_capability_choice_parameters_require_fixed_structures() {
        for (action, parameter, valid, invalid, reason) in [
            (
                "measure",
                "item",
                json!("future-item"),
                vec![json!(""), json!("  "), json!(2), Value::Null],
                "nonempty string",
            ),
            (
                "trigger-edge",
                "slope",
                json!("future-slope"),
                vec![json!(""), json!("  "), json!(true), Value::Null],
                "nonempty string",
            ),
            (
                "capture",
                "points",
                json!(1234),
                vec![
                    json!(0),
                    json!(-1),
                    json!(1.5),
                    json!("1000"),
                    json!(true),
                    Value::Null,
                ],
                "positive integer",
            ),
        ] {
            for nesting in ["root", "for", "while"] {
                let mut arguments = json!({parameter:valid});
                if action == "trigger-edge" {
                    arguments["level"] = json!(0);
                }
                check_action_parameters(
                    &action_parameter_template(
                        "scopes",
                        action,
                        arguments.clone(),
                        json!({}),
                        nesting,
                    ),
                    None,
                );
                for source in [
                    "literal",
                    "variable",
                    "expression",
                    "step-output",
                    "elapsed-time",
                    "timestamp",
                ] {
                    let input = match source {
                        "literal" => json!({"source":source,"value":valid}),
                        "variable" => json!({"source":source,"variable":"value"}),
                        "expression" => {
                            json!({"source":source,"left":{"source":"literal","value":1},
                            "operator":"add","right":{"source":"literal","value":1}})
                        }
                        "step-output" => {
                            json!({"source":source,"step_id":"previous","pointer":"/value"})
                        }
                        _ => json!({"source":source}),
                    };
                    check_action_parameters(
                        &action_parameter_template(
                            "scopes",
                            action,
                            arguments.clone(),
                            json!({parameter:input}),
                            nesting,
                        ),
                        Some((parameter, "binding")),
                    );
                }
                for value in &invalid {
                    let mut invalid_arguments = arguments.clone();
                    invalid_arguments[parameter] = value.clone();
                    check_action_parameters(
                        &action_parameter_template(
                            "scopes",
                            action,
                            invalid_arguments,
                            json!({}),
                            nesting,
                        ),
                        Some((parameter, reason)),
                    );
                }
                arguments.as_object_mut().unwrap().remove(parameter);
                check_action_parameters(
                    &action_parameter_template("scopes", action, arguments, json!({}), nesting),
                    Some((parameter, reason)),
                );
            }
        }
    }

    #[test]
    fn tool_action_parameter_rules_use_tool_identity_and_only_designated_fields() {
        for (tool, action, parameter, arguments) in [
            ("other", "set-voltage", "voltage", json!({})),
            ("powers", "channel-scale", "volts_per_division", json!({})),
            ("other", "channel-offset", "volts", json!({})),
            ("other", "timebase-scale", "seconds_per_division", json!({})),
            ("other", "timebase-position", "seconds", json!({})),
            ("other", "trigger-edge", "level", json!({})),
            ("other", "set-output", "current", json!({})),
            (
                "scopes",
                "channel-display",
                "channel",
                json!({"query":true}),
            ),
            ("scopes", "screenshot", "format", json!({})),
            ("powers", "output-on", "channel", json!({})),
            ("powers", "output-off", "channel", json!({})),
            ("powers", "protection-status", "channel", json!({})),
            ("other", "capture", "points", json!({})),
            ("scopes", "channel-offset", "channel", json!({"volts":0})),
            ("powers", "set-output", "channel", json!({"voltage":0})),
        ] {
            check_action_parameters(
                &action_parameter_template(
                    tool,
                    action,
                    arguments,
                    json!({parameter:{"source":"timestamp"}}),
                    "while",
                ),
                None,
            );
        }
        // Optional Powers setpoints remain optional.
        check_action_parameters(
            &action_parameter_template(
                "powers",
                "set-output",
                json!({"voltage":0}),
                json!({}),
                "root",
            ),
            None,
        );
    }

    #[test]
    fn power_measure_requires_one_fixed_positive_channel() {
        let valid = action_parameter_template(
            "powers",
            "measure",
            json!({"channel": 2}),
            json!({}),
            "root",
        );
        check_action_parameters(&valid, None);
        for nesting in ["root", "for", "while"] {
            for arguments in [
                json!({}),
                json!({"channel": 0}),
                json!({"channel": 1.5}),
                json!({"channel": "1"}),
            ] {
                check_action_parameters(
                    &action_parameter_template("powers", "measure", arguments, json!({}), nesting),
                    Some(("channel", "positive integer")),
                );
            }
            check_action_parameters(
                &action_parameter_template(
                    "powers",
                    "measure",
                    json!({"channel": 1, "extra": true}),
                    json!({}),
                    nesting,
                ),
                Some(("arguments", "only channel")),
            );
            check_action_parameters(
                &action_parameter_template(
                    "powers",
                    "measure",
                    json!({"channel": 1}),
                    json!({"channel": {"source": "variable", "variable": "value"}}),
                    nesting,
                ),
                Some(("bindings", "does not accept bindings")),
            );
        }
    }

    #[test]
    fn tool_action_bindings_round_trip() {
        let original = Template::new(
            "Bound voltage".to_owned(),
            vec![ToolInstance {
                simulation_model_id: None,
                display_name: None,
                id: ToolInstanceId::new("powers-1").unwrap(),
                tool: ToolId::powers(),
                setup: ToolSetup::Powers(PowersSetup::default()),
            }],
            Workflow::new(vec![
                Step::new(
                    StepId::new("declare-x").unwrap(),
                    StepKind::SetVariable {
                        variable: VariableId::new("x").unwrap(),
                        value: InputValue::Literal(json!(1)),
                    },
                ),
                Step::new(
                    StepId::new("power-set-1").unwrap(),
                    StepKind::ToolAction {
                        target: ToolInstanceId::new("powers-1").unwrap(),
                        action: ActionId::new("set-output").unwrap(),
                        arguments: json!({ "channel": 1, "voltage": 0 }),
                        bindings: [(
                            "voltage".to_owned(),
                            InputValue::Variable(VariableId::new("x").unwrap()),
                        )]
                        .into(),
                    },
                ),
            ])
            .unwrap(),
        )
        .unwrap();
        let json = original.to_json_string().unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["tool_instances"][0]["setup"], json!({}));
        assert_eq!(value["workflow"]["steps"][1]["action"], "set-output");
        let binding = &value["workflow"]["steps"][1]["bindings"]["voltage"];
        assert_eq!(binding["source"], "variable");
        assert_eq!(binding["variable"], "x");
        assert_eq!(Template::from_json_str(&json).unwrap(), original);
    }

    #[test]
    fn unary_expression_template_requires_exactly_one_operand() {
        let mut wire = serde_json::json!({
            "name": "Unary Calculation",
            "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                { "type": "set-variable", "id": "set-value", "variable": "result",
                  "value": { "source": "expression",
                             "left": { "source": "literal", "value": -2.5 },
                             "operator": "round" } }
            ]}
        });
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        assert_eq!(
            Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
            template
        );
        wire["workflow"]["steps"][0]["value"]["right"] =
            serde_json::json!({"source": "literal", "value": 9});
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["value"]["right"] = serde_json::Value::Null;
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["value"]["right"] =
            serde_json::json!({"source": "literal", "value": 9});
        wire["workflow"]["steps"][0]["value"]["operator"] = serde_json::json!("add");
        assert!(Template::from_json_str(&wire.to_string()).is_ok());
        wire["workflow"]["steps"][0]["value"]
            .as_object_mut()
            .unwrap()
            .remove("right");
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["value"]["right"] = serde_json::Value::Null;
        assert!(Template::from_json_str(&wire.to_string()).is_err());
    }

    #[test]
    fn assert_template_round_trip_and_operator_validation() {
        let assertion = json!({
            "type": "assert", "id": "assert-1",
            "left": { "source": "step-output", "step_id": "meter-read-1", "pointer": "/value" },
            "operator": "greater-than-or-equal",
            "right": { "source": "variable", "variable": "threshold" },
            "message": "Voltage is below minimum."
        });
        let mut wire: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        wire["workflow"]["steps"][1] = json!({"type":"set-variable", "id":"declare-threshold",
            "variable":"threshold", "value":{"source":"literal","value":1}});
        wire["workflow"]["steps"]
            .as_array_mut()
            .unwrap()
            .push(assertion.clone());
        let template = Template::from_json_str(&wire.to_string()).unwrap();
        let serialized: Value = serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
        assert_eq!(serialized["workflow"]["steps"][3], assertion);
        assert!(
            matches!(template.workflow().steps()[3].kind(), StepKind::Assert { condition, message }
            if condition.operator() == ExpressionOperator::GreaterThanOrEqual
                && condition.left() == &ExpressionOperand::StepOutput(StepOutputReference::new(
                    StepId::new("meter-read-1").unwrap(), "/value"))
                && condition.right() == &ExpressionOperand::Variable(VariableId::new("threshold").unwrap())
                && message == "Voltage is below minimum.")
        );
        let test_dir = TestDir::new();
        let path = test_dir.path().join("assert.json");
        template.save_to_file(&path).unwrap();
        assert_eq!(Template::load_from_file(&path).unwrap(), template);

        for (operator, expected) in [
            ("equal", ExpressionOperator::Equal),
            ("not-equal", ExpressionOperator::NotEqual),
        ] {
            wire["workflow"]["steps"][3]["operator"] = json!(operator);
            let template = Template::from_json_str(&wire.to_string()).unwrap();
            let serialized: Value =
                serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
            assert_eq!(serialized["workflow"]["steps"][3]["operator"], operator);
            assert!(
                matches!(template.workflow().steps()[3].kind(), StepKind::Assert { condition, .. }
                if condition.operator() == expected)
            );

            let mut while_wire = wire.clone();
            while_wire["workflow"]["steps"][3] = json!({
                "type": "while", "id": "while-1",
                "left": { "source": "literal", "value": false },
                "operator": operator,
                "right": { "source": "literal", "value": false },
                "max_iterations": 1,
                "steps": []
            });
            let while_template = Template::from_json_str(&while_wire.to_string()).unwrap();
            let serialized: Value =
                serde_json::from_str(&while_template.to_json_string().unwrap()).unwrap();
            assert_eq!(serialized["workflow"]["steps"][3]["operator"], operator);
        }

        wire["workflow"]["steps"][3]["operator"] = json!("add");
        assert!(matches!(
            Template::from_json_str(&wire.to_string()),
            Err(TemplateError::Workflow(
                crate::workflow::WorkflowError::InvalidAssertOperator(_)
            ))
        ));
    }

    #[test]
    fn template_file_round_trip() {
        let test_dir = TestDir::new();
        let path = test_dir.path().join("template.json");
        let original = sample_template();

        original.save_to_file(&path).unwrap();
        let loaded = Template::load_from_file(&path).unwrap();

        assert_eq!(loaded, original);
    }

    #[test]
    fn obsolete_schema_field_and_power_action_are_rejected() {
        let wire = json!({
            "name": "Current format",
            "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": []}
        });
        assert!(Template::from_json_str(&wire.to_string()).is_ok());
        for version in [1, 2, 99] {
            let mut obsolete = wire.clone();
            obsolete["schema_version"] = json!(version);
            assert!(matches!(
                Template::from_json_str(&obsolete.to_string()),
                Err(TemplateError::Json(_))
            ));
        }

        let old_action = json!({
            "name": "Obsolete Power action",
            "tool_instances": [{"id": "power", "tool": "powers", "setup": {}}],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [{
                "type": "tool-action", "id": "set", "target": "power",
                "action": "set-voltage", "arguments": {"channel": 1, "voltage": 5.0}
            }]}
        });
        assert!(Template::from_json_str(&old_action.to_string()).is_err());
    }

    #[test]
    fn duplicate_step_id_is_rejected_from_json() {
        let json = json!({
            "tool_instances": [],
            "name": "Dup",
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
                "steps": [
                    { "id": "wait-1", "type": "wait", "duration_ms": 100 },
                    { "id": "wait-1", "type": "wait", "duration_ms": 200 }
                ]
            }
        })
        .to_string();

        let error = Template::from_json_str(&json).unwrap_err();
        assert!(
            matches!(error, TemplateError::Workflow(_)),
            "unexpected error: {error:?}"
        );
    }

    #[test]
    fn invalid_target_id_is_rejected_from_json() {
        let json = json!({
            "tool_instances": [],
            "name": "Bad tool",
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
                "steps": [
                    {
                        "id": "power-set-1",
                        "type": "tool-action",
                        "target": "Meters-1",
                        "action": "set-output",
                        "arguments": {}
                    }
                ]
            }
        })
        .to_string();

        let error = Template::from_json_str(&json).unwrap_err();
        assert!(
            matches!(error, TemplateError::Json(_)),
            "unexpected error: {error:?}"
        );
    }

    #[test]
    fn draft_empty_workflow_is_allowed() {
        let template = Template::new(
            "Draft".to_owned(),
            Default::default(),
            Workflow::new(Vec::new()).unwrap(),
        )
        .unwrap();
        let json = template.to_json_string().unwrap();
        let restored = Template::from_json_str(&json).unwrap();
        assert_eq!(restored, template);
        assert!(restored.workflow().steps().is_empty());
    }

    #[test]
    fn time_input_sources_round_trip_in_schema_one() {
        for (source, expected) in [
            ("elapsed-time", InputValue::ElapsedTime),
            ("timestamp", InputValue::Timestamp),
        ] {
            let mut wire = json!({
                 "name": "Time inputs", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                    { "type": "set-variable", "id": "set-time", "variable": "time", "value": { "source": source } },
                    { "type": "output", "id": "out", "name": "time", "page": "Results", "value": { "source": source } }
                ] }
            });
            wire["workflow"]["steps"][1]["time_format"] = if source == "elapsed-time" {
                json!({"kind":"elapsed-time", "format":"seconds"})
            } else {
                json!({"kind":"timestamp", "include_date":true, "include_utc_offset":true})
            };
            let template = Template::from_json_str(&wire.to_string()).unwrap();
            for step in template.workflow().steps() {
                match step.kind() {
                    StepKind::SetVariable { value, .. } | StepKind::Output { value, .. } => {
                        assert_eq!(value, &expected)
                    }
                    _ => panic!("unexpected step"),
                }
            }
            let saved = template.to_json_string().unwrap();
            assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), wire);
            assert_eq!(Template::from_json_str(&saved).unwrap(), template);
        }
    }

    #[test]
    fn show_message_round_trips_without_storing_records() {
        let wire = json!({
             "name": "Messages", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                { "type": "output", "id": "iteration", "name": "Iteration", "page": "Results",
                  "value": { "source": "literal", "value": 3000 } },
                { "type": "show-message", "id": "show-message-1", "target": "message-2",
                  "fields": [
                    { "kind": "text", "text": "Iteration: ", "newline": false },
                    { "kind": "output", "step_id": "iteration", "pointer": "", "newline": true }
                ] }
            ] }
        });
        let template = Template::from_json_str(&wire.to_string()).unwrap();

        let StepKind::ShowMessage { target, fields } = template.workflow().steps()[1].kind() else {
            panic!("expected a show-message step")
        };
        assert_eq!(*target, MessageTarget::Message2);
        assert_eq!(fields.len(), 2);
        assert!(matches!(fields[0].kind(), MessageFieldKind::Text(text) if text == "Iteration: "));
        assert!(!fields[0].newline());
        assert!(
            matches!(fields[1].kind(), MessageFieldKind::Output(reference)
            if reference.step_id().as_str() == "iteration" && reference.pointer().is_empty())
        );
        assert!(fields[1].newline());

        // The canonical save is byte-identical and reloads to an equal template.
        let saved = template.to_json_string().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&saved).unwrap(), wire);
        assert_eq!(Template::from_json_str(&saved).unwrap(), template);

        // A reference to a later step is rejected by the shared validation.
        let invalid = json!({
             "name": "Messages", "tool_instances": [],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [
                { "type": "show-message", "id": "show-message-1", "target": "message-1",
                  "fields": [ { "kind": "output", "step_id": "later", "pointer": "", "newline": false } ] },
                { "type": "output", "id": "later", "name": "Later", "page": "Results",
                  "value": { "source": "literal", "value": 1 } }
            ] }
        });
        assert!(matches!(
            Template::from_json_str(&invalid.to_string()),
            Err(TemplateError::Workflow(
                WorkflowError::InvalidStepOutputReference { .. }
            ))
        ));
    }

    #[test]
    fn output_requires_name_and_page_and_round_trips_them() {
        let output = json!({
            "type": "output", "id": "out", "name": "Voltage", "page": "Measurements",
            "value": { "source": "literal", "value": 3.3 }
        });
        let template_wire = |output: Value| {
            json!({
                 "name": "Required Output fields", "tool_instances": [],
                "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [output] }
            })
        };

        let template = Template::from_json_str(&template_wire(output.clone()).to_string()).unwrap();
        let saved: Value = serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
        assert_eq!(saved["workflow"]["steps"][0], output);

        for field in ["name", "page"] {
            let mut missing = output.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(matches!(
                Template::from_json_str(&template_wire(missing).to_string()),
                Err(TemplateError::Json(_))
            ));
        }
    }

    #[test]
    fn dataflow_template_round_trip_preserves_domain_and_wire_shape() {
        let variable = VariableId::new("x").unwrap();
        let step_id = StepId::new("set-x").unwrap();
        let workflow = Workflow::new(vec![
            Step::new(
                step_id.clone(),
                StepKind::SetVariable {
                    variable: variable.clone(),
                    value: InputValue::Literal(json!(5.0)),
                },
            ),
            Step::new(
                StepId::new("output-variable").unwrap(),
                StepKind::Output {
                    name: "output-2".to_owned(),
                    value: InputValue::Variable(variable),
                },
            ),
            Step::new(
                StepId::new("output-step").unwrap(),
                StepKind::Output {
                    name: "output-3".to_owned(),
                    value: InputValue::StepOutput(StepOutputReference::new(step_id, "")),
                },
            ),
        ])
        .unwrap();
        let original = Template::new("Dataflow".to_owned(), Default::default(), workflow).unwrap();
        let json = original.to_json_string().unwrap();
        let value: Value = serde_json::from_str(&json).unwrap();
        let steps = &value["workflow"]["steps"];
        assert_eq!(steps[0]["type"], "set-variable");
        assert_eq!(steps[0]["value"]["source"], "literal");
        assert_eq!(steps[1]["value"]["source"], "variable");
        assert_eq!(steps[2]["type"], "output");
        assert_eq!(steps[2]["value"]["source"], "step-output");
        assert_eq!(steps[2]["value"]["step_id"], "set-x");
        assert_eq!(steps[2]["value"]["pointer"], "");
        assert_eq!(Template::from_json_str(&json).unwrap(), original);
    }

    #[test]
    fn invalid_variable_id_is_rejected_from_json() {
        let json = json!({
            "tool_instances": [],
            "name": "Invalid variable",
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [{
                "type": "set-variable", "id": "set-x", "variable": "Bad_Name",
                "value": { "source": "literal", "value": 5.0 }
            }] }
        })
        .to_string();
        let error = Template::from_json_str(&json).unwrap_err();
        assert!(error.to_string().contains("invalid variable ID"));
        assert!(
            matches!(error, TemplateError::InvalidVariableId { value, .. } if value == "Bad_Name")
        );
    }

    #[test]
    fn expression_dataflow_json_and_file_round_trip() {
        let original = Template::new(
            "Double x".to_owned(),
            Default::default(),
            Workflow::new(vec![
                Step::new(
                    StepId::new("set-x").unwrap(),
                    StepKind::SetVariable {
                        variable: VariableId::new("x").unwrap(),
                        value: InputValue::Literal(json!(5)),
                    },
                ),
                Step::new(
                    StepId::new("set-doubled").unwrap(),
                    StepKind::SetVariable {
                        variable: VariableId::new("doubled").unwrap(),
                        value: InputValue::Expression(Expression::new(
                            ExpressionOperand::Variable(VariableId::new("x").unwrap()),
                            ExpressionOperator::Multiply,
                            ExpressionOperand::Literal(json!(2)),
                        )),
                    },
                ),
                Step::new(
                    StepId::new("output-doubled").unwrap(),
                    StepKind::Output {
                        name: "output-4".to_owned(),
                        value: InputValue::Variable(VariableId::new("doubled").unwrap()),
                    },
                ),
            ])
            .unwrap(),
        )
        .unwrap();
        let json = original.to_json_string().unwrap();
        let wire: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(
            wire["workflow"]["steps"][1]["value"],
            json!({
                "source": "expression",
                "left": { "source": "variable", "variable": "x" },
                "operator": "multiply",
                "right": { "source": "literal", "value": 2 }
            })
        );
        assert_eq!(Template::from_json_str(&json).unwrap(), original);

        let test_dir = TestDir::new();
        let path = test_dir.path().join("expression.json");
        original.save_to_file(&path).unwrap();
        assert_eq!(Template::load_from_file(&path).unwrap(), original);
    }

    #[test]
    fn expression_template_round_trip_preserves_domain_and_wire_shape() {
        let cases = [
            (
                ExpressionOperand::Variable(VariableId::new("x").unwrap()),
                ExpressionOperand::Literal(json!(2)),
                json!({ "source": "variable", "variable": "x" }),
                json!({ "source": "literal", "value": 2 }),
            ),
            (
                ExpressionOperand::StepOutput(StepOutputReference::new(
                    StepId::new("measurement").unwrap(),
                    "/value",
                )),
                ExpressionOperand::Variable(VariableId::new("threshold").unwrap()),
                json!({ "source": "step-output", "step_id": "measurement", "pointer": "/value" }),
                json!({ "source": "variable", "variable": "threshold" }),
            ),
        ];
        for (operator, name) in [
            (ExpressionOperator::Add, "add"),
            (ExpressionOperator::Subtract, "subtract"),
            (ExpressionOperator::Multiply, "multiply"),
            (ExpressionOperator::Divide, "divide"),
            (ExpressionOperator::GreaterThan, "greater-than"),
            (
                ExpressionOperator::GreaterThanOrEqual,
                "greater-than-or-equal",
            ),
            (ExpressionOperator::LessThan, "less-than"),
            (ExpressionOperator::LessThanOrEqual, "less-than-or-equal"),
        ] {
            for (left, right, left_wire, right_wire) in &cases {
                let original = Template::new(
                    "Expression".to_owned(),
                    Default::default(),
                    Workflow::new(vec![
                        Step::new(
                            StepId::new("declare-x").unwrap(),
                            StepKind::SetVariable {
                                variable: VariableId::new("x").unwrap(),
                                value: InputValue::Literal(json!(1)),
                            },
                        ),
                        Step::new(
                            StepId::new("declare-threshold").unwrap(),
                            StepKind::SetVariable {
                                variable: VariableId::new("threshold").unwrap(),
                                value: InputValue::Literal(json!(2)),
                            },
                        ),
                        Step::new(
                            StepId::new("measurement").unwrap(),
                            StepKind::Output {
                                name: "output-5".to_owned(),
                                value: InputValue::Literal(json!({ "value": 3 })),
                            },
                        ),
                        Step::new(
                            StepId::new("output-expression").unwrap(),
                            StepKind::Output {
                                name: "output-6".to_owned(),
                                value: InputValue::Expression(Expression::new(
                                    left.clone(),
                                    operator,
                                    right.clone(),
                                )),
                            },
                        ),
                    ])
                    .unwrap(),
                )
                .unwrap();
                let json = original.to_json_string().unwrap();
                let wire: Value = serde_json::from_str(&json).unwrap();
                assert_eq!(
                    wire["workflow"]["steps"][3]["value"],
                    json!({
                        "source": "expression", "left": left_wire,
                        "operator": name, "right": right_wire,
                    })
                );
                assert_eq!(Template::from_json_str(&json).unwrap(), original);
            }
        }
    }

    #[test]
    fn instance_counts_round_trip_and_invalid_references_are_rejected() {
        let sample = sample_template();
        let mut meters = sample.tool_instances()[0].clone();
        meters.id = ToolInstanceId::new("meters-2").unwrap();
        let ToolSetup::Meters(setup) = &mut meters.setup else {
            unreachable!()
        };
        setup.nplc = 0.2;
        for instances in [
            vec![],
            vec![sample.tool_instances()[0].clone()],
            vec![sample.tool_instances()[0].clone(), meters],
        ] {
            let template = Template::new(
                "Instances".to_owned(),
                instances,
                Workflow::new(vec![]).unwrap(),
            )
            .unwrap();
            assert_eq!(
                Template::from_json_str(&template.to_json_string().unwrap()).unwrap(),
                template
            );
        }
        let duplicate = vec![sample.tool_instances()[0].clone(); 2];
        assert!(
            Template::new(
                "Duplicate".to_owned(),
                duplicate,
                Workflow::new(vec![]).unwrap()
            )
            .unwrap_err()
            .to_string()
            .contains("duplicate tool instance ID")
        );
        assert!(
            Template::new(
                "Missing target".to_owned(),
                vec![],
                sample.workflow().clone()
            )
            .unwrap_err()
            .to_string()
            .contains("unknown tool instance target")
        );
        let mut wire: Value = serde_json::from_str(&sample.to_json_string().unwrap()).unwrap();
        wire["tool_instances"][1]["id"] = json!("meters-1");
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains("duplicate tool instance ID")
        );
        wire["tool_instances"][1]["id"] = json!("powers-1");
        wire["workflow"]["steps"][0]["target"] = json!("absent-1");
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains("unknown tool instance target")
        );
    }

    #[test]
    fn for_template_round_trip_and_recursive_tool_validation() {
        let workflow = Workflow::new(vec![Step::new(
            StepId::new("sweep").unwrap(),
            StepKind::For {
                variable: VariableId::new("voltage").unwrap(),
                range: NumericRange::new(
                    0.into(),
                    rust_decimal::Decimal::new(3, 1),
                    rust_decimal::Decimal::new(1, 1),
                )
                .unwrap(),
                body: vec![
                    Step::new(
                        StepId::new("measure").unwrap(),
                        StepKind::ToolAction {
                            target: ToolInstanceId::new("meters-1").unwrap(),
                            action: ActionId::new("measure").unwrap(),
                            arguments: json!({}),
                            bindings: [(
                                "voltage".to_owned(),
                                InputValue::Variable(VariableId::new("voltage").unwrap()),
                            )]
                            .into(),
                        },
                    ),
                    Step::new(
                        StepId::new("output").unwrap(),
                        StepKind::Output {
                            name: "voltage".to_owned(),
                            value: InputValue::Variable(VariableId::new("voltage").unwrap()),
                        },
                    ),
                ],
            },
        )])
        .unwrap();
        let instances = vec![sample_template().tool_instances()[0].clone()];
        let template = Template::new("For".to_owned(), instances, workflow).unwrap();
        let wire: Value = serde_json::from_str(&template.to_json_string().unwrap()).unwrap();
        assert_eq!(wire["workflow"]["steps"][0]["type"], "for");
        assert_eq!(
            wire["workflow"]["steps"][0]["range"],
            json!({"start": "0", "stop": "0.3", "step": "0.1"})
        );
        let parsed = Template::from_json_str(&wire.to_string()).unwrap();
        let reparsed = Template::from_json_str(&parsed.to_json_string().unwrap()).unwrap();
        assert_eq!(parsed, reparsed);
        let StepKind::For { range, .. } = reparsed.workflow().steps()[0].kind() else {
            panic!("expected For")
        };
        assert_eq!(range.iteration_count(), 4);
        for index in 0..4 {
            assert_eq!(
                range.value_at(index),
                Some(rust_decimal::Decimal::new(index as i64, 1))
            );
        }
        assert_eq!(range.value_at(4), None);
        assert_eq!(
            Template::from_json_str(&wire.to_string()).unwrap(),
            template
        );
        assert_eq!(
            template.referenced_tool_instances()[0].id.as_str(),
            "meters-1"
        );
    }

    #[test]
    fn for_template_rejects_unknown_recursive_tool_target() {
        let mut wire: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        wire["workflow"]["steps"] = json!([{
            "type": "for",
            "id": "sweep",
            "variable": "voltage",
            "range": {"start": "1", "stop": "2", "step": "1"},
            "steps": [{
                "type": "tool-action",
                "id": "measure",
                "target": "missing-instance",
                "action": "measure",
                "arguments": {}
            }]
        }]);

        let error = Template::from_json_str(&wire.to_string()).unwrap_err();
        assert!(error.to_string().contains("unknown tool instance target"));
        assert!(error.to_string().contains("missing-instance"));
    }

    #[test]
    fn scopes_single_wait_template_accepts_only_fixed_time_arguments() {
        let mut wire = json!({
            "name": "Scope Single Wait",
            "tool_instances": [{"id":"scope","tool":"scopes","setup":{}}],
            "workflow":{"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
                "steps":[{"type":"tool-action","id":"wait-trigger","target":"scope",
                          "action":"single-wait","arguments":{}}]}
        });
        for args in [
            json!({}),
            json!({"trigger_timeout_ms": 5000}),
            json!({"trigger_timeout_ms": 8000, "trigger_poll_interval_ms": 100}),
            json!({"trigger_timeout_ms": 100, "trigger_poll_interval_ms": 100}),
        ] {
            wire["workflow"]["steps"][0]["arguments"] = args;
            let parsed = Template::from_json_str(&wire.to_string()).unwrap();
            assert_eq!(
                Template::from_json_str(&parsed.to_json_string().unwrap()).unwrap(),
                parsed
            );
        }
        for args in [
            json!({"trigger_timeout_ms": 0}),
            json!({"trigger_timeout_ms": -1}),
            json!({"trigger_timeout_ms": 10.5}),
            json!({"trigger_timeout_ms": "5000"}),
            json!({"trigger_poll_interval_ms": 0}),
            json!({"trigger_poll_interval_ms": 6000}),
            json!({"force_trigger_on_timeout": false}),
            json!({"extra": true}),
        ] {
            wire["workflow"]["steps"][0]["arguments"] = args.clone();
            assert!(
                Template::from_json_str(&wire.to_string()).is_err(),
                "{args}"
            );
        }
        wire["workflow"]["steps"][0]["arguments"] = json!({});
        for source in [
            json!({"source":"literal","value":5000}),
            json!({"source":"variable","variable":"delay"}),
        ] {
            wire["workflow"]["steps"][0]["bindings"] = json!({"trigger_timeout_ms":source});
            assert!(Template::from_json_str(&wire.to_string()).is_err());
        }
    }

    #[test]
    fn scopes_autoscale_template_requires_only_valid_fixed_optional_parameters() {
        let mut wire = json!({
            "name": "Scope AutoScale",
            "tool_instances": [{"id": "scope-1", "tool": "scopes", "setup": {}}],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [{"type": "tool-action", "id": "autoscale-1",
                "target": "scope-1", "action": "autoscale", "arguments": {}}]}
        });
        for args in [
            json!({}),
            json!({"source_channel":[1,2]}),
            json!({"acquire_mode":"current","channels":"all"}),
            json!({"source_channel":[1,2],"acquire_mode":"normal","channels":"displayed"}),
        ] {
            wire["workflow"]["steps"][0]["arguments"] = args.clone();
            let parsed = Template::from_json_str(&wire.to_string()).unwrap();
            let roundtrip = Template::from_json_str(&parsed.to_json_string().unwrap()).unwrap();
            assert_eq!(parsed, roundtrip);
        }
        for (args, field) in [
            (json!({"source_channel":[]}), "source_channel"),
            (json!({"source_channel":[1,1]}), "source_channel"),
            (json!({"source_channel":[0]}), "source_channel"),
            (json!({"source_channel":["1"]}), "source_channel"),
            (json!({"source_channel":[1.5]}), "source_channel"),
            (json!({"acquire_mode":"average"}), "acquire_mode"),
            (json!({"channels":"both"}), "channels"),
            (json!({"channels":null}), "channels"),
            (json!({"extra":true}), "extra"),
        ] {
            wire["workflow"]["steps"][0]["arguments"] = args;
            let error = Template::from_json_str(&wire.to_string()).unwrap_err();
            assert!(error.to_string().contains(field), "{error}");
        }
        wire["workflow"]["steps"][0]["arguments"] = json!({});
        wire["workflow"]["steps"][0]["bindings"] =
            json!({"channels":{"source":"literal","value":"all"}});
        assert!(
            Template::from_json_str(&wire.to_string())
                .unwrap_err()
                .to_string()
                .contains("bindings")
        );
    }

    #[test]
    fn serial_foreground_template_accepts_four_actions_not_run_sequence() {
        let mut wire = json!({
             "name": "Serial",
            "tool_instances": [{ "id": "serial-1", "tool": "serial",
                "setup": {"transport":"serial", "baud": 115200}}],
            "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},"steps": [{ "type": "tool-action", "id": "send",
                "target": "serial-1", "action": "send",
                "arguments": {"tx_format": "hex-byte", "tx_value": 4660}}]}
        });
        assert!(Template::from_json_str(&wire.to_string()).is_ok());
        wire["workflow"]["steps"][0]["arguments"]["tx_value"] = json!(1.5);
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["arguments"]["tx_value"] = json!(4660);
        wire["workflow"]["steps"][0]["action"] = json!("run-sequence");
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["action"] = json!("send");
        wire["workflow"]["steps"] = json!([
            {"type":"set-variable","id":"source","variable":"x",
                "value":{"source":"literal","value":4660}},
            {"type":"tool-action","id":"send","target":"serial-1","action":"send",
                "arguments":{"tx_format":"hex-byte","tx_value":0},
                "bindings":{"tx_value":{"source":"variable","variable":"x"}}},
            {"type":"tool-action","id":"receive","target":"serial-1","action":"receive",
                "arguments":{"max_bytes":128}},
            {"type":"tool-action","id":"query","target":"serial-1","action":"query",
                "arguments":{"tx_format":"text","tx_value":"END",
                    "delimiter_format":"hex","delimiter_value":"0D0A",
                    "max_bytes":128}},
            {"type":"tool-action","id":"file","target":"serial-1","action":"send-file",
                "arguments":{"path":""}}
        ]);
        assert!(Template::from_json_str(&wire.to_string()).is_ok());

        // Hex Byte can determine a comparison's Boolean result (and a
        // non-numeric literal operand) is invalid before launching a Worker.
        wire["workflow"]["steps"] = json!([{
            "type":"tool-action","id":"send","target":"serial-1","action":"send",
            "arguments":{"tx_format":"hex-byte","tx_value":0},
            "bindings":{"tx_value":{"source":"expression",
                "left":{"source":"literal","value":2},
                "operator":"greater-than",
                "right":{"source":"literal","value":1}}}
        }]);
        assert!(Template::from_json_str(&wire.to_string()).is_err());
        wire["workflow"]["steps"][0]["bindings"]["tx_value"]["operator"] = json!("add");
        assert!(Template::from_json_str(&wire.to_string()).is_ok());
        wire["workflow"]["steps"][0]["bindings"]["tx_value"]["left"]["value"] = json!("bad");
        assert!(Template::from_json_str(&wire.to_string()).is_err());
    }

    #[test]
    fn for_template_requires_exact_decimal_strings() {
        let mut wire: Value =
            serde_json::from_str(&sample_template().to_json_string().unwrap()).unwrap();
        wire["workflow"]["steps"] = json!([{
            "type": "for", "id": "sweep", "variable": "voltage",
            "range": {"start": "0", "stop": "0.3", "step": "0.1"}, "steps": []
        }]);
        for field in ["start", "stop", "step"] {
            let original = wire["workflow"]["steps"][0]["range"][field].clone();
            for invalid in [
                json!(0.1),
                json!("invalid"),
                json!("0.00000000000000000000000000001"),
                json!("79228162514264337593543950336"),
            ] {
                wire["workflow"]["steps"][0]["range"][field] = invalid;
                assert!(Template::from_json_str(&wire.to_string()).is_err());
            }
            wire["workflow"]["steps"][0]["range"][field] = original;
        }
    }
}
