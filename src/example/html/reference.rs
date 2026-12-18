use std::{
    collections::BTreeMap,
    io::{self, Write},
};

use serde_json::{Value, json};

use super::{Renderer, escape};
use crate::example::{Result, model::*};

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

impl<'a> References<'a> {
    pub(super) fn new(wire: &'a Value, identities: &'a [Identity]) -> Self {
        let mut steps = BTreeMap::new();
        index(items(&wire["workflow"]["steps"]), "", &mut steps);
        Self {
            wire,
            steps,
            identities: identities.iter().map(|i| (i.id.as_str(), i)).collect(),
        }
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
}

fn open(out: &mut impl Write, title: &str, note: &str) -> io::Result<()> {
    write!(out, "<section class=\"reference\"><strong>{title}</strong>")?;
    if !note.is_empty() {
        write!(out, "<p>{}</p>", escape(note))?;
    }
    Ok(())
}

fn unavailable(out: &mut impl Write, label: &str, id: &str) -> io::Result<()> {
    write!(out, "<p class=\"muted\">{label} · {}</p>", escape(id))
}

fn field(out: &mut impl Write, label: &str, value: &Value) -> io::Result<()> {
    if !value.is_null() {
        let text = value.as_str().map_or_else(
            || serde_json::to_string_pretty(value).unwrap_or_default(),
            ToOwned::to_owned,
        );
        write!(out, "<dt>{label}</dt><dd><pre>{}</pre></dd>", escape(&text))?;
    }
    Ok(())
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
        Some("if" | "while" | "assert") => json!({ "left": step["left"], "right": step["right"] }),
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

fn step_name(step: &Value) -> &str {
    step["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or(step["action"].as_str())
        .or(step["type"].as_str())
        .unwrap_or_default()
}

fn tree(out: &mut impl Write, step: &Value, position: &str, zh: bool) -> io::Result<()> {
    let id = step["id"].as_str().unwrap_or_default();
    write!(
        out,
        "<li><strong>{} · {}</strong> <code>{}</code>",
        escape(position),
        escape(step_name(step)),
        escape(id)
    )?;
    for (branch, suffix) in branches(step) {
        let children = items(&step[branch]);
        if children.is_empty() {
            continue;
        }
        match *branch {
            "then_steps" => write!(out, " <span>{}</span>", if zh { "成立" } else { "Then" })?,
            "else_steps" => write!(out, " <span>{}</span>", if zh { "不成立" } else { "Else" })?,
            _ => {}
        }
        write!(out, "<ul>")?;
        for (i, child) in children.iter().enumerate() {
            tree(out, child, &format!("{position}{suffix}{}", i + 1), zh)?;
        }
        write!(out, "</ul>")?;
    }
    write!(out, "</li>")
}

impl<W: Write> Renderer<'_, W> {
    pub(super) fn step(&mut self, p: &StepReference) -> Result<()> {
        let title = self.text("Step reference", "步驟參照");
        let missing = self.text("Unavailable", "無法使用");
        open(&mut self.out, title, &p.note)?;
        if let Some(entry) = self.references.step(&p.identity) {
            let step = entry.value;
            write!(self.out, "<dl>")?;
            for selected in [
                StepField::Name,
                StepField::Position,
                StepField::Type,
                StepField::Target,
                StepField::Arguments,
                StepField::Bindings,
            ] {
                if !p.fields.contains(&selected) {
                    continue;
                }
                let (key, value) = match selected {
                    StepField::Name => (
                        self.text("Name", "名稱"),
                        json!(format!(
                            "{} ({})",
                            step_name(step),
                            step["id"].as_str().unwrap_or_default()
                        )),
                    ),
                    StepField::Position => (self.text("Position", "位置"), json!(entry.position)),
                    StepField::Type => (self.text("Type", "類型"), step["type"].clone()),
                    StepField::Target => (
                        self.text("Target", "目標"),
                        step.get("target")
                            .or(step.get("background_id"))
                            .cloned()
                            .unwrap_or_default(),
                    ),
                    StepField::Arguments => (
                        self.text("Arguments", "參數"),
                        if step["type"] == "tool-action" {
                            step["arguments"].clone()
                        } else {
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
                            )
                        },
                    ),
                    StepField::Bindings => (self.text("Bindings", "繫結"), step_bindings(step)),
                };
                field(&mut self.out, key, &value)?;
            }
            write!(self.out, "</dl>")?;
        } else {
            unavailable(&mut self.out, missing, self.references.former(&p.identity))?;
        }
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn overview(&mut self, p: &WorkflowOverview) -> Result<()> {
        let title = self.text("Workflow overview", "工作流程概要");
        let missing = self.text("Unavailable", "無法使用");
        open(&mut self.out, title, &p.note)?;
        write!(self.out, "<ul>")?;
        if p.roots.is_empty() {
            for (i, step) in items(&self.references.wire["workflow"]["steps"])
                .iter()
                .enumerate()
            {
                tree(&mut self.out, step, &(i + 1).to_string(), self.zh)?;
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
                    tree(&mut self.out, step.value, &step.position, self.zh)?;
                } else {
                    write!(self.out, "<li>")?;
                    unavailable(&mut self.out, missing, self.references.former(id))?;
                    write!(self.out, "</li>")?;
                }
            }
        }
        write!(self.out, "</ul></section>")?;
        Ok(())
    }

    pub(super) fn tool(&mut self, p: &ToolReference) -> Result<()> {
        let title = self.text("Tool reference", "工具參照");
        let missing = self.text("Unavailable", "無法使用");
        open(&mut self.out, title, &p.note)?;
        let tool = self
            .references
            .target(&p.identity, IdentityKind::Tool)
            .and_then(|id| {
                items(&self.references.wire["tool_instances"])
                    .iter()
                    .find(|tool| tool["id"] == id)
                    .map(|tool| (id, tool))
            });
        if let Some((id, tool)) = tool {
            write!(self.out, "<dl>")?;
            for (selected, key, value) in [
                (
                    ToolField::Name,
                    self.text("Name", "名稱"),
                    tool["display_name"]
                        .as_str()
                        .filter(|name| !name.is_empty())
                        .map_or_else(|| json!(id), |name| json!(format!("{name} ({id})"))),
                ),
                (ToolField::Tool, "Tool", tool["tool"].clone()),
                (ToolField::Setup, "Setup", tool["setup"].clone()),
            ] {
                if p.fields.contains(&selected) {
                    field(&mut self.out, key, &value)?;
                }
            }
            write!(self.out, "</dl>")?;
        } else {
            unavailable(&mut self.out, missing, self.references.former(&p.identity))?;
        }
        write!(self.out, "</section>")?;
        Ok(())
    }

    pub(super) fn chart(&mut self, p: &ChartReference) -> Result<()> {
        let title = self.text("Chart reference", "圖表參照");
        let missing = self.text("Unavailable", "無法使用");
        open(&mut self.out, title, &p.note)?;
        if let Some(chart) = items(&self.references.wire["output_views"]["charts"])
            .iter()
            .find(|chart| chart["id"] == p.chart_id)
        {
            write!(self.out, "<dl>")?;
            for (selected, key, value) in [
                (
                    ChartField::Title,
                    self.text("Title", "標題"),
                    json!(
                        chart["title"]
                            .as_str()
                            .filter(|title| !title.is_empty())
                            .unwrap_or(&p.chart_id)
                    ),
                ),
                (
                    ChartField::Source,
                    self.text("Source", "來源"),
                    if chart["source"].is_null() {
                        json!({"page":chart["page"], "outputs":chart["outputs"]})
                    } else {
                        chart["source"].clone()
                    },
                ),
                (
                    ChartField::Settings,
                    self.text("Settings", "設定"),
                    except(chart, &["id", "title", "source", "page", "outputs"]),
                ),
            ] {
                if p.fields.contains(&selected) {
                    field(&mut self.out, key, &value)?;
                }
            }
            write!(self.out, "</dl>")?;
        } else {
            unavailable(&mut self.out, missing, &p.chart_id)?;
        }
        if p.expected_text.is_some() || p.expected_image.is_some() {
            let label = self.text("Expected result", "預期結果");
            write!(self.out, "<div><strong>{label}</strong>")?;
            if let Some(text) = &p.expected_text {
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
