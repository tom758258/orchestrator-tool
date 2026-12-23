# Run Simulation and Live

<!-- help-source -->

## Simulation or Live?

| Item | Simulation | Live |
| --- | --- | --- |
| Purpose | Test the workflow without hardware I/O | Operate actual equipment |
| External tool EXEs | Only for tools referenced by the workflow | Only for tools referenced by the workflow |
| Physical equipment and connection | Not needed | Required for referenced external tools |
| Saved Live Resource | Not needed | Required for referenced external tools |
| Confirmation | No Live confirmation | Required |
| Startup default | Yes | No |

A workflow using only built-in steps such as Wait, Set Variable and Output needs no external tool EXE or physical instrument.

> **Note:** Simulation success verifies the simulated workflow, not actual instruments or wiring.

## Run Simulation

1. Configure all referenced tool EXEs in Tools.
2. Complete Setup and Workflow.
3. Select Simulation; use Validate if desired.
4. Press Run Simulation and inspect Output.

Before Simulation, configure every referenced external executable and ensure
its manifest and Worker compatibility checks can succeed. You can use
Validate first for an explicit Template check; the run also validates the
Template when it starts.

- Select **Simulation** in Execution Mode and use the single **Run Simulation** button. Simulation does not require Live Resources.
- It uses the external Workers' simulate contracts and is not intended to operate physical hardware.
- Powers requires a Stateful SIM-capable executable: Workflow steps share simulated state within each Worker, and Protection Setup and final Safe-Off execute and verify simulated results. Simulated Safe-Off requires every expected model channel to report OFF and a completed diagnostic result; the Live-only confirmation flag may be null. This is not Live hardware validation.
- If the Software Meters Measure count cannot be determined in an Unlimited While, Simulation does not set a source sample limit. Use a Meters executable that supports unlimited non-streaming Simple Simulation. Custom modes are available only in Background.

## Run Live

> **Warning:** Live operates physical equipment. Verify the model, wiring, voltage/current limits and safety requirements before confirming.

1. Save the resources of referenced instances in Setup; verify there are no duplicate addresses or unsaved changes.
2. Select Live and wait for the applicable Live Preflight.
3. Correct errors and use Validate to check the template.
4. Press Run Live, verify the devices and warnings in the confirmation, then start.

### Live Preflight status

| Status | Meaning |
| --- | --- |
| Checking | Check in progress; Run unavailable |
| Passed | Live confirmation is available, not a guarantee of run success |
| Failed | Incompatibility shown; correct and recheck before running |

- Select **Live** in Execution Mode; the same Run control becomes **Run Live**.
- Desktop automatically checks fixed Powers, Scopes, Wavegen and Electronic Load Workflow parameters and Setup against each referenced instance's saved model capabilities.
- **Live Preflight: Checking** blocks Run while checking; **Passed** allows the existing Live confirmation flow.
- **Failed** shows the known incompatibilities in red and blocks Run until corrected and checked successfully.
- Required capabilities or model IDs that cannot be obtained also block Live.
- Capability and model checks apply only to referenced instances and required fields; unused optional capability fields do not block Live.
- Unsaved resource, backend or identity drafts block Desktop Live Preflight even for an unreferenced instance. Save or restore them before proceeding.

### What triggers another check?

- Changing the Template, Workflow parameters, Setup, saved Resource/model, or Powers/Scopes/Electronic Load executable invalidates the previous result and triggers another check. Save any Resource or identity draft changes first.
- Fixed values inside For/While/If are checked without running their bodies; values overridden by bindings remain subject to Worker runtime validation.
- Preflight never changes your Template or substitutes a supported channel, mode or range.
- This automatic check does not validate Workflow references or scopes; use Validate or Run for full Template validation. Simulation is unaffected.

The backend checks the current saved settings again before starting Workers,
creating Powers write authorization, or replacing Last Run. A rejected
Preflight leaves the previous Last Run, results, and Output intact and is shown
as a Preflight failure, rather than a completed Workflow failure.

### Before confirming Live

Before starting Live, Desktop:

