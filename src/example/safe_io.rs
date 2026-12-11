//! Example I/O boundary: open a checked object once and pin destination parents.
use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};

use super::{Diagnostic, Result};

fn unsafe_path(path: &Path, message: &str) -> Diagnostic {
    Diagnostic::error("unsafe-path", path.display().to_string(), message)
}

fn regular(file: &File, path: &Path) -> Result<()> {
    let metadata = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(unsafe_path(path, "reparse point"));
        }
    }
    if !metadata.is_file() {
        return Err(unsafe_path(path, "not a regular file"));
    }
    Ok(())
}

/// On Linux the pathname used for I/O is relative to a held directory
/// descriptor, not a user-controlled ancestor. On Windows hold every ancestor
/// open without delete sharing, and reject reparse points on those handles.
pub(super) struct Directory {
    original: PathBuf,
    anchored: PathBuf,
    #[cfg(target_os = "linux")]
    handle: File,
    #[cfg(windows)]
    _handles: Vec<File>,
}

#[cfg(target_os = "linux")]
fn descriptor_path(file: &File) -> PathBuf {
    use std::os::fd::AsRawFd;
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[cfg(target_os = "linux")]
fn directory_flags() -> rustix::fs::OFlags {
    use rustix::fs::OFlags;
    OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC
}

#[cfg(windows)]
fn windows_directory(path: &Path) -> Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    // FILE_SHARE_READ | FILE_SHARE_WRITE, deliberately not DELETE.
    // Request FILE_LIST_DIRECTORY and FILE_READ_ATTRIBUTES (not zero access),
    // so Windows enforces the share mode against a concurrent rename/delete.
    let file = fs::OpenOptions::new()
        .access_mode(0x81)
        .share_mode(3)
        .custom_flags(0x02200000)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err(unsafe_path(path, "not a non-reparse directory"));
    }
    Ok(file)
}

impl Directory {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let original = std::path::absolute(path)?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{Mode, open, openat};

            let mut handle =
                File::from(open("/", directory_flags(), Mode::empty()).map_err(io::Error::from)?);
            for component in original.components() {
                let name = match component {
                    Component::RootDir | Component::CurDir => continue,
                    Component::Normal(name) => name,
                    Component::ParentDir => OsStr::new(".."),
                    Component::Prefix(_) => {
                        return Err(unsafe_path(path, "unexpected path prefix"));
                    }
                };
                handle = File::from(
                    openat(&handle, name, directory_flags(), Mode::empty())
                        .map_err(io::Error::from)?,
                );
            }
            let anchored = descriptor_path(&handle);
            if !anchored.is_dir() {
                return Err(unsafe_path(path, "descriptor path unavailable"));
            }
            Ok(Self {
                original,
                anchored,
                handle,
            })
        }
        #[cfg(windows)]
        {
            let mut current = PathBuf::new();
            let mut handles = Vec::new();
            for component in original.components() {
                current.push(component.as_os_str());
                if !matches!(component, Component::Prefix(_) | Component::CurDir) {
                    handles.push(windows_directory(&current)?);
                }
            }
            Ok(Self {
                anchored: original.clone(),
                original,
                _handles: handles,
            })
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = original;
            Err(unsafe_path(
                path,
                "secure Example I/O is unavailable on this platform",
            ))
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.anchored
    }

    pub(super) fn original(&self) -> &Path {
        &self.original
    }

    /// A renamed or replaced destination parent must not be silently accepted.
    pub(super) fn ensure_current(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;

            let current = Self::open(&self.original)?;
            let expected = self.handle.metadata()?;
            let actual = current.handle.metadata()?;
            if (expected.dev(), expected.ino()) != (actual.dev(), actual.ino()) {
                return Err(unsafe_path(&self.original, "directory changed"));
            }
        }
        Ok(())
    }

    pub(super) fn child(&self, name: &OsStr) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{Mode, openat};

            let handle = File::from(
                openat(&self.handle, name, directory_flags(), Mode::empty())
                    .map_err(io::Error::from)?,
            );
            Ok(Self {
                original: self.original.join(name),
                anchored: descriptor_path(&handle),
                handle,
            })
        }
        #[cfg(not(target_os = "linux"))]
        Self::open(&self.original.join(name))
    }

    pub(super) fn open_file(&self, name: &OsStr) -> Result<File> {
        let path = self.original.join(name);
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{Mode, OFlags, openat};

            // O_PATH obtains an object reference without opening a FIFO,
            // device or socket for data access. NOFOLLOW pins a link itself,
            // which fails the regular-file check before any read is attempted.
            let handle = File::from(
                openat(
                    &self.handle,
                    name,
                    OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(io::Error::from)?,
            );
            regular(&handle, &path)?;
            let file = File::open(descriptor_path(&handle))?;
            Ok(file)
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;

            // Reject special sources before opening, then verify the same
            // no-follow handle that is used for copying. No write/delete sharing.
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_file() {
                return Err(unsafe_path(&path, "not a regular file"));
            }
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .custom_flags(0x00200000)
                .open(&path)?;
            regular(&file, &path)?;
            Ok(file)
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        Err(unsafe_path(
            &path,
            "secure Example I/O is unavailable on this platform",
        ))
    }

    pub(super) fn publish_directory(&self, staging: &Path, name: &OsStr) -> Result<()> {
        self.ensure_current()?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{RenameFlags, renameat_with};

            let source = staging
                .file_name()
                .ok_or_else(|| unsafe_path(staging, "missing staging name"))?;
            renameat_with(
                &self.handle,
                source,
                &self.handle,
                name,
                RenameFlags::NOREPLACE,
            )
            .map_err(io::Error::from)?;
        }
        #[cfg(windows)]
        {
            let destination = self.path().join(name);
            // MoveFileEx cannot replace an existing directory on Windows.
            fs::rename(staging, destination)?;
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        return Err(unsafe_path(
            staging,
            "secure Example I/O is unavailable on this platform",
        ));
        Ok(())
    }
}

