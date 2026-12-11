use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use rawzip::{CompressionMethod, ZipArchive};
use serde::{Serialize, de::DeserializeOwned};
use zip::write::SimpleFileOptions;

use super::{
    Diagnostic, MAX_ARCHIVE, MAX_FILE, MAX_FILES, MAX_JSON, MAX_MANIFEST, MAX_TOTAL, Result,
};

pub(super) fn check_no_links(path: &Path) -> Result<()> {
    for part in path.ancestors().filter(|part| !part.as_os_str().is_empty()) {
        let metadata = fs::symlink_metadata(part)
            .map_err(|error| Diagnostic::error("io", part.display().to_string(), error))?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err(path_error(path, "reparse point"));
            }
        }
        if metadata.file_type().is_symlink() {
            return Err(path_error(path, "symbolic link"));
        }
    }
    Ok(())
}

fn path_error(path: &Path, reason: &str) -> Diagnostic {
    Diagnostic::error("unsafe-path", path.display().to_string(), reason)
}

pub(super) fn key(name: &str, directory: bool) -> Result<&str> {
    let invalid = || Diagnostic::error("unsafe-path", name, "invalid portable package key");
    let name = if directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    if name.is_empty() || name.len() > 240 {
        return Err(invalid());
    }
    for part in name.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9'));
        if part.is_empty()
            || part.len() > 100
            || part == "."
            || part == ".."
            || part.starts_with(' ')
            || part.ends_with([' ', '.'])
            || reserved
            || !part.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b' ')
            })
        {
            return Err(invalid());
        }
    }
    let root = name.split('/').next().unwrap_or("");
    if !matches!(root, "assets" | "resources")
        && (directory
            || name.contains('/')
            || !matches!(name, "manifest.json" | "template.json" | "document.json"))
    {
        return Err(invalid());
    }
    if !directory && matches!(name, "assets" | "resources") {
        return Err(invalid());
    }
    Ok(name)
}

#[derive(Default)]
struct Namespace {
    paths: BTreeMap<String, (String, bool)>,
    explicit: BTreeSet<String>,
    total: u64,
}

impl Namespace {
    fn add(&mut self, name: &str, directory: bool, size: u64) -> Result<()> {
        let name = key(name, directory)?;
        let folded = name.to_ascii_lowercase();
        if !self.explicit.insert(folded) {
            return Err(Diagnostic::error(
                "duplicate-entry",
                name,
                "duplicate package entry",
            ));
        }
        if self.explicit.len() > MAX_FILES || size > file_limit(name) {
            return Err(Diagnostic::error(
                "limit",
                name,
                "file count or size exceeds limit",
            ));
        }
        self.total = self
            .total
            .checked_add(size)
            .ok_or_else(|| Diagnostic::error("limit", name, "total size exceeds limit"))?;
        if self.total > MAX_TOTAL || (directory && size != 0) {
            return Err(Diagnostic::error(
                "limit",
                name,
                "invalid directory or total size",
            ));
        }
        let mut parent = name;
        let mut is_directory = directory;
        loop {
            let folded = parent.to_ascii_lowercase();
            if let Some((prior, prior_dir)) = self.paths.get(&folded) {
                if prior != parent || *prior_dir != is_directory || !is_directory {
                    return Err(Diagnostic::error(
                        "path-conflict",
                        name,
                        "case or file/directory collision",
                    ));
                }
            } else {
                self.paths.insert(folded, (parent.to_owned(), is_directory));
            }
            let Some((prefix, _)) = parent.rsplit_once('/') else {
                break;
            };
            parent = prefix;
            is_directory = true;
        }
        if self.paths.len() > MAX_FILES {
            return Err(Diagnostic::error("limit", name, "too many paths"));
        }
        Ok(())
    }

    fn complete(&self) -> Result<()> {
        for required in ["manifest.json", "template.json", "document.json"] {
            if !self.paths.contains_key(required) {
                return Err(Diagnostic::error(
                    "missing-entry",
                    required,
                    "required file missing",
                ));
            }
        }
        Ok(())
    }
}

