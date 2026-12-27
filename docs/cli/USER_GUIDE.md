# Orchestrator Tool CLI User Guide

Use the CLI to check tools, validate and run saved Templates, and export results. Edit workflows in Desktop.

## Choose Your Interface

The Windows release contains two EXEs:

| Program | Purpose |
| --- | --- |
| `orchestrator-tool.exe` | Use the CLI for diagnostics, validation and runs of saved Templates. |
| `Orchestrator Tool.exe` | Desktop: Workflow authoring, Simulation/Live runs and result export. |

This guide covers the CLI; use **Help** in the upper-right corner of `Orchestrator Tool.exe` for Desktop operation.

## Open the Offline User Guide

```powershell
.\orchestrator-tool.exe user-guide
.\orchestrator-tool.exe user-guide --lang en
.\orchestrator-tool.exe user-guide --lang zh-TW
```

The default language is English. The guide opens offline in your system browser; Desktop and instruments are not required.

## 1. Open the CLI

For a Windows release, open PowerShell in the folder containing `orchestrator-tool.exe`:

```powershell
.\orchestrator-tool.exe --help
.\orchestrator-tool.exe --version
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
```

If the executable is on `PATH`, use `orchestrator-tool` without `.\`. In a development checkout, the equivalent entry point is `cargo run --locked -- <arguments>` from the repository root.

`doctor` summarizes external executable availability; `tools list` shows each registered tool's resolved status and path. Neither starts a workflow or verifies physical instrument communication.

### Common commands

| Command | Purpose |
| --- | --- |
| --help / --version | Command syntax and version |
| doctor | Environment and external EXE status |
| docs export | Export offline authoring documents and official Examples |
| tools list | Tool list and configured paths |
| tools inspect | Tool identity and compatibility checks |
| tools worker-check | Supported Worker simulation diagnostics (Meters, Powers, Scopes, Serial, Wavegen, Electronic Load) |
| validate | Check a saved Template without starting tools |
| run | Run a saved Template in Simulation or Live and export results |

## 2. Run a saved Template

Save the Template as a standalone JSON file in Desktop. Save the tool paths and Live Resources you intend to use. For a packaged Example, first use `example extract-template` as shown below. The CLI reads the file without changing it. Unsaved drafts and Last Run stay in Desktop. The CLI accepts saved chart definitions but does not draw charts.

```powershell
.\orchestrator-tool.exe validate .\test.json
.\orchestrator-tool.exe validate .\test.json --mode simulation --json
.\orchestrator-tool.exe run .\test.json --mode simulation
.\orchestrator-tool.exe run .\test.json --mode simulation --format xlsx --output-dir .\Results --json
.\orchestrator-tool.exe --config .\lab.toml run .\test.json --mode simulation --format stream-csv
```

- `validate` checks the Template without starting external programs. Simulation also checks Wavegen channels and Serial Send File dependencies. Live checks local files and saved targets. Run repeats the checks and verifies the required tools. Always specify `--mode simulation` or `--mode live` for Run.
- Run uses Desktop's saved configuration by default. Live validation reads it only when the Template references tools. A missing default file permits workflows without tools. Repair a damaged file in Desktop. An explicit `--config` selects only that file. Relative Template, configuration and output paths start in the calling directory. Relative EXE paths start beside the TOML file. Serial Send File needs an absolute local file path.
- Each run gets a new folder under `Results` or the chosen `--output-dir`. The default `csv` writes a file per foreground page. `xlsx` puts pages in one workbook. Background datasets have separate files. `stream-csv` writes CSV during the run. Add `--serial-bin` for raw Serial background RX bytes. Scopes captures and screenshots keep their native formats. A missing or empty waveform CSV, metadata file or screenshot fails the step.
- For long template names on Linux, the generated streaming folder name may be shortened to fit the byte limit. The template and page names stay unchanged.
- Before starting Workers for execution, Run checks the planned foreground, background and Scopes output paths. If a foreground and background CSV share a name, the check allows room for the number added to the background filename. If a path is too long, choose a shorter output folder path. For a long background filename, shorten the Background ID to leave room for the capture number. Check the final summary for the actual filenames.
- Wait for the final summary before moving or editing result files. If a file disappears, is replaced or changes size, the CLI reports an export failure.
- Press Ctrl+C to request a stop, then wait for device cleanup and the final summary. Check the listed files, committed rows and dataset quality. A Powers OFF confirmation can accompany a cleanup error. Check the error before continuing. Stopped or failed runs can leave partial results. If the workflow finished but export or a background CSV write failed during automatic shutdown, preserve the results and check the destination. Never automatically repeat Live.

### Review Live before starting

```powershell
.\orchestrator-tool.exe validate .\test.json --mode live
.\orchestrator-tool.exe run .\test.json --mode live --output-dir .\Results
```

Check each target, backend, saved identity, warning and the wiring. Type `YES` to approve in a terminal. Enter cancels. For automation, review the workflow and Live validation separately, then supply the approved code with `--confirm-live`. Never have a script generate and accept a new code automatically. A changed workflow, referenced target, tool path or Send File content requires review. The code cannot verify the physical device or prevent subsequent file changes.

```powershell
$result = .\orchestrator-tool.exe run .\test.json --mode live --confirm-live $approvedCode --json
$exitCode = $LASTEXITCODE
$result | ConvertFrom-Json
```

Read stdout and stderr separately throughout the run. The CLI writes the Live prompt to stderr. As steps finish, it reports step and committed row counts on stderr at most once every 250 ms. A long step may produce no updates. If stderr falls behind, the CLI may skip progress, Show Message text and Worker diagnostics so stopping and safety cleanup can continue. Check the final stdout summary and exit code. If the summary cannot be written, the CLI exits with a failure. Check the equipment and results before repeating any Live actions.

If Live is busy, wait for the other CLI run or Desktop device operation to finish. This guard covers cooperating versions on the same account, including runs with different tools or configuration files. Check for other accounts, older versions and standalone tools yourself. Simulation and validation remain available.

## 3. Point the CLI to tool executables

| Tool | EXE to select |
| --- | --- |
| Meters | meters-tool.exe |
| Powers | powers-tool.exe |
| Scopes | scopes-tool.exe |
| Serial | serial-tool.exe |
| Wavegen | wavegen-tool.exe |
| Electronic Load | electronicload-tool.exe |

Select the CLI/Worker, not the Desktop EXE with spaces in its name, WebUI Launcher, or private Host. Extract Meters, Powers and Scopes onedir packages completely and retain the adjacent `_internal` directory and other files. Serial's Windows package instead contains two standalone EXEs. Use the Wavegen CLI installed with the external tool. Run `tools inspect wavegen` to verify the command table and offline capabilities. Worker Check uses simulated 33512B identity and channel status.

Without a `--config` option, diagnostic commands use an empty configuration. Create a TOML file if you want to check installed tools, for example `orchestrator.toml`:

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
```

