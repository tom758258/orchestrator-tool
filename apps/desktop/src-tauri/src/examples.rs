//! Only the main window commits a revision. The editor owns its pending
//! transaction and the viewer can read only applied files.
use super::{ActiveRun, WorkflowControl, example_library::Source};
use orchestrator_tool::example::{
    Example, Mode, Workspace, WorkspaceResources,
    editing::{Clipboard, Draft, Editor, FileRef},
    model::Identity,
    template_resource_sources, workspace_resources,
};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::path::Path;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

const EDITOR: &str = "example-editor";
const VIEWER: &str = "example-viewer";
static WINDOWS: Mutex<()> = Mutex::new(());
static VIEWER_EPOCH: AtomicU64 = AtomicU64::new(0);
type ExecutionReferences = BTreeMap<u64, Vec<String>>;

pub(super) fn allowed(label: &str, command: &str) -> bool {
    match label {
        "main" => !matches!(command, "example_clipboard_marker" | "example_picker_focus"),
        EDITOR | VIEWER => {
            matches!(
                command,
                "example_close"
                    | "example_snapshot"
                    | "example_image"
                    | "example_attachment"
                    | "example_locate"
            ) || label == EDITOR
                && matches!(
                    command,
                    "example_running"
                        | "example_clipboard"
                        | "example_clipboard_image"
                        | "example_clipboard_marker"
                        | "example_picker_focus"
                        | "example_import"
                        | "example_retain"
                        | "example_submit"
                )
        }
        _ => false,
    }
}

fn err(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Version {
    session: u64,
    revision: u64,
}

#[derive(Clone, Debug, Serialize)]
struct ChangeReceipt {
    request: String,
    action: &'static str,
    before: Version,
    after: Version,
}

#[derive(Default)]
pub(super) struct Sessions(Mutex<Session>);
impl Sessions {
    pub(super) fn begin_run(
        &self,
        run: &ActiveRun,
        version: Option<Version>,
    ) -> Result<(Arc<WorkflowControl>, Option<Workspace>), String> {
        // Match the lock order of Example publication. Check and pin the
        // exact applied workspace before releasing the session lock.
        let session = self.0.lock().map_err(err)?;
        let lease = match (session.editor.as_ref(), version) {
            (Some(editor), Some(version)) => {
                session.check(version)?;
                Some(editor.current().lease())
            }
            (None, None) => None,
            _ => return Err("Example changed. Reload the current revision.".into()),
        };
        Ok((run.register()?, lease))
    }
}
#[derive(Default)]
struct Session {
    version: Version,
    reading_id: Option<String>,
    editor: Option<Editor>,
    replacement_template: Option<String>,
    clipboard: Option<(String, Clipboard)>,
    saved: bool,
    pending_execution_references: Option<ExecutionReferences>,
    reference_sequence: u64,
    reference_view: Option<serde_json::Value>,
    last_change: Option<ChangeReceipt>,
}
#[derive(Serialize)]
pub(super) struct Snapshot {
    version: Version,
    reading_id: Option<String>,
    draft: Option<Draft>,
    template: Option<String>,
    saved: bool,
    warnings: Vec<String>,
    execution_references: ExecutionReferences,
    pending_execution_references: Option<ExecutionReferences>,
    reference_sequence: u64,
    reference_view: Option<serde_json::Value>,
    last_change: Option<ChangeReceipt>,
}
impl Session {
    fn editor_closed(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.retain(&[], u64::MAX);
        }
        self.clipboard = None;
    }

    fn clipboard_files(
        &mut self,
        request: String,
        tokens: Option<Vec<u64>>,
    ) -> Result<BTreeMap<u64, FileRef>, String> {
        if request.is_empty() || request.len() > 128 {
            return Err("Invalid clipboard request".into());
        }
        if let Some(tokens) = tokens {
            let files = self.editor()?.copy_files(&tokens).map_err(err)?;
            self.clipboard = Some((request, files));
            return Ok(Default::default());
        }
        let (owner, files) = self.clipboard.as_ref().ok_or("Copy the component again")?;
        if owner != &request {
            return Err("Copy the component again".into());
        }
        self.editor
            .as_mut()
            .ok_or("No Example")?
            .paste_files(files)
            .map_err(err)
    }

    fn check(&self, v: Version) -> Result<(), String> {
        if v != self.version {
            return Err("Example changed. Reload the current revision.".into());
        }
        Ok(())
    }
    fn editor(&self) -> Result<&Editor, String> {
        self.editor.as_ref().ok_or("No Example".into())
    }
    fn snapshot(&self, main: bool) -> Result<Snapshot, String> {
        let current = self.editor.as_ref().map(Editor::current);
        Ok(Snapshot {
            version: self.version,
            reading_id: self.reading_id.clone(),
            draft: self
                .editor
                .as_ref()
                .map(Editor::draft)
                .transpose()
                .map_err(err)?,
            template: if main {
                current
                    .map(|c| c.template().to_json_string())
                    .transpose()
                    .map_err(err)?
                    .or_else(|| self.replacement_template.clone())
            } else {
                None
            },
            saved: self.saved,
            execution_references: self
                .editor
                .as_ref()
                .map(|editor| {
                    let template = editor.current().template().to_json_string().map_err(err)?;
                    editor.execution_references(&template).map_err(err)
                })
                .transpose()?
                .unwrap_or_default(),
            pending_execution_references: self.pending_execution_references.clone(),
            reference_sequence: self.reference_sequence,
            reference_view: self.reference_view.clone().or_else(|| {
                current.and_then(|example| {
                    let template: serde_json::Value =
                        serde_json::from_str(&example.template().to_json_string().ok()?).ok()?;
                    Some(serde_json::json!({
                        "template": template,
                        "identities": example.document.identities,
                    }))
                })
            }),
            last_change: if main { self.last_change.clone() } else { None },
            warnings: current
                .map(|c| c.report.diagnostics.iter().map(err).collect())
                .unwrap_or_default(),
        })
    }
    fn file(
        &self,
        v: Version,
        token: u64,
        label: &str,
        key: Option<&str>,
    ) -> Result<&Editor, String> {
        self.check(v)?;
        let editor = self.editor()?;
        if label != EDITOR
            && !editor
                .draft()
                .map_err(err)?
                .files
                .iter()
                .any(|(name, f)| f.token == token && key.is_none_or(|key| name.as_str() == key))
        {
            return Err("File not in the current Example".into());
        }
        Ok(editor)
    }
}

