# Electronic Load Actions

<!-- help-source -->

## Configure the device

In **Tools**, choose Electronic Load and select `electronicload-tool.exe`
from the extracted Windows bundle. Keep the full bundle together. Then add an
Electronic Load instance in **Setup**. You can add more than one instance.

- Expand **Protection Setup** or **Auxiliary Setup** with **+**. The collapsed
  Tool Instance shows which protection, average, and VON settings are configured.
- **Protection Setup** applies only the settings you enter. Use **Protection
  Status** to read the settings and active conditions. **Clear Protection**
  requires confirmation and Input OFF and shows the resulting Input and condition.
- **Auxiliary Setup** applies average count and VON at the start of a Run. Leave
  them unset to keep the device settings. Enter a whole average count within the
  displayed model range. **Average Status** and **VON Status** show the values
  read from the selected device or simulator without updating the Template.
  Live VON requires Fixed CC and Input, Short, Transient, and Timer OFF.
- **Live Device** uses System VISA. Use **Scan USB** for USB responders or
  **List ASRL ports** for passive enumeration. Select an address and use
  **Identify and Save Resource**. Simulation does not require a physical
  device. **Read & Drain Errors** consumes queued errors when selected.
  If the read limit is reached, queue clearing remains unconfirmed.

| Action | Use |
| --- | --- |
| Set Load | Select CC, CV, CR, CW or CR-LED. Select Range when applicable. CC can apply a pair of rise and fall slew rates. CR-LED requires Vdrop. |
| Input ON | Enable the load after confirming the Live Run. |
| Input OFF | Disable the load and require OFF confirmation. |
| Measure | Read voltage, current and power. Power may be a recent reading acquired separately. |
| Input State | Read actual Input state. |
| Readback | Read the active configuration. |
| Protection Status | Read settings and condition while preserving the event queue. |

Start in Simulation with **Set Load → Input ON → Measure → Input OFF**.
Use **Previous Step Result** to select Voltage (V), Current (A), or Power (W)
from Measure for an Output. Show the Output in the existing Chart or export
it to CSV.

In Live, an instance with any control Action or applied setup must start with
Input OFF. An instance used by read-only Actions can observe an existing load
and leaves its Input state as it was. CR-LED, Slow Rise, and Timer can restrict
the available operations. The Tool reports incompatible settings. Check the
source and DUT limits and have an independent cutoff before running live
Input ON. If a Run reports unconfirmed OFF, use independent physical
verification or cutoff.
