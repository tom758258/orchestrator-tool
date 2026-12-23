# Wavegen Steps

<!-- help-source -->

## Prepare the signal generator

1. In **Tools**, select the installed Wavegen CLI executable. In **Setup**, add one Wavegen instance per instrument. CH1 and CH2 share an instance.
2. Use **Simulation** first. The workflow models the selected Wavegen (default Keysight 33512B) without a Live resource. Try the Wavegen lessons in the Example Library. The last two pair frequencies with simulated Scopes or Meters readings. The simulators have no electrical connection and the charts show readings without calculating gain.
3. For **Live**, check wiring, voltage limits and termination. Select the backend and save the identified device in [Tool Setup](../guide/tool-setup.md). System VISA supports USB and LAN. PyVISA-py supports LAN on 33510B and 33521B only. The 33521B has CH1 only. Check the model if a saved selection is unavailable.
4. In **Workflow**, add a Wavegen step and choose the target. Wavegen runs in the foreground alongside supported background work from other tools.

## Choose steps

| Step | When to use it |
| --- | --- |
| Set Waveform | Program one channel before enabling it. Choose the waveform, voltage, load and mode. |
| Set Output | Select one or more settings to change. New steps start with CH1 load at 50 Ω. Unchecked fields are omitted. |
| Output ON / Output OFF | Switch a channel or both channels on dual-channel models. |
| Status | Observe a channel or both channels together. |
| Readback | Get a separate snapshot of waveform, output, advanced or Sync settings. |
| Set Sync | Select the source channel, normal or carrier mode and polarity for the shared connector. |
| Sync ON / Sync OFF | Switch the Sync connector independently. |
| Trigger | Send one bus trigger to the instrument after arming the signal. |
| Phase Sync | Synchronize phases across the instrument. This step also works on the single-channel model. |

## Set Waveform

Each waveform applies its own **Load**, initially 50 Ω. Select High-Z for high impedance. This can replace an earlier Setup or Set Output load. For those two operations you may also enter 1–10000 Ω. Check the actual termination before enabling output. Enter voltage limits as a pair. When changing the load and both bounds together, specify whether to enable the limits. Enabling limits requires both bounds. The tool can reject a load change while limits are enabled.

Use amplitude in Vpp (peak to peak) and offset, or select **Use high and low levels** and enter both levels. DC uses a single voltage.

| Waveform | Basic settings | Advanced choices |
| --- | --- | --- |
| Sine, Triangle | Frequency, amplitude and phase | AM, FM, PM, FSK, BPSK, Sum, Burst, Sweep, List Sweep |
| Square, Ramp | As above, plus duty cycle for Square or symmetry for Ramp | Same as Sine |
| Pulse | Frequency, width, phase and either shared edge time or both edges separately | AM, PWM, Sum, Burst |
| DC, Noise | Voltage for DC, bandwidth and amplitude for Noise | Basic only |
| PRBS | Bit rate, amplitude, pattern and edge time | Burst |

- **Modulation** uses an internal signal. AM changes depth and supports suppressed carrier. FM, PM and PWM change frequency, phase or time deviation. Sum adds a percentage of amplitude. Choose the modulation frequency and shape. FSK and BPSK use a rate with a hop frequency or phase shift.
- **Burst** uses a start phase in place of ordinary phase. Counted sends a set number of cycles. Immediate requires a period. Gated uses a gate polarity.
- **Sweep** moves from start to stop with linear or logarithmic spacing. Set sweep time and optionally hold and return times.
- **List sweep** takes 1–128 numbers in Hz in the entered order, including repeats. Choose fixed points, a variable or a previous step’s numeric array. Immediate needs a dwell time per point. Bus advances on triggers.
- **Trigger source** for counted burst and ordinary sweep can be immediate, bus, timer with interval or external with slope. Select Trigger delay to specify a value, including zero. Leave it unchecked to omit it. Gated burst and List Sweep have no delay setting.

## Set Output

A new **Set Output** step starts on CH1 with only **Load** selected, at 50 Ω. That is an actual setting: running the step can replace an earlier High-Z load. If you only want to change polarity, select **Output polarity** first, then uncheck **Load**. Opening, copying or saving an existing step never adds the 50 Ω load.

The five checkboxes above the fields match Output Setup: Load, Output polarity, Voltage range, Voltage limits and Autorange. Only checked groups are changed; unchecked fields remain visible but greyed and are omitted. At least one group stays selected, including a voltage range with two bounds. To replace it, check the new group first, then uncheck the old one. The selected group's values remain editable, and numeric fields retain their data source choices. An existing step saved with no group selected is not filled automatically; check a group to fix it. If the old step also lacks a channel, select the channel explicitly.

Choose Resistance (1–10000 Ω) or High-Z in Load type. High-Z greys the resistance and clears conflicting numeric bindings; switching back to Resistance uses 50 Ω. Selecting or unselecting voltage range adds or removes both bounds together. Existing single-sided bounds remain blank on the missing side until edited. Enabling limits requires both bounds. When changing load and both bounds together, also specify whether to enable the limits.

Advanced writes automatically verify settings. A failed verification stops the step. Use a separate Readback step only when you need an independent observation.

## Save and check a result

1. Add an Output after Status. Choose Step Output and select the status step. Use `/frequency_hz` or `/output_state`. For both channels use `/channel_status/2/frequency_hz` for CH2.
2. Waveform Readback only includes fields for the active waveform. Use `/settings/voltage_v` for DC, `/settings/frequency_hz` for periodic signals and `/settings/pulse_width_s` for pulses. For Readback use `/settings/duty_cycle_percent` on a square wave or `/settings/sync_state` on Sync. Use `/advanced_mode` on advanced readback. An advanced write exposes `/readback_verified`. A List Sweep returns `/frequencies_hz`.
3. Save numeric fields on the same Output page for a chart. Inspect committed rows and [export CSV or XLSX](../guide/results-and-export.md). A failed run can still contain earlier rows.

## Before and after enabling output

Begin with the outputs you will control OFF. Trigger and Phase Sync check all signal channels. Read-only workflows preserve existing states. Use explicit OFF after the operation. On completion, failure or Stop, inspect each channel and Sync in the [run summary](../guide/execution.md). An unexpected ON during setup, an uncertain ON request or contradictory shutdown reports can leave an output unconfirmed. If OFF is unconfirmed, check the physical output independently and use a safe cutoff if necessary. Do not retry blindly.