#[tauri::command]
pub(super) async fn example_snapshot(
    window: WebviewWindow,
    state: State<'_, Sessions>,
) -> Result<Snapshot, String> {
    state
        .0
        .lock()
        .map_err(err)?
        .snapshot(window.label() == "main")
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
pub(super) enum Change {
    Open {
        path: PathBuf,
    },
    #[serde(rename = "open-library")]
    OpenLibrary {
        source: Source,
    },
    #[serde(rename = "load-template")]
    LoadTemplate {
        source: Source,
        destination: Option<PathBuf>,
    },
    #[serde(rename = "export-html")]
    ExportHtml {
        path: PathBuf,
        overwrite: bool,
        template: String,
        approved: Vec<String>,
        identities: Vec<Identity>,
    },
    Create {
        id: String,
        title: String,
        template: String,
        approved: Vec<String>,
    },
    Apply {
        template: String,
        draft: Box<Draft>,
        identities: Vec<Identity>,
        approved: Vec<String>,
    },
    Save {
        path: PathBuf,
        overwrite: bool,
    },
    Extract {
        path: PathBuf,
        template: String,
        approved: Vec<String>,
    },
    #[serde(rename = "close-example")]
    CloseExample {
        template: String,
        destination: Option<PathBuf>,
        approved: Vec<String>,
    },
    Clear,
    #[serde(rename = "replace-template")]
    ReplaceTemplate {
        run_id: Option<u64>,
    },
}

impl Session {
    fn record_change(
        &mut self,
        request: &str,
        action: &'static str,
        before: Version,
    ) -> Result<Snapshot, String> {
        self.last_change = Some(ChangeReceipt {
            request: request.to_owned(),
            action,
            before,
            after: self.version,
        });
        self.snapshot(true)
    }

    #[cfg(test)]
    fn change(
        &mut self,
        v: Version,
        change: Change,
        run: &ActiveRun,
        runs: &super::StoredRuns,
    ) -> Result<Snapshot, String> {
        self.change_recorded(v, change, run, runs, "test")
    }

    fn change_recorded(
        &mut self,
        v: Version,
        change: Change,
        run: &ActiveRun,
        runs: &super::StoredRuns,
        request: &str,
    ) -> Result<Snapshot, String> {
        self.check(v)?;
        if request.is_empty() || request.len() > 128 {
            return Err("Invalid Example request".into());
        }
        let action = match &change {
            Change::Open { .. } => "open",
            Change::OpenLibrary { .. } => "open-library",
            Change::LoadTemplate { .. } => "load-template",
            Change::ExportHtml { .. } => "export-html",
            Change::Create { .. } => "create",
            Change::Apply { .. } => "apply",
            Change::Save { .. } => "save",
            Change::Extract { .. } => "extract",
            Change::CloseExample { .. } => "close-example",
            Change::Clear => "clear",
            Change::ReplaceTemplate { .. } => "replace-template",
        };
        // Hold the same gate used to register a Run across the check and
        // publication. Stop acknowledgement does not release this gate.
        let active = run.0.lock().map_err(err)?;
        if active.is_some() {
            return Err("An external operation is active".into());
        }
        let saved = matches!(
            change,
            Change::Open { .. }
                | Change::OpenLibrary { .. }
                | Change::LoadTemplate { .. }
                | Change::Save { .. }
                | Change::CloseExample { .. }
                | Change::Clear
                | Change::ReplaceTemplate { .. }
        );
        let replace = matches!(
            change,
            Change::Open { .. }
                | Change::OpenLibrary { .. }
                | Change::LoadTemplate { .. }
                | Change::Create { .. }
                | Change::CloseExample { .. }
                | Change::Clear
                | Change::ReplaceTemplate { .. }
        );
        match change {
            Change::Open { path } => {
                self.editor = Some(
                    Editor::new(Example::open(&path, Mode::Normal).map_err(err)?).map_err(err)?,
                );
                runs.clear_current();
            }
            Change::OpenLibrary { source } => {
                self.editor = Some(Editor::new(source.open()?).map_err(err)?);
                runs.clear_current();
            }
            Change::LoadTemplate {
                source,
                destination,
            } => {
                let standalone = source
                    .open()?
                    .standalone_template(destination.as_deref())
                    .map_err(err)?;
                self.editor = None;
                self.clipboard = None;
                self.replacement_template = Some(standalone);
                runs.clear_current();
            }
            Change::ExportHtml {
                path,
                overwrite,
                template,
                approved,
                identities,
            } => {
                let editor = self.editor()?;
                editor
                    .revise_with_identities(
                        &template,
                        editor.draft().map_err(err)?,
                        &approved,
                        &identities,
                    )
                    .map_err(err)?
                    .current()
                    .export_html(&path, overwrite)
                    .map_err(|error| match error.code {
                        "destination-exists" => error.code.into(),
                        _ => err(error),
                    })?;
                return self.record_change(request, action, v);
            }
            Change::Create {
                id,
                title,
                template,
                approved,
            } => {
                self.editor = Some(Editor::create(&id, &title, &template, &approved).map_err(err)?)
            }
            Change::Apply {
                template,
                draft,
                identities,
                approved,
            } => {
                let editor = self.editor()?;
                self.editor = Some(
                    editor
                        .revise_with_identities(&template, *draft, &approved, &identities)
                        .map_err(err)?,
                )
            }
            Change::Save {
                ref path,
                overwrite: false,
            } if path.try_exists().map_err(err)? => return Err("destination-exists".into()),
            Change::Save { path, overwrite } => self
                .editor
                .as_mut()
                .ok_or("No Example")?
                .save(&path, overwrite)
                .map_err(err)?,
            Change::Extract {
                path,
                template,
                approved,
            } => {
                let editor = self.editor()?;
                editor
                    .revise(&template, editor.draft().map_err(err)?, &approved)
                    .map_err(err)?
                    .current()
                    .extract_template(&path)
                    .map_err(err)?;
                return self.record_change(request, action, v);
            }
            Change::CloseExample {
                template,
                destination,
                approved,
            } => {
                let editor = self.editor()?;
                let workspace = editor.current().lease().path();
                // A Send File path can refer to this workspace even if it
                // differs from the path the editor originally installed.
                // A staged file that has disappeared is still a dependency:
                // closing must not silently keep a Workflow that points at
                // a file the workspace cleanup is about to remove.
                let resources = workspace_resources(
                    &workspace,
                    &template_resource_sources(&template).map_err(err)?,
                );
                self.replacement_template = if resources != WorkspaceResources::Independent {
                    if resources == WorkspaceResources::Unavailable {
                        // Saving cannot preserve a missing staged file;
                        // retain the Example so the user can discard or
                        // cancel instead of publishing a broken Template.
                        return Err("resource-missing".into());
                    }
                    let destination = destination.ok_or("destination-required")?;
                    let workspace = std::fs::canonicalize(&workspace).map_err(err)?;
                    let absolute = std::path::absolute(&destination).map_err(err)?;
                    let parent = absolute.parent().ok_or("Choose a Template file")?;
                    if std::fs::canonicalize(parent)
                        .map_err(err)?
                        .starts_with(&workspace)
                    {
                        return Err(
                            "Choose a location outside the current Example workspace".into()
                        );
                    }
                    let revised = editor
                        .revise(&template, editor.draft().map_err(err)?, &approved)
                        .map_err(err)?;
                    Some(
                        revised
                            .current()
                            .standalone_template(Some(&destination))
                            .map_err(err)?,
                    )
                } else {
                    None
                };
                // The published snapshot supplies the permanent paths to the main
                // window before its transaction unlocks. Keep the latest Run.
                self.editor = None;
                self.clipboard = None;
            }
            Change::Clear => {
                self.editor = None;
                self.clipboard = None
            }
            Change::ReplaceTemplate { run_id } => {
                // The version and active-operation checks above precede both
                // changes. A stale run ID must leave the entire session intact.
                if let Some(id) = run_id {
                    runs.clear(id)?;
                } else {
                    runs.clear_current();
                }
                self.editor = None;
                self.clipboard = None;
            }
        }
        if !matches!(action, "load-template" | "close-example") {
            self.replacement_template = None;
        }
        self.saved = saved;
        self.pending_execution_references = None;
        self.reference_sequence = 0;
        self.reference_view = None;
        if replace {
            self.version.session += 1;
            self.reading_id = self.editor.as_ref().map(|_| request.to_owned());
        }
        self.version.revision += 1;
        self.record_change(request, action, v)
    }
}

#[tauri::command]
pub(super) async fn example_change(
    app: AppHandle,
    version: Version,
    change: Change,
    request: String,
) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Sessions>();
        let run = app.state::<ActiveRun>();
        let runs = app.state::<super::StoredRuns>();
        let apply = matches!(change, Change::Apply { .. });
        let mut session = state.0.lock().map_err(err)?;
        let next = session.change_recorded(version, change, &run, &runs, &request)?;
        // Main-window publication without an editor has no draft history to keep.
        if apply && app.get_webview_window(EDITOR).is_none() {
            session.editor_closed();
        }
        Ok(next)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub(super) async fn example_dependencies(
    state: State<'_, Sessions>,
    version: Version,
    template: String,
) -> Result<Vec<String>, String> {
    let s = state.0.lock().map_err(err)?;
    s.check(version)?;
    match &s.editor {
        Some(e) => e.pending(&template),
        None => template_resource_sources(&template),
    }
    .map_err(err)
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocateTarget {
    kind: String,
    id: String,
}

#[tauri::command]
pub(super) fn example_locate(
    app: AppHandle,
    state: State<'_, Sessions>,
    version: Version,
    target: LocateTarget,
) -> Result<(), String> {
    {
        let session = state.0.lock().map_err(err)?;
        session.check(version)?;
        session.editor()?;
    }
    if !matches!(target.kind.as_str(), "step" | "tool" | "chart") || target.id.is_empty() {
        return Err("Invalid reference target".into());
    }
    app.emit_to(
        "main",
        "example-locate",
        serde_json::json!({ "version": version, "target": target }),
    )
    .map_err(err)
}

// This is a read-only projection of the main window's unsaved Workflow,
// not an applied revision. Invalid intermediate edits leave the applied
// references available and cannot authorize deletion of a bound file.
#[tauri::command]
pub(super) async fn example_references(
    app: AppHandle,
    state: State<'_, Sessions>,
    version: Version,
    sequence: u64,
    template: String,
    reference_view: Option<serde_json::Value>,
) -> Result<(), String> {
    {
        let mut s = state.0.lock().map_err(err)?;
        s.check(version)?;
        if sequence <= s.reference_sequence {
            return Ok(());
        }
        s.pending_execution_references = s.editor()?.execution_references(&template).ok();
        s.reference_sequence = sequence;
        s.reference_view = reference_view;
    }
    for label in [EDITOR, VIEWER] {
        if app.get_webview_window(label).is_some() {
            app.emit_to(label, "example-references", version)
                .map_err(err)?;
        }
    }
    Ok(())
}

#[tauri::command]
pub(super) async fn example_image(
    window: WebviewWindow,
    state: State<'_, Sessions>,
    version: Version,
    token: u64,
    key: String,
) -> Result<tauri::ipc::Response, String> {
    let s = state.0.lock().map_err(err)?;
    let bytes = s
        .file(version, token, window.label(), Some(&key))?
        .preview(token, &key)
        .map_err(err)?;
    Ok(tauri::ipc::Response::new(bytes))
}
#[tauri::command]
pub(super) async fn example_attachment(
    window: WebviewWindow,
    state: State<'_, Sessions>,
    version: Version,
    token: u64,
) -> Result<(), String> {
    let Some(file) = window.dialog().file().blocking_save_file() else {
        return Ok(());
    };
    let path = file.into_path().map_err(err)?;
    state
        .0
        .lock()
        .map_err(err)?
        .file(version, token, window.label(), None)?
        .save_file(token, &path)
        .map_err(err)
}
#[tauri::command]
pub(super) fn example_running(run: State<'_, ActiveRun>) -> Result<bool, String> {
    Ok(run.0.lock().map_err(err)?.is_some())
}
#[tauri::command]
pub(super) fn example_picker_focus(window: WebviewWindow) -> Result<(), String> {
    if window.label() != EDITOR {
        return Err("Not the Example editor".into());
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

        // SAFETY: GetForegroundWindow has no arguments and returns a borrowed handle.
        let foreground = unsafe { GetForegroundWindow() };
        if window.hwnd().map_err(err)?.0 == foreground {
            window.as_ref().set_focus().map_err(err)?;
        }
    }
    Ok(())
}
#[tauri::command]
pub(super) async fn example_close(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    if window.label() == VIEWER {
        let epoch = VIEWER_EPOCH.load(Ordering::Acquire);
        return app
            .emit_to(
                "main",
                "example-viewer-action",
                serde_json::json!({"action":"dock","epoch":epoch}),
            )
            .map_err(err);
    }
    if window.label() != EDITOR {
        return Err("Not an Example window".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = WINDOWS.lock().map_err(err)?;
        destroy_window(&window)
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub(super) async fn example_clipboard(
    state: State<'_, Sessions>,
    version: Version,
    request: String,
    tokens: Option<Vec<u64>>,
) -> Result<BTreeMap<u64, FileRef>, String> {
    let mut s = state.0.lock().map_err(err)?;
    s.check(version)?;
    s.clipboard_files(request, tokens)
}

// A component copy replaces the system clipboard with only an opaque
// request marker. Never return arbitrary OS text or serialize assets into it.
fn component_marker(request: &str) -> Result<String, String> {
    if request.len() != 36
        || request.bytes().enumerate().any(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b != b'-'
            } else {
                !b.is_ascii_hexdigit()
            }
        })
    {
        return Err("Invalid clipboard request".into());
    }
    Ok(format!("orchestrator-example-component:{request}"))
}

#[tauri::command]
pub(super) async fn example_clipboard_marker(
    window: WebviewWindow,
    state: State<'_, Sessions>,
    version: Version,
    request: String,
    write: bool,
) -> Result<bool, String> {
    if window.label() != EDITOR {
        return Err("Clipboard marker unavailable in this window".into());
    }
    let marker = component_marker(&request)?;
    let owns_request = |s: &Session| {
        s.clipboard
            .as_ref()
            .is_some_and(|(owner, _)| owner == &request)
    };
    {
        let s = state.0.lock().map_err(err)?;
        s.check(version)?;
        if !owns_request(&s) {
            return if write {
                Err("Copy the component again".into())
            } else {
                Ok(false)
            };
        }
    }
    let matched = native_clipboard_marker(window, marker, write).await?;
    let s = state.0.lock().map_err(err)?;
    s.check(version)?;
    if !owns_request(&s) || (write && !matched) {
        return Err("Copy the component again".into());
    }
    Ok(matched)
}

#[cfg(target_os = "linux")]
async fn native_clipboard_marker(
    window: WebviewWindow,
    marker: String,
    write: bool,
) -> Result<bool, String> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    window
        .app_handle()
        .run_on_main_thread(move || {
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            if write {
                clipboard.set_text(&marker);
            }
            let target = gtk::gdk::Atom::intern("UTF8_STRING");
            clipboard.request_contents(&target, move |_, data| {
                let matched =
                    data.length() == marker.len() as i32 && data.data() == marker.as_bytes();
                let _ = send.send(matched);
            });
        })
        .map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        receive
            .recv_timeout(std::time::Duration::from_secs(5))
            .map_err(err)
    })
    .await
    .map_err(err)?
}

