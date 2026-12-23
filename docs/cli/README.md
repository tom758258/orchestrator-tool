# Orchestrator Tool CLI

This is the engineering and command-reference README for `crates/orchestrator-tool-cli`. For a practical sequence of operations, use the [CLI User Guide](USER_GUIDE.md). For precise machine fields and lifecycle guarantees, use the [contracts](../contracts/); do not treat prose examples as replacements for the published schemas.

The `orchestrator-tool` binary (`orchestrator-tool.exe` on Windows) is an engineering and diagnostic interface over the shared Rust Core. It checks local tool configuration, executable status, external-tool manifests and selected Worker startup paths. The CLI does **not** edit or execute workflow Templates. The root workspace package `orchestrator-tool-cli` uses Clap and depends directly on Core, not Desktop. Its entry point is `crates/orchestrator-tool-cli/src/main.rs`.

## Development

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

## Documentation and integration

- [CLI User Guide](USER_GUIDE.md): operator-facing procedures and troubleshooting.
- [Core README](../core/README.md): shared runtime ownership.
- [Repository architecture](../architecture/overview.md): component boundaries.
- [External Tool Boundary](../architecture/external-tool-boundary.md): external execution rules.
- [Example contracts](../contracts/): package, document, component and resource specifications.
- [Common Worker v3](../contracts/common-worker-v3-integration.md): shared Worker contract.
- [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md): ownership and validation rules.

## CLI usage

Run `cargo run --locked -p orchestrator-tool-cli -- <command>` from the workspace, or use the built `orchestrator-tool` binary. With the executable on PATH, these generic shell examples also work in PowerShell; from the Windows distribution directory use `.\orchestrator-tool.exe`:

```sh
orchestrator-tool --help
orchestrator-tool --version
orchestrator-tool user-guide
orchestrator-tool user-guide --lang zh-TW
```

| Command | Behavior |
| --- | --- |
| `orchestrator-tool --help` / `--version` | Show command help or product version |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | Open the bundled offline CLI user guide in the default browser without internet access |
| `orchestrator-tool doctor` | Summarize configured external-tool executable availability |
| `orchestrator-tool tools list` | List registered tool IDs and executable path, source and status |
| `orchestrator-tool tools inspect <TOOL_ID>` | Inspect one tool; probe its manifest if the executable is available |
| `orchestrator-tool tools worker-check meters` | Run the bounded Meters Worker simulation diagnostic |
| `orchestrator-tool tools worker-check powers` | Run the bounded Powers Worker simulation diagnostic |
| `orchestrator-tool tools worker-check electronicload` | Run the bounded Electronic Load Worker simulation diagnostic |
| `orchestrator-tool tools worker-check wavegen` | Run the bounded Wavegen Worker simulation diagnostic |

- **Arguments:** `--config <PATH>` is a global option accepted with the commands above. Use `orchestrator-tool <command> --help` for the current parser syntax.
- **Registry:** The built-in registry includes `meters`, `powers`, `scopes`, `serial`, `wavegen` and `electronicload`; registry membership does not imply that every diagnostic or workflow action is supported for every tool.
- **Language:** The language option `--lang` belongs to `user-guide` (default `en`, alternative `zh-TW`).
- **Configuration:** Global `--config` is read by diagnostic commands, not consumed by every subcommand.
- **Worker diagnostics:** `worker-check` currently accepts only `meters`, `powers`, `wavegen` and `electronicload`.

## Configuration

Without `--config`, the CLI uses an empty in-memory configuration, **not** an automatically discovered Desktop settings file. To inspect specific external EXEs, supply an existing TOML file:

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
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
| `scopes` | Yes | — |
| `serial` | Yes | — |
| `wavegen` | Yes | Yes |
| `electronicload` | Yes | Yes |

From the distribution directory (first configure an available Meters EXE):

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check meters
```

`worker-check` requires a configured, available executable, performs a bounded simulation Worker check, and returns failure for an unsupported ID or unsuccessful check. A successful simulation diagnostic is **not** evidence of Live hardware operation. A successful diagnostic returns 0; an unsupported tool ID, Worker failure or configuration error returns 1. Ordinary Tool diagnostics are human-readable, not a stable machine interface. Only `example validate` offers a JSON output flag (`example inspect` displays manifest JSON plus diagnostics, not a single JSON output contract).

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
