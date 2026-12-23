use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use serde_json::{Value, json};

use super::{Renderer, escape, visible};
use crate::example::{Result, model::*};

// Offline HTML references present the same readable semantics as the Desktop
// reader: selected fields only, in the author's order, with readable labels
// and values instead of raw JSON or internal identifiers. Unknown structure
// is still shown item by item so nothing the author selected is lost.

#[derive(Clone)]
struct Step<'a> {
    value: &'a Value,
    position: String,
    order: usize,
}

pub(super) struct References<'a> {
    wire: &'a Value,
    steps: BTreeMap<&'a str, Step<'a>>,
    identities: BTreeMap<&'a str, &'a Identity>,
    file_sizes: BTreeMap<String, u64>,
    // Author step summaries for the overview, keyed by current Step ID.
    summaries: BTreeMap<String, String>,
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn branches(step: &Value) -> &'static [(&'static str, &'static str)] {
    match step["type"].as_str() {
        Some("if") => &[("then_steps", ".IF."), ("else_steps", ".ELSE.")],
        Some("for" | "while") => &[("steps", ".")],
        _ => &[],
    }
}

fn index<'a>(steps: &'a [Value], prefix: &str, rows: &mut BTreeMap<&'a str, Step<'a>>) {
    for (i, value) in steps.iter().enumerate() {
        let position = format!("{prefix}{}", i + 1);
        if let Some(id) = value["id"].as_str() {
            rows.insert(
                id,
                Step {
                    value,
                    position: position.clone(),
                    order: rows.len(),
                },
            );
        }
        for (branch, suffix) in branches(value) {
            index(items(&value[branch]), &format!("{position}{suffix}"), rows);
        }
    }
}

fn tr(zh: bool, en: &'static str, zh_text: &'static str) -> &'static str {
    if zh { zh_text } else { en }
}

fn paren(zh: bool, text: &str) -> String {
    if zh {
        format!("（{text}）")
    } else {
        format!(" ({text})")
    }
}

impl<'a> References<'a> {
    pub(super) fn new(
        wire: &'a Value,
        identities: &'a [Identity],
        components: &'a [Component],
        root: &std::path::Path,
    ) -> Self {
        let mut steps = BTreeMap::new();
        index(items(&wire["workflow"]["steps"]), "", &mut steps);
        // Packaged Send File payloads can show their size, matching the
        // reader; external paths simply have no known size.
        let mut file_sizes = BTreeMap::new();
        for entry in steps.values() {
            let step = entry.value;
            let path = if step["action"] == "send-file" {
                step["arguments"]["path"].as_str()
            } else if step["operation"]["command"] == "serial-send-file" {
                step["operation"]["arguments"]["path"].as_str()
            } else {
                None
            };
            if let Some(path) = path
                && let Ok(file) = crate::example::resources::package_path(root, path)
                    .and_then(|path| crate::example::safe_io::open_regular(&path))
                && let Ok(metadata) = file.metadata()
            {
                file_sizes.insert(path.to_owned(), metadata.len());
            }
        }
        let mut references = Self {
            wire,
            steps,
            identities: identities.iter().map(|i| (i.id.as_str(), i)).collect(),
            file_sizes,
            summaries: BTreeMap::new(),
        };
        references.collect_summaries(components);
        references
    }

    // Same selection as the Desktop reader: in document order, the
    // first visible Step Reference that still resolves to the Step and
    // carries a non-blank summary supplies it. Hidden subtrees and
    // unresolved identities never do.
    fn collect_summaries(&mut self, blocks: &'a [Component]) {
        for block in blocks.iter().filter(|block| visible(block)) {
            match &block.content {
                ComponentContent::StepReference(props) => {
                    let summary = props.step_summary.as_deref().map(trim_reference_text);
                    if let Some(summary) = summary.filter(|summary| !summary.is_empty())
                        && let Some(target) = self.target(&props.identity, IdentityKind::Step)
                        && self.steps.contains_key(target)
                    {
                        self.summaries
                            .entry(target.to_owned())
                            .or_insert_with(|| summary.to_owned());
                    }
                }
                ComponentContent::Column(props) => self.collect_summaries(&props.children),
                ComponentContent::Row(props) => self.collect_summaries(&props.children),
                ComponentContent::Grid(props) => self.collect_summaries(&props.children),
                ComponentContent::Panel(props) => self.collect_summaries(&props.children),
                _ => {}
            }
        }
    }

    fn scalar(&self, key: &str, value: &Value, zh: bool, ctx: &str) -> String {
        if key == "path"
            && ctx == "serial/send-file"
            && let Some(path) = value.as_str()
            && let Some(size) = self.file_sizes.get(path)
        {
            let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
            return if zh {
                format!("{base}（{size} 個位元組）")
            } else if *size == 1 {
                format!("{base} (1 byte)")
            } else {
                format!("{base} ({size} bytes)")
            };
        }
        scalar_text(key, value, zh, ctx)
    }

