# Background Streaming and Streaming CSV

<!-- help-source -->

## Background acquisition basics

A Background Worker can keep measuring or receiving data while the foreground workflow runs other steps. Worker, Capture, Live Monitor and Data Buffer serve different purposes.

```text
Background Worker (acquires data continuously)
    +-- Capture -> Dataset -> Output Data / Export
    +-- Live Monitor -> Current view (limited data)
    +-- Data Buffer -> Foreground workflow access
```

| Feature | Purpose |
| --- | --- |
| Worker | Start and stop the data source |
| Capture | Record data in a separate dataset |
| Live Monitor | Inspect recent data; not a complete record |
| Data Buffer | Optional exchange of foreground/background data |

Capture OFF is not Worker OFF. The Worker and Monitor may continue after Capture OFF.

### Supported background features

| Feature | Meters | Scopes | Serial | Powers / Electronic Load / Wavegen |
| --- | --- | --- | --- | --- |
| Background source | Supported | Numeric measurements | RX | No |
| Capture / Monitor | Yes | Yes | Yes | No |
| BG Command | Software Simple | No | Send / Send File | No |
| Get Latest / Wait Next | Yes | Yes | Yes | No |
| Numeric background charts | Yes | Yes | No | No |

For Serial settings and communication examples, see [Serial steps](../steps/serial.md).

### Enable and configure a background source

- In **Tool Setup**, select **Enable Background Streaming** for a Meters, Scopes, or Serial Tool Instance. Meters offers six acquisition modes.
- Scopes Background captures read-only numeric Measure cycles, not screenshots or waveforms. Powers, Electronic Load and Wavegen do not support Background.
- A Background instance cannot also be used by foreground Tool Steps.
- Existing steps are retained when switching roles; resolve the displayed conflict before running.
- Turning off Background while another mode is selected requires choosing Single before using foreground Measure. Two instances cannot share one Live resource in a run.

### Scopes: measurement cycles

- Choose **Finite** or **Infinite**.
- For Scopes, Finite **Cycles** counts complete measurement cycles, each containing all selected Channel/Item pairs; Infinite continues until Worker OFF or Stop Workflow.
- Set **Measure interval (seconds)** (default 1) as the wait **after** a complete cycle, not a precise sample rate.
- In **Measurements**, add or remove rows and select each **Channel** and **Item** from the Scopes capabilities. Each row has an internal stable Measurement ID. Individual measurements in a cycle are read sequentially.
- Scopes validates supported items and channel/model parameters when starting.

### Meters: sample counts and triggers

For Meters, Finite Simple modes use **Max Samples**; finite
Custom modes use **Trigger Count**, with **Sample Count** readings per trigger.
Infinite Custom requires explicit **Allow Buffer Overflow Risk**. Infinite
Background acquisition has no hidden Simulation sample limit.

- **Software** and **Software Custom** use **Timer Interval (ms)** by default, initially **1000**. The first trigger is sent when the source is ready.
- After one reading or a complete Custom batch arrives, Orchestrator waits the selected interval before the next trigger.
- This is a delay between completed measurements, not a fixed sampling frequency. Capture OFF leaves triggering and optional Live Monitor running.
- Worker OFF, Stop Workflow, source completion or failure stops triggering.
- A rejected trigger or measurement timeout fails the run and preserves available data.

For Software Simple, **Trigger with BG Command** replaces this timer with
Workflow commands; enable FG/BG Interaction in Workflow before using it.

**External** and **External Custom** use the connected trigger signal in Live.
Simulation generates virtual triggers on supported models, including 34461A;
34460A does not support External. Slope and delay settings are passed to the tool.
Simulation does not verify physical trigger timing.

### Optional Live Monitor

- **Live Monitor** is optional and starts unchecked.
- For Scopes, the Monitor has a **Measurement** selector and plots one numeric field at a time, independently of Capture; an invalid reading is not plotted as zero.
- The Allow Risk warning in [Meters measurement setup](tool-setup.md) applies to Custom Background sources.
- Lost readings cannot be recovered by Stop; check captured counts and data quality after stopping.

