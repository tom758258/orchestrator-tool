# Electronic Load Steps

<!-- help-source -->

## Electronic Load steps at a glance

Electronic Load supports Foreground Simulation and Live runs, not Background acquisition or FG/BG Interaction.

### Before use

1. In **Tools**, register `electronicload-tool.exe` from the fully extracted Windows bundle. Keep all bundle files together.
2. In **Setup**, add an Electronic Load Tool Instance. Multiple instances are supported.
3. For protection, average, VON or Live Resources, see [Tool Setup and Instances](../guide/tool-setup.md). Simulation needs no physical device.
4. Add a Workflow step and choose its target instance in Properties.

| Step | Main parameters | Result / purpose |
| --- | --- | --- |
| Load Set | Mode, corresponding setpoint, applicable range | Verified Fixed load configuration and Input State |
| Load Input ON | None beyond target | Enable and confirm ON; Input State |
| Load Input OFF | None beyond target | Disable and confirm OFF; Input State |
| Load Measure | None beyond target | Voltage, current and power |
| Load Input State | None beyond target | Observe actual Input state |
| Load Readback | None beyond target | Observe active load configuration |
| Load Protection Status | None beyond target | Read settings and condition without consuming protection events |

## Load Set

Choose a Fixed load mode using the modes and ranges supported by the model.

| Mode | Main setpoint | Additional settings |
| --- | --- | --- |
| CC | Current | Range, optional paired Rise / Fall slew |
| CV | Voltage | Range |
| CR | Resistance | Range |
| CW | Power | No range required |
| CR-LED | Resistance | Range, required Vdrop |

- Mode and applicable Range use fixed choices. Setpoints, Vdrop and slew rates use the following numeric value sources (see [Input Values and Data Flow](input-values.md)):

| Value source | Requirement |
| --- | --- |
| Fixed value | Number only |
| Variable | Must resolve to a number |
| Previous step result | Select a numeric result field |
| Calculation | Arithmetic or Round, Floor, Ceil and Trunc; numeric operands only |
| Elapsed time | Numeric seconds |
| Timestamp | Not supported |

Comparison calculations and non-numeric values are not accepted. A dynamic value must resolve to a valid number at execution.

- CC slew rates must be supplied as a pair. The step verifies instrument readback; unsupported settings or failed readback fail the step.
- Live CR to CC transitions are restricted. Enabled Slow Rise requires Fixed CC, and Timer can restrict non-CC operation. The external tool enforces restrictions without clearing protection or switching to another mode to work around restrictions.

After a successful Load Set, select **Input State** (`/input_state`) in **Previous Step Result**. The step also returns verified mode-specific settings; use Load Readback for a separate read of the active configuration.

## Load Input ON / OFF

| Step | Behavior |
| --- | --- |
| Load Input ON | Explicitly request and confirm ON; Live requires confirmation of a Run containing that instance's ON step |
| Load Input OFF | Explicitly request and confirm OFF |

Both steps return the confirmed **Input State** (`/input_state`, ON or OFF), selectable in **Previous Step Result**. The steps perform their own confirmation; no additional Assert is required to confirm their execution.

> **Warning:** Live Input ON is unavailable when CR-LED is enabled. Check source and DUT limits and prepare an independent cutoff. If OFF cannot be confirmed, do not assume Stop proves device safety.

## Load Measure

Read one set of numeric voltage, current and power values. Select the measurement field in **Previous Step Result**:

| Result field (UI label) | Unit | Result path |
| --- | --- | --- |
| Voltage (V) | V | `/voltage_v` |
| Current (A) | A | `/current_a` |
| Power (W) | W | `/power_w` |

Power may be a recent reading acquired separately from voltage and current. A measurement step does not itself create an Output column.

## Load Input State

Observe actual Input state (`/input_state`) without changing it. Reference the result in If or Assert to check ON or OFF.

## Load Readback

Read active mode (`/active_mode`), function (`/function`), Input state (`/input_state`) and mode-specific configuration (`/configuration`). This read-only step does not change instrument settings.

## Load Protection Status

Read `/input_state`, protection condition (`/condition`) and settings (`/settings`). This step does not clear protection or consume protection events; a protection condition is distinct from step execution failure. For explicit clearing, see the manual operation in [Tool Setup and Instances](../guide/tool-setup.md).

## Simulation example and data output

1. Add **Load Set** with a supported load mode and setpoint.
2. Add **Load Input ON**, then **Load Measure**.
3. Add Output after the measurement. Choose Previous Step Result, select the measurement step and **Voltage (V)**, **Current (A)** or **Power (W)**. Add a separate Output for each additional column.
4. Add **Load Input OFF** after Output.
5. Run Simulation; inspect the data in Output, create a chart or export CSV.

## Limits and safety

- Control instances or instances applying write settings must start with confirmed Input OFF. Read-only instances may observe an existing load and preserve its state.
- See [Tool Setup and Instances](../guide/tool-setup.md) for protection status, average count, VON and other manual operations.
- See [Run Simulation and Live](../guide/execution.md) for normal completion, Stop, failure cleanup and what to do if OFF is unconfirmed.