    fn target(&self, id: &str, kind: IdentityKind) -> Option<&'a str> {
        self.identities
            .get(id)
            .filter(|i| i.kind == kind)?
            .target
            .as_deref()
    }

    fn former<'b>(&self, id: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.identities
            .get(id)
            .and_then(|i| i.deleted_target.as_deref().or(i.target.as_deref()))
            .unwrap_or(id)
    }

    fn step(&self, id: &str) -> Option<&Step<'a>> {
        self.steps.get(self.target(id, IdentityKind::Step)?)
    }

    fn tools(&self) -> &'a [Value] {
        items(&self.wire["tool_instances"])
    }

    fn tool_by_id(&self, id: &str) -> Option<&'a Value> {
        self.tools().iter().find(|tool| tool["id"] == id)
    }

    /// Custom name plus tool name; the instance name only appears when it is
    /// needed to tell instances apart.
    fn tool_display(&self, tool: &Value, _zh: bool) -> String {
        let name = tool_name(tool["tool"].as_str().unwrap_or_default());
        let display = tool["display_name"]
            .as_str()
            .filter(|name| !name.is_empty());
        let id = tool["id"].as_str().unwrap_or_default();
        match display {
            Some(display) => {
                let duplicated = self
                    .tools()
                    .iter()
                    .filter(|other| other["display_name"].as_str() == Some(display))
                    .count()
                    > 1;
                if duplicated {
                    format!("{display} · {name} ({id})")
                } else {
                    format!("{display} · {name}")
                }
            }
            None => {
                let same_type = self
                    .tools()
                    .iter()
                    .filter(|other| other["tool"] == tool["tool"])
                    .count()
                    > 1;
                if same_type {
                    format!("{name} ({id})")
                } else {
                    name.to_owned()
                }
            }
        }
    }

    fn tool_display_by_id(&self, id: &str, zh: bool) -> Option<String> {
        self.tool_by_id(id).map(|tool| self.tool_display(tool, zh))
    }

    fn background_display(&self, id: &str, zh: bool) -> Option<String> {
        let backgrounds = items(&self.wire["backgrounds"]);
        let background = backgrounds.iter().find(|item| item["id"] == id)?;
        let tool = background["tool_instance_id"]
            .as_str()
            .and_then(|tool_id| self.tool_display_by_id(tool_id, zh));
        let label = tr(zh, "Background", "背景");
        Some(match tool {
            Some(tool) => format!("{label} {id} · {tool}"),
            None => format!("{label} {id}"),
        })
    }

    fn unavailable_text(&self, former: &str, zh: bool) -> String {
        if zh {
            format!("引用已失效：{former}")
        } else {
            format!("Reference unavailable: {former}")
        }
    }

    fn target_display(&self, step: &Value, zh: bool) -> Option<String> {
        if let Some(target) = step["target"].as_str() {
            if step["type"] == "show-message" {
                let window = target.strip_prefix("message-").unwrap_or(target);
                return Some(if zh {
                    format!("訊息 {window}")
                } else {
                    format!("Message {window}")
                });
            }
            return Some(
                self.tool_display_by_id(target, zh)
                    .unwrap_or_else(|| self.unavailable_text(target, zh)),
            );
        }
        step["background_id"].as_str().map(|id| {
            self.background_display(id, zh)
                .unwrap_or_else(|| self.unavailable_text(id, zh))
        })
    }

    /// The step's own label without a custom name, matching the
    /// reader's step label: a background interaction is named by its
    /// interaction kind alone (the command is a parameter, shown in
    /// the overview summary and Arguments, not in the name).
    fn base_label(&self, step: &Value, zh: bool) -> String {
        let kind = step["type"].as_str().unwrap_or_default();
        match kind {
            "tool-action" => {
                let action = step["action"].as_str().unwrap_or_default();
                let tool = step["target"]
                    .as_str()
                    .and_then(|id| self.tool_by_id(id))
                    .and_then(|tool| tool["tool"].as_str())
                    .unwrap_or_default();
                match action_label(tool, action, zh) {
                    Some(label) => label.to_owned(),
                    None => match step["target"]
                        .as_str()
                        .and_then(|id| self.tool_display_by_id(id, zh))
                    {
                        Some(display) => format!("{display} / {action}"),
                        None => action.to_owned(),
                    },
                }
            }
            // The overview title is the plain kind; the summary and
            // the Name field carry the output name.
            "output" => tr(zh, "Output", "輸出").to_owned(),
            "for" => {
                let variable = step["variable"].as_str().unwrap_or_default();
                let start = scalar_text("start", &step["range"]["start"], zh, "");
                let stop = scalar_text("stop", &step["range"]["stop"], zh, "");
                format!("For {variable} = {start}..{stop}")
            }
            "background" => {
                background_action_label(step["action"].as_str().unwrap_or_default(), zh)
                    .map_or_else(
                        || step["action"].as_str().unwrap_or_default().to_owned(),
                        ToOwned::to_owned,
                    )
            }
            "bg-interaction" => {
                let operation = &step["operation"];
                let label = interaction_label(operation["kind"].as_str().unwrap_or_default(), zh)
                    .map_or_else(
                        || operation["kind"].as_str().unwrap_or_default().to_owned(),
                        ToOwned::to_owned,
                    );
                // The name identifies the command it sends; the Type
                // field stays the plain interaction kind.
                if operation["kind"] == "command"
                    && let Some(command) = operation["command"].as_str()
                    && !command.is_empty()
                {
                    let command = command_label(command, zh);
                    if zh {
                        format!("{label}：{command}")
                    } else {
                        format!("{label}: {command}")
                    }
                } else {
                    label
                }
            }
            "string-process" if zh => "字串處理 (String Process)".to_owned(),
            "byte-process" if zh => "位元組處理 (Byte Process)".to_owned(),
            "array-process" if zh => "陣列處理 (Array Process)".to_owned(),
            _ => type_label(kind, zh).map_or_else(|| kind.to_owned(), ToOwned::to_owned),
        }
    }

    fn step_label(&self, step: &Value, zh: bool) -> String {
        let label = self.base_label(step, zh);
        // A custom step name leads; the action stays visible for context.
        if step["type"] != "output"
            && let Some(name) = step["name"].as_str().filter(|name| !name.is_empty())
            && name != label
        {
            return format!("{name}{}", paren(zh, &label));
        }
        label
    }

    /// The Name field alone: a set-variable step is named by the
    /// variable it sets, like an output by its output name, matching
    /// the reader. Other steps keep their label.
    fn step_name(&self, step: &Value, zh: bool) -> String {
        if step["type"] == "output" && step["name"].as_str().is_some_and(|name| !name.is_empty()) {
            let name = step["name"].as_str().unwrap_or_default();
            if zh {
                format!("輸出：{name}")
            } else {
                format!("Output: {name}")
            }
        } else if step["type"] == "set-variable"
            && step["name"].as_str().is_none_or(|name| name.is_empty())
        {
            let variable = step["variable"].as_str().unwrap_or_default();
            if zh {
                format!("設定變數：{variable}")
            } else {
                format!("Set Variable: {variable}")
            }
        } else {
            self.step_label(step, zh)
        }
    }

    fn condition_text(&self, step: &Value, zh: bool) -> String {
        let left = self.value_text(&step["left"], zh, "left", "");
        let right = self.value_text(&step["right"], zh, "right", "");
        let operator = operator_symbol(step["operator"].as_str().unwrap_or_default(), zh);
        format!("{left} {operator} {right}")
    }

    fn entries_text(&self, value: &Value, zh: bool, ctx: &str) -> String {
        entries(value)
            .into_iter()
            .map(|(key, item)| {
                let text = self.value_text(item, zh, key, ctx);
                // A fixed channel reads as CH1 on its own; a bound
                // channel keeps its label so the source is identifiable.
                if key == "channel" && !item.is_object() {
                    text
                } else if zh {
                    format!("{}：{text}", label(key, zh, ctx))
                } else {
                    format!("{}: {text}", label(key, zh, ctx))
                }
            })
            .collect::<Vec<_>>()
            .join(if zh { "、" } else { ", " })
    }

    /// Effective parameters for the overview: a bound parameter is shown
    /// by its data source alone, never beside the stored fixed value the
    /// workflow will replace. Binding-only keys are included too.
    fn effective_text(
        &self,
        tool: &str,
        action: &str,
        arguments: &Value,
        bindings: &Value,
        zh: bool,
        ctx: &str,
    ) -> String {
        self.entries_text(
            &parameter_value(tool, action, arguments, bindings, true),
            zh,
            ctx,
        )
    }

    /// One show-message field with its newline flag, matching the
    /// editor: the flag is part of the field, not decoration.
    fn show_field_text(&self, field: &Value, zh: bool) -> String {
        self.show_field_text_prefixed(field, zh, true)
    }

    fn show_field_text_prefixed(&self, field: &Value, zh: bool, prefixed: bool) -> String {
        let newline = if field["newline"] == true {
            tr(zh, "On", "開啟")
        } else {
            tr(zh, "Off", "關閉")
        };
        let flag = if zh {
            format!("在此欄位後換行：{newline}")
        } else {
            format!("Newline after this field: {newline}")
        };
        let body = match field["kind"].as_str() {
            Some("text") => {
                let text = field["text"].as_str().unwrap_or_default();
                let text = if text.is_empty() {
                    empty_text(zh)
                } else {
                    text
                };
                if !prefixed {
                    text.to_owned()
                } else if zh {
                    format!("文字：{text}")
                } else {
                    format!("Text: {text}")
                }
            }
            Some("output") => {
                let source = self.step_output_text(
                    field["step_id"].as_str().unwrap_or_default(),
                    field["pointer"].as_str().unwrap_or_default(),
                    zh,
                );
                if !prefixed {
                    source
                } else if zh {
                    format!("輸出：{source}")
                } else {
                    format!("Output: {source}")
                }
            }
            _ => self.value_text(field, zh, "fields", "show-message"),
        };
        format!("{body} · {flag}")
    }

    fn summary(&self, step: &Value, zh: bool) -> String {
        let kind = step["type"].as_str().unwrap_or_default();
        let join = |parts: Vec<String>| {
            parts
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(if zh { "、" } else { ", " })
        };
        match kind {
            "tool-action" => {
                let tool = step["target"].as_str().and_then(|id| self.tool_by_id(id));
                let ctx = format!(
                    "{}/{}",
                    tool.and_then(|tool| tool["tool"].as_str())
                        .unwrap_or_default(),
                    step["action"].as_str().unwrap_or_default()
                );
                let mut parts = Vec::new();
                // Name the target only when it distinguishes this step.
                if let Some(tool) = tool
                    && (tool["display_name"]
                        .as_str()
                        .is_some_and(|name| !name.is_empty())
                        || self
                            .tools()
                            .iter()
                            .filter(|other| other["tool"] == tool["tool"])
                            .count()
                            > 1)
                {
                    parts.push(self.tool_display(tool, zh));
                }
                let arguments = self.effective_text(
                    tool.and_then(|tool| tool["tool"].as_str())
                        .unwrap_or_default(),
                    step["action"].as_str().unwrap_or_default(),
                    &step["arguments"],
                    &step["bindings"],
                    zh,
                    &ctx,
                );
                if !arguments.is_empty() {
                    parts.push(arguments);
                }
                join(parts)
            }
            "wait" => self.scalar("duration_ms", &step["duration_ms"], zh, "wait-summary"),
            "output" => {
                let source = self.value_text(&step["value"], zh, "value", "");
                let name = step["name"].as_str().unwrap_or_default();
                let mut parts = vec![if zh {
                    format!("{name}：{source}")
                } else {
                    format!("{name}: {source}")
                }];
                if let Some(page) = step["page"].as_str().filter(|page| !page.is_empty()) {
                    parts.push(if zh {
                        format!("頁面名稱：{page}")
                    } else {
                        format!("Page name: {page}")
                    });
                }
                // The time format changes how the value reads, so the
                // overview carries it like the full parameters do.
                match step["time_format"]["kind"].as_str() {
                    Some("elapsed-time") => {
                        let format =
                            scalar_text("format", &step["time_format"]["format"], zh, "output");
                        parts.push(if zh {
                            format!("時間格式：{format}")
                        } else {
                            format!("Time Format: {format}")
                        });
                    }
                    Some("timestamp") => {
                        for (key, en, zh_text) in [
                            ("include_date", "Include Date", "包含日期"),
                            ("include_utc_offset", "Include UTC Offset", "包含 UTC 時差"),
                        ] {
                            if step["time_format"][key].is_boolean() {
                                let state =
                                    scalar_text(key, &step["time_format"][key], zh, "output");
                                parts.push(if zh {
                                    format!("{zh_text}：{state}")
                                } else {
                                    format!("{en}: {state}")
                                });
                            }
                        }
                    }
                    _ => {}
                }
                join(parts)
            }
            "set-variable" => {
                let variable = step["variable"].as_str().unwrap_or_default();
                let source = self.value_text(&step["value"], zh, "value", "");
                if zh {
                    format!("{variable}：{source}")
                } else {
                    format!("{variable}: {source}")
                }
            }
            "if" => self.condition_text(step, zh),
            "while" => {
                let condition = self.condition_text(step, zh);
                let limit = self.scalar("max_iterations", &step["max_iterations"], zh, "");
                if zh {
                    format!("{condition}、最多迭代次數：{limit}")
                } else {
                    format!("{condition}, Max iterations: {limit}")
                }
            }
            "for" => {
                let step_value = &step["range"]["step"];
                if meaningful(step_value) && !decimal_is_one(step_value) {
                    let text = self.scalar("step", step_value, zh, "");
                    if zh {
                        format!("步進 {text}")
                    } else {
                        format!("Step {text}")
                    }
                } else {
                    String::new()
                }
            }
            "assert" => {
                let condition = self.condition_text(step, zh);
                match step["message"].as_str().filter(|text| !text.is_empty()) {
                    Some(message) if zh => format!("{condition}、失敗訊息：{message}"),
                    Some(message) => format!("{condition}, Failure message: {message}"),
                    None => condition,
                }
            }
            "show-message" => {
                let mut parts = Vec::new();
                if let Some(target) = self.target_display(step, zh) {
                    parts.push(target);
                }
                let fields = items(&step["fields"])
                    .iter()
                    .filter(|field| meaningful(field))
                    .map(|field| self.show_field_text_prefixed(field, zh, false))
                    .collect::<Vec<_>>()
                    .join(if zh { "、" } else { ", " });
                if !fields.is_empty() {
                    parts.push(fields);
                }
                join(parts)
            }
            "string-process" | "byte-process" | "array-process" => {
                let operation = process_operation_name(
                    step["operation"]
                        .as_str()
                        .or(step["operation"]["kind"].as_str())
                        .unwrap_or_default(),
                    zh,
                )
                .map_or_else(
                    || {
                        step["operation"]
                            .as_str()
                            .or(step["operation"]["kind"].as_str())
                            .unwrap_or_default()
                            .to_owned()
                    },
                    ToOwned::to_owned,
                );
                let operation = if zh {
                    format!("操作：{operation}")
                } else {
                    format!("Operation: {operation}")
                };
                let arguments = self.entries_text(&step["arguments"], zh, &process_ctx(step));
                let mut parts = vec![operation, arguments];
                // Byte order / number format are parameters of their
                // own, listed after the inputs like the reader.
                if step["operation"].is_object() {
                    let rest = except(&step["operation"], &["kind"]);
                    if meaningful(&rest) {
                        parts.push(self.entries_text(&rest, zh, &process_ctx(step)));
                    }
                }
                join(parts)
            }
            "background" => {
                let mut parts = Vec::new();
                if let Some(target) = self.target_display(step, zh) {
                    parts.push(target);
                }
                // Capture off is an explicit setting, not an absence:
                // a worker started without capture must not read like
                // one that records.
                if step["capture"].is_boolean()
                    && (matches!(step["action"].as_str(), Some("worker-on" | "worker-off"))
                        || step["capture"] == true)
                {
                    let state = if step["capture"] == true {
                        tr(zh, "On", "開啟")
                    } else {
                        tr(zh, "Off", "關閉")
                    };
                    parts.push(if zh {
                        format!("同步擷取：{state}")
                    } else {
                        format!("Simultaneous Capture: {state}")
                    });
                }
                join(parts)
            }
            "bg-interaction" => {
                let mut parts = Vec::new();
                if let Some(target) = self.target_display(step, zh) {
                    parts.push(target);
                }
                let operation = &step["operation"];
                match operation["kind"].as_str() {
                    Some("command") => {
                        // The title already names the command; the
                        // summary carries its parameters only.
                        // Bound command parameters show their source
                        // alone, like tool actions.
                        let (tool, action, ctx) = match operation["command"].as_str() {
                            Some("serial-send") => ("serial", "send", "serial/send"),
                            Some("serial-send-file") => ("serial", "send-file", "serial/send-file"),
                            _ => ("", "", ""),
                        };
                        let arguments = self.effective_text(
                            tool,
                            action,
                            &operation["arguments"],
                            &operation["bindings"],
                            zh,
                            ctx,
                        );
                        if !arguments.is_empty() {
                            parts.push(arguments);
                        }
                        if operation["wait_for_completion"].is_boolean() {
                            let state = if operation["wait_for_completion"] == true {
                                tr(zh, "On", "開啟")
                            } else {
                                tr(zh, "Off", "關閉")
                            };
                            parts.push(if zh {
                                format!("等待完成：{state}")
                            } else {
                                format!("Wait for Completion: {state}")
                            });
                        }
                    }
                    Some("get-buffer-data") => {
                        if operation["read_mode"].is_string() {
                            let text = scalar_text(
                                "read_mode",
                                &operation["read_mode"],
                                zh,
                                "bg-interaction",
                            );
                            parts.push(if zh {
                                format!("讀取模式：{text}")
                            } else {
                                format!("Read Mode: {text}")
                            });
                        }
                        match operation["selection"]["kind"].as_str() {
                            Some("all") => {
                                parts.push(tr(zh, "Get Mode: All", "取得模式：全部").to_owned())
                            }
                            Some("count") => {
                                let count = self.value_text(
                                    &operation["selection"]["count"],
                                    zh,
                                    "count",
                                    "",
                                );
                                parts.push(if zh {
                                    format!("Count（組數）：{count}")
                                } else {
                                    format!("Count: {count}")
                                });
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        if meaningful(&operation["arguments"]) {
                            parts.push(self.entries_text(&operation["arguments"], zh, ""));
                        }
                        if meaningful(&operation["bindings"]) {
                            parts.push(self.entries_text(&operation["bindings"], zh, ""));
                        }
                    }
                }
                if let Some(source) = operation["source_step"].as_str()
                    && !source.is_empty()
                {
                    let text = self.step_reference_text(source, zh);
                    parts.push(if zh {
                        format!("來源背景命令步驟：{text}")
                    } else {
                        format!("Source BG Command Step: {text}")
                    });
                }
                if meaningful(&step["timeout_ms"]) {
                    let timeout = number_text(&step["timeout_ms"]);
                    parts.push(if zh {
                        format!("步驟逾時（ms）：{timeout}")
                    } else {
                        format!("Step timeout (ms): {timeout}")
                    });
                }
                join(parts)
            }
            _ => self.entries_text(
                &except(
                    step,
                    &["id", "type", "name", "steps", "then_steps", "else_steps"],
                ),
                zh,
                kind,
            ),
        }
    }

    /// A step named by position and action, for source-step references
    /// that point at the step itself rather than one result field.
    fn step_reference_text(&self, step_id: &str, zh: bool) -> String {
        match self.steps.get(step_id) {
            Some(entry) => {
                let label = self.step_label(entry.value, zh);
                if zh {
                    format!("第 {} 步 · {label}", entry.position)
                } else {
                    format!("Step {} · {label}", entry.position)
                }
            }
            None => self.unavailable_text(step_id, zh),
        }
    }

    fn step_output_text(&self, step_id: &str, pointer: &str, zh: bool) -> String {
        let Some(entry) = self.steps.get(step_id) else {
            // A deleted or unknown source is reported as unavailable; it is
            // never presented as a fixed value or a same-named new step.
            return self.unavailable_text(step_id, zh);
        };
        let wavegen = entry.value["target"]
            .as_str()
            .and_then(|id| self.tool_by_id(id))
            .is_some_and(|tool| tool["tool"] == "wavegen");
        let field = pointer_label(pointer, entry.value, wavegen, zh);
        if zh {
            format!("取第 {} 步的{field}", entry.position)
        } else if pointer.is_empty() {
            format!("Result from step {}", entry.position)
        } else {
            format!("{field} from step {}", entry.position)
        }
    }

    /// Data-source values (literal / variable / step output / expression /
    /// elapsed time / timestamp, plus show-message output fields) as text.
    /// Returns `None` for ordinary values.
    fn source_text(&self, value: &Value, zh: bool, key: &str, ctx: &str) -> Option<String> {
        let object = value.as_object()?;
        if object.get("kind").and_then(Value::as_str) == Some("output")
            && let Some(step_id) = object.get("step_id").and_then(Value::as_str)
        {
            let pointer = object
                .get("pointer")
                .and_then(Value::as_str)
                .unwrap_or_default();
            return Some(self.step_output_text(step_id, pointer, zh));
        }
        if object.get("kind").and_then(Value::as_str) == Some("text")
            && let Some(text) = object.get("text").and_then(Value::as_str)
        {
            return Some(if text.is_empty() {
                empty_text(zh).to_owned()
            } else {
                text.to_owned()
            });
        }
        match object.get("source").and_then(Value::as_str)? {
            "literal" => Some(match object.get("value") {
                Some(inner) if !inner.is_null() => {
                    // A literal bound to a parameter carries that
                    // parameter's unit and enumeration, like the
                    // stored value it replaces.
                    let text = if inner.is_object() || inner.is_array() {
                        self.value_text(inner, zh, key, ctx)
                    } else {
                        self.scalar(key, inner, zh, ctx)
                    };
                    if zh {
                        format!("固定值 {text}")
                    } else {
                        format!("Fixed value {text}")
                    }
                }
                _ => tr(zh, "(no value)", "（無值）").to_owned(),
            }),
            "variable" => {
                let variable = object
                    .get("variable")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(if zh {
                    format!("變數「{variable}」的值")
                } else {
                    format!("the value of variable \"{variable}\"")
                })
            }
            "step-output" => {
                let step_id = object
                    .get("step_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let pointer = object
                    .get("pointer")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(self.step_output_text(step_id, pointer, zh))
            }
            "expression" => {
                let operator = object
                    .get("operator")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let left = object
                    .get("left")
                    .map_or_else(String::new, |left| self.value_text(left, zh, "left", ""));
                Some(match object.get("right") {
                    Some(right) => format!(
                        "{left} {} {}",
                        operator_symbol(operator, zh),
                        self.value_text(right, zh, "right", "")
                    ),
                    None => format!("{}({left})", operator_symbol(operator, zh)),
                })
            }
            "elapsed-time" => Some(tr(zh, "Elapsed time", "經過時間").to_owned()),
            "timestamp" => Some(tr(zh, "Timestamp", "時間戳記").to_owned()),
            _ => None,
        }
    }

    /// Chart source: each output field traced back to the step that
    /// produces it, matching the Desktop reader. A missing output step
    /// is reported as unavailable, never matched to a same-named step
    /// on another page.
    /// Where one output field's values come from, traced to the
    /// producing step on the chart's page.
    fn output_source_text(&self, chart: &Value, name: &str, zh: bool) -> String {
        let page = chart["page"].as_str().unwrap_or_default();
        let producer = self.steps.values().find(|entry| {
            entry.value["type"] == "output"
                && entry.value["name"] == name
                && entry.value["page"] == page
        });
        producer.map_or_else(
            || self.unavailable_text(name, zh),
            |entry| self.value_text(&entry.value["value"], zh, "value", ""),
        )
    }

    fn chart_source_html(&self, chart: &Value, zh: bool) -> String {
        if !chart["source"].is_null() {
            // The kind only says "background"; the background, field
            // and X axis are the teaching content.
            let source = except(&chart["source"], &["kind"]);
            return self.value_html(&source, zh, "source", "chart");
        }
        let page = chart["page"].as_str().unwrap_or_default();
        let mut rows: Vec<String> = Vec::new();
        if !page.is_empty() {
            rows.push(format!(
                "<li><span class=\"ref-key\">{}{}</span>{}</li>",
                escape(tr(zh, "Page", "頁面")),
                if zh { "：" } else { ": " },
                escape(page)
            ));
        }
        for output in items(&chart["outputs"]) {
            let Some(name) = output.as_str() else {
                continue;
            };
            let source = self.output_source_text(chart, name, zh);
            rows.push(format!(
                "<li><span class=\"ref-key\">{}{}</span>{}{}</li>",
                escape(tr(zh, "Output field", "輸出欄位")),
                if zh { "：" } else { ": " },
                escape(name),
                escape(&paren(zh, &source))
            ));
        }
        if rows.is_empty() {
            String::new()
        } else {
            format!("<ul class=\"ref-fields\">{}</ul>", rows.concat())
        }
    }

    fn value_text(&self, value: &Value, zh: bool, key: &str, ctx: &str) -> String {
        if let Some(source) = self.source_text(value, zh, key, ctx) {
            return source;
        }
        match value {
            Value::Array(list) => list
                .iter()
                .filter(|item| meaningful(item))
                .map(|item| self.value_text(item, zh, key, ctx))
                .collect::<Vec<_>>()
                .join(if zh { "、" } else { ", " }),
            Value::Object(_) => self.entries_text(value, zh, ctx),
            _ => self.scalar(key, value, zh, ctx),
        }
    }

    /// HTML for a value: scalars inline, objects and complex arrays as
    /// grouped lists. Every dynamic string is escaped.
    fn value_html(&self, value: &Value, zh: bool, key: &str, ctx: &str) -> String {
        if value["source"] == "literal"
            && let Some(inner) = value.get("value")
            && (inner.is_object() || inner.is_array())
        {
            // A fixed array/object is still a fixed value, like the
            // reader prints it, not a bare list.
            let rendered = self.value_html(inner, zh, key, ctx);
            let prefix = tr(zh, "Fixed value", "固定值");
            return if rendered.starts_with('<') {
                format!("{prefix}{rendered}")
            } else {
                format!("{prefix} {rendered}")
            };
        }
        if let Some(source) = self.source_text(value, zh, key, ctx) {
            return escape(&source);
        }
        // Show-message fields keep their newline flags in Arguments
        // and Bindings alike; the generic object rendering would drop
        // the flag behind the field's text or source.
        if ctx == "show-message"
            && matches!(key, "fields" | "bindings")
            && let Value::Array(list) = value
        {
            let kept: Vec<&Value> = list.iter().filter(|item| meaningful(item)).collect();
            if kept.is_empty() {
                return String::new();
            }
            let mut html = String::from("<ul>");
            for field in kept {
                html.push_str(&format!(
                    "<li>{}</li>",
                    escape(&self.show_field_text(field, zh))
                ));
            }
            html.push_str("</ul>");
            return html;
        }
        match value {
            Value::Object(_) => {
                let rows = entries(value);
                if rows.is_empty() {
                    return String::new();
                }
                let mut html = String::from("<ul class=\"ref-fields\">");
                for (child_key, child) in rows {
                    let child_ctx = child_context(ctx, child_key);
                    let rendered = self.entry_html(child_key, child, zh, &child_ctx);
                    if rendered.is_empty() {
                        continue;
                    }
                    // A fixed channel reads as CH1 on its own, like
                    // the reader; a bound channel keeps its label.
                    if (child_key == "channel" && !child.is_object() && !child.is_array())
                        || label(child_key, zh, ctx).is_empty()
                    {
                        html.push_str(&format!("<li>{rendered}</li>"));
                    } else {
                        html.push_str(&format!(
                            "<li><span class=\"ref-key\">{}{}</span>{rendered}</li>",
                            escape(&label(child_key, zh, ctx)),
                            if zh { "：" } else { ": " }
                        ));
                    }
                }
                html.push_str("</ul>");
                html
            }
            Value::Array(list) => {
                let kept: Vec<(usize, &Value)> = list
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| meaningful(item))
                    .collect();
                if kept.is_empty() {
                    return String::new();
                }
                if kept
                    .iter()
                    .all(|(_, item)| !item.is_object() && !item.is_array())
                {
                    return escape(
                        &kept
                            .iter()
                            .map(|(_, item)| self.scalar(key, item, zh, ctx))
                            .collect::<Vec<_>>()
                            .join(if zh { "、" } else { ", " }),
                    );
                }
                let mut html = String::from("<ul>");
                for (index, item) in kept {
                    // Original positions stay visible when meaningless
                    // entries were omitted from the list.
                    html.push_str(&format!(
                        "<li>{}. {}</li>",
                        index + 1,
                        self.value_html(item, zh, key, ctx)
                    ));
                }
                html.push_str("</ul>");
                html
            }
            _ => escape(&self.scalar(key, value, zh, ctx)),
        }
    }

    fn entry_html(&self, key: &str, value: &Value, zh: bool, ctx: &str) -> String {
        match key {
            "target" if value.is_string() => {
                let id = value.as_str().unwrap_or_default();
                if ctx == "show-message" {
                    let window = id.strip_prefix("message-").unwrap_or(id);
                    return escape(&if zh {
                        format!("訊息 {window}")
                    } else {
                        format!("Message {window}")
                    });
                }
                escape(
                    &self
                        .tool_display_by_id(id, zh)
                        .unwrap_or_else(|| self.unavailable_text(id, zh)),
                )
            }
            "background_id" | "tool_instance_id" if value.is_string() => {
                let id = value.as_str().unwrap_or_default();
                let display = if key == "background_id" {
                    self.background_display(id, zh)
                } else {
                    self.tool_display_by_id(id, zh)
                };
                escape(&display.unwrap_or_else(|| self.unavailable_text(id, zh)))
            }
            "source_step" if value.is_string() => {
                escape(&self.step_reference_text(value.as_str().unwrap_or_default(), zh))
            }
            "step_id" if value.is_string() => {
                escape(&self.step_output_text(value.as_str().unwrap_or_default(), "", zh))
            }
            "operation" if value.is_object() => {
                let kind = value["kind"].as_str().unwrap_or_default();
                let name = interaction_label(kind, zh)
                    .or_else(|| process_operation_name(kind, zh))
                    .map_or_else(|| kind.to_owned(), ToOwned::to_owned);
                let rest = except(value, &["kind"]);
                if !meaningful(&rest) {
                    return escape(&name);
                }
                // A background Serial command's nested arguments are
                // Serial parameters: the file size, File label and
                // visible control characters apply exactly as in the
                // foreground action.
                let serial_ctx = match value["command"].as_str() {
                    Some("serial-send") => Some("serial/send"),
                    Some("serial-send-file") => Some("serial/send-file"),
                    _ => None,
                };
                if kind != "command" || serial_ctx.is_none() {
                    return format!("{}{}", escape(&name), self.value_html(&rest, zh, key, ctx));
                }
                let serial_ctx = serial_ctx.unwrap();
                let mut html = format!("{}<ul class=\"ref-fields\">", escape(&name));
                for (child_key, child) in entries(&rest) {
                    let child_ctx = if matches!(child_key, "arguments" | "bindings") {
                        serial_ctx
                    } else {
                        ctx
                    };
                    let rendered = self.entry_html(child_key, child, zh, child_ctx);
                    if rendered.is_empty() {
                        continue;
                    }
                    html.push_str(&format!(
                        "<li><span class=\"ref-key\">{}{}</span>{rendered}</li>",
                        escape(&label(child_key, zh, ctx)),
                        if zh { "：" } else { ": " }
                    ));
                }
                html.push_str("</ul>");
                html
            }
            _ => self.value_html(value, zh, key, ctx),
        }
    }
}

/// Process arguments carry their operation in the context so the
/// input label can name its type (Hex string, number or text).
fn process_ctx(step: &Value) -> String {
    let kind = step["type"].as_str().unwrap_or_default();
    let operation = step["operation"]
        .as_str()
        .or(step["operation"]["kind"].as_str())
        .unwrap_or_default();
    format!("{kind}:{operation}")
}

fn is_process_ctx(ctx: &str) -> bool {
    ctx.starts_with("string-process")
        || ctx.starts_with("byte-process")
        || ctx.starts_with("array-process")
}

/// Known tool parameters. A known parameter that cannot take effect
/// for the selected tool/action/mode is a stored residue from another
/// mode, not teaching content; unknown keys are always retained so
/// new data stays recognizable. This mirrors the reader's
/// applicability rules, which follow Core validation (Serial receive
/// modes, Electronic Load setpoint modes, per-action parameter sets).
const KNOWN_PARAMS: &[&str] = &[
    "channel",
    "source_channel",
    "channels",
    "voltage",
    "current",
    "frequency",
    "amplitude",
    "resistance",
    "power",
    "vdrop",
    "mode",
    "range",
    "rise_slew",
    "fall_slew",
    "path",
    "tx_format",
    "tx_value",
    "delimiter_format",
    "delimiter_value",
    "receive_mode",
    "max_bytes",
    "expected_bytes",
    "idle_gap_ms",
    "fail_on_read_timeout",
    "enable_rx_text",
    "on",
    "off",
    "volts_per_division",
    "volts",
    "seconds_per_division",
    "seconds",
    "level",
    "slope",
    "item",
    "trigger_timeout_ms",
    "trigger_poll_interval_ms",
    "points",
    "format",
    "acquire_mode",
];

/// Parameters that can take effect, or `None` when the tool, action
/// or mode is unknown and gating must not guess.
fn applicable_params(tool: &str, action: &str, args: &Value) -> Option<Vec<&'static str>> {
    let serial_rx = |mode: &str| -> Option<Vec<&'static str>> {
        let base = ["receive_mode", "fail_on_read_timeout", "enable_rx_text"];
        let extra: &[&str] = match mode {
            "delimiter" => &["delimiter_format", "delimiter_value", "max_bytes"],
            "fixed" => &["expected_bytes"],
            "idle" => &["idle_gap_ms", "max_bytes"],
            "single" => &["max_bytes"],
            _ => return None,
        };
        Some(base.into_iter().chain(extra.iter().copied()).collect())
    };
    match tool {
        "meters" => (action == "measure").then(Vec::new),
        "powers" => match action {
            "set-output" => Some(vec!["channel", "voltage", "current"]),
            "measure" | "output-on" | "output-off" | "protection-status" => Some(vec!["channel"]),
            _ => None,
        },
        "serial" => match action {
            "send" => Some(vec!["tx_format", "tx_value"]),
            "send-file" => Some(vec!["path"]),
            "receive" | "query" => {
                let mode = args["receive_mode"]
                    .as_str()
                    .unwrap_or(if action == "receive" {
                        "single"
                    } else {
                        "delimiter"
                    });
                serial_rx(mode).map(|rx| {
                    if action == "query" {
                        ["tx_format", "tx_value"].into_iter().chain(rx).collect()
                    } else {
                        rx
                    }
                })
            }
            _ => None,
        },
        "scopes" => {
            let table: &[&str] = match action {
                "channel-display" => &["channel", "on", "off"],
                "channel-scale" => &["channel", "volts_per_division"],
                "channel-offset" => &["channel", "volts"],
                "timebase-scale" => &["seconds_per_division"],
                "timebase-position" => &["seconds"],
                "trigger-edge" => &["source_channel", "level", "slope"],
                "single-wait" => &["trigger_timeout_ms", "trigger_poll_interval_ms"],
                "measure" => &["channel", "item"],
                "capture" => &["channel", "points"],
                "screenshot" => &["format"],
                "autoscale" => &["source_channel", "acquire_mode", "channels"],
                _ => return None,
            };
            Some(table.to_vec())
        }
        "electronicload" => {
            if action != "set-load" {
                return matches!(
                    action,
                    "input-on"
                        | "input-off"
                        | "measure"
                        | "input-state"
                        | "readback"
                        | "protection-status"
                )
                .then(Vec::new);
            }
            let setpoint: &[&str] = match args["mode"].as_str() {
                Some("CC") => &["current", "rise_slew", "fall_slew"],
                Some("CV") => &["voltage"],
                Some("CR") => &["resistance"],
                Some("CW") => &["power"],
                Some("CR-LED") => &["resistance", "vdrop"],
                _ => return None,
            };
            let mut keys = vec!["mode"];
            if args["mode"] != "CW" {
                keys.push("range");
            }
            keys.extend(setpoint);
            Some(keys)
        }
        _ => None,
    }
}

