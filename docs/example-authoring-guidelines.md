# Example Teaching Authoring Guidelines

Guidelines for authors (human or AI) writing official Example teaching
documents under `examples/`. The goal: a first-time Orchestrator user can
understand each Tool's role, the settings, the Step order and the data flow,
run the Simulation, judge the result, change a setting, and finally rebuild
the same kind of Workflow from a blank one.

These guidelines describe teaching content only. They do not change the
Example format, the Template, execution resources or the testing policy; see
[Example components](contracts/example-components.md) for the document model
and [AGENTS.md](../AGENTS.md) for maintenance boundaries.

## Official catalogue naming and metadata

- Keep at most ten official single-instrument Examples per tool (fewer when
  there is no distinct teaching goal). Use **Tool NN · Topic** with two-digit
  numbering. Multi-instrument Integration Examples use their own sequence,
  **Integration NN · Topic** (繁體中文 **整合 NN · 主題**), without consuming
  single-instrument slots or having a separate limit.
- Set the localized category to `Single Instrument` / `單一儀器` or
  `Multi-Instrument Integration` / `多儀器整合`. Count instrument instances,
  not distinct tool types: two Meters are integration, one Wavegen with two
  channels is single-instrument. Keep `required_tools` the distinct tool
  types actually present. Preserve previous purpose categories as searchable
  tags, with useful tool names, Simulation and subject tags in both editions.
- Choose difficulty by workflow/data-flow complexity, not instrument count:
  beginner for basic linear operations, intermediate for modulation, loops,
  multi-channel or multi-step data pairing, advanced for complex foreground /
  background interaction, buffering and coordination. The two editions agree.
- Keep each official directory, manifest IDs and Desktop registration aligned.
  Order by Meters, Powers, Scopes, Serial, Wavegen, Electronic Load, then
  Integration, skipping empty series. Use the English topic (without series
  prefix) for the shared Template name.
- These are official authoring conventions, not new format or runtime rules
  for user-created Examples.

## Teaching stages

Cover the six stages below. Merge or split sections as the Example needs;
there is no fixed chapter count. Each stage answers its questions before the
reader is asked to act on them.

| Stage | Questions the author must answer |
| --- | --- |
| Scenario and goal | What would the reader do by hand? What does the orchestrator do for them? What can they do after this Example? |
| Preparation and roles | Which Tools, executables and simulation environment are needed? How do the Tools cooperate? What belongs to Tool Setup and what belongs to a Step? |
| Flow and settings | Why does each Step exist, why is it in this position, how are its parameters adjusted, and what changes when they are? |
| Data flow | Which Step produces data, which Step consumes it, where is it stored, and how is a Chart read when there is one? |
| Run and judge | How is the Workflow started, where is the result checked, what does success look like, and where should common problems be checked first? |
| Practice and rebuild | Let the reader change something and observe the result, state how to restore it, then guide rebuilding from a blank Workflow. |

## Writing principles

- Explain a term the first time it is used (for example Simulation,
  foreground sending, current limit). Do not assume instrument or
  Orchestrator vocabulary.
- Every introductory Step gets both a `step_summary` and a detailed
  step reference. The summary states the Step's purpose in one sentence;
  do not just repeat the button or action name. The detailed reference
  explains why the Step exists, its parameters and what to observe.
- Give references a `teaching_title` that names the teaching point (for
  example "Step 3: Measure with the meter"). Leave it empty only when the
  localized component name is already the clearest title. A teaching title
  never renames the referenced Tool, Step or Chart.
- Put each reference at the start of its teaching point, with supporting
  tables, diagrams and callouts immediately after it. Auto Follow is on by
  default and jumps to the reference, so text placed before the reference
  can be skipped by a reader following along in the main window.
- The author note is read before the dynamic settings, so write it as the
  explanation and let the checked fields show the current values. Prefer
  dynamic fields for current parameters; any fixed number written in prose
  must be labelled as the Example's initial value, because the reader may
  have changed it.
- Remove unrelated gridlines, empty titles and repeated names. One clear
  title per reference; do not restate the component type in prose.
- Keep author illustration, simulated results and physical behaviour
  distinct. A diagram is illustrative, a simulated value comes from the
  Tool's simulation, and neither verifies real wiring or a real instrument.
  Never promise that a simulated reading equals a setpoint, that a receiver
  received or processed sent data, or that physical equipment was verified.
- State expected results as things the reader can check (a value, a field, a
  successful Step), including what a result does *not* prove.
- Practice sections contain the operation, the expected observation and the
  way to restore the original setting. Practice changes only the reader's
  own Workflow; the official Example keeps its original settings.