#[cfg(windows)]
async fn native_clipboard_marker(
    window: WebviewWindow,
    marker: String,
    write: bool,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use windows_sys::Win32::{
            Foundation::GlobalFree,
            System::{
                DataExchange::{
                    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
                    OpenClipboard, SetClipboardData,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
                Ole::CF_UNICODETEXT,
            },
        };
        let hwnd = window.hwnd().map_err(err)?.0;
        let expected: Vec<u16> = marker.encode_utf16().chain(std::iter::once(0)).collect();
        let size = std::mem::size_of_val(expected.as_slice());
        let format = u32::from(CF_UNICODETEXT);
        // Clipboard ownership and HGLOBAL lifetime stay on this thread.
        if unsafe { OpenClipboard(hwnd) } == 0 {
            return Err("Could not open the system clipboard".into());
        }
        struct OpenGuard;
        impl Drop for OpenGuard {
            fn drop(&mut self) {
                unsafe { CloseClipboard() };
            }
        }
        let _guard = OpenGuard;
        if write {
            let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, size) };
            if handle.is_null() {
                return Err("Could not allocate clipboard marker".into());
            }
            let data = unsafe { GlobalLock(handle) };
            if data.is_null() {
                unsafe { GlobalFree(handle) };
                return Err("Could not lock clipboard marker".into());
            }
            unsafe {
                std::ptr::copy_nonoverlapping(
                    expected.as_ptr(),
                    data.cast::<u16>(),
                    expected.len(),
                );
                GlobalUnlock(handle);
            }
            if unsafe { EmptyClipboard() } == 0
                || unsafe { SetClipboardData(format, handle) }.is_null()
            {
                unsafe { GlobalFree(handle) };
                return Err("Could not write clipboard marker".into());
            }
            // On success Windows owns the handle.
            return Ok(true);
        }
        if unsafe { IsClipboardFormatAvailable(format) } == 0 {
            return Ok(false);
        }
        let handle = unsafe { GetClipboardData(format) };
        if handle.is_null() {
            return Err("Could not read clipboard marker".into());
        }
        if unsafe { GlobalSize(handle) } < size {
            return Ok(false);
        }
        let data = unsafe { GlobalLock(handle) };
        if data.is_null() {
            return Err("Could not lock clipboard marker".into());
        }
        // Only compare the bounded expected bytes, including the terminator.
        // The system owns this handle and must not be freed here.
        let matched =
            unsafe { std::slice::from_raw_parts(data.cast::<u16>(), expected.len()) } == expected;
        unsafe { GlobalUnlock(handle) };
        Ok(matched)
    })
    .await
    .map_err(err)?
}