- checks the referenced Tool Instances;
- loads their persisted Live Resources and backends;
- rejects unsaved Live Resource, backend or identity draft changes;
- shows a Live confirmation listing each referenced instance, Tool Type, backend, resource and available identity;
- warns that Live mode can change Powers outputs;
- warns about Electronic Load Input ON when included in the run; and
- adds the 10 A terminal warning for the applicable Meters setup.

Confirm only after checking the displayed resources and the connected
hardware. The run validates that both backends and resources still exactly match
what was confirmed. A changed backend or resource, or duplicate resource, causes Live execution to
be rejected and require a new confirmation.

- The currently supported Live external tools are Meters, Powers, Scopes, Serial, Wavegen and Electronic Load.
- Powers, Scopes, Wavegen and Electronic Load preflight use saved canonical model IDs.
- Scopes uses the exact saved Resource; unknown identities fail without a fallback.
- For [Wavegen](../steps/wavegen.md), start with the affected outputs OFF. The Live confirmation warns about signal or Sync ON. On completion, failure or Stop the summary lists automatic OFF confirmed, unnecessary or unconfirmed separately for CH1, CH2 and Sync per instance. If unconfirmed, verify the physical output before continuing.
- Scopes Shutdown does not reset or restore instrument settings.

## Powers steps and safe cleanup

```text
Run ends / fails -> Safe-Off (started Powers instances) -> Worker shutdown -> Result
```

Powers Live steps include setting values and the `output-on` and
`output-off` steps. Live Powers write authorization exists only for the
runtime of the Live run.

- At run completion, and also on workflow failure or later Worker startup failure paths, the orchestrator requests Powers `safe-off` for every started Powers instance before Worker shutdown.
- A cleanup failure makes the run fail, while preserving the original workflow failure when one already exists.
- The temporary runtime authorization file is used only for the run and removed on a best-effort basis.

An explicit Powers `output-off` step does not replace the run-level
cleanup. Simulation follows the same cleanup position and requires simulated
Safe-Off readback confirming OFF; it does not claim that real outputs were changed.

## Electronic Load: execution and safe cleanup

### Before starting

| Instance use | Initial Input state |
| --- | --- |
| Any possible control step (including branches or loops) or applied write setting | Confirmed OFF required |
| Read-only steps, no write settings | May observe an existing ON or OFF state and preserve it |
| State cannot be confirmed | Execution is blocked |

- Only a confirmed Live run containing Load Input ON for that instance permits Input ON during the run; the step still requires explicit dispatch and ON confirmation.
- Check source and DUT limits and prepare an independent cutoff before enabling Input. The external tool enforces Slow Rise, Timer, mode and VON restrictions.

### Completion, Stop or failure

| Situation | Safe cleanup |
| --- | --- |
| The run attempted ON and OFF is not yet confirmed | With trustworthy communication and confirmed admission, independently request and confirm OFF before stopping the Worker |
| OFF already confirmed | Do not resend OFF unless another ON is attempted |
| Read-only instance | Do not take ownership of or change its existing Input state |
| Communication, admission or OFF cannot be confirmed | Do not assume safe shutdown; independently verify the physical state or use a cutoff |

These rules apply at normal completion, user Stop and failure. An unconfirmed explicit OFF also requires independent verification, even before any ON attempt. The original failure remains available; Worker Stop or process exit does not prove Input OFF.

### Check cleanup results

The Workflow summary reports each managed Electronic Load instance's cleanup result for the run:

| UI message | Meaning and response |
| --- | --- |
| Automatic Input OFF confirmed. | Automatic OFF was confirmed. |
| Automatic Input OFF was not required. | No automatic OFF was needed; this does not mean Input is OFF (a read-only instance may remain ON). |
| Input OFF unconfirmed; verify device safety independently. | Do not assume safe shutdown. In Live, independently verify the physical state or use a cutoff; inspect the error details. |

A safety cleanup failure fails the run; an existing workflow failure remains available.

Simulation checks workflow and cleanup behavior, not actual hardware shutdown. See [Electronic Load Steps](../steps/electronicload.md) for the steps and setup.
