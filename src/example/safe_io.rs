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
#[derive(Debug)]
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
    windows_directory_with_access(path, 0x81)
}

#[cfg(windows)]
fn windows_directory_with_access(path: &Path, access: u32) -> Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    // FILE_SHARE_READ | FILE_SHARE_WRITE, deliberately not DELETE.
    // Request FILE_LIST_DIRECTORY and FILE_READ_ATTRIBUTES (not zero access),
    // so Windows enforces the share mode against a concurrent rename/delete.
    let file = fs::OpenOptions::new()
        .access_mode(access)
        .share_mode(3)
        .custom_flags(0x02200000)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err(unsafe_path(path, "not a non-reparse directory"));
    }
    Ok(file)
}

// A workspace is private to the account, not just located on a local drive.
// Inspect the OS-provided ACL on a checked handle. Accept ordinary account,
// SYSTEM and Administrators grants, and inherit-only CREATOR OWNER grants.
// Fail closed on shared or unfamiliar ACLs rather than guessing effective rights.
#[cfg(windows)]
fn windows_private_workspace(path: &Path) -> Result<()> {
    use std::{
        mem::size_of,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::{self, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACCESS_ALLOWED_ACE, ACE_HEADER, ACL,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation, INHERIT_ONLY_ACE,
            IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
            WinBuiltinAdministratorsSid, WinCreatorOwnerSid, WinLocalSystemSid,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    struct Descriptor(*mut std::ffi::c_void);
    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: GetSecurityInfo allocates this descriptor with LocalAlloc.
            unsafe { LocalFree(self.0) };
        }
    }

    let directory = windows_directory_with_access(path, 0x20081)?;
    let mut token = null_mut();
    // SAFETY: valid process pseudo-handle and writable token out parameter.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: successful OpenProcessToken returned an owned, closable handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut length = 0;
    // SAFETY: zero-sized query obtains the required token information length.
    unsafe {
        GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut length)
    };
    if length < size_of::<TOKEN_USER>() as u32 {
        return Err(unsafe_path(path, "cannot read account identity"));
    }
    let mut user = vec![0usize; (length as usize).div_ceil(size_of::<usize>())];
    // SAFETY: the aligned buffer has at least length writable bytes.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: successful TokenUser query initialized the structure and its SID.
    let account = unsafe { (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut owner = null_mut();
    let mut acl: *mut ACL = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: the checked directory handle and out parameters are valid.
    let status = unsafe {
        GetSecurityInfo(
            directory.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32).into());
    }
    let _descriptor = Descriptor(descriptor);
    let trusted = |sid: PSID| {
        // SAFETY: SID pointers come from the live token or OS security descriptor.
        !sid.is_null()
            && unsafe {
                EqualSid(account, sid) != 0
                    || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                    || IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0
            }
    };
    if acl.is_null() || !trusted(owner) {
        return Err(unsafe_path(
            path,
            "workspace must have a private account ACL",
        ));
    }
    // SAFETY: the successful OS query returned a live ACL in the descriptor.
    for index in 0..u32::from(unsafe { (*acl).AceCount }) {
        let mut ace = null_mut();
        // SAFETY: index is within the OS-provided ACL, and ace is writable.
        if unsafe { GetAce(acl, index, &mut ace) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // SAFETY: GetAce returned a pointer to the ACE header in the live ACL.
        let header = unsafe { &*ace.cast::<ACE_HEADER>() };
        match header.AceType {
            1 => {} // ACCESS_DENIED_ACE_TYPE grants no access.
            0 if usize::from(header.AceSize) >= size_of::<ACCESS_ALLOWED_ACE>() => {
                // SAFETY: an ordinary allow ACE contains its SID at SidStart.
                let sid = unsafe {
                    ptr::addr_of!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart)
                        .cast_mut()
                        .cast()
                };
                let creator_owner = u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
                    // SAFETY: sid points to the SID in the OS-provided ACE.
                    && unsafe { IsWellKnownSid(sid, WinCreatorOwnerSid) != 0 };
                if !trusted(sid) && !creator_owner {
                    return Err(unsafe_path(
                        path,
                        "workspace ACL grants another account access",
                    ));
                }
            }
            _ => return Err(unsafe_path(path, "unsupported workspace ACL entry")),
        }
    }
    Ok(())
}

