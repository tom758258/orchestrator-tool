use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::{self, BufWriter, Read, Write},
    path::Path,
};

use base64::{Engine, engine::general_purpose::STANDARD};

use super::{
    Diagnostic, Example, MAX_IMAGE, Result, SourcePath, editing, model::*, package, resources,
    safe_io,
};

mod graphic;
mod reference;

const MAX_HTML: u64 = 128 * 1024 * 1024;
const IMAGE_CACHE: usize = 16 * 1024 * 1024;

const STYLE: &str = "
:root{color-scheme:light;font:16px/1.55 system-ui,sans-serif;color:#172438;background:#fff}
*{box-sizing:border-box}
main{max-width:1060px;margin:auto;padding:clamp(12px,4vw,40px)}
h1,h2,h3{line-height:1.2;margin:.35em 0 .55em;overflow-wrap:anywhere}
a{color:#1558a0}nav,header{margin-bottom:1.5rem}nav ul{padding-inline-start:1.25rem}
article,.layout,.panel{display:grid;gap:.75rem;min-width:0}.component{max-width:100%;min-width:0;overflow-wrap:anywhere}
p{margin:.25em 0;white-space:pre-wrap}li{margin:.2em 0}li p{margin:0}
figure{margin:0}img{max-width:100%;vertical-align:middle}figcaption,.muted{color:#43546b}
.graphic-canvas{display:block;width:100%;height:auto;min-height:3px;max-height:4098px;overflow:hidden}
.table{overflow:auto}table{border-collapse:collapse;width:100%}th,td{border:1px solid #acb9c9;padding:.35em .65em;text-align:start;white-space:pre-wrap}
aside,.panel,.reference,pre,.attachment{border:1px solid #acb9c9;border-radius:.4rem;padding:.7em}
aside.information{border-inline-start:.35em solid #2671b5}aside.tip{border-inline-start:.35em solid #269265}
aside.warning{border-inline-start:.35em solid #a75e16}aside.danger{border-inline-start:.35em solid #a82828}
pre{white-space:pre-wrap;overflow-wrap:anywhere;margin:.3em 0;background:#f4f7fa}dt{font-weight:600}dd{margin-inline-start:1rem}hr{border:0;margin:.25em 0}
@media(max-width:660px){.layout{grid-template-columns:minmax(0,1fr)!important}}
";

struct Limited<W> {
    inner: W,
    remaining: u64,
}

impl<W: Write> Write for Limited<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other("HTML export exceeds 128 MiB"));
        }
        let count = self.inner.write(bytes)?;
        self.remaining -= count as u64;
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(super) fn export(example: &Example, path: &Path, overwrite: bool) -> Result<()> {
    let (parent, name) = safe_io::destination(path)?;
    check_source(example, &parent, &name)?;
    check_destination(&parent, &name, path, overwrite)?;
    let stage = safe_io::Staging::new(&parent, ".example-html-")?;
    let mut output = tempfile::NamedTempFile::new_in(stage.directory().path())?;
    let root = example.workspace.path();
    let wire = resources::read_template_wire(&root)?;
    let mut renderer = Renderer {
        out: Limited {
            inner: BufWriter::new(output.as_file_mut()),
            remaining: MAX_HTML,
        },
        root: &root,
        references: reference::References::new(&wire, &example.document.identities),
        images: BTreeMap::new(),
        cache_remaining: IMAGE_CACHE,
        zh: example
            .manifest
            .language
            .split('-')
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("zh")),
    };
    renderer.document(example)?;
    renderer.out.flush()?;
    drop(renderer);
    output.as_file().sync_all()?;
    // Rendering can take long enough for the destination to be replaced.
    // Recheck immediately before publication so a newly created Example
    // package or other non-HTML file is not destroyed by an earlier check.
    check_source(example, &parent, &name)?;
    check_destination(&parent, &name, path, overwrite)?;
    stage.publish_file(&parent, &name, output, overwrite)
}

fn check_destination(
    parent: &safe_io::Directory,
    name: &OsStr,
    path: &Path,
    overwrite: bool,
) -> Result<()> {
    match fs::symlink_metadata(parent.path().join(name)) {
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    // open_file rejects links, reparse points and non-regular files without
    // following them. Content, rather than the filename extension, decides
    // whether an existing file may be replaced: a package renamed to .html
    // must survive, while a previous HTML export may be overwritten.
    let mut file = parent.open_file(name)?;
    let length = file.metadata()?.len();
    let mut prefix = Vec::new();
    // Scan far enough to skip long leading comments or an XML prolog before
    // the document element; anything still unproven fails closed.
    Read::by_ref(&mut file)
        .take(64 * 1024)
        .read_to_end(&mut prefix)?;
    if !is_html_document(&prefix, length) {
        return Err(Diagnostic::error(
            "destination-not-html",
            path.display().to_string(),
            "choose a new HTML destination; overwrite only replaces an existing HTML file",
        ));
    }
    if !overwrite {
        return Err(Diagnostic::error(
            "destination-exists",
            path.display().to_string(),
            "HTML file already exists",
        ));
    }
    Ok(())
}

fn is_html_document(prefix: &[u8], length: u64) -> bool {
    // Browsers also read UTF-16 HTML identified by its byte order mark.
    let inspected = prefix.len() as u64;
    let decoded;
    let prefix = if let Some(rest) = prefix.strip_prefix(&[0xff, 0xfe]) {
        let Some(text) = decode_utf16(rest, u16::from_le_bytes) else {
            return false;
        };
        decoded = text.into_bytes();
        &decoded
    } else if let Some(rest) = prefix.strip_prefix(&[0xfe, 0xff]) {
        let Some(text) = decode_utf16(rest, u16::from_be_bytes) else {
            return false;
        };
        decoded = text.into_bytes();
        &decoded
    } else {
        prefix.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(prefix)
    };
    let mut bytes = trim_html_space(prefix);
    // Skip leading comments and processing instructions, including an XML
    // prolog. They prove nothing by themselves: an XML or SVG document and
    // a comment-only note must survive, while XHTML still qualifies through
    // the HTML doctype or root element that follows.
    let mut saw_markup = false;
    let mut saw_xml_prolog = false;
    loop {
        if let Some(rest) = bytes.strip_prefix(b"<!--") {
            let Some(end) = rest.windows(3).position(|window| window == b"-->") else {
                return false;
            };
            bytes = trim_html_space(&rest[end + 3..]);
        } else if let Some(rest) = bytes.strip_prefix(b"<?") {
            let Some(end) = rest.windows(2).position(|window| window == b"?>") else {
                return false;
            };
            // An XML prolog makes this an XML document unless the root is
            // XHTML; other processing instructions prove nothing either way.
            let target = &rest[..end];
            let target_end = target
                .iter()
                .position(|byte| is_html_space(*byte))
                .unwrap_or(target.len());
            saw_xml_prolog |= &target[..target_end] == b"xml";
            bytes = trim_html_space(&rest[end + 2..]);
        } else {
            break;
        }
        saw_markup = true;
    }
    if bytes.is_empty() {
        // An empty or whitespace-only placeholder contains nothing to lose.
        // Comment or prolog content is real content, and a file continuing
        // beyond the inspected prefix fails closed.
        return !saw_markup && length <= inspected;
    }
    if is_html_doctype(bytes) {
        return true;
    }
    is_html_root(bytes, saw_xml_prolog)
}

fn decode_utf16(bytes: &[u8], convert: fn([u8; 2]) -> u16) -> Option<String> {
    // A trailing odd byte is a truncated final unit in the inspected
    // prefix; the document element sits well before it.
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| convert(*pair))
        .collect();
    String::from_utf16(&units).ok()
}

fn is_html_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0c | b'\r')
}

fn trim_html_space(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !is_html_space(*byte))
        .unwrap_or(bytes.len());
    &bytes[start..]
}

fn is_html_doctype(bytes: &[u8]) -> bool {
    // <!DOCTYPE, then any HTML whitespace (tab and newline included), then
    // the html name. Legacy PUBLIC/SYSTEM identifiers may follow.
    let Some(rest) = bytes.get(..9) else {
        return false;
    };
    if !rest.eq_ignore_ascii_case(b"<!doctype") {
        return false;
    }
    let rest = &bytes[9..];
    if rest.first().is_none_or(|byte| !is_html_space(*byte)) {
        return false;
    }
    let rest = trim_html_space(rest);
    rest.get(..4)
        .is_some_and(|name| name.eq_ignore_ascii_case(b"html"))
        && rest
            .get(4)
            .is_none_or(|byte| is_html_space(*byte) || matches!(byte, b'>' | b'['))
}

fn is_html_root(bytes: &[u8], saw_xml_prolog: bool) -> bool {
    const XHTML: &[u8] = b"http://www.w3.org/1999/xhtml";
    let Some(rest) = bytes.strip_prefix(b"<") else {
        return false;
    };
    let name_end = rest
        .iter()
        .position(|byte| is_html_space(*byte) || matches!(byte, b'>' | b'/'))
        .unwrap_or(rest.len());
    let (prefix, local) = match rest[..name_end].iter().position(|byte| *byte == b':') {
        Some(colon) => (Some(&rest[..colon]), &rest[colon + 1..name_end]),
        None => (None, &rest[..name_end]),
    };
    let local_html = local.eq_ignore_ascii_case(b"html");
    if !local_html
        && !local.eq_ignore_ascii_case(b"head")
        && !local.eq_ignore_ascii_case(b"body")
        && !local.eq_ignore_ascii_case(b"title")
    {
        return false;
    }
    // In an XML document only the XHTML html root qualifies: a DocBook
    // title or a calibration body is data, not a previous HTML export.
    if saw_xml_prolog && !local_html {
        return false;
    }
    // The effective namespace, when declared, must be XHTML. This also
    // rejects namespaced XML roots without a prolog.
    let namespace = root_namespace(&rest[name_end..], prefix);
    match namespace {
        Some(Some(value)) => value == XHTML,
        // A prefixed root without its declaration in the tag, and an XML
        // html root without the XHTML namespace, are not proven HTML.
        Some(None) => prefix.is_none() && !saw_xml_prolog,
        None => false,
    }
}

/// The root tag's effective namespace: `Some(Some(value))` when declared,
/// `Some(None)` when the tag ends without one, `None` when the tag does not
/// end inside the inspected prefix.
fn root_namespace<'a>(mut rest: &'a [u8], prefix: Option<&[u8]>) -> Option<Option<&'a [u8]>> {
    let mut declared = None;
    loop {
        rest = trim_html_space(rest);
        match rest.first() {
            Some(b'>') => return Some(declared),
            Some(b'/') if rest.get(1) == Some(&b'>') => return Some(declared),
            None => return None,
            _ => {}
        }
        let name_end = rest
            .iter()
            .position(|byte| is_html_space(*byte) || matches!(byte, b'=' | b'>' | b'/'))
            .unwrap_or(rest.len());
        if name_end == 0 {
            return None;
        }
        let name = &rest[..name_end];
        rest = trim_html_space(&rest[name_end..]);
        let mut value = None;
        if rest.first() == Some(&b'=') {
            rest = trim_html_space(&rest[1..]);
            match rest.first() {
                Some(quote @ (b'"' | b'\'')) => {
                    let end = rest[1..].iter().position(|byte| byte == quote)?;
                    value = Some(&rest[1..1 + end]);
                    rest = &rest[end + 2..];
                }
                _ => {
                    let end = rest
                        .iter()
                        .position(|byte| is_html_space(*byte) || *byte == b'>')
                        .unwrap_or(rest.len());
                    value = Some(&rest[..end]);
                    rest = &rest[end..];
                }
            }
        }
        let wanted = match prefix {
            Some(prefix) => name
                .strip_prefix(b"xmlns:")
                .is_some_and(|declared_prefix| declared_prefix == prefix),
            None => name == b"xmlns",
        };
        if wanted {
            declared = value;
        }
    }
}
fn check_source(example: &Example, parent: &safe_io::Directory, name: &OsStr) -> Result<()> {
    if example.source.is_none() && example.saved_archive.is_none() {
        return Ok(());
    }
    let directory = fs::canonicalize(parent.path())?;
    let destination = directory.join(name);
    let inside_source = matches!(&example.source,
        Some(SourcePath::Directory(source)) if directory.starts_with(source));
    let source_archive = match &example.source {
        Some(SourcePath::Archive(source)) => Some(source.as_path()),
        _ => None,
    };
    // Resolve aliases of an existing output, including Windows filename case.
    let existing = match fs::canonicalize(&destination) {
        Ok(path) => Some(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let replaces_saved = example.saved_archive.as_ref().is_some_and(|saved| {
        saved == &destination
            || existing
                .as_ref()
                .is_some_and(|path| fs::canonicalize(saved).is_ok_and(|archive| archive == *path))
    });
    if inside_source
        || source_archive
            .is_some_and(|path| path == destination || Some(path) == existing.as_deref())
        || replaces_saved
    {
        return Err(Diagnostic::error(
            "destination-overlaps-source",
            destination.display().to_string(),
            "choose an HTML destination outside the Example source that does not replace an Example archive",
        ));
    }
    Ok(())
}

struct Renderer<'a, W> {
    out: Limited<W>,
    root: &'a Path,
    references: reference::References<'a>,
    images: BTreeMap<String, String>,
    cache_remaining: usize,
    zh: bool,
}

fn escape(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        result.push_str(match c {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&#39;",
            _ => {
                result.push(c);
                continue;
            }
        });
    }
    result
}

