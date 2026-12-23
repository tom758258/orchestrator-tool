use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use flate2::{Decompress, FlushDecompress, Status};
use rawzip::{CompressionMethod, ZipArchive};
use serde::{Serialize, de::DeserializeOwned};
use zip::write::SimpleFileOptions;

use super::{
    Diagnostic, MAX_ARCHIVE, MAX_FILE, MAX_FILES, MAX_JSON, MAX_MANIFEST, MAX_TOTAL, Result,
    safe_io,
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

// Serde accepts positional arrays for named structs and tagged enums as well
// as objects. The Example wire contract only permits the object form. Compare
// the original container shapes to the typed model's serialized representation;
// optional null fields may disappear, but no array may stand in for an object.
// Decode the typed model first, so duplicate fields are not lost in a Value.
fn wire_shape_mismatch(raw: &serde_json::Value, model: &serde_json::Value) -> Option<String> {
    use serde_json::Value;

    match (raw, model) {
        (Value::Object(raw), Value::Object(model)) => raw.iter().find_map(|(key, value)| {
            let mismatch = match model.get(key) {
                Some(expected) => wire_shape_mismatch(value, expected),
                None if value.is_null() => None,
                None => Some(String::new()),
            };
            mismatch.map(|pointer| format!("/{key}{pointer}"))
        }),
        (Value::Array(raw), Value::Array(model)) if raw.len() == model.len() => raw
            .iter()
            .zip(model)
            .enumerate()
            .find_map(|(index, (value, expected))| {
                wire_shape_mismatch(value, expected).map(|pointer| format!("/{index}{pointer}"))
            }),
        (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_)) => {
            Some(String::new())
        }
        _ => None,
    }
}

fn decode_example_json<T: DeserializeOwned + Serialize>(
    bytes: &[u8],
    name: &str,
    deep: bool,
) -> Result<T> {
    fn decode<T: DeserializeOwned>(bytes: &[u8], name: &str, deep: bool) -> Result<T> {
        let mut decoder = serde_json::Deserializer::from_slice(bytes);
        if deep {
            decoder.disable_recursion_limit();
        }
        let value = serde::Deserialize::deserialize(&mut decoder)
            .map_err(|error| Diagnostic::error("json", name, error))?;
        decoder
            .end()
            .map_err(|error| Diagnostic::error("json", name, error))?;
        Ok(value)
    }

    let value = decode(bytes, name, deep)?;
    let raw = decode(bytes, name, deep)?;
    let model =
        serde_json::to_value(&value).map_err(|error| Diagnostic::error("json", name, error))?;
    if let Some(pointer) = wire_shape_mismatch(&raw, &model) {
        return Err(Diagnostic::error(
            "json",
            format!("{name}{pointer}"),
            "JSON container does not match the Example wire shape",
        ));
    }
    Ok(value)
}

pub(super) fn read_manifest(path: &Path) -> Result<super::Manifest> {
    let name = "manifest.json";
    let mut bytes = Vec::new();
    copy_bounded(safe_io::open_regular(path)?, &mut bytes, MAX_MANIFEST, name)?;
    decode_example_json(&bytes, name, false)
}

pub(super) fn read_document(path: &Path) -> Result<super::Document> {
    const MAX_WIRE_DEPTH: usize = 192;
    let name = "document.json";
    let mut bytes = Vec::new();
    copy_bounded(safe_io::open_regular(path)?, &mut bytes, MAX_JSON, name)?;

    // Wire containers add several JSON levels per logical component/group.
    // Bound the raw structure before relaxing serde's default depth limit.
    let mut stack = Vec::with_capacity(MAX_WIRE_DEPTH);
    let mut quoted = false;
    let mut escaped = false;
    for &byte in &bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    if stack.len() == MAX_WIRE_DEPTH {
                        return Err(Diagnostic::error("limit", name, "JSON nesting exceeds 192"));
                    }
                    stack.push(byte);
                }
                b'}' | b']' => {
                    let expected = if byte == b'}' { b'{' } else { b'[' };
                    if stack.pop() != Some(expected) {
                        return Err(Diagnostic::error("json", name, "unbalanced JSON"));
                    }
                }
                _ => {}
            }
        }
    }
    // Deep tagged objects can need more parser stack than a native Windows
    // thread provides by default. The bounded document alone gets this stack.
    std::thread::scope(|scope| {
        let parser = std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn_scoped(scope, || decode_example_json(&bytes, name, true))?;
        parser
            .join()
            .map_err(|_| Diagnostic::error("json", name, "document parser failed"))?
    })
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
    let input = safe_io::open_regular(source)?;
    copy_open_file(input, source, destination, limit)
}