// Rename the checked directory itself, without releasing its no-delete-share
// handle or looking up its source pathname again.
#[cfg(windows)]
fn windows_publish_directory(file: &File, destination: &Path) -> Result<()> {
    use std::{
        mem::size_of,
        os::windows::{ffi::OsStrExt, io::AsRawHandle},
        ptr,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FileRenameInfo, SetFileInformationByHandle,
    };

    let wide: Vec<u16> = destination.as_os_str().encode_wide().collect();
    let name_bytes = u32::try_from(wide.len() * size_of::<u16>())
        .map_err(|_| unsafe_path(destination, "destination path too long"))?;
    let size = size_of::<FILE_RENAME_INFO>() + name_bytes as usize;
    let buffer_size =
        u32::try_from(size).map_err(|_| unsafe_path(destination, "destination path too long"))?;
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the zeroed, pointer-aligned buffer is large enough for the
    // FILE_RENAME_INFO header, UTF-16 filename and its trailing zero. The
    // zeroed flags forbid replacement; RootDirectory is NULL for a full path.
    // The live handle was opened with DELETE access.
    let success = unsafe {
        ptr::addr_of_mut!((*info).FileNameLength).write(name_bytes);
        ptr::copy_nonoverlapping(
            wide.as_ptr(),
            ptr::addr_of_mut!((*info).FileName).cast::<u16>(),
            wide.len(),
        );
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            buffer.as_ptr().cast(),
            buffer_size,
        )
    };
    if success == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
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

    // Linux cannot rename a directory by its open descriptor. Make the
    // name-based commit safe against other accounts by requiring a trusted
    // output hierarchy. Sticky ancestors (e.g. /tmp) may contain trusted
    // owned children, but the actual destination parent must not be shared
    // writable. This check is intentionally not applied to read-only inputs.
    pub(super) fn ensure_output_parent(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        self.ensure_trusted_hierarchy(false)?;
        #[cfg(not(target_os = "linux"))]
        self.ensure_current()?;
        Ok(())
    }

    // A workspace root may be created directly under a trusted sticky temp
    // directory. Unlike an output destination, that parent need not be private.
    #[cfg(target_os = "linux")]
    pub(super) fn ensure_trusted_hierarchy(&self, allow_sticky_leaf: bool) -> Result<()> {
        use std::os::unix::fs::MetadataExt;

        self.ensure_current()?;
        let uid = rustix::process::geteuid().as_raw();
        if self
            .original
            .components()
            .any(|part| part == Component::ParentDir)
        {
            return Err(unsafe_path(
                &self.original,
                "use a normalized directory path",
            ));
        }
        let ancestors: Vec<_> = self.original.ancestors().collect();
        for path in ancestors.into_iter().rev() {
            let directory = Self::open(path)?;
            let metadata = directory.handle.metadata()?;
            let shared_write = metadata.mode() & 0o022 != 0;
            let sticky = metadata.mode() & 0o1000 != 0;
            if (metadata.uid() != uid && metadata.uid() != 0) || (shared_write && !sticky) {
                return Err(unsafe_path(path, "directory hierarchy must be trusted"));
            }
            if path == self.original.as_path() && shared_write && !allow_sticky_leaf {
                return Err(unsafe_path(
                    path,
                    "destination parent must not be shared writable",
                ));
            }
        }
        self.ensure_current()
    }

    pub(super) fn ensure_private_workspace(&self) -> Result<()> {
        self.ensure_output_parent()?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;

            let metadata = self.handle.metadata()?;
            if metadata.uid() != rustix::process::geteuid().as_raw()
                || metadata.mode() & 0o077 != 0
            {
                return Err(Diagnostic::error(
                    "workspace",
                    "workspace",
                    "workspace must be private to its owner",
                ));
            }
        }
        #[cfg(windows)]
        windows_private_workspace(&self.original)?;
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

    pub(super) fn publish_directory(&self, staging: &Directory, name: &OsStr) -> Result<()> {
        self.ensure_output_parent()?;
        staging.ensure_current()?;
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{RenameFlags, renameat_with};

            let source = staging
                .original()
                .file_name()
                .ok_or_else(|| unsafe_path(staging.original(), "missing staging name"))?;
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
            let handle = staging._handles.last().ok_or_else(|| {
                unsafe_path(staging.original(), "missing staging directory handle")
            })?;
            windows_publish_directory(handle, &destination)?;
        }
        #[cfg(not(any(target_os = "linux", windows)))]
        return Err(unsafe_path(
            staging.original(),
            "secure Example I/O is unavailable on this platform",
        ));
        Ok(())
    }
}