fn file_limit(name: &str) -> u64 {
    match name {
        "manifest.json" => MAX_MANIFEST,
        "document.json" | "template.json" => MAX_JSON,
        _ => MAX_FILE,
    }
}

pub(super) fn copy_bounded(
    input: impl Read,
    mut output: impl Write,
    limit: u64,
    name: &str,
) -> Result<u64> {
    let size = io::copy(&mut input.take(limit + 1), &mut output)?;
    if size > limit {
        return Err(Diagnostic::error(
            "limit",
            name,
            "actual bytes exceed limit",
        ));
    }
    Ok(size)
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let mut bytes = Vec::new();
    copy_bounded(File::open(path)?, &mut bytes, file_limit(name), name)?;
    serde_json::from_slice(&bytes).map_err(|error| Diagnostic::error("json", name, error))
}

pub(super) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = File::options().write(true).create_new(true).open(path)?;
    serde_json::to_writer_pretty(&mut file, value)
        .map_err(|error| Diagnostic::error("json", path.display().to_string(), error))?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn collect(
    root: &Path,
    dir: &Path,
    namespace: &mut Namespace,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        check_no_links(&path)?;
        let relative = path
            .strip_prefix(root)
            .map_err(|_| path_error(&path, "outside root"))?;
        let name = relative
            .iter()
            .map(|part| {
                part.to_str()
                    .ok_or_else(|| path_error(&path, "non-UTF-8 path"))
            })
            .collect::<Result<Vec<_>>>()?
            .join("/");
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.is_dir() {
            namespace.add(&name, true, 0)?;
            collect(root, &path, namespace, files)?;
        } else if metadata.is_file() {
            namespace.add(&name, false, metadata.len())?;
            files.push((name, path));
        } else {
            return Err(path_error(&path, "not a regular file"));
        }
    }
    Ok(())
}

pub(super) fn files(root: &Path) -> Result<Vec<(String, PathBuf)>> {
    check_no_links(root)?;
    let mut namespace = Namespace::default();
    let mut entries = Vec::new();
    collect(root, root, &mut namespace, &mut entries)?;
    namespace.complete()?;
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(entries)
}

pub(super) fn copy_file(source: &Path, destination: &Path, limit: u64) -> Result<()> {
    check_no_links(source)?;
    let input = File::open(source)?;
    let metadata = input.metadata()?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(path_error(source, "not a regular file or exceeds limit"));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut output = File::options()
        .write(true)
        .create_new(true)
        .open(destination)?;
    let count = copy_bounded(input, &mut output, limit, &source.display().to_string())?;
    if count != metadata.len() {
        return Err(path_error(source, "file changed while being copied"));
    }
    output.sync_all()?;
    Ok(())
}

fn copy_directory(source: &Path, destination: &Path) -> Result<()> {
    let entries = files(source)?;
    let mut total = 0;
    for (name, path) in entries {
        let target = destination.join(&name);
        copy_file(&path, &target, file_limit(&name).min(MAX_TOTAL - total))?;
        total += fs::metadata(target)?.len();
    }
    // Check actual copied sizes too, not just the pre-snapshot metadata.
    files(destination)?;
    Ok(())
}

pub(super) fn snapshot(source: &Path, destination: &Path) -> Result<()> {
    check_no_links(source)?;
    if source.is_dir() {
        return copy_directory(source, destination);
    }
    // Both parsers see the same private snapshot, never a reopened user file.
    let mut archive = tempfile::tempfile()?;
    let input = File::open(source)?;
    if !input.metadata()?.is_file() {
        return Err(path_error(source, "not a regular archive"));
    }
    copy_bounded(input, &mut archive, MAX_ARCHIVE, "archive")?;
    archive.seek(SeekFrom::Start(0))?;
    extract(&mut archive, destination)
}

fn zip_error(error: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::error("zip", "archive", error)
}

