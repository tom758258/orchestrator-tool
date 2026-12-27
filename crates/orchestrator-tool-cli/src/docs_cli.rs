use clap::Subcommand;
use orchestrator_tool::{VERSION, diagnostics};
use std::{
    collections::HashSet,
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
                "Cannot write {}: {error}. Incomplete export retained at {}\n",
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

// Claim each name exactly once, including subdirectories. Never delete a tree
// that may contain someone else's files after interruption or a collision.
fn populate(root: &Path) -> Result<(), (PathBuf, io::Error)> {
    let mut created = HashSet::new();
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
    for &(name, bytes) in FILES.iter().chain(&[
        ("examples/README.md", EXAMPLES),
        ("README.md", index.as_bytes()),
    ]) {
        let mut path = root.to_owned();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            if parts.peek().is_none() {
                File::create_new(&path)
                    .and_then(|mut file| file.write_all(bytes))
                    .map_err(|e| (path.clone(), e))?;
            } else if created.insert(path.clone()) {
                fs::create_dir(&path).map_err(|e| (path.clone(), e))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