## Background steps and execution order

| Step | Purpose |
| --- | --- |
| Background Worker ON | Start the source; optionally start Capture too |
| Background Capture ON | Start a new dataset |
| Background Capture OFF | Finish the dataset without stopping the Worker |
| Background Worker OFF | Stop and release the source; optionally stop Capture too |

Example: Worker ON (Capture ON enabled) → Wait → Capture OFF → Worker OFF (simultaneous Capture OFF disabled). Respect the configured finite count; use Stop Workflow if you need to end early.

Add these Workflow steps and select the Background in Step Properties:

- **Worker ON** starts its source at that Step. For Scopes, it launches the
  streaming Worker, applies existing Scopes Setup while the stream waits, then
  starts Measure Streaming after Setup succeeds. Simultaneous Capture ON starts
  unchecked; check it to retain the first samples from startup.
- **Capture ON** starts a new Dataset while the Worker continues independently.
- **Capture OFF** finishes that Dataset and its optional streaming CSV without
  stopping the Worker or automatically exporting another file.
- **Worker OFF** releases the source. Simultaneous Capture OFF starts checked.
  Uncheck it if Capture was already explicitly switched OFF. Stopping a finite
  source before its configured count is reached fails the run; use **Stop Workflow**
  to end the run early and retain a partial Dataset.

### Finite sources and stop limits

- Repeated ON/OFF is a Step error.
- A finite source automatically retains its tail and finishes its Dataset.
- The first subsequent Capture OFF acknowledges that automatic finish; the first Worker OFF releases the source. A second explicit OFF fails.
- An ended source cannot Capture ON again until Worker OFF and a new Worker ON.
- Every run also cleans up remaining Workers, including on failure, with applicable Electronic Load Input OFF safety cleanup and Powers Safe-Off. See [Run Simulation and Live](execution.md) for the safety rules.
- If a background Worker fails during preparation and then fails to shut down, the run reports both errors. Check the device state before another Live run.

The optional FG/BG Data Buffer is independent of Capture and Live Monitor. See
[Background Interaction Steps](../steps/background.md) for its fixed capacity,
FIFO/Ring modes, overflow and read rules.

## Inspect background data

- **Output** contains **Charts**, optional **Live Monitors**, **Foreground Output**, and **Background Output** as separate expandable sections. Background-only runs can use Charts and Background Output.
- Background Output appears only when the Last Run had Background bindings; changing the current Draft does not hide those results.
- Its Background and Capture Dataset selectors control its Summary, Output Data and export, independently of each Chart's selection.

Foreground Output has a Source card with an Output Page selector, the current page number, and short guidance. Changing the Output Page updates its Summary, Output Data, and selected-page export. Background Output has a Source card for its Background and Capture Dataset selectors and Worker status. Both outputs place their export options under Export settings below Output Data.

- Background numeric Summary and Output Data use the same styled tables as Foreground.
- Background numeric values share the Auto, Fixed, and Raw Number display setting, without changing stored data or export precision.
- Background Summary shows only statistics already present in the Dataset, including Scopes valid and invalid counts; Serial RX shows event and byte counts instead.
- Background still reads 100 rows per page, independently of Foreground Output Pages.

- Background Source places Background and Capture Dataset side by side when space permits and wraps them on narrow windows.
- Pagination controls appear only for Datasets exceeding 100 rows and use the standard action-button style.
- Foreground Export settings explains whether the selected option opens a file or folder picker; Background Export settings always selects a destination folder and exports the complete selected or all Datasets, not just the visible rows. The Background export button shows the chosen format.

### Create background charts

1. Open **Chart settings** in **Charts**.
2. Choose Background for **Ground**; choose Foreground instead for a foreground Output Page.
3. Select the Background source or Foreground Output Page in **Page**.
4. Select **Add Chart**.

