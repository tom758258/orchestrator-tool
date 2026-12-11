//! Example packages, validation and owned resource snapshots.

mod package;
mod resources;
mod safe_io;
mod validate;

pub mod model;

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::Serialize;
use tempfile::TempDir;

pub use model::{Document, Manifest};
pub use resources::{import_template_resources, template_resource_sources};

const MAX_FILE: u64 = 100 * 1024 * 1024;
const MAX_TOTAL: u64 = 500 * 1024 * 1024;
const MAX_ARCHIVE: u64 = MAX_TOTAL + 16 * 1024 * 1024;
const MAX_FILES: usize = 1000;
const MAX_JSON: u64 = 16 * 1024 * 1024;
const MAX_MANIFEST: u64 = 1024 * 1024;
const MAX_IMAGE: u64 = 20 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Strict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub location: String,
    pub message: String,
}

impl Diagnostic {
    fn error(code: &'static str, location: impl Into<String>, message: impl ToString) -> Self {
        Self {
            severity: Severity::Error,
            code,
            location: location.into(),
            message: message.to_string(),
        }
    }

    fn warning(code: &'static str, location: impl Into<String>, message: impl ToString) -> Self {
        Self {
            severity: Severity::Warning,
            code,
            location: location.into(),
            message: message.to_string(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} [{}]: {}", self.code, self.location, self.message)
    }
}

impl std::error::Error for Diagnostic {}

impl From<io::Error> for Diagnostic {
    fn from(error: io::Error) -> Self {
        Self::error("io", "filesystem", error)
    }
}

pub type Result<T> = std::result::Result<T, Diagnostic>;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
}

impl Report {
    pub fn valid(&self) -> bool {
        !self
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    }

    pub fn from_error(error: Diagnostic) -> Self {
        Self {
            diagnostics: vec![error],
        }
    }
}

/// Cloning a lease keeps the entire immutable package snapshot alive.
/// The owner of a future run must retain a lease through actual termination,
/// not merely until a Stop acknowledgement.
#[derive(Clone, Debug)]
pub struct Workspace {
    inner: Arc<WorkspaceInner>,
}

#[derive(Debug)]
struct WorkspaceInner {
    dir: Option<TempDir>,
    // Keep the lock outside the directory: Windows can refuse deletion of a
    // directory containing an open file even when the file is shareable.
    _lock: fs::File,
    marker_path: PathBuf,
}

impl Drop for WorkspaceInner {
    fn drop(&mut self) {
        if let Some(dir) = self.dir.take()
            && dir.close().is_ok()
        {
            let _ = fs::remove_file(&self.marker_path);
        }
    }
}

impl Workspace {
    fn new() -> Result<Self> {
        let base = workspace_base()?;
        cleanup_abandoned(&base)?;
        let dir = tempfile::Builder::new()
            .prefix("example-")
            .tempdir_in(base)?;
        let marker_path = dir.path().with_extension("owner");
        let mut marker = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&marker_path)?;
        marker.lock()?;
        use std::io::Write;
        marker.write_all(b"orchestrator-example-workspace-v1\n")?;
        marker.sync_all()?;
        fs::create_dir(dir.path().join("package"))?;
        Ok(Self {
            inner: Arc::new(WorkspaceInner {
                dir: Some(dir),
                _lock: marker,
                marker_path,
            }),
        })
    }

    pub fn path(&self) -> PathBuf {
        self.inner
            .dir
            .as_ref()
            .expect("a leased workspace is alive")
            .path()
            .join("package")
    }
}

fn workspace_base() -> Result<PathBuf> {
    workspace_base_in(&std::env::temp_dir())
}