fn css_color(color: &str) -> &str {
    if super::validate::is_color(color) {
        color
    } else {
        "transparent"
    }
}

const fn align(value: TextAlignment) -> &'static str {
    match value {
        TextAlignment::Left => "left",
        TextAlignment::Right => "right",
        TextAlignment::Center => "center",
        TextAlignment::Justify => "justify",
    }
}

const fn alignment(value: Alignment) -> &'static str {
    match value {
        Alignment::Start => "start",
        Alignment::End => "end",
        Alignment::Center => "center",
        Alignment::Stretch => "stretch",
    }
}

fn common_style(common: Option<&Common>) -> String {
    use std::fmt::Write as _;
    let mut css = String::new();
    if let Some(p) = common {
        if let Some(value) = p.width {
            let _ = write!(css, "width:{value}px;");
        }
        if let Some(value) = p.height {
            let _ = write!(css, "min-height:{value}px;");
        }
        if let Some(value) = p.alignment {
            let value = alignment(value);
            let _ = write!(css, "justify-self:{value};align-self:{value};");
        }
        for (name, value) in [("margin", &p.margin), ("padding", &p.padding)] {
            if let Some(Edges {
                top,
                right,
                bottom,
                left,
            }) = value
            {
                let _ = write!(css, "{name}:{top}px {right}px {bottom}px {left}px;");
            }
        }
        if let Some(color) = &p.background {
            let _ = write!(css, "background-color:{};", css_color(color));
        }
        if let Some(Border {
            width,
            color,
            radius,
        }) = &p.border
        {
            let _ = write!(
                css,
                "border:{width}px solid {};border-radius:{radius}px;",
                css_color(color)
            );
        }
    }
    css
}