- Each chart displays a colored Foreground or Background source label and its Page or Background ID.
- The **Save charts with template** option and shared chart count appear at the top right of Charts.
- Foreground and Background charts appear together in chart number order, regardless of source. Background charts can be removed down to zero.

**Background chart operations**

| Operation | Purpose |
| --- | --- |
| Export PNG | Export the chart |
| Settings | Configure chart type and presentation |
| Source settings | Configure the data source |
| Remove | Remove the chart |

**Source settings**

| Field | Description |
| --- | --- |
| Background | Selected at creation; read-only |
| Capture Dataset | Choose captured data |
| X-axis data | Elapsed Time, Timestamp or Sample Index |
| Measurement | Scopes only; one measurement field per chart |
| Reassign source | When the original source is unavailable in the current Draft or Last Run, select a valid Background present in both |

Changes apply immediately; the card keeps its source label and **Data summary**. Use separate charts for measurements with different units rather than mixing units on one Y-axis.

**Chart types and live updates**

| Background chart type | Updates during a run |
| --- | --- |
| Line | Yes |
| XY Scatter, Column, Area, Bar | No |

Foreground retains all existing chart types.

**Dataset selection rules**

- Initially choose the latest available Dataset for the Background.
- Newer Datasets do not change the current selection.
- Each new Run selects afresh.
- With no Dataset, wait for captured data; never substitute Monitor samples.

### Chart sample count, zoom and raw data

- Background X uses actual Elapsed Time in seconds, Timestamp, or Sample Index. Hover identifies an actual displayed sample.
- Line/Area retain peaks, troughs and endpoints when sampled; Scatter/Column/Bar show representative observations.
- **Data summary** shows Total samples, In range and Plotted, with the current sampling status.
- Line/Area/Column Zoom requests detail for the visible range; Scatter/Bar have no Zoom controls.
- Line **Settings → General → Show All Raw Data** displays all visible samples up to **25,000**.
- Above this limit the Chart shows no points and asks you to narrow Zoom or turn the option off. Full Dataset storage and CSV/XLSX export are unchanged.

- Last Run Charts remain viewable and editable after removing their binding from the current Workflow.
- Display settings never recreate or modify Draft bindings.
- With **Save charts with template** enabled, a Chart referring to a Background missing from the Draft prevents Template Save and identifies the Chart to fix.
- Remove that Chart, select a valid source, or turn off saving Charts.

### Live Monitors and data quality

- When enabled in Setup, **Live Monitors** appears immediately below Charts as a separate expandable framed section with matching inner cards.
- Charts and Live Monitors collapse independently; without any enabled Monitor, the section is hidden.
- Each monitor has a compact **Monitor info** section: numeric monitors describe the latest-1,000-Worker-sample buffer, while Serial RX monitors describe their bounded-byte buffer. Both operate independently of Capture.
- Numeric monitors retain Line appearance, Hover and Zoom, and continue updating while Capture is OFF.
- Worker OFF stops updates; restarting a Worker clears its Monitor.
- A Monitor has no Chart Settings, Add/Remove, saved Chart, PNG, Dataset, Summary, CSV or XLSX, and consumes no Chart slot.

- Summary in Background Output shows Dataset count/min/max/average, status and quality for Meters.
- For Scopes, it shows valid/invalid counts and min/max/average **per Measurement field**.
- The Scopes Output Data table displays the selected fields and leaves invalid values blank, with the reason available on hover.
- **Output Data** uses pages of 100 rows.
- `no_loss_detected` describes the Tool's evidence, not a zero-loss guarantee.

### Data retention and access

- Capture boundaries follow received event processing, not hardware sample time.
- Full captured samples stay in memory for the current run.
- A new run or **Clear Last Run** releases them; there is no history or recovery store.
- Capture Dataset samples do not directly feed Workflow variables, calculations, assertions or ResultRows; use FG/BG Interaction Steps to obtain Background data.