struct Entry {
    name: String,
    directory: bool,
    size: u64,
    crc: u32,
    compressed_size: u64,
    method: CompressionMethod,
}

fn check_extra(mut fields: rawzip::extra_fields::ExtraFields<'_>) -> Result<()> {
    for (id, _) in fields.by_ref() {
        if !matches!(id.as_u16(), 0x5455 | 0x000a) {
            return Err(zip_error("unsupported extra field"));
        }
    }
    if !fields.remaining_bytes().is_empty() {
        return Err(zip_error("truncated extra field"));
    }
    Ok(())
}

fn preflight(file: &mut File) -> Result<Vec<Entry>> {
    let mut buffer = vec![0; rawzip::RECOMMENDED_BUFFER_SIZE];
    let archive = ZipArchive::from_file(file.try_clone()?, &mut buffer).map_err(zip_error)?;
    let count = archive.entries_hint();
    let directory_offset = archive.directory_offset();
    let eocd = archive.eocd_offset();
    let length = file.metadata()?.len();
    // Bounded classic, single-disk ZIP, no appended or prepended data.
    let mut end = [0u8; 22];
    file.seek(SeekFrom::Start(eocd))?;
    file.read_exact(&mut end)?;
    if &end[0..4] != b"PK\x05\x06"
        || end[4..8] != [0; 4]
        || u64::from(u16::from_le_bytes([end[8], end[9]])) != count
        || u64::from(u16::from_le_bytes([end[10], end[11]])) != count
        || u64::from(u32::from_le_bytes(end[16..20].try_into().unwrap())) != directory_offset
        || directory_offset.checked_add(u64::from(u32::from_le_bytes(
            end[12..16].try_into().unwrap(),
        ))) != Some(eocd)
        || eocd.checked_add(22) != Some(length)
        || end[20..22] != [0; 2]
        || count > MAX_FILES as u64
    {
        return Err(zip_error(
            "unsupported ZIP64, split archive, comment or invalid directory",
        ));
    }

    let mut namespace = Namespace::default();
    let mut entries = archive.entries(&mut buffer);
    let mut local_buffer = vec![0; 131_070];
    let mut result = Vec::new();
    let mut ranges = Vec::new();
    let mut central_end = directory_offset;
    while let Some(entry) = entries.next_entry().map_err(zip_error)? {
        let raw = entry.file_path();
        let name = std::str::from_utf8(raw.as_ref()).map_err(zip_error)?;
        let directory = entry.is_dir();
        let size = entry.uncompressed_size_hint();
        let offset = entry.central_directory_offset();
        if offset != central_end {
            return Err(zip_error("unexpected central directory gap"));
        }
        central_end = offset
            + 46
            + name.len() as u64
            + entry.extra_fields().remaining_bytes().len() as u64
            + entry.comment().as_bytes().len() as u64;
        let mut disk = [0u8; 2];
        file.seek(SeekFrom::Start(offset + 34))?;
        file.read_exact(&mut disk)?;
        if disk != [0; 2] {
            return Err(zip_error("multi-disk entry"));
        }
        namespace.add(name, directory, size)?;
        let flags = entry.flags().bits();
        let method = entry.compression_method();
        if flags & !0x0806 != 0
            || !matches!(
                method,
                CompressionMethod::STORE | CompressionMethod::DEFLATE
            )
            || (method == CompressionMethod::STORE
                && (flags & 0x06 != 0 || entry.compressed_size_hint() != size))
            || (directory && (size != 0 || entry.compressed_size_hint() != 0 || entry.crc32() != 0))
        {
            return Err(zip_error(
                "unsupported ZIP flags, entry or compression method",
            ));
        }
        let mode = entry.mode().value() & 0o170000;
        if !matches!(mode, 0 | 0o100000 | 0o040000)
            || (mode == 0o040000 && !directory)
            || entry.external_attributes() & 0x400 != 0
        {
            return Err(zip_error("special or reparse entry"));
        }
        check_extra(entry.extra_fields())?;
        let local = archive.get_entry(entry.wayfinder()).map_err(zip_error)?;
        let header = local.local_header(&mut local_buffer).map_err(zip_error)?;
        if header.file_path().as_ref() != raw.as_ref()
            || header.flags().bits() != flags
            || header.compression_method() != method
            || header.crc32() != entry.crc32()
            || header.compressed_size_hint() != entry.compressed_size_hint()
            || header.uncompressed_size_hint() != size
        {
            return Err(zip_error("central and local header mismatch"));
        }
        check_extra(header.extra_fields())?;
        let (_, data_end) = local.compressed_data_range();
        if data_end > directory_offset || data_end < entry.local_header_offset() {
            return Err(zip_error("entry outside data region"));
        }
        ranges.push((entry.local_header_offset(), data_end));
        result.push(Entry {
            name: name.to_owned(),
            directory,
            size,
            crc: entry.crc32(),
            compressed_size: entry.compressed_size_hint(),
            method,
        });
    }
    if result.len() as u64 != count || entries.next_offset() != eocd || central_end != eocd {
        return Err(zip_error("central directory count or length mismatch"));
    }
    ranges.sort_unstable();
    let mut end = 0;
    for (start, next_end) in ranges {
        if start != end {
            return Err(zip_error("overlapping or unexpected data before directory"));
        }
        end = next_end;
    }
    if end != directory_offset {
        return Err(zip_error("unexpected data before directory"));
    }
    namespace.complete()?;
    Ok(result)
}