/// Effective parameter object for one action. In overview mode a
/// bound parameter replaces its stored fixed value; in Arguments
/// mode only stored parameters show. Either way, execution defaults
/// the wire may omit are restored (Core applies them when the key
/// is absent and unbound) and known residues from another mode are
/// dropped. Explicit values are never overwritten.
fn parameter_value(
    tool: &str,
    action: &str,
    arguments: &Value,
    bindings: &Value,
    effective: bool,
) -> Value {
    let mut params = arguments.as_object().cloned().unwrap_or_default();
    if effective && let Some(bindings) = bindings.as_object() {
        for (key, value) in bindings {
            params.insert(key.clone(), value.clone());
        }
    }
    let bound = |key: &str| {
        bindings
            .as_object()
            .is_some_and(|bindings| bindings.contains_key(key))
    };
    let mut defaults: Vec<(&str, Value)> = Vec::new();
    if tool == "serial" && matches!(action, "receive" | "query") {
        // Core: receive defaults to a single read, query to a
        // delimiter; the byte cap defaults to 1024 outside fixed
        // length, and both RX switches default off.
        let mode = arguments["receive_mode"]
            .as_str()
            .unwrap_or(if action == "receive" {
                "single"
            } else {
                "delimiter"
            })
            .to_owned();
        defaults.push(("receive_mode", json!(mode)));
        if mode != "fixed" {
            defaults.push(("max_bytes", json!(1024)));
        }
        defaults.push(("fail_on_read_timeout", json!(false)));
        defaults.push(("enable_rx_text", json!(false)));
    }
    if tool == "scopes" && action == "single-wait" {
        defaults.push(("trigger_timeout_ms", json!(5000)));
        defaults.push(("trigger_poll_interval_ms", json!(100)));
    }
    if tool == "scopes" && action == "screenshot" {
        // Core prepares a PNG screenshot when no format is stored,
        // and the editor shows PNG for an omitted format.
        defaults.push(("format", json!("png")));
    }
    for (key, value) in defaults {
        if !params.contains_key(key) && !bound(key) {
            params.insert(key.to_owned(), value);
        }
    }
    let value = Value::Object(params);
    let Some(applicable) = applicable_params(tool, action, &value) else {
        return value;
    };
    Value::Object(
        value
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| {
                !KNOWN_PARAMS.contains(&key.as_str()) || applicable.contains(&key.as_str())
            })
            .map(|(key, item)| (key.clone(), item.clone()))
            .collect(),
    )
}

fn child_context(ctx: &str, key: &str) -> String {
    // Chart series names are author-chosen keys; keep them verbatim
    // instead of translating them as field names. Setup channel
    // records are not series: their inner keys are real settings with
    // their own labels, so they keep the setup context.
    if ctx == "series" {
        // Below an author-chosen series name, keys are settings again.
        "chart".to_owned()
    } else if ctx.starts_with("chart")
        && matches!(key, "series" | "series_colors" | "marker_styles" | "line")
    {
        "series".to_owned()
    } else if ctx.starts_with("setup:")
        && matches!(key, "protection" | "von" | "acquisition" | "channels")
    {
        format!("{ctx}/{key}")
    } else {
        ctx.to_owned()
    }
}

/// Meaningless values (null, empty objects, empty lists, and containers of
/// only those) are omitted; 0, false and empty strings are kept.
fn meaningful(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Array(list) => list.iter().any(meaningful),
        Value::Object(map) => map.values().any(meaningful),
        _ => true,
    }
}

fn meaningful_entry(key: &str, value: &Value) -> bool {
    // An explicit null iteration limit means "unlimited", which is a real
    // setting rather than an absent one.
    meaningful(value) || (key == "max_iterations" && value.is_null())
}

/// Object entries worth showing, in a readable canonical order. The wire
/// object itself does not retain author order, so known fields follow the
/// order operators see in the editors; unknown fields keep their keys.
fn entries(value: &Value) -> Vec<(&str, &Value)> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut rows: Vec<(&str, &Value)> = map
        .iter()
        .filter(|(key, item)| meaningful_entry(key, item))
        .map(|(key, item)| (key.as_str(), item))
        .collect();
    rows.sort_by(|a, b| key_rank(a.0).cmp(&key_rank(b.0)).then_with(|| a.0.cmp(b.0)));
    rows
}

fn key_rank(key: &str) -> usize {
    const ORDER: &[&str] = &[
        "name",
        "title",
        "page",
        "outputs",
        "type",
        "kind",
        "transport",
        "baud",
        "data_bits",
        "parity",
        "stop_bits",
        "flow_control",
        "measurement",
        "range_mode",
        "manual_range",
        "nplc",
        "auto_zero",
        "dcv_input_impedance",
        "current_terminal",
        "vm_comp_slope",
        "trigger_mode",
        "hw_trigger_slope",
        "hw_trigger_delay_s",
        "sample_count",
        "buffer_drain_size",
        "allow_buffer_overflow_risk",
        "mode",
        "channel",
        "source_channel",
        "waveform",
        "voltage",
        "current",
        "resistance",
        "power",
        "vdrop",
        "rise_slew",
        "fall_slew",
        "frequency",
        "amplitude",
        "offset",
        "phase",
        "duty_cycle",
        "path",
        "variable",
        "value",
        "left",
        "operator",
        "right",
        "start",
        "stop",
        "step",
        "duration_ms",
        "timeout_ms",
        "connect_timeout_ms",
        "io_timeout_ms",
        "max_iterations",
        "target",
        "background_id",
        "action",
        "operation",
        "arguments",
        "bindings",
        "fields",
        "message",
        "capture",
        "range",
        "selection",
        "count",
        "read_mode",
        "command",
        "wait_for_completion",
        "source_step",
        "scatter_x_output",
        "scatter",
        "line",
        "series",
        "marker_styles",
        "series_colors",
        "show_legend",
        "legend_position",
        "image_background",
        "show_all_raw_data",
        "zoom",
        "enabled",
        "show_slider",
        "field",
        "x_axis",
        "y_axis",
        "combo",
        "right_axis",
        "histogram",
        "box_plot",
        "min",
        "max",
        "interval",
        "show_labels",
        "show_ticks",
        "show_major_grid",
        "display",
        "marker_size",
        "line_width",
        "show_normal_curve",
        "mean",
        "std_dev",
        "show_outliers",
        "hw_trigger_slope",
        "hw_trigger_delay_s",
        "buffer_drain_size",
        "allow_buffer_overflow_risk",
        "protection",
        "acquisition",
        "channels",
        "average",
        "von",
        "software_current_enabled",
        "software_current_limit",
        "software_current_delay",
        "software_power_limit",
        "software_power_delay",
        "hardware_power_limit",
        "ovp_voltage",
        "ocp",
        "ocp_delay",
        "ocp_delay_trigger",
        "coupling",
        "probe_ratio",
        "bandwidth_limit",
        "invert",
        "units",
        "acquisition_type",
        "average_count",
        "host",
        "port",
        "tx_format",
        "tx_value",
        "delimiter_format",
        "delimiter_value",
        "receive_mode",
        "expected_bytes",
        "idle_gap_ms",
        "trigger_timeout_ms",
        "trigger_poll_interval_ms",
        "acquire_mode",
        "input",
        "start_index",
        "append",
        "search",
        "replacement",
        "byte_index",
        "byte_count",
        "index",
        "byte_order",
        "number_format",
        "time_format",
        "include_date",
        "include_utc_offset",
        "newline",
        "text",
        "max_bytes",
        "fail_on_read_timeout",
        "enable_rx_text",
        "markers",
        "shape",
        "size",
        "fill_color",
        "border_color",
        "axis",
    ];
    ORDER
        .iter()
        .position(|known| *known == key)
        .unwrap_or(ORDER.len())
}

fn empty_text(zh: bool) -> &'static str {
    tr(zh, "(empty)", "（空字串）")
}

