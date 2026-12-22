# Official Desktop Examples

Each example has a shared `template.json` and, when needed, a `resources`
directory. `en/` and `zh-TW/` hold the localized manifests and documents.
Keep active document identities aligned with the shared Template.

Desktop's normal Rust build assembles each edition, validates it in Strict mode
and embeds the resulting archives. The source JSON and resources are the
reviewable inputs. Generated archives are build outputs.

- **Basic DC Voltage Measurement** uses the stateful Powers Simulation API and
  the Meters single reading. The independent simulations do not model an
  electrical connection. The chart displays the actual Meters Simulation result.
- **Serial Send File** sends the packaged `41 42 0D 0A` payload using Serial
  Foreground Simulation. The Output records the returned byte count.
- **Wavegen 01–12** cover basic signals, output settings, independent readback,
  modulation, burst, sweep, list reuse, two channels and Sync. The final two
  pair programmed frequencies with independent Scopes and Meters simulations.
  Their scatter charts illustrate data flow without deriving electrical gain.
