use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fmt,
};

use rust_decimal::Decimal;
use serde_json::Value;

use crate::tool_instance::ToolInstanceId;

/// A validated, stable identifier for a workflow step.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct StepId(String);

impl StepId {
    /// Creates a step ID from a lowercase kebab-case string.
    pub fn new(value: impl AsRef<str>) -> Result<Self, InvalidStepId> {
        let value = value.as_ref();

        if is_valid_identifier(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidStepId)
        }
    }

    /// Returns the step ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for StepId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The supplied value is not a valid step ID.
#[derive(Debug)]
pub struct InvalidStepId;

impl fmt::Display for InvalidStepId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("step ID must match [a-z0-9]+(-[a-z0-9]+)*")
    }
}

impl Error for InvalidStepId {}

/// A validated identifier for a tool action.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ActionId(String);

impl ActionId {
    /// Creates an action ID from a lowercase kebab-case string.
    pub fn new(value: impl AsRef<str>) -> Result<Self, InvalidActionId> {
        let value = value.as_ref();

        if is_valid_identifier(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidActionId)
        }
    }

    /// Returns the action ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ActionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The supplied value is not a valid action ID.
#[derive(Debug)]
pub struct InvalidActionId;

impl fmt::Display for InvalidActionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("action ID must match [a-z0-9]+(-[a-z0-9]+)*")
    }
}

impl Error for InvalidActionId {}

/// A validated identifier for a workflow variable.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct VariableId(String);

impl VariableId {
    /// Creates a variable ID from a lowercase kebab-case string.
    pub fn new(value: impl AsRef<str>) -> Result<Self, InvalidVariableId> {
        let value = value.as_ref();

        if is_valid_identifier(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidVariableId)
        }
    }

    /// Returns the variable ID as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VariableId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// The supplied value is not a valid variable ID.
#[derive(Debug)]
pub struct InvalidVariableId;

impl fmt::Display for InvalidVariableId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("variable ID must match [a-z0-9]+(-[a-z0-9]+)*")
    }
}

impl Error for InvalidVariableId {}

/// A reference to a value produced by a workflow step.
#[derive(Clone, Debug, PartialEq)]
pub struct StepOutputReference {
    step_id: StepId,
    pointer: String,
}

impl StepOutputReference {
    /// Creates a step output reference using JSON Pointer semantics.
    pub fn new(step_id: StepId, pointer: impl Into<String>) -> Self {
        Self {
            step_id,
            pointer: pointer.into(),
        }
    }

    /// Returns the referenced step ID.
    pub fn step_id(&self) -> &StepId {
        &self.step_id
    }

    /// Returns the JSON Pointer into the step output.
    pub fn pointer(&self) -> &str {
        &self.pointer
    }
}

/// A workflow input value and its source.
#[derive(Clone, Debug, PartialEq)]
pub enum InputValue {
    ElapsedTime,
    Timestamp,
    Literal(Value),
    Variable(VariableId),
    StepOutput(StepOutputReference),
    Expression(Expression),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expression {
    left: ExpressionOperand,
    operator: ExpressionOperator,
    right: Option<ExpressionOperand>,
}

impl Expression {
    pub fn new(
        left: ExpressionOperand,
        operator: ExpressionOperator,
        right: ExpressionOperand,
    ) -> Self {
        Self {
            left,
            operator,
            right: Some(right),
        }
    }

    pub fn unary(operand: ExpressionOperand, operator: ExpressionOperator) -> Self {
        Self {
            left: operand,
            operator,
            right: None,
        }
    }

    pub fn left(&self) -> &ExpressionOperand {
        &self.left
    }

    pub fn operator(&self) -> ExpressionOperator {
        self.operator
    }

    pub fn right(&self) -> &ExpressionOperand {
        self.right
            .as_ref()
            .expect("binary expression requires a right operand")
    }

    pub fn right_operand(&self) -> Option<&ExpressionOperand> {
        self.right.as_ref()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExpressionOperand {
    Literal(Value),
    Variable(VariableId),
    StepOutput(StepOutputReference),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExpressionOperator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Round,
    Floor,
    Ceil,
    Trunc,
    Equal,
    NotEqual,
    GreaterThan,
    GreaterThanOrEqual,
    LessThan,
    LessThanOrEqual,
}

impl ExpressionOperator {
    pub fn is_unary(self) -> bool {
        matches!(self, Self::Round | Self::Floor | Self::Ceil | Self::Trunc)
    }

    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Equal
                | Self::NotEqual
                | Self::GreaterThan
                | Self::GreaterThanOrEqual
                | Self::LessThan
                | Self::LessThanOrEqual
        )
    }
}

/// A single step in a workflow.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    id: StepId,
    kind: StepKind,
    output_page: String,
    output_time_format: Option<crate::output_time::OutputTimeFormat>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumericRange {
    start: Decimal,
    stop: Decimal,
    step: Decimal,
    count: usize,
    scaled_start: i128,
    scaled_step: i128,
    scale: u32,
}

impl NumericRange {
    /// Requires the normalized inputs to fit Decimal at a common scale.
    pub fn new(start: Decimal, stop: Decimal, step: Decimal) -> Result<Self, NumericRangeError> {
        if step.is_zero() {
            return Err(NumericRangeError::ZeroStep);
        }
        if start < stop && step.is_sign_negative() || start > stop && step.is_sign_positive() {
            return Err(NumericRangeError::WrongDirection);
        }
        let (start, stop, step) = (start.normalize(), stop.normalize(), step.normalize());
        if start == stop {
            return Ok(Self {
                start,
                stop,
                step,
                count: 1,
                scaled_start: start.mantissa(),
                scaled_step: 0,
                scale: start.scale(),
            });
        }
        let scale = start.scale().max(stop.scale()).max(step.scale());
        let scaled = |value: Decimal| {
            value
                .mantissa()
                .checked_mul(10_i128.pow(scale - value.scale()))
                .filter(|value| value.abs() <= Decimal::MAX.mantissa())
                .ok_or(NumericRangeError::Unrepresentable)
        };
        let scaled_start = scaled(start)?;
        let scaled_stop = scaled(stop)?;
        let scaled_step = scaled(step)?;
        // 96-bit coefficients leave room in i128 for the exact signed span.
        let intervals = (scaled_stop - scaled_start).abs() / scaled_step.abs();
        let intervals = usize::try_from(intervals).map_err(|_| NumericRangeError::CountOverflow)?;
        let count = intervals
            .checked_add(1)
            .ok_or(NumericRangeError::CountOverflow)?;
        Ok(Self {
            start,
            stop,
            step,
            count,
            scaled_start,
            scaled_step,
            scale,
        })
    }
    pub fn start(&self) -> Decimal {
        self.start
    }
    pub fn stop(&self) -> Decimal {
        self.stop
    }
    pub fn step(&self) -> Decimal {
        self.step
    }
    pub fn iteration_count(&self) -> usize {
        self.count
    }

    /// Returns an exact grid value, or None when index is outside the range.
    pub fn value_at(&self, index: usize) -> Option<Decimal> {
        if index >= self.count {
            return None;
        }
        // Construction bounds the product by the span and the sum by the endpoints.
        Some(Decimal::from_i128_with_scale(
            self.scaled_start + self.scaled_step * index as i128,
            self.scale,
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NumericRangeError {
    Unrepresentable,
    ZeroStep,
    WrongDirection,
    CountOverflow,
}

impl fmt::Display for NumericRangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unrepresentable => {
                "range values cannot be represented exactly at a common decimal scale"
            }
            Self::ZeroStep => "range step must not be zero",
            Self::WrongDirection => "range step has the wrong direction",
            Self::CountOverflow => "range iteration count does not fit in usize",
        })
    }
}
impl Error for NumericRangeError {}

impl Step {
    /// Creates a workflow step.
    pub fn new(id: StepId, kind: StepKind) -> Self {
        use crate::output_time::{ElapsedTimeFormat, OutputTimeFormat};
        let output_time_format = match &kind {
            StepKind::Output {
                value: InputValue::ElapsedTime,
                ..
            } => Some(OutputTimeFormat::ElapsedTime {
                format: ElapsedTimeFormat::Seconds,
            }),
            StepKind::Output {
                value: InputValue::Timestamp,
                ..
            } => Some(OutputTimeFormat::Timestamp {
                include_date: true,
                include_utc_offset: true,
            }),
            _ => None,
        };
        Self {
            id,
            kind,
            output_time_format,
            output_page: "Results".to_owned(),
        }
    }

    pub fn with_output_page(mut self, name: impl Into<String>) -> Self {
        self.output_page = name.into();
        self
    }

    pub fn with_output_time_format(
        mut self,
        format: Option<crate::output_time::OutputTimeFormat>,
    ) -> Self {
        self.output_time_format = format;
        self
    }

    pub fn output_time_format(&self) -> Option<crate::output_time::OutputTimeFormat> {
        self.output_time_format
    }

    pub fn output_page(&self) -> &str {
        &self.output_page
    }

