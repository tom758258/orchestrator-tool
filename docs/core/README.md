# Orchestrator Tool Core

The root workspace package `orchestrator-tool-core` exposes the Rust library `orchestrator_tool` at `crates/orchestrator-tool-core/src/lib.rs`. Both the diagnostic CLI and the Desktop backend/build script depend directly on Core. Core owns portable Template validation, Workflow execution, run coordination, tool adapters and result handling. Clap, Tauri, React, TypeScript and instrument drivers remain outside Core.

## Purpose and ownership

Core owns shared orchestration rules and data, not the UI or a particular instrument protocol.

## Package contents

The current Core crate is under `crates/orchestrator-tool-core/src/`:

| Module | Responsibility |
| --- | --- |
| `template.rs`, `workflow.rs`, `executor.rs` | **Definitions and execution:** Template structure, validation, expressions and ordered execution |
| `live_run.rs`, `stream_csv.rs`, `run_preparation.rs`, `run.rs`, `run_failure.rs` | **Run lifecycle:** Resolve run requirements, launch Workers and coordinate completion and failure |
| `tool.rs`, `tool_instance.rs`, `config.rs`, `discovery.rs`, `inspection.rs` | **Tool identity and configuration:** Registered types, logical instances, local settings and executable status |
| `manifest.rs`, `manifest_probe.rs` | **Compatibility:** Manifest decoding, probing and protocol compatibility |
| `worker.rs`, `worker_http.rs`, `common_job.rs`, `common_v3.rs`, `process.rs` | **Worker and process:** Common protocol, job tracking, HTTP/JSONL transport and bounded process lifecycle |
| `adapters/`, `meters_setup.rs`, `powers_setup.rs`, `scopes_setup.rs`, `serial_setup.rs`, `wavegen_setup.rs`, `electronicload_setup.rs` | **Tool-specific integration:** Orchestrator-side setup, validation, command/result adaptation |
| `live_preflight.rs`, `live_resources.rs`, `simulation_model.rs` | **Execution context:** Live preparation, resource constraints and Simulation model selection |
| `background.rs`, `interaction.rs`, `background_export.rs` | **Background:** Streaming, capture, Interaction and export |
| `data_context.rs`, `data_processing.rs`, `workflow_csv.rs`, `workflow_export.rs`, `output_time.rs` | **Data and results:** Variables, String/Byte/Array processing, committed output and serialization |
| `example/`, `status.rs`, `error_queue.rs` | **Example and diagnostics:** Example package/document handling, diagnostic state and error queue data |

These module groupings are not additional packages. Consult the [architecture overview](../architecture/overview.md) and [Template Format](../contracts/template-schema.md) for details.

Desktop and CLI are parallel adapters over Core. Core does not parse CLI arguments, render React, or manage Tauri windows. See the [External Tool Boundary](../architecture/external-tool-boundary.md).

## Public API and entry points

Selected public Rust entry points (abbreviated, not complete signatures). Use the source for types and ownership rather than treating these as a stable external wire API.

| API | Purpose, inputs and result |
| --- | --- |
| `template::Template` | Parse/validate JSON or construct from typed definitions; save/load files and inspect referenced instances/workflow. Returns Template or TemplateError. |
| `run_preparation::prepare_worker_launch_specs` | Template, mode, application directory and Config → map of launch specs by instance; resolve referenced executable/setup/resources and reject unsupported requirements. |
| `run_preparation::validate_confirmed_live_resources` | Check current configuration against explicitly confirmed Live resources/backends before preparing a Live run. |
| `run::run_workflow` | Template, ExecutionMode, instance launch specs and startup/action/shutdown durations → retaining WorkflowRunResult or WorkflowRunError. Owns Worker lifecycle. |
| `run::run_workflow_with_events` | Retaining path plus callback for WorkflowRunEvent; use for observers that need full result too. |
| `run::run_workflow_with_loop_stop` | Adds per-StepId loop-stop predicate to events and retaining run; not global process cancellation. |
| `run::run_simulated_workflow` | Retaining run with ExecutionMode::Simulate; caller supplies launch specs, not hardware. |
| `live_run::live_targets`, `live_run::prepare_confirmed_live`, `live_run::authorize_live` | Shared targets, warnings, recheck, preflight and scoped authorization. |
| `run::run_prepared` | Shared CLI and Desktop timeouts, events, stop, CSV streaming and completion checks. |
| `run::run_workflow_streaming_controlled` | Adds scopes output folder, RunOptions, event callback and loop-stop predicate; caller retains committed data and receives lightweight WorkflowRunSummary or error. |
| `run::RunOptions` | Run-scoped background store, RunFailure, optional background CSV and WorkflowStop. Create separate state per run. |
| `run::WorkflowStop` | Shared cooperative stop signal, request() and is_requested(); create fresh for each run. |
| `executor::execute_workflow` | Execute ordered steps against Template, supplied Worker sessions, mode and action timeout; unlike run_workflow this is not the Worker startup/shutdown controller. |
| `run::WorkflowRunError` | Lifecycle/Worker startup, shutdown or exit, workflow execution, setup, safety, background or multiple failures. |
| `workflow::{WorkflowRunResult, WorkflowRunSummary, WorkflowRunEvent}` | Retained step/row results, lightweight completion state, and progress/committed-row/message/cleanup events. |

