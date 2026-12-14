use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use serde_json::Value;

use crate::{template::Template, workflow::StepId};

use super::{Diagnostic, MAX_IMAGE, Mode, Report, Result, model::*, package, resources};

const MAX_COMPONENTS: usize = 5000;
const MAX_COMPONENT_DEPTH: usize = 20;
const MAX_GRAPHICS: usize = 1000;
const MAX_GRAPHIC_GROUP_DEPTH: usize = 20;
const MAX_PIXELS: usize = 16_000_000;
const MAX_TEXT: usize = 1024 * 1024;

fn invalid(location: &str, message: impl ToString) -> Diagnostic {
    Diagnostic::error("invalid-data", location, message)
}

fn check(condition: bool, location: &str, message: &str) -> Result<()> {
    if !condition {
        return Err(invalid(location, message));
    }
    Ok(())
}

fn image_header_error() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid image header")
}

// BMP dimensions are u16 in BITMAPCOREHEADER, unsigned in OS/2 2.x,
// and signed in Windows info headers (negative height means top-down).
fn bmp_dimensions(reader: &mut (impl Read + Seek), file_size: u64) -> io::Result<(usize, usize)> {
    reader.seek(SeekFrom::Start(14))?;
    let mut size = [0; 4];
    reader.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size);
    let supported = matches!(size, 12 | 16 | 40 | 52 | 56 | 64 | 108 | 124);
    if !supported || 14 + u64::from(size) > file_size {
        return Err(image_header_error());
    }
    let mut header = [0; 120];
    reader.read_exact(&mut header[..size as usize - 4])?;
    if size == 12 {
        let width = u16::from_le_bytes([header[0], header[1]]);
        let height = u16::from_le_bytes([header[2], header[3]]);
        return Ok((usize::from(width), usize::from(height)));
    }
    let width = [header[0], header[1], header[2], header[3]];
    let height = [header[4], header[5], header[6], header[7]];
    if matches!(size, 16 | 64) {
        return Ok((
            u32::from_le_bytes(width) as usize,
            u32::from_le_bytes(height) as usize,
        ));
    }
    let width = i32::from_le_bytes(width);
    let height = i32::from_le_bytes(height);
    if width <= 0 || height == 0 {
        return Err(image_header_error());
    }
    Ok((width as usize, height.unsigned_abs() as usize))
}

// Only inspect the bounded JPEG header before the first scan. Marker fill
// bytes are legal; segment lengths must advance within the same file.
fn jpeg_dimensions(reader: &mut (impl Read + Seek), file_size: u64) -> io::Result<(usize, usize)> {
    reader.seek(SeekFrom::Start(2))?;
    let mut marker = [0; 1];
    loop {
        reader.read_exact(&mut marker)?;
        if marker[0] != 0xff {
            return Err(image_header_error());
        }
        while marker[0] == 0xff {
            reader.read_exact(&mut marker)?;
        }
        if marker[0] == 0x01 {
            continue; // Standalone TEM marker.
        }
        if matches!(marker[0], 0x00 | 0xd0..=0xda) {
            return Err(image_header_error());
        }
        let mut length = [0; 2];
        reader.read_exact(&mut length)?;
        let length = u16::from_be_bytes(length);
        if length < 2 {
            return Err(image_header_error());
        }
        let end = reader.stream_position()? + u64::from(length - 2);
        if end > file_size {
            return Err(image_header_error());
        }
        let is_frame = (0xc0..=0xcf).contains(&marker[0]);
        if is_frame && !matches!(marker[0], 0xc4 | 0xc8 | 0xcc) {
            if length < 8 {
                return Err(image_header_error());
            }
            let mut frame = [0; 6];
            reader.read_exact(&mut frame)?;
            if frame[5] == 0 || length != 8 + 3 * u16::from(frame[5]) {
                return Err(image_header_error());
            }
            let height = u16::from_be_bytes([frame[1], frame[2]]);
            let width = u16::from_be_bytes([frame[3], frame[4]]);
            return Ok((usize::from(width), usize::from(height)));
        }
        reader.seek(SeekFrom::Start(end))?;
    }
}

