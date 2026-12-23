//! Example packages, validation and owned resource snapshots.

pub mod editing;
mod html;
pub mod library;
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
pub use resources::{
    WorkspaceResources, import_template_resources, template_resource_sources, workspace_resources,
};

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
    #[serde(skip)]
    images: std::collections::BTreeSet<String>,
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
            ..Self::default()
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
    // Keep the validated root and Windows ancestor handles alive until cleanup.
    _base: safe_io::Directory,
}

impl WorkspaceInner {
    fn initialize(&mut self) -> Result<()> {
        use std::io::Write;

        self._lock.lock()?;
        self._lock
            .write_all(b"orchestrator-example-workspace-v1\n")?;
        self._lock.sync_all()?;
        let dir = self.dir.as_ref().expect("workspace directory is owned");
        fs::create_dir(dir.path().join("package"))?;
        Ok(())
    }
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
        #[cfg(windows)]
        let parent = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "LOCALAPPDATA must be absolute")
            })?;
        #[cfg(not(windows))]
        let parent = std::env::temp_dir();
        Self::new_in(&parent)
    }

    fn new_in(temp: &Path) -> Result<Self> {
        let base = workspace_base_in(temp)?;
        cleanup_abandoned(base.original())?;
        let dir = safe_io::private_tempdir(base.original(), "example-")?;
        safe_io::Directory::open(dir.path())?.ensure_private_workspace()?;
        let marker_path = dir.path().with_extension("owner");
        let marker = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&marker_path)?;
        // Own both objects before the next fallible operation. Ordinary errors
        // release the directory and its marker through the same Drop path.
        let mut inner = WorkspaceInner {
            dir: Some(dir),
            _lock: marker,
            marker_path,
            _base: base,
        };
        inner.initialize()?;
        Ok(Self {
            inner: Arc::new(inner),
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

fn workspace_base_in(temp: &Path) -> Result<safe_io::Directory> {
    #[cfg(windows)]
    resources::require_local_drive(temp)?;
    let parent = safe_io::Directory::open(temp)?;
    #[cfg(target_os = "linux")]
    parent.ensure_trusted_hierarchy(true)?;
    #[cfg(target_os = "linux")]
    let name = format!(
        "orchestrator-example-workspaces-{}",
        rustix::process::geteuid().as_raw()
    );
    #[cfg(not(target_os = "linux"))]
    let name = "orchestrator-tool-example-workspaces".to_owned();
    let base = parent.path().join(&name);
    #[cfg(unix)]
    let result = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&base)
    };
    #[cfg(not(unix))]
    let result = fs::create_dir(&base);
    let created = match result {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error.into()),
    };
    let checked = parent.child(std::ffi::OsStr::new(&name)).and_then(|base| {
        base.ensure_private_workspace()?;
        Ok(base)
    });
    if checked.is_err() && created {
        // Only remove the empty root created by this call, never an existing root.
        let _ = fs::remove_dir(&base);
    }
    checked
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
    source: Option<SourcePath>,
    saved_archive: Option<PathBuf>,
    mode: Mode,
    pub manifest: Manifest,
    pub document: Document,
    pub report: Report,
    template: crate::template::Template,
}

#[derive(Clone, Debug)]
enum SourcePath {
    Directory(PathBuf),
    Archive(PathBuf),
}

impl Example {
    pub fn open(source: &Path, mode: Mode) -> Result<Self> {
        let workspace = Workspace::new()?;
        let source = package::snapshot(source, &workspace.path())?;
        let mut example = Self::from_workspace(workspace, mode)?;
        example.source = Some(source);
        Ok(example)
    }

    /// Open embedded package bytes through the same validator as a file.
    pub fn open_archive(bytes: &[u8], mode: Mode) -> Result<Self> {
        let workspace = Workspace::new()?;
        let path = workspace.path();
        package::snapshot_archive(bytes, &path, path.parent().expect("workspace parent"))?;
        Self::from_workspace(workspace, mode)
    }

