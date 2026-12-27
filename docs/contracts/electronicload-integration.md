# Electronic Load foreground integration

[Electronic Load Tool](https://github.com/tom758258/electronicload-tool) owns device
identity, LIVE support, instrument state, write ordering, and readback tolerances.
Orchestrator uses its [CLI JSON and JSONL contract](https://github.com/tom758258/electronicload-tool/blob/main/docs/contracts/electronicload-cli-jsonl-contract.md)
and [Worker contract](https://github.com/tom758258/electronicload-tool/blob/main/docs/contracts/electronicload-worker-contract.md).
Use the CLI executable from the complete Windows distribution. Integration
requires Manifest schema 2, Worker protocol v3, multi-job per-command context,
Common async jobs, and all required command kinds. The separate offline
Capability command supplies the supported model, ranges, limits and command
support. Worker runtime checks still determine when a supported command may run.
CLI `tools inspect electronicload` also checks adapter requirements and offline
Capability; `tools worker-check electronicload` runs a bounded read-only
Worker Simulation (Identify, Measure, Stop).

## Template and actions

Use Tool Type `electronicload` in `tool_instances`. An empty `setup`
preserves all settings. Optional `protection` contains one or more native
Protection Set fields. Optional `average` is an integer count. Optional
`von` contains numeric `voltage` and `latch` (`on` or `off`).
Automatic setup applies selected settings with the Worker guards. Protection
Clear requires an explicit Setup operation. Resource identity, System VISA
resource, and executable are local configuration. Background and Interaction
do not accept Electronic Load.

| Action | Arguments | Result |
| --- | --- | --- |
| `set-load` | `mode` and the complete settings below | Verified Fixed settings with `/input_state` |
| `input-on` | Empty. Orchestrator sends request confirmation after explicit Action dispatch. | `/input_state` with `ON` |
| `input-off` | Empty | `/input_state` with `OFF` |
| `measure` | Empty | Numeric `/voltage_v`, `/current_a`, and `/power_w` |
| `input-state` | Empty | Observed `/input_state` |
| `readback` | Empty | `/active_mode`, `/function`, `/input_state`, and mode-specific `/configuration` |
| `protection-status` | Empty | `/input_state`, `/condition`, and `/settings` |

| Fixed mode | Arguments in addition to `mode` | Main result |
| --- | --- | --- |
| CC | `current`, `range`, and optionally both `rise_slew` and `fall_slew` | `/current_a`, `/range`, optional decimal-string slew readbacks |
| CV | `voltage`, `range` | `/voltage_v`, `/range` |
| CR | `resistance`, `range` | `/resistance_ohm`, `/range` |
| CW | `power` | `/power_w` |
| CR-LED | `resistance`, `range`, `vdrop` | `/resistance_ohm`, `/range`, decimal-string `/vdrop_v` |

`mode` and applicable `range` are literal fields. Setpoint, Vdrop and slew
fields accept the existing numeric Binding syntax. Result values preserve the
external types. Power can be a recent reading that was acquired separately from
voltage and current. Use the numeric measurement fields directly in Output
and charts. See the [simulation template](../../tests/fixtures/electronicload/measure.json).

## Runtime lifecycle

LIVE uses System VISA with an operator-selected, identified USB or ASRL INSTR
resource. The explicit List Resources operation calls
`list-resources --live-only --json` to identify USB and ASRL
responders together. Scan only authorized ports; the query is `*IDN?`.
The CLI stops starting probes after its 35-second scan budget and reports
unprobed candidates as `discovery_budget_exhausted` in `probe_errors`.
Show the incomplete-scan notice while retaining completed results. The adapter
keeps its 60-second hard subprocess deadline for abnormal native calls.
Save Resource re-identifies the selected supported device. Full USB/ASRL
discovery requires an Electronic Load executable implementing the combined
`--live-only` contract. Older executables accept the same command but only
probe USB; a USB-only or empty result cannot distinguish their scan scope.
Use the updated executable for combined discovery; no fallback scan is added.
A planning capability or Worker Ready
does not establish physical identity. Each LIVE Worker submission carries
the confirmed model as a mismatch guard. Manual protection and auxiliary
operations require a saved, matching resource and model; the application
checks the confirmed target again before launching the Worker. Explicit USB
INSTR resource keys normalize board, numeric vendor/product IDs and interface
(default 0), preserving serial numbers, for mutual exclusion across VISA Tool
instances. The configured address itself is unchanged. ASRL resource
keys are normalized by board number. On Windows the corresponding COM
number is conservatively reserved to prevent common VISA/UART alias
conflicts; this is not a complete provider-specific physical port mapping.
Only a confirmed LIVE Run containing
Input ON for that instance enables the run-scoped startup gate.

Before setup, verify Identity and Input State per instance. Any possible
control Action, including a nested branch or loop, or any selected write
setting makes that instance control-type. Control-type instances require
initial OFF. Read-only instances can observe an initially ON device and
preserve its state through completion, failure, and Stop. Unconfirmed
initial Input State blocks execution. Existing Slow Rise, Timer,
mode, and VON restrictions are enforced by the Worker.

Correlate job identity, terminal, and idle state within the existing action
deadline. Only a successful terminal with valid domain evidence publishes a
Step result. Preserve failed terminal details and distinguish them from
separate cleanup or process failure. A reply timeout does not authorize
replay. When an ON attempt creates responsibility, issue independent OFF
before Worker Stop only with trustworthy communication and confirmed
admission. A confirmed OFF clears responsibility until a new ON attempt.
Uncertain communication, admission, or an unconfirmed OFF requires independent
physical verification or cutoff, including an unconfirmed explicit OFF before
any ON attempt. The current Run reports each managed Electronic Load cleanup
as automatic OFF confirmed, not required, or unconfirmed. The Worker Stop,
summary, EOF, and process exit are lifecycle evidence.

Readback uses mode-specific range evidence: CW has no range; an unnamed
non-CW range requires a finite nonnegative numeric observation. Fixed CC, CV
and CR require that observation even for named ranges. Named Transient/LIST
Simulation summaries may omit it. Fixed CV requires boolean `range_auto`;
Fixed CR requires boolean `led_enabled` and, when enabled, decimal-string
`vdrop_v`. Missing or invalid required evidence is not a successful Readback
result. The external Tool retains ownership of model limits and tolerances.
Set Load accepts the verified Fixed/function aliases returned by the Tool,
requires nonnegative numeric range evidence for ranged modes, and requires
`range_auto: false` for LIVE CV. LIVE VON setting requires confirmed OFF;
Simulation and read-only VON status retain their separate result shapes.

The manual Error Queue operation is separate from Workflow execution. For LIVE,
the application rechecks the confirmed saved resource, model and System VISA
against the same configuration snapshot used to drain the queue. One
`error --all --json` request reads at most 20 entries including any final
zero. Parse the completion flags and retain available partial evidence on
read or close failure. The standalone simulator owns an independent queue.

## Authoring field notes

Use fixed Setup values. In `protection`, `software_current_enabled` is
boolean. Other options are nonnegative numbers: `software_current_limit`
(A), `software_current_delay` (s), `software_power_limit` and
`hardware_power_limit` (W), `software_power_delay` (s). Supply at least
one setting. `average` must be positive and `von.voltage` nonnegative
(V). Omit a group to leave it unchanged.

For `set-load` use the exact uppercase mode above. Range is a fixed
`auto`, `low` or `high` on every mode except CW, where it is absent.
Use numbers in A, V, ohms and W for current, voltage, resistance and power,
V for vdrop and paired slew rates in A/µs. Use `bindings` only for these
numeric parameters. Other Actions take `arguments:{}` and no bindings.
Core checks keys and modes on load, then model support, resolved limits and
native evidence at execution. State fields are strings. Read measurement
numbers from `measure` separately from configuration readbacks.
