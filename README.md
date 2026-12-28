[繁體中文](README.zh-TW.md)

# Orchestrator Tool

Orchestrator Tool is a Windows-first, Rust-based workflow execution tool for
coordinating independent external tools through reusable Templates. It provides
a shared Core, an engineering and diagnostic CLI, and a Tauri 2 Desktop
application. Desktop is the primary interface for workflow authoring and
execution. The CLI validates and runs saved Templates without opening Desktop.

Orchestrator coordinates external programs, not instrument drivers or
device-specific VISA/SCPI logic. It is an execution tool, not a persistent
test-record or run-history database.

## Features

- Create, validate, open and save reusable Templates with Tool Setup and ordered Workflows; use multiple Tool Instances, including instances of the same Tool Type.
- Compose Tool Actions, expressions, If, For, While, Output Pages, and String, Byte and Array processing.
- Run supported Meters, Powers, Scopes, Serial, Wavegen and Electronic Load workflows in Simulation or Live mode; inspect progress and stop a run.
- Use supported Meters, Scopes and Serial Background Streaming, capture, interaction and optional Data Buffer features within their tool-specific limits.
- Inspect committed results, statistics, charts and Output Pages; export available data as CSV or XLSX, stream supported capture data to CSV, and export committed partial results from failed or incomplete runs.
- Optionally save chart definitions with the Template; keep runtime results, external EXE paths and Live Resources separate from portable Templates.
- Configure external tools, inspect status, manifests and Worker compatibility, and run bounded Meters, Powers, Scopes, Serial, Wavegen and Electronic Load Worker Simulation diagnostics from CLI.
- Use English or Traditional Chinese Desktop UI, System/Light/Dark appearance, and bilingual offline Help in both Desktop and CLI.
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

- **Core** (`crates/orchestrator-tool-core`): Template validation, Workflow execution, local configuration, external process and Worker lifecycle, adapters and results.
- **CLI** (`crates/orchestrator-tool-cli`): command discovery, tool inspection, configuration diagnostics and supported Worker checks over Core. Use `validate` and `run` for saved Templates in Simulation or Live.
- **Desktop** (`apps/desktop`): React/TypeScript frontend and Tauri 2 Rust application for Tool Setup, Workflow editing, execution, results and export.

Core and CLI are separate packages in the root Cargo workspace and share a version and Cargo.lock. Desktop keeps its own Cargo.lock outside the workspace and depends directly on Core at build time and runtime. Desktop does not run Workflows through CLI. Tauri commands remain the application boundary. See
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
  architecture/ core/ cli/ desktop/ contracts/ help/