/// Private staging under a pinned parent. Recursive cleanup uses the held
/// directory, never a potentially substituted user pathname.
pub(super) struct Staging {
    directory: Option<Directory>,
    path: Option<PathBuf>,
}

impl Staging {
    pub(super) fn new(parent: &Directory, prefix: &str) -> Result<Self> {
        let mut builder = tempfile::Builder::new();
        builder.prefix(prefix);
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let path = builder.tempdir_in(parent.path())?.keep();
        let name = path
            .file_name()
            .ok_or_else(|| unsafe_path(&path, "missing staging name"))?;
        let directory = parent.child(name)?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            if directory.handle.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err(unsafe_path(&path, "staging directory must be private"));
            }
        }
        Ok(Self {
            directory: Some(directory),
            path: Some(path),
        })
    }

    pub(super) fn directory(&self) -> &Directory {
        self.directory
            .as_ref()
            .expect("staging directory is pinned")
    }

    pub(super) fn keep(mut self) {
        self.path = None;
    }

    pub(super) fn publish(mut self, parent: &Directory, name: &OsStr) -> Result<()> {
        self.directory().ensure_current()?;
        parent.ensure_current()?;
        let destination = parent.path().join(name);
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        // Windows cannot rename a directory while our no-delete-share handle
        // is held. On an uncertain failure leave only our staging name; do
        // not reopen a possibly replaced path for recursive deletion.
        #[cfg(windows)]
        drop(self.directory.take());
        parent.publish_directory(self.path.as_ref().expect("staging path is present"), name)?;
        self.path = None;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let Some(path) = self.path.take() else {
            return;
        };
        let Some(directory) = self.directory.take() else {
            return;
        };
        if let Ok(entries) = fs::read_dir(directory.path()) {
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_dir() {
                    let _ = fs::remove_dir_all(entry.path());
                } else {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        let current = directory.ensure_current().is_ok();
        drop(directory);
        if current {
            // Even if the name changes here, remove_dir cannot recursively
            // erase someone else's directory.
            let _ = fs::remove_dir(path);
        }
    }
}

pub(super) fn destination(path: &Path) -> Result<(Directory, std::ffi::OsString)> {
    let absolute = std::path::absolute(path)?;
    let name = absolute
        .file_name()
        .ok_or_else(|| unsafe_path(path, "missing file name"))?
        .to_owned();
    let parent = absolute
        .parent()
        .ok_or_else(|| unsafe_path(path, "missing parent"))?;
    Ok((Directory::open(parent)?, name))
}

pub(super) fn open_regular(path: &Path) -> Result<File> {
    let (parent, name) = destination(path)?;
    parent.open_file(&name)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn pinned_parent_does_not_follow_replacement() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let original = root.path().join("original");
        let outside = root.path().join("outside");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(source.join("data"), b"approved").unwrap();
        fs::write(outside.join("data"), b"outside").unwrap();
        let pinned = Directory::open(&source).unwrap();
        fs::rename(&source, &original).unwrap();
        symlink(&outside, &source).unwrap();

        use std::io::Read;
        let mut bytes = Vec::new();
        pinned
            .open_file(OsStr::new("data"))
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"approved");
        let staging = Staging::new(&pinned, ".example-test-").unwrap();
        fs::write(staging.directory().path().join("output"), b"staged").unwrap();
        assert!(staging.publish(&pinned, OsStr::new("published")).is_err());
        assert!(!outside.join("published").exists());
        assert!(!original.join("published").exists());
        assert!(pinned.ensure_current().is_err());
        assert!(open_regular(&source.join("data")).is_err());
        assert_eq!(fs::read(outside.join("data")).unwrap(), b"outside");
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[test]
    fn pinned_destination_parent_cannot_be_renamed() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let moved = root.path().join("moved");
        fs::create_dir(&source).unwrap();
        let pinned = Directory::open(&source).unwrap();
        assert!(fs::rename(&source, &moved).is_err());
        assert!(source.is_dir());
        drop(pinned);
        fs::rename(&source, &moved).unwrap();
    }
}
