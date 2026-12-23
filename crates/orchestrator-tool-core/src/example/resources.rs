use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
};

use serde_json::Value;

use crate::{adapters::serial::send_file_path_errors, template::Template};

use super::{Diagnostic, MAX_FILE, MAX_TOTAL, Result, package, safe_io};

fn resource_error(location: &str, message: impl ToString) -> Diagnostic {
    Diagnostic::error("resource", location, message)
}

pub(super) fn template_from_text(text: &str) -> Result<Template> {
    Template::from_json_str(text)
        .map_err(|error| Diagnostic::error("template", "template.json", error))
}

pub(super) fn template_wire(text: &str) -> Result<Value> {
    // Validate the original wire first (including duplicate fields), then
    // derive every Example projection from the parsed Template. Serde can
    // accept positional structs that a raw JSON object walker cannot see.
    // The existing Template serializer supplies the canonical object shape.
    let template = template_from_text(text)?;
    let json = template
        .to_json_string()
        .map_err(|error| Diagnostic::error("template", "template.json", error))?;
    serde_json::from_str(&json).map_err(|error| Diagnostic::error("json", "template.json", error))
}

pub(super) fn read_template_wire(root: &Path) -> Result<Value> {
    let name = "template.json";
    let mut bytes = Vec::new();
    package::copy_bounded(
        safe_io::open_regular(&root.join(name))?,
        &mut bytes,
        super::MAX_JSON,
        name,
    )?;
    let text =
        std::str::from_utf8(&bytes).map_err(|error| Diagnostic::error("json", name, error))?;
    template_wire(text)
}

// Only known execution fields. In particular, arbitrary JSON strings and
// Scopes output paths are not interpreted as input dependencies.
pub(super) fn visit_paths(
    wire: &mut Value,
    mut visit: impl FnMut(&str, &str, &mut Value) -> Result<()>,
) -> Result<()> {
    let mut serial_targets = BTreeSet::new();
    let instances = wire["tool_instances"]
        .as_array()
        .ok_or_else(|| resource_error("template.json", "missing tool_instances"))?;
    for instance in instances {
        let tool = instance["tool"]
            .as_str()
            .ok_or_else(|| resource_error("template.json", "missing Tool type"))?;
        let id = instance["id"]
            .as_str()
            .ok_or_else(|| resource_error("template.json", "missing Tool ID"))?;
        if tool == "serial" {
            serial_targets.insert(id.to_owned());
        }
    }

    fn steps(
        nodes: &mut Value,
        serial_targets: &BTreeSet<String>,
        visit: &mut impl FnMut(&str, &str, &mut Value) -> Result<()>,
    ) -> Result<()> {
        let nodes = nodes
            .as_array_mut()
            .ok_or_else(|| resource_error("template.json", "invalid steps"))?;
        for step in nodes {
            let id = step["id"].as_str().unwrap_or("").to_owned();
            let location = format!("template.json/step/{id}");
            match step["type"].as_str() {
                Some("tool-action")
                    if step["action"] == "send-file"
                        && step["target"]
                            .as_str()
                            .is_some_and(|target| serial_targets.contains(target)) =>
                {
                    let path = step
                        .pointer_mut("/arguments/path")
                        .ok_or_else(|| resource_error(&location, "missing Send File path"))?;
                    visit("FG", &location, path)?;
                }
                Some("bg-interaction")
                    if step["operation"]["kind"] == "command"
                        && step["operation"]["command"] == "serial-send-file" =>
                {
                    let path = step
                        .pointer_mut("/operation/arguments/path")
                        .ok_or_else(|| resource_error(&location, "missing Send File path"))?;
                    visit("BG", &location, path)?;
                }
                Some("for" | "while" | "if") => {
                    let branches: &[&str] = if step["type"] == "if" {
                        &["then_steps", "else_steps"]
                    } else {
                        &["steps"]
                    };
                    for branch in branches {
                        let body = step
                            .get_mut(*branch)
                            .ok_or_else(|| resource_error(&location, "missing step body"))?;
                        steps(body, serial_targets, visit)?;
                    }
                }
                Some(_) => {}
                None => return Err(resource_error(&location, "missing step type")),
            }
        }
        Ok(())
    }

    let nodes = wire
        .pointer_mut("/workflow/steps")
        .ok_or_else(|| resource_error("template.json/workflow", "missing steps"))?;
    steps(nodes, &serial_targets, &mut visit)
}

