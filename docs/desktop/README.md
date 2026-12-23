[繁體中文](README.zh-TW.md) | [Project README](../../README.md) | [Core](../core/README.md) | [Desktop User Guide](USER_GUIDE.md)

# Orchestrator Tool Desktop

## Purpose and architecture

Desktop is the primary application for Tool Instance setup, Template and Workflow editing, Simulation/Live execution, progress, results, Examples and export. React/TypeScript/Vite provides the interface; Tauri 2 exposes native commands and application state; the shared Core owns validation, orchestration and Worker lifecycle. Desktop depends directly on Core at build time and runtime, not on a separately running diagnostic CLI. See the [architecture overview](../architecture/overview.md).

## Development environment

- Windows-first; install stable Rust 1.94 or newer (required by the current locked Desktop dependencies; crates use edition 2024), Node.js/npm (CI uses Node.js 24), and the Tauri 2 prerequisites for the target platform. Exact resolved dependencies are in the lockfiles; CI versions are not minimum support promises.
- On Windows, Desktop checks for the system [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) before creating a Tauri window. If unavailable, a native Yes/No dialog offers to open the official download page or close the application. Neither choice launches the application WebView. Install the runtime and restart; it is not bundled or installed automatically. A subsequent Tauri startup failure can show a native error with details.
- Root Cargo workspace covers Core and CLI. The excluded Desktop crate has its own manifest, `apps/desktop/src-tauri/Cargo.toml`, and Cargo.lock. Frontend dependencies use `apps/desktop/package-lock.json`.

## Project structure

Paths relative to `apps/desktop/`:

| Area | Entry points |
| --- | --- |
| Application shell | `src/main.tsx`, `src/App.tsx` |
| Template and Workflow | `src/templateDraft.ts`, `src/workflow.ts`, `src/WorkflowCanvas.tsx`, `src/StepPropertiesEditor.tsx` |
| Tool Setup | `src/ToolSetupEditor.tsx`, `src/toolSetup/`, `src/LiveDeviceSetup.tsx` |
| Runtime | `src/runLifecycle.ts`, `src/useLivePreflight.ts`, `src/WorkflowRunSummary.tsx` |
| Output | `src/OutputCharts.tsx`, `src/BackgroundOutput.tsx`, `src/VirtualizedOutputTable.tsx` |
| Example | `src/example/` |
| Localization and appearance | `src/i18n/`, `src/theme.ts`, `src/styles.css` |
| Native application | `src-tauri/src/main.rs`, `src-tauri/src/tool_commands.rs`, `src-tauri/src/template_commands.rs`, `src-tauri/src/stored_run.rs`, `src-tauri/src/examples.rs` |
| Tests and configuration | `tests/`, `package.json`, `vite.config.ts`, `src-tauri/tauri.conf.json` |

## Installation and development

From `apps/desktop` in PowerShell:

```powershell
npm.cmd ci
npm.cmd run tauri -- dev
```

Install the locked frontend dependencies on first setup and after lockfile changes. Tauri automatically starts Vite and provides the native backend. For frontend-only editing, use `npm.cmd run dev` in the same directory; the browser has no native Tauri commands, local Worker execution or full Workflow operation.

## Frontend

Frontend owns the draft editor, controls, UI state, locale/theme, progress presentation and result views. React Flow renders the Workflow, Apache ECharts displays charts, and the Example editor uses the existing document/graphic components. Native operations cross the Tauri boundary; UI validation and presentation must not become a second Core engine.

## Tauri Backend and Core

Native commands in `src-tauri/src/` handle local files and configuration, dialogs, Example library, run sessions, IPC conversion, and retained result access. They delegate shared Template semantics, scheduling, external process and Worker lifecycle to `orchestrator-tool-core`. External executables are still independently installed Tool distributions. The diagnostic CLI is not a Desktop execution dependency.

## Workflow and runtime state