fn compression(method: CompressionMethod) -> zip::CompressionMethod {
    if method == CompressionMethod::STORE {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    }
}

fn extract(file: &mut File, destination: &Path) -> Result<()> {
    let entries = preflight(file)?;
    file.seek(SeekFrom::Start(0))?;
    let mut archive = zip::ZipArchive::new(file).map_err(zip_error)?;
    if archive.len() != entries.len() {
        return Err(zip_error("ZIP parser entry count mismatch"));
    }
    for (index, expected) in entries.iter().enumerate() {
        let mut entry = archive.by_index(index).map_err(zip_error)?;
        if entry.name_raw() != expected.name.as_bytes()
            || entry.size() != expected.size
            || entry.crc32() != expected.crc
            || entry.compressed_size() != expected.compressed_size
            || entry.compression() != compression(expected.method)
            || entry.is_dir() != expected.directory
        {
            return Err(zip_error("ZIP parser entry mismatch"));
        }
        let path = destination.join(key(&expected.name, expected.directory)?);
        if expected.directory {
            fs::create_dir_all(path)?;
        } else {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = File::options().write(true).create_new(true).open(path)?;
            // Reading to EOF through ZipFile also verifies CRC.
            let size = copy_bounded(&mut entry, &mut output, expected.size, &expected.name)?;
            if size != expected.size {
                return Err(zip_error("actual uncompressed size mismatch"));
            }
            output.sync_all()?;
        }
    }
    files(destination)?;
    Ok(())
}

pub(super) fn destination_parent(destination: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(destination)?;
    let parent = absolute
        .parent()
        .ok_or_else(|| path_error(destination, "missing parent"))?;
    check_no_links(parent)?;
    if !parent.is_dir() {
        return Err(path_error(parent, "not a directory"));
    }
    Ok(parent.to_path_buf())
}