- End with rebuild guidance from a blank Workflow: Tool instances and Setup,
  Steps in order with key settings, data sources, outputs and Charts, and
  how to verify the rebuilt result.
- Bilingual editions must agree on purpose, values, operations, expected
  results and limitations. Translate the teaching, not just the headings;
  keep identifiers, field names and units identical where the product shows
  them untranslated.
- Keep the shared `template.json`, Step/Tool/Chart identities and execution
  resources unchanged when only teaching text changes. Adjust a localized
  `manifest.json` only when its title or description must follow the
  teaching.

## Readability

Teaching is read mainly in the docked side reader, so use the **default
(medium) reading width** as the readability baseline: if a passage is hard
to scan there, restructure it instead of relying on the wide width or the
HTML export. Restructuring must not drop teaching content — reorganize,
do not shorten away concepts, limitations or rebuild guidance.

- Prefer **short paragraphs**, one main idea per paragraph. Split a
  paragraph that introduces a concept, gives an instruction and states a
  limitation into separate paragraphs.
- Put **learning goals** and preparation items in a **bullet list**, not
  in a sentence that enumerates them.
- Put **operations the reader performs in order** (running, rebuilding,
  restoring) in a **numbered list**, one action per item.
- Use a **short table** for tool roles, comparisons and data-flow stages
  when the same two or three columns repeat; keep cells to a phrase or
  one short sentence so the table stays readable at the default width.
- **Bold key terms** at their teaching point (tool names, field names,
  values to check, actions such as restore). Bold sparingly: if most of
  a paragraph is bold, nothing stands out.
- Use a **diagram** for data transfer and equipment relationships when it
  clarifies them, and state next to it what the drawing does not prove.
- Keep **cautions separate** from ordinary operations: a callout, or a
  clearly labelled paragraph or list (for example "what this result does
  not prove"), rather than a clause buried in an instruction.
- Split every **practice exercise** into labelled **operation**,
  **expected observation** and **restore** parts, so each can be found
  while following along.
- Do not repeat in prose the parameters a **dynamic reference** already
  shows. The reference note is plain text: use short paragraphs and line
  breaks inside it, and put lists or tables that need rich formatting in
  a rich-text or table component after the reference instead of changing
  the note format.
- Keep the **bilingual editions and the HTML export** structurally
  consistent: same sections, lists, tables and cautions in the same
  order, so a reader can switch language or medium without relearning
  the layout.

These are readability defaults, not a fixed layout: no chapter is forced
to use a particular component, and Examples do not all need the same
shape. The six teaching stages and the safety, data-flow and dynamic
reference principles above still govern the content.

## Examples

Good step summary (purpose, not the button name):

> Measure the DC voltage once; the reading is saved by step 5.

Weak step summary (repeats the action, teaches nothing):

> Click Measure.

Good author note (explains, labels the initial value, states the limit):

> The current limit (0.1 A in this Example's initial settings) caps how much
> current the supply may deliver; it is not a fixed output current.

Weak author note (restates the fields and overpromises):

> Channel 1, voltage 2.5 V, current 0.1 A. The meter will read 2.5 V.

## Self-review checklist

Before submitting new or rewritten teaching, check:

- [ ] All six stages are covered, merged only where the Example is simple.
- [ ] Every Tool explains its purpose, role, where it is configured, and
      the simulation environment it runs in.
- [ ] Every Step has a purpose summary and a detailed reference; the
      workflow overview shows the summaries under the right Steps.
- [ ] References carry teaching titles where they help, sit at the start of
      their teaching point, and their notes read well before the settings.
- [ ] Current parameters come from dynamic fields; fixed numbers in prose
      are labelled as initial values.
- [ ] Data sources are traceable end to end: producing Step, consuming
      Step or Output field, page, and Chart source when present.
- [ ] Run instructions say where to start, where to check, what success
      looks like, and where to look first when something differs.
- [ ] No promise that simulation equals a setpoint, that a receiver
      succeeded, or that physical equipment or wiring was verified.
- [ ] Practice includes operation, expected observation and restore steps;
      rebuild guidance recreates the flow from a blank Workflow.
- [ ] Both language editions agree on purpose, values, operations,
      expected results and limitations.
- [ ] Readability at the default reading width: short paragraphs, goals
      and preparation as lists, ordered operations numbered, short
      tables for roles/comparisons/data flow, key terms bold, cautions
      separate from operations, practice split into operation /
      expected observation / restore, and no prose repeating what a
      dynamic reference already shows.
- [ ] Template, identities and execution resources are unchanged unless the
      change intentionally modifies them; manifests still match.
