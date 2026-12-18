//! Editing never writes through a lease. Only a fully validated candidate
//! can replace the current snapshot. History holds file handles, not bytes.
use super::{
    Diagnostic, Example, MAX_FILE, MAX_FILES, MAX_IMAGE, MAX_JSON, MAX_MANIFEST, MAX_TOTAL,
    Manifest, Mode, Result, Workspace, initialize, package, resources, safe_io,
    template_resource_sources, validate,
};
use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, Write},
    path::Path,
};

fn invalid(reason: impl ToString) -> Diagnostic {
    Diagnostic::error("invalid-data", "example", reason)
}

// The pixel decoder can stop after IDAT. Check the complete chunk stream,
// including ancillary chunks and the final IEND, without allocating by length.
fn check_png(bytes: &[u8]) -> Result<()> {
    let mut chunks = bytes
        .get(8..)
        .ok_or_else(|| invalid("Missing PNG signature"))?;
    while chunks.len() >= 12 {
        let len = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
        if len > chunks.len() - 12 {
            break;
        }
        let mut crc = flate2::Crc::new();
        crc.update(&chunks[4..8 + len]);
        if chunks[8 + len..12 + len] != crc.sum().to_be_bytes() {
            return Err(invalid("Invalid PNG checksum"));
        }
        if &chunks[4..8] == b"IEND" {
            if len == 0 && chunks.len() == 12 {
                return Ok(());
            }
            break;
        }
        chunks = &chunks[12 + len..];
    }
    Err(invalid("Invalid or incomplete PNG ending"))
}

// Skip length-delimited metadata (which can contain a complete thumbnail)
// and byte-stuffed scan data to find the outer JPEG end marker.
fn check_jpeg(bytes: &[u8]) -> Result<()> {
    let mut rest = &bytes[2..];
    while let Some(offset) = rest.iter().position(|&b| b == 0xff) {
        rest = &rest[offset..];
        while let Some(tail) = rest.strip_prefix(&[0xff]) {
            rest = tail;
        }
        let Some((&marker, tail)) = rest.split_first() else {
            break;
        };
        rest = tail;
        match marker {
            0xd9 => return Ok(()),
            0 | 1 | 0xd0..=0xd7 => continue,
            _ => {
                let [a, b, ..] = *rest else { break };
                let size = u16::from_be_bytes([a, b]) as usize;
                if size < 2 || size > rest.len() {
                    break;
                }
                rest = &rest[size..];
            }
        }
    }
    Err(invalid("Incomplete JPEG"))
}

pub(super) fn preview_png(image: DynamicImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    let image = if image.width() > 2048 || image.height() > 2048 {
        image.thumbnail(2048, 2048)
    } else {
        image
    };
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(invalid)?;
    Ok(out.into_inner())
}

pub(super) fn decode(bytes: &[u8], key: &str) -> Result<DynamicImage> {
    let format = image::guess_format(bytes).map_err(invalid)?;
    if ImageFormat::from_path(key).ok() != Some(format)
        || !matches!(
            format,
            ImageFormat::Png
                | ImageFormat::Jpeg
                | ImageFormat::Bmp
                | ImageFormat::Gif
                | ImageFormat::WebP
        )
    {
        return Err(invalid("Unsupported image or extension mismatch"));
    }
    match format {
        ImageFormat::Png => check_png(bytes)?,
        ImageFormat::Jpeg => check_jpeg(bytes)?,
        ImageFormat::WebP => {
            // The decoder can finish a frame before reading all of its RIFF data.
            let size = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            if size > bytes.len() - 8 {
                return Err(invalid("Incomplete WebP"));
            }
        }
        _ => {}
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    let reader = || {
        let mut r = ImageReader::with_format(Cursor::new(bytes), format);
        r.limits(limits.clone());
        r
    };
    let (w, h) = reader().into_dimensions().map_err(invalid)?;
    if !(1..=16_000_000).contains(&(u64::from(w) * u64::from(h))) {
        return Err(invalid("Image pixel limit"));
    }
    // Keep just one frame for display. Bound both cumulative decode work
    // and frame count, even for tiny frames with long animations.
    let animation = |frames: image::Frames<'_>| {
        let mut first = None;
        let mut budget = 128 * 1024 * 1024;
        for (index, frame) in frames.enumerate() {
            let frame = frame.map_err(invalid)?;
            if index >= 512 || frame.buffer().len() > budget {
                return Err(invalid("Animation limit"));
            }
            budget -= frame.buffer().len();
            first.get_or_insert_with(|| DynamicImage::ImageRgba8(frame.into_buffer()));
        }
        first.ok_or_else(|| invalid("No image frames"))
    };
    let input = Cursor::new(bytes);
    match format {
        ImageFormat::Jpeg => validate_jpeg_scan(bytes)?,
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(input).map_err(invalid)?;
            decoder.set_limits(limits.clone()).map_err(invalid)?;
            return animation(decoder.into_frames());
        }
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(input).map_err(invalid)?;
            decoder.set_limits(limits.clone()).map_err(invalid)?;
            if decoder.has_animation() {
                return animation(decoder.into_frames());
            }
        }
        ImageFormat::Png => {
            let decoder = image::codecs::png::PngDecoder::with_limits(input, limits.clone())
                .map_err(invalid)?;
            if decoder.is_apng().map_err(invalid)? {
                return animation(decoder.apng().map_err(invalid)?.into_frames());
            }
        }
        _ => {}
    }
    reader().decode().map_err(invalid)
}