/// Numbers read as the Desktop reader prints them (JavaScript number
/// formatting): integers without a trailing ".0", decimal notation
/// down to 1e-6 and up to 1e21, and exact integer lexemes preserved.
/// Negative zero keeps its sign, matching the reader: the sign is
/// part of the value the author set.
fn number_text(value: &Value) -> String {
    if let Some(integer) = value.as_i64() {
        return integer.to_string();
    }
    if let Some(integer) = value.as_u64() {
        return integer.to_string();
    }
    let Some(number) = value.as_f64() else {
        return value.to_string();
    };
    if number == 0.0 && number.is_sign_negative() {
        return "-0".to_owned();
    }
    if number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
        return format!("{}", number as i64);
    }
    let text = value.to_string();
    // Expand scientific notation inside the range JavaScript prints
    // in decimal; outside it both use the exponent form.
    let Some((mantissa, exponent)) = text.split_once(['e', 'E']) else {
        return text;
    };
    let Ok(exponent) = exponent.parse::<i32>() else {
        return text;
    };
    if !(-6..21).contains(&exponent) {
        return text;
    }
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let point = mantissa
        .split_once('.')
        .map_or(mantissa.len() as i32, |(integer, _)| integer.len() as i32)
        + exponent;
    if point <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat((-point) as usize))
    } else if (point as usize) >= digits.len() {
        format!(
            "{sign}{digits}{}",
            "0".repeat(point as usize - digits.len())
        )
    } else {
        format!(
            "{sign}{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    }
}

/// Whether `ctx` is a tool-action parameter context ("tool/action").
fn action_ctx(ctx: &str) -> bool {
    ctx.contains('/') && !ctx.starts_with("setup:")
}

/// A boolean switch (On/Off) versus a boolean value (True/False),
/// matching the reader: setup fields and known toggles are switches,
/// literal and unknown values keep True/False.
fn switch_bool(key: &str, ctx: &str) -> bool {
    ctx.starts_with("setup:")
        || matches!(
            key,
            "on" | "off"
                | "query"
                | "capture"
                | "wait_for_completion"
                | "fail_on_read_timeout"
                | "enable_rx_text"
                | "markers"
                | "newline"
                | "include_date"
                | "include_utc_offset"
                | "live_monitor"
                | "command_trigger"
        )
        || (ctx.starts_with("chart")
            && (key.starts_with("show_") || matches!(key, "enabled" | "show_slider")))
}

/// Control characters named in brackets, matching the reader:
/// [NUL] [TAB] [LF] [CR] and the rest of the C0 set plus DEL;
/// other control characters keep their code point.
fn visible_controls(text: &str) -> String {
    const NAMES: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF",
        "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM",
        "SUB", "ESC", "FS", "GS", "RS", "US",
    ];
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            // A literal '[' is doubled so stored text such as "[CR]"
            // cannot be mistaken for a bracketed control character.
            '[' => out.push_str("[["),

            '\u{0}'..='\u{1f}' => {
                out.push('[');
                out.push_str(NAMES[ch as usize]);
                out.push(']');
            }
            '\u{7f}' => out.push_str("[DEL]"),
            ch if ch.is_control() => out.push_str(&format!("[U+{:04X}]", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

fn scalar_text(key: &str, value: &Value, zh: bool, ctx: &str) -> String {
    // A For range bound is an exact decimal the author typed
    // ("+1.00" is not rewritten to 1).
    if matches!(key, "start" | "stop" | "step")
        && let Some(text) = value.as_str()
    {
        return text.to_owned();
    }
    match value {
        Value::Bool(flag) => {
            // Scopes channel-display stores on/off/query as mutually
            // exclusive true flags; the flag name carries the state.
            if ctx.starts_with("scopes/") {
                match (key, flag) {
                    ("off", true) | ("on", false) => {
                        return tr(zh, "Off", "關閉").to_owned();
                    }
                    ("off", false) | ("on", true) => {
                        return tr(zh, "On", "開啟").to_owned();
                    }
                    ("query", true) => return tr(zh, "Query", "查詢").to_owned(),
                    _ => {}
                }
            }
            if switch_bool(key, ctx) {
                if *flag {
                    tr(zh, "On", "開啟").to_owned()
                } else {
                    tr(zh, "Off", "關閉").to_owned()
                }
            } else if *flag {
                tr(zh, "True", "真").to_owned()
            } else {
                tr(zh, "False", "假").to_owned()
            }
        }
        Value::Number(_) => {
            let number = number_text(value);
            if matches!(key, "channel" | "source_channel" | "channels")
                && (action_ctx(ctx) || ctx.starts_with("setup:"))
            {
                return format!("CH{number}");
            }
            if key == "current_terminal" {
                return match number.as_str() {
                    "3" => tr(zh, "3 A terminal", "3 A 端子").to_owned(),
                    "10" => tr(zh, "10 A terminal", "10 A 端子").to_owned(),
                    _ => number,
                };
            }
            // Units belong to the parameter's own editor context; a
            // same-named key inside unknown or literal data does not
            // inherit one.
            let unit = match key {
                // Labels that already carry their unit (Offset (V),
                // Level (V), OVP Voltage (V), delays in (s)/(ms))
                // do not repeat it after the value.
                "volts" | "level" | "ovp_voltage" | "hw_trigger_delay_s" | "ocp_delay" => "",
                "voltage" if action_ctx(ctx) || ctx == "setup:electronicload/von" => " V",
                "vdrop" | "volts_per_division" if action_ctx(ctx) => " V",
                "current" | "current_limit" if action_ctx(ctx) => " A",
                // Slew units come from the load's capability data,
                // not the stored value or editor label, so no unit
                // is guessed here. The NPLC label is its own unit.
                "baud" if ctx == "setup:serial" => " baud",
                "resistance" if action_ctx(ctx) => " Ω",
                "power" if action_ctx(ctx) => " W",
                "frequency" if action_ctx(ctx) => " Hz",
                "seconds_per_division" if ctx.starts_with("scopes/") => " s",
                "seconds" | "time_s" => "",
                "connect_timeout_ms"
                | "io_timeout_ms"
                | "idle_gap_ms"
                | "trigger_timeout_ms"
                | "trigger_poll_interval_ms" => "",
                "timeout_ms" if ctx == "setup:serial" || ctx == "bg-interaction" => "",
                // The Duration (ms) label carries the unit in
                // Arguments; the overview summary has no label, so
                // the unit rides on the value there.
                "duration_ms" if ctx == "wait-summary" => " ms",
                "duration_ms" => "",
                _ if key.ends_with("_ms") && (action_ctx(ctx) || ctx == "bg-interaction") => " ms",
                _ => "",
            };
            format!("{number}{unit}")
        }
        Value::String(text) => {
            if text.is_empty() {
                return empty_text(zh).to_owned();
            }
            if key == "channel" && text == "all" && (action_ctx(ctx) || ctx.starts_with("setup:")) {
                return tr(zh, "All channels", "全部通道").to_owned();
            }
            if key == "format" && ctx.starts_with("scopes/") {
                return text.to_uppercase();
            }
            if key == "coupling" && ctx.starts_with("setup:scopes") {
                return text.to_uppercase();
            }
            // Serial payload and delimiter text: control characters
            // are part of what will be sent, so they are named
            // ([CR], [LF], ...) instead of breaking the line or
            // vanishing. A literal backslash stays a backslash, so
            // stored "\r" text never reads as a carriage return.
            if matches!(key, "tx_value" | "delimiter_value")
                && (ctx.starts_with("serial/") || ctx == "bg-interaction")
            {
                return visible_controls(text);
            }
            if key == "path" && matches!(ctx, "serial/send-file" | "bg-interaction") {
                let base = text.rsplit(['/', '\\']).next().unwrap_or(text);
                if base != text {
                    return if zh {
                        format!("{base}（{text}）")
                    } else {
                        format!("{base} ({text})")
                    };
                }
            }
            enum_text(key, text, zh, ctx).map_or_else(|| text.clone(), ToOwned::to_owned)
        }
        Value::Null if key == "max_iterations" => tr(zh, "Unlimited", "不限次數").to_owned(),
        Value::Null => tr(zh, "(no value)", "（無值）").to_owned(),
        _ => String::new(),
    }
}

/// Enumerations belong to one editor's vocabulary; the same key and
/// value in unknown data keep their recognizable raw form instead of
/// borrowing another field's translation.
fn enum_ctx(key: &str, text: &str, ctx: &str) -> bool {
    let serial = ctx.starts_with("serial/") || ctx == "bg-interaction";
    let scopes = ctx.starts_with("scopes/");
    match key {
        "measurement"
        | "range_mode"
        | "auto_zero"
        | "trigger_mode"
        | "dcv_input_impedance"
        | "current_terminal"
        | "vm_comp_slope"
        | "hw_trigger_slope" => ctx == "setup:meters",
        "transport" | "parity" | "flow_control" => ctx == "setup:serial",
        "ocp" | "ocp_delay_trigger" => ctx.starts_with("setup:powers"),
        "latch" => ctx == "setup:electronicload/von",
        "acquisition_type" | "units" => ctx.starts_with("setup:scopes"),
        "tx_format" | "delimiter_format" | "receive_mode" => serial,
        "acquire_mode" | "channels" | "item" => scopes,
        "slope" => scopes || ctx.starts_with("setup:"),
        "range" => ctx.starts_with("electronicload/"),
        "type" | "legend_position" | "image_background" | "display" | "shape" | "axis"
        | "field" | "x_axis" => ctx.starts_with("chart"),
        "mode" => ctx.starts_with("chart") || ctx.starts_with("electronicload/"),
        "kind" => match text {
            "background" | "line" | "column" => ctx.starts_with("chart"),
            "all" | "count" => ctx == "bg-interaction",
            "elapsed-time" | "timestamp" => ctx == "output",
            _ => is_process_ctx(ctx),
        },
        "operation" => is_process_ctx(ctx),
        "byte_order" | "number_format" => ctx.starts_with("byte-process"),
        "format" | "time_format" => ctx == "output",
        "read_mode" => ctx == "bg-interaction",
        "operator" => matches!(ctx, "if" | "while" | "assert"),
        "action" => ctx == "background",
        "command" => ctx == "bg-interaction",
        "overflow_policy" => ctx == "interaction",
        _ => false,
    }
}

fn enum_text(key: &str, text: &str, zh: bool, ctx: &str) -> Option<&'static str> {
    if !enum_ctx(key, text, ctx) {
        return None;
    }
    Some(match (key, text) {
        ("measurement", "voltage-dc") => tr(zh, "DC Voltage", "直流電壓"),
        ("measurement", "current-dc") => tr(zh, "DC Current", "直流電流"),
        ("range_mode", "auto") => tr(zh, "Auto Range", "自動量程"),
        ("range_mode", "manual") => tr(zh, "Manual Range", "手動量程"),
        ("auto_zero", "on") => tr(zh, "On", "開啟"),
        ("auto_zero", "off") => tr(zh, "Off", "關閉"),
        ("auto_zero", "once") => tr(zh, "Once", "一次"),
        ("trigger_mode", "software") => tr(zh, "Software Trigger", "軟體觸發"),
        ("trigger_mode", "software-custom") => tr(zh, "Software Custom", "軟體自訂"),
        ("trigger_mode", "single") => tr(zh, "Single", "單次"),
        ("trigger_mode", "immediate") => tr(zh, "Immediate", "立即"),
        ("trigger_mode", "immediate-custom") => tr(zh, "Immediate Custom", "立即自訂"),
        ("trigger_mode", "external") => tr(zh, "External", "外部"),
        ("trigger_mode", "external-custom") => tr(zh, "External Custom", "外部自訂"),
        ("transport", "serial") => tr(zh, "UART (COM Port)", "UART（COM 連接埠）"),
        ("transport", "tcp") => tr(zh, "TCP Client", "TCP 用戶端"),
        ("parity", "none") => tr(zh, "None", "無"),
        ("parity", "odd") => tr(zh, "Odd", "奇同位"),
        ("parity", "even") => tr(zh, "Even", "偶同位"),
        ("flow_control", "none") => tr(zh, "None", "無"),
        ("flow_control", "software") => tr(zh, "Software", "軟體"),
        ("flow_control", "hardware") => tr(zh, "Hardware", "硬體"),
        ("type", "line") => tr(zh, "Line", "折線圖"),
        ("type", "scatter") => tr(zh, "XY Scatter", "XY 散佈圖"),
        ("type", "column") => tr(zh, "Column", "直條圖"),
        ("type", "bar") => tr(zh, "Bar", "橫條圖"),
        ("type", "area") => tr(zh, "Area", "面積圖"),
        ("type", "combo") => tr(zh, "Combo", "組合圖"),
        ("type", "histogram") => tr(zh, "Histogram", "直方圖"),
        ("type", "boxplot") => tr(zh, "Box & Whisker", "盒鬚圖"),
        ("legend_position", "top") => tr(zh, "Top", "上方"),
        ("legend_position", "bottom") => tr(zh, "Bottom", "下方"),
        ("legend_position", "left") => tr(zh, "Left", "左方"),
        ("legend_position", "right") => tr(zh, "Right", "右方"),
        ("image_background", "light") => tr(zh, "Light", "淺色"),
        ("image_background", "dark") => tr(zh, "Dark", "深色"),
        ("image_background", "transparent") => tr(zh, "Transparent", "透明"),
        ("display", "markers") => tr(zh, "Markers", "標記"),
        ("display", "lines") => tr(zh, "Lines", "線條"),
        ("display", "lines+markers" | "lines-markers") => tr(zh, "Lines + markers", "線條 + 標記"),
        ("slope" | "vm_comp_slope" | "hw_trigger_slope", "positive" | "rising" | "pos") => {
            tr(zh, "Positive", "正向")
        }
        ("slope" | "vm_comp_slope" | "hw_trigger_slope", "negative" | "falling" | "neg") => {
            tr(zh, "Negative", "負向")
        }
        ("slope", "either") => tr(zh, "Either", "任一方向"),
        ("slope", "alternate") => tr(zh, "Alternate", "交替"),
        ("mode", "fifo") => "FIFO",
        ("mode", "ring") => tr(zh, "Ring", "環形"),
        ("mode", "auto") => tr(zh, "Auto", "自動"),
        ("overflow_policy", "fail-run") => tr(zh, "Fail the run", "使執行失敗"),
        ("overflow_policy", "continue") => tr(zh, "Continue", "繼續"),
        ("read_mode", "peek") => tr(zh, "Peek (keep data)", "Peek（保留資料）"),
        ("read_mode", "pop") => tr(zh, "Pop (remove data)", "Pop（移除資料）"),
        ("kind", "background") => tr(zh, "Background data", "背景資料"),
        ("kind", "all") => tr(zh, "All", "全部"),
        ("kind", "count") => tr(zh, "Count", "筆數"),
        ("x_axis", "elapsed") => tr(zh, "Elapsed Time", "經過時間"),
        ("x_axis", "timestamp") => tr(zh, "Timestamp", "時間戳記"),
        ("x_axis", "index") => tr(zh, "Sample Index", "樣本索引"),
        ("field", "value") => tr(zh, "Value", "數值"),
        ("field", "unit") => tr(zh, "Unit", "單位"),
        ("field", "rx_hex") => tr(zh, "RX Data (Hex String)", "RX 資料（Hex 字串）"),
        ("field", "rx_bytes") => tr(zh, "RX Length (Bytes)", "RX 資料長度（Bytes）"),
        ("field", "tx_hex") => tr(zh, "TX Data (Hex String)", "TX 資料（Hex 字串）"),
        ("field", "tx_bytes") => tr(zh, "TX Length (Bytes)", "TX 資料長度（Bytes）"),
        // Comparison and expression operators read as symbols.
        ("operator", "equal") => "==",
        ("operator", "not-equal") => "!=",
        ("operator", "greater-than") => ">",
        ("operator", "greater-than-or-equal") => ">=",
        ("operator", "less-than") => "<",
        ("operator", "less-than-or-equal") => "<=",
        ("operator", "add") => "+",
        ("operator", "subtract") => "−",
        ("operator", "multiply") => "×",
        ("operator", "divide") => "÷",
        ("operator", "round") => tr(zh, "Round", "四捨五入（.5 遠離零）"),
        ("operator", "floor") => tr(zh, "Floor", "向下取整"),
        ("operator", "ceil") => tr(zh, "Ceil", "向上取整"),
        ("operator", "trunc") => tr(zh, "Trunc", "朝零截斷"),
        // Background actions and BG commands.
        ("action", "worker-on") => tr(zh, "Background Worker ON", "背景啟動 Worker（ON）"),
        ("action", "worker-off") => tr(zh, "Background Worker OFF", "背景關閉 Worker（OFF）"),
        ("action", "capture-on") => tr(zh, "Background Capture ON", "背景開始擷取（ON）"),
        ("action", "capture-off") => tr(zh, "Background Capture OFF", "背景停止擷取（OFF）"),
        ("command", "software-trigger") => tr(zh, "Software Trigger", "軟體觸發"),
        ("command", "serial-send") => tr(zh, "Serial Send", "Serial 傳送"),
        ("command", "serial-send-file") => tr(zh, "Serial Send File", "Serial 傳送檔案"),
        // String / byte / array process operations, whether stored as
        // the operation string or the byte operation kind.
        ("operation" | "kind", "length") => tr(zh, "Length", "長度 (Length)"),
        ("operation" | "kind", "substring") => tr(zh, "Substring", "截取 (Substring)"),
        ("operation" | "kind", "concat") => tr(zh, "Concat", "串接 (Concat)"),
        ("operation" | "kind", "contains") => tr(zh, "Contains", "包含 (Contains)"),
        ("operation" | "kind", "index-of") => tr(zh, "Index Of", "搜尋索引 (Index Of)"),
        ("operation" | "kind", "replace") => tr(zh, "Replace", "取代 (Replace)"),
        ("operation" | "kind", "trim") => tr(zh, "Trim", "移除前後空白 (Trim)"),
        ("operation" | "kind", "to-upper-case") => {
            tr(zh, "To Upper Case", "轉大寫 (To Upper Case)")
        }
        ("operation" | "kind", "to-lower-case") => {
            tr(zh, "To Lower Case", "轉小寫 (To Lower Case)")
        }
        ("operation" | "kind", "to-number") => tr(zh, "To Number", "轉數值 (To Number)"),
        ("operation" | "kind", "byte-length") => tr(zh, "Byte Length", "Byte 長度 (Byte Length)"),
        ("operation" | "kind", "get-byte") => tr(zh, "Get Byte", "取得 Byte (Get Byte)"),
        ("operation" | "kind", "get-bytes") => tr(zh, "Get Bytes", "截取 Bytes (Get Bytes)"),
        ("operation" | "kind", "hex-to-number") => tr(zh, "Hex to Number", "Hex 轉數值"),
        ("operation" | "kind", "number-to-hex") => tr(zh, "Number to Hex", "數值轉 Hex"),
        ("operation" | "kind", "hex-to-text") => tr(zh, "Hex to Text", "Hex 轉文字"),
        ("operation" | "kind", "text-to-hex") => tr(zh, "Text to Hex", "文字轉 Hex"),
        ("operation" | "kind", "get-item") => tr(zh, "Get Item", "取得元素 (Get Item)"),
        ("byte_order", "msb-first") => tr(zh, "MSB First (Big Endian)", "MSB First (Big Endian)"),
        ("byte_order", "lsb-first") => {
            tr(zh, "LSB First (Little Endian)", "LSB First (Little Endian)")
        }
        ("number_format", "signed") => tr(zh, "Signed", "有號 (Signed)"),
        ("number_format", "unsigned") => tr(zh, "Unsigned", "無號 (Unsigned)"),
        // Serial parameters.
        ("tx_format", "text") => tr(zh, "Text (UTF-8 string)", "文字（UTF-8 字串）"),
        ("tx_format", "hex-byte") => {
            tr(zh, "Single Byte (Integer Input)", "單一位元組（整數輸入）")
        }
        ("delimiter_format", "text") => tr(zh, "Text", "文字"),
        ("delimiter_format", "hex") => tr(zh, "Hex Byte String", "Hex 位元組字串"),
        ("receive_mode", "single") => tr(zh, "Single Read", "Single Read（單次讀取）"),
        ("receive_mode", "delimiter") => tr(zh, "Until Delimiter", "Until Delimiter（結束標記）"),
        ("receive_mode", "fixed") => tr(zh, "Fixed Length", "Fixed Length（固定長度）"),
        ("receive_mode", "idle") => tr(zh, "Idle Gap", "Idle Gap（資料靜默間隔）"),
        // Scopes parameters and setup.
        ("acquire_mode", "normal") => tr(zh, "Normal", "一般"),
        ("acquire_mode", "current") => tr(zh, "Current", "目前"),
        ("channels", "all") => tr(zh, "All", "全部"),
        ("channels", "displayed") => tr(zh, "Displayed", "已顯示"),
        ("units", "volt") => tr(zh, "Volt", "伏特"),
        ("units", "amp") => tr(zh, "Amp", "安培"),
        ("acquisition_type", "normal") => tr(zh, "Normal", "一般"),
        ("acquisition_type", "average") => tr(zh, "Average", "平均"),
        ("acquisition_type", "high_resolution") => tr(zh, "High Resolution", "高解析度"),
        ("acquisition_type", "peak") => tr(zh, "Peak", "峰值偵測"),
        ("item", "frequency") => tr(zh, "Frequency", "頻率"),
        ("item", "period") => tr(zh, "Period", "週期"),
        ("item", "vpp") => tr(zh, "Vp-p", "峰對峰電壓"),
        ("item", "vrms") => tr(zh, "Vrms", "均方根電壓"),
        ("item", "vmax") => tr(zh, "Vmax", "最大電壓"),
        ("item", "vmin") => tr(zh, "Vmin", "最小電壓"),
        ("item", "vavg") => tr(zh, "Vavg", "平均電壓"),
        ("item", "amplitude") => tr(zh, "Amplitude", "振幅"),
        ("item", "rise_time") => tr(zh, "Rise time", "上升時間"),
        ("item", "fall_time") => tr(zh, "Fall time", "下降時間"),
        ("item", "duty_cycle") => tr(zh, "Duty cycle", "工作週期"),
        ("item", "mean") => tr(zh, "Mean", "平均值"),
        ("item", "rms") => tr(zh, "RMS", "均方根"),
        ("item", "count") => tr(zh, "Count", "計數"),
        ("item", "width") => tr(zh, "Width", "寬度"),
        ("mode", "CC") => tr(zh, "Constant Current (CC)", "定電流（CC）"),
        ("mode", "CV") => tr(zh, "Constant Voltage (CV)", "定電壓（CV）"),
        ("mode", "CR") => tr(zh, "Constant Resistance (CR)", "定電阻（CR）"),
        ("mode", "CW") => tr(zh, "Constant Power (CW)", "定功率（CW）"),
        ("mode", "CR-LED") => tr(
            zh,
            "Constant Resistance LED (CR-LED)",
            "定電阻 LED（CR-LED）",
        ),
        // Electronic load range.
        ("range", "auto") => tr(zh, "Auto", "自動"),
        ("range", "low") => tr(zh, "Low", "低"),
        ("range", "high") => tr(zh, "High", "高"),
        // Powers protection channels and VON latch.
        ("ocp" | "latch", "on") => tr(zh, "On", "開啟"),
        ("ocp" | "latch", "off") => tr(zh, "Off", "關閉"),
        ("ocp_delay_trigger", "setting-change") => tr(zh, "Setting Change", "設定變更"),
        ("ocp_delay_trigger", "cc-transition") => tr(zh, "CC Transition", "進入定電流模式"),
        // Meters setup.
        ("dcv_input_impedance", "default") => tr(zh, "Default", "預設值"),
        ("dcv_input_impedance", "ten-megohm") => "10 MΩ",
        ("dcv_input_impedance", "auto") => tr(zh, "Auto", "自動"),
        ("current_terminal", "3") => tr(zh, "3 A terminal", "3 A 端子"),
        ("current_terminal", "10") => tr(zh, "10 A terminal", "10 A 端子"),
        // Output time format.
        ("kind", "elapsed-time") => tr(zh, "Elapsed time", "經過時間"),
        ("kind", "timestamp") => tr(zh, "Timestamp", "時間戳記"),
        ("format" | "time_format", "seconds") => tr(zh, "Seconds", "秒"),
        ("format" | "time_format", "minutes-seconds") => tr(zh, "Minutes:Seconds", "分:秒"),
        ("format" | "time_format", "hours-minutes-seconds") => {
            tr(zh, "Hours:Minutes:Seconds", "時:分:秒")
        }
        ("format" | "time_format", "days-decimal") => tr(zh, "Days (Decimal)", "天（小數）"),
        // Chart combo series and marker shapes.
        ("kind", "line") => tr(zh, "Line", "折線圖"),
        ("kind", "column") => tr(zh, "Column", "直條圖"),
        ("axis", "left") => tr(zh, "Left Y Axis", "左 Y 軸"),
        ("axis", "right") => tr(zh, "Right Y Axis", "右 Y 軸"),
        ("shape", "circle") => tr(zh, "Circle", "圓形"),
        ("shape", "square") => tr(zh, "Square", "方形"),
        ("shape", "diamond") => tr(zh, "Diamond", "菱形"),
        ("shape", "triangle") => tr(zh, "Triangle", "三角形"),
        ("mode", "count") => tr(zh, "Count", "計數"),
        ("mode", "width") => tr(zh, "Width", "寬度"),
        _ => return None,
    })
}

fn label(key: &str, zh: bool, ctx: &str) -> String {
    if ctx == "series" {
        return key.to_owned();
    }
    if ctx.starts_with("wavegen/") {
        let name = match key {
            "amplitude_vpp" => tr(zh, "Amplitude (Vpp)", "振幅 (Vpp)"),
            "offset_v" => tr(zh, "Offset (V)", "偏移 (V)"),
            "high_level_v" => tr(zh, "High level (V)", "高電位 (V)"),
            "low_level_v" => tr(zh, "Low level (V)", "低電位 (V)"),
            "voltage_v" => tr(zh, "DC voltage (V)", "直流電壓 (V)"),
            "voltage_limit_low" => tr(zh, "Lower voltage limit (V)", "電壓下限 (V)"),
            "voltage_limit_high" => tr(zh, "Upper voltage limit (V)", "電壓上限 (V)"),
            "frequency_hz" => tr(zh, "Frequency (Hz)", "頻率 (Hz)"),
            "bandwidth_hz" => tr(zh, "Bandwidth (Hz)", "頻寬 (Hz)"),
            "start_frequency_hz" => tr(zh, "Start frequency (Hz)", "開始頻率 (Hz)"),
            "stop_frequency_hz" => tr(zh, "Stop frequency (Hz)", "停止頻率 (Hz)"),
            "frequencies_hz" => tr(zh, "Frequency list (Hz)", "頻率列表 (Hz)"),
            "bit_rate_bps" => tr(zh, "Bit rate (bit/s)", "位元率 (bit/s)"),
            "phase_deg" => tr(zh, "Phase (°)", "相位 (°)"),
            "start_phase_deg" => tr(zh, "Start phase (°)", "起始相位 (°)"),
            "duty_cycle_percent" => tr(zh, "Duty cycle (%)", "工作週期 (%)"),
            "symmetry_percent" => tr(zh, "Symmetry (%)", "對稱度 (%)"),
            "depth_percent" => tr(zh, "Depth (%)", "深度 (%)"),
            "amplitude_percent" => tr(zh, "Amplitude percentage (%)", "振幅百分比 (%)"),
            "pulse_width_s" => tr(zh, "Pulse width (s)", "脈衝寬度 (s)"),
            "edge_time_s" => tr(zh, "Edge time (s)", "邊緣時間 (s)"),
            "leading_edge_s" => tr(zh, "Leading edge (s)", "上升沿 (s)"),
            "trailing_edge_s" => tr(zh, "Trailing edge (s)", "下降沿 (s)"),
            "sweep_time_s" => tr(zh, "Sweep time (s)", "掃頻時間 (s)"),
            "hold_time_s" => tr(zh, "Hold time (s)", "保持時間 (s)"),
            "return_time_s" => tr(zh, "Return time (s)", "返回時間 (s)"),
            "dwell_s" => tr(zh, "Dwell time (s)", "停留時間 (s)"),
            "period_s" => tr(zh, "Burst period (s)", "突發週期 (s)"),
            "trigger_timer_s" => tr(zh, "Timer interval (s)", "計時間隔 (s)"),
            "trigger_delay_s" => tr(zh, "Trigger delay (s)", "觸發延遲 (s)"),
            "deviation_s" => tr(zh, "Time deviation (s)", "時間偏差 (s)"),
            "modulation_frequency_hz" => tr(zh, "Modulation frequency (Hz)", "調變頻率 (Hz)"),
            "rate_hz" => tr(zh, "Rate (Hz)", "速率 (Hz)"),
            "deviation_hz" => tr(zh, "Frequency deviation (Hz)", "頻率偏差 (Hz)"),
            "hop_frequency_hz" => tr(zh, "Hop frequency (Hz)", "跳頻頻率 (Hz)"),
            "deviation_deg" => tr(zh, "Phase deviation (°)", "相位偏差 (°)"),
            "phase_shift_deg" => tr(zh, "Phase shift (°)", "相位移 (°)"),
            "sync_state" => tr(zh, "Sync state", "同步狀態"),
            "sync_mode" => tr(zh, "Sync mode", "同步模式"),
            "output_state" => tr(zh, "Output state", "輸出狀態"),
            "load" => tr(zh, "Load", "負載阻抗"),
            "polarity" => tr(zh, "Polarity", "極性"),
            "voltage_limits_enabled" => tr(zh, "Enable voltage limits", "啟用電壓限制"),
            "autorange_enabled" => tr(zh, "Enable autorange", "啟用自動範圍"),
            "advanced_mode" => tr(zh, "Advanced mode", "進階模式"),
            "mode" => tr(zh, "Sync mode", "同步模式"),
            "kind" => tr(zh, "Readback type", "讀回類型"),
            "count" => tr(zh, "Burst count", "突發週期數"),
            "pattern" => tr(zh, "Pattern", "碼型"),
            "shape" => tr(zh, "Modulation shape", "調變波形"),
            "am_type" => tr(zh, "AM type", "振幅調變類型"),
            "trigger_source" => tr(zh, "Trigger source", "觸發來源"),
            "trigger_slope" => tr(zh, "Trigger slope", "觸發斜率"),
            "spacing" => tr(zh, "Spacing", "間距"),
            _ => "",
        };
        if !name.is_empty() {
            return name.into();
        }
    }
    let known = match (ctx, key) {
        ("powers/set-output", "current") => Some(tr(zh, "Current Limit", "電流上限")),
        ("serial/send-file", "path") => Some(tr(zh, "File", "檔案")),
        ("setup:serial", "timeout_ms") => {
            Some(tr(zh, "UART I/O Timeout (ms)", "UART I/O 逾時（ms）"))
        }
        // The same key names different settings in different editors;
        // the context decides which editor's label applies.
        ("setup:powers" | "setup:electronicload", "protection") => {
            Some(tr(zh, "Protection Setup", "保護設定"))
        }
        ("setup:scopes", "acquisition") => Some(tr(zh, "Acquisition Setup", "擷取設定")),
        ("setup:scopes", "channels") => Some(tr(zh, "Channel Configuration", "通道設定")),
        ("setup:powers/protection", "channels") => Some(tr(zh, "Channels", "通道")),
        ("setup:electronicload/von", "voltage") => Some(tr(zh, "VON threshold", "VON 閾值")),
        ("setup:electronicload/von", "latch") => Some(tr(zh, "VON latch", "VON 鎖定")),
        _ if ctx.starts_with("chart") && key == "type" => Some(tr(zh, "Chart type", "圖表類型")),
        _ if ctx.starts_with("chart") && key == "field" => Some(tr(zh, "Output field", "輸出欄位")),
        _ if ctx.starts_with("chart") && key == "enabled" => {
            Some(tr(zh, "Enable zoom", "啟用縮放"))
        }
        _ if ctx.starts_with("chart") && key == "mode" => Some(tr(zh, "Bins", "分箱")),
        // A bar chart plots the stored X axis vertically and the
        // stored Y axis horizontally; the editor names them by the
        // axis they draw, and a combo's stored Y axis is the left one.
        ("chart:bar", "x_axis") => Some(tr(zh, "Y Axis", "Y 軸")),
        ("chart:bar", "y_axis") => Some(tr(zh, "X Axis", "X 軸")),
        ("chart:combo", "y_axis") => Some(tr(zh, "Left Y Axis", "左 Y 軸")),
        ("background", "capture") => Some(tr(zh, "Simultaneous Capture", "同步擷取")),
        ("bg-interaction", "timeout_ms") => Some(tr(zh, "Step timeout (ms)", "步驟逾時（ms）")),
        ("bg-interaction", "source_step") => {
            Some(tr(zh, "Source BG Command Step", "來源背景命令步驟"))
        }
        ("assert", "message") => Some(tr(zh, "Failure message", "失敗訊息")),
        ("if" | "while" | "assert", "condition") => Some(""),
        ("output", "time_format") => Some(tr(zh, "Time Format", "時間格式")),
        ("output", "include_date") => Some(tr(zh, "Include Date", "包含日期")),
        ("output", "include_utc_offset") => Some(tr(zh, "Include UTC Offset", "包含 UTC 時差")),
        ("output" | "set-variable", "value") => Some(tr(zh, "Source", "資料來源")),
        ("output", "name") => Some(tr(zh, "Output name", "輸出名稱")),
        ("output", "page") => Some(tr(zh, "Page name", "頁面名稱")),
        ("for", "variable") => Some(tr(zh, "Loop variable", "迴圈變數")),
        // The process input label names its type: a number for
        // Number to Hex, text for Text to Hex and string work, a
        // Hex string for the other byte operations.
        _ if key == "input" && ctx.starts_with("string-process") => {
            Some(tr(zh, "Input String", "輸入字串"))
        }
        _ if key == "input" && ctx.starts_with("array-process") => {
            Some(tr(zh, "Input Array", "輸入 Array"))
        }
        ("byte-process:number-to-hex", "input") => Some(tr(zh, "Input Number", "輸入數值")),
        ("byte-process:text-to-hex", "input") => Some(tr(zh, "Input String", "輸入字串")),
        _ if key == "input" && ctx.starts_with("byte-process") => {
            Some(tr(zh, "Input Hex String", "輸入 Hex String"))
        }
        _ if ctx.starts_with("scopes/") && key == "channels" => {
            Some(tr(zh, "Channels Mode", "通道模式"))
        }
        _ if ctx.starts_with("scopes/") && key == "on" => Some(tr(zh, "Display", "顯示")),
        _ if ctx.starts_with("scopes/") && key == "format" => {
            Some(tr(zh, "Image Format", "影像格式"))
        }
        _ if ctx.starts_with("electronicload/") && key == "range" => Some(tr(zh, "Range", "量程")),
        _ => None,
    };
    if let Some(label) = known {
        return label.to_owned();
    }
    // Tool-, setup- and chart-specific names only translate inside
    // their own editor context; elsewhere the key stays recognizable
    // instead of borrowing another field's label.
    let serial = ctx.starts_with("serial/") || ctx == "bg-interaction";
    let scopes = ctx.starts_with("scopes/");
    let setup = ctx.starts_with("setup:");
    let chart = ctx.starts_with("chart") || ctx == "series";
    let gated = match key {
        "path"
        | "tx_format"
        | "tx_value"
        | "delimiter_format"
        | "delimiter_value"
        | "receive_mode"
        | "max_bytes"
        | "expected_bytes"
        | "idle_gap_ms"
        | "fail_on_read_timeout"
        | "enable_rx_text" => !serial,
        "on"
        | "off"
        | "query"
        | "volts_per_division"
        | "volts"
        | "seconds_per_division"
        | "seconds"
        | "level"
        | "slope"
        | "item"
        | "points"
        | "acquire_mode"
        | "trigger_timeout_ms"
        | "trigger_poll_interval_ms" => !scopes,
        "format" => !(scopes || ctx == "output"),
        "channels" => !(scopes || setup),
        "vdrop" | "rise_slew" | "fall_slew" => !ctx.starts_with("electronicload/"),
        "range" => !(ctx.starts_with("electronicload/") || ctx == "for"),
        "transport"
        | "baud"
        | "data_bits"
        | "parity"
        | "stop_bits"
        | "flow_control"
        | "host"
        | "port"
        | "measurement"
        | "range_mode"
        | "manual_range"
        | "nplc"
        | "auto_zero"
        | "trigger_mode"
        | "sample_count"
        | "dcv_input_impedance"
        | "current_terminal"
        | "vm_comp_slope"
        | "hw_trigger_slope"
        | "hw_trigger_delay_s"
        | "buffer_drain_size"
        | "allow_buffer_overflow_risk"
        | "protection"
        | "average"
        | "von"
        | "latch"
        | "acquisition"
        | "coupling"
        | "probe_ratio"
        | "bandwidth_limit"
        | "invert"
        | "units"
        | "software_current_enabled"
        | "software_current_limit"
        | "software_current_delay"
        | "software_power_limit"
        | "software_power_delay"
        | "hardware_power_limit"
        | "ovp_voltage"
        | "ocp"
        | "ocp_delay"
        | "ocp_delay_trigger"
        | "acquisition_type"
        | "average_count"
        | "connect_timeout_ms"
        | "io_timeout_ms" => !setup,
        "scatter_x_output" | "scatter" | "line" | "series" | "marker_styles" | "series_colors"
        | "show_legend" | "legend_position" | "image_background" | "show_all_raw_data" | "zoom"
        | "enabled" | "show_slider" | "x_axis" | "y_axis" | "combo" | "right_axis"
        | "histogram" | "box_plot" | "min" | "max" | "interval" | "show_labels" | "show_ticks"
        | "show_major_grid" | "display" | "marker_size" | "line_width" | "show_normal_curve"
        | "mean" | "std_dev" | "show_outliers" | "markers" | "shape" | "size" | "fill_color"
        | "border_color" | "axis" | "field" => !chart,
        _ => false,
    };
    if gated {
        return key.to_owned();
    }
    let label = match key {
        "name" => tr(zh, "Name", "名稱"),
        "title" => tr(zh, "Title", "標題"),
        "page" => tr(zh, "Page", "頁面"),
        "outputs" => tr(zh, "Output fields", "輸出欄位"),
        "type" => tr(zh, "Type", "類型"),
        "kind" => tr(zh, "Kind", "種類"),
        "transport" => tr(zh, "Transport", "傳輸方式"),
        "baud" => tr(zh, "Baud Rate", "鮑率"),
        "data_bits" => tr(zh, "Data Bits", "資料位元"),
        "parity" => tr(zh, "Parity", "同位檢查"),
        "stop_bits" => tr(zh, "Stop Bits", "停止位元"),
        "flow_control" => tr(zh, "Flow Control", "流量控制"),
        "host" => tr(zh, "Host", "主機"),
        "port" => tr(zh, "Port", "連接埠"),
        "measurement" => tr(zh, "Measurement", "量測"),
        "range_mode" => tr(zh, "Range Mode", "量程模式"),
        "manual_range" => tr(zh, "Manual Range", "手動量程"),
        "nplc" => "NPLC",
        "auto_zero" => tr(zh, "Auto Zero", "自動歸零"),
        "trigger_mode" => tr(zh, "Trigger Mode", "觸發模式"),
        "sample_count" => tr(zh, "Sample Count", "樣本數"),
        "channel" => tr(zh, "Channel", "通道"),
        "source_channel" => tr(zh, "Source Channel", "來源通道"),
        "voltage" => tr(zh, "Voltage", "電壓"),
        "current" => tr(zh, "Current", "電流"),
        "resistance" => tr(zh, "Resistance", "電阻"),
        "power" => tr(zh, "Power", "功率"),
        "frequency" => tr(zh, "Frequency", "頻率"),
        "amplitude" => tr(zh, "Amplitude", "振幅"),
        "offset" => tr(zh, "Offset", "偏移"),
        "phase" => tr(zh, "Phase", "相位"),
        "waveform" => tr(zh, "Waveform", "波形"),
        "duty_cycle" => tr(zh, "Duty cycle", "工作週期"),
        "path" => tr(zh, "Path", "路徑"),
        "variable" => tr(zh, "Variable", "變數"),
        "value" => tr(zh, "Value", "值"),
        "left" => tr(zh, "Left", "左側"),
        "right" => tr(zh, "Right", "右側"),
        "operator" => tr(zh, "Operator", "運算子"),
        "start" => tr(zh, "Start", "起始值"),
        "stop" => tr(zh, "Stop", "停止"),
        "step" => tr(zh, "Step", "步進"),
        "duration_ms" => tr(zh, "Duration (ms)", "持續時間（ms）"),
        "timeout_ms" => tr(zh, "Timeout", "逾時"),
        "connect_timeout_ms" => tr(zh, "TCP Connect Timeout (ms)", "TCP 連線逾時（ms）"),
        "io_timeout_ms" => tr(zh, "TCP I/O Timeout (ms)", "TCP I/O 逾時（ms）"),
        "max_iterations" => tr(zh, "Max iterations", "最多迭代次數"),
        "target" => tr(zh, "Target", "目標"),
        "background_id" => tr(zh, "Background", "背景"),
        "tool_instance_id" => tr(zh, "Tool", "工具"),
        "action" => tr(zh, "Action", "動作"),
        "operation" => tr(zh, "Operation", "操作"),
        "arguments" => tr(zh, "Arguments", "參數"),
        "bindings" => tr(zh, "Bindings", "綁定"),
        "fields" => tr(zh, "Fields", "欄位"),
        "message" => tr(zh, "Message", "訊息"),
        "capture" => tr(zh, "Capture", "擷取"),
        "range" => tr(zh, "Range", "範圍"),
        "selection" => tr(zh, "Selection", "選取範圍"),
        "count" => tr(zh, "Count", "筆數"),
        "read_mode" => tr(zh, "Read Mode", "讀取模式"),
        "command" => tr(zh, "Command", "命令"),
        "wait_for_completion" => tr(zh, "Wait for Completion", "等待完成"),
        "source_step" => tr(zh, "Source step", "來源步驟"),
        "step_id" => tr(zh, "Source step", "來源步驟"),
        "pointer" => tr(zh, "Result field", "結果欄位"),
        "input" => tr(zh, "Input", "輸入"),
        "tx_format" => tr(zh, "TX Format", "傳送格式"),
        "tx_value" => tr(zh, "TX Data", "傳送內容"),
        "delimiter_format" => tr(zh, "RX Delimiter Format", "接收結束標記格式"),
        "delimiter_value" => tr(zh, "RX Delimiter", "接收結束標記"),
        "max_bytes" => tr(
            zh,
            "Max RX Bytes (1–1048576)",
            "最大接收位元組數（1–1048576）",
        ),
        "fail_on_read_timeout" => tr(zh, "Fail on Read Timeout", "讀取逾時時使步驟失敗"),
        "enable_rx_text" => tr(zh, "Enable RX Text (UTF-8)", "啟用 RX Text（UTF-8）"),
        "on" | "off" | "query" => tr(zh, "Display", "顯示"),
        "volts_per_division" => tr(zh, "Volts per Division", "每格電壓"),
        "volts" => tr(zh, "Offset (V)", "偏移（V）"),
        "seconds_per_division" => tr(zh, "Seconds per Division", "每格秒數"),
        "seconds" => tr(zh, "Position (s)", "位置（s）"),
        "level" => tr(zh, "Level (V)", "準位（V）"),
        "slope" => tr(zh, "Slope", "斜率"),
        "item" => tr(zh, "Measurement Item", "量測項目"),
        "points" => tr(zh, "Points", "點數"),
        "format" => tr(zh, "Format", "格式"),
        "mode" => tr(zh, "Mode", "模式"),
        "function" => tr(zh, "Function", "功能"),
        "protection" => tr(zh, "Protection", "保護"),
        "average" => tr(zh, "Average count", "平均次數"),
        "von" => "VON",
        "latch" => tr(zh, "Latch", "鎖定"),
        "acquisition" => tr(zh, "Acquisition", "擷取"),
        "channels" => tr(zh, "Channels", "通道設定"),
        "coupling" => tr(zh, "Input Coupling", "輸入耦合"),
        "probe_ratio" => tr(zh, "Probe Ratio", "探棒倍率"),
        "bandwidth_limit" => tr(zh, "Bandwidth Limit", "頻寬限制"),
        "invert" => tr(zh, "Waveform Invert", "波形反相"),
        "units" => tr(zh, "Channel Units", "通道單位"),
        "scatter_x_output" => tr(zh, "X source", "X 來源"),
        "scatter" => tr(zh, "Scatter", "散佈圖"),
        "line" => tr(zh, "Series", "資料系列"),
        "series" => tr(zh, "Series", "資料系列"),
        "marker_styles" => tr(zh, "Style", "樣式"),
        "series_colors" => tr(zh, "Series colors", "資料系列顏色"),
        "show_legend" => tr(zh, "Show legend", "顯示圖例"),
        "legend_position" => tr(zh, "Legend position", "圖例位置"),
        "image_background" => tr(zh, "Background", "背景"),
        "show_all_raw_data" => tr(zh, "Show All Raw Data", "顯示所有原始資料"),
        "zoom" => tr(zh, "Zoom", "縮放"),
        "enabled" => tr(zh, "Enabled", "啟用"),
        "show_slider" => tr(zh, "Show zoom slider", "顯示縮放滑桿"),
        "x_axis" => tr(zh, "X Axis", "X 軸"),
        "y_axis" => tr(zh, "Y Axis", "Y 軸"),
        "combo" => tr(zh, "Combo", "組合圖"),
        "right_axis" => tr(zh, "Right Y Axis", "右 Y 軸"),
        "histogram" => tr(zh, "Histogram", "直方圖"),
        "box_plot" => tr(zh, "Box & Whisker", "盒鬚圖"),
        "min" => tr(zh, "Minimum", "最小值"),
        "max" => tr(zh, "Maximum", "最大值"),
        "interval" => tr(zh, "Major unit", "主要刻度間距"),
        "show_labels" => tr(zh, "Show labels", "顯示標籤"),
        "show_ticks" => tr(zh, "Show tick marks", "顯示刻度線"),
        "show_major_grid" => tr(zh, "Show major gridlines", "顯示主要格線"),
        "display" => tr(zh, "Display", "顯示"),
        "marker_size" => tr(zh, "Marker size", "標記大小"),
        "line_width" => tr(zh, "Line width", "線寬"),
        "show_normal_curve" => tr(zh, "Show normal curve", "顯示常態曲線"),
        "mean" => tr(zh, "Mean", "平均值"),
        "std_dev" => tr(zh, "Std Dev", "標準差"),
        "show_outliers" => tr(zh, "Show outliers", "顯示離群值"),
        "field" => tr(zh, "Field", "欄位"),
        "vdrop" => tr(zh, "Vdrop", "順向壓降"),
        "rise_slew" => tr(zh, "Rise slew", "上升斜率"),
        "fall_slew" => tr(zh, "Fall slew", "下降斜率"),
        "receive_mode" => tr(zh, "Receive Mode", "接收模式"),
        "expected_bytes" => tr(
            zh,
            "Expected RX Bytes",
            "Expected RX Bytes（必須接收的位元組數）",
        ),
        "idle_gap_ms" => "Idle Gap (ms)",
        "trigger_timeout_ms" => tr(zh, "Trigger Timeout (ms)", "觸發等待逾時（ms）"),
        "trigger_poll_interval_ms" => tr(zh, "Poll Interval (ms)", "輪詢間隔（ms）"),
        "acquire_mode" => tr(zh, "Acquire Mode", "擷取模式"),
        "byte_order" => tr(zh, "Byte Order", "Byte 順序"),
        "number_format" => tr(zh, "Number Format", "數值格式"),
        "start_index" => tr(zh, "Start Index", "起始索引"),
        "append" => tr(zh, "Append", "附加資料"),
        "search" => tr(zh, "Search", "搜尋資料"),
        "replacement" => tr(zh, "Replacement", "取代文字"),
        "byte_index" => tr(zh, "Byte Index", "Byte 索引"),
        "byte_count" => tr(zh, "Byte Count", "Byte 數量"),
        "index" => "Index",
        "length" => tr(zh, "Length", "長度"),
        "time_format" => tr(zh, "Time Format", "時間格式"),
        "include_date" => tr(zh, "Include Date", "包含日期"),
        "include_utc_offset" => tr(zh, "Include UTC Offset", "包含 UTC 時差"),
        "newline" => tr(zh, "Newline after this field", "在此欄位後換行"),
        "text" => tr(zh, "Text", "文字"),
        "dcv_input_impedance" => tr(zh, "Input Impedance", "輸入阻抗"),
        "current_terminal" => tr(zh, "Current Terminal (optional)", "電流端子（選填）"),
        "vm_comp_slope" => tr(zh, "VM Comp Slope", "VM 完成斜率"),
        "hw_trigger_slope" => tr(zh, "Hardware Trigger Slope", "硬體觸發斜率"),
        "hw_trigger_delay_s" => tr(zh, "Hardware Trigger Delay (s)", "硬體觸發延遲（s）"),
        "buffer_drain_size" => tr(
            zh,
            "Buffer Drain Size (optional)",
            "緩衝區讀取批次大小（選填）",
        ),
        "allow_buffer_overflow_risk" => tr(zh, "Allow Buffer Overflow Risk", "允許緩衝區溢位風險"),
        "software_current_enabled" => tr(zh, "Software overcurrent protection", "軟體過電流保護"),
        "software_current_limit" => tr(zh, "Software current limit", "軟體電流上限"),
        "software_current_delay" => tr(zh, "Software current delay", "軟體電流延遲"),
        "software_power_limit" => tr(zh, "Software power limit", "軟體功率上限"),
        "software_power_delay" => tr(zh, "Software power delay", "軟體功率延遲"),
        "hardware_power_limit" => tr(zh, "Hardware power limit", "硬體功率上限"),
        "ovp_voltage" => tr(zh, "OVP Voltage (V)", "OVP 電壓（V）"),
        "ocp" => "OCP",
        "ocp_delay" => tr(zh, "OCP Delay (s)", "OCP 延遲（s）"),
        "ocp_delay_trigger" => tr(zh, "OCP Delay Trigger", "OCP 延遲觸發"),
        "acquisition_type" => tr(zh, "Acquisition Type", "擷取類型"),
        "average_count" => tr(zh, "Average Count", "平均次數"),
        "markers" => tr(zh, "Markers", "標記"),
        "shape" => tr(zh, "Marker shape", "標記形狀"),
        "size" => tr(zh, "Marker size", "標記大小"),
        "fill_color" => tr(zh, "Marker fill", "標記填色"),
        "border_color" => tr(zh, "Marker border", "標記框線"),
        "axis" => tr(zh, "Axis", "座標軸"),
        "live_monitor" => tr(zh, "Live monitor", "即時監看"),
        "limit_count" => tr(zh, "Limit count", "數量上限"),
        _ => return key.to_owned(),
    };
    label.to_owned()
}

fn tool_name(tool: &str) -> &str {
    match tool {
        "powers" => "Powers",
        "meters" => "Meters",
        "scopes" => "Scopes",
        "serial" => "Serial",
        "electronicload" => "Electronic Load",
        "wavegen" => "Wavegen",
        other => other,
    }
}

fn type_label(kind: &str, zh: bool) -> Option<&'static str> {
    Some(match kind {
        "tool-action" => tr(zh, "Tool action", "工具動作"),
        "wait" => tr(zh, "Wait", "等待"),
        "output" => tr(zh, "Output", "輸出"),
        "set-variable" => tr(zh, "Set Variable", "設定變數"),
        "if" => tr(zh, "If / Else", "If／Else 分支"),
        "for" => tr(zh, "For loop", "For 迴圈"),
        "while" => tr(zh, "While loop", "While 迴圈"),
        "assert" => tr(zh, "Assert", "判斷條件"),
        "show-message" => tr(zh, "Show Message", "顯示訊息"),
        "string-process" => tr(zh, "String Process", "字串處理"),
        "byte-process" => tr(zh, "Byte Process", "位元組處理"),
        "array-process" => tr(zh, "Array Process", "陣列處理"),
        "background" => tr(zh, "Background", "背景"),
        "bg-interaction" => tr(zh, "Background interaction", "背景互動"),
        _ => return None,
    })
}

fn action_label(tool: &str, action: &str, zh: bool) -> Option<&'static str> {
    Some(match (tool, action) {
        ("powers", "set-output") => tr(zh, "Power Set Output", "設定電源輸出"),
        ("powers", "protection-status") => tr(zh, "Power Protection Status", "電源保護狀態"),
        ("powers", "measure") => tr(zh, "Power Measure", "電源量測"),
        ("powers", "output-on") => tr(zh, "Power Output ON", "開啟電源輸出（ON）"),
        ("powers", "output-off") => tr(zh, "Power Output OFF", "關閉電源輸出（OFF）"),
        ("meters", "measure") => tr(zh, "Meter Measure", "電表量測"),
        ("serial", "send") => tr(zh, "Serial Send", "Serial 傳送"),
        ("serial", "send-file") => tr(zh, "Serial Send File", "Serial 傳送檔案"),
        ("serial", "receive") => tr(zh, "Serial Receive", "Serial 接收"),
        ("serial", "query") => tr(zh, "Serial Query", "Serial 查詢"),
        ("scopes", "channel-display") => tr(zh, "Scope Channel Display", "示波器通道顯示"),
        ("scopes", "channel-scale") => tr(zh, "Scope Channel Scale", "示波器通道刻度"),
        ("scopes", "channel-offset") => tr(zh, "Scope Channel Offset", "示波器通道偏移"),
        ("scopes", "timebase-scale") => tr(zh, "Scope Horizontal Scale", "示波器水平軸刻度"),
        ("scopes", "timebase-position") => tr(zh, "Scope Horizontal Position", "示波器水平軸位置"),
        ("scopes", "trigger-edge") => tr(zh, "Scope Edge Trigger", "示波器邊緣觸發"),
        ("scopes", "single-wait") => tr(zh, "Scope Single Wait", "示波器單次觸發等待"),
        ("scopes", "measure") => tr(zh, "Scope Measure", "示波器量測"),
        ("scopes", "capture") => tr(zh, "Scope Capture", "示波器擷取"),
        ("scopes", "screenshot") => tr(zh, "Scope Screenshot", "示波器螢幕截圖"),
        ("scopes", "autoscale") => tr(zh, "Scope AutoScale", "示波器自動調整"),
        ("electronicload", "set-load") => tr(zh, "Load Set", "設定負載"),
        ("electronicload", "input-on") => tr(zh, "Load Input ON", "開啟負載輸入（ON）"),
        ("electronicload", "input-off") => tr(zh, "Load Input OFF", "關閉負載輸入（OFF）"),
        ("electronicload", "measure") => tr(zh, "Load Measure", "電子負載量測"),
        ("electronicload", "input-state") => tr(zh, "Load Input State", "負載輸入狀態"),
        ("electronicload", "readback") => tr(zh, "Load Readback", "負載設定回讀"),
        ("electronicload", "protection-status") => tr(zh, "Load Protection Status", "負載保護狀態"),
        ("wavegen", "set-waveform") => tr(zh, "Wavegen Set Waveform", "設定波形產生器波形"),
        ("wavegen", "output-on") => tr(zh, "Wavegen Output ON", "開啟波形產生器輸出"),
        ("wavegen", "output-off") => tr(zh, "Wavegen Output OFF", "關閉波形產生器輸出"),
        ("wavegen", "status") => tr(zh, "Wavegen Status", "波形產生器狀態"),
        ("wavegen", "readback") => tr(zh, "Wavegen Readback", "波形產生器讀回"),
        ("wavegen", "set-sync") => tr(zh, "Wavegen Set Sync", "設定波形產生器同步"),
        ("wavegen", "sync-on") => tr(zh, "Wavegen Sync ON", "開啟波形產生器同步"),
        ("wavegen", "sync-off") => tr(zh, "Wavegen Sync OFF", "關閉波形產生器同步"),
        ("wavegen", "trigger") => tr(zh, "Wavegen Trigger", "波形產生器觸發"),
        ("wavegen", "phase-sync") => tr(zh, "Wavegen Phase Sync", "波形產生器相位同步"),
        ("wavegen", "set-output") => tr(zh, "Wavegen Set Output", "設定波形產生器輸出"),
        _ => return None,
    })
}

