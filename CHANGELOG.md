# Changelog

## 1.1.0

### CLI Workflow Execution

- Validate saved Templates and run them in Simulation or explicitly authorized Live mode through the shared Core.
- Preview Live targets and approve execution interactively or with a confirmation code. CLI and Desktop coordinate access under the same user account.
- Stop workflows cooperatively with Ctrl+C and export results to separate run directories as CSV, XLSX, or streaming CSV, with optional Serial background RX BIN files.
- Inspect JSON run summaries for Workflow status, cleanup and export errors, and partial files.

### Diagnostics and Automation

- Worker Simulation diagnostics now cover all six supported Tools, including Scopes and Serial.
- Request JSON output from `doctor`, `tools list`, `tools inspect`, and `tools worker-check`.
- View referenced Tool IDs in validation JSON and report detected JSON output failures as command failures.

### Offline Authoring and Help

- Export offline guides, contracts, schemas, 43 shared Templates, and 86 editable Example editions in English and Traditional Chinese with `docs export`.
- Updated bilingual CLI and Desktop Help.

### Windows Distribution

- The Windows CLI uses the Desktop icon and includes Cargo-derived file and product version resources.

## 1.0.0

First stable release of Orchestrator Tool.

### Core and Workflow

- Reusable Templates with Tool Setup, ordered Workflows, multiple Tool Instances,
  and optional chart definitions.
- Visual workflow authoring, validation, and execution with Tool Actions,
  expressions, conditions, loops, Output Pages, and string, byte, and array
  processing.
- Simulation and explicitly authorized Live execution, with run progress and
  cooperative stopping.

### External Tool Integration

- Integrates independent Meters, Powers, Scopes, Serial, Wavegen, and Electronic
  Load tools through supported Common Worker v3 contracts.
- Meters foreground measurements; Powers foreground output control and
  measurements; Scopes foreground configuration, measurement and capture;
  Serial foreground send, send-file, receive and query; Wavegen foreground
  signal generation, configuration and readback; Electronic Load foreground
  load configuration, input control and measurements.
- Tool-instance configuration, external executable discovery/configuration,
  compatibility checks, simulation model selection, and Live resource setup
  within the supported integration scope.

### Background Acquisition and Results

- Supported Meters, Scopes, and Serial background streaming and capture, supported
  foreground/background interaction, and optional data buffers within
  tool-specific limits (background commands are limited to Meters Software
  Simple and Serial Send/Send File).
- Committed results, Output Pages, statistics, charts, CSV/XLSX export,
  supported streaming CSV recording, Serial background BIN export, and export
  of available partial results from unsuccessful or incomplete runs.

### Desktop and Diagnostics

- Windows-first Tauri 2 Desktop workflow editor and runner, with English and
  Traditional Chinese UI and System, Light, and Dark themes.
- Engineering CLI for configuration, tool and Worker diagnostics, and Example
  package operations.
- Run validation, tool-specific preflight, error reporting, cooperative Stop,
  and supported run-owned output/input safety cleanup.

### Example Library and Help

- 43 built-in teaching Examples (34 single-instrument and 9 multi-instrument),
  each in English and Traditional Chinese, with Example browsing, authoring,
  package resources and offline HTML export.
- English and Traditional Chinese documentation and offline Desktop/CLI Help.

### Distribution and Supported Scope

- Windows x64 portable ZIP containing standalone Desktop and CLI executables,
  MIT license and third-party notices; versioned archive, SHA-256 checksum
  and hardware-free release acceptance.
- External tools are installed separately and must satisfy the applicable
  compatibility and operation requirements. Background acquisition is limited
  to supported Meters, Scopes and Serial operations; Live requires explicit
  resource configuration and authorization.
- Desktop requires the system Microsoft Edge WebView2 Runtime. The CLI is
  an engineering interface, not a Workflow runner. Results are session-local
  with explicit export, rather than a persistent run-history database.
- Simulation and release acceptance do not establish physical instrument
  compatibility or safety.