#[cfg(not(any(target_os = "linux", windows)))]
async fn native_clipboard_marker(
    _window: WebviewWindow,
    _marker: String,
    _write: bool,
) -> Result<bool, String> {
    Err("System clipboard unavailable on this platform".into())
}

// WebKitGTK can omit in-memory image bytes from a native paste event.
// Read only the PNG clipboard target on explicit Editor paste, without
// decoding in GTK or granting Viewer/main access to the OS clipboard.
#[tauri::command]
pub(super) async fn example_clipboard_image(
    window: WebviewWindow,
    state: State<'_, Sessions>,
    version: Version,
) -> Result<tauri::ipc::Response, String> {
    if window.label() != EDITOR {
        return Err("Clipboard image unavailable in this window".into());
    }
    state.0.lock().map_err(err)?.check(version)?;
    #[cfg(target_os = "linux")]
    {
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        window
            .app_handle()
            .run_on_main_thread(move || {
                let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
                let target = gtk::gdk::Atom::intern("image/png");
                clipboard.request_contents(&target, move |_, data| {
                    let result: Result<Vec<u8>, String> = match data.length() {
                        n if n <= 0 => Ok(Vec::new()),
                        n if n > 20 * 1024 * 1024 => Err("File size limit".into()),
                        _ => Ok(data.data()),
                    };
                    let _ = send.send(result);
                });
            })
            .map_err(err)?;
        let bytes = tauri::async_runtime::spawn_blocking(move || {
            receive
                .recv_timeout(std::time::Duration::from_secs(5))
                .map_err(err)?
        })
        .await
        .map_err(err)??;
        state.0.lock().map_err(err)?.check(version)?;
        Ok(tauri::ipc::Response::new(bytes))
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(tauri::ipc::Response::new(Vec::<u8>::new()))
    }
}