    /// Returns the stable step ID.
    pub fn id(&self) -> &StepId {
        &self.id
    }

    /// Returns the step kind and its data.
    pub fn kind(&self) -> &StepKind {
        &self.kind
    }
}

/// The behavior represented by a workflow step.
#[derive(Clone, Debug, PartialEq)]
pub enum StepKind {
    Interaction {
        background_id: String,
        operation: crate::interaction::InteractionOperation,
        timeout_ms: Option<u64>,
    },
    Background {
        background_id: String,
        action: crate::background::BackgroundAction,
        capture: bool,
    },
    Assert {
        condition: Expression,
        message: String,
    },
    SetVariable {
        variable: VariableId,
        value: InputValue,
    },
    StringProcess {
        operation: crate::data_processing::StringOperation,
        arguments: BTreeMap<String, ExpressionOperand>,
    },
    ByteProcess {
        operation: crate::data_processing::ByteOperation,
        arguments: BTreeMap<String, ExpressionOperand>,
    },
    ArrayProcess {
        operation: crate::data_processing::ArrayOperation,
        arguments: BTreeMap<String, ExpressionOperand>,
    },
    Output {
        name: String,
        value: InputValue,
    },
    Wait {
        duration_ms: u64,
    },
    ToolAction {
        target: ToolInstanceId,
        action: ActionId,
        arguments: Value,
        /// Top-level inputs resolved at runtime, overriding literal arguments.
        bindings: BTreeMap<String, InputValue>,
    },
    While {
        condition: Expression,
        max_iterations: Option<usize>,
        body: Vec<Step>,
    },
    If {
        condition: Expression,
        then_steps: Vec<Step>,
        else_steps: Vec<Step>,
    },
    For {
        variable: VariableId,
        range: NumericRange,
        body: Vec<Step>,
    },
    ShowMessage {
        target: MessageTarget,
        fields: Vec<MessageField>,
    },
}

/// One of the three independent Messages Panel tabs.
#[derive(
    Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize,
)]
pub enum MessageTarget {
    #[serde(rename = "message-1")]
    Message1,
    #[serde(rename = "message-2")]
    Message2,
    #[serde(rename = "message-3")]
    Message3,
}

impl MessageTarget {
    /// Returns the zero-based index used to key stored message buffers.
    pub fn index(self) -> usize {
        match self {
            Self::Message1 => 0,
            Self::Message2 => 1,
            Self::Message3 => 2,
        }
    }

    /// All targets in display order.
    pub const ALL: [Self; 3] = [Self::Message1, Self::Message2, Self::Message3];
}

/// A Show Message step allows at least one and at most ten fields.
pub const MAX_MESSAGE_FIELDS: usize = 10;
/// A Show Message String field allows at most 256 Unicode characters.
pub const MAX_MESSAGE_TEXT_CHARS: usize = 256;
/// One produced message is bounded so a long scalar Output cannot grow the buffer without limit.
pub const MAX_MESSAGE_CHARS: usize = 4_096;
/// Appended when a message is shortened by `MAX_MESSAGE_CHARS`.
pub const MESSAGE_TRUNCATION_MARKER: &str = "…[truncated]";

/// One concatenated segment of a Show Message step.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageField {
    kind: MessageFieldKind,
    newline: bool,
}

impl MessageField {
    /// Creates a literal text field.
    pub fn text(value: impl Into<String>, newline: bool) -> Self {
        Self {
            kind: MessageFieldKind::Text(value.into()),
            newline,
        }
    }

    /// Creates a field that displays one earlier Output step value.
    pub fn output(reference: StepOutputReference, newline: bool) -> Self {
        Self {
            kind: MessageFieldKind::Output(reference),
            newline,
        }
    }

    pub fn kind(&self) -> &MessageFieldKind {
        &self.kind
    }

    /// Whether a newline follows this field. Ignored on the last field.
    pub fn newline(&self) -> bool {
        self.newline
    }
}

/// The value source of one Show Message field.
#[derive(Clone, Debug, PartialEq)]
pub enum MessageFieldKind {
    /// User-entered text.
    Text(String),
    /// A single scalar value from an earlier Output step.
    Output(StepOutputReference),
}

/// One independent dataset, bound to a complete lexical loop path.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputPage {
    name: String,
    row_scope: Vec<StepId>,
    headers: Vec<String>,
    time_formats: Vec<Option<crate::output_time::OutputTimeFormat>>,
}

impl OutputPage {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn row_scope(&self) -> &[StepId] {
        &self.row_scope
    }
    pub fn time_formats(&self) -> &[Option<crate::output_time::OutputTimeFormat>] {
        &self.time_formats
    }

    pub fn headers(&self) -> &[String] {
        &self.headers
    }
}

/// Page names are also CSV file stems and Excel worksheet names.
pub fn validate_page_name(name: &str) -> Result<(), String> {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        });
    if name.trim().is_empty()
        || name != name.trim()
        || name.chars().count() > 31
        || name.ends_with('.')
        || name.starts_with('\'')
        || name.ends_with('\'')
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*[]"#.contains(c))
        || reserved
        || name.eq_ignore_ascii_case("History")
    {
        return Err(format!(
            "Invalid Page name {name:?}: use 1-31 characters safe for CSV filenames and Excel worksheets"
        ));
    }
    Ok(())
}

/// An ordered collection of top-level workflow steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Workflow {
    interaction: crate::interaction::InteractionSettings,
    steps: Vec<Step>,
    pages: Vec<OutputPage>,
}