Replace the example paths with actual installed EXEs. Run:

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml doctor
.\orchestrator-tool.exe --config .\orchestrator.toml tools list
```

A diagnostic command does not automatically inherit the Desktop's saved EXE paths. A missing or unconfigured EXE is reported as a status; `doctor` and `tools list` can still complete successfully.

## 4. Inspect a tool

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools inspect meters
```

If the configured EXE exists, inspection runs a manifest probe and reports its Worker compatibility information. If not, the manifest is `not-probed`. Inspecting an EXE is not a hardware Live test.

## 5. Check a supported Worker

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check meters
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check powers
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check electronicload
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check wavegen
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check scopes
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check serial
```

These checks launch the configured external executable in a bounded Worker simulation diagnostic. They require that the relevant tool is installed and configured. Scopes reads acquisition settings. Serial checks both bytes of OK in each direction using foreground loopback-v1. Both require a successful job and shutdown. Use `run` to test the full workflow. Do not interpret a passed Worker simulation as physical device verification.

### Check the tools a Template references

If lab.json references Serial, use the same tools.toml throughout and check each result before continuing.

```powershell
.\orchestrator-tool.exe validate lab.json --mode simulation --json
.\orchestrator-tool.exe --config tools.toml tools list --json
.\orchestrator-tool.exe --config tools.toml doctor --json
.\orchestrator-tool.exe --config tools.toml tools inspect serial --json
.\orchestrator-tool.exe --config tools.toml tools worker-check serial --json
```

Capture stdout, stderr and exit code separately. The CLI returns 1 if it detects a stdout precheck, write or flush failure. On Linux, if stdout was closed before startup, Rust may reopen it as `/dev/null`. As with an intentional redirect to `/dev/null`, you may get exit 0 without any JSON. Proceed only with exit 0, one complete JSON object and the required status fields confirming success. Missing or incomplete output leaves the outcome unknown. Do not retry automatically.

Require successful validation and a `referenced_tools` array. `[]` means no references. Stop on null or a missing field. Check only referenced IDs. Doctor gives an overview and exit 0 alone cannot establish compatibility. Require 0 at every step and check `available`, `manifest_status="success"`, `compatible=true` and `passed=true`. Successful Simulation gives no Live safety assurance or authorization.

## 6. Common problems and limits

| Symptom | What to check |
| --- | --- |
| `not-configured` | Supply `--config` with a TOML `[tools]` entry; a diagnostic command does not load Desktop settings automatically |
| `missing` or `not-file` | Correct the configured EXE path or point it to a regular file |
| Manifest `not-probed` | The EXE was not available; fix its status before inspecting the manifest |
| Manifest probe or Worker check fails | Confirm the external tool is executable and that its manifest/Worker behavior matches the supported contract |
| `worker check is not supported` | Only `meters`, `powers`, `scopes`, `serial`, `wavegen` and `electronicload` are accepted |
| Invalid configuration or Tool ID | Check TOML syntax, registered IDs and the command spelling |

See the CLI README and `--help` for complete syntax and exit behavior.

## 7. Prepare an Example package

The engineering commands below create and validate Example source directories and portable `.example` archives. They do not run a Workflow or start a Tool.

```powershell
orchestrator-tool example init .\demo --id demo --title "Demo"
orchestrator-tool example validate .\demo --strict --json
orchestrator-tool example pack .\demo .\demo.example --strict
orchestrator-tool example inspect .\demo.example
orchestrator-tool example unpack .\demo.example .\unpacked
orchestrator-tool example extract-template .\demo.example .\template.json
orchestrator-tool example export-html .\demo.example .\demo.html
```

Edit the source JSON according to the Example contracts. Add `--template <PATH>` to `init` to start from an existing standalone Template. If Serial Send File dependencies are found, the command lists them and requires `--import-resources` before copying. The resulting Example owns its copied files; changes to the originals do not update them.

Normal validation warns about deleted teaching references; `--strict` rejects them. Missing required assets, invalid structures and unsafe packages fail both modes. Among Example commands, only `example validate` supports `--json`. A valid package does not prove Simulation or Live execution. Pack requires a new destination unless `--overwrite` is explicit; unpack and extract-template require new destinations. Extracted Template resources are placed beside the new JSON in a unique permanent directory, not in a temporary workspace.

HTML export writes one offline reading document from a source directory or package. It includes visible content and embedded drawings and images. It lists attachment paths relative to the package without embedding execution files. Choose a destination outside the source directory and separate from the input package. Use `--overwrite` only to replace an existing HTML file; an Example package or other non-HTML file (including XML, SVG and comment-only files) is rejected and left intact.

## 8. Development & Automation

### Get matching documents

Open PowerShell beside the bundled CLI. Choose a new directory in an existing writable folder. No browser, network or instruments are required. On Linux use `./orchestrator-tool`.

```powershell
.\orchestrator-tool.exe docs export --help
.\orchestrator-tool.exe docs export .\kit
```

Open `kit/README.md` and `kit/docs/agent-guide.md`. If export fails, keep existing data, check the error and retry with a new path. Even empty directories are protected.

- In `kit/docs/contracts/template-schema.md`, Tool fields and Workflow steps cover settings, actions, results and step shapes for meters, powers, scopes, serial, wavegen and electronicload.
- Find Templates and packable language editions in `kit/examples/README.md`. See `kit/docs/contracts/example-package.md` for lesson rules and the adjacent `schemas/` for both Example schemas.
- See `kit/docs/cli/README.md` for exit codes and JSON summaries. Open the offline guide with `orchestrator-tool user-guide --lang en`.

### Check a Template and a lesson

Copy the Serial loopback Template, then validate and pack one language edition. Copy the entire language directory before editing a lesson.

```powershell
Copy-Item .\kit\examples\templates\serial-01-text-loopback\template.json .\lab.json
.\orchestrator-tool.exe validate .\lab.json --json
.\orchestrator-tool.exe validate .\lab.json --mode simulation --json
$lesson = ".\kit\examples\packages\serial-01-text-loopback\en"
.\orchestrator-tool.exe example validate $lesson --strict --json
.\orchestrator-tool.exe example pack $lesson .\lab.example --strict
.\orchestrator-tool.exe example validate .\lab.example --strict --json
```

Check for exit code 0 at every step and `valid` true on validation. Once the Serial tool and local TOML are ready, use Simulation to inspect the actual reply and exported files. Never self-authorize Live.

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check serial
.\orchestrator-tool.exe --config .\tools.toml run .\lab.json --mode simulation --output-dir Results --json
```