fn visible(component: &Component) -> bool {
    component.common.as_ref().and_then(|p| p.visible) != Some(false)
}

fn headings<'a>(blocks: &'a [Component], found: &mut Vec<(&'a str, &'a Heading)>) {
    for block in blocks.iter().filter(|block| visible(block)) {
        match &block.content {
            ComponentContent::Heading(p) => found.push((&block.id, p)),
            ComponentContent::Column(p) => headings(&p.children, found),
            ComponentContent::Row(p) => headings(&p.children, found),
            ComponentContent::Grid(p) => headings(&p.children, found),
            ComponentContent::Panel(p) => headings(&p.children, found),
            _ => {}
        }
    }
}

fn optional_style(size: Option<f64>, color: Option<&str>) -> String {
    let mut css = size
        .map(|value| format!("font-size:{value}px;"))
        .unwrap_or_default();
    if let Some(color) = color {
        css.push_str("color:");
        css.push_str(css_color(color));
        css.push(';');
    }
    css
}

fn paragraph(out: &mut impl Write, paragraph: &Paragraph) -> io::Result<()> {
    write!(
        out,
        "<p style=\"text-align:{}\">",
        align(paragraph.alignment)
    )?;
    for span in &paragraph.spans {
        let mut text = escape(&span.text);
        if let Some(style) = &span.style {
            for (on, tag) in [
                (style.bold, "strong"),
                (style.italic, "em"),
                (style.underline, "u"),
                (style.strike, "s"),
                (Some(style.script == Some(TextScript::Superscript)), "sup"),
                (Some(style.script == Some(TextScript::Subscript)), "sub"),
            ] {
                if on == Some(true) {
                    text = format!("<{tag}>{text}</{tag}>");
                }
            }
            if let Some(url) = style
                .link
                .as_deref()
                .filter(|url| super::validate::is_http_link(url))
            {
                text = format!(
                    "<a href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{text}</a>",
                    escape(url)
                );
            }
            let mut css = optional_style(style.font_size, style.color.as_deref());
            if let Some(color) = &style.highlight {
                css.push_str(&format!("background-color:{};", css_color(color)));
            }
            if !css.is_empty() {
                text = format!("<span style=\"{css}\">{text}</span>");
            }
        }
        write!(out, "{text}")?;
    }
    out.write_all(b"</p>")
}