// The caller must already own/check the parent. On Windows its trusted ACL
// is inherited; workspace callers also verify the resulting account ACL.
pub(super) fn private_tempdir(parent: &Path, prefix: &str) -> Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(prefix);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

/// Private staging under a pinned parent. Recursive cleanup uses the held
/// directory, never a potentially substituted user pathname.
pub(super) struct Staging {
    directory: Option<Directory>,
    path: Option<PathBuf>,
}

impl Staging {
    pub(super) fn new(parent: &Directory, prefix: &str) -> Result<Self> {
        Self::new_inner(parent, prefix, false)
    }

    pub(super) fn new_for_publish(parent: &Directory, prefix: &str) -> Result<Self> {
        Self::new_inner(parent, prefix, true)
    }

    fn new_inner(parent: &Directory, prefix: &str, for_publish: bool) -> Result<Self> {
        parent.ensure_output_parent()?;
        let pending = private_tempdir(parent.path(), prefix)?;
        Self::from_tempdir(parent, pending, for_publish)
    }

    fn from_tempdir(
        parent: &Directory,
        pending: tempfile::TempDir,
        for_publish: bool,
    ) -> Result<Self> {
        let path = pending.path();
        let name = path
            .file_name()
            .ok_or_else(|| unsafe_path(path, "missing staging name"))?;
        #[cfg(windows)]
        let directory = if for_publish {
            let original = parent.original().join(name);
            // DELETE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES. The
            // already held parent protects all ancestors until publication.
            let handle = windows_directory_with_access(&original, 0x10081)?;
            Directory {
                anchored: original.clone(),
                original,
                _handles: vec![handle],
            }
        } else {
            parent.child(name)?
        };
        #[cfg(not(windows))]
        let directory = {
            let _ = for_publish;
            parent.child(name)?
        };
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::PermissionsExt;
            if directory.handle.metadata()?.permissions().mode() & 0o077 != 0 {
                return Err(unsafe_path(path, "staging directory must be private"));
            }
        }
        // Keep the automatic cleanup guard until all fallible checks succeed.
        let path = pending.keep();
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

