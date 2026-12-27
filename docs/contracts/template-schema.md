# Template Format

This document is the durable contract reference for the current Template JSON
and the workflow semantics that are already implemented. It does not define a
future schema, migration framework, or compatibility layer.

## Writing a Template

Save this complete example as `check.json`. It needs no external program.

```json
{
  "name": "Check",
  "tool_instances": [],
  "workflow": {
    "interaction": {"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}},
    "steps": [{"type":"output","id":"answer","page":"Results","name":"Answer","value":{"source":"literal","value":42}}]
  }
}
```

Run `orchestrator-tool validate check.json --json`. Two separate negative examples:
add `"schema_version":1` to the root, or replace the only step with
`{"type":"tool-action","id":"read","target":"missing","action":"measure","arguments":{}}`.
The first fails decoding, the second fails reference validation.

| JSON location | Input and round trip | Core check |
|---|---|---|
| `name` | required string | TemplateWire |
| `tool_instances` | required array, may be empty | TemplateWire, instance uniqueness |
| instance `id`, `tool`, `setup` | required identifier, built-in ID and matching object | ToolInstanceWire, ToolSetup and tool validators |
| instance `display_name` | optional string or null, trimmed, blank/unset omitted | Template constructor |
| instance `simulation_model_id` | optional string or null, resolved and emitted for instruments, omitted for Serial | simulation_model |
| `workflow` | required object | WorkflowWire |
| `workflow.interaction` | required object including enabled, max_active_command_status and buffer with all three fields shown above, even when disabled | InteractionSettings, BufferSettings |
| `workflow.steps` | required ordered array, may be empty | StepWire and Workflow scope validation |
| `backgrounds` | optional array, defaults to empty, omitted when empty | BackgroundConfig and Template ownership checks |
| `output_views` | optional object or null, omitted when absent | OutputViews and chart references |

Required fields above and arrays reject null. Instance, Step, Variable and
Background IDs use `[a-z0-9]+(-[a-z0-9]+)*`. Use stable unique Step IDs across
all branches. Target the instance ID, never its display name. One instance
cannot serve both foreground and background. Keep EXEs and Live bindings
in local TOML, mode and authorization in run options, results in the run folder.
A Serial Send File path is an execution dependency. Use an Example to move it.

1. `validate --json` reads the format and checks ownership, references, scopes,
   Setup consistency and selected Action rules. A raw arguments object does
   not imply every key or resolved value is accepted by the adapter.
2. `validate --mode simulation --json` also checks known Wavegen channel
   conflicts and Serial Send File dependencies without starting Workers.
3. `run --mode simulation --json` needs installed tools for the referenced
   instances. Preparation, native capabilities, dynamic bindings, result
   pointers, data quality and shutdown can still fail.