fn identifier(value: &str, location: &str) -> Result<()> {
    check(
        value.len() <= 128 && StepId::new(value).is_ok(),
        location,
        "expected a lowercase identifier of 1..=128 characters",
    )
}

fn color(value: &str, location: &str) -> Result<()> {
    check(
        matches!(value.len(), 7 | 9)
            && value.starts_with('#')
            && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
        location,
        "expected #RRGGBB or #RRGGBBAA",
    )
}

fn number(value: f64, min: f64, max: f64, location: &str) -> Result<()> {
    check(
        value.is_finite() && (min..=max).contains(&value),
        location,
        "numeric value outside allowed range",
    )
}

fn dimension(value: f64, location: &str) -> Result<()> {
    number(value, 0.01, 100_000.0, location)
}

fn spacing(value: f64, location: &str) -> Result<()> {
    number(value, 0.0, 10_000.0, location)
}

fn optional_color(value: Option<&str>, location: &str) -> Result<()> {
    if let Some(value) = value {
        color(value, location)?;
    }
    Ok(())
}

fn optional_dimension(value: Option<f64>, location: &str) -> Result<()> {
    if let Some(value) = value {
        dimension(value, location)?;
    }
    Ok(())
}

fn bounded_values(value: &Value, location: &str) -> Result<()> {
    match value {
        Value::String(value) => check(value.len() <= MAX_TEXT, location, "text exceeds byte limit"),
        Value::Array(values) => {
            check(
                values.len() <= 100_000,
                location,
                "array exceeds item limit",
            )?;
            for value in values {
                bounded_values(value, location)?;
            }
            Ok(())
        }
        Value::Object(values) => {
            for value in values.values() {
                bounded_values(value, location)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn step_ids(wire: &Value) -> BTreeSet<String> {
    fn walk(nodes: &Value, ids: &mut BTreeSet<String>) {
        if let Some(nodes) = nodes.as_array() {
            for step in nodes {
                if let Some(id) = step["id"].as_str() {
                    ids.insert(id.to_owned());
                }
                match step["type"].as_str() {
                    Some("for" | "while") => walk(&step["steps"], ids),
                    Some("if") => {
                        walk(&step["then_steps"], ids);
                        walk(&step["else_steps"], ids);
                    }
                    _ => {}
                }
            }
        }
    }
    let mut ids = BTreeSet::new();
    walk(&wire["workflow"]["steps"], &mut ids);
    ids
}

pub(super) fn tool_ids(wire: &Value) -> BTreeSet<String> {
    wire["tool_instances"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|instance| instance["id"].as_str().map(str::to_owned))
        .collect()
}

pub(super) fn required_tools(wire: &Value) -> BTreeSet<String> {
    wire["tool_instances"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|instance| instance["tool"].as_str().map(str::to_owned))
        .collect()
}

fn chart_ids(wire: &Value) -> BTreeSet<String> {
    wire["output_views"]["charts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|chart| chart["id"].as_str().map(str::to_owned))
        .collect()
}

fn validate_identities<'a>(
    identities: &'a [Identity],
    wire: &Value,
) -> Result<BTreeMap<&'a str, &'a Identity>> {
    let steps = step_ids(wire);
    let tools = tool_ids(wire);
    let mut seen_steps = BTreeSet::new();
    let mut seen_tools = BTreeSet::new();
    let mut mapping = BTreeMap::new();

    for (index, identity) in identities.iter().enumerate() {
        let location = format!("document.json/identities/{index}");
        identifier(&identity.id, &location)?;
        check(
            mapping.insert(identity.id.as_str(), identity).is_none(),
            &location,
            "duplicate persistent identity",
        )?;
        match (&identity.target, &identity.deleted_target) {
            (Some(target), None) => {
                let (expected, seen) = match identity.kind {
                    IdentityKind::Step => (&steps, &mut seen_steps),
                    IdentityKind::Tool => (&tools, &mut seen_tools),
                };
                check(
                    expected.contains(target) && seen.insert(target.clone()),
                    &location,
                    "unknown or multiply mapped Template target",
                )?;
            }
            (None, Some(target)) => {
                check(
                    StepId::new(target).is_ok(),
                    &location,
                    "invalid former Template target",
                )?;
            }
            _ => {
                return Err(invalid(
                    &location,
                    "exactly one of target and deleted_target is required",
                ));
            }
        }
    }
    check(
        steps == seen_steps && tools == seen_tools,
        "document.json/identities",
        "every current Step and Tool must have one active identity",
    )?;
    Ok(mapping)
}

struct Context<'a> {
    root: &'a Path,
    mode: Mode,
    report: Report,
    used: BTreeSet<String>,
    images: BTreeSet<String>,
    identities: BTreeMap<&'a str, &'a Identity>,
    charts: BTreeSet<String>,
    component_ids: BTreeSet<String>,
    component_count: usize,
}

impl Context<'_> {
    fn unresolved(&mut self, location: &str, target: &str) {
        let message = format!("reference to unavailable identity {target:?}");
        let diagnostic = match self.mode {
            Mode::Normal => Diagnostic::warning("unresolved-reference", location, message),
            Mode::Strict => Diagnostic::error("unresolved-reference", location, message),
        };
        self.report.diagnostics.push(diagnostic);
    }

    fn reference(&mut self, id: &str, kind: IdentityKind, location: &str) -> Result<()> {
        let identity = self
            .identities
            .get(id)
            .ok_or_else(|| invalid(location, "reference has no identity record"))?;
        check(identity.kind == kind, location, "reference kind mismatch")?;
        if identity.target.is_none() {
            self.unresolved(location, id);
        }
        Ok(())
    }

    fn asset(&mut self, key: &str, image: bool, location: &str) -> Result<()> {
        let path = resources::package_path(self.root, key)
            .map_err(|error| Diagnostic::error("resource", location, error))?;
        if image && self.images.insert(key.to_owned()) {
            let file_size = fs::metadata(&path)?.len();
            check(file_size <= MAX_IMAGE, location, "image exceeds byte limit")?;
            let mut reader = std::io::BufReader::new(fs::File::open(&path)?);
            let kind =
                imagesize::reader_type(&mut reader).map_err(|error| invalid(location, error))?;
            let suffix = key.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            let matches_suffix = match kind {
                imagesize::ImageType::Png => suffix == "png",
                imagesize::ImageType::Jpeg => matches!(suffix.as_str(), "jpg" | "jpeg"),
                imagesize::ImageType::Bmp => suffix == "bmp",
                imagesize::ImageType::Gif => suffix == "gif",
                imagesize::ImageType::Webp => suffix == "webp",
                _ => false,
            };
            check(
                matches_suffix,
                location,
                "image type and extension mismatch",
            )?;
            let (width, height) = match kind {
                imagesize::ImageType::Bmp => bmp_dimensions(&mut reader, file_size),
                imagesize::ImageType::Jpeg => jpeg_dimensions(&mut reader, file_size),
                _ => {
                    let dimensions =
                        imagesize::size(&path).map_err(|error| invalid(location, error))?;
                    Ok((dimensions.width, dimensions.height))
                }
            }
            .map_err(|error| invalid(location, error))?;
            check(
                width > 0
                    && height > 0
                    && width
                        .checked_mul(height)
                        .is_some_and(|pixels| pixels <= MAX_PIXELS),
                location,
                "image pixel count exceeds limit",
            )?;
        }
        self.used.insert(key.to_owned());
        Ok(())
    }

    fn components(&mut self, components: &[Component], depth: usize) -> Result<()> {
        for component in components {
            let location = format!("document.json/component/{}", component.id);
            self.component_count += 1;
            check(
                self.component_count <= MAX_COMPONENTS && depth <= MAX_COMPONENT_DEPTH,
                &location,
                "component count or depth exceeds limit",
            )?;
            identifier(&component.id, &location)?;
            check(
                self.component_ids.insert(component.id.clone()),
                &location,
                "duplicate component ID",
            )?;
            if let Some(common) = &component.common {
                validate_common(common, &location)?;
            }
            match &component.content {
                ComponentContent::Heading(props) => {
                    check(
                        (1..=3).contains(&props.level),
                        &location,
                        "heading level must be 1..=3",
                    )?;
                    optional_dimension(props.font_size, &location)?;
                    optional_color(props.color.as_deref(), &location)?;
                }
                ComponentContent::RichText(props) => rich_text(props, &location)?,
                ComponentContent::Image(props) => self.asset(&props.asset, true, &location)?,
                ComponentContent::Table(props) => {
                    let columns = props
                        .headers
                        .as_ref()
                        .map_or_else(|| props.rows.first().map_or(0, Vec::len), Vec::len);
                    check(
                        (1..=100).contains(&columns)
                            && props.rows.len() <= 1000
                            && props.rows.iter().all(|row| row.len() == columns),
                        &location,
                        "table must be rectangular and within row/column limits",
                    )?;
                }
                ComponentContent::Callout(props) => rich_text(&props.text, &location)?,
                ComponentContent::CodeBlock(_) => {}
                ComponentContent::FileAttachment(props) => {
                    self.asset(&props.file, false, &location)?;
                }
                ComponentContent::Column(props) => {
                    spacing(props.gap, &location)?;
                    self.components(&props.children, depth + 1)?;
                }
                ComponentContent::Row(props) => {
                    spacing(props.gap, &location)?;
                    check(
                        props.widths.len() == props.children.len(),
                        &location,
                        "row requires one width ratio per child",
                    )?;
                    for width in &props.widths {
                        check(
                            width.is_finite() && *width > 0.0,
                            &location,
                            "row width ratios must be finite and positive",
                        )?;
                    }
                    self.components(&props.children, depth + 1)?;
                }
                ComponentContent::Grid(props) => {
                    spacing(props.gap, &location)?;
                    check(
                        (1..=100).contains(&props.columns),
                        &location,
                        "invalid grid column count",
                    )?;
                    self.components(&props.children, depth + 1)?;
                }
                ComponentContent::Panel(props) => self.components(&props.children, depth + 1)?,
                ComponentContent::Divider(props) => {
                    dimension(props.thickness, &location)?;
                    color(&props.color, &location)?;
                }
                ComponentContent::Spacer(props) => spacing(props.size, &location)?,
                ComponentContent::StepReference(props) => {
                    self.reference(&props.identity, IdentityKind::Step, &location)?;
                }
                ComponentContent::WorkflowOverview(props) => {
                    let mut roots = BTreeSet::new();
                    for root in &props.roots {
                        check(roots.insert(root), &location, "duplicate overview root")?;
                        self.reference(root, IdentityKind::Step, &location)?;
                    }
                }
                ComponentContent::ToolReference(props) => {
                    self.reference(&props.identity, IdentityKind::Tool, &location)?;
                }
                ComponentContent::ChartReference(props) => {
                    identifier(&props.chart_id, &location)?;
                    if !self.charts.contains(&props.chart_id) {
                        self.unresolved(&location, &props.chart_id);
                    }
                    if let Some(image) = &props.expected_image {
                        self.asset(image, true, &location)?;
                    }
                }
                ComponentContent::GraphicCanvas(props) => {
                    dimension(props.width, &location)?;
                    dimension(props.height, &location)?;
                    check(
                        (props.mode == CanvasMode::Annotation) == props.background.is_some(),
                        &location,
                        "Annotation requires a background; Diagram has no image background",
                    )?;
                    if let Some(background) = &props.background {
                        self.asset(&background.asset, true, &location)?;
                    }
                    self.graphics(&props.objects, &mut BTreeSet::new(), &mut 0, 0, &location)?;
                }
            }
        }
        Ok(())
    }

    fn graphics(
        &mut self,
        objects: &[GraphicObject],
        ids: &mut BTreeSet<String>,
        count: &mut usize,
        group_depth: usize,
        location: &str,
    ) -> Result<()> {
        for object in objects {
            let location = format!("{location}/graphic/{}", object.id);
            *count += 1;
            check(
                *count <= MAX_GRAPHICS,
                &location,
                "graphic count exceeds limit",
            )?;
            identifier(&object.id, &location)?;
            check(
                ids.insert(object.id.clone()),
                &location,
                "duplicate graphic ID",
            )?;
            let [a, b, c, d, e, f] = object.transform;
            for value in [a, b, c, d, e, f] {
                number(value, -1_000_000.0, 1_000_000.0, &location)?;
            }
            check(
                (a * d - b * c).abs() > 1e-12,
                &location,
                "singular transform",
            )?;
            number(object.opacity, 0.0, 1.0, &location)?;
            match &object.shape {
                GraphicShape::Text(props) => {
                    dimension(props.width, &location)?;
                    dimension(props.font_size, &location)?;
                    color(&props.color, &location)?;
                }
                GraphicShape::Rectangle(props) => {
                    dimension(props.width, &location)?;
                    dimension(props.height, &location)?;
                    number(
                        props.radius,
                        0.0,
                        props.width.min(props.height) / 2.0,
                        &location,
                    )?;
                    paint(&props.paint, &location)?;
                }
                GraphicShape::Ellipse(props) => {
                    dimension(props.width, &location)?;
                    dimension(props.height, &location)?;
                    paint(&props.paint, &location)?;
                }
                GraphicShape::Line(props) => {
                    point(&props.start, &location)?;
                    point(&props.end, &location)?;
                    stroke(&props.stroke, &location)?;
                }
                GraphicShape::Arrow(props) => {
                    point(&props.start, &location)?;
                    point(&props.end, &location)?;
                    stroke(&props.stroke, &location)?;
                    dimension(props.head_size, &location)?;
                }
                GraphicShape::Image(props) => {
                    dimension(props.width, &location)?;
                    dimension(props.height, &location)?;
                    self.asset(&props.asset, true, &location)?;
                }
                GraphicShape::Freehand(props) => {
                    check(
                        (2..=10_000).contains(&props.points.len()),
                        &location,
                        "freehand point count must be 2..=10000",
                    )?;
                    for coordinate in &props.points {
                        point(coordinate, &location)?;
                    }
                    stroke(&props.stroke, &location)?;
                }
                GraphicShape::Group(props) => {
                    check(!props.children.is_empty(), &location, "empty graphic group")?;
                    check(
                        group_depth < MAX_GRAPHIC_GROUP_DEPTH,
                        &location,
                        "graphic group depth exceeds limit",
                    )?;
                    self.graphics(&props.children, ids, count, group_depth + 1, &location)?;
                }
            }
        }
        Ok(())
    }
}

fn point(value: &Point, location: &str) -> Result<()> {
    number(value.x, -1_000_000.0, 1_000_000.0, location)?;
    number(value.y, -1_000_000.0, 1_000_000.0, location)
}

fn stroke(value: &Stroke, location: &str) -> Result<()> {
    dimension(value.width, location)?;
    color(&value.color, location)
}

fn paint(value: &Paint, location: &str) -> Result<()> {
    optional_color(value.fill.as_deref(), location)?;
    if let Some(value) = &value.stroke {
        stroke(value, location)?;
    }
    Ok(())
}

fn validate_common(value: &Common, location: &str) -> Result<()> {
    optional_dimension(value.width, location)?;
    optional_dimension(value.height, location)?;
    optional_color(value.background.as_deref(), location)?;
    for edges in [&value.margin, &value.padding].into_iter().flatten() {
        for amount in [edges.top, edges.right, edges.bottom, edges.left] {
            spacing(amount, location)?;
        }
    }
    if let Some(border) = &value.border {
        spacing(border.width, location)?;
        spacing(border.radius, location)?;
        color(&border.color, location)?;
    }
    Ok(())
}

fn rich_text(value: &RichText, location: &str) -> Result<()> {
    for block in &value.blocks {
        let paragraphs = match block {
            RichBlock::Paragraph(paragraph) => std::slice::from_ref(paragraph),
            RichBlock::BulletList(list) | RichBlock::OrderedList(list) => list.items.as_slice(),
        };
        for paragraph in paragraphs {
            for span in &paragraph.spans {
                if let Some(style) = &span.style {
                    optional_dimension(style.font_size, location)?;
                    optional_color(style.color.as_deref(), location)?;
                    optional_color(style.highlight.as_deref(), location)?;
                    if let Some(link) = &style.link {
                        let target = link
                            .strip_prefix("https://")
                            .or_else(|| link.strip_prefix("http://"));
                        check(
                            target.is_some_and(|target| {
                                !target.is_empty()
                                    && !target.starts_with(['/', '?', '#'])
                                    && url::Url::parse(link).is_ok()
                                    && !target
                                        .chars()
                                        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
                            }),
                            location,
                            "only explicit HTTP(S) links are allowed",
                        )?;
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn validate(root: &Path, mode: Mode) -> Result<(Manifest, Document, Template, Report)> {
    let files = package::files(root)?;
    let manifest = package::read_manifest(&root.join("manifest.json"))?;
    let document = package::read_document(&root.join("document.json"))?;
    let wire = resources::read_template_wire(root)?;
    check(
        manifest.version == 1,
        "manifest.json/version",
        "unsupported version",
    )?;
    check(
        document.version == 1,
        "document.json/version",
        "unsupported version",
    )?;
    identifier(&manifest.id, "manifest.json/id")?;
    check(
        !manifest.title.trim().is_empty(),
        "manifest.json/title",
        "title is empty",
    )?;
    check(
        !manifest.language.is_empty()
            && manifest.language.len() <= 35
            && manifest.language.split('-').all(|part| {
                !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            }),
        "manifest.json/language",
        "invalid language tag",
    )?;
    let created = chrono::DateTime::parse_from_rfc3339(&manifest.created_at)
        .map_err(|error| invalid("manifest.json/created_at", error))?;
    let modified = chrono::DateTime::parse_from_rfc3339(&manifest.modified_at)
        .map_err(|error| invalid("manifest.json/modified_at", error))?;
    check(
        modified >= created,
        "manifest.json/modified_at",
        "modification precedes creation",
    )?;
    let expected = required_tools(&wire);
    let actual: BTreeSet<_> = manifest.required_tools.iter().cloned().collect();
    check(
        expected == actual && actual.len() == manifest.required_tools.len(),
        "manifest.json/required_tools",
        "required_tools must equal distinct Template tool types",
    )?;
    bounded_values(
        &serde_json::to_value(&manifest).map_err(|error| invalid("manifest.json", error))?,
        "manifest.json",
    )?;
    bounded_values(
        &serde_json::to_value(&document).map_err(|error| invalid("document.json", error))?,
        "document.json",
    )?;
    let identities = validate_identities(&document.identities, &wire)?;
    let (template, used) = resources::resolve(root, &wire)?;
    let mut context = Context {
        root,
        mode,
        report: Report::default(),
        used,
        images: BTreeSet::new(),
        identities,
        charts: chart_ids(&wire),
        component_ids: BTreeSet::new(),
        component_count: 0,
    };
    if let Some(cover) = &manifest.cover {
        context.asset(cover, true, "manifest.json/cover")?;
    }
    context.components(&document.components, 1)?;
    for (name, _) in files {
        if (name.starts_with("assets/") || name.starts_with("resources/"))
            && !context.used.contains(&name)
        {
            context.report.diagnostics.push(Diagnostic::warning(
                "unused-file",
                &name,
                "unreferenced file is retained",
            ));
        }
    }
    context.report.images = std::mem::take(&mut context.images);
    let report = std::mem::take(&mut context.report);
    drop(context);
    Ok((manifest, document, template, report))
}
