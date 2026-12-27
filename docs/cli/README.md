# Orchestrator Tool CLI

This is the engineering and command-reference README for `crates/orchestrator-tool-cli`. For a practical sequence of operations, use the [CLI User Guide](USER_GUIDE.md). For precise machine fields and lifecycle guarantees, use the [contracts](../contracts/); do not treat prose examples as replacements for the published schemas.

The `orchestrator-tool` binary (`orchestrator-tool.exe` on Windows) is an engineering and diagnostic interface over the shared Rust Core. It checks local tool configuration, executable status, external-tool manifests and selected Worker startup paths. It validates and runs saved Templates without modifying them. The root workspace package `orchestrator-tool-cli` uses Clap and depends directly on Core, not Desktop. Its entry point is `crates/orchestrator-tool-cli/src/main.rs`.

## Quick Navigation

- [Purpose and current scope](#purpose-and-current-scope)
- [Package and entry point](#package-and-entry-point)
- [Requirements](#requirements)
- [Development and build](#development-and-build)
- [Saved Template commands](#saved-template-commands)
- [Documentation set](#documentation-set)
- [Command reference](#command-reference)
- [Global options](#global-options)
- [Configuration](#configuration)
- [Tool diagnostics](#tool-diagnostics)
- [Worker diagnostics](#worker-diagnostics)
- [Diagnostic configuration and discovery details](#diagnostic-configuration-and-discovery-details)
- [Example engineering commands](#example-engineering-commands)
- [Output and exit behavior](#output-and-exit-behavior)
- [Automation and integration](#automation-and-integration)
- [Validation](#validation)
- [Troubleshooting](#troubleshooting)

## Purpose and current scope

The CLI supports tool diagnostics, Example operations and standalone Template runs. Core owns orchestration. Desktop provides the visual editor.

## Package and entry point

| Item | Value |
| --- | --- |
| Cargo package | `orchestrator-tool-cli` |
| Binary | `orchestrator-tool` |
| Parser | `crates/orchestrator-tool-cli/src/main.rs` (Clap) |
| Example / Help | `crates/orchestrator-tool-cli/src/example_cli.rs`, `crates/orchestrator-tool-cli/src/cli_help.rs` |
| Dependencies | Core directly, workspace `Cargo.lock`; no Tauri dependency |

## Requirements

- Source checkout: Rust stable with edition 2024 / locked dependencies, Cargo and a compatible platform toolchain. No Node/npm needed for the CLI itself.
- Windows distribution: extract the complete distribution (including offline Help and licenses). Configure the required external tool EXEs separately. No automatic discovery/install of tools.
- Example validation and ordinary diagnostics need no physical instrument. Manifest probe and Worker check launch configured executables; perform only against trusted Tool distributions. Worker check uses Simulation.

## Development and build

From the repository root:

```sh
cargo build --locked -p orchestrator-tool-cli
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- --version
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

To use the released CLI, invoke the arguments after `cargo run ... --` using `.\orchestrator-tool.exe` directly from the complete Windows distribution directory, without Cargo. The Cargo build and test commands require the source checkout.

Unit tests live with CLI source; `crates/orchestrator-tool-cli/tests/` contains argument, Example and custom fake Worker harness tests that require the CLI executable. Shared fixtures are in `tests/fixtures/`. Core tests own Core business logic. Select focused tests using the development commands above, then the applicable baseline. Default tests do not need hardware.

## Documentation set

- [CLI User Guide](USER_GUIDE.md): operator-facing procedures and troubleshooting.
- [Core README](../core/README.md): shared runtime ownership.
- [Repository architecture](../architecture/overview.md): component boundaries.
- [External Tool Boundary](../architecture/external-tool-boundary.md): external execution rules.
- [Example contracts](../contracts/): package, document, component and resource specifications.
- [Common Worker v3](../contracts/common-worker-v3-integration.md): shared Worker contract.
- [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md): ownership and validation rules.

## Command reference

Run `cargo run --locked -p orchestrator-tool-cli -- <command>` from the workspace, or use the built `orchestrator-tool` binary. With the executable on PATH, these generic shell examples also work in PowerShell; from the Windows distribution directory use `.\orchestrator-tool.exe`:

```sh
orchestrator-tool --help
orchestrator-tool --version
orchestrator-tool user-guide
orchestrator-tool user-guide --lang zh-TW
```

| Command | Behavior |
| --- | --- |
| `orchestrator-tool validate <TEMPLATE> [--json]` | Check a standalone Template |
| `orchestrator-tool run <TEMPLATE> --mode <MODE>` | Run and export a saved Template |
| `orchestrator-tool --help` / `--version` | Show command help or product version |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | Open the bundled offline CLI user guide in the default browser without internet access |
| `orchestrator-tool doctor [--json]` | Summarize configured external-tool executable availability |
| `orchestrator-tool tools list [--json]` | List registered tool IDs and executable path, source and status |
| `orchestrator-tool tools inspect <TOOL_ID> [--json]` | Inspect one tool; probe its manifest if the executable is available |
| `orchestrator-tool docs export <NEW_DIR>` | Export offline documentation, schemas and official Examples to a new directory |
| `orchestrator-tool tools worker-check meters [--json]` | Run the bounded Meters Worker simulation diagnostic |
| `orchestrator-tool tools worker-check powers [--json]` | Run the bounded Powers Worker simulation diagnostic |
| `orchestrator-tool tools worker-check electronicload [--json]` | Run the bounded Electronic Load Worker simulation diagnostic |
| `orchestrator-tool tools worker-check wavegen [--json]` | Run the bounded Wavegen Worker simulation diagnostic |
| `orchestrator-tool tools worker-check scopes [--json]` | Run the bounded Scopes acquisition query Worker simulation diagnostic |
| `orchestrator-tool tools worker-check serial [--json]` | Run the bounded Serial foreground OK loopback Worker simulation diagnostic |

## Diagnostic JSON

Use a saved Template and one trusted TOML file. This example assumes the Template references Serial. Check each result before issuing the next command.

```text
orchestrator-tool validate lab.json --mode simulation --json
orchestrator-tool --config tools.toml tools list --json
orchestrator-tool --config tools.toml doctor --json
orchestrator-tool --config tools.toml tools inspect serial --json
orchestrator-tool --config tools.toml tools worker-check serial --json
```

Each diagnostic accepts its own `--json`. The global `--config` can go before or after the command. Without it these four diagnostics start with empty settings. After parsing, expect one UTF-8 object and a newline on stdout, including on diagnostic failure. Capture stderr separately. Exit 0 means the command completed, 1 means failure, and 2 means usage error with no JSON guarantee. For these diagnostics and `validate --json`, a stdout precheck, write or flush failure detected by the CLI returns 1.

On Linux, if stdout is already closed before the process starts, the Rust runtime may attach `/dev/null` before the CLI checks it. As with an explicit redirect to `/dev/null`, writes can succeed and the command can exit 0 without delivering JSON. Require exit 0, one complete JSON object and all required status fields indicating success before proceeding. Treat missing, invalid, truncated or contradictory results as unconfirmed. Never retry automatically because output is missing or incomplete. The operation may already have finished.

All four return `error_stage` (null on completion) and `diagnostics` (array of strings, empty when there are no messages, nonempty on failure). Use fields and exit status for decisions. Messages may include reasons for rejecting an integration.

| Command | Result and interpretation |
| --- | --- |
| `tools list` | `tools` has one entry per registered ID. Match by `tool` (string). `executable_status` is `available`, `missing`, `not-file` or `not-configured`. `source` is `configured` or `not-configured`. `path` is the resolved string even for a missing file, null when unconfigured. Relative paths resolve against the TOML directory. |
| `doctor` | `version` and `application_dir` are strings, with null for an unavailable directory. `config_path` is the supplied string or null. Each entry in `tools` has only `tool` and `executable_status`. The four status keys in `summary` count the same entries, including zero counts. Neither inventory command starts a tool. Missing files allow exit 0. On failure `tools` and the doctor summary are null. |
| `tools inspect` | The list fields are at the top level. The input ID survives errors. Before file inspection completes the other three fields are null. A valid Manifest provides string `tool_version`, integer `manifest_schema_version` and integer `worker_protocol` only for exactly one declared Worker schema (otherwise null). All three are null without a valid Manifest. |
| `tools worker-check` | `tool` is the input string and `mode` is `simulation`. Boolean `passed` is true only on exit 0 after successful cleanup. Check failure messages for both operation and shutdown errors. |

| Inspect result | `manifest_status` | `compatible` | Exit |
| --- | --- | --- | --- |
| No available file / earlier error | `not-probed` | null | 0 / 1 |
| Failed probe or invalid Manifest | `error` | null | 1 |
| Valid Manifest | `success` | true only if Worker and applicable Wavegen or Electronic Load integration checks pass, otherwise false | 0 |

Failure stages are `tool` (invalid, unknown or unsupported ID), `context` (configuration or application directory), `inspection` (filesystem), `manifest` (inspect probe), `executable` (unavailable Worker executable) and `worker-check` (any failure inside the diagnostic, including its Manifest check and shutdown). `example inspect` still mixes Manifest JSON and diagnostics.

For all three validation scopes, `referenced_tools` lists distinct Tool ID strings in first-reference order across both branches and loop bodies, then background configurations. Unused declarations are excluded. Allow this extra field in strict readers. Require exit 0, `valid=true` and an array. `[]` means no references, null means validation failed, and an absent field indicates older or unexpected output. Stop automatic selection for the latter two. For each referenced tool require exit 0 at every check, `available`, `success`, `compatible=true` and `passed=true`. Ignore unrelated missing tools. Simulation diagnostics cannot guarantee workflow success or authorize Live.

## Saved Template commands

```text
validate <TEMPLATE> [--mode simulation|live] [--config PATH] [--json]
run <TEMPLATE> --mode simulation|live [--config PATH] [--output-dir DIR]
    [--format csv|xlsx|stream-csv] [--serial-bin] [--confirm-live CODE] [--json]
```

Run and Live validation that requires tool bindings default to `orchestrator.toml` in the user configuration directory under `io.github.tom758258.orchestrator-tool` (Windows roaming AppData). Only a missing default means empty configuration. Explicit configuration is always checked. Plain and Simulation validation otherwise need no configuration. Core handles all six tools according to their supported roles. CLI `simulation` selects Core `simulate`. The default output is CSV under a unique subdirectory of `./Results`. Background exports use Values Only for Scopes and Hex for Serial. Only background Serial RX permits extra BIN output.

Capture one complete UTF-8 JSON object from stdout and keep stderr separate. Check the exit code and required fields together. The [stdout limitations](#diagnostic-json) also apply to validation.

| Exit | Meaning |
| --- | --- |
| 0 | Validation passed or workflow, required cleanup and exports succeeded. Review dataset quality separately. |
| 1 | Validation, preparation, approval, workflow, cleanup or export failed. Failure takes precedence over stop. |
| 2 | Argument error before dispatch. JSON is not guaranteed. |
| 3 | Operator cancelled before startup or the run stopped cooperatively without a failure. |

- Validation returns `valid`, `scope` (`template`, `simulation`, `live`) and `diagnostics` (strings). A valid Live preview adds `live.targets` and `live.confirmation_code`. The SHA-256 code covers the parsed Template, referenced EXE paths, bindings, identities, warnings and Send File content digests in document order. It does not authenticate hardware. Run checks the saved settings again before capability and Manifest probes.
- Run returns `status` (`succeeded`, `failed`, `stopped`, `cancelled`), `workflow_status` (`not_started`, `succeeded`, `failed`, `stopped`), `mode` and absolute `output_dir` (null before creation). If only export fails, the overall status is `failed` and `workflow_status` remains `succeeded`. This includes errors committing a foreground row or writing background CSV during automatic shutdown after all root steps and background commands completed. A write error that interrupts a step, loop or explicit Worker OFF leaves the workflow `failed`. Do not automatically repeat the workflow.
- Before starting Workers for execution, Run probes the full paths for planned page CSV exports or `Results.xlsx` and any Scopes waveforms, metadata and screenshots in the run folder. Foreground streaming opens the actual CSV files and writes their headers. For background files, Run probes the longest potential filename. It counts captures across sources, uses the longer branch and the loop limit, and reserves the full counter width for unbounded loops. For `csv`, the probe includes the first available numeric suffix (such as `-1`) when a foreground page could take a background filename. A failed path probe returns 1 with stage `output` and `workflow_status=not_started`. Stream initialization errors use stage `stream`. A later part or collision suffix can cause the file prefix to be shortened. Dataset IDs stay unchanged.
- `pages[]` reports `name` and `committed_rows`. `backgrounds[]` reports dataset `id`, `background_id`, `tool`, `status`, `quality`, `rows` and `error`. `files[]` gives a relative `path`, written `rows` (null for native or unknown counts) and `complete`. Before reporting results, the CLI checks each file's identity and byte count against the writer's record or the file delivered by Scopes. Missing or replaced files are excluded. A truncated or extended file is partial with `rows: null`. If either half of a Scopes waveform and metadata pair fails verification, the other is partial too. These failures add an `export` error and return 1 without changing `workflow_status`. Partial results can include header-only files. Streaming retains counters and writes committed rows once.
- `cleanup[]` records instance, tool, optional output, failure and `off` evidence (`confirmed`, `unconfirmed`, `not_requested` or `simulated`). Powers can confirm OFF while cleanup fails because the instrument error queue could not be verified. Check both `off` and `failure`. An empty array makes no claim about equipment state.
- `errors[]` gives each failure its own `stage` and `message`. During and after execution, stages include `execution`, `stream`, `cleanup`, `shutdown` (Worker termination) and `export`. Missing collections are represented by empty arrays. If a background Worker reaches Ready but fails preparation, a subsequent shutdown failure gets its own `shutdown` entry alongside the original `execution` error.
- CLI Live holds an exclusive file lock in the per-user application local data directory through Worker shutdown. Desktop Live, discovery, identification and manual device operations use shared access. Contention fails immediately. Configuration selection and working directory do not change the lock.

## Global options

- **Arguments:** `--config <PATH>` is a global option accepted with the commands above. Use `orchestrator-tool <command> --help` for the current parser syntax.
- **Registry:** The built-in registry includes `meters`, `powers`, `scopes`, `serial`, `wavegen` and `electronicload`; registry membership does not imply that every diagnostic or workflow action is supported for every tool.
- **Language:** The language option `--lang` belongs to `user-guide` (default `en`, alternative `zh-TW`).
- **Configuration:** Global `--config` is read by diagnostics, `validate` and `run`, not consumed by every subcommand.
- **Worker diagnostics:** `worker-check` currently accepts only `meters`, `powers`, `scopes`, `serial`, `wavegen` and `electronicload`.

## Configuration

Without `--config`, diagnostic commands use an empty in-memory configuration, **not** an automatically discovered Desktop settings file. To inspect specific external EXEs, supply an existing TOML file:

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
scopes = "C:/Example/Scopes/scopes-tool.exe"
serial = "C:/Example/Serial/serial-tool.exe"
wavegen = "C:/Example/Wavegen/wavegen-tool.exe"
electronicload = "C:/Example/ElectronicLoad/electronicload-tool.exe"
```

The paths above are illustrative; use paths to your installed tools. Relative executable paths in the file are resolved relative to that file's directory. An unknown tool ID, missing configuration file or invalid TOML/configuration makes commands that load configuration fail. No executable search fallback is performed when a path is unconfigured.

## Tool diagnostics

From the distribution directory, the first two commands use empty defaults. The third uses the TOML file above as `tools.toml`; add the same global `--config .\tools.toml` option to doctor or tools list to inspect configured paths:

```powershell
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
.\orchestrator-tool.exe --config .\tools.toml tools inspect meters
```

| Status | Meaning |
| --- | --- |
| `available` | Configured path is a file; not proof of compatibility or successful launch |
| `missing` | Configured path does not exist |
| `not-file` | Path is not a regular file |
| `not-configured` | No path configured |
| `not-probed` | EXE unavailable, Manifest not probed |
| `incompatible` | Manifest or applicable adapter compatibility requirements are not met |

## Worker diagnostics

| Tool ID | Registry | worker-check |
| --- | --- | --- |
| `meters` | Yes | Yes |
| `powers` | Yes | Yes |
| `scopes` | Yes | Yes |
| `serial` | Yes | Yes |
| `wavegen` | Yes | Yes |
| `electronicload` | Yes | Yes |

From the distribution directory (first configure an available Meters EXE):

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check meters
```

`worker-check` requires a configured, available executable, performs a bounded simulation Worker check, and returns failure for an unsupported ID or unsuccessful check. A successful simulation diagnostic is **not** evidence of Live hardware operation. A successful diagnostic returns 0; an unsupported tool ID, Worker failure or configuration error returns 1.

### Worker check phases

| Duration | Applies to |
| --- | --- |
| 10 s startup | Waiting for Worker startup / Ready validation after compatible manifest is obtained. |
| 10 s operation | Adapter-specific operation timeout; a diagnostic may perform multiple operations. |
| 5 s shutdown | Bounded Worker shutdown attempt after operation result. |

These are diagnostic constants passed to the six adapters, not user-configurable flags or a single elapsed-time limit. Manifest probes and other setup/cleanup can add time. Each check runs the adapter's selected Simulation operation, validates results and attempts shutdown on operation failure; it is not a general action coverage or Live acceptance test.

- Meters uses run-bound single measurement configuration.
- Powers checks Simulation Worker status and correlated read-status Job, then shutdown.
- Wavegen checks identify/status with per-command context.
- Scopes verifies the simulated model and mode, then queries acquisition settings.
- Serial runs a foreground UART 115200 loopback-v1 Query and checks both TX and RX for the two bytes 4F 4B. A read timeout fails the check.
- Electronic Load checks simulated device operation and cleanup.
- An HTTP ACK does not alone prove a completed Job, and a successful process exit does not establish safe Live output. Do not issue a second request simply because terminal evidence is missing.

## Diagnostic configuration and discovery details

`doctor` summarizes filesystem availability across registered IDs; `tools list` shows configured source and path. `tools inspect <TOOL_ID>` additionally prints Manifest identity/version, schema, Worker protocol versions and compatibility when available. A missing executable is not-probed rather than a failing probe. An actual probe uses the configured path and Manifest output, not a shell lookup or communication to a physical resource. For Wavegen/Electronic Load the adapter also checks required integration commands and offline capability.

| Setting / option | Purpose and boundary |
| --- | --- |
| `--config <PATH>` | Select a TOML file before or after the command. Diagnostics default to empty settings. |
| `[tools]` | Map of supported Tool IDs to EXE path strings; unknown keys rejected. |
| Absolute path | Used as configured (Windows example uses forward slash). |
| Relative path | Resolved from the configuration file's directory, not invocation working directory. |
| Missing/invalid file | Diagnostic fails on configuration load; no implicit fallback. |

See [Common Worker v3 integration](../contracts/common-worker-v3-integration.md) for Manifest schema 2 vs runtime HTTP/JSONL schema 3, Job/Ready evidence and shutdown responsibilities.

## Example engineering commands

These commands operate on the source directory or package, not on hardware.
See [Example Package](../contracts/example-package.md), [Document](../contracts/example-document.md),
[Components](../contracts/example-components.md) and [Resources](../contracts/example-resources.md)
for the wire contract.

| Command | Behavior |
| --- | --- |
| `example init <DESTINATION> --id <ID> --title <TITLE> [--template <PATH>] [--import-resources]` | Initialize a new directory; explicitly approve local dependency copying |
| `example validate <SOURCE> [--strict] [--json]` | Validate directory/archive; JSON includes valid and diagnostics |
| `example pack <SOURCE> <DESTINATION> [--strict] [--overwrite]` | Validate and write a ZIP; explicit overwrite only |
| `example unpack <SOURCE> <DESTINATION>` | Validate and extract into a new directory |
| `example inspect <SOURCE>` | Display manifest and Normal diagnostics |
| `example extract-template <SOURCE> <DESTINATION>` | Write new standalone Template with permanent resources |
| `example export-html <SOURCE> <DESTINATION> [--overwrite]` | Export one offline HTML document |

- **Validation modes:** `--strict` applies to validate and pack; Normal is the default. Strict treats well-formed unresolved teaching references as errors; unused files warn in both modes. Invalid structure and unsafe resources fail both modes.
- **Initialization:** `--import-resources` requires `--template` on init; the source must be a standalone Template.
- **New destinations:** Unpack and extract-template write to new destinations, without overwrite flags.
- **Packing:** Pack validates the staged archive before publication and requires explicit `--overwrite` to replace an existing file.
- **HTML export:** For export-html, `--overwrite` only permits replacing a recognized HTML document or an empty/whitespace-only placeholder; non-HTML files (including an Example archive renamed to .html), unsafe destinations, files inside the Example source directory and the source/saved Example archive are protected. Choose a separate HTML destination.

From the extracted Windows distribution directory (the directory, ZIP and HTML destinations do not already exist):

```powershell
.\orchestrator-tool.exe example init demo-example --id demo --title "Demo"
.\orchestrator-tool.exe example validate demo-example --json
.\orchestrator-tool.exe example pack demo-example demo-example.example
.\orchestrator-tool.exe example inspect demo-example.example
.\orchestrator-tool.exe example export-html demo-example demo-example.html
```

For official Examples, complete the content and apply Strict validation as specified by [Example Package](../contracts/example-package.md).

Exit status is 0 on success (Normal warnings are allowed), 1 for validation or
I/O failure, and Clap's usage error status for invalid arguments. There is no
Example Run or visual editor in the CLI. Validate does not prove availability
of external Tool executables, Simulation success or hardware communication.

## Output and exit behavior

- **Tool status:** `doctor` and `tools list` report `available`, `missing`, `not-file` or `not-configured` status; `doctor` shows `[OK]` for available entries. Those commands do not turn an unavailable external tool into a command failure by themselves.
- **Manifest:** `tools inspect` reports `not-probed` when its executable is unavailable; otherwise it invokes the configured tool to inspect the manifest and compatibility. A manifest probe failure produces a failing exit status.
- **Compatibility:** Electronic Load and Wavegen inspections also check required adapter commands and offline Capability, reporting incompatible with a reason when those requirements fail. A successful manifest probe exits 0 even when compatibility is reported as incompatible; not-probed also exits 0.
- **Exit code:** Unknown/invalid tool IDs, configuration errors and manifest probe failures return 1; Clap argument usage errors return 2.

`example validate --json` provides structured validation diagnostic objects: each entry in `diagnostics` includes `severity` (`error` or `warning`), `code`, `location` and `message`. Tool JSON diagnostics are strings.

## Automation and integration

Use process exit status, not translated or display text, to decide whether a command completed as defined. For diagnostics a zero exit does not imply every tool is available or compatible. For Example validation, combine the exit status with the fields from `example validate --json`. A validation failure (including unreadable source) returns `valid: false` and `diagnostics` with exit 1; parser usage errors occur before dispatch and do not promise this JSON shape. `example inspect` produces manifest JSON plus diagnostics, not a single machine document.

In Windows PowerShell from extracted distribution, for an existing Example input:

```powershell
$result = .\orchestrator-tool.exe example validate demo-example --json
$code = $LASTEXITCODE
if ($code -eq 0) { $result | ConvertFrom-Json }
```

This demonstrates command exit handling; validation is not execution and cannot establish tool/device availability. For an invalid Example inspect stderr and diagnostics, if produced. CLI help and version show the current parser/product metadata.

## Validation

From repository root, select the relevant package or named integration test:

```sh
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -p orchestrator-tool-cli -- example --help
```

Apply [Testing Guidelines](../testing-guidelines.md). Ordinary CLI tests include fake Worker fixtures; real external Tool Simulation, Windows release packaging and Live hardware verification are separate evidence.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Configuration load error | Check explicit path, TOML, known Tool IDs and relative path base. |
| Executable missing/not-file/not-configured | Use tools list and correct [tools] in the chosen config. |
| Executable exists but cannot launch / probe error | Check file validity, permissions, manifest identity/schema and stderr. |
| Manifest incompatible | Check Worker v3-only and required tool adapter commands, not just product version. |
| Unsupported Worker check | Select a built-in ID from `tools list`. |
| Worker timeout | Inspect startup/operation/shutdown diagnostic separately; verify tool state before retry. |
| Example invalid/Strict failure | Review diagnostics, resource paths, references and Normal/Strict difference. |
| Destination exists / HTML overwrite rejected | Use a new destination or documented overwrite only; never replace arbitrary non-HTML with HTML. |
| CLI differs from Desktop | Compare the chosen TOML with saved settings. Diagnostics require explicit --config. |