## Tool registry and adapters

The registry identifies six known tool types by stable Tool ID. ToolInstanceId instead identifies one logical instance in a Template. An EXE is configured per Tool ID; setup, role, optional Simulation model and Live Resource bind to individual instances. A registry entry is identity, not permission to execute arbitrary commands. Adapter validation selects the supported actions, model/capability scope and execution context; no generic pass-through to instrument commands is exposed.

| Tool ID | Adapter / setup | Responsibility |
| --- | --- | --- |
| `meters` | `adapters/meters.rs`, `meters_setup.rs` | DMM setup, single measure, supported background triggers and sample validation |
| `powers` | `adapters/powers.rs`, `powers_setup.rs` | Power control/measure, protection and Safe-Off |
| `scopes` | `adapters/scopes.rs`, `scopes_setup.rs` | Scope control, acquisition/readback, numeric streaming |
| `serial` | `adapters/serial.rs`, `serial_setup.rs` | Ordinary serial operations and RX streaming/TX Interaction |
| `wavegen` | `adapters/wavegen.rs`, `wavegen_setup.rs` | Signal configuration, output and readback with model/capability checks |
| `electronicload` | `adapters/electronicload.rs`, `electronicload_setup.rs` | Load settings, input, measure/readback and cleanup |

## Configuration and discovery

- `Config` separates configured executable paths, instance Live Resource, backend and identity information from portable Template data. A relative executable path in a loaded configuration file is resolved against that file's directory.
- Discovery/inspection distinguishes `not-configured`, `available`, `missing` and `not-file`. There is no automatic search fallback; existence is not launch success.
- Manifest probing is a separate executable operation; invalid JSON, wrong tool identity or unsupported schema are not resource discovery success. The Common contract is v3-only; do not infer compatibility from an installed package version.
- Runtime feature adoption comes from Ready and consistent Status, not static Manifest advertisement. Adapter capabilities and exact model/resource information constrain which actions are valid.

## Worker lifecycle

- **External tools:** Each external tool is an independently installed executable; its native model, protocol, I/O, VISA/SCPI and instrument-specific safety policies remain its own responsibility. Core resolves only configured paths, probes `manifest --json`, validates Manifest schema 2 and Common Worker HTTP/JSONL schema 3 compatibility, then uses the corresponding adapter. Required runtime feature adoption is checked from validated Ready/status evidence, not inferred from package version.
- **Job completion and shutdown:** Common HTTP/JSONL transport and client Job correlation are separate from domain command/result checks. An accepted asynchronous Job is not completed: correlate terminal evidence with the submitted job and validate the result. Meters uses the run-bound protocol without Common async Jobs. Stop acknowledgement is not proof of shutdown; apply the tool's required Summary, EOF, actual process exit and quality checks. See [Common Worker v3 integration](../contracts/common-worker-v3-integration.md) and [External Tool Boundary](../architecture/external-tool-boundary.md).

## Workflow execution

Run lifecycle:

1. Validate the Template and prepare only the referenced executable, setup and resource requirements for the selected mode. Check manifests and compatibility before launching required Workers.
2. Start Foreground Workers before execution and validate Ready information. Background Workers instead start at explicit Worker ON Steps. Apply applicable setup/identity/safety checks, then execute ordered Steps and emit progress and committed-row events.
3. On completion, Stop or failure, perform applicable background, device-level safety requests and Worker shutdown; also clean up Workers already started if a later launch fails.
4. Return the run outcome after applicable cleanup. The retaining Core path can return `Ok(WorkflowRunResult)` containing a failed StepExecution; `Ok` alone does not mean the Workflow succeeded. Inspect `step_executions()` and each `StepOutcome`. Lifecycle or execution errors can instead return `Err`. Desktop uses the streaming Core path: its summary distinguishes success, failure and stopped execution, and the current StoredRun retains committed data even when a run fails or stops.

