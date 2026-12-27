//! Evidence for checking a run's outputs after all producers have finished.
use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub struct OutputFile {
    pub path: PathBuf,
    identity: (u64, u64),
    created: Option<SystemTime>,
    bytes: Arc<AtomicU64>,
    native_modified: Option<SystemTime>,
}

pub struct OutputWriter {
    file: File,
    bytes: Arc<AtomicU64>,
}

impl OutputFile {
    /// Test the exact native path in a new output folder without overwriting
    /// an existing file or keeping an empty result.
    pub fn probe(path: &Path) -> Result<(), String> {
        File::create_new(path)
            .and_then(|file| {
                drop(file);
                std::fs::remove_file(path)
            })
            .map_err(|error| format!("Cannot prepare output {}: {error}", path.display()))
    }

    /// Record identity from the original handle, including when a header fails.
    pub fn create(path: &Path) -> io::Result<(Self, OutputWriter)> {
        // Append prevents a later write from silently filling a truncated prefix
        // with a sparse hole and restoring the expected length.
        let file = File::options().append(true).create_new(true).open(path)?;
        let output = Self::from_file(path, &file, false)?;
        let writer = OutputWriter {
            file,
            bytes: output.bytes.clone(),
        };
        Ok((output, writer))
    }

    fn from_file(path: &Path, file: &File, native: bool) -> io::Result<Self> {
        let meta = file.metadata()?;
        Ok(Self {
            path: path.to_owned(),
            identity: identity(file, &meta)?,
            created: meta.created().ok(),
            bytes: Arc::new(AtomicU64::new(if native { meta.len() } else { 0 })),
            native_modified: if native { meta.modified().ok() } else { None },
        })
    }

    /// Scopes files must have content when handed off. The final identity
    /// check must still recognize a later truncation as a partial result.
    pub fn delivered(path: &Path) -> io::Result<Self> {
        let output = Self::snapshot(path)?;
        if output.bytes.load(Ordering::Relaxed) == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "empty result file",
            ));
        }
        Ok(output)
    }

    /// Capture file identity even for an incomplete action or a partial write.
    pub fn snapshot(path: &Path) -> io::Result<Self> {
        if !path.symlink_metadata()?.is_file() {
            return Err(io::Error::other("not a regular result file"));
        }
        Self::from_file(path, &File::open(path)?, true)
    }

    /// A missing or replaced file is no longer ours. A size mismatch on the
    /// original file leaves a partial result with an unknown number of rows.
    pub fn intact(&self) -> io::Result<bool> {
        let current = Self::snapshot(&self.path)?;
        if current.identity != self.identity || current.created != self.created {
            return Err(io::Error::other("result file was replaced"));
        }
        Ok(
            current.bytes.load(Ordering::Relaxed) == self.bytes.load(Ordering::Relaxed)
                && (self.native_modified.is_none()
                    || self.native_modified == current.native_modified),
        )
    }
}

impl Write for OutputWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.file.write(bytes)?;
        self.bytes.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(unix)]
fn identity(_: &File, meta: &std::fs::Metadata) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(file: &File, _: &std::fs::Metadata) -> io::Result<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file owns a live handle and info is valid writable storage.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &File, _: &std::fs::Metadata) -> io::Result<(u64, u64)> {
    Ok((0, 0))
}