impl Workflow {
    /// Creates a workflow with unique IDs and references only to earlier steps.
    pub fn new(steps: Vec<Step>) -> Result<Self, WorkflowError> {
        let mut seen = HashSet::new();
        let mut output_names = HashSet::new();
        let mut pages = Vec::<OutputPage>::new();
        /// Steps visible to the current lexical scope, tracked per kind.
        #[derive(Default)]
        struct Visible {
            all: HashSet<StepId>,
            outputs: HashSet<StepId>,
            variables: HashSet<VariableId>,
            depth: usize,
        }

        fn validate_steps(
            steps: &[Step],
            seen: &mut HashSet<StepId>,
            output_names: &mut HashSet<String>,
            available: &Visible,
            path: &[StepId],
            variables: &[VariableId],
            pages: &mut Vec<OutputPage>,
        ) -> Result<(), WorkflowError> {
            let mut prior = available.all.clone();
            let mut prior_outputs = available.outputs.clone();
            let mut prior_variables = available.variables.clone();
            for step in steps {
                if !seen.insert(step.id().clone()) {
                    return Err(WorkflowError::DuplicateStepId(step.id().clone()));
                }
                let validate_input = |input: &InputValue| -> Result<(), WorkflowError> {
                    let check = |r: &StepOutputReference| {
                        if prior.contains(r.step_id()) {
                            Ok(())
                        } else {
                            Err(WorkflowError::InvalidStepOutputReference {
                                step_id: step.id().clone(),
                                target: r.step_id().clone(),
                            })
                        }
                    };
                    let check_variable = |variable: &VariableId| {
                        if prior_variables.contains(variable) {
                            Ok(())
                        } else {
                            Err(WorkflowError::InvalidVariableReference {
                                step_id: step.id().clone(),
                                variable: variable.clone(),
                            })
                        }
                    };
                    match input {
                        InputValue::StepOutput(r) => check(r),
                        InputValue::Variable(variable) => check_variable(variable),
                        InputValue::Expression(e) => {
                            for o in std::iter::once(e.left()).chain(e.right_operand()) {
                                match o {
                                    ExpressionOperand::StepOutput(r) => check(r)?,
                                    ExpressionOperand::Variable(variable) => {
                                        check_variable(variable)?
                                    }
                                    ExpressionOperand::Literal(_) => {}
                                }
                            }
                            Ok(())
                        }
                        _ => Ok(()),
                    }
                };
                let validate_process = |required: &[&str],
                                        arguments: &BTreeMap<String, ExpressionOperand>|
                 -> Result<(), WorkflowError> {
                    crate::data_processing::validate_parameters(required, arguments).map_err(
                        |message| WorkflowError::InvalidProcessParameters {
                            step_id: step.id().clone(),
                            message,
                        },
                    )?;
                    for operand in arguments.values() {
                        let input = match operand {
                            ExpressionOperand::Literal(_) => continue,
                            ExpressionOperand::Variable(variable) => {
                                InputValue::Variable(variable.clone())
                            }
                            ExpressionOperand::StepOutput(reference) => {
                                InputValue::StepOutput(reference.clone())
                            }
                        };
                        validate_input(&input)?;
                    }
                    Ok(())
                };
                match step.kind() {
                    StepKind::For { body, .. } | StepKind::While { body, .. } => {
                        if available.depth >= 8 {
                            return Err(WorkflowError::NestedLoop(step.id().clone()));
                        }
                        let mut child_variables = variables.to_vec();
                        let mut child_available_variables = prior_variables.clone();
                        if let StepKind::For { variable, .. } = step.kind() {
                            child_variables.push(variable.clone());
                            child_available_variables.insert(variable.clone());
                        }
                        if let StepKind::While {
                            condition,
                            max_iterations,
                            ..
                        } = step.kind()
                        {
                            if !condition.operator().is_comparison() {
                                return Err(WorkflowError::InvalidWhileOperator(step.id().clone()));
                            }
                            if *max_iterations == Some(0) {
                                return Err(WorkflowError::InvalidWhileMaxIterations(
                                    step.id().clone(),
                                ));
                            }
                            if max_iterations.is_none() {
                                if !path.is_empty() {
                                    return Err(WorkflowError::NestedUnlimitedWhile(
                                        step.id().clone(),
                                    ));
                                }
                                if body.is_empty() {
                                    return Err(WorkflowError::EmptyUnlimitedWhileBody(
                                        step.id().clone(),
                                    ));
                                }
                            }
                            validate_input(&InputValue::Expression(condition.clone()))?;
                        }
                        let mut child_path = path.to_vec();
                        child_path.push(step.id().clone());
                        validate_steps(
                            body,
                            seen,
                            output_names,
                            &Visible {
                                all: prior.clone(),
                                outputs: prior_outputs.clone(),
                                variables: child_available_variables,
                                depth: available.depth + 1,
                            },
                            &child_path,
                            &child_variables,
                            pages,
                        )?;
                    }
                    StepKind::If {
                        condition,
                        then_steps,
                        else_steps,
                    } => {
                        if available.depth >= 8 {
                            return Err(WorkflowError::NestedLoop(step.id().clone()));
                        }
                        if !condition.operator().is_comparison() {
                            return Err(WorkflowError::InvalidIfOperator(step.id().clone()));
                        }
                        validate_input(&InputValue::Expression(condition.clone()))?;
                        let branch_available = Visible {
                            all: prior.clone(),
                            outputs: prior_outputs.clone(),
                            variables: prior_variables.clone(),
                            depth: available.depth + 1,
                        };
                        for branch in [then_steps, else_steps] {
                            validate_steps(
                                branch,
                                seen,
                                output_names,
                                &branch_available,
                                path,
                                variables,
                                pages,
                            )?;
                        }
                    }
                    StepKind::Assert { condition, .. } => {
                        if !condition.operator().is_comparison() {
                            return Err(WorkflowError::InvalidAssertOperator(step.id().clone()));
                        }
                        validate_input(&InputValue::Expression(condition.clone()))?;
                    }
                    StepKind::SetVariable { variable, value } => {
                        if variables.contains(variable) {
                            return Err(WorkflowError::LoopVariableAssignment(step.id().clone()));
                        }
                        validate_input(value)?;
                        prior_variables.insert(variable.clone());
                    }
                    StepKind::StringProcess {
                        operation,
                        arguments,
                    } => {
                        validate_process(operation.parameters(), arguments)?;
                    }
                    StepKind::ByteProcess {
                        operation,
                        arguments,
                    } => {
                        validate_process(operation.parameters(), arguments)?;
                    }
                    StepKind::ArrayProcess {
                        operation,
                        arguments,
                    } => {
                        validate_process(operation.parameters(), arguments)?;
                        if matches!(arguments.get("input"), Some(ExpressionOperand::Literal(_))) {
                            return Err(WorkflowError::InvalidProcessParameters {
                                step_id: step.id().clone(),
                                message:
                                    "Array input must reference a Variable or Previous step result"
                                        .into(),
                            });
                        }
                    }
                    StepKind::Output { name, value } => {
                        use crate::output_time::OutputTimeFormat;
                        let valid_format = match (value, step.output_time_format()) {
                            (
                                InputValue::ElapsedTime,
                                Some(OutputTimeFormat::ElapsedTime { .. }),
                            )
                            | (InputValue::Timestamp, Some(OutputTimeFormat::Timestamp { .. })) => {
                                true
                            }
                            (InputValue::ElapsedTime | InputValue::Timestamp, _) => false,
                            (_, format) => format.is_none(),
                        };
                        if !valid_format {
                            return Err(WorkflowError::InvalidOutputTimeFormat(step.id().clone()));
                        }
                        if name.trim().is_empty() {
                            return Err(WorkflowError::InvalidOutputName(step.id().clone()));
                        }
                        if !output_names.insert(name.clone()) {
                            return Err(WorkflowError::DuplicateOutputName(name.clone()));
                        }
                        validate_input(value)?;
                        validate_page_name(step.output_page())
                            .map_err(WorkflowError::InvalidPage)?;
                        if let Some(page) = pages
                            .iter_mut()
                            .find(|page| page.name == step.output_page())
                        {
                            if page.row_scope != path {
                                return Err(WorkflowError::PageScopeMismatch(page.name.clone()));
                            }
                            page.headers.push(name.clone());
                            page.time_formats.push(step.output_time_format());
                        } else {
                            if pages.iter().any(|page| {
                                page.name.to_lowercase() == step.output_page().to_lowercase()
                            }) {
                                return Err(WorkflowError::InvalidPage(
                                    "Page names must be unique ignoring case".to_owned(),
                                ));
                            }
                            pages.push(OutputPage {
                                name: step.output_page().to_owned(),
                                row_scope: path.to_vec(),
                                headers: vec![name.clone()],
                                time_formats: vec![step.output_time_format()],
                            });
                        }
                    }
                    StepKind::ToolAction { bindings, .. } => {
                        for value in bindings.values() {
                            validate_input(value)?;
                        }
                    }
                    StepKind::Interaction {
                        operation:
                            crate::interaction::InteractionOperation::Command {
                                bindings: Some(bindings),
                                ..
                            },
                        ..
                    } => {
                        for value in bindings.values() {
                            validate_input(value)?;
                        }
                    }
                    StepKind::Interaction {
                        operation:
                            crate::interaction::InteractionOperation::GetBufferData {
                                selection: crate::interaction::BufferSelection::Count { count },
                                ..
                            },
                        ..
                    } => match count {
                        ExpressionOperand::Literal(_) => {}
                        ExpressionOperand::Variable(v) => {
                            validate_input(&InputValue::Variable(v.clone()))?
                        }
                        ExpressionOperand::StepOutput(r) => {
                            validate_input(&InputValue::StepOutput(r.clone()))?
                        }
                    },
                    StepKind::ShowMessage { fields, .. } => {
                        if fields.is_empty() || fields.len() > MAX_MESSAGE_FIELDS {
                            return Err(WorkflowError::InvalidMessageFields(step.id().clone()));
                        }
                        for field in fields {
                            match field.kind() {
                                MessageFieldKind::Text(text)
                                    if text.chars().count() > MAX_MESSAGE_TEXT_CHARS =>
                                {
                                    return Err(WorkflowError::MessageTextTooLong {
                                        step_id: step.id().clone(),
                                        limit: MAX_MESSAGE_TEXT_CHARS,
                                    });
                                }
                                MessageFieldKind::Output(reference) => {
                                    // Reference visibility is the shared rule; this step
                                    // additionally requires a published Output step.
                                    validate_input(&InputValue::StepOutput(reference.clone()))?;
                                    if !prior_outputs.contains(reference.step_id()) {
                                        return Err(WorkflowError::MessageFieldNotOutput {
                                            step_id: step.id().clone(),
                                            target: reference.step_id().clone(),
                                        });
                                    }
                                }
                                MessageFieldKind::Text(_) => {}
                            }
                        }
                    }
                    StepKind::Wait { .. }
                    | StepKind::Background { .. }
                    | StepKind::Interaction { .. } => {}
                }
                // A Show Message field may only display a published Output step value.
                if matches!(step.kind(), StepKind::Output { .. }) {
                    prior_outputs.insert(step.id().clone());
                }
                prior.insert(step.id().clone());
            }
            Ok(())
        }
        validate_steps(
            &steps,
            &mut seen,
            &mut output_names,
            &Visible::default(),
            &[],
            &[],
            &mut pages,
        )?;
        Ok(Self {
            steps,
            pages,
            interaction: Default::default(),
        })
    }

    pub fn interaction(&self) -> &crate::interaction::InteractionSettings {
        &self.interaction
    }

    pub fn with_interaction(
        mut self,
        settings: crate::interaction::InteractionSettings,
    ) -> Result<Self, String> {
        settings.validate()?;
        self.interaction = settings;
        Ok(self)
    }

    pub fn output_pages(&self) -> &[OutputPage] {
        &self.pages
    }

    /// Projects successful Output results in workflow order.
    /// Missing, failed, or cancelled Outputs reject the entire projection.
    pub fn project_outputs(
        &self,
        results: &[StepResult],
    ) -> Result<Vec<WorkflowOutput>, OutputProjectionError> {
        let mut outputs = Vec::new();
        for step in &self.steps {
            let StepKind::Output { name, .. } = step.kind() else {
                continue;
            };
            let result = results
                .iter()
                .find(|result| result.step_id() == step.id())
                .ok_or_else(|| OutputProjectionError::MissingStepResult(step.id().clone()))?;
            match result.outcome() {
                StepOutcome::Succeeded { output } => outputs.push(WorkflowOutput {
                    name: name.clone(),
                    value: output.clone(),
                }),
                outcome => {
                    return Err(OutputProjectionError::UnsuccessfulStep {
                        step_id: step.id().clone(),
                        outcome: outcome.clone(),
                    });
                }
            }
        }
        Ok(outputs)
    }

