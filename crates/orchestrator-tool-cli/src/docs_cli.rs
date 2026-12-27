use clap::Subcommand;
use orchestrator_tool::{VERSION, diagnostics};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/offline_files.rs"));
const EXAMPLES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/examples.md"));

#[derive(Debug, Subcommand)]
pub enum Docs {
    /// Write the bundled Markdown, Example schemas and editable bilingual Examples.
    /// The parent must exist. Existing destinations are never overwritten.
    Export {
        /// New directory, relative to the current directory or absolute.
        new_dir: PathBuf,
    },
}

impl Docs {
    pub fn run(self) -> io::Result<ExitCode> {
        let Self::Export { new_dir } = self;
        let root = std::path::absolute(&new_dir)?;
        if let Err(error) = fs::create_dir(&root) {
            diagnostics::emit(&format!(
                "Cannot create new documentation directory {}: {error}\n",
                root.display()
            ));
            return Ok(ExitCode::FAILURE);
        }
        if let Err((path, error)) = populate(&root) {
            diagnostics::emit(&format!(
                "Cannot write {}: {error}. Export incomplete. Check for partial files at {}\n",
                path.display(),
                root.display()
            ));
            return Ok(ExitCode::FAILURE);
        }
        writeln!(
            io::stdout(),
            "Documentation exported to {}\nStart with {}",
            root.display(),
            root.join("README.md").display()
        )?;
        Ok(ExitCode::SUCCESS)
    }
}

// Keep each destination directory open. A name alone can be moved and reused
// while we are writing another branch of the export.
#[cfg(unix)]
fn directory(path: &Path, parent: Option<&File>) -> io::Result<File> {
    use nix::{
        fcntl::{AT_FDCWD, OFlag, openat},
        sys::stat::{Mode, mkdirat},
    };
    let flags = OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
    let fd = if let Some(parent) = parent {
        let name = path.file_name().unwrap();
        mkdirat(parent, name, Mode::from_bits_truncate(0o777))?;
        openat(parent, name, flags, Mode::empty())?
    } else {
        openat(AT_FDCWD, path, flags, Mode::empty())?
    };
    Ok(fd.into())
}

#[cfg(unix)]
fn new_file(parent: &File, path: &Path) -> io::Result<File> {
    use nix::{
        fcntl::{OFlag, openat},
        sys::stat::Mode,
    };
    let flags = OFlag::O_WRONLY | OFlag::O_CREAT | OFlag::O_EXCL | OFlag::O_CLOEXEC;
    Ok(openat(
        parent,
        path.file_name().unwrap(),
        flags,
        Mode::from_bits_truncate(0o666),
    )?
    .into())
}

#[cfg(windows)]
fn directory(path: &Path, parent: Option<&File>) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    if parent.is_some() {
        fs::create_dir(path)?;
    }
    // FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES, no delete sharing.
    // BACKUP_SEMANTICS | OPEN_REPARSE_POINT lets us reject junctions too.
    let file = File::options()
        .access_mode(0x81)
        .share_mode(3)
        .custom_flags(0x0220_0000)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("export directory replaced"));
    }
    Ok(file)
}

#[cfg(windows)]
fn new_file(_: &File, path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(1)
        .open(path)
}

type ExportResult<T> = Result<T, (PathBuf, io::Error)>;

struct Destination {
    directories: BTreeMap<PathBuf, File>,
    #[cfg(unix)]
    files: Vec<(PathBuf, fs::Metadata)>,
    // The open handles disallow replacement through completion.
    #[cfg(windows)]
    files: Vec<File>,
}

impl Destination {
    fn open(root: &Path) -> ExportResult<Self> {
        let dir = directory(root, None).map_err(|e| (root.to_owned(), e))?;
        Ok(Self {
            directories: BTreeMap::from([(root.to_owned(), dir)]),
            files: Vec::new(),
        })
    }

