# Official Desktop Examples

Each example has a shared `template.json` and, when needed, a `resources`
directory. `en/` and `zh-TW/` hold the localized manifests and documents.
Keep active document identities aligned with the shared Template.

Desktop's normal Rust build assembles each edition, validates it in Strict mode
and embeds the resulting archives. The source JSON and resources are the
reviewable inputs. Generated archives are build outputs.

Official catalogue (English / Traditional Chinese):

| Source | English title | 繁體中文標題 | Category | Difficulty |
| --- | --- | --- | --- | --- |
| [serial-03-send-file](serial-03-send-file/) | Serial 03 · Send a file and verify the byte count | Serial 03 · 傳送檔案與位元組數確認 | Single Instrument | Beginner |
| [wavegen-01-sine](wavegen-01-sine/) | Wavegen 01 · Sine and output control | Wavegen 01 · 正弦波與輸出控制 | Single Instrument | Beginner |
| [wavegen-02-pulse](wavegen-02-pulse/) | Wavegen 02 · Square and pulse timing | Wavegen 02 · 方波與脈衝時序 | Single Instrument | Beginner |
| [wavegen-03-output](wavegen-03-output/) | Wavegen 03 · Output settings | Wavegen 03 · 輸出設定 | Single Instrument | Beginner |
| [wavegen-04-readback](wavegen-04-readback/) | Wavegen 04 · Status and independent readback | Wavegen 04 · 狀態與獨立讀回 | Single Instrument | Beginner |
| [wavegen-05-modulation](wavegen-05-modulation/) | Wavegen 05 · Amplitude and frequency modulation | Wavegen 05 · 振幅與頻率調變 | Single Instrument | Intermediate |
| [wavegen-06-burst](wavegen-06-burst/) | Wavegen 06 · Counted burst with a bus trigger | Wavegen 06 · 以匯流排觸發計數突發 | Single Instrument | Intermediate |
| [wavegen-07-sweep](wavegen-07-sweep/) | Wavegen 07 · Linear and logarithmic sweeps | Wavegen 07 · 線性與對數掃頻 | Single Instrument | Intermediate |
| [wavegen-08-list](wavegen-08-list/) | Wavegen 08 · Reuse a frequency list | Wavegen 08 · 重用頻率列表 | Single Instrument | Intermediate |
| [wavegen-09-dual](wavegen-09-dual/) | Wavegen 09 · Two channels and joint output | Wavegen 09 · 雙通道與聯合輸出 | Single Instrument | Intermediate |
| [wavegen-10-sync](wavegen-10-sync/) | Wavegen 10 · Sync connector and phase synchronization | Wavegen 10 · 同步接頭與相位同步 | Single Instrument | Intermediate |
| [integration-01-dc-voltage](integration-01-dc-voltage/) | Integration 01 · DC voltage measurement with Powers and Meters | 整合 01 · Powers 與 Meters 直流電壓量測 | Multi-Instrument Integration | Beginner |
| [integration-02-wavegen-scopes](integration-02-wavegen-scopes/) | Integration 02 · Frequency sweep with Wavegen and Scopes | 整合 02 · Wavegen 與 Scopes 掃頻量測 | Multi-Instrument Integration | Intermediate |
| [integration-03-wavegen-meters](integration-03-wavegen-meters/) | Integration 03 · Meter readings by frequency with Wavegen and Meters | 整合 03 · Wavegen 與 Meters 按頻率記錄讀值 | Multi-Instrument Integration | Intermediate |

Single-instrument Examples have their own tool numbering (at most ten per tool);
multi-instrument Integration Examples are numbered separately. Empty series do
not need placeholders. Both editions use the same Template and resources.

- Serial 03 sends the packaged `41 42 0D 0A` payload using Serial Foreground
  Simulation. The Output records the returned byte count; it does not prove
  reception or processing.
- Wavegen 01–10 cover basic signals, output settings, independent readback,
  modulation, burst, sweep, list reuse, two channels and Sync.
- Integration 01 uses the stateful Powers Simulation API and a Meters single
  reading; the chart displays the actual independent Meters Simulation result.
  Integration 02 and 03 pair programmed frequencies with independent Scopes
  CH1 Vpp and Meters DC voltage readings respectively. The scatter charts
  illustrate data flow without deriving electrical gain. The independent
  simulations do not model an electrical connection.