    /// Returns the steps in execution order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }
}

/// A named resolved value, ordered by its Output step in the workflow.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowOutput {
    name: String,
    value: Value,
}

impl WorkflowOutput {
    pub fn new(name: String, value: Value) -> Self {
        Self { name, value }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn value(&self) -> &Value {
        &self.value
    }
}

/// An Output step has no successful result to project.
#[derive(Debug)]
pub enum OutputProjectionError {
    MissingStepResult(StepId),
    UnsuccessfulStep {
        step_id: StepId,
        outcome: StepOutcome,
    },
}

impl fmt::Display for OutputProjectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingStepResult(step_id) => {
                write!(formatter, "output step {step_id} has no result")
            }
            Self::UnsuccessfulStep { step_id, outcome } => {
                write!(
                    formatter,
                    "output step {step_id} did not succeed: {outcome:?}"
                )
            }
        }
    }
}

impl Error for OutputProjectionError {}

/// Errors produced while constructing a workflow.
#[derive(Debug)]
pub enum WorkflowError {
    InvalidAssertOperator(StepId),
    InvalidWhileOperator(StepId),
    InvalidIfOperator(StepId),
    InvalidWhileMaxIterations(StepId),
    EmptyUnlimitedWhileBody(StepId),
    DuplicateStepId(StepId),
    InvalidOutputName(StepId),
    InvalidOutputTimeFormat(StepId),
    DuplicateOutputName(String),
    InvalidStepOutputReference {
        step_id: StepId,
        target: StepId,
    },
    InvalidVariableReference {
        step_id: StepId,
        variable: VariableId,
    },
    NestedLoop(StepId),
    NestedUnlimitedWhile(StepId),
    InvalidPage(String),
    PageScopeMismatch(String),
    LoopVariableAssignment(StepId),
    InvalidRange(String),
    InvalidMessageFields(StepId),
    InvalidProcessParameters {
        step_id: StepId,
        message: String,
    },
    MessageTextTooLong {
        step_id: StepId,
        limit: usize,
    },
    MessageFieldNotOutput {
        step_id: StepId,
        target: StepId,
    },
}

impl WorkflowError {
    /// Returns a unique offending step when the error carries reliable location data.
    pub fn step_id(&self) -> Option<&StepId> {
        match self {
            Self::InvalidAssertOperator(id)
            | Self::InvalidWhileOperator(id)
            | Self::InvalidIfOperator(id)
            | Self::InvalidWhileMaxIterations(id)
            | Self::EmptyUnlimitedWhileBody(id)
            | Self::InvalidOutputName(id)
            | Self::InvalidOutputTimeFormat(id)
            | Self::NestedLoop(id)
            | Self::NestedUnlimitedWhile(id)
            | Self::LoopVariableAssignment(id)
            | Self::InvalidMessageFields(id)
            | Self::InvalidStepOutputReference { step_id: id, .. }
            | Self::InvalidVariableReference { step_id: id, .. }
            | Self::MessageTextTooLong { step_id: id, .. }
            | Self::InvalidProcessParameters { step_id: id, .. }
            | Self::MessageFieldNotOutput { step_id: id, .. } => Some(id),
            Self::DuplicateStepId(_)
            | Self::DuplicateOutputName(_)
            | Self::InvalidPage(_)
            | Self::PageScopeMismatch(_)
            | Self::InvalidRange(_) => None,
        }
    }
}

impl fmt::Display for WorkflowError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIfOperator(step_id) => write!(
                formatter,
                "If step {step_id} requires a comparison operator"
            ),
            Self::InvalidWhileOperator(step_id) => write!(
                formatter,
                "While step {step_id} requires a comparison operator"
            ),
            Self::InvalidWhileMaxIterations(step_id) => write!(
                formatter,
                "While step {step_id} requires positive max_iterations"
            ),
            Self::EmptyUnlimitedWhileBody(step_id) => write!(
                formatter,
                "While step {step_id} cannot use Unlimited iterations with an empty body"
            ),
            Self::InvalidAssertOperator(step_id) => {
                write!(
                    formatter,
                    "assert step {step_id} requires a comparison operator"
                )
            }
            Self::InvalidOutputTimeFormat(step_id) => write!(
                formatter,
                "output step {step_id} time format must match its value source"
            ),
            Self::InvalidOutputName(step_id) => {
                write!(formatter, "output step {step_id} name must not be blank")
            }
            Self::DuplicateOutputName(name) => {
                write!(formatter, "duplicate workflow output name {name:?}")
            }
            Self::InvalidStepOutputReference { step_id, target } => write!(
                formatter,
                "step {step_id} references step {target}, but {target} is not an earlier step"
            ),
            Self::InvalidVariableReference { step_id, variable } => write!(
                formatter,
                "step {step_id} references variable {variable}, but it is not available in this scope"
            ),
            Self::DuplicateStepId(step_id) => {
                write!(formatter, "duplicate workflow step ID {step_id}")
            }
            Self::InvalidPage(message) => formatter.write_str(message),
            Self::PageScopeMismatch(name) => write!(
                formatter,
                "Page {name:?} cannot be shared by different row scopes / loop paths"
            ),
            Self::NestedUnlimitedWhile(id) => write!(
                formatter,
                "nested Unlimited While {id} is not allowed inside For or While"
            ),
            Self::NestedLoop(step_id) => {
                write!(
                    formatter,
                    "nested If/For/While depth exceeds 8 at step {step_id}"
                )
            }
            Self::LoopVariableAssignment(step_id) => write!(
                formatter,
                "step {step_id} cannot assign its For loop variable"
            ),
            Self::InvalidRange(message) => write!(formatter, "invalid numeric range: {message}"),
            Self::InvalidProcessParameters { step_id, message } => {
                write!(formatter, "Process step {step_id}: {message}")
            }
            Self::InvalidMessageFields(step_id) => write!(
                formatter,
                "show-message step {step_id} requires 1 to {MAX_MESSAGE_FIELDS} fields"
            ),
            Self::MessageTextTooLong { step_id, limit } => write!(
                formatter,
                "show-message step {step_id} field text exceeds {limit} characters"
            ),
            Self::MessageFieldNotOutput { step_id, target } => write!(
                formatter,
                "show-message step {step_id} can only display Output steps, but step {target} is not an Output"
            ),
        }
    }
}

impl Error for WorkflowError {}

/// Execution progress observed before the authoritative run result is returned.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowRunEvent {
    StepCompleted(StepExecution),
    ResultRowCommitted(ResultRow),
    MessageEmitted(MessageRecord),
    PowersCleanup {
        instance: ToolInstanceId,
        result: Option<crate::adapters::powers::PowersSafeOffResult>,
        failure: Option<String>,
    },
    WavegenCleanup {
        instance: ToolInstanceId,
        output: String,
        off_confirmed: bool,
        failure: Option<String>,
    },
    ElectronicLoadCleanup {
        instance: ToolInstanceId,
        /// True only if an automatic Input OFF was submitted and confirmed.
        off_confirmed: bool,
        failure: Option<String>,
    },
}

/// One message produced by a completed Show Message step.
#[derive(Clone, Debug, PartialEq)]
pub struct MessageRecord {
    target: MessageTarget,
    text: String,
}

impl MessageRecord {
    /// The text always ends with exactly one newline so consecutive records never merge.
    pub fn new(target: MessageTarget, text: impl Into<String>) -> Self {
        Self {
            target,
            text: text.into(),
        }
    }

    pub fn target(&self) -> MessageTarget {
        self.target
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

/// The completed result of one workflow run.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRunResult {
    step_executions: Vec<StepExecution>,
    result_rows: Vec<ResultRow>,
}

impl WorkflowRunResult {
    pub fn new(step_executions: Vec<StepExecution>, result_rows: Vec<ResultRow>) -> Self {
        Self {
            step_executions,
            result_rows,
        }
    }

    pub fn step_executions(&self) -> &[StepExecution] {
        &self.step_executions
    }

    pub fn result_rows(&self) -> &[ResultRow] {
        &self.result_rows
    }
}

/// Lightweight completion information for callers that consume run events directly.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkflowRunSummary {
    failure: Option<String>,
    stopped: bool,
}

impl WorkflowRunSummary {
    pub fn new(failure: Option<String>) -> Self {
        Self::with_stop(failure, false)
    }

    pub(crate) fn with_stop(failure: Option<String>, stopped: bool) -> Self {
        Self { failure, stopped }
    }

    pub fn stopped(&self) -> bool {
        self.stopped && self.failure.is_none()
    }

    pub fn succeeded(&self) -> bool {
        self.failure.is_none() && !self.stopped
    }

    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }
}