// zune-jpeg 0.5.15 accepts some prematurely ended scans even in strict
// mode. Validate entropy-coded data with a decoder that treats premature
// markers and recovered pixels as errors, before the existing image decode.
// Keep the normal preview decoder/color conversion and the original bytes.
fn validate_jpeg_scan(bytes: &[u8]) -> Result<()> {
    let mut decoder = rusty_jpeg::decode::Decoder::new(bytes);
    decoder.set_strict(true);
    decoder.set_single_threaded(true);
    // The validator checks output bytes and progressive coefficient count
    // against this limit. i16 coefficients need two bytes each.
    decoder.set_max_decoding_buffer_size(64 * 1024 * 1024);
    decoder.decode().map(|_| ()).map_err(invalid)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileRef {
    pub token: u64,
    pub size: u64,
    // Stable link between a Send File path and its editable package key.
    pub binding: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Draft {
    pub manifest: Manifest,
    // Pass as text through IPC so the existing bounded parser owns depth checks.
    pub document: String,
    pub files: BTreeMap<String, FileRef>,
}

#[derive(Clone)]
struct Source {
    workspace: Workspace,
    key: String,
    size: u64,
}

impl Source {
    fn read(&self, limit: u64) -> Result<Vec<u8>> {
        let mut data = Vec::new();
        package::copy_bounded(
            safe_io::open_regular(&self.workspace.path().join(&self.key))?,
            &mut data,
            limit,
            &self.key,
        )?;
        Ok(data)
    }
}

/// A single copied subtree can outlive its original session. Only the
/// explicitly selected files are available to a subsequent paste.
#[derive(Default)]
pub struct Clipboard(BTreeMap<u64, Source>);

pub struct Editor {
    current: Example,
    files: BTreeMap<String, FileRef>,
    sources: BTreeMap<u64, Source>,
    next: u64,
}

impl Editor {
    pub fn create(id: &str, title: &str, template: &str, approved: &[String]) -> Result<Self> {
        if template_resource_sources(template)? != approved {
            return Err(invalid("Confirm the listed Send File dependencies"));
        }
        Self::new(Example::from_workspace(
            initialize(id, title, Some(template), true)?,
            Mode::Normal,
        )?)
    }
    pub fn new(current: Example) -> Result<Self> {
        current.require_valid()?;
        let mut editor = Self {
            current,
            files: BTreeMap::new(),
            sources: BTreeMap::new(),
            next: 1,
        };
        editor.index_files()?;
        Ok(editor)
    }

    fn index_files(&mut self) -> Result<()> {
        let root = self.current.workspace.path();
        let mut execution = BTreeSet::new();
        resources::visit_paths(&mut resources::read_template_wire(&root)?, |_, _, v| {
            execution.insert(
                v.as_str()
                    .ok_or_else(|| invalid("Missing path"))?
                    .to_owned(),
            );
            Ok(())
        })?;
        for (key, path) in package::files(&root)? {
            if !key.contains('/') {
                continue;
            }
            let source = Source {
                workspace: self.current.lease(),
                key: key.clone(),
                size: fs::metadata(path)?.len(),
            };
            if self.current.report.images.contains(&key) {
                decode(&source.read(MAX_IMAGE)?, &key)?;
            }
            let token = self.next;
            self.next += 1;
            self.files.insert(
                key.clone(),
                FileRef {
                    token,
                    size: source.size,
                    binding: execution.contains(&key).then_some(token),
                },
            );
            self.sources.insert(token, source);
        }
        Ok(())
    }

    pub fn current(&self) -> &Example {
        &self.current
    }

    pub fn save(&mut self, path: &Path, overwrite: bool) -> Result<()> {
        let path = std::path::absolute(path)?;
        self.current.pack(&path, overwrite)?;
        self.current.saved_archive = Some(path);
        Ok(())
    }

    pub fn draft(&self) -> Result<Draft> {
        Ok(Draft {
            manifest: self.current.manifest.clone(),
            document: serde_json::to_string(&self.current.document).map_err(invalid)?,
            files: self.files.clone(),
        })
    }
    /// A delayed cleanup may arrive while another import is in flight. Only
    /// collect handles already observed by the editor sending this request.
    pub fn retain(&mut self, history: &[u64], through: u64) {
        let mut keep: BTreeSet<_> = history.iter().copied().collect();
        keep.extend(self.files.values().map(|f| f.token));
        self.sources
            .retain(|id, _| *id > through || keep.contains(id))
    }
    pub fn import(&mut self, key: &str, data: &[u8], image: bool) -> Result<FileRef> {
        check_key(key)?;
        let size = data.len() as u64;
        if size > MAX_FILE
            || (image && size > MAX_IMAGE)
            || self.sources.len() >= MAX_FILES * 2
            || self.sources.values().map(|s| s.size).sum::<u64>() + size > 2 * MAX_TOTAL
        {
            return Err(invalid("File or editing history limit"));
        }
        if image {
            decode(data, key)?;
        }
        let workspace = Workspace::new()?;
        let path = workspace.path().join(key);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::File::create_new(path)?.write_all(data)?;
        let token = self.next;
        self.next += 1;
        self.sources.insert(
            token,
            Source {
                workspace,
                key: key.to_string(),
                size,
            },
        );
        Ok(FileRef {
            token,
            size,
            binding: None,
        })
    }

    fn source(&self, token: u64) -> Result<&Source> {
        self.sources
            .get(&token)
            .ok_or_else(|| invalid("Expired asset"))
    }
    pub fn copy_files(&self, tokens: &[u64]) -> Result<Clipboard> {
        let mut files = BTreeMap::new();
        for &token in tokens {
            files.insert(token, self.source(token)?.clone());
        }
        Ok(Clipboard(files))
    }
    pub fn paste_files(&mut self, clipboard: &Clipboard) -> Result<BTreeMap<u64, FileRef>> {
        if self.sources.len() + clipboard.0.len() > MAX_FILES * 2
            || self
                .sources
                .values()
                .chain(clipboard.0.values())
                .map(|s| s.size)
                .sum::<u64>()
                > MAX_TOTAL * 2
        {
            return Err(invalid("File or editing history limit"));
        }
        let mut files = BTreeMap::new();
        for (&old, source) in &clipboard.0 {
            let token = self.next;
            self.next += 1;
            self.sources.insert(token, source.clone());
            files.insert(
                old,
                FileRef {
                    token,
                    size: source.size,
                    binding: None,
                },
            );
        }
        Ok(files)
    }
    pub fn preview(&self, token: u64, key: &str) -> Result<Vec<u8>> {
        check_key(key)?;
        let source = self.source(token)?;
        let image = decode(&source.read(MAX_IMAGE)?, key)?;
        preview_png(image)
    }
    pub fn save_file(&self, token: u64, destination: &Path) -> Result<()> {
        let source = self.source(token)?;
        let (parent, name) = safe_io::destination(destination)?;
        let stage = safe_io::Staging::new(&parent, ".example-attachment-")?;
        let mut output = tempfile::NamedTempFile::new_in(stage.directory().path())?;
        package::copy_bounded(
            safe_io::open_regular(&source.workspace.path().join(&source.key))?,
            output.as_file_mut(),
            MAX_FILE,
            &source.key,
        )?;
        output.as_file().sync_all()?;
        stage.publish_file(&parent, &name, output, false)
    }

    fn bindings(&self) -> Result<BTreeMap<String, u64>> {
        let mut map = BTreeMap::new();
        for (key, file) in &self.files {
            if let Some(id) = file.binding {
                map.insert(
                    resources::worker_path(&self.current.workspace.path(), key)?,
                    id,
                );
            }
        }
        Ok(map)
    }
    /// List all recognized execution references by stable draft binding.
    /// Use the canonical Core traversal, including FG/BG and nested steps.
    pub fn execution_references(&self, template: &str) -> Result<BTreeMap<u64, Vec<String>>> {
        let bindings = self.bindings()?;
        let mut refs: BTreeMap<u64, Vec<String>> = BTreeMap::new();
        let mut wire = resources::template_wire(template)?;
        resources::visit_paths(&mut wire, |kind, location, value| {
            let path = value
                .as_str()
                .ok_or_else(|| invalid("Missing Send File path"))?;
            if let Some(id) = bindings.get(path) {
                refs.entry(*id)
                    .or_default()
                    .push(format!("{kind} / {location}"));
            }
            Ok(())
        })?;
        Ok(refs)
    }
    pub fn pending(&self, template: &str) -> Result<Vec<String>> {
        let map = self.bindings()?;
        Ok(template_resource_sources(template)?
            .into_iter()
            .filter(|p| !map.contains_key(p))
            .collect())
    }

    /// Build a new snapshot. Only previously resolved paths or newly
    /// approved, exact source paths may enter the packaged Template.
    pub fn revise(&self, template: &str, draft: Draft, approved: &[String]) -> Result<Self> {
        self.revise_workflow(template, draft, approved, &[])
    }
    /// Retire persistent identities even when a deleted Template ID has
    /// already been reused between two publications.
    pub fn revise_workflow(
        &self,
        template: &str,
        draft: Draft,
        approved: &[String],
        retired: &[String],
    ) -> Result<Self> {
        self.revise_snapshot(template, draft, approved, retired, None)
    }

    /// The main Workflow editor supplies its explicit identity transaction.
    /// Teaching drafts and their undo history cannot change this mapping.
    pub fn revise_with_identities(
        &self,
        template: &str,
        draft: Draft,
        approved: &[String],
        identities: &[super::model::Identity],
    ) -> Result<Self> {
        self.revise_snapshot(template, draft, approved, &[], Some(identities))
    }

    fn revise_snapshot(
        &self,
        template: &str,
        draft: Draft,
        approved: &[String],
        retired: &[String],
        identities: Option<&[super::model::Identity]>,
    ) -> Result<Self> {
        if draft.document.len() as u64 > MAX_JSON
            || draft.files.len() > MAX_FILES
            || self.pending(template)? != approved
        {
            return Err(invalid(
                "Oversized draft or unconfirmed Send File dependencies",
            ));
        }
        let bindings = self.bindings()?;
        let mut wire = resources::template_wire(template)?;
        let workspace = Workspace::new()?;
        let root = workspace.path();
        let mut left = MAX_TOTAL;
        let mut keys = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut tokens = BTreeSet::new();
        for (key, file) in &draft.files {
            check_key(key)?;
            if !tokens.insert(file.token) || !names.insert(key.to_ascii_lowercase()) {
                return Err(invalid("Duplicate asset name"));
            }
            if let Some(id) = file.binding
                && keys.insert(id, key).is_some()
            {
                return Err(invalid("Duplicate binding"));
            }
            let source = self.source(file.token)?;
            let path = root.join(key);
            package::copy_file(
                &source.workspace.path().join(&source.key),
                &path,
                MAX_FILE.min(left),
            )?;
            left -= fs::metadata(path)?.len();
        }
        let mut added = BTreeMap::new();
        let mut index = 0;
        for path in approved {
            resources::validate_import_path(path)?;
            // Generated files live directly under resources/. A folded key
            // can also be occupied by an implicit directory in the package.
            let key = loop {
                let key = format!("resources/import-{}-{index}.bin", self.next);
                index += 1;
                let prefix = format!("{key}/");
                let directory_exists = names
                    .range(prefix.clone()..)
                    .next()
                    .is_some_and(|name| name.starts_with(&prefix));
                if !directory_exists && names.insert(key.clone()) {
                    break key;
                }
            };
            let destination = root.join(&key);
            package::copy_file(Path::new(path), &destination, MAX_FILE.min(left))?;
            left -= fs::metadata(destination)?.len();
            added.insert(path, key);
        }
        resources::visit_paths(&mut wire, |_, _, v| {
            let path = v
                .as_str()
                .ok_or_else(|| invalid("Missing Send File path"))?;
            let key = match bindings.get(path) {
                Some(id) => keys.get(id).copied(),
                None => added.get(&path.to_owned()),
            }
            .ok_or_else(|| invalid("Missing execution resource"))?;
            *v = Value::String(key.clone());
            Ok(())
        })?;
        let mut manifest = draft.manifest;
        manifest.required_tools = validate::required_tools(&wire).into_iter().collect();
        manifest.modified_at =
            chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now()).to_rfc3339();
        let metadata = serde_json::to_vec(&manifest).map_err(invalid)?;
        if metadata.len() as u64 > MAX_MANIFEST {
            return Err(invalid("Manifest too large"));
        }
        fs::write(root.join("manifest.json"), metadata)?;
        fs::write(root.join("document.json"), draft.document)?;
        // Teaching history cannot roll back or forge Workflow identities.
        let path = root.join("document.json");
        let mut document = package::read_document(&path)?;
        if let Some(identities) = identities {
            // Preserve the previous records, including tombstones, across
            // publication. Only the main window supplies continuity.
            let kinds: BTreeMap<_, _> = identities
                .iter()
                .map(|identity| (&identity.id, identity.kind))
                .collect();
            if self
                .current
                .document
                .identities
                .iter()
                .any(|old| kinds.get(&old.id) != Some(&old.kind))
            {
                return Err(invalid("Missing or changed persistent identity"));
            }
            document.identities = identities.to_vec();
        } else {
            document
                .identities
                .clone_from(&self.current.document.identities);
            let mut used: BTreeSet<_> = document.identities.iter().map(|i| i.id.clone()).collect();
            let retired: BTreeSet<_> = retired.iter().collect();
            for (kind, prefix, mut remaining) in [
                (
                    super::model::IdentityKind::Step,
                    "step",
                    validate::step_ids(&wire),
                ),
                (
                    super::model::IdentityKind::Tool,
                    "tool",
                    validate::tool_ids(&wire),
                ),
            ] {
                for identity in document.identities.iter_mut().filter(|i| i.kind == kind) {
                    if let Some(target) = &identity.target
                        && (retired.contains(&identity.id) || !remaining.remove(target))
                    {
                        identity.deleted_target = identity.target.take();
                    }
                }
                let mut counter = 0;
                for target in remaining {
                    let id = loop {
                        counter += 1;
                        let id = format!("{prefix}-{counter}");
                        if used.insert(id.clone()) {
                            break id;
                        }
                    };
                    document.identities.push(super::model::Identity {
                        id,
                        kind,
                        target: Some(target),
                        deleted_target: None,
                    });
                }
            }
        }
        fs::write(&path, serde_json::to_vec(&document).map_err(invalid)?)?;
        package::write_json(&root.join("template.json"), &wire)?;
        let mut current = Example::from_workspace(workspace, Mode::Normal)?;
        current.require_valid()?;
        current.source.clone_from(&self.current.source);
        current
            .saved_archive
            .clone_from(&self.current.saved_archive);
        let mut result = Self {
            current,
            files: BTreeMap::new(),
            sources: self.sources.clone(),
            next: self.next,
        };
        result.index_files()?;
        // Keep the stable token, but point it at the identical bytes in
        // the new snapshot. Otherwise each new dependency pins an entire
        // older package even when no history or clipboard needs it.
        for (key, old) in draft.files {
            let new = result
                .files
                .get_mut(&key)
                .ok_or_else(|| invalid("Missing asset"))?;
            let source = result
                .sources
                .remove(&new.token)
                .ok_or_else(|| invalid("Missing asset source"))?;
            result.sources.insert(old.token, source);
            new.token = old.token;
            if new.binding.is_some() {
                new.binding = old.binding;
            }
        }
        // A history-only token may need bytes no longer in the new package.
        // Retain just that file, not the rest of the previous package.
        let previous_root = self.current.workspace.path();
        for source in result.sources.values_mut() {
            if source.workspace.path() == previous_root {
                let workspace = Workspace::new()?;
                package::copy_file(
                    &previous_root.join(&source.key),
                    &workspace.path().join(&source.key),
                    MAX_FILE,
                )?;
                source.workspace = workspace;
            }
        }
        Ok(result)
    }
}
fn check_key(key: &str) -> Result<()> {
    package::key(key, false)?;
    if !key.starts_with("assets/") && !key.starts_with("resources/") {
        return Err(invalid("Invalid asset key"));
    }
    Ok(())
}
