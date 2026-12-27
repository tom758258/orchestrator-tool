# Orchestrator Tool Desktop User Guide

Start here if you are new to Orchestrator Tool. Learn to prepare external tools, build reusable workflows, run them and inspect or export results. You do not need to know the internal architecture.

<!-- help-navigation -->

## Choose Your Interface

The Windows release provides two user-facing executables:

| Program | Purpose |
| --- | --- |
| `orchestrator-tool.exe` | Use the CLI for diagnostics and to validate, run and export results from saved Templates. |
| `Orchestrator Tool.exe` | Desktop: author and run Workflows; inspect and export results. |

- Desktop: open `Orchestrator Tool.exe` directly; no CLI launch is needed. Select **Help** in the upper-right corner for offline guidance.
- If Live is busy, wait for the CLI Live run under the same account to finish cleanup before retrying a run, discovery, identification or manual device operation. Editing, validation and Simulation remain available. Older versions and standalone tools may bypass this guard.
- CLI guide: run `.\orchestrator-tool.exe user-guide --lang en` in Windows PowerShell.
- The Windows build places both EXEs in `dist/windows-x64/`; install external Tool EXEs separately.

## Guide Chapters

Follow First use in order, complete a Simulation, then use the other sections as references.

### First use

- [Getting Started](guide/getting-started.md)
- [Configure External Tools](guide/external-tools.md)
- [Tool Setup and Instances](guide/tool-setup.md), including simulation model selection, collapsed setup warnings, manual Error Queue diagnostics and simulated Powers protection clearing
- [Workflow Editor](guide/workflow-editor.md): selection, drag-and-drop, hold-to-position paste, and Simulation Wavegen channel validation
- [Run Simulation and Live](guide/execution.md), including unlimited Meters Simulation

### Basic operations and step reference

- [Input Values and Data Flow](steps/input-values.md)
- [Workflow Steps](steps/workflow.md), including String Process, Byte Process fixed-string editing, and Array Process
- [Meters Steps](steps/meters.md)
- [Powers Steps](steps/powers.md)
- [Scopes Steps](steps/scopes.md), including checks for missing or empty capture files
- [Serial Steps](steps/serial.md)
- [Wavegen Steps](steps/wavegen.md) covers waveform and grouped output settings, applicable readback fields and output checks.
- [Electronic Load Steps](steps/electronicload.md)

### Advanced acquisition

- [Background Streaming and Streaming CSV](guide/background-streaming.md), including Worker startup and shutdown errors
- [Background Interaction Steps](steps/background.md), including optional Data Buffer

### Results, templates and troubleshooting

- [Run Results](guide/results.md)
- [Charts](guide/charts.md)
- [Output Data and Export](guide/results-and-export.md)
- [Templates and Preferences](guide/templates-and-settings.md), including unsaved Template protection and the three-pane Example Library (at the top right and in the docked reader), reading settings with three reading widths, search across sources, single-instrument and multi-instrument built-in Examples and combined Tool/category/difficulty filters, built-in language switching (clears category and list selection, retains search and still-available Tool/difficulty filters, keeps the active Example open), Load Template Only, closing an Example (keeping the Workflow, or — when it uses package execution files — choosing to save and keep it, close and discard it, or cancel), HTML export, document languages, Workflow and Chart references with teaching titles and step summaries, and Auto Follow for available references (on by default when an Example opens)
- [Development & Automation](guide/development-and-automation.md)
- [Troubleshooting and Safety](guide/troubleshooting.md)

Result and cleanup feedback is described in [Results](guide/results.md), [Background Streaming](guide/background-streaming.md) and [Powers](steps/powers.md).