/// Occurrence metadata, separate from stable step definition IDs and output columns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ForIteration {
    for_step_id: StepId,
    iteration_index: usize,
}

impl ForIteration {
    /// The iteration index is zero-based.
    pub fn new(for_step_id: StepId, iteration_index: usize) -> Self {
        Self {
            for_step_id,
            iteration_index,
        }
    }

    pub fn for_step_id(&self) -> &StepId {
        &self.for_step_id
    }

    pub fn iteration_index(&self) -> usize {
        self.iteration_index
    }
}

/// Occurrence metadata, separate from stable step definition IDs and output columns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WhileIteration {
    while_step_id: StepId,
    iteration_index: usize,
}

impl WhileIteration {
    /// The iteration index is zero-based.
    pub fn new(while_step_id: StepId, iteration_index: usize) -> Self {
        Self {
            while_step_id,
            iteration_index,
        }
    }

    pub fn while_step_id(&self) -> &StepId {
        &self.while_step_id
    }

    pub fn iteration_index(&self) -> usize {
        self.iteration_index
    }
}

/// One execution of a step; root executions have no iteration metadata.
#[derive(Clone, Debug, PartialEq)]
pub struct StepExecution {
    pub(crate) files: Vec<std::path::PathBuf>,
    result: StepResult,
    for_iteration: Option<ForIteration>,
    while_iteration: Option<WhileIteration>,
}

impl StepExecution {
    pub fn in_while(result: StepResult, while_iteration: WhileIteration) -> Self {
        Self {
            result,
            files: Vec::new(),
            for_iteration: None,
            while_iteration: Some(while_iteration),
        }
    }

    pub fn while_iteration(&self) -> Option<&WhileIteration> {
        self.while_iteration.as_ref()
    }

    pub fn new(result: StepResult, for_iteration: Option<ForIteration>) -> Self {
        Self {
            result,
            files: Vec::new(),
            for_iteration,
            while_iteration: None,
        }
    }

    /// Native output paths assigned by the adapter for this step.
    pub fn files(&self) -> &[std::path::PathBuf] {
        &self.files
    }

    pub fn result(&self) -> &StepResult {
        &self.result
    }

    pub fn step_id(&self) -> &StepId {
        self.result.step_id()
    }

    pub fn outcome(&self) -> &StepOutcome {
        self.result.outcome()
    }

    pub fn for_iteration(&self) -> Option<&ForIteration> {
        self.for_iteration.as_ref()
    }
}

/// One externally produced row, with Output names as columns.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    page: String,
    outputs: Vec<WorkflowOutput>,
    for_iteration: Option<ForIteration>,
    while_iteration: Option<WhileIteration>,
}

impl ResultRow {
    pub fn with_page(mut self, page: impl Into<String>) -> Self {
        self.page = page.into();
        self
    }
    pub fn page(&self) -> &str {
        &self.page
    }

    pub fn in_while(outputs: Vec<WorkflowOutput>, while_iteration: WhileIteration) -> Self {
        Self {
            page: "Results".to_owned(),
            outputs,
            for_iteration: None,
            while_iteration: Some(while_iteration),
        }
    }

    pub fn while_iteration(&self) -> Option<&WhileIteration> {
        self.while_iteration.as_ref()
    }

    pub fn new(outputs: Vec<WorkflowOutput>, for_iteration: Option<ForIteration>) -> Self {
        Self {
            page: "Results".to_owned(),
            outputs,
            for_iteration,
            while_iteration: None,
        }
    }

    pub fn outputs(&self) -> &[WorkflowOutput] {
        &self.outputs
    }

    pub fn for_iteration(&self) -> Option<&ForIteration> {
        self.for_iteration.as_ref()
    }
}

/// The result of executing a single workflow step.
#[derive(Clone, Debug, PartialEq)]
pub struct StepResult {
    step_id: StepId,
    outcome: StepOutcome,
}

impl StepResult {
    /// Creates a step result.
    pub fn new(step_id: StepId, outcome: StepOutcome) -> Self {
        Self { step_id, outcome }
    }

    /// Returns the step ID associated with this result.
    pub fn step_id(&self) -> &StepId {
        &self.step_id
    }

    /// Returns the execution outcome.
    pub fn outcome(&self) -> &StepOutcome {
        &self.outcome
    }
}

/// The execution outcome of a workflow step.
#[derive(Clone, Debug, PartialEq)]
pub enum StepOutcome {
    Succeeded { output: Value },
    Failed { message: String },
    Cancelled,
}

