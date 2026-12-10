# Troubleshooting and Safety

<!-- help-source -->

## Common problems at a glance

| Symptom | First check |
| --- | --- |
| Tool not configured or EXE rejected | Correct CLI/Worker EXE, version and compatibility |
| Missing / Not a file | Whether the executable moved |
| Live Resource missing/unsaved/duplicate | Setup address and Save Resource |
| Simulation asks for sample count | Meters SIM Max Samples |
| Electronic Load ASRL not found | System VISA, authorized ports, updated EXE supporting combined discovery |
| Electronic Load OFF unconfirmed | Independently verify the physical state or use a cutoff |
| Export unavailable | Run ended and exportable data exists |
| Streaming CSV failed | Error details and destination folder |
| Application cannot start | WebView2 Runtime and startup details |

### Tool shows Not configured

In **Tools**, select the Tool Type under **Select tool to add** and use **Add Tool** to
configure the correct external executable.

### Selected executable is rejected

The executable may have the wrong manifest Tool ID or an incompatible Worker.
Select the executable for the intended Tool Type.

### Executable shows Missing or Not a file

The saved path no longer exists or does not identify a file. Use **Change
Path...** to select the current executable; Desktop does not silently search
for a replacement.

### Live Resource is missing

In **Setup**, select or enter the resource for the referenced Tool Instance
and save it before running Live.

### Live Resource changes are unsaved

Use **Save Resource**, then start Live again so the confirmation uses the
persisted backend, resource and identity. Changing the backend clears the drafts;
list or enter the resource again before saving.

### Duplicate Live Resource

Different referenced Tool Instances cannot point to the same resource in one
Live run. Assign distinct resources.

### Simulation asks for Meters sample counts

Enter the per-instance SIM Max Samples or Cancel. This does not change the
Unlimited While. Custom modes are available only in Background.

### Manual export is unavailable

Wait for the run to finish, then check the export source:

| Source | What to check |
| --- | --- |
| Foreground Output | The selected scope must contain committed rows; zero-row selections cannot be exported. See [Output Data and Export](results-and-export.md). |
| Background Output | Select a dataset or all datasets whose capture has ended; no foreground rows are required. BIN requires all selected datasets to be Serial; XLSX requires a valid samples-per-file value. See [Background acquisition and export](background-streaming.md). |

Failed or incomplete runs can still export eligible partial results.

### Streaming CSV failed

A CSV creation, write or final-flush error fails the run and triggers safety
cleanup. Committed rows, received Background samples and partial CSV files
remain available for inspection and manual export.

### WebView2 is missing

Use the native warning's Yes action to open Microsoft's official WebView2
download page, install or repair the system runtime, then restart the
application. If a Startup failed dialog appears after the availability check,
keep its Details text for diagnosis and make sure Windows is supported and
WebView2 is installed and up to date.

### Electronic Load ASRL resource not found

- Verify System VISA and that the ports are authorized.
- Older EXEs scan USB only; use an updated EXE supporting combined USB/ASRL discovery.
- If discovery is incomplete, inspect the available results and error notice. Select a device and use **Save Resource** to identify it again.

### Electronic Load OFF unconfirmed

Do not treat Stop or Worker exit as OFF. Independently verify the physical load state or use an independent cutoff. See [Run Simulation and Live](execution.md) for cleanup feedback and [Tool Setup and Instances](tool-setup.md) for protection and VON settings.

## Safety notes

- Live mode can affect connected hardware.
- Verify every Live Resource before confirmation.
- Powers output writes require Live confirmation and runtime authorization.
- Electronic Load control instances must start with confirmed Input OFF; Live Input ON requires run confirmation and explicit step dispatch. Prepare an independent cutoff.
- Run-level Powers `safe-off` is cleanup behavior; it does not replace the
  external tool's or instrument's safety requirements.
- For Meters DC Current with the 10 A terminal, verify the physical lead
  connection before confirming Live.
- External tools remain responsible for instrument-specific limits and safety
  behavior.