pub(super) fn package_path(root: &Path, key: &str) -> Result<PathBuf> {
    package::key(key, false)?;
    if !key.starts_with("assets/") && !key.starts_with("resources/") {
        return Err(resource_error(
            key,
            "expected assets/ or resources/ reference",
        ));
    }
    // Package keys are exact names, independent of the host filesystem's
    // case folding. Check each segment before following it.
    let mut path = root.to_path_buf();
    package::check_no_links(&path).map_err(|error| resource_error(key, error))?;
    for segment in key.split('/') {
        let mut found = false;
        for entry in fs::read_dir(&path).map_err(|error| resource_error(key, error))? {
            let entry = entry.map_err(|error| resource_error(key, error))?;
            if entry.file_name().to_str() == Some(segment) {
                found = true;
                break;
            }
        }
        if !found {
            return Err(resource_error(
                key,
                "package key does not match an existing entry",
            ));
        }
        path.push(segment);
        package::check_no_links(&path).map_err(|error| resource_error(key, error))?;
    }
    let canonical = fs::canonicalize(&path).map_err(|error| resource_error(key, error))?;
    let canonical_root = fs::canonicalize(root)?;
    if !canonical.starts_with(canonical_root)
        || !safe_io::open_regular(&path)?.metadata()?.is_file()
    {
        return Err(resource_error(key, "not a contained regular file"));
    }
    Ok(canonical)
}