## Foreground and Background

Foreground and Background support:

| Tool | Foreground | Background |
| --- | --- | --- |
| Meters | Single measurement | Supported trigger modes, capture and applicable Interaction |
| Powers | Output/control, measurement and applicable protection setup | Not supported |
| Scopes | Supported control, measurement and acquisition actions with readback | Supported measurement streaming and capture |
| Serial | Ordinary Send, Send File, Receive and Query | RX streaming, capture and supported Send/Send File Interaction |
| Wavegen | Signal generation, configuration, readback and output actions | Not supported |
| Electronic Load | Load settings, input state/control, measurement and readback | Not supported |

A Background binding cannot share its instance with Foreground actions. Worker and Capture lifecycles are independent: Capture OFF does not stop the source. The run-scoped Background manager owns the dispatcher and bounded event queue, while optional Data Buffer/Interaction behavior varies by source and mode. Do not infer identical actions, streaming formats or Live model support from registry membership. See [Template Format](../contracts/template-schema.md), [Scopes](../contracts/scopes-integration.md), [Wavegen](../contracts/wavegen-integration.md) and [Electronic Load](../contracts/electronicload-integration.md).

### Interaction and Data Buffer

| Operation | Boundary |
| --- | --- |
| Get Latest | Latest complete native event; absence or invalid event fails. No fallback. |
| Wait Next | Atomically subscribes for first subsequent event. Source Ended rejects Next but retains Latest until Worker OFF. |
| BG Command / Get Command Result | Meters Software Simple command trigger correlates ACK and matching sample; Serial Send/Send File requires native correlated job completion/result. Other supported Meters modes and Scopes support data retrieval, not BG commands. |
| Data Buffer | Requires Interaction enabled; FIFO/Ring, Fail Run/Continue; per Background at most 1024 events and 16 MiB, both enforced. Peek/Pop retrieves count/all. Oversize entries rejected, not truncated. |