fn background_action_label(action: &str, zh: bool) -> Option<&'static str> {
    Some(match action {
        "worker-on" => tr(zh, "Background Worker ON", "背景啟動 Worker（ON）"),
        "worker-off" => tr(zh, "Background Worker OFF", "背景關閉 Worker（OFF）"),
        "capture-on" => tr(zh, "Background Capture ON", "背景開始擷取（ON）"),
        "capture-off" => tr(zh, "Background Capture OFF", "背景停止擷取（OFF）"),
        _ => return None,
    })
}

fn interaction_label(kind: &str, zh: bool) -> Option<&'static str> {
    Some(match kind {
        "command" => tr(zh, "BG Command", "背景命令"),
        "get-latest" => tr(zh, "Get Latest", "取得最新資料"),
        "wait-next" => tr(zh, "Wait Next", "等待下一筆"),
        "get-command-result" => tr(zh, "Get Command Result", "取得命令結果"),
        "get-buffer-data" => tr(zh, "Get Buffer Data", "取得 Buffer 資料 (Get Buffer Data)"),
        "get-buffer-status" => tr(
            zh,
            "Get Buffer Status",
            "取得 Buffer 狀態 (Get Buffer Status)",
        ),
        _ => return None,
    })
}

fn command_label(command: &str, zh: bool) -> String {
    match command {
        "software-trigger" => tr(zh, "Software Trigger", "軟體觸發").to_owned(),
        "serial-send" => tr(zh, "Serial Send", "Serial 傳送").to_owned(),
        "serial-send-file" => tr(zh, "Serial Send File", "Serial 傳送檔案").to_owned(),
        other => other.to_owned(),
    }
}

