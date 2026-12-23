[繁體中文](README.zh-TW.md)

# Orchestrator Tool

Orchestrator Tool is a Windows-first, Rust-based workflow execution tool for
coordinating independent external tools through reusable Templates. It provides
a shared Core, an engineering and diagnostic CLI, and a Tauri 2 Desktop
application. Desktop is the primary interface for workflow authoring and
execution; CLI does not edit or run workflows.

Orchestrator coordinates external programs, not instrument drivers or
device-specific VISA/SCPI logic. It is an execution tool, not a persistent
test-record or run-history database.

## Features

- Create, validate, open and save reusable Templates with Tool Setup and
  ordered Workflows; use multiple Tool Instances, including instances of the
  same Tool Type.
- Compose Tool Actions, expressions, If, For, While, Output Pages, and
  String, Byte and Array processing.
- Run supported Meters, Powers, Scopes, Serial, Wavegen and Electronic Load workflows in Simulation or
  Live mode; inspect progress and stop a run.
- Use supported Meters, Scopes and Serial Background Streaming, capture,
  interaction and optional Data Buffer features within their tool-specific limits.
- Inspect committed results, statistics, charts and Output Pages; export
  available data as CSV or XLSX, stream supported capture data to CSV, and
  export committed partial results from failed or incomplete runs.
- Optionally save chart definitions with the Template; keep runtime results,
  external EXE paths and Live Resources separate from portable Templates.
- Configure external tools, inspect status, manifests and Worker compatibility,
  and run bounded Meters, Powers, Wavegen and Electronic Load Worker Simulation diagnostics from CLI.
- Use English or Traditional Chinese Desktop UI, System/Light/Dark appearance,
  and bilingual offline Help in both Desktop and CLI.
- Use teaching documents and Templates through the Desktop Example Library, with CLI Example engineering commands.

| Tool | Main integration scope |
| --- | --- |
| Meters | Foreground Single measurement; supported Background triggers and capture |
| Powers | Foreground power control and measurement; run-level Safe-Off |
| Scopes | Foreground control, measurement, acquisition and readback; supported Background measurement streaming |
| Serial | Foreground Send/Send File/Receive/Query, Background RX and supported Send/Send File Interaction |
| Wavegen | Foreground signal generation, configuration and readback |
| Electronic Load | Foreground load settings, input control and measurement |