    pub fn export_html(&self, destination: &Path, overwrite: bool) -> Result<()> {
        self.require_valid()?;
        html::export(self, destination, overwrite)
    }

    pub fn has_execution_resources(&self) -> Result<bool> {
        self.require_valid()?;
        let root = self.workspace.path();
        let wire = resources::read_template_wire(&root)?;
        let (_, used) = resources::resolve(&root, &wire)?;
        Ok(!used.is_empty())
    }

    fn from_workspace(workspace: Workspace, mode: Mode) -> Result<Self> {
        let (manifest, document, template, report) = validate::validate(&workspace.path(), mode)?;
        Ok(Self {
            workspace,
            source: None,
            saved_archive: None,
            mode,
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
        package::pack(&self.workspace.path(), destination, overwrite, self.mode)
    }

    pub fn unpack(&self, destination: &Path) -> Result<()> {
        self.require_valid()?;
        package::publish_directory(&self.workspace.path(), destination)
    }

    /// Load only the Template. A caller must choose a permanent destination
    /// before installing a Template that refers to packaged execution files.
    pub fn standalone_template(&self, destination: Option<&Path>) -> Result<String> {
        self.require_valid()?;
        if let Some(destination) = destination {
            return resources::extract_template(&self.workspace.path(), destination);
        }
        if self.has_execution_resources()? {
            return Err(Diagnostic::error(
                "destination-required",
                "template.json",
                "choose a permanent location for the Template and its execution resources",
            ));
        }
        self.template
            .to_json_string()
            .map_err(|e| Diagnostic::error("template", "template.json", e))
    }

    pub fn extract_template(&self, destination: &Path) -> Result<()> {
        self.require_valid()?;
        resources::extract_template(&self.workspace.path(), destination).map(drop)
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
    let mut bytes = Vec::new();
    let text = if let Some(source) = source {
        package::copy_bounded(
            safe_io::open_regular(source)?,
            &mut bytes,
            MAX_JSON,
            "template.json",
        )?;
        Some(
            std::str::from_utf8(&bytes)
                .map_err(|error| Diagnostic::error("json", "template.json", error))?,
        )
    } else {
        None
    };
    let workspace = initialize(id, title, text, import_resources)?;
    package::publish_directory(&workspace.path(), destination)
}

fn initialize(
    id: &str,
    title: &str,
    source: Option<&str>,
    import_resources: bool,
) -> Result<Workspace> {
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
    if let Some(text) = source {
        let sources = template_resource_sources(text)?;
        if !sources.is_empty() && !import_resources {
            return Err(Diagnostic::error(
                "import-confirmation-required",
                "template.json",
                format!(
                    "confirm import of these files using --import-resources: {}",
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
    Ok(workspace)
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
        // Parallel tests may spawn a child that briefly inherits the file
        // descriptor on Unix. Closing only our handle need not release its lock.
        lock.unlock().unwrap();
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
            base.original(),
            temp.path()
                .join(format!("orchestrator-example-workspaces-{uid}"))
        );
        let metadata = fs::metadata(base.original()).unwrap();
        assert_eq!(metadata.uid(), uid);
        assert_eq!(metadata.mode() & 0o777, 0o700);
        assert_eq!(
            workspace_base_in(temp.path()).unwrap().original(),
            base.original()
        );
        cleanup_abandoned(base.original()).unwrap();
        assert!(legacy.join("example-stale").is_dir());
        assert!(other.join("example-stale").is_dir());

        let base_path = base.original().to_path_buf();
        drop(base);
        fs::set_permissions(&base_path, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(workspace_base_in(temp.path()).is_err());
        fs::remove_dir(&base_path).unwrap();
        std::os::unix::fs::symlink(&legacy, &base_path).unwrap();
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
            assert_eq!(fs::metadata(base.original()).unwrap().mode() & 0o777, 0o700);
            assert_eq!(
                workspace_base_in(parent).unwrap().original(),
                base.original()
            );
            let workspace = Workspace::new_in(parent).unwrap();
            let path = workspace.path();
            assert_eq!(
                fs::metadata(path.parent().unwrap()).unwrap().mode() & 0o077,
                0
            );
            drop(workspace);
            assert!(!path.exists());
            cleanup_abandoned(base.original()).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn workspace_parent_is_checked_before_creation() {
        use std::process::Command;

        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside");
        let link = temp.path().join("junction");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("sentinel"), b"unchanged").unwrap();
        let output = Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(workspace_base_in(&link).is_err());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read(outside.join("sentinel")).unwrap(), b"unchanged");
        fs::remove_dir(link).unwrap();

        // Use the profile directory's native permissions, not an account allowlist.
        let profile = temp.path().join("profile");
        fs::create_dir(&profile).unwrap();
        let output = Command::new("icacls")
            .arg(&profile)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(RX)"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let workspace = Workspace::new_in(&profile).unwrap();
        let path = workspace.path();
        assert!(path.starts_with(&profile));
        assert!(path.is_dir());
        drop(workspace);
        assert!(!path.exists());
    }

    #[test]
    fn workspace_construction_failure_reclaims_owned_marker() {
        let temp = tempfile::tempdir().unwrap();
        let base = workspace_base_in(temp.path()).unwrap();
        let dir = safe_io::private_tempdir(base.original(), "example-").unwrap();
        let path = dir.path().to_path_buf();
        let marker_path = path.with_extension("owner");
        let marker = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&marker_path)
            .unwrap();
        // The final package mkdir must fail after the owner marker is created.
        fs::write(path.join("package"), b"conflict").unwrap();
        let mut inner = WorkspaceInner {
            dir: Some(dir),
            _lock: marker,
            marker_path: marker_path.clone(),
            _base: base,
        };
        assert!(inner.initialize().is_err());
        drop(inner);
        assert!(!path.exists());
        assert!(!marker_path.exists());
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
        #[cfg(windows)]
        let temp = {
            // Simulate a TEMP with extra inherited ACLs, without changing
            // the actual user's TEMP or changing the process environment.
            let temp = isolated.path().join("temp");
            fs::create_dir(&temp).unwrap();
            let output = Command::new("icacls")
                .arg(&temp)
                .args(["/grant", "*S-1-1-0:(OI)(CI)(M)"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            temp
        };
        #[cfg(not(windows))]
        let temp = isolated.path().to_path_buf();
        let base = workspace_base_in(isolated.path()).unwrap();
        let executable = std::env::current_exe().unwrap();
        #[cfg(target_os = "linux")]
        let mut command = {
            // Exercise the actual workspace constructor with a permissive
            // umask without changing the parallel test process's umask.
            let mut command = Command::new("sh");
            command
                .args(["-c", "umask 000; exec \"$@\"", "sh"])
                .arg(&executable);
            command
        };
        #[cfg(not(target_os = "linux"))]
        let mut command = Command::new(&executable);
        let mut child = command
            .args([
                "--ignored",
                "--exact",
                "example::tests::workspace_crash_fixture",
            ])
            .env("EXAMPLE_WORKSPACE_TEST_READY", &ready)
            .env("LOCALAPPDATA", isolated.path())
            .env("TMPDIR", &temp)
            .env("TEMP", &temp)
            .env("TMP", &temp)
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
            #[cfg(target_os = "linux")]
            {
                use std::os::unix::fs::PermissionsExt;

                if !path.parent().is_some_and(|directory| {
                    fs::metadata(directory)
                        .is_ok_and(|metadata| metadata.permissions().mode() & 0o077 == 0)
                }) {
                    return false;
                }
            }
            path.starts_with(base.original())
                && cleanup_abandoned(base.original()).is_ok()
                && path.is_dir()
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
        cleanup_abandoned(base.original()).unwrap();
        assert!(!workspace.exists());
        assert!(!owner.exists());
        #[cfg(windows)]
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
    }
}
