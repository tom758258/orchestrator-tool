# Orchestrator Tool CLI

[CLI User Guide](USER_GUIDE.md) | [Core](../core/README.md) | [Project README](../../README.md)
The `orchestrator-tool` binary (`orchestrator-tool.exe` on Windows) is an engineering and diagnostic interface over the shared Rust Core. It checks local tool configuration, executable status, external-tool manifests and selected Worker startup paths. The CLI does **not** edit or execute workflow Templates.

## Commands

| Command | Behavior |
| --- | --- |
| `orchestrator-tool --help` / `--version` | Show command help or product version |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | Open the bundled offline CLI user guide in the default browser |
| `orchestrator-tool doctor` | Summarize configured external-tool executable availability |
| `orchestrator-tool tools list` | List registered tool IDs and executable path, source and status |
| `orchestrator-tool tools inspect <TOOL_ID>` | Inspect one tool; probe its manifest if the executable is available |
| `orchestrator-tool tools worker-check meters` | Run the bounded Meters Worker simulation diagnostic |
| `orchestrator-tool tools worker-check powers` | Run the bounded Powers Worker simulation diagnostic |
| `orchestrator-tool tools worker-check electronicload` | Run the bounded Electronic Load Worker simulation diagnostic |
| `orchestrator-tool tools worker-check wavegen` | Run the bounded Wavegen Worker simulation diagnostic |

`--config <PATH>` is a global option accepted with the commands above. Use `orchestrator-tool <command> --help` for the current parser syntax. The built-in registry includes `meters`, `powers`, `scopes`, `serial`, `wavegen` and `electronicload`; registry membership does not imply that every diagnostic or workflow action is supported for every tool. In particular, `worker-check` currently accepts only `meters`, `powers`, `wavegen` and `electronicload`.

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

Exit status is 0 on success (Normal warnings are allowed), 1 for validation or
I/O failure, and Clap's usage error status for invalid arguments. There is no
Example Run or visual editor in the CLI. Validate does not prove availability
of external Tool executables, Simulation success or hardware communication.

## Configuration

Without `--config`, the CLI uses an empty in-memory configuration, **not** an automatically discovered Desktop settings file. To inspect specific external EXEs, supply an existing TOML file:

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
```

The paths above are illustrative; use paths to your installed tools. Relative executable paths in the file are resolved relative to that file's directory. An unknown tool ID or invalid configuration fails validation. No executable search fallback is performed when a path is unconfigured.

## Status and exit behavior

`doctor` and `tools list` report `available`, `missing`, `not-file` or `not-configured` status; `doctor` shows `[OK]` for available entries. Those commands do not turn an unavailable external tool into a command failure by themselves. `tools inspect` reports `not-probed` when its executable is unavailable; otherwise it invokes the configured tool to inspect the manifest and compatibility. A manifest probe failure produces a failing exit status. Electronic Load and Wavegen inspections also check required adapter commands and offline Capability, reporting incompatible with a reason when those requirements fail.

`worker-check` requires a configured, available executable, performs a bounded simulation Worker check, and returns failure for an unsupported ID or unsuccessful check. A successful simulation diagnostic is **not** evidence of Live hardware operation. Tool diagnostics remain human-readable. Only `example validate` provides a JSON output flag.

## Development and references

The `orchestrator-tool-cli` workspace package builds the binary from `crates/orchestrator-tool-cli/src/main.rs`. Run these commands from the repository root. Its integration tests include Example and fake Worker checks that require the CLI binary.

```sh
cargo build --locked -p orchestrator-tool-cli
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -- --help
cargo run --locked -- doctor
cargo run --locked -- tools list
```

For practical PowerShell steps and troubleshooting see the [CLI User Guide](USER_GUIDE.md). For Core/module ownership see [Core README](../core/README.md); for external execution rules see [External Tool Boundary](../architecture/external-tool-boundary.md). Follow [AGENTS.md](../../AGENTS.md) and [Testing Guidelines](../testing-guidelines.md) when modifying code.