fn is_valid_identifier(value: &str) -> bool {
    value.split('-').all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        ActionId, Expression, ExpressionOperand, ExpressionOperator, InputValue,
        MAX_MESSAGE_FIELDS, MAX_MESSAGE_TEXT_CHARS, MessageField, MessageTarget, NumericRange,
        NumericRangeError, Step, StepId, StepKind, StepOutcome, StepOutputReference, StepResult,
        VariableId, Workflow, WorkflowError,
    };
    use crate::tool_instance::ToolInstanceId;

    #[test]
    fn execution_and_row_preserve_iteration_metadata_separately_from_step_id() {
        use super::{ForIteration, ResultRow, StepExecution, WorkflowRunResult};
        let iteration = ForIteration::new(StepId::new("sweep").unwrap(), 0);
        let result = StepResult::new(
            StepId::new("body").unwrap(),
            StepOutcome::Succeeded { output: json!(5) },
        );
        let execution = StepExecution::new(result.clone(), Some(iteration.clone()));
        let row = ResultRow::new(vec![], Some(iteration.clone()));
        let run = WorkflowRunResult::new(vec![execution], vec![row]);
        assert_eq!(iteration.for_step_id().as_str(), "sweep");
        assert_eq!(iteration.iteration_index(), 0);
        assert_eq!(run.step_executions()[0].result(), &result);
        assert_eq!(run.step_executions()[0].step_id().as_str(), "body");
        assert_eq!(run.step_executions()[0].for_iteration(), Some(&iteration));
        assert_eq!(run.result_rows()[0].for_iteration(), Some(&iteration));
        assert!(run.result_rows()[0].outputs().is_empty());
    }

    #[test]
    fn workflow_preserves_linear_step_order() {
        let workflow = Workflow::new(vec![
            Step::new(
                StepId::new("wait-1").unwrap(),
                StepKind::Wait { duration_ms: 250 },
            ),
            Step::new(
                StepId::new("power-set-1").unwrap(),
                StepKind::ToolAction {
                    target: ToolInstanceId::new("powers-1").unwrap(),
                    action: ActionId::new("set-output").unwrap(),
                    arguments: json!({ "channel": 1, "voltage": 5.0 }),
                    bindings: Default::default(),
                },
            ),
        ])
        .unwrap();

        assert_eq!(workflow.steps()[0].id().as_str(), "wait-1");
        assert_eq!(
            workflow.steps()[0].kind(),
            &StepKind::Wait { duration_ms: 250 }
        );
        assert_eq!(workflow.steps()[1].id().as_str(), "power-set-1");
        assert_eq!(
            workflow.steps()[1].kind(),
            &StepKind::ToolAction {
                target: ToolInstanceId::new("powers-1").unwrap(),
                action: ActionId::new("set-output").unwrap(),
                arguments: json!({ "channel": 1, "voltage": 5.0 }),
                bindings: Default::default(),
            }
        );
    }

    #[test]
    fn step_output_references_must_target_earlier_steps() {
        for target in ["current", "future", "missing"] {
            let value = InputValue::StepOutput(StepOutputReference::new(
                StepId::new(target).unwrap(),
                "/value",
            ));
            for kind in [
                StepKind::SetVariable {
                    variable: VariableId::new("x").unwrap(),
                    value: value.clone(),
                },
                StepKind::Output {
                    name: "output-1".to_owned(),
                    value: value.clone(),
                },
                StepKind::ToolAction {
                    target: ToolInstanceId::new("powers-1").unwrap(),
                    action: ActionId::new("set-output").unwrap(),
                    arguments: json!({}),
                    bindings: [("voltage".to_owned(), value.clone())].into(),
                },
            ] {
                let error = Workflow::new(vec![
                    Step::new(StepId::new("current").unwrap(), kind),
                    Step::new(
                        StepId::new("future").unwrap(),
                        StepKind::Wait { duration_ms: 0 },
                    ),
                ])
                .unwrap_err();
                assert_eq!(
                    error.to_string(),
                    format!(
                        "step current references step {target}, but {target} is not an earlier step"
                    )
                );
                assert!(matches!(error, WorkflowError::InvalidStepOutputReference {
                    step_id, target: referenced
                } if step_id.as_str() == "current" && referenced.as_str() == target));
            }
        }
    }

    #[test]
    fn empty_workflow_is_allowed() {
        let workflow = Workflow::new(Vec::new()).unwrap();

        assert!(workflow.steps().is_empty());
    }

    #[test]
    fn expression_step_output_references_must_target_earlier_steps() {
        let reference = ExpressionOperand::StepOutput(StepOutputReference::new(
            StepId::new("future").unwrap(),
            "/value",
        ));
        let literal = ExpressionOperand::Literal(json!(2));
        for (left, right) in [(reference.clone(), literal.clone()), (literal, reference)] {
            let current = Step::new(
                StepId::new("current").unwrap(),
                StepKind::Output {
                    name: "output-2".to_owned(),
                    value: InputValue::Expression(Expression::new(
                        left,
                        ExpressionOperator::Multiply,
                        right,
                    )),
                },
            );
            let future = Step::new(
                StepId::new("future").unwrap(),
                StepKind::Wait { duration_ms: 0 },
            );
            let error = Workflow::new(vec![current.clone(), future.clone()]).unwrap_err();
            assert!(matches!(error, WorkflowError::InvalidStepOutputReference {
                step_id, target
            } if step_id.as_str() == "current" && target.as_str() == "future"));
            assert!(Workflow::new(vec![future, current]).is_ok());
        }
    }

    #[test]
    fn assert_requires_comparison_and_earlier_step_references() {
        let prior = Step::new(
            StepId::new("measurement").unwrap(),
            StepKind::Wait { duration_ms: 0 },
        );
        let assertion = Step::new(
            StepId::new("assert-1").unwrap(),
            StepKind::Assert {
                condition: Expression::new(
                    ExpressionOperand::StepOutput(StepOutputReference::new(
                        prior.id().clone(),
                        "/value",
                    )),
                    ExpressionOperator::GreaterThanOrEqual,
                    ExpressionOperand::Variable(VariableId::new("threshold").unwrap()),
                ),
                message: "Below threshold.".to_owned(),
            },
        );
        let threshold = Step::new(
            StepId::new("set-threshold").unwrap(),
            StepKind::SetVariable {
                variable: VariableId::new("threshold").unwrap(),
                value: InputValue::Literal(json!(1)),
            },
        );
        assert!(Workflow::new(vec![threshold, prior.clone(), assertion.clone()]).is_ok());
        for steps in [vec![assertion.clone(), prior], vec![assertion]] {
            assert!(matches!(
                Workflow::new(steps),
                Err(WorkflowError::InvalidStepOutputReference { .. })
            ));
        }
        let arithmetic = Step::new(
            StepId::new("assert-1").unwrap(),
            StepKind::Assert {
                condition: Expression::new(
                    ExpressionOperand::Literal(json!(5)),
                    ExpressionOperator::Add,
                    ExpressionOperand::Literal(json!(2)),
                ),
                message: String::new(),
            },
        );
        let error = Workflow::new(vec![arithmetic]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "assert step assert-1 requires a comparison operator"
        );
        assert!(matches!(error, WorkflowError::InvalidAssertOperator(_)));
    }

    #[test]
    fn equality_operators_are_valid_assert_and_while_conditions() {
        for operator in [ExpressionOperator::Equal, ExpressionOperator::NotEqual] {
            assert!(operator.is_comparison());
            let condition = Expression::new(
                ExpressionOperand::Literal(json!(false)),
                operator,
                ExpressionOperand::Literal(json!(false)),
            );
            let assertion = Step::new(
                StepId::new("assert-1").unwrap(),
                StepKind::Assert {
                    condition: condition.clone(),
                    message: String::new(),
                },
            );
            let loop_step = Step::new(
                StepId::new("while-1").unwrap(),
                StepKind::While {
                    condition,
                    max_iterations: Some(1),
                    body: vec![],
                },
            );
            assert!(Workflow::new(vec![assertion, loop_step]).is_ok());
        }
        assert!(!ExpressionOperator::Add.is_comparison());
    }

    #[test]
    fn duplicate_step_id_is_rejected() {
        let duplicate_id = StepId::new("wait-1").unwrap();
        let error = Workflow::new(vec![
            Step::new(duplicate_id.clone(), StepKind::Wait { duration_ms: 100 }),
            Step::new(duplicate_id.clone(), StepKind::Wait { duration_ms: 200 }),
        ])
        .unwrap_err();

        assert!(matches!(
            error,
            WorkflowError::DuplicateStepId(step_id) if step_id == duplicate_id
        ));
    }

    #[test]
    fn invalid_step_and_action_ids_are_rejected() {
        for value in ["", "Wait-1", "wait_1", "-wait", "wait-", "wait--1"] {
            assert!(StepId::new(value).is_err(), "{value:?} should be invalid");
        }

        for value in ["", "Output-On", "software_trigger"] {
            assert!(ActionId::new(value).is_err(), "{value:?} should be invalid");
        }
    }

    #[test]
    fn variable_id_validation_matches_existing_identifier_rule() {
        for value in ["x", "voltage", "target-voltage", "value1"] {
            assert!(VariableId::new(value).is_ok(), "{value:?} should be valid");
        }

        for value in [
            "",
            "X",
            "target_voltage",
            "-target",
            "target-",
            "target--voltage",
        ] {
            assert!(
                VariableId::new(value).is_err(),
                "{value:?} should be invalid"
            );
        }
    }

    #[test]
    fn input_value_variants_preserve_data() {
        let literal = json!({ "value": 5.0 });
        let variable_id = VariableId::new("target-voltage").unwrap();
        let step_id = StepId::new("meter-read-1").unwrap();
        let reference = StepOutputReference::new(step_id.clone(), "/data/samples/0/value");

        let values = [
            InputValue::Literal(literal.clone()),
            InputValue::Variable(variable_id.clone()),
            InputValue::StepOutput(reference.clone()),
        ];

        assert_eq!(values[0], InputValue::Literal(literal));
        assert_eq!(values[1], InputValue::Variable(variable_id));
        assert_eq!(values[2], InputValue::StepOutput(reference));

        if let InputValue::StepOutput(output_reference) = &values[2] {
            assert_eq!(output_reference.step_id(), &step_id);
            assert_eq!(output_reference.pointer(), "/data/samples/0/value");
        } else {
            panic!("expected a step output reference");
        }
    }

    #[test]
    fn arithmetic_expression_preserves_operands_and_operator() {
        let left = ExpressionOperand::Variable(VariableId::new("x").unwrap());
        let right = ExpressionOperand::Literal(json!(2));
        let expression = Expression::new(left.clone(), ExpressionOperator::Multiply, right.clone());

        assert_eq!(expression.left(), &left);
        assert_eq!(expression.operator(), ExpressionOperator::Multiply);
        assert_eq!(expression.right(), &right);
        assert!(matches!(
            InputValue::Expression(expression),
            InputValue::Expression(_)
        ));
    }

    #[test]
    fn comparison_expression_preserves_operands_and_operator() {
        let left = ExpressionOperand::StepOutput(StepOutputReference::new(
            StepId::new("measurement").unwrap(),
            "/value",
        ));
        let right = ExpressionOperand::Variable(VariableId::new("threshold").unwrap());
        let expression =
            Expression::new(left.clone(), ExpressionOperator::GreaterThan, right.clone());

        assert_eq!(expression.left(), &left);
        assert_eq!(expression.operator(), ExpressionOperator::GreaterThan);
        assert_eq!(expression.right(), &right);
    }

    #[test]
    fn step_result_succeeded_preserves_output() {
        let step_id = StepId::new("meter-read-1").unwrap();
        let output = json!({ "value": 3.3012, "unit": "V" });
        let result = StepResult::new(
            step_id.clone(),
            StepOutcome::Succeeded {
                output: output.clone(),
            },
        );

        assert_eq!(result.step_id(), &step_id);
        assert_eq!(
            result.outcome(),
            &StepOutcome::Succeeded {
                output: output.clone()
            }
        );
        assert_eq!(
            result,
            StepResult::new(step_id, StepOutcome::Succeeded { output })
        );
    }

    #[test]
    fn step_result_failed_and_cancelled() {
        let failed = StepResult::new(
            StepId::new("meter-read-1").unwrap(),
            StepOutcome::Failed {
                message: "tool timeout".to_owned(),
            },
        );
        assert_eq!(failed.step_id().as_str(), "meter-read-1");
        assert_eq!(
            failed.outcome(),
            &StepOutcome::Failed {
                message: "tool timeout".to_owned()
            }
        );

        let cancelled = StepResult::new(StepId::new("wait-1").unwrap(), StepOutcome::Cancelled);
        assert_eq!(cancelled.outcome(), &StepOutcome::Cancelled);
    }

    fn decimal(value: &str) -> rust_decimal::Decimal {
        rust_decimal::Decimal::from_str_exact(value).unwrap()
    }

    #[test]
    fn numeric_ranges_have_exact_decimal_counts_and_values() {
        for (start, stop, step, count, last) in [
            ("1", "5", "1", 5, "5"),
            ("5", "1", "-1", 5, "1"),
            ("3", "3", "1", 1, "3"),
            ("0", "0.3", "0.1", 4, "0.3"),
            ("0.3", "0", "-0.1", 4, "0"),
            ("0", "0.35", "0.1", 4, "0.3"),
            ("0.35", "0", "-0.1", 4, "0.05"),
            ("-0.1", "0.1", "0.1", 3, "0.1"),
            (
                "0",
                "1",
                "0.3333333333333333333333333334",
                3,
                "0.6666666666666666666666666668",
            ),
        ] {
            let range = NumericRange::new(decimal(start), decimal(stop), decimal(step)).unwrap();
            assert_eq!(range.iteration_count(), count);
            assert_eq!(range.value_at(0), Some(decimal(start)));
            assert_eq!(range.value_at(count - 1), Some(decimal(last)));
            assert_eq!(range.value_at(count), None);
            assert_eq!(range.value_at(usize::MAX), None);
        }
        let range = NumericRange::new(decimal("0"), decimal("0.3"), decimal("0.1")).unwrap();
        assert_eq!(range.value_at(1), Some(decimal("0.1")));
        assert_eq!(range.value_at(2), Some(decimal("0.2")));
    }

    #[test]
    fn numeric_range_rejects_invalid_inputs_and_count_overflow() {
        for (start, stop, step, error) in [
            ("0", "1", "0", NumericRangeError::ZeroStep),
            ("0", "1", "-1", NumericRangeError::WrongDirection),
            ("1", "0", "1", NumericRangeError::WrongDirection),
        ] {
            assert_eq!(
                NumericRange::new(decimal(start), decimal(stop), decimal(step)),
                Err(error)
            );
        }
        let limit = rust_decimal::Decimal::from(usize::MAX as u64);
        assert_eq!(
            NumericRange::new(decimal("0"), limit, decimal("1")),
            Err(NumericRangeError::CountOverflow)
        );
        let range = NumericRange::new(decimal("1"), limit, decimal("1")).unwrap();
        assert_eq!(range.iteration_count(), usize::MAX);
        assert_eq!(range.value_at(usize::MAX - 1), Some(limit));
    }

    #[test]
    fn numeric_range_enforces_exact_representable_domain() {
        use rust_decimal::Decimal;
        assert_eq!(
            NumericRange::new(Decimal::ZERO, Decimal::MAX, decimal("0.1")),
            Err(NumericRangeError::Unrepresentable)
        );
        let range = NumericRange::new(Decimal::MIN, Decimal::MAX, Decimal::MAX).unwrap();
        assert_eq!(range.iteration_count(), 3);
        assert_eq!(range.value_at(1), Some(Decimal::ZERO));
        assert_eq!(range.value_at(2), Some(Decimal::MAX));
        let equal = NumericRange::new(
            Decimal::MAX,
            Decimal::MAX,
            decimal("0.0000000000000000000000000001"),
        )
        .unwrap();
        assert_eq!(equal.iteration_count(), 1);
        assert_eq!(equal.value_at(0), Some(Decimal::MAX));
    }

    #[test]
    fn default_page_cannot_mix_row_scopes() {
        let output = |id: &str, name: &str| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::Output {
                    name: name.to_owned(),
                    value: InputValue::Literal(json!(1)),
                },
            )
        };
        let for_step = |id: &str, body: Vec<Step>| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::For {
                    variable: VariableId::new("x").unwrap(),
                    range: NumericRange::new(decimal("1"), decimal("2"), decimal("1")).unwrap(),
                    body,
                },
            )
        };
        assert!(Workflow::new(vec![for_step("for-a", vec![output("out-a", "a")])]).is_ok());
        assert!(matches!(
            Workflow::new(vec![
                output("root-output", "root"),
                for_step("for-a", vec![output("body-output", "body")]),
            ]),
            Err(WorkflowError::PageScopeMismatch(_))
        ));
        assert!(matches!(
            Workflow::new(vec![
                for_step("for-a", vec![output("out-a", "a")]),
                for_step("for-b", vec![output("out-b", "b")]),
            ]),
            Err(WorkflowError::PageScopeMismatch(_))
        ));
        assert!(Workflow::new(vec![for_step("for-a", vec![]), for_step("for-b", vec![])]).is_ok());
    }

    #[test]
    fn for_validation_preserves_ids_scopes_and_loop_variable_rules() {
        let range = || NumericRange::new(decimal("1"), decimal("2"), decimal("1")).unwrap();
        let for_step = |id: &str, body: Vec<Step>| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::For {
                    variable: VariableId::new("voltage").unwrap(),
                    range: range(),
                    body,
                },
            )
        };
        let duplicate_id = StepId::new("same").unwrap();
        assert!(matches!(
            Workflow::new(vec![
                Step::new(duplicate_id.clone(), StepKind::Wait { duration_ms: 0 }),
                for_step(
                    "sweep",
                    vec![Step::new(duplicate_id.clone(), StepKind::Wait { duration_ms: 0 })]
                ),
            ]),
            Err(WorkflowError::DuplicateStepId(step_id)) if step_id == duplicate_id
        ));
        let duplicate_body_id = StepId::new("same").unwrap();
        assert!(matches!(
            Workflow::new(vec![for_step(
                "sweep",
                vec![
                    Step::new(duplicate_body_id.clone(), StepKind::Wait { duration_ms: 0 }),
                    Step::new(duplicate_body_id.clone(), StepKind::Wait { duration_ms: 0 }),
                ],
            )]),
            Err(WorkflowError::DuplicateStepId(step_id)) if step_id == duplicate_body_id
        ));
        assert!(Workflow::new(vec![for_step("outer", vec![for_step("inner", vec![])])]).is_ok());

        let root_id = StepId::new("root-a").unwrap();
        let body_id = StepId::new("body-a").unwrap();
        let later_body_id = StepId::new("body-b").unwrap();
        let reference =
            |step_id: StepId| InputValue::StepOutput(StepOutputReference::new(step_id, "/value"));
        assert!(
            Workflow::new(vec![
                Step::new(root_id.clone(), StepKind::Wait { duration_ms: 0 }),
                for_step(
                    "sweep",
                    vec![
                        Step::new(
                            body_id.clone(),
                            StepKind::SetVariable {
                                variable: VariableId::new("result").unwrap(),
                                value: reference(root_id.clone()),
                            },
                        ),
                        Step::new(
                            later_body_id.clone(),
                            StepKind::SetVariable {
                                variable: VariableId::new("result").unwrap(),
                                value: reference(body_id.clone()),
                            },
                        ),
                    ],
                ),
            ])
            .is_ok()
        );
        assert!(matches!(
            Workflow::new(vec![for_step(
                "sweep",
                vec![
                    Step::new(
                        body_id.clone(),
                        StepKind::SetVariable {
                            variable: VariableId::new("result").unwrap(),
                            value: reference(later_body_id.clone()),
                        },
                    ),
                    Step::new(later_body_id.clone(), StepKind::Wait { duration_ms: 0 }),
                ],
            )]),
            Err(WorkflowError::InvalidStepOutputReference { step_id, target })
                if step_id == body_id && target == later_body_id
        ));
        assert!(matches!(
            Workflow::new(vec![
                for_step("sweep", vec![Step::new(body_id.clone(), StepKind::Wait { duration_ms: 0 })]),
                Step::new(
                    StepId::new("root-b").unwrap(),
                    StepKind::SetVariable {
                        variable: VariableId::new("result").unwrap(),
                        value: reference(body_id.clone()),
                    },
                ),
            ]),
            Err(WorkflowError::InvalidStepOutputReference { step_id, target })
                if step_id.as_str() == "root-b" && target == body_id
        ));

        let measure = || StepKind::ToolAction {
            target: ToolInstanceId::new("meters-1").unwrap(),
            action: ActionId::new("measure").unwrap(),
            arguments: json!({}),
            bindings: [(
                "voltage".to_owned(),
                InputValue::Variable(VariableId::new("voltage").unwrap()),
            )]
            .into(),
        };
        assert!(
            Workflow::new(vec![for_step(
                "sweep",
                vec![Step::new(StepId::new("measure").unwrap(), measure())],
            )])
            .is_ok()
        );
        assert!(matches!(
            Workflow::new(vec![for_step(
                "sweep",
                vec![Step::new(
                    StepId::new("set-voltage").unwrap(),
                    StepKind::SetVariable {
                        variable: VariableId::new("voltage").unwrap(),
                        value: InputValue::Literal(json!(1.0)),
                    },
                )],
            )]),
            Err(WorkflowError::LoopVariableAssignment(step_id))
                if step_id.as_str() == "set-voltage"
        ));
    }

    #[test]
    fn variable_references_follow_sequential_and_iteration_scopes() {
        let id = |value: &str| StepId::new(value).unwrap();
        let variable = |value: &str| VariableId::new(value).unwrap();
        let read = |step_id: &str, name: &str| {
            Step::new(
                id(step_id),
                StepKind::SetVariable {
                    variable: variable("result"),
                    value: InputValue::Variable(variable(name)),
                },
            )
        };
        let set = |step_id: &str, name: &str| {
            Step::new(
                id(step_id),
                StepKind::SetVariable {
                    variable: variable(name),
                    value: InputValue::Literal(json!(1)),
                },
            )
        };
        let for_loop = |body| {
            Step::new(
                id("for"),
                StepKind::For {
                    variable: variable("i"),
                    range: NumericRange::new(decimal("0"), decimal("2"), decimal("1")).unwrap(),
                    body,
                },
            )
        };
        let while_loop = |body| {
            Step::new(
                id("while"),
                StepKind::While {
                    condition: Expression::new(
                        ExpressionOperand::Variable(variable("count")),
                        ExpressionOperator::LessThan,
                        ExpressionOperand::Literal(json!(3)),
                    ),
                    max_iterations: Some(2),
                    body,
                },
            )
        };
        let invalid = |steps, expected_step: &str| {
            let error = Workflow::new(steps).unwrap_err();
            assert_eq!(error.step_id().unwrap().as_str(), expected_step);
            assert!(matches!(
                error,
                WorkflowError::InvalidVariableReference { .. }
            ));
        };
        invalid(vec![read("missing", "x"), set("later", "x")], "missing");
        invalid(vec![for_loop(vec![]), read("escaped", "i")], "escaped");
        invalid(
            vec![for_loop(vec![set("local", "x")]), read("escaped", "x")],
            "escaped",
        );
        invalid(vec![while_loop(vec![])], "while");
        invalid(
            vec![
                set("count", "count"),
                while_loop(vec![set("local", "x")]),
                read("escaped", "x"),
            ],
            "escaped",
        );
        invalid(
            vec![for_loop(vec![read("before-local", "x"), set("later", "x")])],
            "before-local",
        );
        // Inheritance, non-adjacent assignments, ordinary updates and restored For bindings.
        assert!(
            Workflow::new(vec![
                set("count", "count"),
                set("outer-i", "i"),
                for_loop(vec![
                    read("read-i", "i"),
                    while_loop(vec![read("inherited", "count"), set("update", "count")])
                ]),
                read("after-count", "count"),
                read("restored-i", "i")
            ])
            .is_ok()
        );
        // A body-local assignment is visible later in that body and in nested loops.
        assert!(
            Workflow::new(vec![for_loop(vec![
                set("local", "count"),
                while_loop(vec![read("nested", "count")]),
                read("sibling", "count")
            ])])
            .is_ok()
        );
        // Binding operands use the same scope rule as standalone values.
        let binding = Step::new(
            id("bound"),
            StepKind::ToolAction {
                target: ToolInstanceId::new("meters-1").unwrap(),
                action: ActionId::new("measure").unwrap(),
                arguments: json!({}),
                bindings: [(
                    "channel".to_owned(),
                    InputValue::Expression(Expression::new(
                        ExpressionOperand::Literal(json!(1)),
                        ExpressionOperator::Add,
                        ExpressionOperand::Variable(variable("i")),
                    )),
                )]
                .into(),
            },
        );
        invalid(vec![binding.clone()], "bound");
        assert!(Workflow::new(vec![for_loop(vec![binding])]).is_ok());
    }

    #[test]
    fn show_message_requires_one_to_ten_fields_and_bounded_text() {
        let message = |id: &str, fields: Vec<MessageField>| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::ShowMessage {
                    target: MessageTarget::Message1,
                    fields,
                },
            )
        };
        let text = |value: &str| MessageField::text(value, false);

        assert!(Workflow::new(vec![message("m", vec![text("a")])]).is_ok());
        assert!(
            Workflow::new(vec![message(
                "m",
                (0..MAX_MESSAGE_FIELDS).map(|_| text("a")).collect()
            )])
            .is_ok()
        );

        let error = Workflow::new(vec![message("m", vec![])]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "show-message step m requires 1 to 10 fields"
        );
        assert!(matches!(error, WorkflowError::InvalidMessageFields(id) if id.as_str() == "m"));
        assert!(matches!(
            Workflow::new(vec![message(
                "m",
                (0..=MAX_MESSAGE_FIELDS).map(|_| text("a")).collect()
            )]),
            Err(WorkflowError::InvalidMessageFields(_))
        ));

        // 256 Unicode characters are accepted; the limit counts characters, not bytes.
        let wide = char::from_u32(0x7d2).unwrap();
        let allowed: String = std::iter::repeat_n(wide, MAX_MESSAGE_TEXT_CHARS).collect();
        assert_eq!(allowed.chars().count(), MAX_MESSAGE_TEXT_CHARS);
        assert!(
            allowed.len() > MAX_MESSAGE_TEXT_CHARS,
            "must exercise multi-byte text"
        );
        assert!(Workflow::new(vec![message("m", vec![text(&allowed)])]).is_ok());
        let too_long = "a".repeat(MAX_MESSAGE_TEXT_CHARS + 1);
        let error = Workflow::new(vec![message("m", vec![text(&too_long)])]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "show-message step m field text exceeds 256 characters"
        );
        assert!(
            matches!(error, WorkflowError::MessageTextTooLong { step_id, limit }
            if step_id.as_str() == "m" && limit == MAX_MESSAGE_TEXT_CHARS)
        );
    }

    #[test]
    fn show_message_output_fields_reuse_earlier_step_reference_validation() {
        let output = Step::new(
            StepId::new("iteration").unwrap(),
            StepKind::Output {
                name: "Iteration".to_owned(),
                value: InputValue::Literal(json!(1)),
            },
        );
        let referencing = |id: &str, target: &str| {
            Step::new(
                StepId::new(id).unwrap(),
                StepKind::ShowMessage {
                    target: MessageTarget::Message1,
                    fields: vec![MessageField::output(
                        StepOutputReference::new(StepId::new(target).unwrap(), ""),
                        false,
                    )],
                },
            )
        };
        let error = Workflow::new(vec![referencing("m", "future"), output.clone()]).unwrap_err();
        assert!(
            matches!(error, WorkflowError::InvalidStepOutputReference { step_id, target }
            if step_id.as_str() == "m" && target.as_str() == "future")
        );
        assert!(Workflow::new(vec![output.clone(), referencing("m", "iteration")]).is_ok());

        // A loop body Output is not visible to a step outside that loop scope.
        let for_step = |body: Vec<Step>| {
            Step::new(
                StepId::new("sweep").unwrap(),
                StepKind::For {
                    variable: VariableId::new("x").unwrap(),
                    range: NumericRange::new(decimal("1"), decimal("1"), decimal("1")).unwrap(),
                    body,
                },
            )
        };
        assert!(matches!(
            Workflow::new(vec![
                for_step(vec![output.clone()]),
                referencing("m", "iteration")
            ]),
            Err(WorkflowError::InvalidStepOutputReference { step_id, target })
                if step_id.as_str() == "m" && target.as_str() == "iteration"
        ));
        // Inside the same loop body the same reference is valid.
        assert!(
            Workflow::new(vec![for_step(vec![
                output.clone(),
                referencing("m", "iteration"),
            ])])
            .is_ok()
        );
    }

    #[test]
    fn show_message_output_fields_reject_visible_non_output_steps() {
        let referencing = |target: &str| {
            Step::new(
                StepId::new("report").unwrap(),
                StepKind::ShowMessage {
                    target: MessageTarget::Message1,
                    fields: vec![MessageField::output(
                        StepOutputReference::new(StepId::new(target).unwrap(), ""),
                        false,
                    )],
                },
            )
        };
        let wait = Step::new(
            StepId::new("wait-1").unwrap(),
            StepKind::Wait { duration_ms: 0 },
        );
        let set_variable = Step::new(
            StepId::new("set-1").unwrap(),
            StepKind::SetVariable {
                variable: VariableId::new("x").unwrap(),
                value: InputValue::Literal(json!(1)),
            },
        );
        let earlier_show_message = Step::new(
            StepId::new("note").unwrap(),
            StepKind::ShowMessage {
                target: MessageTarget::Message1,
                fields: vec![MessageField::text("earlier", false)],
            },
        );
        let output = Step::new(
            StepId::new("iteration").unwrap(),
            StepKind::Output {
                name: "Iteration".to_owned(),
                value: InputValue::Literal(json!(1)),
            },
        );
        let visible = vec![
            wait.clone(),
            set_variable.clone(),
            earlier_show_message.clone(),
            output.clone(),
        ];

        // An earlier, visible Output step is accepted.
        let mut with_output = visible.clone();
        with_output.push(referencing("iteration"));
        assert!(Workflow::new(with_output).is_ok());
        // An earlier, visible non-Output step is rejected even though the shared
        // reference rule already accepts it as a visible step.
        for target in ["wait-1", "set-1", "note"] {
            let mut steps = visible.clone();
            steps.push(referencing(target));
            let error = Workflow::new(steps).unwrap_err();
            let message = error.to_string();
            assert!(
                matches!(error, WorkflowError::MessageFieldNotOutput { step_id, target: referenced }
                    if step_id.as_str() == "report" && referenced.as_str() == target),
                "expected {target} to be rejected, got {message}"
            );
            assert_eq!(
                message,
                format!(
                    "show-message step report can only display Output steps, but step {target} is not an Output"
                )
            );
        }
    }
}
