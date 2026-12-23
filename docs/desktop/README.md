# Orchestrator Tool Desktop

The Windows-first Desktop uses Tauri 2, React, TypeScript and Vite for Tool Instance setup, Template and Workflow editing, Simulation/Live execution, progress, results, Examples and export. Tauri exposes native commands over the shared Core directly, not a separate diagnostic CLI. This README documents setup, implementation boundaries, and maintainer-facing behavior. For everyday operations, use the [Desktop User Guide](USER_GUIDE.md).

## Setup

- **Prerequisites:** Install Rust 1.94 or newer (required by the locked Desktop dependencies, currently Tauri 2.13), Node.js, npm, and the platform prerequisites for Tauri 2. CI uses Node.js 24, and the Rust crates use edition 2024. Exact versions come from the lockfiles; CI versions are not minimum support promises. On Windows, Desktop uses the system Microsoft Edge WebView2 Runtime.
- **Startup check (Windows):** Orchestrator Tool checks for a usable runtime before creating a Tauri window.
- **Missing runtime (Windows):** If unavailable, a native Windows warning offers Yes to open the [official Microsoft WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/) or No to close Orchestrator Tool. Neither choice creates an application WebView.
- **Installation (Windows):** Orchestrator Tool does not bundle, download, or automatically install WebView2. Install the runtime, then restart Orchestrator Tool.
- **Other startup errors (Windows):** If the check passes but Desktop initialization still fails, a native startup-error dialog shows the Tauri error details.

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

## Frontend, locale, and contracts

- `apps/desktop/src/` owns React UI, Workflow/Tool Setup/Runtime/Output/Example presentation, and `en`/`zh-TW` translation.
- `apps/desktop/src-tauri/` is a **separate** Cargo workspace and an adapter over `orchestrator-tool-core`. It does not run Workflows through the diagnostic CLI.
- Language choices are persisted under `orchestrator-tool.locale`; System/Light/Dark appearance uses the independent `orchestrator-tool.theme` preference. English and Traditional Chinese messages live in `src/i18n/en/` and `src/i18n/zh-TW/`; maintain both languages for visible UI changes.
- Desktop Help uses bilingual [User Guides](USER_GUIDE.md), [Traditional Chinese User Guide](USER_GUIDE.zh-TW.md), and their guide/step chapters; CLI Help uses its own [User Guide](../cli/USER_GUIDE.md) and [Traditional Chinese edition](../cli/USER_GUIDE.zh-TW.md). The [Help maintenance README](../help/README.md) documents sources, Python requirements and generation/check commands. `python scripts/generate_help.py --write` (from repository root) updates tracked generated assets when Help sources change; never edit generated HTML/CSS by hand. Normal builds consume tracked Help without Python.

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

- See [contracts](../contracts/), [Template Format](../contracts/template-schema.md), and [Example Package](../contracts/example-package.md) for formal formats, [Repository architecture](../architecture/overview.md) and [External Tool Boundary](../architecture/external-tool-boundary.md) for boundaries, and the [Core README](../core/README.md), [CLI README](../cli/README.md) and [Contributing Guide](../CONTRIBUTING.md) for other components.

## Ownership

- **Frontend:** Frontend owns the draft editor, controls, UI state, locale/theme, progress presentation and result views. React Flow renders the Workflow, Apache ECharts displays charts, and the Example editor uses the existing document/graphic components. Native operations cross the Tauri boundary; UI validation and presentation must not become a second Core engine.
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
