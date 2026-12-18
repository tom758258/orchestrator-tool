# Example Document contract

The [document schema](schemas/example-document.schema.json) defines version 1
wire fields and the eighteen [component types](example-components.md).
The root is an object with version (1), identities (array), and components
(array). A component has id, optional common, and content (a tagged object with
type and props). Containers store children within their props. Non-container
components never accept children. Document order is reading order; heading
levels are 1–3 and their IDs are stable navigation anchors.

An ID is a 1–128-character lowercase alphanumeric, hyphen-separated identifier.
Component IDs must be unique across the document. Core limits the tree to
5,000 components and 20 nesting levels. The document's raw JSON container
depth is additionally bounded to 192, allowing 20 component levels and 20
nested graphic groups plus their leaf objects together. Individual strings are
at most 1 MiB UTF-8; arrays at most 100,000 items, with additional per-component bounds.
Unknown fields/variants are invalid. Objects and tagged objects must use the
JSON object representation, not positional arrays. Optional fields may be omitted or null.
No arbitrary CSS, script, HTML, or editor-library state is a wire property.

## Persistent Reference identity

The Example identity table is independent of general Template IDs. Each
identity contains id, kind (step/tool), and exactly one of target (the current
Template ID) or deleted_target (the former ID retained as a tombstone).
All identity IDs are unique within the table; every current Step (including
nested steps) and Tool Instance must be represented exactly once by an active
identity of its kind. The Step and Tool target namespaces are separate. A
deleted_target may equal a reused active Template ID, but does not become active.

Example authors and Agents must maintain identities when editing template.json:

| Edit | Identity rule |
| --- | --- |
| Rename, parameter edit, move, confirmed same-object Cut/Paste | Keep identity; update target if renamed |
| Create, copy/paste, duplicate, reuse of deleted Template ID | Allocate a new unused identity |
| Delete | Remove target, retain deleted_target and referenced identity |
| Explicit restoration of the original object | Restore its original mapping |
| Uncontrolled Template replacement | Do not infer continuity from matching ID, index, label or parameters; tombstone old identities and assign new identities unless continuity is established |
| Relink | Explicitly change the Reference to a current identity |

Validator can check mapping completeness, uniqueness, kind, target existence
and structural consistency; it cannot infer the actual history of externally
edited JSON. Unknown Step/Tool identities are invalid; legitimate unresolved
references use tombstones. Normal warns and preserves author notes, Strict
rejects unresolved references. A deleted record is not automatically rebound
when the old Template ID is reused. Keep tombstones while referenced; never
reuse the persistent ID for a different object.

Chart Reference uses the [optional Saved Chart ID](template-schema.md) directly,
not the runtime panel ID, title or index. Missing Chart IDs in old Templates are
valid, but a Chart Reference must use an explicit stable ID. Authors allocate a
new ID for a new/duplicated Chart, retain it through reordering/parameter edits,
and never reuse a deleted Chart ID for a new Chart within the Example. A missing
referenced Chart produces the same Normal/Strict diagnostic policy. Desktop Template conversion preserves supplied IDs. While editing an Example,
Desktop assigns IDs to Charts without one and to new Chart copies. The
main window owns identity continuity; teaching Undo/Redo does not roll it back.

Reference fields select current derived configuration. Author notes and static
expected text/image are persisted separately; never interpret a binding as a
measured value or store live Run data automatically.

## Offline HTML

Desktop **Export HTML** and `example export-html` use the same Core renderer.
Export reads the selected document and its Template settings in one snapshot.
It follows visible reading order, includes a contents list for visible
Headings, and retains warnings for unavailable References in the document.
Reference settings come from the portable Template and remain distinct from
author notes and expected results. Live Resource settings and Run results
are outside the export.

The result is a bounded single HTML file with escaped content, inline styles,
embedded image previews and no scripts. Explicit HTTP(S) links open when
selected. The document does not automatically fetch external resources.
Export rejects a destination inside its Example source directory or one that
would replace the opened or most recently saved Example archive, even when
overwrite is requested. Overwrite may replace an existing HTML document (or
an empty placeholder), identified by content rather than filename; an
existing Example archive or other non-HTML file (including XML, SVG and
comment-only files) is rejected and left intact.
