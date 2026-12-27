# Example Package contract

An Example combines a Template, teaching document, original teaching assets,
and explicit Workflow execution dependencies. It is not a new execution engine,
Run history, or record of actual instrument measurements. Core, CLI and the
[Desktop editor and reader](../desktop/guide/templates-and-settings.md) share
this wire version.

## Namespace and contents

Required root files: `manifest.json`, `template.json`, `document.json`.
Optional directories: `assets/`, `resources/`. Empty optional directories
need not be preserved. A source directory and a `.example` ZIP share the same
logical content. Pack/Unpack preserve JSON and resource bytes, not ZIP metadata
or byte-identical compression. Other root files and nested roots are invalid.
No Tool executable, Live Resource, Run Result or application preference is
required or collected. Attachments are opaque data, never automatically executed.

Manifest fields (see [manifest schema](schemas/example-manifest.schema.json)):

| Field | Meaning |
| --- | --- |
| version | Integer 1 |
| id | Lowercase alphanumeric, hyphen-separated identity; 1–128 characters |
| title | Nonblank display title; Unicode allowed |
| description, category | Text, may be empty |
| tags | Array of strings |
| difficulty | beginner, intermediate or advanced |
| language | Nonempty alphanumeric hyphen-separated language tag, at most 35 characters |
| author | Optional display text |
| created_at, modified_at | RFC 3339 timestamps; modified_at cannot precede created_at |
| cover | Optional validated image file reference |
| required_tools | Distinct Tool type IDs exactly equal to the Template's Tool Instance types |

Unknown fields and types are rejected. JSON objects cannot be replaced by
positional arrays. Optional fields can be absent or null,
and the model omits absent fields on serialization. All metadata and author text
are plain data, including Unicode; never evaluate them as HTML, CSS or code.
See [Document](example-document.md), [Components](example-components.md),
[Resources](example-resources.md), and [Template](template-schema.md).

## Limits and archive policy

Limits are binary byte counts: 500 MiB actual expanded total, 100 MiB per file,
16 MiB for template/document JSON, 1 MiB for manifest, 516 MiB compressed
archive input, 1,000 explicit entries and at most 1,000 distinct namespace paths
(including implicit directories). File keys are at most 240 ASCII characters,
segments at most 100. Allowed key characters are ASCII letters, digits, space,
hyphen, underscore and period, except leading/trailing space or trailing period.
Reject empty segments, dot/dot-dot, backslashes, drive/UNC/absolute names,
tilde/8.3 aliases, Windows device names (including device stem before an extension),
case-insensitive collisions, duplicate explicit entries and file/directory conflicts.
Unicode display names belong in JSON, not ZIP keys.

The supported ZIP subset is classic single-disk Stored/Deflate, with no ZIP64,
encryption, data descriptors, archive comment, preamble, appended data, overlapping
entries or special/link entries (including DOS volume labels).
General purpose flags are restricted to UTF-8
and ordinary Deflate options. Only ordinary timestamp extra fields (0x5455 and
0x000a) are allowed; paths are ASCII regardless of the encoding flag. Directory
entries, if present, must have zero uncompressed size and CRC. Stored directory
entries have zero compressed size; Deflate directory entries must decode to
zero bytes through the bounded CRC-checked reader. Original raw central entries
are scanned with rawzip before extraction; exact names, sizes, flags, methods,
CRC and local headers must agree. Each Deflate entry must reach stream end
and consume exactly the declared compressed bytes; extra bytes or a truncated
stream are rejected even if the expanded CRC and size agree. A bounded
flate2 pass checks the raw data range before zip's bounded CRC-checked
extraction. All checks operate on a private copy of the same source bytes.
File system symlinks, Windows reparse points and non-regular file sources
are rejected before reading data. See [Resources](example-resources.md) for
the checked-handle I/O and destination staging rules.
An extracted package is never interpreted as executable content.

## Validation

Core is authoritative. Schemas describe wire shape and types; Core additionally
checks versions, bounds, identities, asset/file existence, Template semantics and
Serial file preflight. Normal accepts well-formed unavailable teaching references
with warning, Strict turns them into errors. Unused files warn in both modes.
Invalid structure, resources, identity mappings and unsafe archive data fail both
modes. Validation does not launch, connect to, or discover an external Tool.

JSON validation output contains `valid` (Boolean) and `diagnostics` (array).
Each diagnostic has `severity` (error/warning), `code`, `location` and
`message`. Stable codes include json, invalid-data, template, resource,
unsafe-path, duplicate-entry, path-conflict, missing-entry, limit, zip,
workspace, io, import-confirmation-required, unresolved-reference and unused-file.
The message is explanatory, not a machine-readable API. Structural/I/O failures
can stop validation at the first fatal error; successfully parsed teaching
references and unused files report individually. Strict success is not Simulation,
Live or release acceptance.

Use the [CLI engineering interface](../cli/README.md) to initialize, validate,
pack, inspect, unpack or extract a standalone Template.

## Library and built-in editions

The Desktop Library recursively reads the root manifest of each `.example`
archive in the selected source. All Sources includes built-in entries and
all saved folders, scanned one at a time. Listing an entry does not open its
document, extract its files or attest to full validation. Entry selection uses
its source and actual file path, so matching manifest IDs or overlapping sources
do not redirect a load. Desktop keeps folder names and paths as local
preferences. Each folder scan has bounded depth, entries, archive count and
metadata size. Cancellation can take effect between packages. Symbolic links
and reparse points cannot be used as sources, and the scan counts those it
skips within a source.

[Official Example sources](../../examples/README.md) contain separate
`en` and `zh-TW` manifests and documents sharing the same Template and
resources. Desktop's Rust build runs strict validation and packages each
edition before embedding it in the executable. The v1 format is unchanged.
The user may save a separate copy of a built-in Example.

## Offline validation order

Read the manifest and document schemas as JSON Schema Draft 2020-12.
Each file resolves its own local definitions. Both describe JSON shape.
For instance changing an otherwise valid manifest's `version` to a string
breaks its type. Changing a valid document's step-reference identity to
an unknown string can preserve its shape but fails Core reference checks.
Use Core for supported versions, timestamp order, identifiers, cross-file
Tool sets, Template semantics, package limits and actual files. A missing
execution resource is fatal even in Normal mode. See the
[identity rules](example-document.md#persistent-reference-identity) for
the narrower warning policy on deleted teaching targets. Validate each
language as its own root, then repeat Strict validation on the archive.
