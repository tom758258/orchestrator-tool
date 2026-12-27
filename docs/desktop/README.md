# Orchestrator Tool Desktop

The Windows-first Desktop uses Tauri 2, React, TypeScript and Vite for Tool Instance setup, Template and Workflow editing, Simulation/Live execution, progress, results, Examples and export. Tauri exposes native commands over the shared Core directly, not a separate diagnostic CLI. This README documents setup, implementation boundaries, and maintainer-facing behavior. For everyday operations, use the [Desktop User Guide](USER_GUIDE.md).

## Quick Navigation

- [Purpose and architecture](#purpose-and-architecture)
- [Environment and installation](#environment-and-installation)
- [Development and build](#development-and-build)
- [Localization and Help](#localization-and-help)
- [Package and entry points](#package-and-entry-points)
- [Frontend module ownership](#frontend-module-ownership)
- [Tauri backend integration](#tauri-backend-integration)
- [Application layout and workflow editing](#application-layout-and-workflow-editing)
- [Tool setup and resources](#tool-setup-and-resources)
- [Run, Stop and cleanup](#run-stop-and-cleanup)
- [Foreground and Background](#foreground-and-background)
- [Runtime results and exports](#runtime-results-and-exports)
- [Example library](#example-library)
- [Tauri command reference](#tauri-command-reference)
- [Events and data transfer](#events-and-data-transfer)
- [Settings and persistence](#settings-and-persistence)
- [Validation](#validation)
- [Troubleshooting](#troubleshooting)
- [Documentation map](#documentation-map)

## Purpose and architecture

| Layer | Responsibility |
| --- | --- |
| React / TypeScript | Draft, Sequence editor, Tool Setup, Runtime interaction and result presentation. |
| Tauri | Native commands, local files/config, active operation lock, IPC conversions and stored results. |
| Core | Template validation, tool registry/adapters, execution, scheduling, Worker communication and cleanup. |
| External Tools | Device/protocol-specific behavior and actual hardware I/O. |

Desktop and CLI call Core’s `run_prepared` directly. Desktop takes a shared lock for device access and retains its own active operation guard. Use Core rather than adding another Workflow engine to the front end. Tauri state and serialized DTOs form an internal app boundary, not a public HTTP API.

## Environment and installation

- **Prerequisites:** Install Rust 1.94 or newer (required by the locked Desktop dependencies, currently Tauri 2.13), Node.js, npm, and the platform prerequisites for Tauri 2. CI uses Node.js 24, and the Rust crates use edition 2024. Exact versions come from the lockfiles; CI versions are not minimum support promises. On Windows, Desktop uses the system Microsoft Edge WebView2 Runtime.
- **Startup check (Windows):** Orchestrator Tool checks for a usable runtime before creating a Tauri window.
- **Missing runtime (Windows):** If unavailable, a native Windows warning offers Yes to open the [official Microsoft WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/) or No to close Orchestrator Tool. Neither choice creates an application WebView.
- **Installation (Windows):** Orchestrator Tool does not bundle, download, or automatically install WebView2. Install the runtime, then restart Orchestrator Tool.
- **Other startup errors (Windows):** If the check passes but Desktop initialization still fails, a native startup-error dialog shows the Tauri error details.

## Development and build

From `apps/desktop`:

| Task | Command |
| --- | --- |
| Install locked frontend dependencies | `npm ci` |
| Start source-mode Desktop | `npm run tauri -- dev` |
| Frontend checks | `npm test`, `npm run typecheck`, `npm run build` |
| Build without an installer | `npm run tauri -- build --no-bundle -- --locked` |

Install locked dependencies on first setup and after lockfile changes. Tauri starts Vite automatically with the native backend; frontend-only `npm run dev` has no native commands, local Worker execution or full Workflow operation. Frontend Build produces only `apps/desktop/dist/` assets; Tauri Build produces the standalone Windows Desktop EXE under `apps/desktop/src-tauri/target/release/`. For the complete two-EXE distribution with licenses, use `.\scripts\build-all.ps1` in Windows PowerShell from the repository root (see the [Project README](../../README.md)), separate from formal release acceptance.

The Tauri crate at `apps/desktop/src-tauri` is outside the root workspace and has its own Cargo manifest and `Cargo.lock`; the frontend uses `apps/desktop/package-lock.json`. Install and build frontend assets first, then from the repository root:

```sh
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Frontend tests use Node tests and Vitest; component tests cover UI behavior and mock native I/O at the Tauri boundary. Tauri tests cover application/IPC and native boundaries; Core tests own shared Workflow and adapter logic. Select focused checks then applicable baselines according to [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md). Build success, frontend mock tests, Windows native GUI, real Tool Simulation and physical hardware checks are separate evidence categories; do not infer Live behavior from another category.

## Localization and Help

- `apps/desktop/src/` owns React UI, Workflow/Tool Setup/Runtime/Output/Example presentation, and `en`/`zh-TW` translation.
- `apps/desktop/src-tauri/` is a **separate** Cargo workspace and an adapter over `orchestrator-tool-core`. It does not run Workflows through the diagnostic CLI.
- Language choices are persisted under `orchestrator-tool.locale`; System/Light/Dark appearance uses the independent `orchestrator-tool.theme` preference. English and Traditional Chinese messages live in `src/i18n/en/` and `src/i18n/zh-TW/`; maintain both languages for visible UI changes.
- Desktop Help uses bilingual [User Guides](USER_GUIDE.md), [Traditional Chinese User Guide](USER_GUIDE.zh-TW.md), and their guide/step chapters; CLI Help uses its own [User Guide](../cli/USER_GUIDE.md) and [Traditional Chinese edition](../cli/USER_GUIDE.zh-TW.md). The [Help maintenance README](../help/README.md) documents sources, Python requirements and generation/check commands. `python scripts/generate_help.py --write` (from repository root) updates tracked generated assets when Help sources change; never edit generated HTML/CSS by hand. Normal builds consume tracked Help without Python.

## Package and entry points

Paths relative to `apps/desktop/`:

| Area | Entry points |
| --- | --- |
| Application shell | `src/main.tsx`, `src/App.tsx` |
| Template and Workflow | `src/templateDraft.ts`, `src/workflow.ts`, `src/SequenceEditor.tsx`, `src/StepPropertiesEditor.tsx` |
| Tool Setup | `src/ToolSetupEditor.tsx`, `src/toolSetup/`, `src/LiveDeviceSetup.tsx` |
| Runtime | `src/runLifecycle.ts`, `src/useLivePreflight.ts`, `src/WorkflowRunSummary.tsx` |
| Output | `src/OutputCharts.tsx`, `src/BackgroundOutput.tsx`, `src/VirtualizedOutputTable.tsx` |
| Example | `src/example/` |
| Localization and appearance | `src/i18n/`, `src/theme.ts`, `src/styles.css` |
| Native application | `src-tauri/src/main.rs`, `src-tauri/src/tool_commands.rs`, `src-tauri/src/template_commands.rs`, `src-tauri/src/stored_run.rs`, `src-tauri/src/examples.rs` |
| Tests and configuration | `tests/`, `package.json`, `vite.config.ts`, `src-tauri/tauri.conf.json` |

- See [contracts](../contracts/), [Template Format](../contracts/template-schema.md), and [Example Package](../contracts/example-package.md) for formal formats, [Repository architecture](../architecture/overview.md) and [External Tool Boundary](../architecture/external-tool-boundary.md) for boundaries, and the [Core README](../core/README.md), [CLI README](../cli/README.md) and [Contributing Guide](../CONTRIBUTING.md) for other components.

## Frontend module ownership

- **Frontend:** Frontend owns the draft editor, controls, UI state, locale/theme, progress presentation and result views. SequenceEditor renders the Workflow, Apache ECharts displays charts, and the Example editor uses the existing document/graphic components. Native operations cross the Tauri boundary; UI validation and presentation must not become a second Core engine.
- **Adapter:** Native commands in `src-tauri/src/` handle local files and configuration, dialogs, Example library, run sessions, IPC conversion, and retained result access. They delegate shared Template semantics, scheduling, external process and Worker lifecycle to `orchestrator-tool-core`. External executables are still independently installed Tool distributions. The diagnostic CLI is not a Desktop execution dependency.
- **Workflow and runtime:** Desktop loads/edits/saves a portable draft Template. Validation delegates to Core; execution combines the draft with local configuration and the selected mode, with explicit Live preflight and confirmation. Core emits progress and committed rows; Tauri batches compact metadata and exposes bounded data queries. The current Rust StoredRun owns the Template snapshot, committed foreground rows, execution records and Background store. Frontend derives views, charts and export controls from that run; subsequent draft edits do not reinterpret its snapshot. The active run guards conflicting operations and manual exports. Stop follows Core's graceful stop and cleanup contract, not a hard cancel. A failed or incomplete terminal run can retain committed partial results.

| Data | Ownership |
| --- | --- |
| Portable Template | Logical Tool Instances, setup, supported Simulation model, ordered Workflow and optional saved chart definitions |
| Local configuration | `orchestrator.toml` in OS/Tauri configuration directory: per-type executable paths, per-instance Live Resources/backend and applicable identity metadata |
| Session | Mode, transient UI/chart state and run-scoped authorization |
| Runtime Results | One in-memory Last Run in Rust; not a permanent history, not stored in Template |
| Exported files | Explicit CSV/XLSX and other supported output files, separate from Template |

Chart definitions are only persisted with a Template when the opt-in is enabled; no runtime samples, results, loading state or export destinations are stored in it. Keep private local resource addresses/identities and raw result data out of public fixtures.

## Tauri backend integration

| Backend module | Responsibility |
| --- | --- |
| `main.rs` | ActiveRun, run/stop, live preflight, progress channel, result/Background query and export, Help. |
| `desktop_config.rs` | Local TOML executable/resource/backend/identity settings and identity-save operations. |
| `tool_commands.rs` | Tool status, discovery, capabilities, selected device diagnostics. |
| `powers_commands.rs` | Manual power protection/status and guarded clear. |
| `template_commands.rs` | Draft create/validate and Template file IO, Send File preflight. |
| `stored_run.rs` | In-memory snapshots, committed rows, paged queries and chart/statistics DTOs. |
| `orchestrator-tool-core/src/stream_csv.rs` | CSV streaming lifecycle/status and write failure handling. |
| `example_library.rs / examples.rs` | Built-in/library scans, versioned editor sessions and window/resource/clipboard operations. |


## Application layout and workflow editing

| UI area | Frontend responsibility |
| --- | --- |
| Tool Setup | ToolSetupEditor / toolSetup: logical instances, roles, mode-specific setup and capabilities; LiveDeviceSetup maps resource/backend/identity. |
| Sequence editor | SequenceEditor, StepPropertiesEditor, stepEditing/templateDraft: ordered nested Steps, tool actions, variables, Binding, control/data processing and local draft editing. |
| Runtime | runLifecycle/useLivePreflight: run initiation, Stop and result snapshot correlation. |
| Output / charts | VirtualizedOutputTable, OutputCharts, chartData, chartPanels: render committed data using bounded queries rather than duplicating Core. |
| Background | BackgroundSetup, InteractionEditor, BackgroundOutput, BackgroundChartPanel: Worker/Capture settings, interaction and recorded data. |
| Example | example/ manages document, resource views and library/editor session controls. |

Draft state is edited locally; native create/validate/save/load commands validate through Core. Saved Template is portable and may contain chart definitions, but not actual Run data, Live resource, EXE paths or authorization. Serial Send File dependencies are checked before execution; Example resources are held for the execution lifetime. Read the Template contract for exact JSON/Binding rules.

## Tool setup and resources

The six registered Tool Types are Meters, Powers, Scopes, Serial, Wavegen and Electronic Load; same type can have several independent instances sharing its configured EXE. The UI distinguishes setup from per-instance Live resource/backend/identity. Discovery and capabilities do not themselves authorize Live actions; model-specific fields must be supported and identity consistent with that target. Power protection refresh/clear, Wavegen/Electronic Load identification, load settings and Error Queue actions use the applicable adapters and target checks.

- In Simulation, use the supported selected model/profile; no physical resource or Live binding modification. Foreground/Background support depends on Tool Type.
- In Live, resource selection and preflight are explicitly confirmed. The run command revalidates confirmed resource/backend maps and applies adapter-specific identity/authorization. Unknown or conflicting targets are rejected, not silently substituted.
- Meters/Scopes/Serial support Background in the applicable modes; Powers/Wavegen/Electronic Load do not. See Core and Template references.

## Run, Stop and cleanup

1. UI builds Draft and validates, checks Serial Send File dependencies, chooses mode; Live also performs preflight and explicit confirmation.
2. Native register/Example lease prevents conflicting active operation. Validation and preparation may reject before creating a stored run; the current run ID is established when StoredRun is created.
3. Core runs using prepared specs; Tauri retains committed events and sends compact progress. Native Result<RunMetadataDto, String> may be success returning metadata with failed/stopped state; check status/completed_successfully/error rather than treating resolved Promise as successful Workflow.
4. Loop Stop identifies the loop step; a matching iteration boundary consumes the request. Global Stop identifies the current run ID and signals cooperative stop; stale/no active run and manual operation reject. Repeated accepted request does not establish termination. No force-kill or immediate interruption guarantee.
5. Worker, Capture, Background output and safety cleanup remain Core responsibility. ActiveRun clears after native operation completion; UI result access/export follows terminal state. Committed partial rows remain accessible after failure or Stop; staged unsuccessful-scope rows are discarded.

## Foreground and Background

FG actions run in Workflow order. BG starts at Worker ON and records datasets with independent Capture ON/OFF intervals; Worker OFF ends it. Capture OFF does not stop its source. Get Latest/Wait Next and supported BG Commands do not require Capture ON but require Worker ON and enabled Interaction. Data Buffer retention is independent of captures and Latest/Next; finite capacity, overflow and quality errors must be surfaced. Use Background query APIs by run ID/background ID/dataset ID, not the current draft or arbitrary filesystem path.

## Runtime results and exports

| Data | Access and lifetime |
| --- | --- |
| Current run | StoredRuns holds one current StoredRun, superseding previous run on new admitted run; not a persistent history. Run ID guards stale calls. |
| Template snapshot | StoredRun captures the template at run creation; changing draft does not reinterpret results. |
| Execution / Messages | Compact step execution records and ordered message windows, with offset/limit and metadata. |
| Page rows | Committed foreground rows; revision/total and bounded page windows; virtualized frontend. |
| Background | Recorded dataset metadata, rows, monitor and chart series, with data-quality state. |
| Charts | Numeric series, histogram and box-plot computed from stored samples/rows; chart PNG bytes rendered by frontend. Serial RX is not a numeric chart source. |
| Manual export | CSV/XLSX for committed Output Pages (single/all); Background dataset selection: CSV/XLSX with applicable splitting/Scopes/Serial display options; BIN for Serial RX only (concatenated raw bytes). Blocked while running. |
| Streaming CSV | Optional during-run writer and status; not equivalent to manual terminal export. |

Use the result queries rather than sending complete datasets on each progress event. Export does not repeat device actions. Failed/stopped terminal runs can have exportable partial output. A file written before a later error is not evidence of complete export.

## Example library

Built-ins include localized manifests and shared Template resources. Directory scans are cancellable by request and newer scans supersede older ones. Example Library selects a source and checks whether execution resources require a destination. Core owns package/document/reference/resource validation; editor session snapshots use version/revision, reference sequence and resource tokens to avoid stale edits. Imports use native binary IPC, resource previews and attachments remain scoped to the window/session. Example viewer/editor lifecycle is separate from main Workflow operation; closing viewer can request docking. Workflow run holds an Example lease until cleanup, preventing loss of required execution resources.

## Tauri command reference

The list below covers every currently registered command in `apps/desktop/src-tauri/src/main.rs`. Inputs use frontend camelCase argument names; `?` marks an optional Rust/IPC parameter, not a literal character in a key. Tauri injects AppHandle, Window and State; they are not caller payload fields. Outputs are abbreviated success value types (Rust names), not full JSON schemas. Calls usually return Result with String error (draft validation uses DraftValidationError); Stop calls return Boolean, and simulation_models returns the model slice directly. Raw request/response routes are noted. These commands are internal, not externally supported API.

### Tool discovery, setup and diagnostics

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `get_tool_status`<br>`tool_commands.rs` | Input: —<br>Returns: `Vec<ToolStatusDto>` | Registered tool status with executable and manifest inspection. |
| `list_live_resources`<br>`tool_commands.rs` | Input: `toolId`, `backend`<br>Returns: `Vec<LiveResourceCandidate>` | Discover resources for tool and backend via Core. |
| `get_wavegen_capabilities`<br>`tool_commands.rs` | Input: `modelId?`, `executionMode`<br>Returns: `Value` | Mode/model-based capability query, not Live identity confirmation. |
| `identify_and_save_wavegen_resource`<br>`desktop_config.rs` | Input: `instanceId`, `resource`, `backend`, `expectedModelId?`<br>Returns: `()` | Identify selected Live resource, validate expected model and save identity/backend; exclusive manual operation. |
| `get_electronicload_capabilities`<br>`tool_commands.rs` | Input: `modelId?`, `executionMode`<br>Returns: `Value` | Mode/model-based offline capability query. |
| `discover_electronicload_resources`<br>`tool_commands.rs` | Input: —<br>Returns: `Discovery` | Exclusive manual discovery via configured external Tool. |
| `electronicload_settings_operation`<br>`tool_commands.rs` | Input: `instanceId`, `executionMode`, `command`, `confirm`, `confirmedResource?`, `confirmedModelId?`<br>Returns: `Value` | Exclusive scoped settings operation; Live target confirmation and confirm flag enforced as applicable. |
| `identify_and_save_electronicload_resource`<br>`desktop_config.rs` | Input: `instanceId`, `resource`, `expectedModelId?`<br>Returns: `()` | Identify selected load resource and save expected identity; exclusive manual operation. |
| `read_and_drain_errors`<br>`tool_commands.rs` | Input: `toolId`, `instanceId`, `executionMode`, `simulationModelId?`, `confirmedResource?`, `confirmedModelId?`, `confirmedBackend?`, `confirmedSerial?`<br>Returns: `ErrorQueueResult` | Exclusive manual Error Queue operation; selected mode/model and applicable Live target guard. |
| `check_meters_error_queue_support`<br>`tool_commands.rs` | Input: `instanceId`, `executionMode`, `simulationModelId?`<br>Returns: `()` | Validate capability of requested Meters context. |
| `simulation_models`<br>`tool_commands.rs` | Input: —<br>Returns: `&'static [SimulationModel]` | Static model catalog; no executable launch. |
| `get_meters_capabilities`<br>`tool_commands.rs` | Input: `model?`, `executionMode`<br>Returns: `MetersCapabilities` | Mode/model-specific capability check; Simulation result model must match selection. |
| `get_powers_capabilities`<br>`tool_commands.rs` | Input: `modelId?`, `executionMode`<br>Returns: `PowersCapabilities` | Mode/model-specific capability response. |
| `get_scopes_capabilities`<br>`tool_commands.rs` | Input: `modelId?`, `executionMode`<br>Returns: `ScopesCapabilities` | Mode/model-specific capability response. |
| `refresh_powers_status`<br>`powers_commands.rs` | Input: `instanceId`, `executionMode`, `simulationModelId?`<br>Returns: `PowersProtectionStatus` | Exclusive manual protection status for selected mode/instance/model. |
| `clear_powers_protection`<br>`powers_commands.rs` | Input: `instanceId`, `channel`, `executionMode`, `simulationModelId?`<br>Returns: `PowersClearResult` | Exclusive channel-specific protection clear, with existing adapter checks and readback. |
| `get_live_resources`<br>`desktop_config.rs` | Input: —<br>Returns: `BTreeMap<String, String>` | Load saved instance resource map. |
| `get_live_backends`<br>`desktop_config.rs` | Input: —<br>Returns: `BTreeMap<String, VisaBackend>` | Load saved instance backend map. |
| `get_live_resource_identities`<br>`desktop_config.rs` | Input: —<br>Returns: `BTreeMap<String, ResourceIdentity>` | Load saved instance identity map. |
| `set_live_resource`<br>`desktop_config.rs` | Input: `instanceId`, `resource`, `identity?`, `backend`<br>Returns: `()` | Save resource, backend and optional identity for instance. |
| `remove_live_resource`<br>`desktop_config.rs` | Input: `instanceId`<br>Returns: `()` | Remove saved resource binding and related state. |
| `set_tool_executable`<br>`desktop_config.rs` | Input: `toolId`, `path`<br>Returns: `()` | Save registered per-type EXE path. |
| `reset_tool_executable`<br>`desktop_config.rs` | Input: `toolId`<br>Returns: `()` | Remove per-type configured EXE path. |

### Template and Run

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `check_live_preflight`<br>`main.rs` | Input: `templateJson`<br>Returns: `Vec<String>` | Check draft setup/action capabilities against configured Live context; return issues, not full Template validation or authorization. |
| `run_workflow_simulation`<br>`main.rs` | Input: `exampleVersion?`, `templateJson`, `onProgress`, `streamCsv?`, `scopesOutputFolder?`, `backgroundCsv?`<br>Returns: `RunMetadataDto` | Exclusive Simulation Run; progress channel; final stored metadata; no hardware. |
| `run_workflow_live`<br>`main.rs` | Input: `exampleVersion?`, `templateJson`, `confirmedResources`, `confirmedBackends`, `onProgress`, `streamCsv?`, `scopesOutputFolder?`, `backgroundCsv?`<br>Returns: `RunMetadataDto` | Exclusive Live Run; revalidates confirmed resources/backends and applicable setup/authorization. |
| `request_workflow_stop`<br>`main.rs` | Input: `loopStepId`<br>Returns: `bool` | Request selected loop stop by step ID; Boolean means request accepted, not finished. |
| `request_global_workflow_stop`<br>`main.rs` | Input: `runId`<br>Returns: `bool` | Request cooperative global Stop for matching active run ID; false for stale/absent/manual operation. |
| `create_workflow_draft`<br>`template_commands.rs` | Input: —<br>Returns: `String` | Create initial Template JSON from Core draft defaults. |
| `validate_workflow_draft`<br>`template_commands.rs` | Input: `templateJson`<br>Returns: `String` | Parse and validate draft; return canonical JSON or DraftValidationError. |
| `save_workflow_template`<br>`template_commands.rs` | Input: `path`, `templateJson`<br>Returns: `String` | Validate draft, save JSON at selected path and return canonical JSON; resource handling belongs to separate checks/Example workflow. |
| `load_workflow_template`<br>`template_commands.rs` | Input: `path`<br>Returns: `String` | Load, validate and return Template JSON; Send File checks are separate. |
| `check_serial_send_files`<br>`template_commands.rs` | Input: `templateJson`<br>Returns: `Vec<String>` | Inspect Serial Send File references; return preflight issues. |

### Runtime results and export

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `get_background_output`<br>`main.rs` | Input: `runId`, `backgroundId`, `datasetId?`, `offset`, `limit`<br>Returns: `BackgroundOutputDto` | Query current run Background dataset/monitor metadata and bounded rows. |
| `get_background_chart_series`<br>`main.rs` | Input: `runId`, `backgroundId`, `datasetId`, `query`<br>Returns: `BackgroundChartSeries` | Query Background chart data for current run, background and dataset. |
| `export_background_datasets`<br>`main.rs` | Input: `runId`, `datasetIds`, `outputFolder`, `format`, `rowsPerFile`, `scopesMode?`, `serialFormat?`<br>Returns: `Vec<String>` | Manual terminal-run export of selected recorded datasets: CSV/XLSX, or BIN for Serial RX only (concatenated raw bytes). BIN rejects any non-Serial selection before creating files. Returns output paths. |
| `get_last_run_page_rows`<br>`main.rs` | Input: `runId`, `page`, `offset`, `limit`<br>Returns: `PageRowsDto` | Bounded committed-page rows with offset/total/revision; matching run only. |
| `get_last_run_executions`<br>`main.rs` | Input: `runId`, `offset`, `limit`<br>Returns: `ExecutionRowsDto` | Bounded compact execution records, matching run only. |
| `get_last_run_messages`<br>`main.rs` | Input: `runId`, `target`, `offset`, `limit`<br>Returns: `MessageRowsDto` | Bounded message window by target, matching run and revision. |
| `get_last_run_chart_series`<br>`main.rs` | Input: `runId`, `page`, `outputs`, `startRow`, `limit`<br>Returns: `ChartSeriesDto` | Bounded numeric series for selected outputs/page, current Run. |
| `get_last_run_histogram`<br>`main.rs` | Input: `runId`, `page`, `output`, `mode`, `value?`<br>Returns: `HistogramDto` | Compute histogram for one Output and selected mode/value, current Run. |
| `get_last_run_box_plot`<br>`main.rs` | Input: `runId`, `page`, `outputs`<br>Returns: `BoxPlotDto` | Compute box-plot statistics for selected Output names, current Run. |
| `clear_last_run`<br>`main.rs` | Input: `runId`<br>Returns: `()` | Clear matching stored result (UI blocks Clear while busy); stale ID rejects, absent result is a no-op. |
| `export_last_run_pages`<br>`main.rs` | Input: `runId`, `destinationPath`, `page?`, `format`<br>Returns: `()` | Manual CSV/XLSX export of committed rows after Run; page or all, destination path/folder. |
| `save_chart_png`<br>`main.rs` | Input: `destinationPath`, `pngBytes`<br>Returns: `()` | Write provided binary PNG bytes to chosen destination; not a capture/run operation. |

### Example library

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `example_built_ins`<br>`example_library.rs` | Input: —<br>Returns: `Vec<Manifest>` | Embedded localized manifests, no filesystem scan. |
| `example_library_scan`<br>`example_library.rs` | Input: `path`, `request`<br>Returns: `Scan` | Scan a selected directory; supersedes previous scan; correlate request. |
| `example_library_cancel`<br>`example_library.rs` | Input: `request`<br>Returns: `()` | Cooperatively cancel matching scan request only. |
| `example_library_folder`<br>`example_library.rs` | Input: `path`<br>Returns: `PathBuf` | Resolve source directory, reject invalid source. |
| `example_library_open_folder`<br>`example_library.rs` | Input: `path`<br>Returns: `()` | Open verified source folder in OS file manager. |
| `example_library_template`<br>`example_library.rs` | Input: `source`<br>Returns: `TemplateInfo` | Open Example metadata; return ID and whether external execution resources require a destination. |

### Example session and windows

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `example_snapshot`<br>`examples.rs` | Input: —<br>Returns: `Snapshot` | Snapshot for current Example window/session. |
| `example_change`<br>`examples.rs` | Input: `version`, `change`, `request`<br>Returns: `Snapshot` | Versioned session change; apply checks conflicting Run and publishes resulting snapshot. |
| `example_dependencies`<br>`examples.rs` | Input: `version`, `template`<br>Returns: `Vec<String>` | Resolve pending Template resource sources against checked session. |
| `example_references`<br>`examples.rs` | Input: `version`, `sequence`, `template`, `referenceView?`<br>Returns: `()` | Update Template/reference view; reject stale version and ignore older sequence. |
| `example_locate`<br>`examples.rs` | Input: `version`, `target`<br>Returns: `()` | Locate step/tool/chart in main view; require editor and valid target. |
| `example_image`<br>`examples.rs` | Input: `version`, `token`, `key`<br>Returns: `Response` | Binary preview by session token and key; window ownership checked. |
| `example_attachment`<br>`examples.rs` | Input: `version`, `token`<br>Returns: `()` | Save attachment through native dialog; cancel is no-op. |
| `example_import`<br>`examples.rs` | Input: `raw request`<br>Returns: `FileRef` | Import raw binary with version/key/image request headers, checked editor session; reject replacing execution-bound file during active operation. |
| `example_picker_focus`<br>`examples.rs` | Input: —<br>Returns: `()` | Editor-only focus restoration, platform-aware. |
| `example_clipboard`<br>`examples.rs` | Input: `version`, `request`, `tokens?`<br>Returns: `BTreeMap<u64, FileRef>` | Map session clipboard file tokens to FileRef records. |
| `example_clipboard_image`<br>`examples.rs` | Input: `version`<br>Returns: `Response` | Read native clipboard image bytes; editor and version checked. |
| `example_clipboard_marker`<br>`examples.rs` | Input: `version`, `request`, `write`<br>Returns: `bool` | Editor-scoped clipboard marker check/write, checks request ownership. |
| `example_close`<br>`examples.rs` | Input: —<br>Returns: `()` | Close workflow for Example window; viewer requests docking instead. |
| `example_running`<br>`examples.rs` | Input: —<br>Returns: `bool` | Check any active Workflow/manual operation. |
| `example_retain`<br>`examples.rs` | Input: `version`, `tokens`, `through?`<br>Returns: `()` | Retain referenced editor resource tokens with optional through bound; checked version. |
| `example_submit`<br>`examples.rs` | Input: `version`, `action`, `draft?`, `request`<br>Returns: `()` | Send editor action/draft or prior request status to main; version checked except status. |
| `example_window`<br>`examples.rs` | Input: `label`, `action`, `title`, `epoch?`<br>Returns: `WindowReply` | Open/manage only editor or viewer window; epoch correlates viewer lifecycle. |

### Help

| Command / module | Inputs and success result | Purpose and limits |
| --- | --- | --- |
| `open_help`<br>`main.rs` | Input: `locale`, `theme`<br>Returns: `()` | Open localized/themed offline Help window. |


## Events and data transfer

Workflow uses `Channel<WorkflowRunEventDto>` in the native simulation/live commands. Rust serializes a tagged union with `type` = `progress-batch` or `csv-stream`, kebab-case variant names. Fields inside each variant use snake_case. Frontend must correlate progress, query and terminal response to the active run, ignore stale results and use the final snapshot after cleanup.

| DTO / event | Main data |
| --- | --- |
| ProgressBatch | `run` (RunMetadataDto), `completed_step_ids`; compact metadata, not full result rows. |
| CsvStream | `status` StreamCsvStatus; path, rows, error, finished and workflow_succeeded; writer status is distinct from final RunMetadataDto. |
| RunMetadataDto | run_id, status, error, completed_successfully, manual_exportable, execution_count/revision, latest_execution, pages, step_summaries, messages, optional cleanup lists. |
| PageRowsDto | run_id/page/revision/total_rows/offset/rows. |
| ExecutionRowsDto | run_id/total_executions/offset/executions. |
| MessageRowsDto | run_id/target/revision/total_messages/offset/messages. |
| BackgroundOutputDto | datasets/workers/rows/monitor/text_prefix_hex. |
| ChartSeriesDto | run_id/page/start_row/row_count/series. |
| HistogramDto / BoxPlotDto | page/run ID and numeric distribution data; selected output(s). |
| DraftValidationError | Typed draft validation feedback rather than a generic success string. |

Source: `src-tauri/src/main.rs`, `stored_run.rs`, `orchestrator-tool-core/src/stream_csv.rs`, `template_commands.rs`, frontend `src/workflow.ts`, `src/runLifecycle.ts` and `src/App.tsx`. Query limits and selection determine actual returned data; avoid copying wire types into a new contract.

## Settings and persistence

Local configuration uses the application's `orchestrator.toml`; portable Template carries instances and Workflow but not local resource mappings, runtime state or authorization. Locale and theme are independent local preferences as described above. Example resources are managed by native session/packaging operations, not public paths. StoredRun is memory-bound current run, not reusable saved history. Explicit exports are separate files. Do not expose private resource identities, raw result data or local paths.

## Validation

See the development commands above and repository guidance; run narrow checks first. Frontend mocks Native I/O; Tauri checks IPC/DTO and app boundaries; Core owns workflow tests. Actual Windows native GUI, real Tool Simulation, hardware and formal release acceptance are not established by TypeScript/Cargo checks.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| No WebView2 | Install the official runtime, restart; app does not bundle/install it. |
| npm/Tauri dev or build fails | Check working directory apps/desktop and locked dependencies; Tauri native requirements. |
| Vite works but native call fails | Run Tauri dev; Vite alone has no native commands. |
| EXE missing/incompatible manifest | Configure correct installed Tool path, review tool status and capability/manifest evidence. |
| Live resource incomplete | Inspect per-instance resource, backend, identity and preflight; reconfirm before Run. |
| Invalid Template / Simulation model | Fix validation diagnostics; select supported model and setup, do not infer support from tool registry alone. |
| Worker startup/Run failure | Inspect error, runtime cleanup evidence and external tool status; no blind retry. |
| Stop request accepted but still running | Wait for bounded action/cleanup and terminal run status; not hard cancellation. |
| Missing or partial result | Check current run ID, page/revision and committed rows; failed scopes may discard staged rows. |
| Export disabled | Wait until terminal Run; choose valid page/dataset with data; inspect file errors. |
| Example load/dependency fails | Validate package/resource source references; ensure execution resource destination and session current. |
| Offline Help outdated | Update canonical guide/Help source only when intended, use Help maintenance instructions; don't edit generated bundle manually. |

## Documentation map

- [Desktop User Guide](USER_GUIDE.md)
- [Core README](../core/README.md)
- [CLI README](../cli/README.md)
- [Template Format](../contracts/template-schema.md)
- [Example Package](../contracts/example-package.md)
- [Example Document](../contracts/example-document.md)
- [Example Components](../contracts/example-components.md)
- [Example Resources](../contracts/example-resources.md)
- [Common Worker v3](../contracts/common-worker-v3-integration.md)
- [Help Maintenance](../help/README.md)
- [Root README](../../README.md)
- [Testing Guidelines](../testing-guidelines.md)