fn workspace_base_in(temp: &Path) -> Result<PathBuf> {
    #[cfg(windows)]
    resources::require_local_drive(temp)?;
    #[cfg(target_os = "linux")]
    let temp = {
        let parent = safe_io::Directory::open(temp)?;
        parent.ensure_trusted_hierarchy(true)?;
        parent.original().to_path_buf()
    };
    #[cfg(target_os = "linux")]
    let base = temp.join(format!(
        "orchestrator-example-workspaces-{}",
        rustix::process::geteuid().as_raw()
    ));
    #[cfg(not(target_os = "linux"))]
    let base = temp.join("orchestrator-example-workspaces");
    #[cfg(unix)]
    let result = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&base)
    };
    #[cfg(not(unix))]
    let result = fs::create_dir(&base);
    match result {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    package::check_no_links(&base)?;
    if !base.is_dir() {
        return Err(Diagnostic::error(
            "workspace",
            "workspace",
            "not a directory",
        ));
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;

        if fs::symlink_metadata(&base)?.uid() != rustix::process::geteuid().as_raw() {
            return Err(Diagnostic::error(
                "workspace",
                "workspace",
                "workspace directory must belong to the effective user",
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(&base)?.permissions().mode() & 0o077 != 0 {
            return Err(Diagnostic::error(
                "workspace",
                "workspace",
                "workspace directory must be private",
            ));
        }
    }
    #[cfg(target_os = "linux")]
    safe_io::Directory::open(&base)?.ensure_output_parent()?;
    Ok(base)
}

// Only recognized, unlocked, immediate child workspaces are eligible.
// An incomplete/unknown marker is never treated as evidence of ownership.
fn cleanup_abandoned(base: &Path) -> Result<()> {
    use std::io::Read;

    for entry in fs::read_dir(base)?.take(10_000) {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_name().to_string_lossy().starts_with("example-")
            || package::check_no_links(&path).is_err()
            || !path.is_dir()
        {
            continue;
        }
        let marker_path = path.with_extension("owner");
        if package::check_no_links(&marker_path).is_err() || !marker_path.is_file() {
            continue;
        }
        let Ok(mut marker) = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&marker_path)
        else {
            continue;
        };
        if marker.try_lock().is_err() {
            continue;
        }
        let mut contents = Vec::new();
        if (&mut marker).take(64).read_to_end(&mut contents).is_ok()
            && contents == b"orchestrator-example-workspace-v1\n"
        {
            // Retain the external marker lock while removing the workspace.
            // Do not remove a marker for a directory that could not be reaped.
            if fs::remove_dir_all(&path).is_ok() {
                let _ = fs::remove_file(&marker_path);
            }
        }
    }
    Ok(())
}

/// A validated snapshot. Keep this owner or its lease alive while consuming
/// the resolved Template. Public package operations never start a Worker.
#[derive(Debug)]
pub struct Example {
    workspace: Workspace,
    pub manifest: Manifest,
    pub document: Document,
    pub report: Report,
    template: crate::template::Template,
}

impl Example {
    pub fn open(source: &Path, mode: Mode) -> Result<Self> {
        let workspace = Workspace::new()?;
        package::snapshot(source, &workspace.path())?;
        let (manifest, document, template, report) = validate::validate(&workspace.path(), mode)?;
        Ok(Self {
            workspace,
            manifest,
            document,
            report,
            template,
        })
    }

    pub fn lease(&self) -> Workspace {
        self.workspace.clone()
    }

    pub fn template(&self) -> &crate::template::Template {
        &self.template
    }

    fn require_valid(&self) -> Result<()> {
        if let Some(error) = self
            .report
            .diagnostics
            .iter()
            .find(|diagnostic| diagnostic.severity == Severity::Error)
        {
            return Err(error.clone());
        }
        Ok(())
    }

    pub fn pack(&self, destination: &Path, overwrite: bool) -> Result<()> {
        self.require_valid()?;
        package::pack(&self.workspace.path(), destination, overwrite)
    }

    pub fn unpack(&self, destination: &Path) -> Result<()> {
        self.require_valid()?;
        package::publish_directory(&self.workspace.path(), destination)
    }

    pub fn extract_template(&self, destination: &Path) -> Result<()> {
        self.require_valid()?;
        resources::extract_template(&self.workspace.path(), destination)
    }
}

/// Validate without requiring an external Tool or hardware.
pub fn validate(source: &Path, mode: Mode) -> Report {
    match Example::open(source, mode) {
        Ok(example) => example.report,
        Err(error) => Report::from_error(error),
    }
}

/// Initialize an editable source directory with a valid empty Template.
pub fn init(destination: &Path, id: &str, title: &str) -> Result<()> {
    init_from_template(destination, id, title, None, false)
}

/// Initialize from an explicitly selected standalone Template. The import flag
/// is required when its known Send File fields name external dependencies.
pub fn init_from_template(
    destination: &Path,
    id: &str,
    title: &str,
    source: Option<&Path>,
    import_resources: bool,
) -> Result<()> {
    let workspace = Workspace::new()?;
    let root = workspace.path();
    let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
    let mut manifest = Manifest {
        version: 1,
        id: id.to_owned(),
        title: title.to_owned(),
        description: String::new(),
        category: String::new(),
        tags: Vec::new(),
        difficulty: model::Difficulty::Beginner,
        language: "en".into(),
        author: None,
        created_at: now.clone(),
        modified_at: now,
        cover: None,
        required_tools: Vec::new(),
    };
    let mut document = Document {
        version: 1,
        identities: Vec::new(),
        components: Vec::new(),
    };
    let mut template = serde_json::json!({
        "name": title,
        "tool_instances": [],
        "workflow": {
            "interaction": {
                "enabled": false,
                "max_active_command_status": 4096,
                "buffer": {"enabled": false, "mode": "fifo", "overflow_policy": "fail-run"}
            },
            "steps": []
        }
    });
    if let Some(source) = source {
        let mut bytes = Vec::new();
        package::copy_bounded(
            safe_io::open_regular(source)?,
            &mut bytes,
            MAX_JSON,
            "template.json",
        )?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|error| Diagnostic::error("json", "template.json", error))?;
        let sources = template_resource_sources(text)?;
        if !sources.is_empty() && !import_resources {
            return Err(Diagnostic::error(
                "import-confirmation-required",
                "template.json",
                format!(
                    "confirm import of these local files using --import-resources: {}",
                    sources.join(", ")
                ),
            ));
        }
        template = import_template_resources(text, &root)?;
        manifest.required_tools = validate::required_tools(&template).into_iter().collect();
        for (kind, prefix, targets) in [
            (
                model::IdentityKind::Step,
                "step",
                validate::step_ids(&template),
            ),
            (
                model::IdentityKind::Tool,
                "tool",
                validate::tool_ids(&template),
            ),
        ] {
            for (index, target) in targets.into_iter().enumerate() {
                document.identities.push(model::Identity {
                    id: format!("{prefix}-{}", index + 1),
                    kind,
                    target: Some(target),
                    deleted_target: None,
                });
            }
        }
    }
    package::write_json(&root.join("manifest.json"), &manifest)?;
    package::write_json(&root.join("document.json"), &document)?;
    package::write_json(&root.join("template.json"), &template)?;
    let (_, _, _, report) = validate::validate(&root, Mode::Strict)?;
    if let Some(error) = report
        .diagnostics
        .into_iter()
        .find(|diagnostic| diagnostic.severity == Severity::Error)
    {
        return Err(error);
    }
    package::publish_directory(&root, destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_requires_recognized_marker_and_exclusive_lock() {
        let base = tempfile::tempdir().unwrap();
        let stale = base.path().join("example-stale");
        let active = base.path().join("example-active");
        let unknown = base.path().join("example-unknown");
        for dir in [&stale, &active, &unknown] {
            fs::create_dir(dir).unwrap();
            fs::write(dir.join("payload"), b"payload").unwrap();
        }
        for dir in [&stale, &active] {
            fs::write(
                dir.with_extension("owner"),
                b"orchestrator-example-workspace-v1\n",
            )
            .unwrap();
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(active.with_extension("owner"))
            .unwrap();
        lock.lock().unwrap();
        cleanup_abandoned(base.path()).unwrap();
        assert!(!stale.exists());
        assert!(active.join("payload").is_file());
        assert!(unknown.join("payload").is_file());
        drop(lock);
        cleanup_abandoned(base.path()).unwrap();
        assert!(!active.exists());
        assert!(unknown.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn workspace_root_is_private_and_account_scoped() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let temp = tempfile::tempdir().unwrap();
        let uid = rustix::process::geteuid().as_raw();
        let other_uid = if uid == 0 { 1 } else { 0 };
        let legacy = temp.path().join("orchestrator-example-workspaces");
        let other = temp
            .path()
            .join(format!("orchestrator-example-workspaces-{other_uid}"));
        for root in [&legacy, &other] {
            let stale = root.join("example-stale");
            fs::create_dir_all(&stale).unwrap();
            fs::write(
                stale.with_extension("owner"),
                b"orchestrator-example-workspace-v1\n",
            )
            .unwrap();
        }

        let base = workspace_base_in(temp.path()).unwrap();
        assert_eq!(
            base,
            temp.path()
                .join(format!("orchestrator-example-workspaces-{uid}"))
        );
        let metadata = fs::metadata(&base).unwrap();
        assert_eq!(metadata.uid(), uid);
        assert_eq!(metadata.mode() & 0o777, 0o700);
        assert_eq!(workspace_base_in(temp.path()).unwrap(), base);
        cleanup_abandoned(&base).unwrap();
        assert!(legacy.join("example-stale").is_dir());
        assert!(other.join("example-stale").is_dir());

        fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(workspace_base_in(temp.path()).is_err());
        fs::remove_dir(&base).unwrap();
        std::os::unix::fs::symlink(&legacy, &base).unwrap();
        assert!(workspace_base_in(temp.path()).is_err());
        assert!(legacy.join("example-stale").is_dir());

        let shared = temp.path().join("shared");
        let private = shared.join("private");
        fs::create_dir_all(&private).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(workspace_base_in(&shared).is_err());
        assert!(workspace_base_in(&private).is_err());
        assert_eq!(fs::read_dir(&shared).unwrap().count(), 1);
        assert_eq!(fs::read_dir(&private).unwrap().count(), 0);

        // A trusted sticky temp directory is valid, both directly and as an
        // ancestor of a private temp directory.
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
        for parent in [&shared, &private] {
            let base = workspace_base_in(parent).unwrap();
            assert_eq!(fs::metadata(&base).unwrap().mode() & 0o777, 0o700);
            assert_eq!(workspace_base_in(parent).unwrap(), base);
            cleanup_abandoned(&base).unwrap();
        }
    }

    // Use a real child process and the production Workspace owner rather
    // than treating a synthetic unlocked marker as proof of crash recovery.
    #[test]
    #[ignore = "child process fixture for workspace crash recovery"]
    fn workspace_crash_fixture() {
        let ready = PathBuf::from(std::env::var_os("EXAMPLE_WORKSPACE_TEST_READY").unwrap());
        let workspace = Workspace::new().unwrap();
        let pending = ready.with_extension("tmp");
        fs::write(&pending, workspace.path().to_str().unwrap()).unwrap();
        fs::rename(pending, ready).unwrap();
        loop {
            std::thread::park();
        }
    }

    #[test]
    fn crashed_workspace_is_reclaimed_without_removing_active_workspace() {
        use std::{
            process::{Command, Stdio},
            time::{Duration, Instant},
        };

        let isolated = tempfile::tempdir().unwrap();
        let ready = isolated.path().join("ready");
        let base = workspace_base_in(isolated.path()).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "example::tests::workspace_crash_fixture",
            ])
            .env("EXAMPLE_WORKSPACE_TEST_READY", &ready)
            .env("TMPDIR", isolated.path())
            .env("TEMP", isolated.path())
            .env("TMP", isolated.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready.is_file() && Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let workspace = fs::read_to_string(&ready).map(PathBuf::from);
        let preserved = workspace.as_ref().is_ok_and(|path| {
            path.starts_with(&base) && cleanup_abandoned(&base).is_ok() && path.is_dir()
        });
        // Always reap the child before asserting the outcome, even if the
        // ready handshake or active-workspace check failed.
        let killed = child.kill();
        let status = child.wait().unwrap();
        assert!(killed.is_ok() && !status.success());
        assert!(preserved, "active workspace must survive cleanup");
        let workspace = workspace.unwrap();
        assert!(workspace.is_dir(), "forced exit must leave a workspace");
        let owner = workspace.parent().unwrap().with_extension("owner");
        cleanup_abandoned(&base).unwrap();
        assert!(!workspace.exists());
        assert!(!owner.exists());
    }
}