fn process_operation_name(kind: &str, zh: bool) -> Option<&'static str> {
    Some(match kind {
        "length" => tr(zh, "Length", "長度 (Length)"),
        "substring" => tr(zh, "Substring", "截取 (Substring)"),
        "concat" => tr(zh, "Concat", "串接 (Concat)"),
        "contains" => tr(zh, "Contains", "包含 (Contains)"),
        "index-of" => tr(zh, "Index Of", "搜尋索引 (Index Of)"),
        "replace" => tr(zh, "Replace", "取代 (Replace)"),
        "trim" => tr(zh, "Trim", "移除前後空白 (Trim)"),
        "to-upper-case" => tr(zh, "To Upper Case", "轉大寫 (To Upper Case)"),
        "to-lower-case" => tr(zh, "To Lower Case", "轉小寫 (To Lower Case)"),
        "to-number" => tr(zh, "To Number", "轉數值 (To Number)"),
        "byte-length" => tr(zh, "Byte Length", "Byte 長度 (Byte Length)"),
        "get-byte" => tr(zh, "Get Byte", "取得 Byte (Get Byte)"),
        "get-bytes" => tr(zh, "Get Bytes", "截取 Bytes (Get Bytes)"),
        "hex-to-number" => tr(zh, "Hex to Number", "Hex 轉數值"),
        "number-to-hex" => tr(zh, "Number to Hex", "數值轉 Hex"),
        "hex-to-text" => tr(zh, "Hex to Text", "Hex 轉文字"),
        "text-to-hex" => tr(zh, "Text to Hex", "文字轉 Hex"),
        "get-item" => tr(zh, "Get Item", "取得元素 (Get Item)"),
        _ => return None,
    })
}

fn operator_symbol(operator: &str, zh: bool) -> &str {
    match operator {
        "equal" => "==",
        "not-equal" => "!=",
        "greater-than" => ">",
        "greater-than-or-equal" => ">=",
        "less-than" => "<",
        "less-than-or-equal" => "<=",
        "add" => "+",
        "subtract" => "−",
        "multiply" => "×",
        "divide" => "÷",
        "round" => tr(zh, "Round", "四捨五入（.5 遠離零）"),
        "floor" => tr(zh, "Floor", "向下取整"),
        "ceil" => tr(zh, "Ceil", "向上取整"),
        "trunc" => tr(zh, "Trunc", "朝零截斷"),
        other => other,
    }
}

fn pointer_label(pointer: &str, source_step: &Value, wavegen: bool, zh: bool) -> String {
    if pointer.is_empty() {
        return tr(zh, "result", "結果").to_owned();
    }
    let segments: Vec<String> = pointer
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect();
    // Every curated result field (foreground actions, background
    // samples, buffer status) keeps its readable name, whether it is
    // the whole pointer or one segment of a nested path such as
    // /result/tx_hex or /values/<measurement>/value. Unknown segments
    // stay recognizable verbatim.
    let segment_label = |segment: &str| -> String {
        if wavegen && source_step["action"] == "readback" {
            if segment == "settings" {
                return match source_step["arguments"]["kind"].as_str() {
                    Some("waveform") => tr(zh, "waveform settings", "波形設定"),
                    Some("sync") => tr(zh, "Sync settings", "同步設定"),
                    Some("output") => tr(zh, "output settings", "輸出設定"),
                    _ => tr(zh, "advanced settings", "進階設定"),
                }
                .into();
            }
            return label(segment, zh, "wavegen/readback");
        }
        let known = match segment {
            "value" if segments.len() == 1 => {
                if source_step["type"] == "tool-action" {
                    Some(tr(zh, "measurement value", "量測值"))
                } else if matches!(
                    source_step["type"].as_str(),
                    Some("string-process" | "byte-process" | "array-process")
                ) {
                    Some(tr(zh, "processed value", "處理結果"))
                } else {
                    Some(tr(zh, "value", "值"))
                }
            }
            "value" => Some(tr(zh, "value", "值")),
            "values" => Some(tr(zh, "values", "值")),
            "unit" => Some(tr(zh, "unit", "單位")),
            "bytes_written" => Some(tr(zh, "bytes sent", "已傳送位元組數")),
            "file_bytes" => Some(tr(zh, "file byte count", "檔案位元組數")),
            "tx_hex" => Some(tr(zh, "transmitted data (hex)", "傳送資料（十六進位）")),
            "tx_bytes" => Some(tr(zh, "transmitted byte count", "傳送位元組數")),
            "rx_hex" => Some(tr(zh, "received data (hex)", "接收資料（十六進位）")),
            "rx_bytes" => Some(tr(zh, "received byte count", "接收位元組數")),
            "rx_text" => Some(tr(zh, "received text", "接收文字")),
            "partial_rx_hex" => Some(tr(
                zh,
                "partial received data (hex)",
                "部分接收資料（十六進位）",
            )),
            "partial_rx_bytes" => Some(tr(zh, "partial received byte count", "部分接收位元組數")),
            "partial_rx_text" => Some(tr(zh, "partial received text", "部分接收文字")),
            "delimiter_hex" => Some(tr(zh, "delimiter (hex)", "分隔符（十六進位）")),
            "outcome" => Some(tr(zh, "outcome", "結果狀態")),
            "timed_out" => Some(tr(zh, "timed-out flag", "是否逾時")),
            "capture_allowed" => Some(tr(zh, "capture allowed flag", "是否允許擷取")),
            "voltage" | "voltage_v" => Some(tr(zh, "voltage", "電壓")),
            "current" | "current_a" => Some(tr(zh, "current", "電流")),
            "power_w" => Some(tr(zh, "power", "功率")),
            "channel" => Some(tr(zh, "channel", "通道")),
            "valid" => Some(tr(zh, "valid flag", "是否有效")),
            "item" => Some(tr(zh, "measurement item", "量測項目")),
            "count" => Some(tr(zh, "count", "筆數")),
            "data" => Some(tr(zh, "data", "資料")),
            "measurements" => Some(tr(zh, "measurements", "量測")),
            "request" => Some(tr(zh, "request", "請求")),
            "arguments" => Some(tr(zh, "arguments", "參數")),
            "status" => Some(tr(zh, "status", "狀態")),
            "result" => Some(tr(zh, "result", "結果")),
            "input_state" => Some(tr(zh, "input state", "輸入狀態")),
            "active_mode" => Some(tr(zh, "active mode", "目前模式")),
            "function" => Some(tr(zh, "function", "功能")),
            "configuration" => Some(tr(zh, "configuration", "設定內容")),
            "condition" => Some(tr(zh, "protection condition", "保護狀態")),
            "settings" => Some(tr(zh, "protection settings", "保護設定")),
            "protection_tripped" => Some(tr(zh, "protection tripped flag", "保護是否已觸發")),
            "over_voltage_tripped" => {
                Some(tr(zh, "over-voltage tripped flag", "過電壓保護是否已觸發"))
            }
            "over_current_tripped" => {
                Some(tr(zh, "over-current tripped flag", "過電流保護是否已觸發"))
            }
            "capacity" => Some(tr(zh, "event capacity", "Event 容量")),
            "byte_capacity" => Some(tr(zh, "byte capacity", "Bytes 容量")),
            "buffered_bytes" => Some(tr(zh, "buffered bytes", "Buffer Bytes")),
            "full" => Some(tr(zh, "full flag", "是否已滿")),
            "overflowed" => Some(tr(zh, "overflowed flag", "是否曾遺失資料")),
            "dropped_count" => Some(tr(zh, "dropped count", "遺失組數")),
            "points" => Some(tr(zh, "points", "點數")),
            _ => None,
        };
        known.map_or_else(|| segment.to_owned(), ToOwned::to_owned)
    };
    segments
        .iter()
        .map(|segment| segment_label(segment))
        .collect::<Vec<_>>()
        .join(if zh { "的" } else { " / " })
}

fn except(value: &Value, excluded: &[&str]) -> Value {
    Value::Object(
        value
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| !excluded.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// Exact decimal equality with 1 for a For-loop increment, without
/// floating point: "1.0000000000000001" is a different increment from
/// the default 1 even though f64 cannot tell them apart, while "1.00",
/// "+1", "01" and "1_0"-style separators the decimal contract allows
/// are the default. Exponent notation is not part of that contract, so
/// it is never guessed to be the default.
fn decimal_is_one(value: &Value) -> bool {
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return false,
    };
    let digits = text.strip_prefix('+').unwrap_or(&text);
    if digits.starts_with('-') || !digits.starts_with(|c: char| c.is_ascii_digit()) {
        return false;
    }
    // Underscore separators must sit between digits, as the decimal
    // parser requires; anything else is not the default form.
    let bytes = digits.as_bytes();
    if bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'_'
            && !(index > 0
                && bytes[index - 1].is_ascii_digit()
                && bytes.get(index + 1).is_some_and(u8::is_ascii_digit))
    }) {
        return false;
    }
    let cleaned: String = digits.chars().filter(|c| *c != '_').collect();
    let (integer, fraction) = match cleaned.split_once('.') {
        Some((integer, fraction)) => (integer, fraction),
        None => (cleaned.as_str(), ""),
    };
    integer.trim_start_matches('0') == "1" && fraction.chars().all(|c| c == '0')
}

fn step_bindings(step: &Value) -> Value {
    if !step["bindings"].is_null() {
        return step["bindings"].clone();
    }
    let operation = &step["operation"];
    match step["type"].as_str() {
        Some("output" | "set-variable") => json!({ "value": step["value"] }),
        Some("if" | "while" | "assert") => {
            json!({ "left": step["left"], "right": step["right"] })
        }
        Some("string-process" | "byte-process" | "array-process") => step["arguments"].clone(),
        Some("bg-interaction") if operation["kind"] == "command" => operation["bindings"].clone(),
        Some("bg-interaction")
            if operation["kind"] == "get-buffer-data"
                && operation["selection"]["kind"] == "count" =>
        {
            json!({ "count": operation["selection"]["count"] })
        }
        Some("show-message") => {
            let fields: Vec<_> = items(&step["fields"])
                .iter()
                .filter(|f| f["kind"] == "output")
                .collect();
            if fields.is_empty() {
                Value::Null
            } else {
                json!(fields)
            }
        }
        _ => Value::Null,
    }
}