#[tauri::command]
pub(super) async fn example_import(
    run: State<'_, ActiveRun>,
    state: State<'_, Sessions>,
    request: tauri::ipc::Request<'_>,
) -> Result<FileRef, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected binary asset".into());
    };
    let header = |key: &str| {
        request
            .headers()
            .get(key)
            .and_then(|h| h.to_str().ok())
            .ok_or("Missing import metadata")
    };
    let mut s = state.0.lock().map_err(err)?;
    s.check(serde_json::from_str(header("version")?).map_err(err)?)?;
    let key = header("key")?;
    if run.0.lock().map_err(err)?.is_some()
        && s.editor()?
            .draft()
            .map_err(err)?
            .files
            .get(key)
            .is_some_and(|f| f.binding.is_some())
    {
        return Err("An external operation is active".into());
    }
    s.editor
        .as_mut()
        .ok_or("No Example")?
        .import(key, bytes, header("image")? == "true")
        .map_err(err)
}
#[tauri::command]
pub(super) async fn example_retain(
    state: State<'_, Sessions>,
    version: Version,
    tokens: Vec<u64>,
    through: Option<u64>,
) -> Result<(), String> {
    let mut s = state.0.lock().map_err(err)?;
    s.check(version)?;
    s.editor
        .as_mut()
        .ok_or("No Example")?
        .retain(&tokens, through.unwrap_or(u64::MAX));
    Ok(())
}
#[tauri::command]
pub(super) fn example_submit(
    app: AppHandle,
    state: State<'_, Sessions>,
    version: Version,
    action: String,
    draft: Option<Draft>,
    request: String,
) -> Result<(), String> {
    // Status only asks the main window for a prior outcome. A successful
    // submission may already have advanced the session or revision.
    if action != "status" {
        state.0.lock().map_err(err)?.check(version)?;
    }
    if request.is_empty()
        || !matches!(action.as_str(), "apply" | "save" | "flush" | "status")
        || (action == "status" && draft.is_some())
    {
        return Err("Invalid action".into());
    }
    app.emit_to(
        "main",
        "example-submit",
        serde_json::json!({"version":version,"action":action,"draft":draft,"request":request}),
    )
    .map_err(err)
}
fn destroy_window(w: &WebviewWindow) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    w.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            let _ = tx.send(());
        }
    });
    w.destroy().map_err(err)?;
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .map_err(err)?;
    // Still under WINDOWS, before a replacement editor can acquire new files.
    if w.label() == EDITOR {
        w.state::<Sessions>().0.lock().map_err(err)?.editor_closed();
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum WindowReply {
    Exists(bool),
    ViewerEpoch(u64),
}

#[tauri::command]
pub(super) async fn example_window(
    app: AppHandle,
    label: String,
    action: String,
    title: String,
    epoch: Option<u64>,
) -> Result<WindowReply, String> {
    if label != EDITOR && label != VIEWER {
        return Err("Unknown Example window".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = WINDOWS.lock().map_err(err)?;
        if let Some(w) = app.get_webview_window(&label) {
            match action.as_str() {
                "close" => destroy_window(&w)?,
                "title" => w.set_title(&title).map_err(err)?,
                "open" => {
                    w.set_title(&title).map_err(err)?;
                    w.show().map_err(err)?;
                    w.set_focus().map_err(err)?;
                }
                _ => (),
            }
            if label == VIEWER && matches!(action.as_str(), "open" | "exists") {
                return Ok(WindowReply::ViewerEpoch(
                    VIEWER_EPOCH.load(Ordering::Acquire),
                ));
            }
            return Ok(WindowReply::Exists(true));
        }
        if action != "open" {
            return Ok(WindowReply::Exists(false));
        }
        let main = app
            .get_webview_window("main")
            .ok_or("Main window unavailable")?
            .url()
            .map_err(err)?;
        let editor = label == EDITOR;
        let child = tauri::WebviewWindowBuilder::new(
            &app,
            label,
            tauri::WebviewUrl::App("index.html".into()),
        )
        .title(title)
        .inner_size(if editor { 1320. } else { 780. }, 820.)
        .on_navigation(move |url| {
            url.scheme() == main.scheme()
                && url.host_str() == main.host_str()
                && url.port() == main.port()
                && matches!(url.path(), "/" | "/index.html")
        })
        .disable_drag_drop_handler()
        .build()
        .map_err(err)?;
        if !editor {
            let epoch = epoch.unwrap_or_default();
            VIEWER_EPOCH.store(epoch, Ordering::Release);
            child.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = app.emit_to(
                        "main",
                        "example-viewer-action",
                        serde_json::json!({"action":"hide","epoch":epoch}),
                    );
                }
            });
        }
        Ok(if editor {
            WindowReply::Exists(true)
        } else {
            WindowReply::ViewerEpoch(epoch.unwrap_or_default())
        })
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apply_requires_current_identity_mapping_even_when_retired_is_present() {
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],
            "interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}}).to_string();
        let editor = Editor::create("demo", "Example", &template, &[]).unwrap();
        let draft = editor.draft().unwrap();
        let mut value = serde_json::json!({"action":"apply","template":template,"draft":draft,"approved":[],"retired":[]});
        assert!(serde_json::from_value::<Change>(value.clone()).is_err());
        value["identities"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Change>(value.clone()).is_err());
        value.as_object_mut().unwrap().remove("retired");
        value["identities"] = serde_json::json!([]);
        assert!(serde_json::from_value::<Change>(value).is_ok());
    }

    #[test]
    fn child_windows_have_no_workflow_or_commit_authority() {
        for label in [EDITOR, VIEWER] {
            assert!(allowed(label, "example_snapshot"));
            for name in [
                "run_workflow_live",
                "get_tool_status",
                "example_change",
                "example_built_ins",
                "example_library_scan",
                "example_library_cancel",
                "example_library_folder",
                "example_library_open_folder",
                "example_library_template",
                "example_references",
                "save_workflow_template",
            ] {
                assert!(!allowed(label, name));
            }
        }
        assert!(!allowed(VIEWER, "example_submit"));
        assert!(!allowed(VIEWER, "example_clipboard_image"));
        assert!(!allowed(VIEWER, "example_clipboard_marker"));
        assert!(!allowed("main", "example_clipboard_marker"));
        assert!(!allowed(VIEWER, "example_picker_focus"));
        assert!(!allowed("main", "example_picker_focus"));
        assert!(allowed(EDITOR, "example_picker_focus"));
        assert!(allowed(EDITOR, "example_clipboard_marker"));
        assert!(allowed(EDITOR, "example_submit"));
        assert!(allowed(EDITOR, "example_clipboard_image"));
    }
    #[test]
    fn viewer_can_read_only_applied_asset_key_and_token_pairs() {
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}});
        let template = template.to_string();
        let mut editor = Editor::create("demo", "Example", &template, &[]).unwrap();
        let file = editor.import("assets/a.bin", b"asset", false).unwrap();
        let token = file.token;
        let mut draft = editor.draft().unwrap();
        let mut s = Session {
            editor: Some(editor),
            ..Default::default()
        };
        let v = s.version;
        let old_key = "assets/a.bin";
        let key = "assets/b.bin";
        assert!(s.file(v, token, VIEWER, Some(old_key)).is_err());
        assert!(s.file(v, token, EDITOR, Some(key)).is_ok());
        draft.files.insert(key.into(), file);
        let next = s
            .change(
                v,
                Change::Apply {
                    template,
                    identities: serde_json::from_str::<serde_json::Value>(&draft.document)
                        .unwrap()
                        .get("identities")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .unwrap()
                        .unwrap_or_default(),
                    draft: Box::new(draft),
                    approved: vec![],
                },
                &ActiveRun::default(),
                &super::super::StoredRuns::default(),
            )
            .unwrap();
        let current = next.version;
        assert!(s.file(current, token, VIEWER, Some(key)).is_ok());
        assert!(s.file(current, token, VIEWER, Some(old_key)).is_err());
        assert!(s.file(current, token + 1, VIEWER, Some(key)).is_err());
        assert!(s.file(v, token, VIEWER, Some(key)).is_err());

        let editor = s.editor.as_mut().unwrap();
        let history = editor.import("assets/undo.bin", b"draft", false).unwrap();
        s.clipboard = Some((
            "history".into(),
            editor.copy_files(&[history.token]).unwrap(),
        ));
        s.editor_closed();
        let editor = s.editor.as_mut().unwrap();
        assert!(editor.copy_files(&[history.token]).is_err());
        assert!(editor.copy_files(&[token]).is_ok());
        assert!(s.clipboard.is_none());
    }

    #[test]
    fn clipboard_requires_the_copy_request_even_when_session_tokens_repeat() {
        let request = "6fd6bdbb-43c6-4a46-a4a7-d086cd834722";
        assert_eq!(
            component_marker(request).unwrap(),
            format!("orchestrator-example-component:{request}")
        );
        assert!(component_marker("arbitrary external text").is_err());
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}});
        let template = template.to_string();
        let mut first = Editor::create("first", "First", &template, &[]).unwrap();
        let a = first.import("assets/a.bin", b"AAAA", false).unwrap();
        let mut second = Editor::create("second", "Second", &template, &[]).unwrap();
        let b = second.import("assets/b.bin", b"BBBB", false).unwrap();
        assert_eq!(a.token, b.token);
        assert_eq!(a.size, b.size);
        let mut s = Session {
            editor: Some(first),
            ..Default::default()
        };
        s.clipboard_files("first-copy".into(), Some(vec![a.token]))
            .unwrap();
        s.editor = Some(second);
        // A successful second copy may have lost its IPC response. An
        // earlier frontend copy must never read its replacement bytes.
        s.clipboard_files("second-copy".into(), Some(vec![b.token]))
            .unwrap();
        assert!(s.clipboard_files("first-copy".into(), None).is_err());
        let pasted = s.clipboard_files("second-copy".into(), None).unwrap();
        assert_eq!(pasted[&b.token].size, b.size);
        assert_ne!(pasted[&b.token].token, b.token);
        assert!(
            s.editor()
                .unwrap()
                .copy_files(&[pasted[&b.token].token])
                .is_ok()
        );
    }

    #[test]
    fn stale_revision_and_active_run_cannot_replace_the_session() {
        let mut s = Session::default();
        let v = s.version;
        let run = ActiveRun::default();
        run.register().unwrap();
        let runs = super::super::StoredRuns::default();
        assert!(s.change(v, Change::Clear, &run, &runs).is_err());
        assert_eq!(s.version, v);
        run.clear();
        let next = s
            .change_recorded(v, Change::Clear, &run, &runs, "committed")
            .unwrap();
        assert!(
            s.change_recorded(v, Change::Clear, &run, &runs, "stale")
                .is_err()
        );
        assert_ne!(v.session, next.version.session);
        let receipt = s.snapshot(true).unwrap().last_change.unwrap();
        assert_eq!(receipt.request, "committed");
        assert_eq!(receipt.action, "clear");
        assert_eq!(receipt.before, v);
        assert_eq!(receipt.after, next.version);
        assert!(s.snapshot(false).unwrap().last_change.is_none());
    }

    #[test]
    fn run_admission_pins_the_current_workspace_until_completion() {
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}});
        let template = template.to_string();
        let editor = Editor::create("demo", "Example", &template, &[]).unwrap();
        let path = editor.current().lease().path();
        let sessions = Sessions(Mutex::new(Session {
            editor: Some(editor),
            ..Default::default()
        }));
        let run = ActiveRun::default();
        let version = sessions.0.lock().unwrap().version;
        assert!(sessions.begin_run(&run, None).is_err());
        let stale = Version {
            revision: version.revision + 1,
            ..version
        };
        assert!(sessions.begin_run(&run, Some(stale)).is_err());
        let (control, lease) = sessions.begin_run(&run, Some(version)).unwrap();
        *control.run_id.lock().unwrap() = Some(1);
        assert!(run.request_global(1));
        assert!(path.is_dir());
        assert!(
            sessions
                .0
                .lock()
                .unwrap()
                .change(
                    version,
                    Change::Clear,
                    &run,
                    &super::super::StoredRuns::default()
                )
                .is_err()
        );
        {
            let mut session = sessions.0.lock().unwrap();
            let draft = session.editor().unwrap().draft().unwrap();
            let runs = super::super::StoredRuns::default();
            assert!(
                session
                    .change(
                        version,
                        Change::Apply {
                            template: template.clone(),
                            identities: serde_json::from_str::<serde_json::Value>(&draft.document)
                                .unwrap()
                                .get("identities")
                                .cloned()
                                .map(serde_json::from_value)
                                .transpose()
                                .unwrap()
                                .unwrap_or_default(),
                            draft: Box::new(draft),
                            approved: vec![],
                        },
                        &run,
                        &runs,
                    )
                    .is_err()
            );
            let output = Editor::create("output", "Output", &template, &[]).unwrap();
            let path = output.current().lease().path().join("blocked.example");
            assert!(
                session
                    .change(
                        version,
                        Change::Save {
                            path: path.clone(),
                            overwrite: false,
                        },
                        &run,
                        &runs,
                    )
                    .is_err()
            );
            assert!(!path.exists());
            assert_eq!(session.version, version);
        }
        assert!(sessions.begin_run(&run, Some(version)).is_err());
        // The blocking Run owns its lease, not a Stop response or a reader.
        // Dropping the Session here models the loss of its last other owner.
        drop(sessions);
        assert!(path.is_dir());
        drop(lease);
        run.clear();
        assert!(!path.exists());
        let ordinary = Sessions::default();
        assert!(ordinary.begin_run(&run, Some(version)).is_err());
        assert!(ordinary.begin_run(&run, None).unwrap().1.is_none());
        run.clear();
    }

    #[test]
    fn replacing_template_checks_session_and_run_before_clearing_either() {
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}});
        let template = template.to_string();
        let editor = Editor::create("demo", "Example", &template, &[]).unwrap();
        let runs = super::super::StoredRuns::default();
        let stored = runs.begin(editor.current().template().clone());
        let mut s = Session {
            editor: Some(editor),
            ..Default::default()
        };
        let v = s.version;
        let run = ActiveRun::default();
        let replacement = || Change::ReplaceTemplate { run_id: Some(1) };
        run.register().unwrap();
        assert!(s.change(v, replacement(), &run, &runs).is_err());
        run.clear();
        assert!(
            s.change(v, Change::ReplaceTemplate { run_id: Some(2) }, &run, &runs,)
                .is_err()
        );
        let stale = Version { revision: 1, ..v };
        assert!(s.change(stale, replacement(), &run, &runs).is_err());
        assert_eq!(s.version, v);
        assert!(s.editor.is_some());
        assert!(std::sync::Arc::ptr_eq(&stored, &runs.get(1).unwrap()));
        let next = s.change(v, replacement(), &run, &runs).unwrap();
        assert!(next.draft.is_none());
        assert_ne!(next.version.session, v.session);
        assert!(runs.get(1).is_err());
    }

    #[test]
    fn library_template_load_preserves_the_session_until_resources_are_published() {
        let mut session = Session::default();
        let run = ActiveRun::default();
        let runs = super::super::StoredRuns::default();
        let source = || Source::BuiltIn {
            id: "serial-03-send-file".into(),
            language: "en".into(),
        };
        let opened = session
            .change(
                session.version,
                Change::OpenLibrary { source: source() },
                &run,
                &runs,
            )
            .unwrap();
        let directory = super::super::unique_test_dir("example-library");
        let path = directory.join("template.json");
        let load = || Change::LoadTemplate {
            source: source(),
            destination: Some(path.clone()),
        };
        run.register().unwrap();
        assert!(session.change(opened.version, load(), &run, &runs).is_err());
        assert!(!path.exists());
        run.clear();
        assert!(
            session
                .change(
                    opened.version,
                    Change::LoadTemplate {
                        source: source(),
                        destination: None
                    },
                    &run,
                    &runs,
                )
                .is_err()
        );
        assert_eq!(session.version, opened.version);
        assert!(!path.exists());
        std::fs::write(&path, b"existing").unwrap();
        assert!(session.change(opened.version, load(), &run, &runs).is_err());
        assert_eq!(session.version, opened.version);
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        std::fs::remove_file(&path).unwrap();

        let workspace = session.editor().unwrap().current().lease().path();
        let installed = session.change(opened.version, load(), &run, &runs).unwrap();
        assert!(installed.draft.is_none());
        assert!(session.snapshot(false).unwrap().template.is_none());
        assert!(!workspace.exists());
        let text = installed.template.unwrap();
        assert_eq!(
            session.snapshot(true).unwrap().template.as_deref(),
            Some(text.as_str())
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap().trim_end(), text);
        let resources = template_resource_sources(&text).unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(std::fs::read(&resources[0]).unwrap(), b"AB\r\n");

        let integration = Source::BuiltIn {
            id: "integration-02-wavegen-scopes".into(),
            language: "zh-TW".into(),
        };
        let standalone = integration
            .open()
            .unwrap()
            .standalone_template(None)
            .unwrap();
        let installed_integration = session
            .change(
                installed.version,
                Change::LoadTemplate {
                    source: integration,
                    destination: None,
                },
                &run,
                &runs,
            )
            .unwrap();
        assert!(installed_integration.draft.is_none());
        assert_eq!(
            installed_integration.template.as_deref(),
            Some(standalone.as_str())
        );
        assert!(template_resource_sources(&standalone).unwrap().is_empty());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn close_example_keeps_the_current_template_resources_and_last_run() {
        let mut session = Session::default();
        let run = ActiveRun::default();
        let runs = super::super::StoredRuns::default();
        let opened = session
            .change(
                session.version,
                Change::OpenLibrary {
                    source: Source::BuiltIn {
                        id: "serial-03-send-file".into(),
                        language: "en".into(),
                    },
                },
                &run,
                &runs,
            )
            .unwrap();
        let stored = runs.begin(session.editor().unwrap().current().template().clone());
        let workspace = session.editor().unwrap().current().lease().path();
        let mut template: serde_json::Value =
            serde_json::from_str(opened.template.as_deref().unwrap()).unwrap();
        template["name"] = "Edited Workflow".into();
        let original_files = template_resource_sources(&template.to_string()).unwrap();
        assert!(!original_files.is_empty());
        let original_bytes: Vec<_> = original_files
            .iter()
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        let original = Path::new(&original_files[0]);
        let alias = original
            .parent()
            .unwrap()
            .join(".")
            .join(original.file_name().unwrap());
        let alias = alias.to_str().unwrap();
        assert_ne!(alias, original_files[0]);
        assert_eq!(std::fs::read(alias).unwrap(), original_bytes[0]);
        template["workflow"]["steps"][0]["arguments"]["path"] = alias.into();
        let close = |template: &serde_json::Value, destination| Change::CloseExample {
            template: template.to_string(),
            destination,
            approved: vec![alias.to_owned()],
        };
        let directory = super::super::unique_test_dir("close-example");
        let path = directory.join("template.json");
        run.register().unwrap();
        assert!(
            session
                .change(
                    opened.version,
                    close(&template, Some(path.clone())),
                    &run,
                    &runs
                )
                .is_err()
        );
        assert!(!path.exists());
        run.clear();
        assert_eq!(
            session
                .change(opened.version, close(&template, None), &run, &runs)
                .err()
                .as_deref(),
            Some("destination-required")
        );
        assert!(
            session
                .change(
                    opened.version,
                    close(&template, Some(workspace.join("template-copy.json"))),
                    &run,
                    &runs
                )
                .is_err()
        );
        std::fs::write(&path, b"existing").unwrap();
        assert!(
            session
                .change(
                    opened.version,
                    close(&template, Some(path.clone())),
                    &run,
                    &runs
                )
                .is_err()
        );
        assert_eq!(session.version, opened.version);
        assert!(session.editor.is_some());
        assert!(workspace.is_dir());
        assert_eq!(std::fs::read(&path).unwrap(), b"existing");
        std::fs::remove_file(&path).unwrap();
        assert!(
            session
                .change(
                    opened.version,
                    Change::CloseExample {
                        template: template.to_string(),
                        destination: Some(path.clone()),
                        approved: vec![],
                    },
                    &run,
                    &runs,
                )
                .is_err()
        );
        assert!(!path.exists());
        assert!(workspace.is_dir());

        let detached = session
            .change(
                opened.version,
                close(&template, Some(path.clone())),
                &run,
                &runs,
            )
            .unwrap();
        assert!(detached.draft.is_none());
        assert!(detached.reading_id.is_none());
        assert!(!workspace.exists());
        assert!(std::sync::Arc::ptr_eq(&stored, &runs.get(1).unwrap()));
        let standalone = detached.template.unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap().trim_end(),
            standalone
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&standalone).unwrap()["name"],
            "Edited Workflow"
        );
        let permanent_files = template_resource_sources(&standalone).unwrap();
        assert_ne!(permanent_files, original_files);
        assert_eq!(
            permanent_files
                .iter()
                .map(|p| std::fs::read(p).unwrap())
                .collect::<Vec<_>>(),
            original_bytes
        );

        let reopened = session
            .change(
                detached.version,
                Change::OpenLibrary {
                    source: Source::BuiltIn {
                        id: "serial-03-send-file".into(),
                        language: "en".into(),
                    },
                },
                &run,
                &runs,
            )
            .unwrap();
        template["workflow"]["steps"] = serde_json::json!([]);
        let detached = session
            .change(reopened.version, close(&template, None), &run, &runs)
            .unwrap();
        assert!(detached.draft.is_none());
        assert!(detached.template.is_none());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn close_example_with_a_deleted_staged_resource_fails_closed() {
        let mut session = Session::default();
        let run = ActiveRun::default();
        let runs = super::super::StoredRuns::default();
        let opened = session
            .change(
                session.version,
                Change::OpenLibrary {
                    source: Source::BuiltIn {
                        id: "serial-03-send-file".into(),
                        language: "en".into(),
                    },
                },
                &run,
                &runs,
            )
            .unwrap();
        let template = opened.template.clone().unwrap();
        let files = template_resource_sources(&template).unwrap();
        assert!(!files.is_empty());
        let workspace = session.editor().unwrap().current().lease().path();
        // The staged execution file disappears before closing.
        std::fs::remove_file(&files[0]).unwrap();
        let close = |destination| Change::CloseExample {
            template: template.clone(),
            destination,
            approved: files.clone(),
        };
        // The probe must not report independence: the Example is retained
        // so the user can still discard the Workflow or cancel.
        assert_eq!(
            session
                .change(opened.version, close(None), &run, &runs)
                .err()
                .as_deref(),
            Some("resource-missing")
        );
        assert_eq!(session.version, opened.version);
        assert!(session.editor.is_some());
        assert!(workspace.is_dir());
        // Saving cannot preserve a missing file and fails explicitly,
        // publishing nothing and retaining the Example.
        let directory = super::super::unique_test_dir("close-example-missing");
        let path = directory.join("template.json");
        assert_eq!(
            session
                .change(opened.version, close(Some(path.clone())), &run, &runs)
                .err()
                .as_deref(),
            Some("resource-missing")
        );
        assert!(!path.exists());
        assert_eq!(session.version, opened.version);
        assert!(session.editor.is_some());
        // Discarding through replace-template still clears the Example.
        let discarded = session
            .change(
                opened.version,
                Change::ReplaceTemplate { run_id: None },
                &run,
                &runs,
            )
            .unwrap();
        assert!(discarded.draft.is_none());
        assert!(!workspace.exists());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn file_operations_preserve_the_applied_revision_on_failure_and_html_export() {
        let mut s = Session::default();
        let run = ActiveRun::default();
        let template = serde_json::json!({"name":"Example","tool_instances":[],"workflow":{"steps":[],"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}}});
        let runs = super::super::StoredRuns::default();
        let snapshot = s
            .change(
                s.version,
                Change::Create {
                    id: "demo".into(),
                    title: "Example".into(),
                    template: template.to_string(),
                    approved: vec![],
                },
                &run,
                &runs,
            )
            .unwrap();
        assert!(s.snapshot(false).unwrap().template.is_none());
        assert_eq!(snapshot.reading_id.as_deref(), Some("test"));
        assert_eq!(s.snapshot(false).unwrap().reading_id, snapshot.reading_id);
        let path = s
            .editor()
            .unwrap()
            .current()
            .lease()
            .path()
            .join("manifest.json");
        let original = std::fs::read(&path).unwrap();
        for change in [
            Change::Open { path: path.clone() },
            Change::Save {
                path: path.clone(),
                overwrite: false,
            },
        ] {
            assert!(
                s.change_recorded(snapshot.version, change, &run, &runs, "failed")
                    .is_err()
            );
            assert_eq!(s.version, snapshot.version);
            assert_eq!(s.snapshot(false).unwrap().reading_id, snapshot.reading_id);
            let receipt = s.snapshot(true).unwrap().last_change.unwrap();
            assert_eq!(receipt.action, "create");
            assert_eq!(receipt.after, snapshot.version);
            assert!(!s.saved);
            assert_eq!(std::fs::read(&path).unwrap(), original);
        }

        let mut draft = s.editor().unwrap().draft().unwrap();
        draft.manifest.id = "renamed".into();
        let applied = s
            .change_recorded(
                snapshot.version,
                Change::Apply {
                    template: template.to_string(),
                    identities: serde_json::from_str::<serde_json::Value>(&draft.document)
                        .unwrap()
                        .get("identities")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()
                        .unwrap()
                        .unwrap_or_default(),
                    draft: Box::new(draft),
                    approved: vec![],
                },
                &run,
                &runs,
                "apply",
            )
            .unwrap();
        assert_eq!(applied.reading_id, snapshot.reading_id);
        let output = Editor::create("output", "Output", &template.to_string(), &[]).unwrap();
        let destination = output.current().lease().path().join("reader.example");
        let saved = s
            .change_recorded(
                applied.version,
                Change::Save {
                    path: destination.clone(),
                    overwrite: false,
                },
                &run,
                &runs,
                "save",
            )
            .unwrap();
        assert_eq!(saved.reading_id, snapshot.reading_id);
        let html = destination.with_extension("html");
        std::fs::write(&html, b"<!doctype html><title>previous export</title>").unwrap();
        let export = |path, overwrite| Change::ExportHtml {
            path,
            overwrite,
            template: template.to_string(),
            approved: vec![],
            identities: vec![],
        };
        let collision = s.change(
            saved.version,
            export(destination.clone(), false),
            &run,
            &runs,
        );
        assert!(
            collision
                .err()
                .unwrap()
                .starts_with("destination-overlaps-source")
        );
        let notes = destination.with_file_name("notes.html");
        std::fs::write(&notes, b"previous notes").unwrap();
        let non_html = s.change(saved.version, export(notes.clone(), false), &run, &runs);
        assert!(non_html.err().unwrap().starts_with("destination-not-html"));
        assert_eq!(s.version, saved.version);
        assert_eq!(std::fs::read(&notes).unwrap(), b"previous notes");
        let existing = s.change(saved.version, export(html.clone(), false), &run, &runs);
        assert_eq!(existing.err().as_deref(), Some("destination-exists"));
        assert_eq!(
            std::fs::read(&html).unwrap(),
            b"<!doctype html><title>previous export</title>"
        );
        let exported = s
            .change(saved.version, export(html.clone(), true), &run, &runs)
            .unwrap();
        assert_eq!(exported.version, saved.version);
        assert_eq!(exported.saved, saved.saved);
        assert_eq!(exported.last_change.unwrap().action, "export-html");
        assert!(
            std::fs::read_to_string(&html)
                .unwrap()
                .starts_with("<!doctype html>")
        );
        let reopened = s
            .change_recorded(
                saved.version,
                Change::Open { path: destination },
                &run,
                &runs,
                "another-open",
            )
            .unwrap();
        assert_eq!(reopened.reading_id.as_deref(), Some("another-open"));
        assert_eq!(s.snapshot(false).unwrap().reading_id, reopened.reading_id);
        let cleared = s
            .change_recorded(reopened.version, Change::Clear, &run, &runs, "clear")
            .unwrap();
        assert!(cleared.reading_id.is_none());
    }
}
