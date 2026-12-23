//! Read-only discovery of packaged Examples. Opening a result still uses Example::open.

use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

use super::{Diagnostic, Manifest, package, safe_io};

const MAX_DEPTH: usize = 32;
const MAX_ENTRIES: usize = 25_000;
const MAX_PACKAGES: usize = 1_000;
const MAX_METADATA: u64 = 16 * 1024 * 1024;
const MAX_WARNINGS: usize = 50;

#[derive(Serialize)]
pub struct Entry {
    pub path: PathBuf,
    pub manifest: Manifest,
}

#[derive(Default, Serialize)]
pub struct Scan {
    pub entries: Vec<Entry>,
    pub warnings: Vec<String>,
    pub warning_count: usize,
    pub skipped_links: usize,
    pub limited: bool,
    pub cancelled: bool,
}

impl Scan {
    fn warn(&mut self, error: impl ToString) {
        self.warning_count += 1;
        if self.warnings.len() < MAX_WARNINGS {
            self.warnings.push(error.to_string());
        }
    }
}

pub fn scan(source: &Path, cancelled: impl Fn() -> bool) -> Scan {
    let mut scanner = Scanner {
        result: Scan::default(),
        visited: 0,
        packages: 0,
        metadata: 0,
        cancelled,
    };
    match safe_io::Directory::open(source) {
        Ok(directory) => scanner.walk(&directory, 0),
        Err(error) => scanner.result.warn(error),
    }
    scanner.result.cancelled |= (scanner.cancelled)();
    scanner.result.entries.sort_by(|a, b| {
        a.manifest
            .title
            .cmp(&b.manifest.title)
            .then(a.path.cmp(&b.path))
    });
    scanner.result
}

struct Scanner<F> {
    result: Scan,
    visited: usize,
    packages: usize,
    metadata: u64,
    cancelled: F,
}

impl<F: Fn() -> bool> Scanner<F> {
    fn walk(&mut self, directory: &safe_io::Directory, depth: usize) {
        let entries = match fs::read_dir(directory.path()) {
            Ok(entries) => entries,
            Err(error) => {
                self.result.warn(Diagnostic::error(
                    "library-directory",
                    directory.original().display().to_string(),
                    error,
                ));
                return;
            }
        };
        for item in entries {
            if (self.cancelled)() {
                self.result.cancelled = true;
                return;
            }
            if self.visited >= MAX_ENTRIES
                || self.packages >= MAX_PACKAGES
                || self.metadata >= MAX_METADATA
            {
                self.result.limited = true;
                return;
            }
            self.visited += 1;
            let result = item.and_then(|entry| {
                let kind = entry.file_type()?;
                #[cfg(windows)]
                let linked = safe_io::is_reparse_point(&entry.metadata()?);
                #[cfg(not(windows))]
                let linked = kind.is_symlink();
                Ok((entry.file_name(), kind, linked))
            });
            let (name, kind, linked) = match result {
                Ok(value) => value,
                Err(error) => {
                    self.result.warn(error);
                    continue;
                }
            };
            if linked {
                self.result.skipped_links += 1;
                continue;
            }
            if kind.is_dir() {
                if depth >= MAX_DEPTH {
                    self.result.limited = true;
                } else {
                    match directory.child(&name) {
                        Ok(child) => self.walk(&child, depth + 1),
                        Err(error) => self.result.warn(error),
                    }
                }
            } else if kind.is_file()
                && Path::new(&name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("example"))
            {
                self.packages += 1;
                let path = directory.original().join(&name);
                if path.to_str().is_none() {
                    self.result.warn(Diagnostic::error(
                        "library-package",
                        path.display().to_string(),
                        "Example path must be UTF-8",
                    ));
                    continue;
                }
                match directory
                    .open_file(&name)
                    .and_then(package::archive_manifest)
                {
                    Ok((manifest, size)) if self.metadata + size <= MAX_METADATA => {
                        self.metadata += size;
                        self.result.entries.push(Entry { path, manifest });
                    }
                    Ok(_) => {
                        self.metadata = MAX_METADATA;
                        self.result.limited = true;
                    }
                    Err(error) => self.result.warn(Diagnostic::error(
                        "library-package",
                        path.display().to_string(),
                        error,
                    )),
                }
            }
        }
    }
}

/// Normalize an explicitly selected source without following symlinks.
pub fn source_path(source: &Path) -> super::Result<PathBuf> {
    let directory = safe_io::Directory::open(source)?;
    let path = fs::canonicalize(directory.original())?;
    directory.ensure_current()?;
    #[cfg(windows)]
    {
        // Use ordinary Win32 spelling for the dialog and Explorer.
        let Some(text) = path.to_str() else {
            return Ok(path);
        };
        if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
            return Ok(PathBuf::from(format!(r"\\{unc}")));
        }
        Ok(text
            .strip_prefix(r"\\?\")
            .map(PathBuf::from)
            .unwrap_or(path))
    }
    #[cfg(not(windows))]
    Ok(path)
}