// Keep the whitespace definition aligned with the Desktop reference reader.
fn trim_reference_text(text: &str) -> &str {
    text.trim_matches(|character: char| character.is_whitespace() || character == '\u{feff}')
}

// One title per reference: the author's teaching title when it has
// visible text, otherwise the localized component name.
fn teaching_title<'a>(custom: Option<&'a str>, fallback: &'a str) -> &'a str {
    custom
        .map(trim_reference_text)
        .filter(|title| !title.is_empty())
        .unwrap_or(fallback)
}

fn open(out: &mut impl Write, title: &str) -> io::Result<()> {
    write!(
        out,
        "<section class=\"reference\"><strong class=\"ref-title\">{}</strong>",
        escape(title)
    )
}

fn note(out: &mut impl Write, note: &str) -> io::Result<()> {
    if !trim_reference_text(note).is_empty() {
        write!(out, "<p>{}</p>", escape(note))?;
    }
    Ok(())
}

fn write_rows(out: &mut impl Write, rows: &[(String, String)]) -> io::Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    write!(out, "<dl>")?;
    for (label, value) in rows {
        write!(out, "<dt>{}</dt><dd>{value}</dd>", escape(label))?;
    }
    write!(out, "</dl>")
}

fn tree(
    references: &References,
    out: &mut impl Write,
    step: &Value,
    position: &str,
    zh: bool,
) -> io::Result<()> {
    let label = references.step_label(step, zh);
    let summary = references.summary(step, zh);
    write!(
        out,
        "<li><strong>{}. {}</strong>",
        escape(position),
        escape(&label)
    )?;
    if !summary.is_empty() {
        write!(out, " <span class=\"muted\">— {}</span>", escape(&summary))?;
    }
    if let Some(author_summary) = step["id"]
        .as_str()
        .and_then(|id| references.summaries.get(id))
    {
        write!(out, "<p>{}</p>", escape(author_summary))?;
    }
    for (branch, suffix) in branches(step) {
        let children = items(&step[branch]);
        if children.is_empty() {
            continue;
        }
        match *branch {
            "then_steps" => write!(out, "<p>{}</p>", tr(zh, "THEN", "THEN（成立）"))?,
            "else_steps" => write!(out, "<p>{}</p>", tr(zh, "ELSE", "ELSE（不成立）"))?,
            _ => {}
        }
        write!(out, "<ul>")?;
        for (i, child) in children.iter().enumerate() {
            tree(
                references,
                out,
                child,
                &format!("{position}{suffix}{}", i + 1),
                zh,
            )?;
        }
        write!(out, "</ul>")?;
    }
    write!(out, "</li>")
}