// A drive letter is only a path syntax: mapped network drives have one too.
// GetDriveTypeW returns DRIVE_REMOVABLE (2), DRIVE_FIXED (3),
// DRIVE_CDROM (5), or DRIVE_RAMDISK (6) for known local volumes.
#[cfg(windows)]
fn check_local_drive_type(path: &Path, drive_type: u32) -> Result<()> {
    if !matches!(drive_type, 2 | 3 | 5 | 6) {
        return Err(resource_error(
            &path.display().to_string(),
            "resource requires a known local drive",
        ));
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn require_local_drive(path: &Path) -> Result<()> {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    let absolute = std::path::absolute(path)?;
    let drive = match absolute.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => Some(drive),
            _ => None,
        },
        _ => None,
    };
    let Some(drive) = drive.filter(|_| absolute.is_absolute()) else {
        return Err(resource_error(
            &path.display().to_string(),
            "resource requires an absolute drive-local path",
        ));
    };
    let root = [u16::from(drive), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: root is a NUL-terminated UTF-16 drive root, including the
    // trailing backslash required by GetDriveTypeW.
    let drive_type = unsafe { GetDriveTypeW(root.as_ptr()) };
    check_local_drive_type(path, drive_type)
}

pub(super) fn worker_path(root: &Path, key: &str) -> Result<String> {
    if !key.starts_with("resources/") {
        return Err(resource_error(key, "Send File must reference resources/"));
    }
    #[cfg(windows)]
    require_local_drive(root)?;
    let canonical = package_path(root, key)?;
    if fs::metadata(&canonical)?.len() == 0 {
        return Err(resource_error(key, "Send File resource is empty"));
    }

    #[cfg(windows)]
    let candidate = {
        use std::path::{Component, Prefix};
        let mut components = canonical.components();
        let Some(Component::Prefix(prefix)) = components.next() else {
            return Err(resource_error(key, "missing drive prefix"));
        };
        let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else {
            return Err(resource_error(key, "resource must be drive-local"));
        };
        let mut path = PathBuf::from(format!("{}:\\", char::from(drive)));
        for component in components {
            match component {
                Component::RootDir => {}
                Component::Normal(name) => path.push(name),
                _ => return Err(resource_error(key, "invalid Worker path")),
            }
        }
        path
    };
    #[cfg(not(windows))]
    let candidate = canonical.clone();

    #[cfg(windows)]
    require_local_drive(&candidate)?;

    // Removing a Windows extended prefix alone does not establish safety.
    // Recheck both the candidate namespace and the resolved destination.
    package::check_no_links(&candidate)?;
    if fs::canonicalize(&candidate)? != canonical {
        return Err(resource_error(key, "Worker path resolves to another file"));
    }
    let value = candidate
        .to_str()
        .ok_or_else(|| resource_error(key, "Worker path must be UTF-8"))?;
    if !candidate.is_absolute() || value.starts_with("\\\\") {
        return Err(resource_error(
            key,
            "Worker path must be absolute and local",
        ));
    }
    Ok(value.to_owned())
}

pub(super) fn resolve(root: &Path, wire: &Value) -> Result<(Template, BTreeSet<String>)> {
    let mut wire = wire.clone();
    let mut used = BTreeSet::new();
    visit_paths(&mut wire, |_, location, value| {
        let key = value
            .as_str()
            .ok_or_else(|| resource_error(location, "Send File path must be a string"))?
            .to_owned();
        let path = worker_path(root, &key).map_err(|error| resource_error(location, error))?;
        used.insert(key);
        *value = Value::String(path);
        Ok(())
    })?;
    let template = template_from_text(&wire.to_string())?;
    let errors = send_file_path_errors(&template);
    if !errors.is_empty() {
        return Err(resource_error("template.json", errors.join("; ")));
    }
    Ok((template, used))
}

/// List only the explicitly supported Send File dependencies of a standalone
/// Template. The caller can present this list before confirming an import.
pub fn template_resource_sources(template_json: &str) -> Result<Vec<String>> {
    resource_sources(&mut template_wire(template_json)?)
}

fn resource_sources(wire: &mut Value) -> Result<Vec<String>> {
    let mut sources = BTreeSet::new();
    visit_paths(wire, |_, location, value| {
        let path = value
            .as_str()
            .ok_or_else(|| resource_error(location, "Send File path must be a string"))?;
        sources.insert(path.to_owned());
        Ok(())
    })?;
    Ok(sources.into_iter().collect())
}

// Import sources may use mapped drives, but not UNC or device namespaces.
// Windows also parses forward- and mixed-slash UNC paths as absolute.
pub(super) fn validate_import_path(source: &str) -> Result<()> {
    let path = Path::new(source);
    let valid = path.is_absolute() && !source.starts_with("\\\\");
    #[cfg(windows)]
    let valid = valid && {
        use std::path::{Component, Prefix};

        if let Some(Component::Prefix(prefix)) = path.components().next() {
            matches!(prefix.kind(), Prefix::Disk(_))
        } else {
            false
        }
    };
    if !valid {
        return Err(resource_error(
            source,
            "Send File import requires an ordinary absolute path",
        ));
    }
    Ok(())
}

/// Import approved file dependencies into a new, caller-owned package
/// directory. A failed import removes only the newly created resources folder.
pub fn import_template_resources(template_json: &str, root: &Path) -> Result<Value> {
    let mut wire = template_wire(template_json)?;
    let sources = resource_sources(&mut wire)?;
    if sources.is_empty() {
        return Ok(wire);
    }
    for source in &sources {
        validate_import_path(source)?;
    }
    #[cfg(windows)]
    require_local_drive(root)?;
    let parent = safe_io::Directory::open(root)?;
    parent.ensure_output_parent()?;
    let resource_dir = parent.original().join("resources");
    fs::create_dir(&resource_dir)?;
    let result = (|| {
        let mut mapping = BTreeMap::new();
        let mut total = 0;
        for (index, source) in sources.iter().enumerate() {
            let path = Path::new(source);
            if index >= super::MAX_FILES - 4 {
                return Err(resource_error(source, "too many resources"));
            }
            let basename = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("resource");
            let portable: String = basename
                .chars()
                .take(60)
                .map(|character| {
                    if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.') {
                        character
                    } else {
                        '_'
                    }
                })
                .collect();
            let key = format!(
                "resources/file-{:04}-{}",
                index + 1,
                portable.trim_end_matches('.')
            );
            let destination = root.join(&key);
            package::copy_file(path, &destination, MAX_FILE.min(MAX_TOTAL - total))?;
            let size = fs::metadata(destination)?.len();
            if size == 0 {
                return Err(resource_error(source, "Send File resource is empty"));
            }
            total += size;
            mapping.insert(source.clone(), key);
        }
        visit_paths(&mut wire, |_, location, value| {
            let key = value
                .as_str()
                .and_then(|source| mapping.get(source))
                .ok_or_else(|| resource_error(location, "missing approved import"))?;
            *value = Value::String(key.clone());
            Ok(())
        })?;
        resolve(root, &wire)?;
        Ok(wire)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(resource_dir);
    }
    result
}

/// Whether a Workflow still depends on execution files inside an Example
/// workspace, and whether those files are still usable. Closing must fail
/// closed: a source that cannot be proven independent of the workspace is
/// treated as a dependency, never as no dependency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceResources {
    /// No source refers into the workspace.
    Independent,
    /// A source refers into the workspace and is a readable regular file.
    Present,
    /// A source refers into the workspace but is missing, not a regular
    /// file, or unreadable, so it cannot be preserved by saving.
    Unavailable,
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

/// Resolve as much of `path` as the filesystem still allows: canonicalize
/// the longest existing ancestor and append the remaining components, so a
/// deleted file behind a directory alias still resolves into the workspace
/// it belonged to. A final symlink is followed through its target text,
/// which also covers a broken link pointing into the workspace.
fn resolved_candidate(path: &Path, depth: usize) -> Option<PathBuf> {
    if depth > 16 {
        return None;
    }
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
        && let Ok(target) = fs::read_link(path)
    {
        let target = if target.is_absolute() {
            target
        } else {
            path.parent()?.join(target)
        };
        return resolved_candidate(&normalize_lexical(&target), depth + 1);
    }
    let mut ancestor = path;
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    loop {
        if let Ok(canonical) = fs::canonicalize(ancestor) {
            let mut resolved = canonical;
            for part in suffix.iter().rev() {
                resolved.push(part);
            }
            return Some(normalize_lexical(&resolved));
        }
        suffix.push(ancestor.file_name()?.to_os_string());
        ancestor = ancestor.parent()?;
    }
}

fn refers_into_workspace(path: &Path, workspace: &Path, canonical_workspace: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    let lexical = normalize_lexical(path);
    if lexical.starts_with(workspace) || lexical.starts_with(canonical_workspace) {
        return true;
    }
    resolved_candidate(path, 0).is_some_and(|resolved| resolved.starts_with(canonical_workspace))
}

pub fn workspace_resources(workspace: &Path, sources: &[String]) -> WorkspaceResources {
    let canonical_workspace =
        fs::canonicalize(workspace).unwrap_or_else(|_| normalize_lexical(workspace));
    let mut state = WorkspaceResources::Independent;
    for source in sources {
        let path = Path::new(source);
        if !refers_into_workspace(path, workspace, &canonical_workspace) {
            continue;
        }
        let usable = fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
            && fs::File::open(path).is_ok();
        if usable {
            if state == WorkspaceResources::Independent {
                state = WorkspaceResources::Present;
            }
        } else {
            return WorkspaceResources::Unavailable;
        }
    }
    state
}

pub(super) fn extract_template(root: &Path, destination: &Path) -> Result<String> {
    let wire = read_template_wire(root)?;
    let (_, used) = resolve(root, &wire)?;
    #[cfg(windows)]
    if !used.is_empty() {
        require_local_drive(destination)?;
    }
    let (parent, name) = safe_io::destination(destination)?;
    // Unique new permanent resource directory. No existing resource is ever
    // replaced. The JSON file is the transaction's commit point.
    let resource_dir = safe_io::Staging::new(&parent, "example-resources-")?;
    let permanent = resource_dir.directory();
    for key in &used {
        package::copy_file(
            &package_path(root, key)?,
            &permanent.path().join(key),
            MAX_FILE,
        )?;
    }
    parent.ensure_output_parent()?;
    permanent.ensure_current()?;
    let (template, _) = resolve(permanent.original(), &wire)?;
    let json = template
        .to_json_string()
        .map_err(|error| Diagnostic::error("template", "template.json", error))?;
    let mut staging = tempfile::NamedTempFile::new_in(permanent.path())?;
    staging.write_all(json.as_bytes())?;
    staging.write_all(b"\n")?;
    staging.as_file().sync_all()?;
    resource_dir.publish_file(&parent, &name, staging, false)?;
    if !used.is_empty() {
        resource_dir.keep();
    }
    Ok(json)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn worker_drive_type_must_be_known_and_local() {
        let path = Path::new(r"Z:\data\command.bin");
        for kind in [2, 3, 5, 6] {
            assert!(check_local_drive_type(path, kind).is_ok(), "{kind}");
        }
        // DRIVE_UNKNOWN, DRIVE_NO_ROOT_DIR, DRIVE_REMOTE and unknown values.
        for kind in [0, 1, 4, 7, u32::MAX] {
            let error = check_local_drive_type(path, kind).unwrap_err();
            assert_eq!(error.code, "resource");
        }
        let local = tempfile::tempdir().unwrap();
        require_local_drive(local.path()).unwrap();
        require_local_drive(&fs::canonicalize(local.path()).unwrap()).unwrap();
    }

    #[test]
    fn import_requires_an_absolute_drive_prefix_before_io() {
        for source in [
            r"C:\data\command.bin",
            "C:/data/command.bin",
            r"Z:\data\command.bin",
        ] {
            assert!(validate_import_path(source).is_ok(), "{source}");
        }
        // This check is pure: a regression must not attempt a network lookup.
        for source in [
            r"\\server\share\command.bin",
            "//server/share/command.bin",
            r"/\server/share/command.bin",
            r"\\?\UNC\server\share\command.bin",
            r"\\.\C:\command.bin",
            r"\\?\C:\command.bin",
            r"C:command.bin",
            r"\command.bin",
        ] {
            let error = validate_import_path(source).unwrap_err();
            assert_eq!(error.code, "resource");
            assert_eq!(error.location, source);
        }
    }
}

#[cfg(test)]
mod workspace_resource_tests {
    use super::*;

    fn workspace_with_resource() -> (tempfile::TempDir, PathBuf) {
        let workspace = tempfile::tempdir().unwrap();
        let resources = workspace.path().join("resources");
        fs::create_dir(&resources).unwrap();
        let file = resources.join("command.bin");
        fs::write(&file, b"AB\r\n").unwrap();
        (workspace, file)
    }

    fn state(workspace: &Path, sources: &[&Path]) -> WorkspaceResources {
        let sources: Vec<String> = sources
            .iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .collect();
        workspace_resources(workspace, &sources)
    }

    #[test]
    fn present_missing_and_independent_sources_are_distinguished() {
        let (workspace, file) = workspace_with_resource();
        assert_eq!(
            state(workspace.path(), &[&file]),
            WorkspaceResources::Present
        );
        // A deleted staged file is still a dependency, never independence.
        fs::remove_file(&file).unwrap();
        assert_eq!(
            state(workspace.path(), &[&file]),
            WorkspaceResources::Unavailable
        );
        // A directory where the file was is equally unusable.
        fs::create_dir(&file).unwrap();
        assert_eq!(
            state(workspace.path(), &[&file]),
            WorkspaceResources::Unavailable
        );
        let outside = workspace.path().parent().unwrap().join("elsewhere.bin");
        assert_eq!(
            state(workspace.path(), &[&outside]),
            WorkspaceResources::Independent
        );
        assert_eq!(
            workspace_resources(workspace.path(), &[]),
            WorkspaceResources::Independent
        );
        assert_eq!(
            workspace_resources(workspace.path(), &["resources/command.bin".into()]),
            WorkspaceResources::Independent
        );
    }

    #[cfg(unix)]
    #[test]
    fn aliases_and_broken_links_into_the_workspace_stay_dependencies() {
        let (workspace, file) = workspace_with_resource();
        let outside = tempfile::tempdir().unwrap();
        // Directory alias: the file is reached through a link to the
        // workspace, then deleted behind that alias.
        let alias_dir = outside.path().join("alias");
        std::os::unix::fs::symlink(workspace.path(), &alias_dir).unwrap();
        let via_alias = alias_dir.join("resources/command.bin");
        assert_eq!(
            state(workspace.path(), &[&via_alias]),
            WorkspaceResources::Present
        );
        fs::remove_file(&file).unwrap();
        assert_eq!(
            state(workspace.path(), &[&via_alias]),
            WorkspaceResources::Unavailable
        );
        // Broken link outside pointing at the deleted staged file.
        let broken = outside.path().join("broken.bin");
        std::os::unix::fs::symlink(&file, &broken).unwrap();
        assert_eq!(
            state(workspace.path(), &[&broken]),
            WorkspaceResources::Unavailable
        );
        // A link inside the workspace pointing out still names a path that
        // disappears with the workspace.
        let external = outside.path().join("external.bin");
        fs::write(&external, b"data").unwrap();
        let inside_link = workspace.path().join("resources/link.bin");
        std::os::unix::fs::symlink(&external, &inside_link).unwrap();
        assert_eq!(
            state(workspace.path(), &[&inside_link]),
            WorkspaceResources::Present
        );
        // Dot-segment alias of the deleted file.
        let dotted = workspace.path().join("resources/./command.bin");
        assert_eq!(
            state(workspace.path(), &[&dotted]),
            WorkspaceResources::Unavailable
        );
    }
}