See [tool fields](#tool-fields), [step shapes](#workflow-steps) and the
[authoring procedure](../agent-guide.md).

## Format and ownership

The root JSON object has a template name, a tool_instances array, and a
workflow object containing ordered steps. The format has no version field
in the current format. It may also contain
optional output_views when the Desktop author explicitly chooses to save Chart
definitions with the Template:

    {
      "name": "Example",
      "tool_instances": [],
      "workflow": {"interaction":{"enabled":false,"max_active_command_status":4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}, "steps": [] }
    }

The Template is split into:

- Tool Setup: the setup definition for each logical Tool Instance.
- Workflow Sequence: the ordered procedure. Foreground Workers start before
  execution; Background Workers start only at Worker ON.
- Optional Output Views: saved Chart definitions used to restore the intended
  result presentation. Omitting output_views is supported.

Only the current Template format is parsed and serialized. Unknown or
obsolete fields (including schema_version), invalid IDs, invalid references,
and invalid values are rejected. There is no compatibility loader or migration.

The Template does not contain:

- Simulation or Live execution mode;
- machine-local executable paths;
- machine-local Live Resources or last-known resource identity;
- runtime StepExecution or ResultRow data;
- Scopes File Output folders or generated artifact destinations;
- Desktop output-write authorization; or
- Powers safety-cleanup state.

Those values belong to run state or local configuration. The separation is
intentional: a Template can be moved between machines without carrying
machine-specific resources.

## Simulation model

Each instrument Tool Instance may contain a canonical string
`simulation_model_id`. Missing (or null) uses its existing default: Meters
34461A, Powers E36312A, Scopes DSOX4024A, Wavegen 33512B, or Electronic Load
IT8812C. Serialization writes the resolved ID. An unknown ID or ID belonging
to another Tool is rejected; Serial does not accept an instrument model.
The Orchestrator catalog contains only identity, display name and simulation
resource mapping; capabilities are queried from the external Tool. Older
Templates lacking the field still load; older Orchestrator versions with
strict field validation may reject a Template saved by this version.

This field is independent of the local Simulation/Live mode and remains
saved when editing in Live. It is never used as a Live resource or identity
guard. Multiple instances can select different models.

## Optional Output Views

Desktop Charts remain session-only by default. When **Save charts with
template** is enabled, the Template contains:

    "output_views": {
      "charts": [
        {
          "page": "Results",
          "title": "Voltage Response",
          "outputs": ["Voltage"],
          "type": "line",
          "scatter_x_output": null,
          "scatter": { "display": "markers", "marker_size": 4, "line_width": 2 },
          "line": { "series": {} },
          "marker_styles": {},
          "series_colors": {},
          "show_legend": true,
          "legend_position": "top",
          "image_background": "light",
          "show_all_raw_data": false,
          "zoom": { "enabled": false, "show_slider": true },
          "x_axis": {
            "title": "Iteration", "min": null, "max": null, "interval": null,
            "show_labels": true, "show_ticks": true, "show_major_grid": false
          },
          "y_axis": {
            "title": "Voltage (V)", "min": null, "max": null, "interval": null,
            "show_labels": true, "show_ticks": true, "show_major_grid": true
          },
          "combo": {
            "series": {},
            "right_axis": {
              "title": "", "min": null, "max": null, "interval": null,
              "show_labels": true, "show_ticks": true, "show_major_grid": false
            }
          },
          "histogram": {
            "mode": "auto", "value": null, "show_normal_curve": false,
            "mean": null, "std_dev": null
          },
          "box_plot": { "show_outliers": true }
        }
      ]
    }

A saved Chart may include an optional string `id` (1–128 characters, the same
lowercase alphanumeric/hyphen segment syntax as a Step ID). Present IDs must
be unique within the saved Chart list; a missing or null ID is read as absent
and omitted on serialization. The ID is persistent identity, not the Desktop
numeric runtime panel ID. Existing files without an ID remain valid. Desktop
preserves an explicit ID on load/save. While an Example is active, Charts
without IDs receive IDs for Reference editing; duplicates receive new IDs.
Reordering and settings edits retain the ID. Ordinary Templates may still omit it.

output_views is optional and is omitted when Chart persistence is not selected.
An empty charts array is valid and preserves the selected opt-in state. At most
eight Foreground and Background Charts may be saved in this single list. Each Foreground Chart page must name an Output Page defined by
the Workflow, every selected Output and optional Scatter X Output must exist on
that Page, Histogram requires exactly one selected Output, and Combo requires at
least two. Axis ranges and positive-size/bin constraints reuse the existing
Desktop Chart Settings rules.

A Background Chart omits `page` and adds the following source to the same
Chart settings object (merge the following fragment):

```json
{"source": { "kind": "background", "background_id": "background-1",
            "field": "value", "x_axis": "elapsed" }}
```

Its `outputs` must be `["value"]`, `scatter_x_output` must be null, and
`type` must be `line`, `scatter`, `column`, `area`, or `bar`. `x_axis` accepts
`elapsed`, `timestamp`, or `index`. The Background ID must exist in the Template.
For Meters, `field` is `value`; for Scopes, `field` is one of that
Background's configured `scopes_measurements[].id` values. Each Background
Chart displays one field; different units are not combined on a single axis.
Unknown fields (including runtime Dataset IDs) and the old `backgrounds[].chart`
are rejected without migration. Save validation
finishes before writing the file. A Chart whose Background was removed from the
current Draft blocks saving when Chart persistence is enabled; it is neither
removed silently nor used to recreate the binding. Last Run presentation still
uses its own snapshot.

The saved data is Chart configuration only. Runtime chart samples, calculated
statistics, Run IDs, current zoom/pan position, open dialogs, export paths,
loading state, and errors are not Template data. Workflow **Chart Options**
(Sampling, Preserve Significant Changes, Show Significant Change Markers, and
Fit Data) remain Desktop session options and are not saved by this opt-in.

## Background ownership and actions

Optional `backgrounds` is
the single source of background bindings and acquisition configuration:

```json
{"backgrounds":[{"id":"background-1","tool_instance_id":"meters-1",
  "live_monitor":false,"limit_count":1000,"timer_interval_ms":1000}]}
```

IDs use the same stable identifier syntax as Steps. Background IDs and Tool
Instance ownership must be unique; targets must exist and use Meters, Scopes or Serial.
Meters supports all six `trigger_mode` values: `software`, `immediate`, `external`,
`software-custom`, `immediate-custom`, and `external-custom`.

`limit_count` is 1–1,000,000 or null for native infinite acquisition. For Simple
modes it maps to `--max-samples`; null omits that argument. For Custom modes it
maps to `--trigger-count`; null uses `--trigger-count-infinite` and requires
explicit `allow_buffer_overflow_risk: true`. For Scopes, `limit_count` means the
number of complete multi-measurement cycles; null means native infinite streaming.
Custom modes also pass
`--sample-count` and optional buffer parameters. Simple expected readings equal
`limit_count`; Custom expected readings are the checked product of `limit_count`
and `sample_count`. Infinite sources have no fixed expected total. The old
`trigger_count` configuration field is rejected without migration.

Software and Software Custom normally require a positive `timer_interval_ms` (Desktop
initially uses 1000). Other modes reject a non-null Timer Interval. The sole
Background dispatcher waits for the current Worker's active stream, sends one
software trigger, and waits for one valid sample (Simple) or the complete
`sample_count` batch (Custom). HTTP acceptance alone is insufficient. The next
interval starts after that measurement completes, using monotonic time. Capture
OFF does not pause triggering. Source completion, Worker OFF, Stop Workflow and
failure stop scheduling. Startup, command admission and measurement completion
are bounded; a batch receives the existing action timeout multiplied by its
sample count, to allow buffered batches to complete without imposing a short
fixed limit. HTTP uses the existing action timeout.

Software Simple may instead use `command_trigger: true` with
`timer_interval_ms: null` and enabled Workflow Interaction. This disables the
automatic timer: only explicit BG Command Steps trigger measurements. Custom
batches do not support this option.

Scopes is also a Background source; Powers and Wavegen remain unsupported.
A Scopes binding requires a nonempty `scopes_measurements` list, with distinct
stable IDs, positive Channel numbers, nonempty Items and optional
`reference_channel`, `time_s`, `level`, `slope`, `occurrence` fields.
Measurement IDs contain ASCII letters, digits and underscores; the reserved
ID `value` is rejected. Scopes-specific `scopes_interval_seconds` is optional
(default 1.0), finite, nonnegative and at most 86400. This is the delay
**after** each completed Cycle, not a guaranteed acquisition rate. Meters rejects
these Scopes-only settings; Scopes rejects the Meters `timer_interval_ms`.

```json
{"backgrounds":[{"id":"scope-background","tool_instance_id":"scopes-1",
  "live_monitor":true,"limit_count":null,
  "scopes_measurements":[{"id":"ch1_frequency","channel":1,"item":"frequency"},
                         {"id":"ch2_vpp","channel":2,"item":"vpp"}],
  "scopes_interval_seconds":1.0}]}
```

The Scopes Manifest advertises optional `common.streaming` version 1 with
`deferred_start`. The opted-in Worker uses `--streaming`; after Ready and
`waiting`, Orchestrator validates the session, completes Scopes Setup Async
Jobs, sends one Tool-specific `measure-stream-start` command and observes the
later `active` event. HTTP 202 is acceptance, not a completed source start.
The source owns one session after starting and will not accept further ordinary
Jobs. Finite natural `ended` is not a process exit; Worker OFF sends `/stop`
and verifies Summary, EOF and actual exit. Foreground Scopes actions and the
Meters `run_bound` lifecycle remain separate. JSONL alone does not opt in.

All Chart settings belong to `output_views.charts`, independently of bindings.
Session-only and saved Charts share a limit of zero to eight. An empty list is
valid; reconciliation never creates a Chart, and the final Chart may be removed.
Live Monitor has no saved Chart configuration and does not count toward this limit. Dataset
selection and collapsed UI state are not persisted.

```json
{"type":"background","id":"start","background_id":"background-1",
 "action":"worker-on","capture":true}
```

`action` is `worker-on`, `worker-off`, `capture-on`, or `capture-off`.
`capture` defaults false in serialized inputs and is only meaningful for Worker
actions; true on Capture actions is rejected. The Desktop inserts Worker ON
with Capture unchecked, Worker OFF with Capture checked. A Tool Instance
bound to a Background cannot also be the target of any foreground Tool action,
including nested actions. Live resource validation includes all bindings and
rejects duplicate physical resources before starting Workers.

Repeated explicit ON/OFF is a Step error. Worker OFF without simultaneous
Capture OFF requires Capture already OFF; a checked simultaneous Capture OFF
fails if Capture was already explicitly switched OFF. Natural source completion
is separate: consume tail, Summary, EOF and actual exit, finalize any recording
Dataset and retain pending release. The first explicit Capture OFF acknowledges
an automatically finalized Capture; the first Worker OFF releases the runtime.
Capture ON on an ended source is rejected. Internal cleanup is idempotent and
does not apply these strict operator-action rules.

Each successful Capture ON creates a separate memory Dataset. Boundaries are
acknowledged dispatcher processing points, not instrument acquisition timestamps.
Worker ON with Capture prepares the Dataset and optional CSV before launching
the Background source. For Scopes, recording is ready before source Start and
each sample is one Cycle containing multiple independent measurements. Samples
never enter foreground ResultRows, variables, assertions or DataContext. Dataset status and quality are separate. Successful
exit requires Common v3 termination checks and the appropriate Tool-specific
sample sequence, Summary counts and data-integrity checks. Scopes uses
`index` for its Cycle sequence and `stream_summary` for final evidence;
`ended` alone is insufficient.
Meters may report `final_drain_complete: null` when no drain is applicable;
false is failure, and null never replaces the other completion evidence.

Only cleanup after an effective global Workflow Stop may classify an intentional
finite shortfall as stopped: the Worker must accept the stop, report
`stop_reason: stop_requested`, match the configured expected count and actual
received count, and pass the existing sequence, fatal-error, protocol, ended,
EOF and final-drain checks. This includes Meters' monitored shortfall result
(`ok: false`, summary and actual exit code 3, integrity `incomplete`) when there
is no overflow or other error. Simple summaries always report
`expected_readings: null` and `trigger_count_infinite: false`; Orchestrator uses
its configured `limit_count` to distinguish a finite shortfall from full
completion, and requires a successful process exit for a controlled Simple stop.
Ordinary Worker OFF keeps its strict validation: a finite source with fewer
samples than configured fails even when the Tool reports a successful stop.
The active Capture is incomplete for a finite shortfall or infinite stop;
infinite mode requires a null expected count. Dataset quality retains the
reported evidence, prior completed Captures are not downgraded by an intentional
shortfall, and cleanup without an active Capture creates no Dataset.

Scopes Samples preserve per-Measurement `value`, `unit`, `valid` and
`reason`; a null invalid value is never coerced to zero. Each Dataset stores
its fixed ordered Measurement field IDs and per-field valid/invalid counts,
min/max/average of valid readings. Meters keeps its scalar `value` dataset
and five-column CSV unchanged. Scopes Background Charts and the opt-in Live
Monitor choose one configured Measurement field at a time.

Scopes streaming CSV selects `scopes_format` before Run:
`values-only` (default) writes timestamp, elapsed time, Cycle index and
Measurement values with units; `values-quality` additionally writes
per-Measurement validity and invalid reason. Within one Scopes Background configuration, expanded column names (including fixed timestamp, elapsed time and Cycle columns and all unit/valid/reason suffixes) must be unique in both modes. Manual CSV/XLSX can choose either
mode on each export from the same complete memory Dataset. Empty invalid values
remain empty instead of becoming zero. Capture OFF does not stop the source.

Frontend queries are bounded: table windows at most 1,000 rows (Desktop uses
100), recorded Charts at most 2,000 representative samples, and opt-in Monitor
at most 1,000 recent Worker samples. Chart queries identify Run, Background and
Dataset, accept an optional visible X range and a bounded point budget, and return
total/visible/returned counts and sampling status. Line/Area retain bucket minima,
maxima and endpoints; Scatter/Column/Bar use actual, evenly distributed observations.
Zoom on Line/Area/Column requests a new visible range. Line Show All Raw Data
returns every visible sample up to 25,000; above that it returns counts/domain and
an explicit limit status with no points, allowing narrower Zoom without silent
sampling. These are display limits; the Dataset and exports remain complete.
Queries scan a fixed append-only prefix in short lock sections so ingestion can
continue between sections. Neither these query bounds
nor the bounded 8,192-event delivery queue imposes a Dataset or While limit.
Queue overflow fails the run explicitly. Dataset lifetime is the current run;
Clear Last Run or a new run releases it. CSV is not an authoritative reader or
recovery store.

Foreground Meters supports only Single. In both Simulation and Live, an
indeterminate foreground Measure count omits the Worker max-samples argument.
Finite foreground capacity planning and Background limit_count remain unchanged.

Enabled foreground/background CSV creation, write and final-flush errors signal
a fatal run error, stop further ordinary Steps and run bounded background and
Powers safety cleanup. This signal is independent of Graceful Loop Stop.
Committed rows, received samples and partial CSV files survive. Capture OFF
does not trigger manual export. Background manual CSV/XLSX reserves new names;
XLSX defaults to 300,000 samples per file, accepts 1–1,048,575, and splits larger
Datasets. The writer uses bounded source windows and constant-memory worksheet
spooling for export, without creating an internal file-backed Dataset store.

## FG/BG Interaction (internal version 0.3.0)

Every Workflow requires `interaction: {"enabled": false,
"max_active_command_status": 4096,"buffer":{"enabled":false,"mode":"fifo","overflow_policy":"fail-run"}}` (or explicit enabled settings). Missing
settings are rejected; there is no old-format fallback or migration. Capacity is
an integer from 1 to 65,536, shared across the Run, counting retained statuses
including admission reservations, rather than cumulative commands.

```json
{"type":"bg-interaction","id":"trigger","background_id":"background-1",
 "operation":{"kind":"command","command":"software-trigger","wait_for_completion":false},
 "timeout_ms":2000}
```

The existing data and command-result `operation` objects are `{"kind":"get-latest"}`, `{"kind":"wait-next"}`
and `{"kind":"get-command-result","source_step":"trigger"}`. The latter
references an earlier BG Command Step for the same Background, in the same or an
ancestor Loop scope. IF paths are checked at execution: an unexecuted source
fails the Get. Each iteration binds its own invocation ID and releases result
interest at scope exit. Root-scope interest lasts until Run end, including when
an IF skips its Get. Finishing an IF does not prove that a later legal reader
cannot execute; consume the retained result before another result-bearing
command in that scope. Copy/paste remaps internal source references.

Except for the two immediate Buffer Steps below, each interaction Step has one deadline, using `action_timeout` unless a positive
`timeout_ms` is supplied. Worker must be ON; Capture may be OFF. Get Latest
returns the newest complete native event or fails if it is absent/invalid; it
never falls back. Wait Next atomically subscribes for the first subsequent event,
including an invalid event, and may start before Source Active. Source Ended
rejects Wait Next but preserves Latest until Worker OFF. A new Worker lifecycle
invalidates old data and command references.

BG Command succeeds after reliable Accepted, or after Completed when
`wait_for_completion` is true. Its output is `null`; invocation IDs remain
internal to source-Step resolution. Get Command Result requires both Completed
and Result Ready and returns the native event as
Step Output for JSON Pointer/Binding. There is one retained result slot per
Background; potential IF readers reserve it conservatively. A successful Get
consumes it. Release Interest does not free an unresolved result; terminal,
unreferenced successes are reclaimed automatically. Result-only errors stay
available to legal readers without independently failing the Run.

Admission reserves global capacity before I/O. Busy, an occupied result slot, or
capacity exhaustion rejects before dispatch, without a queue. Only a verified
rejection rolls back admission. Ambiguous admission preserves status, fails the
Run, and quarantines the Runtime without retry. Late evidence cannot undo that
failure. Unconfirmed shutdown blocks affected resource reuse in the current
application process, including a switch to timer triggering or Foreground use.
Restarting the application requires the operator to first verify the external
tool's state; restart is not a Core-verified Recovery operation. No persistent
command history is created.

The Core retains facts and a sticky failure snapshot with revision notifications;
the Run controller applies fail-fast and existing Powers cleanup. A later command
failure does not rewrite its already successful Dispatch Step. Normal Run end
waits for all unfinished finite commands with one shared `action_timeout`;
explicit Worker OFF shares its deadline between waiting and shutdown. Unread
results do not extend that wait. Stop/failure cleanup skips ordinary command waits
and preserves existing Worker, Capture, summary and data-integrity checks.

| Background capability | Command / Result | Latest / Next |
| --- | --- | --- |
| Meters Software Simple, explicit command trigger | `software_trigger` control ACK; one validated sample with matching string `trigger_metadata.orchestrator_command_id` proves completion/result | Native sample |
| Other supported Meters Background modes | Unsupported | Native sample |
| Scopes numeric streaming | Unsupported | Native cycle; invalid measurements fail the Get |
| Serial streaming | `serial-send` / `serial-send-file` Async Job; native `job_finished` result | Native RX event |
| Powers / Wavegen | Background unsupported | Unsupported |

The Meters capability is based on meters-tool `56024a92ff34f957b5e35c10cf08605c9f08cc2d`
([Worker contract](https://github.com/tom758258/meters-tool/blob/56024a92ff34f957b5e35c10cf08605c9f08cc2d/docs/contracts/meters-worker-contract.md),
[JSONL contract](https://github.com/tom758258/meters-tool/blob/56024a92ff34f957b5e35c10cf08605c9f08cc2d/docs/contracts/meters-cli-jsonl-contract.md)).
The manifest must advertise `software_trigger` as `control`. HTTP 202 alone is
never completion. This control path does not create another async Job Tracker;
existing WorkerSession v3 validation and the sole Background dispatcher retain
ownership. No inferred batch completion, Serial TX, waveform streaming or new
external protocol is introduced.

### Optional FG/BG Data Buffer

`workflow.interaction.buffer` is required in the current Template, with explicit
`enabled` (Boolean), `mode` (`fifo` or `ring`) and `overflow_policy`
(`fail-run` or `continue`). New drafts use disabled, FIFO and Fail Run.
Buffer cannot be enabled unless FG/BG Interaction is enabled. No migration or
missing-field fallback is provided. Settings apply to all Backgrounds; each
Worker lifecycle has its own Buffer. Capacity is not configurable: at most
1024 complete native events and 16,777,216 bytes (16 MiB) per Background.

Account each entry by its compact JSON serialized UTF-8 length; invalid entries
store and account for the serialized error string. Count and byte limits both
apply. FIFO drops an incoming event when insufficient space remains. Ring
removes oldest entries until the incoming event fits. A single event larger
than 16 MiB is rejected in either mode without removing existing entries.
No capacity wait or truncation is allowed. Each discarded entry increments
`dropped_count`. Core records the facts; the dispatcher signals existing
RunFailure for Fail Run even if FG is not executing an Interaction Step.
Continue does not suppress other Worker, command or data-quality failures.
Fail Run must not replace a fatal event-processing error from the same event
or an earlier failure (including during Worker shutdown).
Latest, Next, Command Result and Capture are independent of Buffer retention.
Worker ON starts a new empty Buffer; Source Ended retains it; Worker OFF and
Run end release it. Already acquired FG results retain their existing scope.
No status reset or clear Step is provided. Settings and not runtime data are
serialized to Template.

```json
{"type":"bg-interaction","id":"batch","background_id":"background-1",
 "operation":{"kind":"get-buffer-data","read_mode":"pop",
              "selection":{"kind":"count","count":{"source":"literal","value":10}}},
 "timeout_ms":null}
```

`read_mode` is `peek` or `pop`; `selection` is either
`{"kind":"all"}` or `{"kind":"count","count":<ExpressionOperand>}`.
Count must be an integer from 1 to 1024; literal, variable and earlier Step
Output operands are supported, not calculations or time sources. ALL forbids
count. Both modes return immediately, oldest first, up to the requested count
or all available entries. An empty Buffer returns count 0 and data []. Peek
retains entries; Pop removes the entire successfully selected batch. If any
selected entry is invalid, the Step fails without consuming any entries or
publishing a success output. Peek and a later Pop are separate snapshots, not
a transaction. Worker must be ON (an ended Source may be read), Buffer enabled,
and timeout absent or null.

```json
{"type":"bg-interaction","id":"buffer-status","background_id":"background-1",
 "operation":{"kind":"get-buffer-status"},"timeout_ms":null}
```

Get Buffer Status reads only status. Both Buffer Steps use the same seven
status fields: `capacity`, `count`, `byte_capacity`, `buffered_bytes`,
`full`, `overflowed`, `dropped_count`. The first four and dropped_count
are numbers; full and overflowed are Booleans. Full means either limit has
been reached; a larger incoming event can overflow even if full is false.
Overflowed and dropped_count are sticky for the Worker lifecycle and do not
reset on read or Capture ON/OFF. Get Buffer Data returns
`{"count":n,"data":[...],"status":{...}}`; the outer count is the actual read
count, and status is the post-operation snapshot from the same atomic
operation. Get Buffer Status returns the status object directly.
Neither capacity is a process RAM limit; FG Arrays and other runtime data
are managed separately.

## Tool Instances and setup

Each Tool Instance has:

- id: a unique logical Tool Instance ID within the Template;
- display_name: optional presentation-only text; omitted when unset;
- tool: the external Tool Type ID; and
- setup: tool-specific setup data.

All Tool Types use the same optional `display_name` field. Names may contain ordinary Unicode text and may
be duplicated. Leading and trailing whitespace is trimmed when constructing or
loading a Template; empty or whitespace-only names are treated as unset and
serialized without the field, never as `"display_name": null`.

For example: `{"id": "powers-1", "display_name": "DUT Power Supply", "tool": "powers", "setup": {}}`.
The name affects presentation only. The `id`, Workflow Step `target`, local Live
Resource and identity keys, and runtime instance references remain unchanged.
Omitting `display_name` remains valid because instance names are optional.

The Tool Type selects the setup schema; setup fields do not determine the Tool
Type. Meters uses MetersSetup. Powers uses an optional per-channel Protection
Setup. Powers instances with `"setup": {}` are valid. Scopes uses optional
acquisition/channel settings; an empty Scopes setup remains valid.
Electronic Load uses optional `protection`, `average`, and `von` settings.
See [Electronic Load integration](electronicload-integration.md) for its
foreground Actions and run setup contract. Wavegen accepts an empty object or optional output.channels records. See [Scopes integration](scopes-integration.md) for
its setup shape, selected actions, and runtime file-output boundary.

For example, a Powers instance may contain:

    "setup": {
      "protection": {
        "channels": [
          { "channel": 1, "ovp_voltage": 5.5, "ocp": "on",
            "ocp_delay": 0.05, "ocp_delay_trigger": "setting-change" }
        ]
      }
    }

When `protection` is present, `channels` must be non-empty. Each channel is a
positive integer and may occur only once. Each record must configure at least
one of `ovp_voltage`, `ocp`, `ocp_delay`, or `ocp_delay_trigger`. OCP accepts
`on` or `off`; delay trigger accepts `setting-change` or `cc-transition`.
Omitted fields mean leave the instrument setting unchanged and are not sent as
null or given implicit defaults. Orchestrator checks nonnegative finite numbers
and structure; powers-tool remains authoritative for model support and limits.

For a referenced Powers instance with Protection Setup, execution starts its
Worker, requests Safe-Off for all channels, checks the existing protection
trip state for all channels, then applies each configured channel before the
Workflow begins. An already reported trip blocks the Workflow. Orchestrator
never automatically clears protection. The final Safe-Off and Worker shutdown
still run. Live sends these requests to real hardware under its existing
resource, confirmation, and authorization rules. Simulation sends the
corresponding initialization and cleanup requests through powers-tool's
stateful simulate contract and performs no real hardware I/O. Execution Mode
remains runtime state and is not saved in this Template.

Workflow Tool Actions use target to reference an existing Tool Instance. A
Template can declare multiple instances of one Tool Type. Meters setup uses
the existing DC Voltage and DC Current fields, including Auto/Manual range
mode, manual range, NPLC, and Auto Zero. DC Voltage additionally supports
Input Impedance; DC Current additionally supports Current Terminal. These
fields are mutually constrained by the selected measurement type.

Both DC Voltage and DC Current may specify `vm_comp_slope` as `pos` or `neg`.
When omitted, Orchestrator does not pass `--vm-comp-slope`, leaving the
instrument's VM Comp setting unchanged. When this field is omitted, no VM Comp slope is specified.

Manual range mode requires a manual range. Auto mode ignores any stored manual
range and does not emit a range startup argument. Meters trigger mode defaults
to `software`. Foreground Measure permits only this mode, presented as **Single**,
and returns one reading. Every other mode requires Background use; direct JSON
Templates containing a foreground Measure in another mode are rejected.

Background supports all six modes described above. Custom modes accept
`sample_count` (default 1) from 1 through 1,000,000, may specify `buffer_drain_size`, and may
explicitly accept the external tool's buffer-overflow risk. Count is configured
in `backgrounds`, not derived from foreground Measure occurrences. The external
tool remains authoritative for model capabilities, reading-memory capacity and
instrument-specific limits.

External modes optionally accept `hw_trigger_slope` (`pos` or `neg`) and
`hw_trigger_delay_s` (a finite non-negative number), forwarded as
`--hw-trigger-slope` and `--hw-trigger-delay-s`. Omission uses the Tool defaults;
other modes do not forward these fields. The Tool validates its hardware limits.

[Wavegen integration](wavegen-integration.md) defines the foreground actions,
optional single-run output initialization and numeric array binding for List Sweep.
Wavegen arguments stay flat until resolution. Authorization is never stored in the Template; the instance simulation model
is saved separately from action arguments. Scopes supports the selected Foreground actions documented in its integration reference.

## Tool fields

Use a fixed Setup. Unless specified, omitted optional settings request no
change. For a foreground Action use an object in `arguments` and supply
dynamic values by parameter name under `bindings`. Use one source per key.
Prefer fixed selectors. A binding must resolve to the same JSON type a
fixed argument would use. Setup and the restrictions under Workflow steps
are checked on load. Resolved inputs, Worker responses, model support and
physical limits require execution. Results below are JSON Pointers relative
to a successful Step, before an Output selects a column. Read the empty
pointer for the complete native result when a field is conditional.

| Tool | Simulation model IDs (first is default) | Example ID |
|---|---|---|
| `meters` | keysight-34461a, keysight-34460a | meters-01-dc-voltage |
| `powers` | keysight-e36312a, keysight-edu36311a, keysight-e3646a, gw-instek-psm-2010 | powers-04-protection-check |
| `scopes` | keysight-dsox4024a, keysight-dsox2004a, keysight-dsox3024a, keysight-dsox4034a, tektronix-tbs2074, tektronix-tds2024b, tektronix-tbs1052b | scopes-03-measure-validity |
| `serial` | omit model, foreground loopback-v1, background periodic-rx-v1 | serial-04-query-parse |
| `wavegen` | keysight-33512b, keysight-33510b, keysight-33521b | wavegen-08-list |
| `electronicload` | itech-it8812c | electronicload-01-cc-measure |

### Meters

Minimal DC Voltage `setup`:

```json
{"measurement":"voltage-dc","range_mode":"auto","nplc":1,"auto_zero":"on"}
```

| Setup keys | Values |
|---|---|
| `measurement` required | `voltage-dc` (V) or `current-dc` (A) |
| `range_mode` required | `auto` or `manual`. Only manual needs numeric `manual_range` in V or A |
| `nplc`, `auto_zero` required | number of power line cycles, and `on`, `off` or `once` |
| `dcv_input_impedance` | DCV only, `default`, `ten-megohm` or `auto` |
| `current_terminal` | DCI only, integer 3 or 10 (A) |
| `vm_comp_slope` | `pos` or `neg` |
| `trigger_mode` | `software` default, `immediate`, `external`, `software-custom`, `immediate-custom`, `external-custom` |
| External modes | optional `hw_trigger_slope` pos/neg and `hw_trigger_delay_s` nonnegative seconds |
| Custom modes | `sample_count` integer 1–1000000 (default 1), optional `buffer_drain_size` integer 1–10000, `allow_buffer_overflow_risk` boolean (false) |

Unused manual range, impedance and terminal may serialize as null. The only
foreground Action is `measure` with `arguments:{}`, no bindings, software
trigger. Read numeric `/value` and string `/unit`. For repeated background
samples see [limits and triggers](#background-ownership-and-actions) and
`meters-04-background-capture`. Use Interaction for command-triggered reads.

### Powers

See [Setup](#tool-instances-and-setup) for optional protection (OVP volts,
OCP delay seconds). Foreground only. Use a positive integer `channel` on
every Action. Only `protection-status` also accepts the string `"all"`.
Use fixed channels for portability. The adapter checks the resolved object
at execution, so a channel error may survive static validation.

| Action | Remaining arguments | Result |
|---|---|---|
| `set-output` | one or both numeric `voltage` V, `current` A, numeric bindings below | native envelope, use measure for actual readings |
| `output-on`, `output-off` | none | native envelope, no measurement |
| `measure` | none, fixed channel (1–4294967295), no bindings, checked at load | numbers `/data/measurements/voltage` V and `/data/measurements/current` A |
| `protection-status` | none | booleans `/protection_tripped`, `/over_voltage_tripped`, `/over_current_tripped` |

### Scopes

[Setup, eleven Actions and readback](scopes-integration.md) covers fixed
selectors and numeric binding restrictions. Use `measure` with
`{"channel":1,"item":"vpp"}` for CH1 peak-to-peak. Check boolean `/valid`
before numeric `/value`. Read `/unit` from the measurement. Background
cycles use `scopes_measurements` instead of foreground Actions, as in
`scopes-06-background-cycles`.

### Serial

Required even for TCP: `transport` (`serial` or `tcp`) and `baud` (positive
integer bits/s). UART defaults are `data_bits` 8 (5–8), `parity` none
(none/odd/even), `stop_bits` 1 (1/2), `flow_control` none
(none/software/hardware), `timeout_ms` 1000 (unsigned integer).
See [transport](#serial-uart--tcp-client-transport-template) for TCP.
Only TX value supports binding. The adapter constructs Worker hex arguments.

| Foreground Action | Template arguments | Successful data |
|---|---|---|
| `send` | `tx_format` text or hex-byte, `tx_value` string or number respectively | `/tx_hex` string, `/tx_bytes` count |
| `send-file` | `path` string | `/bytes_written` count |
| `receive` | read options, defaults to single | `/rx_hex` string and `/rx_bytes` count on completed read |
| `query` | send fields and read options, defaults to delimiter | TX and RX as above on completion |

See [read modes and timeout fields](#serial-foreground-tool-actions-template)
and [background RX and TX](#serial-background-rx-and-tx-template).
To request exactly two bytes set `receive_mode` to `fixed` and
`expected_bytes` to 2. For a mandatory reply set `fail_on_read_timeout`
to true. Compare decoded bytes when casing may vary.

### Wavegen and Electronic Load

Both are foreground only. [Wavegen](wavegen-integration.md) lists the flat
waveform, output, synchronization and trigger fields and readback paths.
[Electronic Load](electronicload-integration.md) lists protection, fixed
modes, input control and measurement paths. Both check argument structure
at load and capabilities during preparation or execution.

## Workflow steps

Every entry below goes in `workflow.steps` or a child step array. Include
`type` and `id` on every object. Fields are required except where marked
optional. A comparison means three sibling fields `left`, `operator`,
`right` using the [operand rules](#inputvalue-and-expression). Use the empty
pointer `""` for a whole step result and `/key/0` for the first element of
a nested array. Escape ~ and / in keys as ~0 and ~1 respectively. A missing
path is a resolution error. Branch on validity or timeout before using
conditional fields. A present JSON null is a value.

| type | Other keys | Successful result / scope |
|---|---|---|
| `assert` | comparison, `message` string | true or step fails |
| `wait` | `duration_ms` unsigned integer | null |
| `if` | comparison, `then_steps` and `else_steps` arrays | only selected branch runs, initialize shared variables outside |
| `for` | `variable`, `range` with decimal strings start/stop/step, `steps` | loop variable local, aggregate null |
| `while` | comparison, `max_iterations` positive integer or explicit null, `steps` | aggregate null, see [unlimited restrictions](#while-semantics) |
| `set-variable` | `variable`, `value` InputValue | assigned value |
| `string-process` | `operation` string, `arguments` operand map | `/value`, see [operations](#string-process-and-byte-process) |
| `byte-process` | `operation` object with kind, `arguments` operand map | `/value`, zero-based byte offsets |
| `array-process` | `operation` string, `arguments` operand map | `/value`, see [arrays](#array-process) |
| `tool-action` | `target`, `action`, `arguments`, optional `bindings` map of parameter to InputValue (empty omitted) | [tool-specific result](#tool-fields) |
| `background` | `background_id`, `action`, optional `capture` bool (false) | null, [Worker and Capture lifecycle](#background-ownership-and-actions) |
| `bg-interaction` | `background_id`, `operation` object with kind, `timeout_ms` optional/null subject to operation | command, sample or buffer result, see FG/BG Interaction |
| `output` | `page`, `name`, `value` InputValue, optional `time_format` | resolved value, [row commit](#output-pages-and-resultrow-semantics) |
| `show-message` | `target`, `fields` array | rendered string, [message fields](#show-message-semantics) |

Replace the example's entire `workflow.steps` array with this one. The
inner assignment updates an outer variable. The Output reads it after
the branch. Referencing `sum` there would cross scope. For the two
Background types see the complete `meters-05-latest-next` example in the
export. For Tool Action see `serial-04-query-parse`.

```json
[
  {"type":"set-variable","id":"seed","variable":"x","value":{"source":"literal","value":0}},
  {"type":"string-process","id":"size","operation":"length","arguments":{"input":{"source":"literal","value":"OK"}}},
  {"type":"byte-process","id":"bytes","operation":{"kind":"byte-length"},"arguments":{"input":{"source":"literal","value":"4F4B"}}},
  {"type":"assert","id":"same","left":{"source":"step-output","step_id":"size","pointer":"/value"},"operator":"equal","right":{"source":"step-output","step_id":"bytes","pointer":"/value"},"message":"Unexpected length"},
  {"type":"set-variable","id":"list","variable":"items","value":{"source":"literal","value":[2,3]}},
  {"type":"array-process","id":"first","operation":"get-item","arguments":{"input":{"source":"variable","variable":"items"},"index":{"source":"literal","value":0}}},
  {"type":"for","id":"repeat","variable":"i","range":{"start":"1","stop":"2","step":"1"},"steps":[
    {"type":"if","id":"positive","left":{"source":"variable","variable":"i"},"operator":"greater-than","right":{"source":"literal","value":0},"then_steps":[
      {"type":"set-variable","id":"sum","variable":"x","value":{"source":"expression","operator":"add","left":{"source":"variable","variable":"x"},"right":{"source":"step-output","step_id":"first","pointer":"/value"}}}
    ],"else_steps":[]}
  ]},
  {"type":"while","id":"check","left":{"source":"variable","variable":"x"},"operator":"less-than","right":{"source":"literal","value":4},"max_iterations":1,"steps":[{"type":"wait","id":"pause","duration_ms":1}]},
  {"type":"output","id":"total","page":"Results","name":"Total","value":{"source":"variable","variable":"x"}},
  {"type":"show-message","id":"report","target":"message-1","fields":[{"kind":"output","step_id":"total","pointer":""}]}
]
```

Powers `set-output` sets one or both power supply setpoints without enabling
output. Its required `channel` is a positive integer. Optional `voltage` and
`current` are JSON numbers when present, and at least one must be supplied,
either in `arguments` or through an InputValue binding with the same key. The
Desktop calls `current` **Current Limit**. For example:

    {
      "type": "tool-action",
      "id": "power-set-1",
      "target": "powers-1",
      "action": "set-output",
      "arguments": { "channel": 1, "voltage": 5.0, "current": 0.2 }
    }

The Powers adapter sends `set-output` as the external Worker's `set` command,
with only the setpoints present after bindings resolve. `Power Output ON` is a
separate action. The obsolete `set-voltage` action is rejected; use
`set-output` with a voltage setpoint instead.

Numeric setpoints accept only numeric literal, Variable, or Calculation sources.
This applies to Scopes `channel-scale.volts_per_division`, `channel-offset.volts`,
`timebase-scale.seconds_per_division`, `timebase-position.seconds`, and
`trigger-edge.level`, plus Powers `set-output.voltage/current`. Calculation operands must be numeric literals or
Variables, and operators may be Add, Subtract, Multiply, Divide, Round, Floor, Ceil or Trunc. The four rounding operators use a single operand. Effective
fixed arguments must be JSON numbers. Bindings override arguments as usual;
dynamic variable values remain subject to runtime and Worker validation.
Each of the five Scopes setpoints is required in `arguments` or `bindings`.
Powers `set-output` requires at least one setpoint.

Scopes `measure.item` and `trigger-edge.slope` require fixed nonempty strings;
`capture.points` requires a fixed positive JSON integer. None accepts a binding.
Template construction and JSON loading enforce these rules recursively in For
and While bodies, based on the target instance's Tool Type and Action. Other
parameters and general workflow dataflow retain their existing source rules.
Desktop choices come from Scopes capabilities; Core does not maintain
general model allowlists, and Scopes validates final model support. The
AutoScale Keysight-only restriction below is a specific Orchestrator policy.

Scopes `single-wait` accepts optional fixed positive integer
`trigger_timeout_ms` (default 5000) and `trigger_poll_interval_ms`
(default 100). The poll interval must not exceed the trigger timeout. Extra
arguments (including `force_trigger_on_timeout`) and all bindings are
rejected. The original result can be referenced by later steps; a confirmed
trigger timeout is a successful Step result, not a Workflow failure.
Invalid Worker or instrument failures remain failures.

Scopes `autoscale` uses the Tool Action shape.
Its optional fixed arguments are `source_channel` (a nonempty array of distinct
positive analog-channel numbers), `acquire_mode` (`normal` or `current`),
and `channels` (`all` or `displayed`). Omit unused keys; empty arrays,
unknown keys, and bindings are rejected. The Orchestrator supports AutoScale
only with its four registered Keysight models. As Live model identities are
not stored in Templates, model and physical channel availability are checked
in Live Preflight and Core Run, not invented at Template load. This applies
recursively inside For, While, and If. Background Streaming cannot share a
Foreground Tool Instance.

Powers `measure` is a foreground read-only Tool Action. It requires exactly one
fixed `channel` argument: a positive integer, without bindings or additional
fields. The Desktop uses the existing Powers Capability-backed channel selector.
It maps to Powers Worker v3 `measure`, waits for the completed Job, and retains
the full Worker result envelope. `/data/measurements/voltage` and
`/data/measurements/current` are finite numeric actual readings (V and A);
`/data/channel` identifies the measured channel. A missing, malformed, or
channel-mismatched measurement fails the Step. Use subsequent Output, Assert,
or Calculation steps to consume these fields; reading alone does not publish
a Result column or control the power output. This Action does not enable
Powers Background Streaming.

Powers `protection-status` is a read-only Tool Action. Its required `channel`
argument is an exact positive JSON integer or the exact string `"all"`; no
other argument fields are accepted. For example:

    {
      "type": "tool-action",
      "id": "power-protection-1",
      "target": "powers-1",
      "action": "protection-status",
      "arguments": { "channel": "all" }
    }

The action maps to the Powers Worker `protection-status` command. Its Step
Output preserves the full Worker result envelope and adds top-level booleans
`protection_tripped`, `over_voltage_tripped`, and `over_current_tripped`.
`protection_tripped` is the OR of the two trip flags in `data.protection`.
An Assert can compare `/protection_tripped` with the Boolean literal `false`
to fail the Workflow when protection has tripped.

Every step has an explicit stable id. Step IDs are unique across the whole
workflow, including nested bodies. Output names are unique across the whole
workflow, case-sensitive and without normalization. Step-output references
must refer to an earlier step that is visible from the current lexical scope.

For and While bodies, and both If branches, are ordered step lists.
If, For, and While share a control nesting limit of eight levels.
There is no break, continue, boolean expression tree, or timeout
semantics in the current Template format.

## Show Message semantics

A `show-message` step writes text to one of three independent Messages Panel
tabs. It produces no Output Page, Popup, or Assert, and it does not affect CSV
or chart data. It resolves its fields when it executes, so an Output reference
always reads the value from the current iteration rather than a previous loop
pass.

A Show Message step never contributes an Output column or a ResultRow of its
own. A workflow that contains no Output step at all still commits the
pre-existing single empty `Results` row described under Output Pages; that
fallback is unrelated to Show Message and is unchanged by it.

`target` is `message-1`, `message-2`, or `message-3`. `fields` is an ordered
list of 1 to 10 entries; each entry has a `kind` and a `newline` flag that
defaults to `false`. For example:

    {
      "type": "show-message",
      "id": "show-message-1",
      "target": "message-1",
      "fields": [
        { "kind": "text", "text": "Iteration: ", "newline": false },
        { "kind": "output", "step_id": "iteration", "pointer": "", "newline": true },
        { "kind": "text", "text": "Double: ", "newline": false },
        { "kind": "output", "step_id": "double", "pointer": "", "newline": false }
      ]
    }

- `text` entries are user-entered content of at most 256 Unicode characters,
  counted in code points so astral characters such as Emoji are not truncated
  early.
- `output` entries name a step ID and an optional JSON Pointer; `""` selects the
  complete Step Output. The referenced step must be a `StepKind::Output` that is
  earlier than the Show Message step and visible from its lexical scope. The
  ordinary earlier-step and lexical-scope reference rules apply unchanged, and a
  visible but non-Output step is rejected as well; the reference is never
  redirected to another step.
- Fields concatenate in order. A newline follows every entry whose `newline` is
  `true`, except the last entry. Every message record then ends with exactly one
  newline, so consecutive Show Message steps never merge into one line and a
  flagged last field never produces a blank line.
- An `output` entry must resolve to a single scalar. A string, number, boolean,
  or `null` is displayed as text; an array or object fails the step with an
  explicit error and emits no message. Background samples are not foreground
  Step Outputs.
- One produced message is bounded to 4096 Unicode characters so a long scalar
  Output cannot grow the buffer without limit. A longer record is cut on a
  character boundary, marked with `…[truncated]`, and still ends with exactly one
  newline.
- One successful Show Message execution produces exactly one message record and
  keeps its normal Step Execution record. The composed text is delivered only
  through the message record; it is not repeated in the Execution History
  preview, `latest_execution`, or step summaries.
- Message records are runtime data. They are not stored in the template and are
  not exported. Each tab keeps its most recent 1000 records in production order
  and reports a cumulative total.

### Message lifecycle

Messages belong to the run that produced them and are cleared with that run's
Last Run:

- a run that ends normally keeps them;
- a run that fails keeps every message produced before the failure;
- a gracefully stopped run keeps the messages its completed iterations produced;
- starting a new run clears the previous run's messages;
- **Clear Last Run**, a new Template, and opening a Template clear them together
  with the rest of the Last Run.

## InputValue and Expression

For a direct InputValue use `{"source":"literal","value":2}`,
`{"source":"variable","variable":"x"}`, `{"source":"elapsed-time"}`
or `{"source":"timestamp"}`. The two remaining shapes are shown below.
For a unary expression use `{"source":"expression","operator":"floor","left":{"source":"literal","value":1.5}}`.

An InputValue can use these sources:

- elapsed-time;
- timestamp;
- literal;
- variable;
- step-output; or
- expression.

An expression has a left operand and operator. Binary expressions also have a required right operand; unary round, floor, ceil and trunc expressions must omit right. Expression
operands can be literal, variable, or step-output. Nested expressions are not
supported. Arithmetic operators are add, subtract, multiply, and divide. Unary operators are round, floor, ceil and trunc; round uses halfway-away-from-zero semantics.
Ordering comparison operators are greater-than, greater-than-or-equal,
less-than, and less-than-or-equal. Equality comparison operators are equal
and not-equal. Arithmetic and ordering comparisons require JSON numbers;
equality compares JSON values directly without type coercion.

For example, x multiplied by 2 is represented as:

    {
      "source": "expression",
      "left": { "source": "variable", "variable": "x" },
      "operator": "multiply",
      "right": { "source": "literal", "value": 2 }
    }

A step-output operand contains a step_id and a JSON Pointer, for example:

    {
      "source": "step-output",
      "step_id": "meter-read-1",
      "pointer": "/value"
    }

Elapsed time is sampled from the Executor's monotonic runtime context,
measured in seconds and truncated to millisecond resolution. Timing starts
after Worker preparation and CSV setup. Timestamp is a wall-clock value in
fixed UTC+08:00 ISO-8601 form with exactly three millisecond digits. Both are
resolved when the InputValue is used in a Set Variable, Output, or Tool Action
binding. Only explicit Outputs become ResultRow/CSV columns. Expression
operands do not support the two time sources.

Assert, While, and If reuse the same operand representation and accept the six
comparison operators. A true Assert comparison succeeds with boolean true as
its step result. A false Assert comparison uses the configured message, or
Assertion failed. when the message is blank. Invalid references and expression
resolution errors retain their existing validation/diagnostic behavior.

## String Process and Byte Process

The new Step kinds `string-process` and `byte-process` require no Tool
Instance. Both have `id`, `operation`, and `arguments`. Each argument is an
existing ExpressionOperand (literal, variable, or step-output); expressions
and the two time sources are not supported. Required argument names are
operation-specific; missing or extra arguments are rejected. Variable and
Step Output references follow the existing lexical and sequential rules.
Runtime data types and ranges are checked when executing the step.

A String Process operation is a kebab-case string, for example:

    {
      "type": "string-process",
      "id": "extract",
      "operation": "substring",
      "arguments": {
        "input": { "source": "literal", "value": "STATUS:PASS" },
        "start_index": { "source": "literal", "value": 7 },
        "length": { "source": "literal", "value": 4 }
      }
    }

| Operation | Required arguments | Result value |
|---|---|---|
| length | input | number |
| substring | input, start_index, length | string |
| concat | input, append | string |
| contains | input, search | boolean |
| index-of | input, search | number |
| replace | input, search, replacement | string |
| trim | input | string |
| to-upper-case | input | string |
| to-lower-case | input | string |
| to-number | input | number |

String arguments must be JSON strings. Index and length arguments are
non-negative integral JSON numbers, counted in Unicode code points. Substring
requires the full range to be in bounds; a zero length is allowed. Search is
case-sensitive and nonempty. Index-of returns the first matching index or -1;
contains returns false when not found. Replace changes all non-overlapping
matches, and an empty append or replacement is valid. To-number trims surrounding
whitespace and accepts signed integers, decimals and scientific notation;
invalid and non-finite results fail, as do nonzero inputs that underflow to zero.

A Byte Process operation is an object with a `kind` discriminator. The two
numeric conversion kinds additionally require `byte_order` (msb-first or
lsb-first) and `number_format` (signed or unsigned). For example:

    {
      "type": "byte-process",
      "id": "decode",
      "operation": {
        "kind": "hex-to-number",
        "byte_order": "msb-first",
        "number_format": "unsigned"
      },
      "arguments": {
        "input": { "source": "literal", "value": "AA010CE400FF" },
        "start_index": { "source": "literal", "value": 2 },
        "byte_count": { "source": "literal", "value": 2 }
      }
    }

| Operation kind | Required arguments | Result value |
|---|---|---|
| byte-length | input | number |
| get-byte | input, byte_index | number (0–255) |
| get-bytes | input, start_index, byte_count | hex string |
| concat | input, append | hex string |
| contains | input, search | boolean |
| hex-to-number | input, start_index, byte_count | number |
| number-to-hex | input, byte_count | hex string |
| hex-to-text | input | string or null |
| text-to-hex | input | hex string |

Except for number-to-hex (numeric input) and text-to-hex (UTF-8 text input),
Byte Process expects Hex Strings. Hex input accepts either letter case and
whitespace between complete byte pairs; output is uppercase without whitespace.
Odd-length or invalid Hex fails. Indexes and counts are non-negative integral
JSON numbers; ranges must be in bounds. Contains matches whole bytes and rejects
empty search bytes. The two numeric conversions require byte_count 1–4 and
support MSB First (Big Endian) or LSB First (Little Endian), without reversing
bits. Signed conversion uses two's complement; fractional or out-of-range
numeric input fails without truncation. Hex-to-text decodes strictly as UTF-8:
valid Hex representing invalid UTF-8 succeeds with null.

Each individual input and output string is limited to 1 MiB (1,048,576 UTF-8
bytes), inclusive; exceeding it fails the step without truncation. A continuous
Hex String can represent at most 524,288 raw bytes under this limit. The
limit applies to these two Step kinds only, not global Variable storage,
Serial RX, or Capture Datasets.

A successful Process step returns exactly `{"value": ...}` in Step Output,
including a present null when Hex-to-text cannot decode. A failed step does
not publish a successful result. Process steps do not modify Variables,
create ResultRows, invoke external Tools, or implement Serial framing. Existing
Tool Action binding source restrictions remain unchanged.

## Array Process

`array-process` is a Tool-independent Workflow Step. Its operation is
`length` or `get-item`; the former requires only `input`, the latter also
requires `index`. Input is an earlier visible Variable or Step Output
ExpressionOperand (not a literal). Index is a literal, Variable or Step Output
non-negative integer, zero-based. A non-Array input, non-integer, negative or
out-of-bounds index fails. Length of an empty Array is 0. Get Item preserves
the original JSON value, including Null, Object or nested Array.

```json
{"type":"array-process","id":"item","operation":"get-item","arguments":{
 "input":{"source":"step-output","step_id":"batch","pointer":"/data"},
 "index":{"source":"variable","variable":"i"}}}
```

Successful output is `{"value":...}`, referenced with `/value` or a nested
JSON Pointer such as `/value/rx_hex`. The source is not modified. No additional
global Array limit or manual fixed Array editor is introduced. Existing
String/Byte Process string-size restrictions still apply to their own inputs
and outputs. Array Process uses read-only source access without cloning the
entire Array for each item.

## For ranges and lexical scope

A For range stores start, stop, and step as exact decimal strings:

    {
      "type": "for",
      "id": "sweep",
      "variable": "voltage",
      "range": { "start": "0", "stop": "0.3", "step": "0.1" },
      "steps": []
    }

Numeric JSON values are rejected for these fields. The range uses
rust_decimal::Decimal and exact scaled-integer arithmetic. Decimal values
have a 96-bit mantissa and scale 0 through 28. Normalized start, stop, and
step must fit at a common scale, except that equal endpoints produce one
iteration. A zero step, wrong direction, unrepresentable common scale, or
count overflow is invalid.

The stop is inclusive only when it is reachable on the step grid. For
example, 0 to 0.3 by 0.1 has four values, while 0 to 0.35 by 0.1 ends at
0.3. Equal start and stop always produce one value with any nonzero step.
NumericRange owns the exact iteration count and computes value_at(index)
without allocating a value list. The count fits in usize and uses no
floating-point tolerance or rounded decimal division. Expression arithmetic
and measurement values retain their existing JSON behavior.

For bodies execute sequentially for every range index. The Executor converts
the exact Decimal value once into the existing JSON numeric representation
before binding the loop variable. The binding is lexical: a previous value is
restored after success or failure, or the variable is removed if it did not
exist before the For. Inherited ordinary variables remain mutable across
iterations and after the For. Newly introduced body variables are local to
that iteration.

Body StepOutputs are cleared before each iteration and when leaving the For.
A body can read earlier root outputs and earlier body siblings from the
current iteration, as well as variables visible in its enclosing scope. A
later root step cannot read a body StepOutput.

Template validation rejects statically unavailable Variable references in InputValues,
Calculation operands and bindings. Visibility follows the existing sequential
scope: earlier Set Variable assignments and enclosing For bindings are available;
body-local declarations do not escape an iteration. Inherited assignments and
shadowed For bindings keep the runtime lifecycle described above. Validation does
not predict values, loop counts or condition results.

## If semantics

An If step has one condition (left, operator, right) and two ordered step
lists named then_steps and else_steps. Both fields are required arrays; either
may be empty. The condition is evaluated once at each If occurrence. True
selects then_steps and false selects else_steps; the other branch is never
executed, recorded as completed, or used to produce an Output.

Both branches are validated statically, including unique Step IDs, Tool
references, InputValue bindings, and Output names. Earlier enclosing
Variables/StepOutputs are visible within a branch. New Variables and
StepOutputs local to a branch do not become visible outside it or in the
opposite branch. Mutations to Variables declared before If remain visible
afterwards. On exit, branch-local runtime values are cleared.

If is a control container, not a loop or row scope. Its Outputs participate
in the enclosing root/For/While row and its Loop Path remains unchanged.
An executed Output contributes its value; an Output from the unselected
branch has a null/blank cell in an otherwise committed row, while the
unselected Step has no execution record. No synthetic row is created when
neither branch produces an Output. An incomplete enclosing row is discarded
under the existing failure/Stop rules.

An If can wrap an Unlimited While so long as no For or While is among its
ancestors; the existing nonempty body and finite nested-loop rules still
apply. For/While/If control nesting counts toward the shared eight-level
limit. For Foreground Meters sample planning, an If contributes the maximum
of its two mutually exclusive branches; the existing Worker reserve rule
remains unchanged.

Example:

    {
      "type": "if", "id": "check-ready",
      "left": {"source": "variable", "variable": "status"},
      "operator": "equal",
      "right": {"source": "literal", "value": "READY"},
      "then_steps": [{"type": "wait", "id": "ready-wait", "duration_ms": 100}],
      "else_steps": []
    }

## While semantics

While evaluates its comparison before each iteration using current variables
and visible earlier StepOutputs. It has no loop variable. Updates to inherited
ordinary variables persist across iterations and after the While; body
StepOutputs follow the same lexical clearing rules as For.

The schema requires max_iterations to be present. A positive integer is a
finite limit. Explicit null means Unlimited. Zero is invalid and omission is
invalid. A finite While evaluates its condition once more after exactly the
allowed number of successful body executions; false succeeds, while a still
true condition fails with the existing max-iterations diagnostic.

An initially false While succeeds without executing its body. A condition
resolution error or body failure fails the aggregate. A successful aggregate
produces JSON null. Unlimited While runs until the condition becomes false,
the body fails, or graceful Stop is requested. Unlimited While is allowed at
root or inside If branches without a For/While ancestor, must contain at
least one body step, and may contain finite nested loops. A row-producing While that executes zero iterations commits no
synthetic row.

Desktop presents completed iteration numbers starting at 1, but the contract
metadata is zero-based. While does not expose a percentage for unlimited
execution, and external tool limits still apply.

## Output Pages and ResultRow semantics

Time-source Output steps require a per-step `time_format` object:

- Elapsed: `{"kind":"elapsed-time","format":"seconds"}`. Allowed formats are
  `seconds`, `minutes-seconds`, `hours-minutes-seconds`, and `days-decimal`.
- Timestamp: `{"kind":"timestamp","include_date":true,"include_utc_offset":true}`.
  Both booleans are required. New Desktop Outputs default to Seconds or both
  Timestamp options enabled.
- Non-time Output steps omit `time_format`. Missing or mismatched time settings
  are rejected; there is no migration. Set Variable and Tool Action InputValues
  retain their existing wire shape and time-source behavior.

Desktop Output Data formats values without changing committed ResultRows. XLSX
writes numeric cells: Seconds retains seconds with `0.000`; other Elapsed formats
use seconds / 86400 with `[mm]:ss.000`, `[hh]:mm:ss.000`, or
`0.000000000 "d"`. Timestamp retains its complete UTC+08:00 local date/time as
an Excel serial, using `yyyy-mm-dd"T"hh:mm:ss.000"+08:00"` with the date and
offset portions independently omitted for display. CSV and streaming retain raw
seconds and the complete ISO timestamp. Timestamp can be Scatter X, converted
to absolute milliseconds; it cannot be a selected Y/statistical Output in saved
Charts. Axis labels and hover display use its Output settings in fixed UTC+08:00.

Every Output step has explicit id, name, page, and value fields. A newly
created Desktop Output may default to the Results page, but page is explicit
Template data and is not a deserialization fallback.

Pages are derived from Outputs in definition order. Each Page is bound to the
complete lexical loop Step ID path that owns its row scope, not merely to loop
depth. Different paths cannot share a Page; one path may contain multiple
Pages. A Page has its own ordered headers and flat rows. Page names are also
CSV file stems and Excel worksheet names: they must be 1-31 characters,
trimmed, non-control, free of filename/worksheet-invalid characters, and not
reserved Windows or Excel names.

A root Output Page commits one ResultRow after the complete owning root
execution succeeds. A successful workflow without any Output still produces
one empty root row. A failed or incomplete workflow commits no root row.
Nested Page rows commit only after their entire owning iteration succeeds.
Rows staged by a failed or stopped ancestor iteration are discarded without
rolling back already committed descendant rows. For example, three outer
iterations and four inner iterations produce three Outer rows and twelve
Inner rows when all iterations succeed.

ResultRow outputs reuse WorkflowOutput values and use the Page's Output names
as columns. Iteration metadata is not a Workflow Output column.

Foreground Meters Measure returns one scalar sample object. Output references
and expressions resolve normally; there is no foreground Custom batch source or
per-sample Page row expansion. Background Custom samples remain in their own
Datasets and cannot become foreground variables or Outputs. Shared row batching
for CSV delivery and export is independent of Meters acquisition batches.

## Execution occurrence metadata

WorkflowRunResult contains ordered StepExecution records and committed
ResultRows. Step IDs identify definitions and are not duplicated to represent
occurrences. A body execution carries either:

- ForIteration: the enclosing For Step ID and a zero-based iteration index; or
- WhileIteration: the enclosing While Step ID and a zero-based iteration index.

An occurrence never carries both kinds of metadata. Root executions and root
rows carry neither. Body StepExecutions retain their original Step IDs. For a
successful For, completion order is earlier root steps, body occurrences in
iteration order, the For aggregate execution, and later root steps. A
successful loop aggregate has JSON null as its output.

A body failure records the failed occurrence and then a failed aggregate with
the original diagnostic. Remaining body steps, iterations, and later root
steps do not execute. Graceful Stop finishes the active innermost iteration
through its successful commit point, unwinds to the selected loop, and can
allow parent/root steps to continue. Iteration failure takes precedence over
Stop. It is not a hard cancel.

Global Workflow Stop is a separate per-run runtime request and adds no Template
fields. It interrupts Wait, waits for other in-flight actions or startup/setup
operations to finish or time out, and prevents subsequent ordinary steps or
iterations. It unwinds to the root, retaining committed rows and messages while
discarding unfinished scopes' staged rows. Interrupted Wait and loop aggregates
use Cancelled; steps never started emit no execution record. An effective stop
with successful cleanup produces a Stopped run whose success predicate is false.
Real execution, CSV, data integrity, or cleanup failures still take precedence;
a late request after natural completion does not turn success into Stopped.

## CSV streaming and export contract

Desktop may stream CSV during Simulation or Live execution. Before the run,
the caller chooses one Page and a new destination CSV, or All Pages and a
destination folder. These choices are locked during the run and Live
confirmation. All Pages creates a unique timestamped directory containing one
CSV per Page.

Headers are written and flushed before execution. Each committed row is
appended and flushed only to its Page file on the run thread. Other Pages may
still accumulate in memory in the selected streaming mode. Destination
creation errors prevent execution. A write or final-flush error fails the run,
stops further ordinary Steps and triggers safety cleanup. Committed files are preserved after
failure or graceful Stop, and writers close on every completion path.
Streaming XLSX is not supported, and flush does not guarantee power-loss
durability.

Manual CSV writes committed chronological StoredRun rows directly with the
Page's declared columns, while Core batch helpers and XLSX serialization may
use PageDataset row references. CSV excludes For/While iteration metadata.
Every committed row must match its owning Page's declared Output names, order,
and count. In an If, only the selected branch contributes values; declared
Outputs from unselected branches have empty cells without executing those Steps. Page export also validates row occurrence metadata against the Page's
innermost owning loop. Root Page rows must carry no loop occurrence metadata.
CSV cell conversion is unchanged: strings retain their contents, null becomes
empty, and other JSON values use compact JSON text.

Run Page export can produce CSV or a one-worksheet XLSX. All Run Pages can
produce multiple CSV files or one workbook with one worksheet per Page.
Desktop manual export defaults to XLSX on each application start. Users can
switch between CSV and XLSX for the current session; the choice is not persisted.
CSV streaming is unchanged.

XLSX uses rust_xlsxwriter and writes JSON strings as Text (including numeric-looking
strings), booleans as Boolean, null as Blank, and arrays/objects as compact JSON
Text. Numbers become Excel Number cells only when all of these checks pass:

- Zero is allowed. Non-zero absolute values must be within Excel's documented
  ordinary Number range, inclusive: 2.2251E-308 through 9.99999999999999E+307.
  This excludes the larger range available via formulas. See
  [Excel specifications and limits](https://support.microsoft.com/en-us/excel/excel-specifications-and-limits).
- The JSON Number's decimal representation has at most 15 significant digits,
  excluding leading zeros and trailing zeros that do not change its value.
- Conversion to finite, normal-or-zero f64 preserves the decimal value when
  compared with f64's shortest decimal representation, accounting for decimal
  points, signs, and scientific notation. Excel does not support subnormal values.
- JSON integers are exactly representable by the converted f64; a decimal round
  trip alone is insufficient for large integers with trailing zeros.

Other numbers remain Text using the JSON Number's original stored representation;
export never rounds them to fit Excel. This refers to the ResultRow JSON Value,
not a pre-parsing JSON token: the existing serde_json configuration stores
fractional numbers as f64, so precision or notation lost before export cannot be
recovered. ResultRows and CSV serialization are not modified. Exports do not add
formulas, styling, or charts. All-Page export does not
overwrite existing CSV files. Manual export is available only after the run is
no longer active and consumes committed StoredRun rows. A failed or incomplete
run remains visibly failed or incomplete, but its already committed ResultRows
remain eligible for manual export as partial results. Rows still staged by a
failed or stopped owning scope are not exported. Graceful Stop does not by
itself mark a run as failed or cancelled. Already committed streaming CSV data
is preserved after workflow failure or graceful Stop.

## Serial Background RX and TX (Template)

A Serial Tool Instance uses `tool: "serial"` and a Setup object with `baud` (a positive integer); optional fields `data_bits`, `parity`, `stop_bits`, `flow_control` and `timeout_ms` follow the Serial Worker CLI. Serial Background requires `limit_count: null` and forbids `timer_interval_ms`, Scopes measurements and Scopes intervals. Existing Worker ON/OFF and Capture ON/OFF actions control the run-bound RX stream and recorded Datasets; the Template does not store the COM Port, runtime RX bytes or Buffer data/status.

Background Simulation starts Serial Tool's `periodic-rx-v1` profile with `--streaming` to produce RX without TX; Foreground Simulation retains `loopback-v1` without streaming. Live requires a separately saved and confirmed COM Port or TCP endpoint. Each Serial `rx` event contains `rx_hex`, `rx_bytes` and `timestamp_utc`; one RX Event becomes one Output Data row, not one row per Byte or protocol packet. Hex and UTF-8 Text are views over unchanged raw Bytes. Manual Serial CSV/XLSX use the selected display, while BIN contains only concatenated raw Bytes. Serial is not a numeric Chart source. Foreground Serial actions are separately supported by ordinary non-streaming Workers.

### Serial BG Send / Send File

With FG/BG Interaction enabled and the Serial Worker ON, BG Command supports
`serial-send` and `serial-send-file` on the same streaming Worker and transport
session. No Serial-specific enable flag or Meters `command_trigger` is used.
The existing dispatcher remains the only event consumer and shares the
WorkerSession Job Tracker; RX capture, monitoring and Latest/Next remain RX-only.

```json
{"type":"bg-interaction","id":"tx","background_id":"serial-bg",
 "operation":{"kind":"command","command":"serial-send","wait_for_completion":true,
   "arguments":{"tx_format":"text","tx_value":"START"}},"timeout_ms":2000}
```

`arguments` and optional `bindings` belong inside `operation`. Send uses the FG
Send argument and Binding contract, including dynamic `tx_value` truncation for
Hex Byte. Send File uses `arguments: {"path": "<absolute worker-local path>"}`;
file paths cannot be bound. The same file preflight runs before any Worker starts,
including commands nested in IF/FOR/WHILE. Meters `software-trigger` retains its
existing shape and rejects Serial arguments/bindings; Get operations reject them.

HTTP 202 with `kind: "async_job"` means Accepted only. Correlation validates
`run_id`, native `command`, client `job_id` and `worker_job_id`, including a
terminal arriving before ACK. A successful terminal proves Completed; only the
matching original JSONL `job_finished` proves Result Ready. A `last_job` status
snapshot may confirm completion but never supplies or fabricates the native
result. Get Command Result fails at its own deadline if the event is missing.
It returns the entire event (for example `/result/tx_bytes` or
`/result/bytes_written`); FG still returns its existing `result` object.
Job failure fails the Run. Uncertain admission fails without retransmission.
Settled Job identities are retired after ACK correlation and result interests;
the most recent terminal remains available to check duplicate evidence.

Serial TX arms process-local resource isolation before possible dispatch, even
if ACK is lost or malformed. If Worker OFF cannot be confirmed, the same COM
(case-insensitive) or normalized TCP host/port (including IPv6) cannot be reused
by FG or BG in that application process, independent of executable or streaming
arguments. Confirmed OFF releases isolation. Pure RX-only lifecycles do not arm
this TX guard. There is no recovery UI or persistent isolation across restarts;
operators must verify the external tool has safely stopped before restarting.
TX completion does not establish DUT RX response or command execution. No Query,
automatic TX/RX pairing, packet reassembly, command queue or Advanced Mode is introduced. The optional FG/BG Data Buffer stores complete RX events, not a raw-byte FIFO.

## Serial Foreground Tool Actions (Template)

Serial Foreground uses the existing `tool-action` type and its `arguments` and optional `bindings`; the `tool` remains `serial` on the Tool Instance. It does not adopt Streaming or share an Instance with Background RX. Four actions are supported:

- `send`: `arguments.tx_format` is `text` or `hex-byte`; `tx_value` is either a fixed argument or a binding. Text accepts a string and sends its UTF-8 bytes. Hex Byte accepts a non-negative exact integer, sending one low byte (`4660` sends `34`). Fixed fractional inputs fail validation. Dynamically bound numeric inputs are truncated toward zero before dispatch, while negative results, invalid types and out-of-range values fail the consuming Step without TX. Unsupported modes remain invalid. The User Interface stores logical values, not the native `tx_hex`.
- `send-file`: `arguments.path` is an absolute path on the Worker host. The Template retains it even if unavailable; missing, unreadable, empty or non-local paths are reported on load and block Run before any Worker is started. It is never inlined or copied into the Template.
- `receive`: never transmits. Optional `arguments.receive_mode` selects
  `single` (default for old Templates), `delimiter`, `fixed`, or `idle`.
  `single` performs one read; `delimiter` waits for a nonempty multi-byte
  ending marker; `fixed` accumulates exactly `expected_bytes`; `idle`
  completes after a quiet gap following initial RX.
- `query`: TX follows `send` rules, then RX uses optional `receive_mode`
  of `delimiter` (default for old Templates), `fixed`, or `idle`. The
  `single` mode is invalid for Query. Query retains native `tx_hex` and
  `tx_bytes`, and returns `delimiter_hex` only in delimiter mode.
- Delimiter mode requires `delimiter_format` (`text` or `hex`) and
  `delimiter_value`. Text supports backslash-r, backslash-n, and escaped
  backslash; Hex accepts hexadecimal digit pairs with ASCII whitespace.
  The delimiter must fit within `max_bytes` and is included in the RX
  results. `max_bytes` defaults to 1024, range `1..=1048576`, and applies
  to single, delimiter and idle modes.
- Fixed Length requires `expected_bytes`, a positive integer in
  `1..=1048576`, without a separate Max RX Bytes setting. Idle Gap
  requires `idle_gap_ms`, a positive integer at most `4294967295`;
  the first byte uses transport Read Timeout, and subsequent arrival gaps
  are measured independently. Both new numeric fields start blank in
  the Desktop editor and must be explicitly filled before Validate/Run.
  Unused mode-specific settings may remain saved when switching modes
  but are not forwarded to the Worker or validated as active settings.
- Both actions return native `rx_hex` (String) and `rx_bytes` (Number)
  for normal completion. Optional Boolean `enable_rx_text`, default false,
  additionally exposes `rx_text` (String or null) on completed reads or
  `partial_rx_text` on converted Read Timeout. Decoding uses strict UTF-8;
  invalid UTF-8 yields null without changing receive success or losing
  original Hex/Bytes. No parser, trim, byte-array conversion or implicit
  encoding fallback is introduced.

For `receive` and `query`, optional Boolean `arguments.fail_on_read_timeout`
defaults to `false` even for Templates that omit the field; no legacy/migration
path is used. This flag belongs to Orchestrator and is not forwarded to the
Serial Worker. Only a confirmed native ordinary Worker Read Timeout
(`job_finished` state `failed`, execution error code `serial_error` or
`tcp_error`, with `error.details.reason = "read_timeout"`) can be converted
into a succeeded Workflow Step when `fail_on_read_timeout` is false.
A successful read keeps its native result fields and adds
`outcome: "completed"` and `timed_out: false`; a converted timeout adds
`outcome: "timeout"`, `timed_out: true`, `partial_rx_hex` (hex String),
and `partial_rx_bytes` (Number, including zero). Complete `rx_hex` /
`rx_bytes` are not emitted for timeout, and partial fields are not emitted
for normal completion. Ordinary Worker Receive/Query timeouts and ReadLimitExceeded consume only
the already reported partial RX from the Serial Tool session's internal
buffer, retaining unreported trailing data and without flushing OS/device
RX. Delayed bytes from an earlier operation may reach a later Receive/Query;
operators must verify subsequent RX validity. A successful Idle Gap is
`completed`, not `timeout`. ReadLimitExceeded (including an idle-mode
read cap), transport failures, unconfirmed Job terminals, cancellation, and
generic action deadline expiry still fail; there is no automatic retry or
TX/RX matching.

Fixed values, Variables and Step Output bindings use the existing DataContext resolution and validation scope. Binding is supported only for the TX value, using key `tx_value`. The Orchestrator does not expose Serial Tool's native `run-sequence` as a Workflow Action. Background Query/Receive, raw-byte FIFO or packet reassembly, and multi-byte raw Hex TX in a single Send/Query action are excluded.


## Serial UART / TCP Client Transport (Template)

A `serial` Tool Instance requires an explicit `setup.transport`: `serial` (UART) or `tcp`. New Desktop instances default to UART and save that choice explicitly. Optional TCP settings `connect_timeout_ms` (default 3000) and `io_timeout_ms` (default 1000) are retained even while UART is selected. Both must be positive. Switching Transport does not erase either set of communication settings.

The COM Port or TCP device endpoint is an instance-scoped local Live Resource, never Template data. TCP resources use `host:port` (or `[IPv6]:port`) with device port 1..65535. The same TCP endpoint may not be assigned to two referenced Serial instances in one Workflow. TCP Live uses `--transport tcp --host ... --tcp-port ...` and its TCP-only timeouts, without UART startup options; TCP Simulation uses the existing Foreground `loopback-v1` or Background `periodic-rx-v1` profile without device Host or Port. Existing Foreground Actions and Background RX semantics do not change.
