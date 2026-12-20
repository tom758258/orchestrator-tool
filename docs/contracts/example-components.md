# Example components

See the [document JSON Schema](schemas/example-document.schema.json) for exact
field names, types, required/optional properties and enums. All objects reject
unknown fields. Author text and code are plain data. The wire model is
independent of Tiptap, Fabric and React. Desktop edits every component in the table below, including Graphic Canvas.

## Common properties

Each component has id and content: {type, props}. Optional common fields:
name, width, height (logical pixels; omitted/null means auto),
alignment (start/center/end/stretch), margin/padding (top/right/bottom/left),
background, border (width/color/radius), visible (defaults to visible).
Colors are #RRGGBB or #RRGGBBAA. Dimensions and font/stroke sizes are
0.01–100,000, spacing and border radius/width 0–10,000 logical pixels.
Absent styling delegates to the renderer's defaults. Layout is ordered
and responsive; only Graphic Canvas uses free coordinates.

| Type | Properties and semantics |
| --- | --- |
| heading | level 1–3, text, optional font_size/color, alignment left/center/right/justify |
| rich-text | blocks of paragraph, bullet-list, ordered-list |
| image | asset, optional caption, preserve_aspect, alignment |
| table | optional headers; rectangular rows; 1–100 columns and at most 1,000 rows |
| callout | tone information/tip/warning/danger, optional title, text (RichText) |
| code-block | language, text; no execution |
| file-attachment | file, optional label; display/save only, no execution |
| column | gap, children in vertical order |
| row | gap, widths (finite positive dimensionless ratios, one per child), children in horizontal order |
| grid | gap, columns (1–100), children in row-major order |
| panel | optional title, children; style via common |
| divider | thickness, color |
| spacer | size |
| step-reference | identity (Step persistent ID), optional teaching_title, fields (name/position/type/target/arguments/bindings), note, optional step_summary |
| workflow-overview | roots (unique Step identities; empty means entire workflow), optional teaching_title, note |
| tool-reference | identity (Tool persistent ID), optional teaching_title, fields (name/tool/setup), note |
| chart-reference | chart_id (explicit saved Chart ID), optional teaching_title, fields (title/source/settings), note, optional expected_image/expected_text |
| graphic-canvas | mode, width, height, optional background, objects |

Rich text blocks are tagged with type and props. A paragraph has alignment
and spans. A list has items (paragraphs); each paragraph has spans with text
and optional style. Style flags bold, italic, underline, strike are optional;
font_size, color, highlight, script (normal/superscript/subscript) and link
are optional. Links are valid, explicit http:// or https:// URLs without
whitespace, control characters or backslashes. Core parses the URL (including
host and port) without network access; links are not remote assets or automatic
fetches.
No raw HTML or arbitrary JSON editor tree is accepted.

The four reference types accept an optional `teaching_title`. Readers show
exactly one title: a non-blank `teaching_title` replaces the localized
component name, while an omitted, empty or whitespace-only value keeps the
localized name. It never renames the referenced Tool, Step or Chart and does
not change the heading hierarchy. A step-reference also accepts an optional
`step_summary`: the workflow overview shows it under the Step name, taken in
document order from the first visible, still-resolving step-reference for
that Step whose summary is non-blank; the detailed reference does not repeat
it. References present in teaching order — title, author note, the selected
fields or overview, navigation (Desktop only), then a chart's expected
result and image — omitting unfilled parts.

Both fields are optional and omitted when unused, so documents written
before they existed keep opening and round-tripping unchanged. Because
objects reject unknown fields, an older version may be unable to open a
document that uses `teaching_title` or `step_summary`; there is no
save-as-older-version or format conversion.

## Graphic Canvas

A Canvas has fixed logical width/height; coordinates use an origin at top-left,
positive x right and y down. Diagram is empty/background-free; Annotation
requires a referenced image background with fit (contain/cover/stretch) and
locked flag. The fixed viewBox is [0, 0, width, height]. Contain/cover are centered,
stretch scales to the viewBox. Editor zoom and device DPI are presentation,
not persisted transforms. The background is separate from editable layers.

Objects are listed back-to-front in objects, and in each group children.
Each object has a unique ID within its Canvas, visible, locked, opacity 0–1,
a six-number affine transform [a,b,c,d,e,f], and a tagged shape.
Local point (x,y) maps to (a*x+c*y+e, b*x+d*y+f). Nested group world transform
is parent matrix multiplied by child matrix. Entries and coordinates are bounded
to ±1,000,000; determinant magnitude must exceed 1e-12. Shape dimensions use
positive logical pixels. At most 1,000 objects per Canvas (including nested groups)
and 20 nested group levels. The root group is level 1; leaf objects count toward
object count, not group depth. Empty groups are invalid. Group transform preserves
skew; no flattening to a bitmap or lossy decomposition is implied.

| Shape | Properties |
| --- | --- |
| text | text, width, font_size, color, alignment, bold, italic |
| rectangle | width, height, radius (0–half shortest side), paint |
| ellipse | width, height, paint |
| line | start/end points, stroke |
| arrow | start/end points, stroke, head_size; head at end |
| image | asset, width, height |
| freehand | ordered points (2–10,000), stroke |
| group | children (nonempty) in back-to-front order |

Point is {x,y}; stroke is {color,width}; paint optionally contains fill and/or
stroke. Image shapes reference original bytes. Objects with width/height use
a local top-left origin, line/arrow/freehand use explicit local points.
The Desktop editor converts between this model and its drawing surface
without storing a second representation; the reader renders the same model
read-only.

## HTML rendering

Export supports all component types listed above. Row ratios and Grid columns
apply at wide viewports. Both collapse to one column on narrow screens,
preserving authored component widths where they fit.
Graphic Canvas uses a static SVG with the stored logical viewport, ordered
layers, combined transforms and opacity. As in the Desktop Viewer, the display
height is bounded and the scene is clipped to the logical viewport. The browser
lays out text using the stored width, font size, emphasis and alignment. Exact
text measurements can vary between a browser and the editor. Code Blocks
remain preformatted text.
Attachments expose their labels, package-relative paths and sizes.