examples/                   # Official Example sources
scripts/                    # Build, release acceptance and Help maintenance
tests/fixtures/             # Shared test data
.github/workflows/          # CI and manual Windows build
Cargo.toml
Cargo.lock
```

See [Repository architecture](docs/architecture/overview.md) for ownership, lockfiles, and the full structure.

## Key dependencies

| Component | Purpose |
| --- | --- |
| Rust (edition 2024) | Core, CLI and Desktop backend |
| Clap | CLI argument parsing |
| Serde, serde_json, TOML | Template data and local configuration |
| ureq, rust_decimal | Worker HTTP communication and decimal calculations |
| csv, rust_xlsxwriter | CSV and XLSX export |
| Tauri 2.13 | Windows Desktop shell backed directly by Core |
| React, TypeScript, Vite | Desktop interface and frontend build |
| React SequenceEditor, Apache ECharts | Workflow editor and charts |
| Microsoft Edge WebView2 Runtime | Must already be installed on Windows; not bundled and not installed automatically |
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

When a Windows release package is available:

1. Extract the complete package to a folder.
2. Run `Orchestrator Tool.exe` for Desktop, or open PowerShell in that folder and run `.\orchestrator-tool.exe --help` for CLI commands.

- **Package:** two standalone EXEs and license notices under `orchestrator-tool-<version>/` in the ZIP; no installer required.
- **Desktop prerequisite:** system [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) already installed on Windows; it is not bundled and is not installed automatically.
- **External tools:** install separately as needed; select their CLI/Worker EXE and keep the complete external distribution including adjacent runtime files. See [Configure External Tools](docs/desktop/guide/external-tools.md).
- **Help:** both interfaces include English and Traditional Chinese offline Help. See the [Desktop User Guide](docs/desktop/USER_GUIDE.md) for the first Simulation tutorial and the [CLI User Guide](docs/cli/USER_GUIDE.md) for diagnostics and scripted runs. Desktop does not require a separate CLI process.

### Build from source

Install stable Rust supporting edition 2024; exact versions depend on the locked dependencies. From the repository root:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

These diagnostics do not execute workflows or verify hardware. Diagnostics start with empty settings by default. Both `run` and `validate --mode live` use saved Desktop settings by default. For diagnostics, use `--config` with an existing TOML file to inspect configured EXEs.

### Desktop development

The current locked Desktop dependencies require stable Rust 1.94 or newer; also install Node.js/npm (CI uses Node.js 24), Tauri 2 platform prerequisites and Windows WebView2 Runtime. From the repository root, install frontend dependencies on first setup or after lockfile changes:

```sh
cd apps/desktop
npm ci
npm run tauri -- dev
```

Tauri starts Vite automatically. For frontend-only editing, run `npm run dev` from `apps/desktop`; this has no native Tauri backend and cannot execute a full Workflow. See the [Desktop README](docs/desktop/README.md).

## Build

The root Cargo workspace contains Core and CLI; `apps/desktop/src-tauri` is a separate workspace with its own lockfile. To build the Windows CLI and Desktop EXEs without an installer, run `.\scripts\build-all.ps1` in PowerShell on a Windows x64 host from the repository root. It writes `Orchestrator Tool.exe`, `orchestrator-tool.exe`, LICENSE, third-party notices and license files to `dist/windows-x64/`. The existing manual **Build Windows CLI and Desktop** workflow uploads `orchestrator-tool-windows-x64-<short-sha>` in ordinary build mode; it does not create a tag or release. Keep the complete notices and license files with the executables. See the [Core](docs/core/README.md), [CLI](docs/cli/README.md), and [Desktop](docs/desktop/README.md) READMEs for component commands.

## Testing and release acceptance

Routine development uses the existing Linux/Windows Rust and Desktop CI. Tests run without physical hardware by default; see [AGENTS.md](AGENTS.md) and [Testing Guidelines](docs/testing-guidelines.md) for focused checks.

**Windows release candidates only:** choose one of these acceptance entry points.

| Entry point | Action |
| --- | --- |
| GitHub Actions | Select **release-acceptance** in the existing manual **Build Windows CLI and Desktop** workflow. Its default **build** mode remains the ordinary build. |
| Local PowerShell | On a Windows x64 host, from a clean, committed HEAD, in PowerShell install the locked Help and Cargo manifest validation dependencies with `python -m pip install -r scripts/requirements-release.txt`, then run `.\scripts\release-acceptance.ps1`. |

**Before building,** the script checks source and locked versions, then runs the hardware-free Rust Core/CLI, Tauri, Desktop frontend, Offline Help and package checks once.

**Building:** after the tests pass, `build-all.ps1 -SkipNpmCi` builds the two release EXEs once into `dist/windows-x64/`, and acceptance stages them with license notices into the release ZIP.

**After packaging,** acceptance verifies the ZIP contents, checks the extracted CLI’s embedded icon and Windows file/product versions, and smoke-tests the CLI and Example contract. The workflow verifies the report and SHA-256 hashes of both the release ZIP and `checksums.txt` before uploading the same candidate files.

| Output | Location or contents |
| --- | --- |
| Release ZIP | `orchestrator-tool-<version>-windows-x64.zip` in its own ignored candidate directory under `release/`. The ZIP contains both EXEs and license notices under `orchestrator-tool-<version>/`. |
| SHA-256 checksum | `checksums.txt` next to the release ZIP. |
| PASS/FAIL report | `report.json` and `summary.md` under `reports/release-acceptance/<run>/`, with tool versions, test outcomes, step durations and hashes when available. |
| Actions candidate artifact | Named `orchestrator-tool-release-acceptance-<short-sha>` (GitHub downloads it as `orchestrator-tool-release-acceptance-<short-sha>.zip`), containing the accepted ZIP and checksum. |
| Actions acceptance evidence | Separate `orchestrator-tool-acceptance-evidence-<run-id>-<run-attempt>` artifact. |

Acceptance does not test GUI interaction, external Tools or physical hardware, and does not create a tag or GitHub Release. Ordinary CI path-filtered skipped jobs are not passes; automated, fake Worker, actual Tool Simulation, GUI and Live hardware evidence remain separate.

## Documentation

- [Core README](docs/core/README.md)
- [CLI README](docs/cli/README.md)
- [CLI User Guide](docs/cli/USER_GUIDE.md)
- [Desktop README](docs/desktop/README.md)
- [Desktop User Guide](docs/desktop/USER_GUIDE.md)
- [Offline Help maintenance](docs/help/README.md)
- [Contributing Guide](docs/CONTRIBUTING.md)
- [Changelog](CHANGELOG.md)

### Engineering references

- [Repository architecture](docs/architecture/overview.md)
- [External Tool Boundary](docs/architecture/external-tool-boundary.md)
- [Testing Guidelines](docs/testing-guidelines.md)
- [Template Format](docs/contracts/template-schema.md)
- [Common Worker v3](docs/contracts/common-worker-v3-integration.md)
- [Example Package](docs/contracts/example-package.md)
- [Example Document](docs/contracts/example-document.md)
- [Example Components](docs/contracts/example-components.md)
- [Example Resources](docs/contracts/example-resources.md)
- [Scopes integration](docs/contracts/scopes-integration.md)
- [Wavegen integration](docs/contracts/wavegen-integration.md)
- [Electronic Load integration](docs/contracts/electronicload-integration.md)
- [Contracts directory](docs/contracts/), including the shared Common contracts.

The source of truth for machine fields, Template semantics, Worker lifecycle and Example data is the applicable contract, not a translated guide. CLI `--help` documents command arguments; `orchestrator-tool user-guide [--lang en|zh-TW]` opens the bundled bilingual CLI guide in the default browser without internet access. Desktop provides its own bilingual offline Help window.

## Contributing

Start with the [Contributing Guide](docs/CONTRIBUTING.md). Keep changes focused and review [AGENTS.md](AGENTS.md), [Testing Guidelines](docs/testing-guidelines.md), and the applicable [machine contracts](docs/contracts/) before opening a pull request. Preserve component and safety boundaries; do not claim simulation, CI or packaging checks as live-device verification. Live validation requires separate authorization and applicable external tool safety requirements.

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