FG/BG and Simulation/Live actions, models and diagnostics differ; Powers, Wavegen and Electronic Load do not support Background. External tools remain separate projects and distributions. Simulation does not perform
physical instrument I/O; Live requires explicitly configured resources and
operator confirmation. Supported Scopes settings are read back and verified;
failed or mismatched readback fails the affected Setup or Step. See the
[Scopes integration contract](docs/contracts/scopes-integration.md#settings-readback), [Electronic Load integration](docs/contracts/electronicload-integration.md),
[Wavegen integration](docs/contracts/wavegen-integration.md), and [Template Format](docs/contracts/template-schema.md) for exact behavior.

## Components

- **Core** (`crates/orchestrator-tool-core/src/lib.rs`): Template validation,
  Workflow execution, local configuration, external process and Worker
  lifecycle, adapters and results.
- **CLI** (`crates/orchestrator-tool-cli/src/main.rs`): command discovery,
  tool inspection, configuration diagnostics and supported Worker checks
  over Core. The CLI does not run workflows.
- **Desktop** (`apps/desktop`): React/TypeScript frontend and Tauri 2 Rust
  application for Tool Setup, Workflow editing, execution, results and export.

Core and CLI are separate packages in the root Cargo workspace and share a
version and Cargo.lock. Desktop keeps its own Cargo.lock outside the workspace
and depends directly on Core at build time and runtime. Desktop does not run Workflows through CLI. Tauri commands remain
the application boundary. See
[Architecture Overview](docs/architecture/overview.md) and
[External Tool Boundary](docs/architecture/external-tool-boundary.md).

## Project structure

```text
crates/
  orchestrator-tool-core/   # Shared Rust library and its tests
  orchestrator-tool-cli/    # Diagnostic CLI, embedded Help and binary tests
apps/desktop/
  src/                      # React / TypeScript frontend
  src-tauri/                # Separate Tauri crate, Cargo.toml, Cargo.lock
  tests/                    # Frontend tests
  package.json
  package-lock.json
docs/
  core/ cli/ desktop/       # Component references and user guides
  architecture/ contracts/  # Architecture and formal contracts
  help/                     # Offline Help maintenance
examples/                   # Official Example sources
scripts/                    # Build, release acceptance and Help maintenance
tests/fixtures/             # Shared test data
.github/workflows/          # CI and manual Windows build
Cargo.toml
Cargo.lock
```

## Key dependencies

| Component | Purpose |
| --- | --- |
| Rust (edition 2024) | Core, CLI and Desktop backend |
| Clap | CLI argument parsing |
| Serde, serde_json, TOML | Template data and local configuration |
| ureq, rust_decimal | Worker HTTP communication and decimal calculations |
| csv, rust_xlsxwriter | CSV and XLSX export |
| Tauri 2, React, TypeScript, Vite | Desktop application and frontend |
| React Flow (@xyflow/react), Apache ECharts | Workflow editor and charts |
| Microsoft Edge WebView2 Runtime | System-provided Windows Desktop runtime |
| Node.js, npm | Frontend development and build |
| Python | Help maintenance and formal release acceptance |

Exact resolved dependencies are in [Cargo.lock](Cargo.lock),
[Desktop Cargo.lock](apps/desktop/src-tauri/Cargo.lock) and
[package-lock.json](apps/desktop/package-lock.json). See the
[third-party notices](THIRD_PARTY_NOTICES.txt) for licensing and distribution.
Python is used for offline Help maintenance and Windows release validation.
Normal Desktop builds and users do not need Python.

## Quick start

### Windows release (x64)

For a prebuilt Windows x64 package, extract the entire distribution, including
license and notice files. The formal ZIP contains both EXEs and license files in `orchestrator-tool-<version>/`. No installer is required. Desktop requires the
system [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/);
the application does not bundle or install it. Install external tools separately
as needed by the Workflow. Select their CLI/Worker executable and preserve the
complete external distribution, including any adjacent runtime files. See
[Configure External Tools](docs/desktop/guide/external-tools.md).

Run `Orchestrator Tool.exe` to edit and run workflows; no separate CLI startup
is required. Follow the first Simulation tutorial in the
[Desktop User Guide](docs/desktop/USER_GUIDE.md), or select **Help** in Desktop.

From PowerShell in the distribution directory, inspect the CLI:

```powershell
.\orchestrator-tool.exe --help
.\orchestrator-tool.exe --version
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
.\orchestrator-tool.exe user-guide --lang en
```

These commands do not run a workflow or verify hardware. CLI does not
automatically read Desktop settings; use `--config` with an existing TOML file
for configured EXEs. See the [CLI User Guide](docs/cli/USER_GUIDE.md).

### Build from source

Install stable Rust supporting edition 2024; exact versions depend on the locked dependencies. From the repository root:

```powershell
cargo build --workspace --locked
cargo test --workspace --locked
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

### Desktop development

The current locked Desktop dependencies require stable Rust 1.94 or newer; also install Node.js/npm (CI uses Node.js 24), Tauri 2 platform prerequisites and Windows WebView2 Runtime. From the repository root, install frontend dependencies on first setup or after lockfile changes:

```powershell
cd apps\desktop
npm.cmd ci
npm.cmd run tauri -- dev
```

Tauri starts Vite automatically. For frontend-only editing, run `npm.cmd run dev` from `apps/desktop`; this has no native Tauri backend and cannot execute a full Workflow. See the [Desktop README](docs/desktop/README.md).

## Build

After installing Rust, Node.js/npm and Tauri prerequisites described above, from the repository root in Windows PowerShell:

```powershell
.\scripts\build-all.ps1
```

The script builds the locked CLI and Desktop, checks CLI startup and stages the
Windows x64 distribution without an installer:

```text
dist/windows-x64/
  Orchestrator Tool.exe
  orchestrator-tool.exe
  LICENSE
  THIRD_PARTY_NOTICES.txt
  licenses/
```

The notice directory retains the ECharts, Rolldown modulepreload polyfill
and MPL-2.0 upstream texts separately. Other collected package notices and
their dependency/source index are consolidated in
`licenses/THIRD_PARTY_LICENSES.txt`; byte-identical texts are stored once.
Keep these accompanying files with the EXEs and review the index before
distribution.

The existing **Build Windows CLI and Desktop** GitHub Actions workflow runs on
demand and uploads the distribution as `orchestrator-tool-windows-x64-<short-sha>`. It does not create a release or tag. A successful build is not
a GUI or hardware test.

## Testing and release acceptance

### Daily development checks

Run these checks from the repository root for both Core and CLI. To build or
test one package, add `-p orchestrator-tool-core` or `-p orchestrator-tool-cli`
to `cargo build` or `cargo test`.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
```

From `apps/desktop`, after installing frontend dependencies:

```powershell
npm.cmd test
npm.cmd run typecheck
npm.cmd run build
```

The root workspace tests do not include Desktop Tauri. After installing and building frontend assets, run applicable Tauri checks from the repository root:

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Select focused checks first; see [AGENTS.md](AGENTS.md) and
[Testing Guidelines](docs/testing-guidelines.md) for test ownership and evidence
boundaries. Existing CI selects applicable checks by existing path filters on Linux and Windows for pull requests and pushes to `main`; skipped jobs are not passes. Default tests are hardware-free. Automated tests, fake Workers,
real Tool Simulation, Windows builds, GUI checks and Live hardware validation
are distinct forms of evidence.

### Release acceptance (Windows release candidates only)

Daily CI runs the product tests; the workflow's default **build** mode only
produces the EXEs. For a formal release candidate, select
**release-acceptance** in the same manual workflow, or on a Windows x64 host
from a clean, committed HEAD install the pinned Python dependencies for
Help and Cargo manifest validation
(`python -m pip install -r scripts/requirements-release.txt`) and run
`.\scripts\release-acceptance.ps1`. It validates source and locked versions,
runs the frontend, Help, package, Rust and Tauri tests once without hardware,
builds through `build-all.ps1 -SkipNpmCi`, stages
`orchestrator-tool-<version>-windows-x64.zip` with `checksums.txt`, verifies
the ZIP contents and SHA-256, and smoke-tests the extracted CLI and Example
contract. The report (`report.json`, `summary.md`) is kept under
`reports/release-acceptance/<run>/` and uploaded as separate evidence; the
accepted candidate is uploaded only after the report and artifact hashes are
re-verified, as `orchestrator-tool-release-acceptance-<short-sha>`. Separate evidence uses `orchestrator-tool-acceptance-evidence-<run-id>-<run-attempt>`. Acceptance does not test the GUI, external Tools or real
hardware, and does not create a tag or GitHub Release.

## Documentation

### Developer documentation

- [Core README](docs/core/README.md), [CLI README](docs/cli/README.md), [Desktop README](docs/desktop/README.md)
- [Contributing](docs/CONTRIBUTING.md), [Testing Guidelines](docs/testing-guidelines.md), [Offline Help Maintenance](docs/help/README.md)

### User documentation

- [Desktop User Guide](docs/desktop/USER_GUIDE.md), [CLI User Guide](docs/cli/USER_GUIDE.md)

### Engineering references

- [Architecture Overview](docs/architecture/overview.md), [External Tool Boundary](docs/architecture/external-tool-boundary.md)
- [Template Format](docs/contracts/template-schema.md), [Common Worker v3](docs/contracts/common-worker-v3-integration.md)
- [Example Package](docs/contracts/example-package.md), [Document](docs/contracts/example-document.md), [Components](docs/contracts/example-components.md), [Resources](docs/contracts/example-resources.md)
- [Scopes](docs/contracts/scopes-integration.md), [Wavegen](docs/contracts/wavegen-integration.md), [Electronic Load](docs/contracts/electronicload-integration.md), [Contracts](docs/contracts/)
- [Changelog](CHANGELOG.md)

## Contributing

Read [Contributing](docs/CONTRIBUTING.md), [AGENTS.md](AGENTS.md), applicable
[Testing Guidelines](docs/testing-guidelines.md) and contracts. Keep changes
focused, preserve component and safety boundaries, and report what was and was
not verified. Live validation requires separate authorization and applicable
external tool safety requirements.

## License and disclaimer

Copyright (c) 2026 tom758258. Orchestrator Tool is licensed under the
[MIT License](LICENSE). Third-party components retain their respective license
terms; see [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt).

The Orchestrator Tool application icon was generated with OpenAI image generation in ChatGPT, then reviewed and selected by the project maintainer.

Orchestrator Tool is an independent, unofficial project. It does not claim
affiliation, sponsorship or endorsement by instrument manufacturers or
third-party vendors. Meters, Powers, Scopes, Serial, Wavegen, Electronic Load and other external
tools remain separate projects and distributions; this repository does not
bundle or redistribute them. Third-party names and trademarks belong to their
respective owners. Users must comply with applicable software, driver,
instrument and documentation license terms.

Live operation can affect connected hardware. Follow applicable external tool
and instrument safety requirements. No warranty is provided under the MIT License.