fn rich(out: &mut impl Write, text: &RichText) -> io::Result<()> {
    for block in &text.blocks {
        match block {
            RichBlock::Paragraph(p) => paragraph(out, p)?,
            RichBlock::BulletList(p) | RichBlock::OrderedList(p) => {
                let tag = if matches!(block, RichBlock::BulletList(_)) {
                    "ul"
                } else {
                    "ol"
                };
                write!(out, "<{tag}>")?;
                for item in &p.items {
                    write!(out, "<li>")?;
                    paragraph(out, item)?;
                    write!(out, "</li>")?;
                }
                write!(out, "</{tag}>")?;
            }
        }
    }
    Ok(())
}

fn table_row(out: &mut impl Write, row: &[String], tag: &str) -> io::Result<()> {
    write!(out, "<tr>")?;
    for item in row {
        write!(out, "<{tag}>{}</{tag}>", escape(item))?;
    }
    write!(out, "</tr>")
}

impl<W: Write> Renderer<'_, W> {
    fn text(&self, en: &'static str, zh: &'static str) -> &'static str {
        if self.zh { zh } else { en }
    }

    fn image_data(&mut self, key: &str) -> Result<()> {
        if let Some(data) = self.images.get(key) {
            self.out.write_all(data.as_bytes())?;
            return Ok(());
        }
        let mut bytes = Vec::new();
        package::copy_bounded(
            safe_io::open_regular(&resources::package_path(self.root, key)?)?,
            &mut bytes,
            MAX_IMAGE,
            key,
        )?;
        let image = editing::decode(&bytes, key)?;
        drop(bytes);
        let png = editing::preview_png(image)?;
        let data = format!("data:image/png;base64,{}", STANDARD.encode(png));
        self.out.write_all(data.as_bytes())?;
        if data.len() <= self.cache_remaining {
            self.cache_remaining -= data.len();
            self.images.insert(key.to_owned(), data);
        }
        Ok(())
    }

    fn image(&mut self, key: &str, alt: &str, css: &str) -> Result<()> {
        write!(
            self.out,
            "<img alt=\"{}\" style=\"{css}\" src=\"",
            escape(alt)
        )?;
        self.image_data(key)?;
        write!(self.out, "\">")?;
        Ok(())
    }

    fn document(&mut self, example: &Example) -> Result<()> {
        let title = escape(&example.manifest.title);
        write!(self.out, "<!doctype html><html lang=\"{}\"><head><meta charset=\"utf-8\">
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\">
<meta name=\"referrer\" content=\"no-referrer\"><title>{title}</title><style>{STYLE}</style></head><body><main>
<header><h1>{title}</h1><p>{}</p>", escape(&example.manifest.language), escape(&example.manifest.description))?;
        if let Some(key) = &example.manifest.cover {
            self.image(
                key,
                &example.manifest.title,
                "max-height:360px;object-fit:contain",
            )?;
        }
        write!(self.out, "</header>")?;
        let mut toc = Vec::new();
        headings(&example.document.components, &mut toc);
        if !toc.is_empty() {
            let contents = self.text("Contents", "目錄");
            write!(
                self.out,
                "<nav aria-label=\"{contents}\"><strong>{contents}</strong><ul>"
            )?;
            for (id, heading) in toc {
                write!(
                    self.out,
                    "<li style=\"margin-inline-start:{}em\"><a href=\"#component-{}\">{}</a></li>",
                    heading.level.clamp(1, 3) - 1,
                    escape(id),
                    escape(&heading.text)
                )?;
            }
            write!(self.out, "</ul></nav>")?;
        }
        write!(self.out, "<article>")?;
        self.blocks(&example.document.components)?;
        write!(self.out, "</article></main></body></html>")?;
        Ok(())
    }

    fn blocks(&mut self, blocks: &[Component]) -> Result<()> {
        for block in blocks.iter().filter(|block| visible(block)) {
            write!(
                self.out,
                "<div class=\"component\" id=\"component-{}\" style=\"{}\">",
                escape(&block.id),
                common_style(block.common.as_ref())
            )?;
            self.block(block)?;
            write!(self.out, "</div>")?;
        }
        Ok(())
    }

    fn layout(&mut self, gap: f64, columns: &str, children: &[Component]) -> Result<()> {
        write!(
            self.out,
            "<div class=\"layout\" style=\"gap:{gap}px;grid-template-columns:{columns}\">"
        )?;
        self.blocks(children)?;
        write!(self.out, "</div>")?;
        Ok(())
    }

    fn block(&mut self, block: &Component) -> Result<()> {
        use ComponentContent::*;
        match &block.content {
            Heading(p) => {
                let level = p.level.clamp(1, 3);
                write!(
                    self.out,
                    "<h{level} style=\"text-align:{};{}\">{}</h{level}>",
                    align(p.alignment),
                    optional_style(p.font_size, p.color.as_deref()),
                    escape(&p.text)
                )?;
            }
            RichText(p) => rich(&mut self.out, p)?,
            Image(p) => {
                let align = if p.alignment == Alignment::Stretch {
                    "center"
                } else {
                    alignment(p.alignment)
                };
                write!(self.out, "<figure style=\"text-align:{align}\">")?;
                let mut css = if p.preserve_aspect {
                    "object-fit:contain;".to_owned()
                } else {
                    "object-fit:fill;".to_owned()
                };
                if p.alignment == Alignment::Stretch
                    || block.common.as_ref().is_some_and(|s| s.width.is_some())
                {
                    css.push_str("width:100%;");
                }
                if let Some(height) = block.common.as_ref().and_then(|s| s.height) {
                    css.push_str(&format!("height:{height}px;"));
                }
                self.image(&p.asset, p.caption.as_deref().unwrap_or(&p.asset), &css)?;
                if let Some(caption) = &p.caption {
                    write!(self.out, "<figcaption>{}</figcaption>", escape(caption))?;
                }
                write!(self.out, "</figure>")?;
            }
            Table(p) => {
                write!(self.out, "<div class=\"table\"><table>")?;
                if let Some(headers) = &p.headers {
                    write!(self.out, "<thead>")?;
                    table_row(&mut self.out, headers, "th")?;
                    write!(self.out, "</thead>")?;
                }
                write!(self.out, "<tbody>")?;
                for row in &p.rows {
                    table_row(&mut self.out, row, "td")?;
                }
                write!(self.out, "</tbody></table></div>")?;
            }
            Callout(p) => {
                let (class, label) = match p.tone {
                    CalloutTone::Information => ("information", self.text("Information", "資訊")),
                    CalloutTone::Tip => ("tip", self.text("Tip", "提示")),
                    CalloutTone::Warning => ("warning", self.text("Warning", "警告")),
                    CalloutTone::Danger => ("danger", self.text("Danger", "危險")),
                };
                write!(
                    self.out,
                    "<aside class=\"{class}\"><strong>{}</strong>",
                    escape(p.title.as_deref().unwrap_or(label))
                )?;
                rich(&mut self.out, &p.text)?;
                write!(self.out, "</aside>")?;
            }
            CodeBlock(p) => write!(
                self.out,
                "<div class=\"muted\">{}</div><pre><code>{}</code></pre>",
                escape(&p.language),
                escape(&p.text)
            )?,
            FileAttachment(p) => {
                let size = safe_io::open_regular(&resources::package_path(self.root, &p.file)?)?
                    .metadata()?
                    .len();
                write!(
                    self.out,
                    "<div class=\"attachment\"><strong>{}</strong><p>{} · {size} {}</p></div>",
                    escape(
                        p.label
                            .as_deref()
                            .unwrap_or(self.text("Attachment", "附件"))
                    ),
                    escape(&p.file),
                    self.text("bytes", "位元組")
                )?;
            }
            Column(p) => self.layout(p.gap, "minmax(0,1fr)", &p.children)?,
            Row(p) => {
                let widths: Vec<_> = p
                    .children
                    .iter()
                    .zip(&p.widths)
                    .filter(|(child, _)| visible(child))
                    .map(|(_, width)| *width)
                    .collect();
                // CSS leaves space unclaimed if the sum of flex factors is below one.
                let largest = widths.iter().copied().fold(0.0, f64::max);
                let columns = widths
                    .iter()
                    .map(|width| format!("minmax(0,{}fr)", width / largest))
                    .collect::<Vec<_>>()
                    .join(" ");
                self.layout(p.gap, &columns, &p.children)?;
            }
            Grid(p) => self.layout(
                p.gap,
                &format!("repeat({},minmax(0,1fr))", p.columns),
                &p.children,
            )?,
            Panel(p) => {
                write!(self.out, "<section class=\"panel\">")?;
                if let Some(title) = &p.title {
                    write!(self.out, "<strong>{}</strong>", escape(title))?;
                }
                self.blocks(&p.children)?;
                write!(self.out, "</section>")?;
            }
            Divider(p) => write!(
                self.out,
                "<hr style=\"border-top:{}px solid {}\">",
                p.thickness,
                css_color(&p.color)
            )?,
            Spacer(p) => write!(
                self.out,
                "<div aria-hidden=\"true\" style=\"height:{}px\"></div>",
                p.size
            )?,
            StepReference(p) => self.step(p)?,
            WorkflowOverview(p) => self.overview(p)?,
            ToolReference(p) => self.tool(p)?,
            ChartReference(p) => self.chart(p)?,
            GraphicCanvas(p) => self.canvas(p)?,
        }
        Ok(())
    }
}
