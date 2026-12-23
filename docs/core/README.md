# Orchestrator Tool Core

The root workspace package `orchestrator-tool-core` exposes the Rust library `orchestrator_tool` at `crates/orchestrator-tool-core/src/lib.rs`. Both the diagnostic CLI and the Desktop backend/build script depend directly on Core. Core owns portable Template validation, Workflow execution, run coordination, tool adapters and result handling. Clap, Tauri, React, TypeScript and instrument drivers remain outside Core.

## Purpose and ownership

The current Core crate is under `crates/orchestrator-tool-core/src/`:

| Module | Responsibility |
| --- | --- |
| `template.rs`, `workflow.rs`, `executor.rs` | **Definitions and execution:** Template structure, validation, expressions and ordered execution |
| `run_preparation.rs`, `run.rs`, `run_failure.rs` | **Run lifecycle:** Resolve run requirements, launch Workers and coordinate completion and failure |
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

## Runtime and communication boundaries

- **External tools:** Each external tool is an independently installed executable; its native model, protocol, I/O, VISA/SCPI and instrument-specific safety policies remain its own responsibility. Core resolves only configured paths, probes `manifest --json`, validates Manifest schema 2 and Common Worker HTTP/JSONL schema 3 compatibility, then uses the corresponding adapter. Required runtime feature adoption is checked from validated Ready/status evidence, not inferred from package version.
- **Job completion and shutdown:** Common HTTP/JSONL transport and client Job correlation are separate from domain command/result checks. An accepted asynchronous Job is not completed: correlate terminal evidence with the submitted job and validate the result. Meters uses the run-bound protocol without Common async Jobs. Stop acknowledgement is not proof of shutdown; apply the tool's required Summary, EOF, actual process exit and quality checks. See [Common Worker v3 integration](../contracts/common-worker-v3-integration.md) and [External Tool Boundary](../architecture/external-tool-boundary.md).

Run lifecycle:

1. Validate the Template and prepare only the referenced executable, setup and resource requirements for the selected mode. Check manifests and compatibility before launching required Workers.
2. Start Foreground Workers before execution and validate Ready information. Background Workers instead start at explicit Worker ON Steps. Apply applicable setup/identity/safety checks, then execute ordered Steps and emit progress and committed-row events.
3. On completion, Stop or failure, perform applicable background, device-level safety requests and Worker shutdown; also clean up Workers already started if a later launch fails.
4. Return the run outcome after applicable cleanup. The retaining Core path can return `Ok(WorkflowRunResult)` containing a failed StepExecution; `Ok` alone does not mean the Workflow succeeded. Inspect `step_executions()` and each `StepOutcome`. Lifecycle or execution errors can instead return `Err`. Desktop uses the streaming Core path: its summary distinguishes success, failure and stopped execution, and the current StoredRun retains committed data even when a run fails or stops.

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

- **Data and results:** DataContext resolves scoped inputs and outputs. A row becomes visible/exportable only after its owning scope commits it; staged rows of failed or stopped scopes are discarded. The background store separately owns Captures and data-quality state. CSV streaming and manual CSV/XLSX export use committed data rather than re-running Steps; background export uses its recorded datasets. Terminal failed/incomplete runs may still have exportable committed partial data. Desktop's Last Run is an in-memory current snapshot, not permanent run history, and active runs cannot be manually exported.
- **Failure handling and cleanup:** Graceful Stop follows Workflow stop boundaries, not arbitrary pause or hard cancellation. Fatal run/data errors prevent further ordinary Steps and trigger applicable cleanup; in-flight actions follow their existing bounded contracts. Attempt cleanup even after a main-operation failure: all started Powers instances receive bounded Safe-Off before Worker shutdown; Wavegen and Electronic Load follow their distinct output/input ownership and cleanup rules. A cleanup failure can fail an otherwise successful run, while retaining original failure and already committed data. Worker exit alone does not prove data completeness or safe hardware state. Verify equipment safety before resuming after an unresolved failure.

## Simulation and Live

- **Simulation:** Uses the external tool's own simulator and the supported instance model/profile; it needs no Live Resource, does not touch physical hardware and does not rewrite local resource bindings.
- **Live:** Uses explicitly configured resources, preflight checks and operator confirmation, plus applicable output authorization and target identity guards. Capability data or Worker Ready alone is not Live identity or safety evidence.

## Template and Workflow

- **Execution:** A Template describes Tool Instances (identity, setup and Simulation model where supported) and an ordered Workflow of Steps. Multiple instances of a Tool Type may share the configured EXE but have independent setup and runtime sessions. Validation checks the structure, references, Binding and control-flow rules before execution. Expressions, If, For, While, data-processing Steps and Output Pages work with scoped variables and results; the executor follows sequential control flow.
- **Excluded settings:** The Template is portable: EXE paths, Live Resources, Live backend selection, execution mode, authorization and runtime results are not Template data. Optional chart definitions can be saved with the Template; actual data cannot. See [Template Format](../contracts/template-schema.md) and its [schemas](../contracts/schemas/).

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