/// Effective chart settings, following the Desktop reader and the
/// chart plotter group by group: the type always, plus only settings
/// that differ from the defaults a new chart starts with and can
/// actually affect this chart type and its plotted series. Custom
/// values (including 0, off and an empty axis title) are kept,
/// inactive groups and settings for series that are not plotted are
/// omitted, and unknown custom settings are still shown.
fn chart_settings(chart: &Value, zh: bool) -> Value {
    let kind = chart["type"].as_str().unwrap_or_default();
    let outputs: Vec<&str> = items(&chart["outputs"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    // Axis defaults: title differs per axis and chart type,
    // labels/ticks on, major grid only on the stored Y axis. The
    // stored X axis of a histogram or boxplot is categorical, so its
    // numeric bounds cannot take effect.
    let prune_axis = |axis: &Value, default_title: &str, default_grid: bool, numeric: bool| {
        Value::Object(
            axis.as_object()
                .into_iter()
                .flatten()
                .filter(|(key, value)| match key.as_str() {
                    "title" => value.as_str() != Some(default_title),
                    "min" | "max" | "interval" => numeric && !value.is_null(),
                    "show_labels" | "show_ticks" => value.as_bool() != Some(true),
                    "show_major_grid" => value.as_bool() != Some(default_grid),
                    _ => meaningful(value),
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    };
    // The automatic X title follows the plotter: a background source
    // names its axis, scatter names its X output, a histogram its
    // output, a boxplot has none, and the rest count iterations. A
    // stored "Iteration" on the first three is a custom title and
    // stays visible.
    let x_default_title: String = match chart["source"]["x_axis"].as_str() {
        Some("elapsed") => "Elapsed Time (s)".to_owned(),
        Some("timestamp") => "Timestamp".to_owned(),
        Some(_) => "Sample Index".to_owned(),
        None => match kind {
            "scatter" => chart["scatter_x_output"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or("Iteration")
                .to_owned(),
            "histogram" => outputs.first().copied().unwrap_or_default().to_owned(),
            "boxplot" => String::new(),
            _ => "Iteration".to_owned(),
        },
    };
    let y_default_title = if kind == "histogram" { "Count" } else { "" };
    // Keep only the entries a predicate accepts, dropping the group
    // entirely when nothing differs from the default.
    let prune_group = |value: &Value, keep: &dyn Fn(&str, &Value) -> bool| {
        Value::Object(
            value
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(key, item)| keep(key, item))
                .map(|(key, item)| (key.clone(), item.clone()))
                .collect(),
        )
    };
    // The combo assignment the plotter uses for one output: the
    // stored setting, or the default allocation (first output
    // column on the left axis, the rest line on the right).
    let combo_series = |name: &str, index: usize| -> Value {
        let stored = &chart["combo"]["series"][name];
        if stored.is_object() {
            let mut series = stored.clone();
            if series.get("axis").is_none() {
                series["axis"] = json!("left");
            }
            series
        } else if index == 0 {
            json!({"kind": "column", "axis": "left", "markers": false})
        } else {
            json!({"kind": "line", "axis": "right", "markers": false})
        }
    };
    let mut settings = serde_json::Map::new();
    for (key, value) in chart.as_object().into_iter().flatten() {
        let value = match key.as_str() {
            "id" | "title" | "source" | "page" | "outputs" => continue,
            "type" => value.clone(),
            "scatter_x_output" => {
                if kind != "scatter" || value.as_str().is_none_or(|name| name.is_empty()) {
                    continue;
                }
                value.clone()
            }
            "scatter" => {
                if kind != "scatter" {
                    continue;
                }
                // Marker size only draws with markers, line width
                // only with lines.
                let display = value["display"].as_str().unwrap_or("markers");
                prune_group(value, &|key, item| match key {
                    "display" => item.as_str() != Some("markers"),
                    "marker_size" => display != "lines" && item.as_f64() != Some(4.0),
                    "line_width" => display != "markers" && item.as_f64() != Some(2.0),
                    _ => meaningful(item),
                })
            }
            "line" => {
                if kind != "line" {
                    continue;
                }
                // Series markers are off by default; other per-series
                // settings are custom and stay. Settings for a
                // series that is not plotted do not take effect.
                let series = Value::Object(
                    value["series"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(name, _)| outputs.contains(&name.as_str()))
                        .map(|(name, item)| {
                            let pruned = prune_group(item, &|key, item| {
                                if key == "markers" {
                                    *item == json!(true)
                                } else {
                                    meaningful(item)
                                }
                            });
                            // Markers on reads as one line, like
                            // the reader's Series rows.
                            let value = if pruned.as_object().is_some_and(|object| {
                                object.len() == 1 && object.contains_key("markers")
                            }) {
                                json!(tr(zh, "Lines + markers", "線條 + 標記"))
                            } else {
                                pruned
                            };
                            (name.clone(), value)
                        })
                        .filter(|(_, item)| meaningful(item))
                        .collect(),
                );
                let mut line = serde_json::Map::new();
                if meaningful(&series) {
                    line.insert("series".to_owned(), series);
                }
                for (key, item) in value.as_object().into_iter().flatten() {
                    if key != "series" && meaningful(item) {
                        line.insert(key.clone(), item.clone());
                    }
                }
                // Present the series directly under the Series label
                // instead of nesting a second identical heading;
                // unknown line settings keep their keys beside them.
                let mut merged = match line.remove("series") {
                    Some(Value::Object(series)) => series,
                    _ => serde_json::Map::new(),
                };
                merged.extend(line);
                Value::Object(merged)
            }
            "marker_styles" => {
                // A marker style draws only where markers draw: a
                // line or combo series with markers on, or a scatter
                // that shows markers. The scatter marker size comes
                // from the scatter settings, not the style.
                let plotted = |name: &str| -> bool {
                    let Some(index) = outputs.iter().position(|output| *output == name) else {
                        return false;
                    };
                    match kind {
                        "line" => chart["line"]["series"][name]["markers"] == json!(true),
                        "scatter" => chart["scatter"]["display"].as_str() != Some("lines"),
                        "combo" => {
                            let series = combo_series(name, index);
                            series["kind"] == "line" && series["markers"] == json!(true)
                        }
                        _ => false,
                    }
                };
                Value::Object(
                    value
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(name, _)| plotted(name))
                        .map(|(name, style)| {
                            let style = if kind == "scatter" {
                                prune_group(style, &|key, item| key != "size" && meaningful(item))
                            } else {
                                style.clone()
                            };
                            // One readable line per series, like
                            // the reader's Style rows; unknown
                            // style keys keep the grouped form.
                            let known = ["shape", "size", "fill_color", "border_color"];
                            let flat = style.as_object().is_some_and(|object| {
                                object.keys().all(|key| known.contains(&key.as_str()))
                            });
                            if !flat {
                                return (name.clone(), style);
                            }
                            let shape = |value: &Value| match value.as_str() {
                                Some("circle") => tr(zh, "Circle", "圓形").to_owned(),
                                Some("square") => tr(zh, "Square", "方形").to_owned(),
                                Some("diamond") => tr(zh, "Diamond", "菱形").to_owned(),
                                Some("triangle") => tr(zh, "Triangle", "三角形").to_owned(),
                                _ => value.as_str().unwrap_or_default().to_owned(),
                            };
                            let mut parts = Vec::new();
                            if meaningful(&style["shape"]) {
                                parts.push(format!(
                                    "{} {}",
                                    tr(zh, "Marker shape", "標記形狀"),
                                    shape(&style["shape"])
                                ));
                            }
                            if meaningful(&style["size"]) {
                                parts.push(format!(
                                    "{} {}",
                                    tr(zh, "Marker size", "標記大小"),
                                    number_text(&style["size"])
                                ));
                            }
                            if meaningful(&style["fill_color"]) {
                                parts.push(format!(
                                    "{} {}",
                                    tr(zh, "Marker fill", "標記填色"),
                                    style["fill_color"].as_str().unwrap_or_default()
                                ));
                            }
                            if meaningful(&style["border_color"]) {
                                parts.push(format!(
                                    "{} {}",
                                    tr(zh, "Marker border", "標記邊框"),
                                    style["border_color"].as_str().unwrap_or_default()
                                ));
                            }
                            (name.clone(), json!(parts.join(" · ")))
                        })
                        .filter(|(_, style)| meaningful(style))
                        .collect(),
                )
            }
            "series_colors" => {
                // Boxplot series share one color; a histogram plots
                // only its first output. Colors for series that are
                // not plotted do not take effect.
                if kind == "boxplot" {
                    continue;
                }
                let plotted: &[&str] = if kind == "histogram" {
                    &outputs[..outputs.len().min(1)]
                } else {
                    &outputs
                };
                Value::Object(
                    value
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(name, _)| plotted.contains(&name.as_str()))
                        .map(|(name, color)| (name.clone(), color.clone()))
                        .collect(),
                )
            }
            "show_legend" => {
                if matches!(kind, "histogram" | "boxplot") || *value != json!(false) {
                    continue;
                }
                value.clone()
            }
            "legend_position" => {
                if matches!(kind, "histogram" | "boxplot")
                    || chart["show_legend"] == json!(false)
                    || value.as_str() == Some("top")
                {
                    continue;
                }
                value.clone()
            }
            "image_background" => {
                if value.as_str() == Some("light") {
                    continue;
                }
                value.clone()
            }
            "show_all_raw_data" => {
                if kind != "line" || *value != json!(true) {
                    continue;
                }
                value.clone()
            }
            "zoom" => {
                if !matches!(kind, "line" | "area" | "column" | "combo") {
                    continue;
                }
                prune_group(value, &|key, item| match key {
                    "enabled" => *item == json!(true),
                    "show_slider" => value["enabled"] == json!(true) && *item == json!(false),
                    _ => meaningful(item),
                })
            }
            "x_axis" => prune_axis(
                value,
                &x_default_title,
                false,
                !matches!(kind, "histogram" | "boxplot"),
            ),
            "y_axis" => prune_axis(value, y_default_title, true, true),
            "combo" => {
                if kind != "combo" {
                    continue;
                }
                let mut combo = serde_json::Map::new();
                // Every plotted output has an effective assignment,
                // stored or default-allocated; markers off is the
                // default and stays implicit.
                let series = Value::Object(
                    outputs
                        .iter()
                        .enumerate()
                        .map(|(index, name)| {
                            let assignment = combo_series(name, index);
                            let line = assignment["kind"] == "line";
                            // One readable line per series, like
                            // the reader: kind, axis, markers.
                            let kind_text = if line {
                                tr(zh, "Line", "折線圖")
                            } else {
                                tr(zh, "Column", "直條圖")
                            };
                            let axis_text = if assignment["axis"] == "right" {
                                tr(zh, "Right Y", "右 Y 軸")
                            } else {
                                tr(zh, "Left Y", "左 Y 軸")
                            };
                            let mut parts = vec![kind_text, axis_text];
                            if line && assignment["markers"] == json!(true) {
                                parts.push(tr(zh, "Lines + markers", "線條 + 標記"));
                            }
                            ((*name).to_owned(), json!(parts.join(" · ")))
                        })
                        .filter(|(_, item)| meaningful(item))
                        .collect(),
                );
                if meaningful(&series) {
                    combo.insert("series".to_owned(), series);
                }
                // The right axis is drawn only when a series uses it.
                let has_right = outputs
                    .iter()
                    .enumerate()
                    .any(|(index, name)| combo_series(name, index)["axis"] == "right");
                if has_right {
                    let right_axis = prune_axis(&value["right_axis"], "", false, true);
                    if meaningful(&right_axis) {
                        combo.insert("right_axis".to_owned(), right_axis);
                    }
                }
                // Unknown combo settings stay visible.
                for (key, item) in value.as_object().into_iter().flatten() {
                    if !matches!(key.as_str(), "series" | "right_axis") && meaningful(item) {
                        combo.insert(key.clone(), item.clone());
                    }
                }
                Value::Object(combo)
            }
            "histogram" => {
                if kind != "histogram" {
                    continue;
                }
                // A stored bin value under automatic bins is a
                // residue; the mode alone is the setting.
                let bins_custom = value["mode"].as_str() != Some("auto");
                prune_group(value, &|key, item| match key {
                    "mode" => bins_custom,
                    "value" => bins_custom && !item.is_null(),
                    "show_normal_curve" => *item == json!(true),
                    "mean" | "std_dev" => !item.is_null(),
                    _ => meaningful(item),
                })
            }
            "box_plot" => {
                if kind != "boxplot" {
                    continue;
                }
                prune_group(value, &|key, item| {
                    if key == "show_outliers" {
                        *item == json!(false)
                    } else {
                        meaningful(item)
                    }
                })
            }
            _ => value.clone(),
        };
        if meaningful(&value) {
            settings.insert(key.clone(), value);
        }
    }
    // A combo chart whose stored settings omit the combo group
    // entirely still plots with the default allocation.
    if kind == "combo" && !settings.contains_key("combo") && !outputs.is_empty() {
        let series = Value::Object(
            outputs
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    (
                        (*name).to_owned(),
                        if index == 0 {
                            json!(format!(
                                "{} · {}",
                                tr(zh, "Column", "直條圖"),
                                tr(zh, "Left Y", "左 Y 軸")
                            ))
                        } else {
                            json!(format!(
                                "{} · {}",
                                tr(zh, "Line", "折線圖"),
                                tr(zh, "Right Y", "右 Y 軸")
                            ))
                        },
                    )
                })
                .collect(),
        );
        settings.insert("combo".to_owned(), json!({"series": series}));
    }
    // The reader lists combo series and the right axis beside the
    // other settings, and boxplot outliers as a plain row; the
    // stored groups do not add a heading of their own.
    if let Some(Value::Object(combo)) = settings.remove("combo") {
        for (key, value) in combo {
            settings.insert(key, value);
        }
    }
    if let Some(Value::Object(box_plot)) = settings.remove("box_plot") {
        for (key, value) in box_plot {
            settings.insert(key, value);
        }
    }
    Value::Object(settings)
}

impl<W: Write> Renderer<'_, W> {
    pub(super) fn step(&mut self, p: &StepReference) -> Result<()> {
        let zh = self.zh;
        open(
            &mut self.out,
            teaching_title(
                p.teaching_title.as_deref(),
                tr(zh, "Step reference", "步驟引用"),
            ),
        )?;
        note(&mut self.out, &p.note)?;
        if let Some(entry) = self.references.step(&p.identity) {
            let step = entry.value;
            let mut rows: Vec<(String, String)> = Vec::new();
            let mut seen: Vec<StepField> = Vec::new();
            for selected in &p.fields {
                if seen.contains(selected) {
                    continue;
                }
                seen.push(*selected);
                let row = match selected {
                    StepField::Name => {
                        let name = self.references.step_name(step, zh);
                        let duplicated = self
                            .references
                            .steps
                            .values()
                            .filter(|other| self.references.step_name(other.value, zh) == name)
                            .count()
                            > 1;
                        let name = if duplicated {
                            let suffix = if zh {
                                format!("第 {} 步", entry.position)
                            } else {
                                format!("Step {}", entry.position)
                            };
                            format!("{name}{}", paren(zh, &suffix))
                        } else {
                            name
                        };
                        Some((tr(zh, "Name", "名稱").to_owned(), escape(&name)))
                    }
                    StepField::Position => Some((
                        tr(zh, "Position", "位置").to_owned(),
                        escape(&if zh {
                            format!("第 {} 步", entry.position)
                        } else {
                            format!("Step {}", entry.position)
                        }),
                    )),
                    StepField::Type => {
                        let kind = step["type"].as_str().unwrap_or_default();
                        // The Type field is the plain kind (a tool
                        // action adds its action); a loop range, a
                        // variable name and a custom name belong to
                        // the Name or Arguments fields, never here.
                        let mut text =
                            type_label(kind, zh).map_or_else(|| kind.to_owned(), ToOwned::to_owned);
                        if kind == "tool-action" {
                            let action = self.references.base_label(step, zh);
                            if action != text {
                                text = format!("{text}{}", paren(zh, &action));
                            }
                        }
                        Some((tr(zh, "Type", "類型").to_owned(), escape(&text)))
                    }
                    StepField::Target => self
                        .references
                        .target_display(step, zh)
                        .map(|target| (tr(zh, "Target", "目標").to_owned(), escape(&target))),
                    StepField::Arguments => {
                        let (value, ctx) = if step["type"] == "tool-action" {
                            let tool = step["target"]
                                .as_str()
                                .and_then(|id| self.references.tool_by_id(id))
                                .and_then(|tool| tool["tool"].as_str())
                                .unwrap_or_default();
                            (
                                parameter_value(
                                    tool,
                                    step["action"].as_str().unwrap_or_default(),
                                    &step["arguments"],
                                    &step["bindings"],
                                    false,
                                ),
                                format!("{tool}/{}", step["action"].as_str().unwrap_or_default()),
                            )
                        } else {
                            // The operation's own bindings are the data
                            // sources field, not command arguments:
                            // expanding the operation here would leak the
                            // unselected source (or repeat it when both
                            // fields are selected). The overview summary
                            // still shows the effective value.
                            // Target, background, action and name have
                            // their own rows (Target / Name / Type);
                            // Arguments is the step's parameters only.
                            let mut value = except(
                                step,
                                &[
                                    "id",
                                    "type",
                                    "name",
                                    "target",
                                    "background_id",
                                    "action",
                                    "steps",
                                    "then_steps",
                                    "else_steps",
                                    "bindings",
                                ],
                            );
                            if let Some(operation) =
                                value.get_mut("operation").and_then(Value::as_object_mut)
                            {
                                let bindings = operation.remove("bindings").unwrap_or(Value::Null);
                                // Nested Serial command arguments get
                                // the same defaults and residue
                                // filtering as the foreground action.
                                let action = match operation.get("command").and_then(Value::as_str)
                                {
                                    Some("serial-send") => Some("send"),
                                    Some("serial-send-file") => Some("send-file"),
                                    _ => None,
                                };
                                if let Some(action) = action
                                    && operation.get("kind").and_then(Value::as_str)
                                        == Some("command")
                                {
                                    let arguments =
                                        operation.get("arguments").cloned().unwrap_or(Value::Null);
                                    operation.insert(
                                        "arguments".to_owned(),
                                        parameter_value(
                                            "serial", action, &arguments, &bindings, false,
                                        ),
                                    );
                                }
                            }
                            // Capture is only meaningful on Worker
                            // actions; a stored false on a Capture
                            // action is not a setting.
                            if step["type"] == "background"
                                && matches!(
                                    step["action"].as_str(),
                                    Some("capture-on" | "capture-off")
                                )
                                && value["capture"] == json!(false)
                                && let Some(object) = value.as_object_mut()
                            {
                                object.remove("capture");
                            }
                            // A condition reads as one line in the
                            // reader, not as left/operator/right rows.
                            if matches!(step["type"].as_str(), Some("if" | "while" | "assert"))
                                && let Some(object) = value.as_object_mut()
                            {
                                object.remove("left");
                                object.remove("operator");
                                object.remove("right");
                                object.insert(
                                    "condition".to_owned(),
                                    json!(self.references.condition_text(step, zh)),
                                );
                            }
                            // The output time format flattens into
                            // its own rows, like the reader.
                            if step["type"] == "output"
                                && let Some(object) = value.as_object_mut()
                                && let Some(time_format) = object.remove("time_format")
                            {
                                match time_format["kind"].as_str() {
                                    Some("elapsed-time") => {
                                        object.insert(
                                            "time_format".to_owned(),
                                            time_format["format"].clone(),
                                        );
                                    }
                                    Some("timestamp") => {
                                        for key in ["include_date", "include_utc_offset"] {
                                            if !time_format[key].is_null() {
                                                object.insert(
                                                    key.to_owned(),
                                                    time_format[key].clone(),
                                                );
                                            }
                                        }
                                    }
                                    _ => {
                                        object.insert("time_format".to_owned(), time_format);
                                    }
                                }
                            }
                            let ctx = if matches!(
                                step["type"].as_str(),
                                Some("string-process" | "byte-process" | "array-process")
                            ) {
                                process_ctx(step)
                            } else {
                                step["type"].as_str().unwrap_or_default().to_owned()
                            };
                            (value, ctx)
                        };
                        if !meaningful(&value) {
                            None
                        } else {
                            let html = self.references.value_html(&value, zh, "arguments", &ctx);
                            (!html.is_empty())
                                .then(|| (tr(zh, "Arguments", "參數").to_owned(), html))
                        }
                    }
                    StepField::Bindings => {
                        // Derived sources are already inside Arguments
                        // (condition operands, message output fields,
                        // process inputs); selecting both fields must
                        // not repeat them.
                        let derived = matches!(
                            step["type"].as_str(),
                            Some(
                                "output"
                                    | "set-variable"
                                    | "if"
                                    | "while"
                                    | "assert"
                                    | "show-message"
                                    | "string-process"
                                    | "byte-process"
                                    | "array-process"
                            )
                        ) || (step["type"] == "bg-interaction"
                            && step["operation"]["kind"] == "get-buffer-data"
                            && step["operation"]["selection"]["kind"] == "count");
                        if derived && p.fields.contains(&StepField::Arguments) {
                            None
                        } else {
                            let value = step_bindings(step);
                            let ctx = if step["type"] == "tool-action" {
                                let tool = step["target"]
                                    .as_str()
                                    .and_then(|id| self.references.tool_by_id(id))
                                    .and_then(|tool| tool["tool"].as_str())
                                    .unwrap_or_default();
                                format!("{tool}/{}", step["action"].as_str().unwrap_or_default())
                            } else if step["type"] == "bg-interaction"
                                && step["operation"]["kind"] == "command"
                            {
                                // Command sources are Serial parameters,
                                // with the foreground labels and file
                                // information.
                                match step["operation"]["command"].as_str() {
                                    Some("serial-send") => "serial/send".to_owned(),
                                    Some("serial-send-file") => "serial/send-file".to_owned(),
                                    _ => "bg-interaction".to_owned(),
                                }
                            } else if matches!(
                                step["type"].as_str(),
                                Some("string-process" | "byte-process" | "array-process")
                            ) {
                                process_ctx(step)
                            } else {
                                step["type"].as_str().unwrap_or_default().to_owned()
                            };
                            // No bindings means no row at all, never a
                            // placeholder "(no value)" source.
                            if !meaningful(&value) {
                                None
                            } else {
                                let html = self.references.value_html(&value, zh, "bindings", &ctx);
                                (!html.is_empty())
                                    .then(|| (tr(zh, "Bindings", "綁定").to_owned(), html))
                            }
                        }
                    }
                };
                if let Some(row) = row {
                    rows.push(row);
                }
            }
            write_rows(&mut self.out, &rows)?;
        } else {
            write!(
                self.out,
                "<p class=\"muted\">{}</p>",
                escape(
                    &self
                        .references
                        .unavailable_text(self.references.former(&p.identity), zh)
                )
            )?;
        }
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn overview(&mut self, p: &WorkflowOverview) -> Result<()> {
        let zh = self.zh;
        open(
            &mut self.out,
            teaching_title(
                p.teaching_title.as_deref(),
                tr(zh, "Workflow overview", "流程概覽"),
            ),
        )?;
        note(&mut self.out, &p.note)?;
        write!(self.out, "<ul class=\"ref-tree\">")?;
        if p.roots.is_empty() {
            let steps = items(&self.references.wire["workflow"]["steps"]);
            if steps.is_empty() {
                write!(
                    self.out,
                    "<li class=\"muted\">{}</li>",
                    tr(zh, "No steps", "尚無步驟")
                )?;
            }
            for (i, step) in steps.iter().enumerate() {
                tree(
                    &self.references,
                    &mut self.out,
                    step,
                    &(i + 1).to_string(),
                    zh,
                )?;
            }
        } else {
            let mut roots: Vec<_> = p
                .roots
                .iter()
                .map(|id| (id, self.references.step(id)))
                .collect();
            roots.sort_by_key(|(_, step)| step.map_or(usize::MAX, |step| step.order));
            for (id, step) in roots {
                if let Some(step) = step {
                    tree(
                        &self.references,
                        &mut self.out,
                        step.value,
                        &step.position,
                        zh,
                    )?;
                } else {
                    write!(
                        self.out,
                        "<li class=\"muted\">{}</li>",
                        escape(
                            &self
                                .references
                                .unavailable_text(self.references.former(id), zh,)
                        )
                    )?;
                }
            }
        }
        write!(self.out, "</ul>")?;
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn tool(&mut self, p: &ToolReference) -> Result<()> {
        let zh = self.zh;
        open(
            &mut self.out,
            teaching_title(
                p.teaching_title.as_deref(),
                tr(zh, "Tool reference", "工具引用"),
            ),
        )?;
        note(&mut self.out, &p.note)?;
        let tool = self
            .references
            .target(&p.identity, IdentityKind::Tool)
            .and_then(|id| self.references.tool_by_id(id));
        if let Some(tool) = tool {
            let mut rows: Vec<(String, String)> = Vec::new();
            let mut seen: Vec<ToolField> = Vec::new();
            for selected in &p.fields {
                if seen.contains(selected) {
                    continue;
                }
                seen.push(*selected);
                let row = match selected {
                    ToolField::Name => Some((
                        tr(zh, "Name", "名稱").to_owned(),
                        escape(&self.references.tool_display(tool, zh)),
                    )),
                    ToolField::Tool => Some((
                        tr(zh, "Tool", "工具").to_owned(),
                        escape(tool_name(tool["tool"].as_str().unwrap_or_default())),
                    )),
                    ToolField::Setup => {
                        // No initial setup (for example Powers) shows no
                        // empty settings section at all.
                        let ctx = format!("setup:{}", tool["tool"].as_str().unwrap_or_default());
                        let mut setup = tool["setup"].clone();
                        // The canonical Template wire omits the Meters
                        // software-trigger default; it is still the
                        // effective trigger mode operators will use.
                        if tool["tool"] == "meters"
                            && setup.is_object()
                            && setup.get("trigger_mode").is_none()
                            && meaningful(&setup)
                        {
                            setup["trigger_mode"] = json!("software");
                        }
                        if tool["tool"] == "meters" && setup.is_object() {
                            // A stored manual range is inert under auto
                            // range; under manual range it carries the
                            // measurement's unit.
                            if setup["range_mode"] == "auto" {
                                setup.as_object_mut().unwrap().remove("manual_range");
                            } else if let Some(range) = setup.get("manual_range").cloned()
                                && (range.is_number() || range.is_string())
                            {
                                let unit = if setup["measurement"] == "current-dc" {
                                    "A"
                                } else {
                                    "V"
                                };
                                let text = match &range {
                                    Value::Number(_) => number_text(&range),
                                    Value::String(text) => text.clone(),
                                    _ => unreachable!(),
                                };
                                // The reader folds the manual range
                                // into the range-mode row itself.
                                setup["range_mode"] = json!(if zh {
                                    format!("手動 {text} {unit}")
                                } else {
                                    format!("Manual {text} {unit}")
                                });
                                setup.as_object_mut().unwrap().remove("manual_range");
                            }
                            // Mode-specific fields are teaching content
                            // only in the mode where they take effect;
                            // a stored value from another mode does not
                            // run (matching the reader).
                            let object = setup.as_object_mut().unwrap();
                            if object.get("measurement").and_then(Value::as_str)
                                != Some("voltage-dc")
                            {
                                object.remove("dcv_input_impedance");
                            }
                            if object.get("measurement").and_then(Value::as_str)
                                != Some("current-dc")
                            {
                                object.remove("current_terminal");
                            }
                            let trigger = object
                                .get("trigger_mode")
                                .and_then(Value::as_str)
                                .unwrap_or("software")
                                .to_owned();
                            if !matches!(trigger.as_str(), "external" | "external-custom") {
                                object.remove("hw_trigger_slope");
                                object.remove("hw_trigger_delay_s");
                            }
                            if !trigger.ends_with("-custom") {
                                object.remove("sample_count");
                                object.remove("buffer_drain_size");
                                object.remove("allow_buffer_overflow_risk");
                            }
                            // Custom triggers sample once when the count
                            // is omitted. The buffer-overflow risk flag
                            // is a safety choice and is never restored.
                            if matches!(
                                setup["trigger_mode"].as_str(),
                                Some("software-custom" | "immediate-custom" | "external-custom")
                            ) && setup.get("sample_count").is_none()
                            {
                                setup["sample_count"] = json!(1);
                            }
                        }
                        // Per-channel setup reads as one group per
                        // channel (CH2 / Channel 1), not as a numbered
                        // list repeating the channel row.
                        if tool["tool"] == "scopes"
                            && let Some(channels) = setup["channels"].as_array().cloned()
                        {
                            let grouped = Value::Object(
                                channels
                                    .iter()
                                    .map(|channel| {
                                        (
                                            format!("CH{}", number_text(&channel["channel"])),
                                            except(channel, &["channel"]),
                                        )
                                    })
                                    .collect(),
                            );
                            setup["channels"] = grouped;
                        }
                        if tool["tool"] == "powers"
                            && let Some(channels) =
                                setup["protection"]["channels"].as_array().cloned()
                            && let Some(protection) =
                                setup.get_mut("protection").and_then(Value::as_object_mut)
                        {
                            protection.remove("channels");
                            for channel in &channels {
                                let label = if zh {
                                    format!("通道 {}", number_text(&channel["channel"]))
                                } else {
                                    format!("Channel {}", number_text(&channel["channel"]))
                                };
                                protection.insert(label, except(channel, &["channel"]));
                            }
                        }
                        if tool["tool"] == "scopes"
                            && setup["acquisition"]["acquisition_type"] != "average"
                            && let Some(acquisition) =
                                setup.get_mut("acquisition").and_then(Value::as_object_mut)
                        {
                            acquisition.remove("average_count");
                        }
                        // Serial TCP timeouts likewise omit their
                        // effective defaults from the canonical wire.
                        // The stored setup keeps both transports'
                        // fields; only the selected transport's fields
                        // are effective, matching the reader.
                        if tool["tool"] == "serial" && setup.is_object() {
                            if setup["transport"] == "tcp" {
                                if setup.get("connect_timeout_ms").is_none() {
                                    setup["connect_timeout_ms"] = json!(3000);
                                }
                                if setup.get("io_timeout_ms").is_none() {
                                    setup["io_timeout_ms"] = json!(1000);
                                }
                                for key in [
                                    "baud",
                                    "data_bits",
                                    "parity",
                                    "stop_bits",
                                    "flow_control",
                                    "timeout_ms",
                                ] {
                                    setup.as_object_mut().unwrap().remove(key);
                                }
                            } else {
                                for key in ["connect_timeout_ms", "io_timeout_ms"] {
                                    setup.as_object_mut().unwrap().remove(key);
                                }
                                // Omitted UART fields run with the
                                // Core wire defaults (8/none/1/none
                                // and a 1000 ms I/O timeout).
                                if setup["transport"] == "serial" {
                                    for (key, value) in [
                                        ("data_bits", json!(8)),
                                        ("parity", json!("none")),
                                        ("stop_bits", json!(1)),
                                        ("flow_control", json!("none")),
                                        ("timeout_ms", json!(1000)),
                                    ] {
                                        if setup.get(key).is_none() {
                                            setup[key] = value;
                                        }
                                    }
                                }
                            }
                        }
                        let html = self.references.value_html(&setup, zh, "setup", &ctx);
                        (!html.is_empty()).then(|| (tr(zh, "Setup", "設定").to_owned(), html))
                    }
                };
                if let Some(row) = row {
                    rows.push(row);
                }
            }
            write_rows(&mut self.out, &rows)?;
        } else {
            write!(
                self.out,
                "<p class=\"muted\">{}</p>",
                escape(
                    &self
                        .references
                        .unavailable_text(self.references.former(&p.identity), zh)
                )
            )?;
        }
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn chart(&mut self, p: &ChartReference) -> Result<()> {
        let zh = self.zh;
        open(
            &mut self.out,
            teaching_title(
                p.teaching_title.as_deref(),
                tr(zh, "Chart reference", "圖表引用"),
            ),
        )?;
        note(&mut self.out, &p.note)?;
        let charts = items(&self.references.wire["output_views"]["charts"]);
        if let Some(chart) = charts.iter().find(|chart| chart["id"] == p.chart_id) {
            let mut rows: Vec<(String, String)> = Vec::new();
            let mut seen: Vec<ChartField> = Vec::new();
            for selected in &p.fields {
                if seen.contains(selected) {
                    continue;
                }
                seen.push(*selected);
                let row = match selected {
                    ChartField::Title => {
                        // Untitled charts duplicate each other just as
                        // same-titled ones do; qualify by source, then
                        // page, then id so each stays identifiable.
                        let base = |other: &Value| {
                            other["title"]
                                .as_str()
                                .filter(|title| !title.trim().is_empty())
                                .map_or_else(
                                    || tr(zh, "Untitled chart", "未命名圖表").to_owned(),
                                    ToOwned::to_owned,
                                )
                        };
                        let title = base(chart);
                        let qualifier = |other: &Value| -> String {
                            if !other["source"].is_null() {
                                other["source"]["background_id"]
                                    .as_str()
                                    .and_then(|id| self.references.background_display(id, zh))
                                    .unwrap_or_else(|| {
                                        other["id"].as_str().unwrap_or_default().to_owned()
                                    })
                            } else {
                                let page = other["page"].as_str().unwrap_or_default();
                                let outputs: Vec<&str> = items(&other["outputs"])
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .collect();
                                let source = [page]
                                    .into_iter()
                                    .chain(outputs)
                                    .filter(|part| !part.is_empty())
                                    .collect::<Vec<_>>()
                                    .join(" · ");
                                if source.is_empty() {
                                    other["id"].as_str().unwrap_or_default().to_owned()
                                } else {
                                    source
                                }
                            }
                        };
                        let duplicated =
                            charts.iter().filter(|other| base(other) == title).count() > 1;
                        let title = if duplicated {
                            let visible = qualifier(chart);
                            // Charts that differ only where the
                            // qualifier does not look (X axis, field,
                            // type, settings) would still read
                            // identically; the id is the last
                            // distinguisher, decided by the final
                            // visible name rather than raw equality.
                            let qualifier = if charts.iter().any(|other| {
                                other["id"] != chart["id"]
                                    && base(other) == title
                                    && qualifier(other) == visible
                            }) {
                                format!("{visible} · {}", p.chart_id)
                            } else {
                                visible
                            };
                            format!("{title}{}", paren(zh, &qualifier))
                        } else {
                            title
                        };
                        Some((tr(zh, "Title", "標題").to_owned(), escape(&title)))
                    }
                    ChartField::Source => {
                        let html = self.references.chart_source_html(chart, zh);
                        (!html.is_empty()).then(|| (tr(zh, "Source", "資料來源").to_owned(), html))
                    }
                    ChartField::Settings => {
                        let mut value = chart_settings(chart, zh);
                        // The scatter X output traces back to the step
                        // that produces it, like chart sources do.
                        if let Some(name) =
                            value["scatter_x_output"].as_str().map(ToOwned::to_owned)
                        {
                            let source = self.references.output_source_text(chart, &name, zh);
                            value["scatter_x_output"] =
                                json!(format!("{name}{}", paren(zh, &source)));
                        }
                        let ctx = format!("chart:{}", chart["type"].as_str().unwrap_or_default());
                        let html = self.references.value_html(&value, zh, "settings", &ctx);
                        (!html.is_empty()).then(|| (tr(zh, "Settings", "設定").to_owned(), html))
                    }
                };
                if let Some(row) = row {
                    rows.push(row);
                }
            }
            write_rows(&mut self.out, &rows)?;
        } else {
            write!(
                self.out,
                "<p class=\"muted\">{}</p>",
                escape(&self.references.unavailable_text(&p.chart_id, zh))
            )?;
        }
        let expected_text = p
            .expected_text
            .as_deref()
            .filter(|text| !trim_reference_text(text).is_empty());
        if expected_text.is_some() || p.expected_image.is_some() {
            let label = tr(zh, "Expected result", "預期結果");
            write!(self.out, "<div><strong>{label}</strong>")?;
            if let Some(text) = expected_text {
                write!(self.out, "<p>{}</p>", escape(text))?;
            }
            if let Some(key) = &p.expected_image {
                self.image(key, label, "")?;
            }
            write!(self.out, "</div>")?;
        }
        write!(self.out, "</section>")?;
        Ok(())
    }
}