Worker ON/OFF resets its runtime lifetime; Capture ON/OFF controls recorded datasets independently. A new Worker lifecycle invalidates previous Latest and command references. Admission reserves active status capacity before dispatch (1–65,536, default 4096); Busy, occupied result slot or capacity exhaustion rejects before I/O, not a queue. Ambiguous admission fails the run and quarantines that runtime without retry; late evidence cannot undo failure. Get Command Result needs Completed and Result Ready; it consumes the retained native result. Normal end waits for finite commands within a shared action timeout; on Stop/failure skip ordinary waits and perform applicable cleanup. See the [FG/BG contract](../contracts/template-schema.md#fgbg-interaction-internal-version-030) for exact settings and scope rules.

## Data processing and results

- **Data and results:** DataContext resolves scoped inputs and outputs. A row becomes visible/exportable only after its owning scope commits it; staged rows of failed or stopped scopes are discarded. The background store separately owns Captures and data-quality state. CSV streaming and manual CSV/XLSX export use committed data rather than re-running Steps; background export uses its recorded datasets. Terminal failed/incomplete runs may still have exportable committed partial data. Desktop's Last Run is an in-memory current snapshot, not permanent run history, and active runs cannot be manually exported.
## Stop, failure and cleanup

- **Failure handling and cleanup:** Graceful Stop follows Workflow stop boundaries, not arbitrary pause or hard cancellation. Fatal run/data errors prevent further ordinary Steps and trigger applicable cleanup; in-flight actions follow their existing bounded contracts. Attempt cleanup even after a main-operation failure: all started Powers instances receive bounded Safe-Off before Worker shutdown; Wavegen and Electronic Load follow their distinct output/input ownership and cleanup rules. A cleanup failure can fail an otherwise successful run, while retaining original failure and already committed data. Worker exit alone does not prove data completeness or safe hardware state. Verify equipment safety before resuming after an unresolved failure.

| Run situation | Outcome and cleanup |
| --- | --- |
| Normal completion | Finish pending applicable commands/captures, perform device-specific cleanup and close started Workers; return result after cleanup. |
| Loop Stop | Cooperative stop applies to selected active loop, after iteration boundary; already committed rows remain. |
| Global Stop | Requests cooperative Workflow stop; no promise of immediate interrupt of an in-flight action. |
| Startup failure | Previously started Workers are cleaned up; failed startup is not normal completion. |
| Failed Step / background error | Stop ordinary execution as applicable, preserve committed rows and original failure; sticky RunFailure records first fatal cause. |
| Safe-Off / shutdown failure | Cleanup error can turn otherwise successful operation into failed Run; preserve primary and cleanup details where applicable (SafetyCleanup prior_failure, Multiple, Background). |
| Job accepted only | Require terminal evidence and validated result; unknown disposition must not be reported as success or retried blindly. |

Inspect `WorkflowRunSummary::succeeded()`, `stopped()` and `failure()` in streaming callers; the retaining API needs individual StepOutcome inspection. Result-row and message events are not a guarantee of final success.

## Simulation and Live

- **Simulation:** Uses the external tool's own simulator and the supported instance model/profile; it needs no Live Resource, does not touch physical hardware and does not rewrite local resource bindings.
- **Live:** Uses explicitly configured resources, preflight checks and operator confirmation, plus applicable output authorization and target identity guards. Capability data or Worker Ready alone is not Live identity or safety evidence.

Simulation model identifiers are scoped to the tool; missing selection uses the first registered default, unknown explicit model fails. The current catalog exposes two Meters, four Powers, seven Scopes and three Wavegen choices, one Electronic Load model and no Serial model selector. This is a model catalog, not a Live capability promise.

## Template and Workflow

- **Execution:** A Template describes Tool Instances (identity, setup and Simulation model where supported) and an ordered Workflow of Steps. Multiple instances of a Tool Type may share the configured EXE but have independent setup and runtime sessions. Validation checks the structure, references, Binding and control-flow rules before execution. Expressions, If, For, While, data-processing Steps and Output Pages work with scoped variables and results; the executor follows sequential control flow.
- **Excluded settings:** The Template is portable: EXE paths, Live Resources, Live backend selection, execution mode, authorization and runtime results are not Template data. Optional chart definitions can be saved with the Template; actual data cannot. See [Template Format](../contracts/template-schema.md) and its [schemas](../contracts/schemas/).

### Expressions and control flow

| Construct | Execution boundary |
| --- | --- |
| Tool Instance / Step ID | Logical identity and reference validation, not paths or resource addresses. |
| Binding / Expression | Resolve literals, scoped variables and available preceding Step outputs; type/range admission remains with the action and validation. |
| Variable / Set Variable | Declaration and scoped reads/writes; loop iteration context controls visibility. |
| If / For / While | Ordered branch/iteration evaluation; loop Stop is scoped, Global Stop is cooperative across Workflow. |
| Output Page / Process | String, Byte and Array operations produce scoped outputs; rows from unsuccessful scopes are not committed. |

Validation rejects unresolved or invalid structures and references before execution; runtime values can still fail admission/evaluation. See [Template Format](../contracts/template-schema.md) for exact operand and Step variants.

## Example package

Core owns Normal/Strict validation, manifest/document/resource references, safe directory/archive staging, extract-template and offline HTML export. Example library and editors are adapter concerns; neither validation nor packaging executes a Template. Runtime resource resolution must preserve dependencies (including Serial Send File) for the actual execution lifetime, not merely a successful preview.

- [Example package](../contracts/example-package.md)
- [Example document](../contracts/example-document.md)
- [Example components](../contracts/example-components.md)
- [Example resources](../contracts/example-resources.md)

## Development and validation

From the repository root, the crate is part of the root Cargo workspace:

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
```

- **Focused tests:** Use `cargo build --locked -p orchestrator-tool-core`, `cargo test --locked -p orchestrator-tool-core` or append a test-name filter. Unit tests live with Core source; integration tests are under `crates/orchestrator-tool-core/tests/` and shared inputs in `tests/fixtures/`. Tests requiring the CLI executable, including the custom Worker harness, belong to the [CLI package](../cli/README.md).
- **Hardware-free tests:** Default automated tests need no physical hardware; fake Worker evidence, real Tool Simulation and Live hardware checks are distinct.
- **Scope and evidence:** Run focused checks first, then the applicable baseline in [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md). This README explains ownership; formal formats and lifecycle remain in [contracts](../contracts/). See the [Contributing Guide](../CONTRIBUTING.md) and [Desktop README](../desktop/README.md).

## Documentation

- [CLI README](../cli/README.md)
- [Desktop README](../desktop/README.md)
- [Template contract](../contracts/template-schema.md)
- [Common Worker v3 integration](../contracts/common-worker-v3-integration.md)
- [Testing Guidelines](../testing-guidelines.md)