pub(super) fn pack(source: &Path, destination: &Path, overwrite: bool) -> Result<()> {
    let parent = destination_parent(destination)?;
    let mut staging = tempfile::NamedTempFile::new_in(parent)?;
    {
        let mut writer = zip::ZipWriter::new(staging.as_file_mut());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, path) in files(source)? {
            writer.start_file(&name, options).map_err(zip_error)?;
            copy_bounded(File::open(path)?, &mut writer, file_limit(&name), &name)?;
        }
        writer.finish().map_err(zip_error)?;
    }
    staging.as_file().sync_all()?;
    // Validate the bytes that will actually be committed, before replacing anything.
    let check = tempfile::tempdir()?;
    extract(staging.as_file_mut(), check.path())?;
    let (_, _, _, report) = super::validate::validate(check.path(), super::Mode::Normal)?;
    if let Some(error) = report
        .diagnostics
        .into_iter()
        .find(|diagnostic| diagnostic.severity == super::Severity::Error)
    {
        return Err(error);
    }
    if overwrite {
        if fs::symlink_metadata(destination).is_ok() {
            check_no_links(destination)?;
            if !destination.is_file() {
                return Err(path_error(destination, "not a regular file"));
            }
        }
        staging.persist(destination).map_err(|error| error.error)?;
    } else {
        staging
            .persist_noclobber(destination)
            .map_err(|error| error.error)?;
    }
    Ok(())
}

pub(super) fn publish_directory(source: &Path, destination: &Path) -> Result<()> {
    destination_parent(destination)?;
    let mut entries = files(source)?;
    // Claim the new directory without replacing even an empty existing one.
    // Publish the required manifest last, so partial output is not a valid package.
    fs::create_dir(destination)?;
    entries.sort_by_key(|(name, _)| name == "manifest.json");
    let result = (|| {
        for (name, path) in entries {
            copy_file(&path, &destination.join(&name), file_limit(&name))?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_rejects_collisions_limits_and_unsafe_keys() {
        let mut namespace = Namespace::default();
        namespace.add("assets/Folder/a.bin", false, 1).unwrap();
        assert!(namespace.add("assets/folder/b.bin", false, 1).is_err());
        let mut namespace = Namespace::default();
        namespace.add("assets/file", false, 1).unwrap();
        assert!(namespace.add("assets/file/child", false, 1).is_err());
        for name in [
            "../a",
            "/assets/a",
            "assets/a\\b",
            "assets/a:b",
            "assets/COM1.txt",
            "assets/LPT9.txt",
            "assets/NUL",
            "assets/SHORT~1.txt",
            "assets/a.",
            "assets/a ",
        ] {
            assert!(key(name, false).is_err(), "{name}");
        }
        let mut namespace = Namespace::default();
        assert!(namespace.add("assets/a", false, MAX_FILE + 1).is_err());
        let mut namespace = Namespace::default();
        for index in 0..5 {
            namespace
                .add(&format!("assets/{index}.bin"), false, MAX_FILE)
                .unwrap();
        }
        assert!(namespace.add("assets/extra.bin", false, 1).is_err());
    }

    #[test]
    fn failed_staged_pack_does_not_replace_prior_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        super::super::init(&root, "demo", "Demo").unwrap();
        let destination = dir.path().join("existing.example");
        pack(&root, &destination, false).unwrap();
        let before = fs::read(&destination).unwrap();
        fs::write(root.join("document.json"), b"{}").unwrap();
        assert!(pack(&root, &destination, true).is_err());
        assert_eq!(fs::read(destination).unwrap(), before);
    }

    #[cfg(unix)]
    #[test]
    fn source_symlink_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        super::super::init(&source, "demo", "Demo").unwrap();
        let external = dir.path().join("outside");
        fs::write(&external, b"private bytes").unwrap();
        fs::create_dir(source.join("assets")).unwrap();
        std::os::unix::fs::symlink(&external, source.join("assets/link.bin")).unwrap();
        assert!(files(&source).is_err());
        assert_eq!(fs::read(external).unwrap(), b"private bytes");
    }

    #[cfg(windows)]
    #[test]
    fn windows_directory_junction_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        super::super::init(&source, "demo", "Demo").unwrap();
        let external = dir.path().join("outside");
        fs::create_dir(&external).unwrap();
        fs::write(external.join("data"), b"outside").unwrap();
        let output = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(source.join("assets"))
            .arg(&external)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(files(&source).is_err());
        fs::remove_dir(source.join("assets")).unwrap();
        assert_eq!(fs::read(external.join("data")).unwrap(), b"outside");
    }
}
