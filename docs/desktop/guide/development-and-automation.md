# Development & Automation

<!-- help-source -->

## Get matching documents

Open PowerShell beside the bundled CLI. Choose a new directory in an existing writable folder. No browser, network or instruments are required. On Linux use `./orchestrator-tool`.

```powershell
.\orchestrator-tool.exe docs export --help
.\orchestrator-tool.exe docs export .\kit
```

Open `kit/README.md` and `kit/docs/agent-guide.md`. If export fails, keep existing data, check the error and retry with a new path. Even empty directories are protected.

- In `kit/docs/contracts/template-schema.md`, Tool fields and Workflow steps cover settings, actions, results and step shapes for meters, powers, scopes, serial, wavegen and electronicload.
- Find Templates and packable language editions in `kit/examples/README.md`. See `kit/docs/contracts/example-package.md` for lesson rules and the adjacent `schemas/` for both Example schemas.
- See `kit/docs/cli/README.md` for exit codes and JSON summaries. Open the offline guide with `orchestrator-tool user-guide --lang en`.

## Check a Template and a lesson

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