## Background CSV and manual export

- **CSV Export → Stream Background CSV during Capture** is independent of foreground CSV. Choose All Backgrounds or one Background and its output folder. The default is `<application folder>/data`.
- For Scopes, **Scopes CSV columns** selects **Values + units** or **Values + units + validity + reason** before Run; the latter includes per-Measurement quality fields.
- Both formats retain blank values for invalid measurements rather than writing zero. Meters retains its existing five-column CSV.
- Each Capture creates a new CSV; Monitor-only operation creates none.
- Every enabled CSV destination follows the failure policy below and keeps any partial files.

### Manual background dataset export

After the run, use Export settings in Background Output to choose datasets and a format. Partial datasets retained from failed runs can be exported; foreground rows are not required.

| Format | Limits |
| --- | --- |
| CSV | Selected dataset or all datasets whose capture has ended |
| XLSX | Same as CSV; configurable samples per file |
| BIN (Serial RX) | All selected datasets must be Serial; mixed-tool selections cannot use BIN. Writes raw bytes in receive order without headers, delimiters or timestamps. |

- Choose a destination folder; export includes the complete datasets, not just visible rows.
- When a Scopes Dataset is present in the run, **Scopes export columns** lets each manual export choose the same two formats independently of streaming; captured memory data always retains `value`, `unit`, `valid` and `reason`.
- XLSX defaults to 300,000 samples per file; edit **Samples per XLSX file** from 1 to 1,048,575. A selected dataset above 300,000 samples shows an XLSX warning. Larger datasets split into new files without truncation.
- Export names avoid overwriting streaming or previous manual files.
- If a background filename is too long, the application can shorten its prefix while keeping the capture number and any part number. The Dataset ID stays unchanged.
- No Capture OFF or run completion automatically performs manual export.

## Foreground Streaming CSV

Streaming CSV is configured in the Workflow area's **CSV Export** panel. It
is different from exporting a completed run later. The panel starts collapsed
when the application opens. Click its title to expand or collapse it; collapsing
only hides the controls and does not change their values.

Foreground streaming requires at least one Output; Background streaming does
not. Choose one of these foreground modes:

- **Selected Page** — choose one Output Page and optionally choose an output
  folder. Desktop automatically creates a timestamped CSV filename. The
  selected Page is fixed once the run starts.
- **All Pages** — optionally choose an output folder. Desktop creates a
  timestamped destination directory and one CSV file for each Page.

On Linux, Desktop may shorten the template name in a generated file or folder name to leave room for the extension and any number added to avoid overwriting earlier results. The saved template name stays unchanged.

If no folder is selected, Streaming output uses the application's data
folder:

Default output folder: `<application folder>/data`

Streaming behavior:

- Headers are created and flushed before workflow execution.
- Only committed ResultRows are written.
- Each written row is flushed.
- Any enabled CSV creation, write or final-flush failure fails the run, stops further streaming attempts and prevents further ordinary Steps.
- The run performs applicable cleanup for started Workers, including Background cleanup, Electronic Load Input OFF, individual Wavegen channel or Sync shutdown where required, and Powers Safe-Off. A failure before Worker startup does not require an OFF command. If Live OFF cannot be confirmed for Electronic Load or Wavegen, independently verify the physical state or use a cutoff. See [Run Simulation and Live](execution.md).
- This failure handling is independent of Graceful Loop Stop and preserves committed rows, received Background samples and partial CSV files.
- CSV data already written from committed rows remains after workflow failure
  or Stop Workflow / loop Stop.
- Streaming does not produce XLSX files.
- Streaming settings are locked while the run is active.

An effective Workflow Stop retains the active incomplete Capture and its final reported quality when valid termination evidence confirms an intentional shortfall. Previously completed Scopes Capture status and quality stay unchanged. Scopes Measurement IDs must yield unique columns including quality suffixes.