fn copy_open_file(input: File, source: &Path, destination: &Path, limit: u64) -> Result<()> {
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

fn copy_directory(source: &safe_io::Directory, destination: &Path) -> Result<()> {
    fn walk(
        source: &safe_io::Directory,
        destination: &Path,
        prefix: &str,
        namespace: &mut Namespace,
        total: &mut u64,
    ) -> Result<()> {
        for entry in fs::read_dir(source.path())? {
            let entry = entry?;
            let leaf = entry.file_name();
            let leaf_text = leaf
                .to_str()
                .ok_or_else(|| path_error(&entry.path(), "non-UTF-8 path"))?;
            let name = if prefix.is_empty() {
                leaf_text.to_owned()
            } else {
                format!("{prefix}/{leaf_text}")
            };
            if entry.file_type()?.is_dir() {
                namespace.add(&name, true, 0)?;
                let child = source.child(&leaf)?;
                walk(&child, destination, &name, namespace, total)?;
            } else {
                let input = source.open_file(&leaf)?;
                let size = input.metadata()?.len();
                namespace.add(&name, false, size)?;
                let target = destination.join(&name);
                copy_open_file(
                    input,
                    &source.original().join(&leaf),
                    &target,
                    file_limit(&name).min(MAX_TOTAL - *total),
                )?;
                *total += fs::metadata(target)?.len();
            }
        }
        Ok(())
    }

    let mut namespace = Namespace::default();
    let mut total = 0;
    walk(source, destination, "", &mut namespace, &mut total)?;
    namespace.complete()?;
    files(destination)?;
    Ok(())
}

pub(super) fn snapshot(source: &Path, destination: &Path) -> Result<super::SourcePath> {
    if fs::symlink_metadata(source)?.is_dir() {
        let source = safe_io::Directory::open(source)?;
        let path = fs::canonicalize(source.path())?;
        copy_directory(&source, destination)?;
        return Ok(super::SourcePath::Directory(path));
    }
    // Both parsers see the same private snapshot, never a reopened user file.
    let scratch = destination
        .parent()
        .ok_or_else(|| path_error(destination, "missing workspace parent"))?;
    let archive = safe_io::open_regular(source)?;
    let path = fs::canonicalize(source)?;
    snapshot_archive(archive, destination, scratch)?;
    Ok(super::SourcePath::Archive(path))
}

pub(super) fn snapshot_archive(input: impl Read, destination: &Path, scratch: &Path) -> Result<()> {
    let mut archive = tempfile::tempfile_in(scratch)?;
    copy_bounded(input, &mut archive, MAX_ARCHIVE, "archive")?;
    archive.seek(SeekFrom::Start(0))?;
    extract(&mut archive, destination)
}

/// Reads only the manifest payload. The full loader still validates the package.
pub(super) fn archive_manifest(mut file: File) -> Result<(super::Manifest, u64)> {
    if file.metadata()?.len() > MAX_ARCHIVE {
        return Err(zip_error("archive exceeds size limit"));
    }
    let entries = preflight(&mut file)?;
    let (index, expected) = entries
        .iter()
        .enumerate()
        .find(|(_, entry)| entry.name == "manifest.json" && !entry.directory)
        .ok_or_else(|| zip_error("missing manifest.json"))?;
    if expected.method == CompressionMethod::DEFLATE {
        check_deflate_stream(&mut file, expected)?;
    }
    file.seek(SeekFrom::Start(0))?;
    let mut archive = zip::ZipArchive::new(file).map_err(zip_error)?;
    let mut entry = archive.by_index(index).map_err(zip_error)?;
    if entry.name_raw() != b"manifest.json"
        || entry.size() != expected.size
        || entry.crc32() != expected.crc
        || entry.compressed_size() != expected.compressed_size
        || entry.compression() != compression(expected.method)
    {
        return Err(zip_error("ZIP parser manifest mismatch"));
    }
    let mut bytes = Vec::new();
    let size = copy_bounded(&mut entry, &mut bytes, MAX_MANIFEST, "manifest.json")?;
    if size != expected.size {
        return Err(zip_error("actual manifest size mismatch"));
    }
    let manifest = decode_example_json(&bytes, "manifest.json", false)?;
    super::validate::validate_manifest(&manifest)?;
    Ok((manifest, size))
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
    data_start: u64,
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
            || (directory && (size != 0 || entry.crc32() != 0))
            || (directory
                && method == CompressionMethod::DEFLATE
                && entry.compressed_size_hint() == 0)
        {
            return Err(zip_error(
                "unsupported ZIP flags, entry or compression method",
            ));
        }
        // rawzip's mode() ORs the directory bit into the decoded mode for
        // slash-terminated names, which can turn a regular file into a
        // socket. Inspect the original type bits instead, regardless of the
        // claimed creator system, and check DOS directory/volume/reparse flags.
        let attributes = entry.external_attributes();
        let mode = (attributes >> 16) & 0o170000;
        if !matches!(mode, 0 | 0o100000 | 0o040000)
            || ((mode == 0o040000 || attributes & 0x10 != 0) && !directory)
            || attributes & (0x08 | 0x400) != 0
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
        let (data_start, data_end) = local.compressed_data_range();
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
            data_start,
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

// zip verifies the expanded bytes and CRC, but its Deflate reader can stop
// at the first stream end without consuming all declared compressed bytes.
// Check the exact bounded raw range on the same private archive first.
fn check_deflate_stream(file: &mut File, entry: &Entry) -> Result<()> {
    file.seek(SeekFrom::Start(entry.data_start))?;
    let mut input = BufReader::new(file.take(entry.compressed_size));
    let mut decoder = Decompress::new(false);
    let mut output = [0u8; 8192];
    loop {
        let before_in = decoder.total_in();
        let before_out = decoder.total_out();
        let status = decoder
            .decompress(input.fill_buf()?, &mut output, FlushDecompress::None)
            .map_err(zip_error)?;
        let consumed = decoder.total_in() - before_in;
        input.consume(consumed as usize);
        if decoder.total_out() > entry.size {
            return Err(zip_error("actual uncompressed size exceeds declaration"));
        }
        if status == Status::StreamEnd {
            if decoder.total_in() != entry.compressed_size || decoder.total_out() != entry.size {
                return Err(zip_error("Deflate stream size mismatch"));
            }
            return Ok(());
        }
        if consumed == 0 && decoder.total_out() == before_out {
            return Err(zip_error("incomplete Deflate stream"));
        }
    }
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
    for entry in &entries {
        if entry.method == CompressionMethod::DEFLATE {
            check_deflate_stream(file, entry)?;
        }
    }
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
            // Deflate can encode an empty directory with nonzero compressed
            // bytes. Check its stream and CRC without allowing any payload.
            copy_bounded(&mut entry, io::sink(), 0, &expected.name)?;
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

pub(super) fn pack(
    source: &Path,
    destination: &Path,
    overwrite: bool,
    mode: super::Mode,
) -> Result<()> {
    let (parent, name) = safe_io::destination(destination)?;
    let stage = safe_io::Staging::new(&parent, ".example-staging-")?;
    let mut staging = tempfile::NamedTempFile::new_in(stage.directory().path())?;
    {
        let mut writer = zip::ZipWriter::new(staging.as_file_mut());
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, path) in files(source)? {
            writer.start_file(&name, options).map_err(zip_error)?;
            copy_bounded(
                safe_io::open_regular(&path)?,
                &mut writer,
                file_limit(&name),
                &name,
            )?;
        }
        writer.finish().map_err(zip_error)?;
    }
    staging.as_file().sync_all()?;
    // Validate the exact staged bytes in the same private workspace mechanism,
    // using the original mode. The check lease lives through publication.
    let _check = validate_staged_archive(staging.as_file_mut(), mode)?;
    stage.publish_file(&parent, &name, staging, overwrite)
}

fn validate_staged_archive(file: &mut File, mode: super::Mode) -> Result<super::Workspace> {
    let check = super::Workspace::new()?;
    extract(file, &check.path())?;
    let (_, _, _, report) = super::validate::validate(&check.path(), mode)?;
    if let Some(error) = report
        .diagnostics
        .into_iter()
        .find(|diagnostic| diagnostic.severity == super::Severity::Error)
    {
        return Err(error);
    }
    Ok(check)
}

pub(super) fn publish_directory(source: &Path, destination: &Path) -> Result<()> {
    let (parent, name) = safe_io::destination(destination)?;
    let staging = safe_io::Staging::new_for_publish(&parent, ".example-staging-")?;
    for (key, path) in files(source)? {
        copy_file(
            &path,
            &staging.directory().path().join(&key),
            file_limit(&key),
        )?;
    }
    // Publish without replacing any existing directory or cleaning a user
    // destination. Only the operation's own staging may be removed on failure.
    staging.publish(&parent, &name)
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
    fn explicit_empty_directories_accept_stored_and_deflate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        super::super::init(&root, "demo", "Demo").unwrap();

        for (system, method) in [
            (zip::System::Unix, zip::CompressionMethod::Stored),
            (zip::System::Unix, zip::CompressionMethod::Deflated),
            (zip::System::Dos, zip::CompressionMethod::Stored),
            (zip::System::Dos, zip::CompressionMethod::Deflated),
        ] {
            let mut writer = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            let options = SimpleFileOptions::default().compression_method(method);
            let options = options.system(system);
            // add_directory always uses Stored; also use a slash-terminated
            // file entry to exercise a real empty Deflate stream.
            writer.add_directory("resources/", options).unwrap();
            writer.start_file("assets/", options).unwrap();
            for (name, path) in files(&root).unwrap() {
                writer.start_file(name, options).unwrap();
                writer.write_all(&fs::read(path).unwrap()).unwrap();
            }
            let bytes = writer.finish().unwrap().into_inner();
            let mut archive = zip::ZipArchive::new(io::Cursor::new(&bytes)).unwrap();
            let entry = archive.by_name("assets/").unwrap();
            assert!(entry.is_dir());
            assert_eq!(entry.compression(), method);
            assert_eq!(entry.size(), 0);
            assert_eq!(entry.crc32(), 0);
            let data_start = entry.data_start().unwrap() as usize;
            if method == zip::CompressionMethod::Deflated {
                assert!(entry.compressed_size() > 0);
            }
            drop(entry);
            drop(archive);

            let source = dir.path().join("directory.example");
            fs::write(&source, &bytes).unwrap();
            let example = super::super::Example::open(&source, super::super::Mode::Strict).unwrap();
            assert!(example.report.valid(), "{:?}", example.report);
            let output = dir.path().join("unpacked");
            example.unpack(&output).unwrap();
            assert!(super::super::validate(&output, super::super::Mode::Strict).valid());
            fs::remove_dir_all(output).unwrap();

            if method == zip::CompressionMethod::Deflated {
                let mut corrupt = bytes;
                corrupt[data_start] = 0xff; // Invalid Deflate block type.
                fs::write(&source, corrupt).unwrap();
                assert!(!super::super::validate(&source, super::super::Mode::Normal).valid());
                assert!(!super::super::validate(&source, super::super::Mode::Strict).valid());
            }
        }
    }

    #[test]
    fn failed_staged_pack_does_not_replace_prior_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        super::super::init(&root, "demo", "Demo").unwrap();
        let destination = dir.path().join("existing.example");
        pack(&root, &destination, false, super::super::Mode::Strict).unwrap();
        let before = fs::read(&destination).unwrap();
        let mut file = File::open(&destination).unwrap();
        let check = validate_staged_archive(&mut file, super::super::Mode::Strict).unwrap();
        let check_path = check.path();
        safe_io::Directory::open(check_path.parent().unwrap())
            .unwrap()
            .ensure_private_workspace()
            .unwrap();
        assert_eq!(
            fs::read(check_path.join("document.json")).unwrap(),
            fs::read(root.join("document.json")).unwrap()
        );
        drop(check);
        assert!(!check_path.exists());
        drop(file);
        let unresolved = serde_json::json!({
            "version": 1,
            "identities": [],
            "components": [{
                "id": "chart-reference",
                "content": {
                    "type": "chart-reference",
                    "props": {"chart_id": "missing-chart", "fields": ["settings"], "note": ""}
                }
            }]
        });
        fs::write(root.join("document.json"), unresolved.to_string()).unwrap();
        assert!(pack(&root, &destination, true, super::super::Mode::Strict).is_err());
        assert_eq!(fs::read(&destination).unwrap(), before);
        pack(&root, &destination, true, super::super::Mode::Normal).unwrap();
        let before = fs::read(&destination).unwrap();
        fs::write(root.join("document.json"), b"{}").unwrap();
        assert!(pack(&root, &destination, true, super::super::Mode::Strict).is_err());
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
