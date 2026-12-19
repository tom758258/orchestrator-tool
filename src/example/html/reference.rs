use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use serde_json::{Value, json};

use super::{Renderer, escape};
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
    pub(super) fn new(wire: &'a Value, identities: &'a [Identity], root: &std::path::Path) -> Self {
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
        Self {
            wire,
            steps,
            identities: identities.iter().map(|i| (i.id.as_str(), i)).collect(),
            file_sizes,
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
    fn tool_display(&self, tool: &Value, zh: bool) -> String {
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
                    format!("{display}{}", paren(zh, &format!("{name} · {id}")))
                } else {
                    format!("{display}{}", paren(zh, name))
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
                    format!("{name}{}", paren(zh, id))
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
        let duplicated = backgrounds
            .iter()
            .filter(|other| other["tool_instance_id"] == background["tool_instance_id"])
            .count()
            > 1;
        Some(match (tool, duplicated) {
            (Some(tool), true) => format!("{label} {id}{}", paren(zh, &tool)),
            (Some(tool), false) => format!("{label}{}", paren(zh, &tool)),
            (None, _) => format!("{label} {id}"),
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
                    format!("訊息視窗 {window}")
                } else {
                    format!("Message window {window}")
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

    fn step_label(&self, step: &Value, zh: bool) -> String {
        let kind = step["type"].as_str().unwrap_or_default();
        let label = match kind {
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
            "output" => {
                let name = step["name"].as_str().filter(|name| !name.is_empty());
                match name {
                    Some(name) if zh => format!("輸出 {name}"),
                    Some(name) => format!("Output {name}"),
                    None => tr(zh, "Output", "輸出").to_owned(),
                }
            }
            "for" => {
                let variable = step["variable"].as_str().unwrap_or_default();
                let start = scalar_text("start", &step["range"]["start"], zh, "");
                let stop = scalar_text("stop", &step["range"]["stop"], zh, "");
                if zh {
                    format!("For 迴圈 {variable} = {start}..{stop}")
                } else {
                    format!("For {variable} = {start}..{stop}")
                }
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
                let base = interaction_label(operation["kind"].as_str().unwrap_or_default(), zh);
                match (base, operation["command"].as_str()) {
                    (Some(base), Some(command)) => {
                        let command = command_label(command, zh);
                        if zh {
                            format!("{base}：{command}")
                        } else {
                            format!("{base}: {command}")
                        }
                    }
                    (Some(base), None) => base.to_owned(),
                    (None, _) => operation["kind"].as_str().unwrap_or_default().to_owned(),
                }
            }
            _ => type_label(kind, zh).map_or_else(|| kind.to_owned(), ToOwned::to_owned),
        };
        // A custom step name leads; the action stays visible for context.
        if kind != "output"
            && let Some(name) = step["name"].as_str().filter(|name| !name.is_empty())
            && name != label
        {
            return format!("{name}{}", paren(zh, &label));
        }
        label
    }

    fn condition_text(&self, step: &Value, zh: bool) -> String {
        let left = self.value_text(&step["left"], zh, "left", "");
        let right = self.value_text(&step["right"], zh, "right", "");
        let operator = operator_symbol(step["operator"].as_str().unwrap_or_default());
        format!("{left} {operator} {right}")
    }

    fn entries_text(&self, value: &Value, zh: bool, ctx: &str) -> String {
        entries(value)
            .into_iter()
            .map(|(key, item)| {
                let text = self.value_text(item, zh, key, ctx);
                if key == "channel" {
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
                let arguments = self.entries_text(&step["arguments"], zh, &ctx);
                if !arguments.is_empty() {
                    parts.push(arguments);
                }
                if meaningful(&step["bindings"]) {
                    let sources = self.entries_text(&step["bindings"], zh, &ctx);
                    if !sources.is_empty() {
                        parts.push(if zh {
                            format!("資料來源：{sources}")
                        } else {
                            format!("Data sources: {sources}")
                        });
                    }
                }
                join(parts)
            }
            "wait" => self.scalar("duration_ms", &step["duration_ms"], zh, ""),
            "output" => {
                let source = self.value_text(&step["value"], zh, "value", "");
                match step["page"].as_str().filter(|page| !page.is_empty()) {
                    Some(page) if zh => format!("{source}（頁面：{page}）"),
                    Some(page) => format!("{source} (page: {page})"),
                    None => source,
                }
            }
            "set-variable" => format!(
                "{} = {}",
                step["variable"].as_str().unwrap_or_default(),
                self.value_text(&step["value"], zh, "value", "")
            ),
            "if" => self.condition_text(step, zh),
            "while" => {
                let condition = self.condition_text(step, zh);
                match &step["max_iterations"] {
                    Value::Null => {
                        if zh {
                            format!("{condition}（無次數上限）")
                        } else {
                            format!("{condition} (no iteration limit)")
                        }
                    }
                    value if meaningful(value) => {
                        let limit = self.scalar("max_iterations", value, zh, "");
                        if zh {
                            format!("{condition}（最多 {limit} 次）")
                        } else {
                            format!("{condition} (max {limit} iterations)")
                        }
                    }
                    _ => condition,
                }
            }
            "for" => {
                let step_value = &step["range"]["step"];
                if meaningful(step_value)
                    && step_value
                        .as_str()
                        .and_then(|text| text.parse::<f64>().ok())
                        .or_else(|| step_value.as_f64())
                        != Some(1.0)
                {
                    let text = self.scalar("step", step_value, zh, "");
                    if zh {
                        format!("步進 {text}")
                    } else {
                        format!("step {text}")
                    }
                } else {
                    String::new()
                }
            }
            "assert" => {
                let condition = self.condition_text(step, zh);
                match step["message"].as_str().filter(|text| !text.is_empty()) {
                    Some(message) => format!("{condition} — {message}"),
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
                    .map(|field| self.value_text(field, zh, "fields", ""))
                    .collect::<Vec<_>>()
                    .join(" ");
                if !fields.is_empty() {
                    parts.push(fields);
                }
                join(parts)
            }
            "string-process" | "byte-process" | "array-process" => {
                let operation = process_operation_label(step, zh);
                let arguments = self.entries_text(&step["arguments"], zh, kind);
                join(vec![operation, arguments])
            }
            "background" => {
                let mut parts = Vec::new();
                if let Some(target) = self.target_display(step, zh) {
                    parts.push(target);
                }
                if step["capture"] == true {
                    parts.push(tr(zh, "capture on", "同時擷取").to_owned());
                }
                join(parts)
            }
            "bg-interaction" => {
                let mut parts = Vec::new();
                if let Some(target) = self.target_display(step, zh) {
                    parts.push(target);
                }
                let operation = &step["operation"];
                if meaningful(&operation["arguments"]) {
                    parts.push(self.entries_text(&operation["arguments"], zh, ""));
                }
                if meaningful(&operation["bindings"]) {
                    parts.push(self.entries_text(&operation["bindings"], zh, ""));
                }
                match operation["selection"]["kind"].as_str() {
                    Some("all") => {
                        parts.push(tr(zh, "all buffered data", "全部緩衝資料").to_owned())
                    }
                    Some("count") => {
                        let count =
                            self.value_text(&operation["selection"]["count"], zh, "count", "");
                        parts.push(if zh {
                            format!("取 {count} 筆")
                        } else {
                            format!("take {count}")
                        });
                    }
                    _ => {}
                }
                if let Some(source) = operation["source_step"].as_str()
                    && !source.is_empty()
                {
                    parts.push(self.step_output_text(source, "", zh));
                }
                if meaningful(&step["timeout_ms"]) {
                    let timeout = self.scalar("timeout_ms", &step["timeout_ms"], zh, "");
                    parts.push(if zh {
                        format!("逾時 {timeout}")
                    } else {
                        format!("timeout {timeout}")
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

    fn step_output_text(&self, step_id: &str, pointer: &str, zh: bool) -> String {
        let Some(entry) = self.steps.get(step_id) else {
            // A deleted or unknown source is reported as unavailable; it is
            // never presented as a fixed value or a same-named new step.
            return self.unavailable_text(step_id, zh);
        };
        let field = pointer_label(pointer, entry.value, zh);
        if zh {
            format!("取第 {} 步的{field}", entry.position)
        } else {
            format!("the {field} from step {}", entry.position)
        }
    }

    /// Data-source values (literal / variable / step output / expression /
    /// elapsed time / timestamp, plus show-message output fields) as text.
    /// Returns `None` for ordinary values.
    fn source_text(&self, value: &Value, zh: bool) -> Option<String> {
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
                    let text = self.value_text(inner, zh, "value", "");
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
                        operator_symbol(operator),
                        self.value_text(right, zh, "right", "")
                    ),
                    None => format!("{}({left})", operator_symbol(operator)),
                })
            }
            "elapsed-time" => Some(tr(zh, "the elapsed time", "執行經過時間").to_owned()),
            "timestamp" => Some(tr(zh, "the current timestamp", "目前時間戳記").to_owned()),
            _ => None,
        }
    }

    /// Chart source: each output field traced back to the step that
    /// produces it, matching the Desktop reader. A missing output step
    /// is reported as unavailable, never matched to a same-named step
    /// on another page.
    fn chart_source_html(&self, chart: &Value, zh: bool) -> String {
        if !chart["source"].is_null() {
            return self.value_html(&chart["source"], zh, "source", "chart");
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
            let producer = self.steps.values().find(|entry| {
                entry.value["type"] == "output"
                    && entry.value["name"] == name
                    && entry.value["page"] == page
            });
            let source = producer.map_or_else(
                || self.unavailable_text(name, zh),
                |entry| self.value_text(&entry.value["value"], zh, "value", ""),
            );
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
        if let Some(source) = self.source_text(value, zh) {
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
            return self.value_html(inner, zh, key, ctx);
        }
        if let Some(source) = self.source_text(value, zh) {
            return escape(&source);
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
                    html.push_str(&format!(
                        "<li><span class=\"ref-key\">{}{}</span>{rendered}</li>",
                        escape(&label(child_key, zh, ctx)),
                        if zh { "：" } else { ": " }
                    ));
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
            "source_step" | "step_id" if value.is_string() => {
                escape(&self.step_output_text(value.as_str().unwrap_or_default(), "", zh))
            }
            "operation" if value.is_object() => {
                let kind = value["kind"].as_str().unwrap_or_default();
                let name = interaction_label(kind, zh)
                    .or_else(|| process_operation_name(kind, zh))
                    .map_or_else(|| kind.to_owned(), ToOwned::to_owned);
                let rest = except(value, &["kind"]);
                if meaningful(&rest) {
                    format!("{}{}", escape(&name), self.value_html(&rest, zh, key, ctx))
                } else {
                    escape(&name)
                }
            }
            _ => self.value_html(value, zh, key, ctx),
        }
    }
}

fn child_context(ctx: &str, key: &str) -> String {
    // Series names and channel numbers are author-chosen keys; keep them
    // verbatim instead of translating them as field names.
    if matches!(
        key,
        "series" | "series_colors" | "marker_styles" | "channels"
    ) {
        "series".to_owned()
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
        "trigger_mode",
        "channel",
        "source_channel",
        "voltage",
        "current",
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
        "mode",
        "show_normal_curve",
        "mean",
        "std_dev",
        "show_outliers",
    ];
    ORDER
        .iter()
        .position(|known| *known == key)
        .unwrap_or(ORDER.len())
}

fn empty_text(zh: bool) -> &'static str {
    tr(zh, "(empty)", "（空字串）")
}

fn number_text(value: &Value) -> String {
    match value.as_f64() {
        Some(number) if number.fract() == 0.0 && number.abs() < 1e15 => {
            format!("{}", number as i64)
        }
        _ => value.to_string(),
    }
}

fn scalar_text(key: &str, value: &Value, zh: bool, ctx: &str) -> String {
    match value {
        Value::Bool(true) => tr(zh, "On", "開啟").to_owned(),
        Value::Bool(false) => tr(zh, "Off", "關閉").to_owned(),
        Value::Number(_) => {
            let number = number_text(value);
            if matches!(key, "channel" | "source_channel") {
                return format!("CH{number}");
            }
            let unit = match key {
                "voltage" | "volts" | "ovp_voltage" | "von_voltage" => " V",
                "current" | "current_limit" => " A",
                "baud" => " baud",
                "nplc" => " NPLC",
                "resistance" => " Ω",
                "power" => " W",
                "frequency" => " Hz",
                "volts_per_division" => {
                    if zh {
                        " V/格"
                    } else {
                        " V/div"
                    }
                }
                "seconds_per_division" => {
                    if zh {
                        " s/格"
                    } else {
                        " s/div"
                    }
                }
                "seconds" | "time_s" => " s",
                _ if key.ends_with("_ms") => " ms",
                _ => "",
            };
            format!("{number}{unit}")
        }
        Value::String(text) => {
            if text.is_empty() {
                return empty_text(zh).to_owned();
            }
            if key == "channel" && text == "all" {
                return tr(zh, "All channels", "全部通道").to_owned();
            }
            if key == "path" && ctx == "serial/send-file" {
                let base = text.rsplit(['/', '\\']).next().unwrap_or(text);
                if base != text {
                    return if zh {
                        format!("{base}（{text}）")
                    } else {
                        format!("{base} ({text})")
                    };
                }
            }
            enum_text(key, text, zh).map_or_else(|| text.clone(), ToOwned::to_owned)
        }
        Value::Null if key == "max_iterations" => tr(zh, "Unlimited", "無上限").to_owned(),
        Value::Null => tr(zh, "(no value)", "（無值）").to_owned(),
        _ => String::new(),
    }
}

fn enum_text(key: &str, text: &str, zh: bool) -> Option<&'static str> {
    Some(match (key, text) {
        ("measurement", "voltage-dc") => tr(zh, "DC voltage", "直流電壓"),
        ("measurement", "current-dc") => tr(zh, "DC current", "直流電流"),
        ("range_mode", "auto") => tr(zh, "Auto range", "自動量程"),
        ("range_mode", "manual") => tr(zh, "Manual range", "手動量程"),
        ("auto_zero", "on") => tr(zh, "On", "開啟"),
        ("auto_zero", "off") => tr(zh, "Off", "關閉"),
        ("auto_zero", "once") => tr(zh, "Once", "一次"),
        ("trigger_mode", "software") => tr(zh, "Software trigger", "軟體觸發"),
        ("trigger_mode", "software-custom") => {
            tr(zh, "Software trigger (custom)", "軟體觸發（自訂）")
        }
        ("trigger_mode", "single") => tr(zh, "Single", "單次"),
        ("trigger_mode", "immediate") => tr(zh, "Immediate", "立即"),
        ("trigger_mode", "immediate-custom") => tr(zh, "Immediate (custom)", "立即（自訂）"),
        ("trigger_mode", "external") => tr(zh, "External", "外部"),
        ("trigger_mode", "external-custom") => tr(zh, "External (custom)", "外部（自訂）"),
        ("transport", "serial") => tr(zh, "UART (COM port)", "UART（COM 連接埠）"),
        ("transport", "tcp") => tr(zh, "TCP client", "TCP 用戶端"),
        ("parity", "none") => tr(zh, "None", "無"),
        ("parity", "odd") => tr(zh, "Odd", "奇同位"),
        ("parity", "even") => tr(zh, "Even", "偶同位"),
        ("flow_control", "none") => tr(zh, "None", "無"),
        ("flow_control", "software") => tr(zh, "Software", "軟體"),
        ("flow_control", "hardware") => tr(zh, "Hardware", "硬體"),
        ("type", "line") => tr(zh, "Line chart", "折線圖"),
        ("type", "scatter") => tr(zh, "Scatter chart", "散佈圖"),
        ("type", "column") => tr(zh, "Column chart", "直條圖"),
        ("type", "bar") => tr(zh, "Bar chart", "橫條圖"),
        ("type", "area") => tr(zh, "Area chart", "面積圖"),
        ("type", "combo") => tr(zh, "Combo chart", "組合圖"),
        ("type", "histogram") => tr(zh, "Histogram", "直方圖"),
        ("type", "boxplot") => tr(zh, "Box & whisker", "盒鬚圖"),
        ("legend_position", "top") => tr(zh, "Top", "上方"),
        ("legend_position", "bottom") => tr(zh, "Bottom", "下方"),
        ("legend_position", "left") => tr(zh, "Left", "左側"),
        ("legend_position", "right") => tr(zh, "Right", "右側"),
        ("image_background", "light") => tr(zh, "Light", "淺色"),
        ("image_background", "dark") => tr(zh, "Dark", "深色"),
        ("image_background", "transparent") => tr(zh, "Transparent", "透明"),
        ("display", "markers") => tr(zh, "Markers", "標記"),
        ("display", "lines") => tr(zh, "Lines", "線條"),
        ("display", "lines+markers") => tr(zh, "Lines and markers", "線條與標記"),
        ("slope", "positive" | "rising") => tr(zh, "Positive", "正向"),
        ("slope", "negative" | "falling") => tr(zh, "Negative", "負向"),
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
        ("x_axis", "elapsed") => tr(zh, "Elapsed time", "經過時間"),
        ("field", "value") => tr(zh, "Measurement value", "量測值"),
        ("on" | "enabled" | "capture", "true") => tr(zh, "On", "開啟"),
        _ => return None,
    })
}

fn label(key: &str, zh: bool, ctx: &str) -> String {
    if ctx == "series" {
        return key.to_owned();
    }
    let known = match (ctx, key) {
        ("powers/set-output", "current") => Some(tr(zh, "Current limit", "電流上限")),
        ("powers/set-output", "voltage") => Some(tr(zh, "Voltage setpoint", "電壓設定值")),
        ("serial/send-file", "path") => Some(tr(zh, "File", "檔案")),
        _ => None,
    };
    if let Some(label) = known {
        return label.to_owned();
    }
    let label = match key {
        "name" => tr(zh, "Name", "名稱"),
        "title" => tr(zh, "Title", "標題"),
        "page" => tr(zh, "Page", "頁面"),
        "outputs" => tr(zh, "Output fields", "輸出欄位"),
        "type" => tr(zh, "Type", "類型"),
        "kind" => tr(zh, "Kind", "種類"),
        "transport" => tr(zh, "Transport", "傳輸方式"),
        "baud" => tr(zh, "Baud rate", "鮑率"),
        "data_bits" => tr(zh, "Data bits", "資料位元"),
        "parity" => tr(zh, "Parity", "同位檢查"),
        "stop_bits" => tr(zh, "Stop bits", "停止位元"),
        "flow_control" => tr(zh, "Flow control", "流量控制"),
        "host" => tr(zh, "Host", "主機"),
        "port" => tr(zh, "Port", "連接埠"),
        "measurement" => tr(zh, "Measurement", "量測"),
        "range_mode" => tr(zh, "Range mode", "量程模式"),
        "manual_range" => tr(zh, "Manual range", "手動量程"),
        "nplc" => "NPLC",
        "auto_zero" => tr(zh, "Auto zero", "自動歸零"),
        "trigger_mode" => tr(zh, "Trigger mode", "觸發模式"),
        "sample_count" => tr(zh, "Sample count", "樣本數"),
        "channel" => tr(zh, "Channel", "通道"),
        "source_channel" => tr(zh, "Source channel", "來源通道"),
        "voltage" => tr(zh, "Voltage", "電壓"),
        "current" => tr(zh, "Current", "電流"),
        "resistance" => tr(zh, "Resistance", "電阻"),
        "power" => tr(zh, "Power", "功率"),
        "frequency" => tr(zh, "Frequency", "頻率"),
        "path" => tr(zh, "Path", "路徑"),
        "variable" => tr(zh, "Variable", "變數"),
        "value" => tr(zh, "Value", "值"),
        "left" => tr(zh, "Left value", "左側值"),
        "right" => tr(zh, "Right value", "右側值"),
        "operator" => tr(zh, "Operator", "運算子"),
        "start" => tr(zh, "Start", "起始值"),
        "stop" => tr(zh, "Stop", "終止值"),
        "step" => tr(zh, "Step", "步進"),
        "duration_ms" => tr(zh, "Duration", "等待時間"),
        "timeout_ms" => tr(zh, "Timeout", "逾時"),
        "max_iterations" => tr(zh, "Iteration limit", "次數上限"),
        "target" => tr(zh, "Target", "目標"),
        "background_id" => tr(zh, "Background", "背景"),
        "tool_instance_id" => tr(zh, "Tool", "工具"),
        "action" => tr(zh, "Action", "動作"),
        "operation" => tr(zh, "Operation", "操作"),
        "arguments" => tr(zh, "Arguments", "參數"),
        "bindings" => tr(zh, "Data sources", "資料來源"),
        "fields" => tr(zh, "Fields", "欄位"),
        "message" => tr(zh, "Message", "訊息"),
        "capture" => tr(zh, "Capture", "擷取"),
        "range" => tr(zh, "Range", "範圍"),
        "selection" => tr(zh, "Selection", "選取範圍"),
        "count" => tr(zh, "Count", "筆數"),
        "read_mode" => tr(zh, "Read mode", "讀取方式"),
        "command" => tr(zh, "Command", "命令"),
        "wait_for_completion" => tr(zh, "Wait for completion", "等待完成"),
        "source_step" => tr(zh, "Source step", "來源步驟"),
        "step_id" => tr(zh, "Source step", "來源步驟"),
        "pointer" => tr(zh, "Result field", "結果欄位"),
        "input" => tr(zh, "Input", "輸入"),
        "tx_format" => tr(zh, "Transmit format", "傳送格式"),
        "tx_value" => tr(zh, "Transmit data", "傳送資料"),
        "delimiter_format" => tr(zh, "Delimiter format", "分隔符格式"),
        "delimiter_value" => tr(zh, "Delimiter", "分隔符"),
        "max_bytes" => tr(zh, "Maximum bytes", "最大位元組數"),
        "fail_on_read_timeout" => tr(zh, "Fail on read timeout", "讀取逾時時失敗"),
        "enable_rx_text" => tr(zh, "Receive as text", "以文字接收"),
        "on" => tr(zh, "On/off", "開關"),
        "volts_per_division" => tr(zh, "Vertical scale", "垂直刻度"),
        "volts" => tr(zh, "Offset", "偏移量"),
        "seconds_per_division" => tr(zh, "Horizontal scale", "水平刻度"),
        "seconds" => tr(zh, "Position", "位置"),
        "level" => tr(zh, "Level", "準位"),
        "slope" => tr(zh, "Slope", "斜率"),
        "item" => tr(zh, "Measurement item", "量測項目"),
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
        "coupling" => tr(zh, "Input coupling", "輸入耦合"),
        "probe_ratio" => tr(zh, "Probe ratio", "探棒倍率"),
        "bandwidth_limit" => tr(zh, "Bandwidth limit", "頻寬限制"),
        "invert" => tr(zh, "Invert waveform", "波形反相"),
        "units" => tr(zh, "Units", "單位"),
        "scatter_x_output" => tr(zh, "Scatter X output", "散佈圖 X 軸輸出"),
        "scatter" => tr(zh, "Scatter settings", "散佈圖設定"),
        "line" => tr(zh, "Line settings", "折線設定"),
        "series" => tr(zh, "Series", "資料系列"),
        "marker_styles" => tr(zh, "Marker styles", "標記樣式"),
        "series_colors" => tr(zh, "Series colors", "資料系列顏色"),
        "show_legend" => tr(zh, "Show legend", "顯示圖例"),
        "legend_position" => tr(zh, "Legend position", "圖例位置"),
        "image_background" => tr(zh, "Image background", "圖片背景"),
        "show_all_raw_data" => tr(zh, "Show all raw data", "顯示全部原始資料"),
        "zoom" => tr(zh, "Zoom", "縮放"),
        "enabled" => tr(zh, "Enabled", "啟用"),
        "show_slider" => tr(zh, "Show slider", "顯示滑桿"),
        "x_axis" => tr(zh, "X axis", "X 軸"),
        "y_axis" => tr(zh, "Y axis", "Y 軸"),
        "combo" => tr(zh, "Combo settings", "組合圖設定"),
        "right_axis" => tr(zh, "Right axis", "右側座標軸"),
        "histogram" => tr(zh, "Histogram settings", "直方圖設定"),
        "box_plot" => tr(zh, "Box plot settings", "盒鬚圖設定"),
        "min" => tr(zh, "Minimum", "最小值"),
        "max" => tr(zh, "Maximum", "最大值"),
        "interval" => tr(zh, "Interval", "間隔"),
        "show_labels" => tr(zh, "Show labels", "顯示標籤"),
        "show_ticks" => tr(zh, "Show ticks", "顯示刻度"),
        "show_major_grid" => tr(zh, "Show major grid", "顯示主要格線"),
        "display" => tr(zh, "Display", "顯示方式"),
        "marker_size" => tr(zh, "Marker size", "標記大小"),
        "line_width" => tr(zh, "Line width", "線寬"),
        "show_normal_curve" => tr(zh, "Show normal curve", "顯示常態曲線"),
        "mean" => tr(zh, "Mean", "平均值"),
        "std_dev" => tr(zh, "Standard deviation", "標準差"),
        "show_outliers" => tr(zh, "Show outliers", "顯示離群值"),
        "field" => tr(zh, "Field", "欄位"),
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
        ("electronicload", "set-load") => tr(zh, "Set Load", "設定負載"),
        ("electronicload", "input-on") => tr(zh, "Load Input ON", "開啟負載輸入（ON）"),
        ("electronicload", "input-off") => tr(zh, "Load Input OFF", "關閉負載輸入（OFF）"),
        ("electronicload", "measure") => tr(zh, "Electronic Load Measure", "電子負載量測"),
        ("electronicload", "input-state") => tr(zh, "Load Input State", "負載輸入狀態"),
        ("electronicload", "readback") => tr(zh, "Load Settings Readback", "負載設定回讀"),
        ("electronicload", "protection-status") => tr(zh, "Load Protection Status", "負載保護狀態"),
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
        "get-buffer-data" => tr(zh, "Get Buffer Data", "取得 Buffer 資料"),
        "get-buffer-status" => tr(zh, "Get Buffer Status", "取得 Buffer 狀態"),
        _ => return None,
    })
}

fn command_label(command: &str, zh: bool) -> String {
    match command {
        "software-trigger" => tr(zh, "Software trigger", "軟體觸發").to_owned(),
        "serial-send" => tr(zh, "Serial Send", "Serial 傳送").to_owned(),
        "serial-send-file" => tr(zh, "Serial Send File", "Serial 傳送檔案").to_owned(),
        other => other.to_owned(),
    }
}

fn process_operation_name(kind: &str, zh: bool) -> Option<&'static str> {
    Some(match kind {
        "length" => tr(zh, "Length", "長度"),
        "substring" => tr(zh, "Substring", "截取"),
        "concat" => tr(zh, "Concat", "串接"),
        "contains" => tr(zh, "Contains", "包含"),
        "index-of" => tr(zh, "Index Of", "搜尋索引"),
        "replace" => tr(zh, "Replace", "取代"),
        "trim" => tr(zh, "Trim", "移除前後空白"),
        "to-upper-case" => tr(zh, "To Upper Case", "轉大寫"),
        "to-lower-case" => tr(zh, "To Lower Case", "轉小寫"),
        "to-number" => tr(zh, "To Number", "轉數值"),
        "byte-length" => tr(zh, "Byte Length", "Byte 長度"),
        "get-byte" => tr(zh, "Get Byte", "取得 Byte"),
        "get-bytes" => tr(zh, "Get Bytes", "截取 Bytes"),
        "hex-to-number" => tr(zh, "Hex to Number", "Hex 轉數值"),
        "number-to-hex" => tr(zh, "Number to Hex", "數值轉 Hex"),
        "hex-to-text" => tr(zh, "Hex to Text", "Hex 轉文字"),
        "text-to-hex" => tr(zh, "Text to Hex", "文字轉 Hex"),
        "get-item" => tr(zh, "Get Item", "取得元素"),
        _ => return None,
    })
}

fn process_operation_label(step: &Value, zh: bool) -> String {
    let operation = &step["operation"];
    let kind = operation
        .as_str()
        .or(operation["kind"].as_str())
        .unwrap_or_default();
    let name = process_operation_name(kind, zh).map_or_else(|| kind.to_owned(), ToOwned::to_owned);
    if operation.is_object() {
        let rest = except(operation, &["kind"]);
        if meaningful(&rest) {
            // Byte order / number format stay identifiable next to the name.
            let details = entries(&rest)
                .into_iter()
                .map(|(key, value)| {
                    let text = scalar_text(key, value, zh, "");
                    let text = match text.as_str() {
                        "msb-first" => tr(zh, "MSB first", "MSB First").to_owned(),
                        "lsb-first" => tr(zh, "LSB first", "LSB First").to_owned(),
                        "signed" => tr(zh, "Signed", "有號").to_owned(),
                        "unsigned" => tr(zh, "Unsigned", "無號").to_owned(),
                        _ => text,
                    };
                    if zh {
                        format!("{}：{text}", label(key, zh, ""))
                    } else {
                        format!("{}: {text}", label(key, zh, ""))
                    }
                })
                .collect::<Vec<_>>()
                .join(if zh { "、" } else { ", " });
            return format!("{name}{}", paren(zh, &details));
        }
    }
    name
}

fn operator_symbol(operator: &str) -> &str {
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
        "round" => "Round",
        "floor" => "Floor",
        "ceil" => "Ceil",
        "trunc" => "Trunc",
        other => other,
    }
}

fn pointer_label(pointer: &str, source_step: &Value, zh: bool) -> String {
    if pointer.is_empty() {
        return tr(zh, "result", "結果").to_owned();
    }
    let segments: Vec<String> = pointer
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(|segment| segment.replace("~1", "/").replace("~0", "~"))
        .collect();
    if segments.len() == 1 {
        let segment = segments[0].as_str();
        let known = match segment {
            "value" => {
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
            "voltage" | "voltage_v" => Some(tr(zh, "voltage", "電壓")),
            "current" | "current_a" => Some(tr(zh, "current", "電流")),
            "power_w" => Some(tr(zh, "power", "功率")),
            "channel" => Some(tr(zh, "channel", "通道")),
            "valid" => Some(tr(zh, "valid flag", "是否有效")),
            "item" => Some(tr(zh, "measurement item", "量測項目")),
            "count" => Some(tr(zh, "count", "筆數")),
            "data" => Some(tr(zh, "data", "資料")),
            "result" => Some(tr(zh, "result", "結果")),
            _ => None,
        };
        if let Some(label) = known {
            return label.to_owned();
        }
        return label(segment, zh, "");
    }
    // Nested result fields stay identifiable segment by segment.
    let labels: Vec<String> = segments
        .iter()
        .map(|segment| match segment.as_str() {
            "data" => tr(zh, "data", "資料").to_owned(),
            "measurements" => tr(zh, "measurements", "量測").to_owned(),
            "values" => tr(zh, "values", "值").to_owned(),
            "value" => tr(zh, "value", "值").to_owned(),
            "voltage" => tr(zh, "voltage", "電壓").to_owned(),
            "current" => tr(zh, "current", "電流").to_owned(),
            "channel" => tr(zh, "channel", "通道").to_owned(),
            "request" => tr(zh, "request", "請求").to_owned(),
            "arguments" => tr(zh, "arguments", "參數").to_owned(),
            "status" => tr(zh, "status", "狀態").to_owned(),
            other => label(other, zh, ""),
        })
        .collect();
    labels.join(if zh { "的" } else { " / " })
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

fn step_bindings(step: &Value) -> Value {
    if !step["bindings"].is_null() {
        return step["bindings"].clone();
    }
    let operation = &step["operation"];
    match step["type"].as_str() {
        Some("output" | "set-variable") => step["value"].clone(),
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

fn open(out: &mut impl Write, title: &str) -> io::Result<()> {
    write!(out, "<section class=\"reference\"><strong>{title}</strong>")
}

fn note(out: &mut impl Write, note: &str) -> io::Result<()> {
    if !note.is_empty() {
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
    for (branch, suffix) in branches(step) {
        let children = items(&step[branch]);
        if children.is_empty() {
            continue;
        }
        match *branch {
            "then_steps" => write!(out, "<p>{}</p>", tr(zh, "Then", "成立時"))?,
            "else_steps" => write!(out, "<p>{}</p>", tr(zh, "Else", "不成立時"))?,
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

/// Effective chart settings for the chart's type, plus any unknown custom
/// settings. Inactive groups and meaningless values are omitted; custom
/// values inside effective groups are kept.
fn chart_settings(chart: &Value) -> Value {
    let kind = chart["type"].as_str().unwrap_or_default();
    let prune_axis = |axis: &Value, default_title: &str| {
        Value::Object(
            axis.as_object()
                .into_iter()
                .flatten()
                .filter(|(key, value)| {
                    meaningful(value)
                        && !(key.as_str() == "title" && value.as_str() == Some(default_title))
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    };
    let x_default_title = match chart["source"]["x_axis"].as_str() {
        Some("elapsed") => "Elapsed Time (s)",
        Some("timestamp") => "Timestamp",
        Some(_) => "Sample Index",
        None => "Iteration",
    };
    let mut settings = serde_json::Map::new();
    for (key, value) in chart.as_object().into_iter().flatten() {
        let include = match key.as_str() {
            "id" | "title" | "source" | "page" | "outputs" => false,
            "type" => true,
            "scatter_x_output" | "scatter" => {
                matches!(kind, "scatter" | "combo")
            }
            "line" => matches!(kind, "line" | "area" | "combo"),
            "combo" => kind == "combo",
            "histogram" => kind == "histogram",
            "box_plot" => kind == "boxplot",
            "show_legend" => !matches!(kind, "histogram" | "boxplot"),
            "legend_position" => chart["show_legend"] == true,
            "show_all_raw_data" => !matches!(kind, "histogram" | "boxplot"),
            "zoom" => !matches!(kind, "histogram" | "boxplot"),
            _ => true,
        };
        if !include || !meaningful(value) {
            continue;
        }
        let value = match key.as_str() {
            "x_axis" => prune_axis(value, x_default_title),
            "y_axis" => prune_axis(value, ""),
            "combo" => {
                let mut combo = value.clone();
                if let Some(axis) = combo.get("right_axis").cloned() {
                    combo["right_axis"] = prune_axis(&axis, "");
                }
                combo
            }
            "zoom" if value["enabled"] != true => {
                json!({ "enabled": false })
            }
            _ => value.clone(),
        };
        if meaningful(&value) {
            settings.insert(key.clone(), value);
        }
    }
    Value::Object(settings)
}

impl<W: Write> Renderer<'_, W> {
    pub(super) fn step(&mut self, p: &StepReference) -> Result<()> {
        let zh = self.zh;
        open(&mut self.out, tr(zh, "Step reference", "步驟引用"))?;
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
                        let name = self.references.step_label(step, zh);
                        let duplicated = self
                            .references
                            .steps
                            .values()
                            .filter(|other| self.references.step_label(other.value, zh) == name)
                            .count()
                            > 1;
                        let name = if duplicated {
                            let suffix = if zh {
                                format!("第 {} 步", entry.position)
                            } else {
                                format!("step {}", entry.position)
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
                        let mut text =
                            type_label(kind, zh).map_or_else(|| kind.to_owned(), ToOwned::to_owned);
                        if kind == "tool-action" {
                            let action = self.references.step_label(step, zh);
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
                                step["arguments"].clone(),
                                format!("{tool}/{}", step["action"].as_str().unwrap_or_default()),
                            )
                        } else {
                            (
                                except(
                                    step,
                                    &[
                                        "id",
                                        "type",
                                        "steps",
                                        "then_steps",
                                        "else_steps",
                                        "bindings",
                                    ],
                                ),
                                step["type"].as_str().unwrap_or_default().to_owned(),
                            )
                        };
                        let html = self.references.value_html(&value, zh, "arguments", &ctx);
                        (!html.is_empty()).then(|| (tr(zh, "Arguments", "參數").to_owned(), html))
                    }
                    StepField::Bindings => {
                        let derived = matches!(
                            step["type"].as_str(),
                            Some(
                                "output"
                                    | "set-variable"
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
                            } else {
                                step["type"].as_str().unwrap_or_default().to_owned()
                            };
                            let html = self.references.value_html(&value, zh, "bindings", &ctx);
                            (!html.is_empty())
                                .then(|| (tr(zh, "Data sources", "資料來源").to_owned(), html))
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
        note(&mut self.out, &p.note)?;
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn overview(&mut self, p: &WorkflowOverview) -> Result<()> {
        let zh = self.zh;
        open(&mut self.out, tr(zh, "Workflow overview", "流程概覽"))?;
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
        note(&mut self.out, &p.note)?;
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn tool(&mut self, p: &ToolReference) -> Result<()> {
        let zh = self.zh;
        open(&mut self.out, tr(zh, "Tool reference", "工具引用"))?;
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
                        // Serial TCP timeouts likewise omit their
                        // effective defaults from the canonical wire.
                        if tool["tool"] == "serial"
                            && setup["transport"] == "tcp"
                            && setup.is_object()
                        {
                            if setup.get("connect_timeout_ms").is_none() {
                                setup["connect_timeout_ms"] = json!(3000);
                            }
                            if setup.get("io_timeout_ms").is_none() {
                                setup["io_timeout_ms"] = json!(1000);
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
        note(&mut self.out, &p.note)?;
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn chart(&mut self, p: &ChartReference) -> Result<()> {
        let zh = self.zh;
        open(&mut self.out, tr(zh, "Chart reference", "圖表引用"))?;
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
                        let title = chart["title"]
                            .as_str()
                            .filter(|title| !title.is_empty())
                            .map_or_else(
                                || tr(zh, "Untitled chart", "未命名圖表").to_owned(),
                                ToOwned::to_owned,
                            );
                        let duplicated = charts
                            .iter()
                            .filter(|other| {
                                other["title"].as_str().filter(|t| !t.is_empty())
                                    == chart["title"].as_str().filter(|t| !t.is_empty())
                                    && chart["title"].as_str().is_some_and(|t| !t.is_empty())
                            })
                            .count()
                            > 1;
                        let title = if duplicated {
                            let qualifier = chart["page"]
                                .as_str()
                                .filter(|page| !page.is_empty())
                                .unwrap_or(&p.chart_id);
                            format!("{title}{}", paren(zh, qualifier))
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
                        let value = chart_settings(chart);
                        let html = self.references.value_html(&value, zh, "settings", "chart");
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
        if p.expected_text.is_some() || p.expected_image.is_some() {
            let label = tr(zh, "Expected result", "預期結果");
            write!(self.out, "<div><strong>{label}</strong>")?;
            if let Some(text) = &p.expected_text {
                write!(self.out, "<p>{}</p>", escape(text))?;
            }
            if let Some(key) = &p.expected_image {
                self.image(key, label, "")?;
            }
            write!(self.out, "</div>")?;
        }
        note(&mut self.out, &p.note)?;
        write!(self.out, "</section>")?;
        Ok(())
    }
}
