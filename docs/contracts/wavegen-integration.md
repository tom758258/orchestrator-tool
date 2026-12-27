# Wavegen foreground integration

Orchestrator consumes the external [Wavegen Worker contract](https://github.com/tom758258/wavegen-tool/blob/main/docs/contracts/wavegen-worker-contract.md). Wavegen owns device commands, timing, model identification, limits, interlocks and verification tolerances. No instrument I/O occurs in the editor's capability query.

## Compatibility and lifecycle

Require Manifest schema 2, Worker v3, multi_job, per_command context and common.async_jobs version 1. Each command below must have top-level `commands.<name>.kind = "async_job"`. Extra commands are immaterial. A missing command table fails compatibility, even if the version string matches.

| Template action | Worker command | Selection |
| --- | --- | --- |
| Startup | identify | Every referenced instance |
| status | status, dual-channel-status | Integer channel or "all" |
| readback | readback-waveform, readback-output, readback-advanced, readback-sync | kind selects the command. Sync has no channel |
| set-waveform | configure-sine, configure-square, configure-ramp, configure-triangle, configure-pulse, configure-dc, configure-noise, configure-prbs | waveform selects the command |
| set-waveform, sweep | configure-sine-sweep, configure-square-sweep, configure-ramp-sweep, configure-triangle-sweep | Start, stop, spacing and duration |
| set-waveform, list-sweep | configure-sine-list-sweep, configure-square-list-sweep, configure-ramp-list-sweep, configure-triangle-list-sweep | Ordered frequencies |
| set-output | configure-output | Partial update on one channel |
| output-on, output-off | output | channel plus boolean enabled |
| set-sync | configure-sync | source_channel, mode and polarity |
| sync-on, sync-off | sync-output | state on or off, instrument-wide |
| trigger, phase-sync | trigger, phase-sync | Empty arguments |

Query `capabilities --model <id> --json` for model-specific channel count, operations, options, units and nominal limits. Simulation sends mode simulate and the instance’s selected planning_model_id per job (default keysight-33512b). Live sends mode live and expected_model_id for the identified target. A 33521B has one channel and a 30 MHz general frequency ceiling. Both 33510B and 33512B have two channels and a 20 MHz ceiling. Further limits depend on waveform and settings.

System VISA supports USB and TCPIP. The @py backend supports TCPIP on 33510B and 33521B only. Discovery delegates to `list-resources --live-only --json` with optional `--backend @py`. Save runs identify with the chosen resource and backend. Store the canonical identity and connection in local configuration only. The normal Live resource conflict check applies across tools. Manual read-errors requires a matching saved target in Live, uses at most 20 reads and preserves evidence of partial failure. Simulation Read & Drain Errors uses the existing asynchronous Worker command with the selected instance model; Live keeps its standalone CLI path. The CLI does not allow explicit model selection for this Simulation command. the standalone Worker diagnostic retains the Orchestrator default.

## Portable template

Empty setup is `{}`. Optional initial settings use this form.

```json
{"output":{"channels":[{"channel":1,"load":"high-z","polarity":"normal"}]}}
```

Use one nonempty record per selected channel. The same options apply to set-output. Use a numeric `load` from 1 through 10000 Ω, or the exact string `"50"` or `"high-z"`. For example, use the number `51` for 51 Ω. The string `"51"` fails validation. Polarity accepts normal or inverted. The optional booleans are autorange_enabled and voltage_limits_enabled. Supply voltage_limit_low and voltage_limit_high together. Enabling limits requires both. When changing load and both bounds together, supply voltage_limits_enabled explicitly. Setup runs once before workflow actions. A failed setup stops execution.

Waveform fields use native names, flat in arguments and bindings. Channel, waveform, advanced_mode, load and structural choices are fixed. Numeric values support the existing InputValue sources. Resolve all bindings before converting to Worker arguments. For example, the following configuration moves depth_percent and modulation_frequency_hz into the am object.

```json
{"channel":1,"waveform":"sine","frequency_hz":1000,"amplitude_vpp":1,"advanced_mode":"am","depth_percent":40,"modulation_frequency_hz":10}
```

- Waveform load defaults to "50" and may be "high-z". Each write applies its own load. DC requires voltage_v. Other waveforms use amplitude_vpp and optional offset_v, or the complete high_level_v and low_level_v pair.
- Use frequency_hz for periodic signals outside sweeps, bandwidth_hz for noise and bit_rate_bps for PRBS. Square supports duty_cycle_percent and ramp supports symmetry_percent. Pulse requires pulse_width_s and allows edge_time_s or paired leading_edge_s and trailing_edge_s. PRBS supports pattern and edge_time_s.
- Default advanced_mode is cw. Internal modulation uses am, fm, pm, fsk, bpsk, sum or pwm. Counted and gated modes become a burst object with that mode and optional start_phase_deg. Omit ordinary phase_deg for bursts.
- For counted and sweep, timer requires trigger_timer_s and external alone accepts trigger_slope. Counted immediate requires period_s. Preserve an explicit zero trigger_delay_s, omit absent delay and nest it only for counted burst. Gated and list-sweep reject delay.
- Sweep uses start_frequency_hz, stop_frequency_hz, spacing, sweep_time_s and optional hold_time_s and return_time_s. List Sweep accepts `frequencies_hz` as 1–128 finite numeric points, each at least 0.000001 Hz (1e-6 Hz). Core checks literal arrays when loading the Template. For a binding from a visible variable or earlier result, Core checks the resolved array at execution before sending the command. Preserve order and duplicates. Immediate requires dwell_s and bus omits it.
- Advanced writes automatically request verify_readback and require boolean readback_verified true. Sync writes require native confirmation. Independent readback needs no write flag. Preserve native types, nulls, objects and arrays in successful results. See [operator examples and result paths](../desktop/steps/wavegen.md).

## Output responsibility

Each referenced instance has its own Worker for the run. Scan Setup and nested branches and loops before launch. Only a confirmed Live run requiring writes beyond OFF gets --allow-output-writes. Only actual Live ON requests include confirm_output. Neither authorization is portable.

Check the advertised operations including implicit queries, supported choices and nominal limits before control. Check resolved values again after binding. Identify and check initial OFF for each potentially controlled output. Trigger and phase-sync require both available signal channels to be checked. Sync is independent. Read-only operations preserve existing states. A later bus trigger may run after explicit ON.

For Live, compare every successful result against the configured resource, backend, transport and canonical model. Check Identify against the saved serial when present. Check subsequent serials against Identify when supplied. Joint commands can return compact identities. Conflicts stop further instrument commands. Manual queue reads retain partial entries without confirming an empty queue if the reported target conflicts with Identify.

Record possible ON before submission. Only a matching 400, 409 or 429 rejection with no conflicting evidence can rule out execution. HTTP 500 leaves admission uncertain. An unexpected ON in a configuration result, including during Setup, requires an output warning. Correlate the admission and terminal with the run and job, then check matching idle status. Never retry an uncertain command. An explicit OFF must supply evidence for each selected output, including each member of output_states for a joint action. Reject contradictory joint execution and requested state before considering individual channels. A confirmed OFF releases that responsibility. Compare repeated terminal data including JSONL status through shutdown before publishing the final cleanup report.

On completion, failure or Stop, attempt individual OFF for remaining responsibilities while communication remains trustworthy. Keep joint-output restrictions intact. Never disable coupling, tracking or combine, or substitute an all-channel shutdown. Report confirmed automatic OFF, no automatic shutdown needed or unconfirmed OFF per instance and output. Preserve the original failure with cleanup and shutdown diagnostics. Worker Stop alone proves no output state. Validate Summary, EOF and process exit through the shared Worker lifecycle.

Wavegen provides foreground actions only. Background acquisition, interactions, arbitrary memory, sequences and coupled updates are outside this integration.

## Argument and result index

Use fixed integer `channel` 1 or 2, subject to the model. Only `status`,
`output-on` and `output-off` also take `"all"`. Omit channel on instrument
operations. Setup `output.channels` is a nonempty array of distinct
`set-output` argument objects without bindings. Core checks choices, missing
keys and mutually exclusive fields on load. It checks model channels in
Simulation validation and applies capabilities and resolved ranges at run.
Use numeric bindings in place of fixed numbers, never both for one key.
Units follow each suffix (Hz, seconds, degrees, percent, V, Vpp, bits/s).

| Action | Template choices | Representative successful pointers |
|---|---|---|
| `status` | channel | `/output_state` on/off, `/frequency_hz` number or null. For both use `/channel_status/2/frequency_hz` |
| `readback` | fixed `kind` waveform, output, advanced or sync. Channel required except for sync | kind-specific `/settings/frequency_hz`, `/settings/load` string, `/advanced_mode` string or `/settings/sync_state` |
| `set-output` | channel and one or more fields below | `/output_state` off, `/load` string or null, limits numbers or null |
| `set-waveform` | channel, waveform and fields below | advanced writes `/readback_verified` boolean, list `/frequencies_hz` array |
| `output-on`, `output-off` | channel | `/output_state` on/off, joint `/output_states/1` and `/output_states/2` |
| `set-sync` | fixed `source_channel` 1/2, `mode` normal/carrier, `polarity` normal/inverted | `/sync_state` off, `/readback_verified` boolean |
| `sync-on`, `sync-off` | {} | `/sync_state` on/off |
| `trigger`, `phase-sync` | {} | trigger `/identity/model_supported` true, phase `/phase_settings_preserved` true |

For Setup and `set-output`, Core checks a literal `load` at Template load time.
Use a number from 1 through 10000 Ω or a fixed string `"50"` or `"high-z"`.
For `set-output` a numeric binding can replace the literal. Core checks the
resolved value at execution.
Optional fixed `polarity` is normal/inverted. Fixed `autorange_enabled`
and `voltage_limits_enabled` are booleans. Supply `voltage_limit_low` and
`voltage_limit_high` together (V), required when enabling limits. See the
load rule above. For `set-waveform` use the distinct string load choices
above. Optional `phase_deg` applies to periodic carriers and pulse outside
bursts. PRBS pattern is optional PN7/PN9/PN11/PN15/PN20/PN23.

For sine, square, ramp and triangle use cw, any mode below except pwm,
or either sweep. Pulse allows cw, am, pwm, sum and bursts. PRBS allows cw
and bursts. DC and noise use cw only. Keep all keys flat.

| advanced_mode | Additional required keys | Optional keys |
|---|---|---|
| am | modulation_frequency_hz, depth_percent | shape, am_type (normal/dssc) |
| fm | modulation_frequency_hz, deviation_hz | shape |
| pm | modulation_frequency_hz, deviation_deg | shape |
| pwm | modulation_frequency_hz, deviation_s | shape |
| sum | modulation_frequency_hz, amplitude_percent | shape |
| fsk | hop_frequency_hz, rate_hz | none |
| bpsk | phase_shift_deg, rate_hz | none |
| counted | count (integer 1–100000000), trigger-dependent fields | start_phase_deg, trigger_delay_s |
| gated | none | start_phase_deg, polarity (normal/inverted) |
| sweep | start_frequency_hz, stop_frequency_hz, spacing (linear/logarithmic), sweep_time_s | hold_time_s, return_time_s, trigger_delay_s |
| list-sweep | frequencies_hz, dwell_s for immediate | trigger_source |

Fixed shape is sine, square, up-ramp, triangle or down-ramp. The optional
fixed `trigger_source` for counted and sweep is immediate (default), bus,
external or timer. For list-sweep use immediate or bus only. Optional
external `trigger_slope` is positive or negative. Apply the timing rules
in Portable template above. Other omitted options delegate to the tool.