    pub(super) fn publish_file(
        &self,
        parent: &Directory,
        name: &OsStr,
        file: tempfile::NamedTempFile,
        overwrite: bool,
    ) -> Result<()> {
        self.directory().ensure_current()?;
        parent.ensure_output_parent()?;
        let destination = parent.path().join(name);
        if overwrite {
            match fs::symlink_metadata(&destination) {
                Ok(metadata) => {
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        if metadata.file_attributes() & 0x400 != 0 {
                            return Err(unsafe_path(&destination, "reparse point"));
                        }
                    }
                    if !metadata.is_file() {
                        return Err(unsafe_path(&destination, "not a regular file"));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            file.persist(&destination).map_err(|error| error.error)?;
        } else {
            file.persist_noclobber(&destination)
                .map_err(|error| error.error)?;
        }
        Ok(())
    }

    pub(super) fn keep(mut self) {
        self.path = None;
    }

    pub(super) fn publish(mut self, parent: &Directory, name: &OsStr) -> Result<()> {
        let destination = parent.path().join(name);
        match fs::symlink_metadata(&destination) {
            Ok(_) => return Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        // Windows renames through the still-held handle. Linux publishes
        // within the trusted parent using RENAME_NOREPLACE.
        parent.publish_directory(self.directory(), name)?;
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
        let staging = Staging::new_for_publish(&pinned, ".example-test-").unwrap();
        fs::write(staging.directory().path().join("output"), b"staged").unwrap();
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
        assert!(staging.publish(&pinned, OsStr::new("published")).is_err());
        assert!(!outside.join("published").exists());
        assert!(!original.join("published").exists());
        assert!(pinned.ensure_current().is_err());
        assert!(open_regular(&source.join("data")).is_err());
        assert_eq!(fs::read(outside.join("data")).unwrap(), b"outside");
    }

    #[test]
    fn output_parent_rejects_shared_writable_hierarchy() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let shared = root.path().join("shared");
        let private = shared.join("private");
        fs::create_dir_all(&private).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
        let parent = Directory::open(&shared).unwrap();
        assert!(Staging::new_for_publish(&parent, ".example-test-").is_err());
        let parent = Directory::open(&private).unwrap();
        assert!(Staging::new(&parent, ".example-test-").is_err());
        assert_eq!(fs::read_dir(&private).unwrap().count(), 0);

        // A sticky ancestor protects a trusted owned child. The actual
        // destination parent remains non-shared-writable.
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o1777)).unwrap();
        // A failed post-creation check must retain the automatic cleanup guard.
        let pending = private_tempdir(parent.path(), ".example-test-").unwrap();
        let rejected = pending.path().to_path_buf();
        fs::set_permissions(&rejected, fs::Permissions::from_mode(0o777)).unwrap();
        assert!(Staging::from_tempdir(&parent, pending, false).is_err());
        assert!(!rejected.exists());
        let staging = Staging::new_for_publish(&parent, ".example-test-").unwrap();
        fs::write(staging.directory().path().join("data"), b"approved").unwrap();
        staging.publish(&parent, OsStr::new("published")).unwrap();
        assert_eq!(
            fs::read(private.join("published/data")).unwrap(),
            b"approved"
        );
    }

    #[test]
    fn output_parent_permission_change_blocks_commit() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let parent = Directory::open(root.path()).unwrap();
        let staging = Staging::new_for_publish(&parent, ".example-test-").unwrap();
        fs::write(staging.directory().path().join("data"), b"approved").unwrap();
        fs::write(root.path().join("existing"), b"original").unwrap();
        let file = tempfile::NamedTempFile::new_in(staging.directory().path()).unwrap();
        fs::write(file.path(), b"replacement").unwrap();
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o777)).unwrap();
        assert!(
            staging
                .publish_file(&parent, OsStr::new("existing"), file, true)
                .is_err()
        );
        assert_eq!(fs::read(root.path().join("existing")).unwrap(), b"original");
        assert!(staging.publish(&parent, OsStr::new("published")).is_err());
        assert!(!root.path().join("published").exists());
        fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700)).unwrap();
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

    #[test]
    fn staged_directory_stays_pinned_through_publication() {
        let root = tempfile::tempdir().unwrap();
        let parent = Directory::open(root.path()).unwrap();
        let staging = Staging::new_for_publish(&parent, ".example-test-").unwrap();
        let source = staging.directory().original().to_owned();
        fs::write(source.join("data"), b"approved").unwrap();
        assert!(fs::rename(&source, root.path().join("moved")).is_err());
        staging.publish(&parent, OsStr::new("published")).unwrap();
        assert!(!source.exists());
        assert_eq!(
            fs::read(root.path().join("published/data")).unwrap(),
            b"approved"
        );
    }
}