    fn write(&mut self, root: &Path, name: &str, bytes: &[u8]) -> ExportResult<()> {
        let mut path = root.to_owned();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let parent = &self.directories[path.parent().unwrap()];
            if parts.peek().is_none() {
                let mut file = new_file(parent, &path).map_err(|e| (path.clone(), e))?;
                file.write_all(bytes).map_err(|e| (path.clone(), e))?;
                #[cfg(unix)]
                self.files.push((
                    path.clone(),
                    file.metadata().map_err(|e| (path.clone(), e))?,
                ));
                #[cfg(windows)]
                self.files.push(file);
            } else if !self.directories.contains_key(&path) {
                let dir = directory(&path, Some(parent)).map_err(|e| (path.clone(), e))?;
                self.directories.insert(path.clone(), dir);
            }
        }
        Ok(())
    }

    fn finish(mut self, root: &Path, index: &[u8]) -> ExportResult<()> {
        // Windows handles prevent renames. Unix permits moving open objects,
        // so verify all names before publishing the index and before success.
        #[cfg(unix)]
        self.verify()?;
        self.write(root, "README.md", index)?;
        #[cfg(unix)]
        self.verify()?;
        Ok(())
    }

    #[cfg(unix)]
    fn verify(&self) -> ExportResult<()> {
        use std::os::unix::fs::MetadataExt;
        let check = |path: &PathBuf, expected: &fs::Metadata| {
            let actual = fs::symlink_metadata(path).map_err(|e| (path.clone(), e))?;
            if actual.dev() != expected.dev()
                || actual.ino() != expected.ino()
                || (expected.is_file() && actual.len() != expected.len())
            {
                return Err((path.clone(), io::Error::other("export destination changed")));
            }
            Ok(())
        };
        for (path, dir) in &self.directories {
            check(path, &dir.metadata().map_err(|e| (path.clone(), e))?)?;
        }
        for (path, metadata) in &self.files {
            check(path, metadata)?;
        }
        Ok(())
    }
}

fn populate(root: &Path) -> ExportResult<()> {
    let mut destination = Destination::open(root)?;
    let mut index = format!(
        "# Orchestrator Tool {VERSION} · Offline authoring / 離線開發

Start with the [agent guide](docs/agent-guide.md) or [繁體中文操作指南](docs/cli/USER_GUIDE.zh-TW.md).

- Template: copy a [sample](examples/README.md), edit the JSON, validate, then validate in Simulation mode. Only a run with tools needs the corresponding installed executables and local configuration.
- Example: initialize from your Template or copy a language edition, edit the lesson, validate strictly, pack, validate again and extract to a new path.

The bundled CLI suffices for offline authoring and validation. Links to source code, contributor documents, Desktop chapters, fixtures and external sites are supplementary repository references outside this kit.

## References

"
    );
    for (name, _) in FILES.iter().filter(|(name, _)| name.starts_with("docs/")) {
        index.push_str(&format!("- [{name}]({name})\n"));
    }
    for &(name, bytes) in FILES {
        destination.write(root, name, bytes)?;
    }
    destination.write(root, "examples/README.md", EXAMPLES)?;
    destination.finish(root, index.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_the_root_or_a_completed_directory_cannot_redirect_an_export() {
        for moved in ["", "docs"] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("kit");
            fs::create_dir(&root).unwrap();
            let mut dest = Destination::open(&root).unwrap();
            dest.write(&root, "docs/help.md", b"help").unwrap();
            let target = if moved.is_empty() {
                root.clone()
            } else {
                root.join(moved)
            };
            let saved = dir.path().join("saved");
            let renamed = fs::rename(&target, &saved);
            #[cfg(windows)]
            {
                assert!(renamed.is_err());
                dest.finish(&root, b"index").unwrap();
                assert_eq!(fs::read(root.join("docs/help.md")).unwrap(), b"help");
            }
            #[cfg(unix)]
            {
                renamed.unwrap();
                fs::create_dir(&target).unwrap();
                let sentinel = target.join("keep");
                fs::write(&sentinel, b"original").unwrap();
                dest.write(&root, "examples/sample.json", b"{}").unwrap();
                assert!(dest.finish(&root, b"index").is_err());
                assert!(!root.join("README.md").exists());
                assert!(!saved.join("README.md").exists());
                assert_eq!(fs::read(sentinel).unwrap(), b"original");
                assert_eq!(fs::read_dir(target).unwrap().count(), 1);
            }
        }
    }

    #[test]
    fn collision_after_writing_begins_preserves_other_files() {
        let dir = tempfile::tempdir().unwrap();
        let sentinel = dir.path().join("examples");
        fs::write(&sentinel, b"keep").unwrap();
        let (path, _) = populate(dir.path()).unwrap_err();
        assert_eq!(path, sentinel);
        assert_eq!(fs::read(sentinel).unwrap(), b"keep");
        assert!(dir.path().join("docs/agent-guide.md").is_file());
        assert!(!dir.path().join("README.md").exists());
    }
}