Desktop loads/edits/saves a portable draft Template. Validation delegates to Core; execution combines the draft with local configuration and the selected mode, with explicit Live preflight and confirmation. Core emits progress and committed rows; Tauri batches compact metadata and exposes bounded data queries. The current Rust StoredRun owns the Template snapshot, committed foreground rows, execution records and Background store. Frontend derives views, charts and export controls from that run; subsequent draft edits do not reinterpret its snapshot. The active run guards conflicting operations and manual exports. Stop follows Core's graceful stop and cleanup contract, not a hard cancel. A failed or incomplete terminal run can retain committed partial results.

## Settings and persistence

| Data | Ownership |
| --- | --- |
| Portable Template | Logical Tool Instances, setup, supported Simulation model, ordered Workflow and optional saved chart definitions |
| Local configuration | `orchestrator.toml` in OS/Tauri configuration directory: per-type executable paths, per-instance Live Resources/backend and applicable identity metadata |
| Session | Mode, transient UI/chart state and run-scoped authorization |
| Runtime Results | One in-memory Last Run in Rust; not a permanent history, not stored in Template |
| Exported files | Explicit CSV/XLSX and other supported output files, separate from Template |

Chart definitions are only persisted with a Template when the opt-in is enabled; no runtime samples, results, loading state or export destinations are stored in it. Keep private local resource addresses/identities and raw result data out of public fixtures.

## Localization and offline Help

English and Traditional Chinese UI messages live in `src/i18n/en/` and `src/i18n/zh-TW/`, with shared provider/locale handling under `src/i18n/`. Language and System/Light/Dark preferences are independent (`orchestrator-tool.locale`, `orchestrator-tool.theme`). Maintain both languages for visible UI changes.

Desktop Help uses bilingual [User Guides](USER_GUIDE.md), [Traditional Chinese User Guide](USER_GUIDE.zh-TW.md), and their guide/step chapters; CLI Help uses its own [User Guide](../cli/USER_GUIDE.md) and [Traditional Chinese edition](../cli/USER_GUIDE.zh-TW.md). The [Help maintenance README](../help/README.md) documents sources, Python requirements and generation/check commands. `python scripts/generate_help.py --write` (from repository root) updates tracked generated assets when Help sources change; never edit generated HTML/CSS by hand. Normal builds consume tracked Help without Python.

## Build

From `apps/desktop`, after `npm.cmd ci`:

```powershell
npm.cmd run build
npm.cmd run tauri -- build --no-bundle -- --locked
```

The first builds frontend assets in `apps/desktop/dist/`; it does not create an EXE. The second builds the standalone Windows Desktop EXE (under `apps/desktop/src-tauri/target/release/`), not a complete distribution. For both CLI and Desktop plus licenses, use the shared builder from the repository root in Windows PowerShell:

```powershell
.\scripts\build-all.ps1
```

See [Project README](../../README.md) for the output layout and formal Windows release acceptance, distinct from an ordinary build.

## Testing and verification

From `apps/desktop`:

```powershell
npm.cmd test
npm.cmd run typecheck
npm.cmd run build
```

Frontend tests use Node tests and Vitest; component tests cover UI behavior and mock native I/O at the Tauri boundary. Tauri checks from the repository root (install/build frontend assets first):

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Tauri tests cover application/IPC and native boundaries; Core tests own shared Workflow and adapter logic. Select focused checks then applicable baselines according to [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md). Build success, frontend mock tests, Windows native GUI, real Tool Simulation and physical hardware checks are separate evidence categories; do not infer Live behavior from another category.

## Engineering references

- [Core README](../core/README.md), [CLI README](../cli/README.md), [Architecture Overview](../architecture/overview.md), [External Tool Boundary](../architecture/external-tool-boundary.md)
- [Template Format](../contracts/template-schema.md), [Contracts](../contracts/), [Example Package](../contracts/example-package.md)
- [Desktop User Guide](USER_GUIDE.md), [Contributing](../CONTRIBUTING.md), [Offline Help](../help/README.md)
