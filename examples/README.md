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
| [meters-01-dc-voltage](meters-01-dc-voltage/) | Meters 01 · Measure DC voltage once | Meters 01 · 單次直流電壓量測 | Single Instrument | Beginner |
| [meters-02-voltage-trend](meters-02-voltage-trend/) | Meters 02 · Plot repeated voltage readings | Meters 02 · 定時重複量測與趨勢圖 | Single Instrument | Intermediate |
| [meters-03-limit-check](meters-03-limit-check/) | Meters 03 · Check a voltage against inclusive limits | Meters 03 · 量測上下限與合格判斷 | Single Instrument | Intermediate |
| [meters-04-background-capture](meters-04-background-capture/) | Meters 04 · Record a background measurement window | Meters 04 · 背景連續量測與分段擷取 | Single Instrument | Intermediate |
| [meters-05-latest-next](meters-05-latest-next/) | Meters 05 · Read the latest and next background samples | Meters 05 · 前景讀取背景最新值與下一筆 | Single Instrument | Advanced |
| [powers-01-output-measure](powers-01-output-measure/) | Powers 01 · Set and measure a power supply output | Powers 01 · 基本電源設定與輸出控制 | Single Instrument | Beginner |
| [powers-02-voltage-steps](powers-02-voltage-steps/) | Powers 02 · Pair voltage steps with measured readings | Powers 02 · 電壓階梯掃描與讀值配對 | Single Instrument | Intermediate |
| [powers-03-channel-sequence](powers-03-channel-sequence/) | Powers 03 · Sequence two supply channels | Powers 03 · 多通道電源啟動與關閉順序 | Single Instrument | Intermediate |
| [powers-04-protection-check](powers-04-protection-check/) | Powers 04 · Check power supply protection flags | Powers 04 · 保護狀態檢查與異常判斷 | Single Instrument | Intermediate |
| [scopes-01-basic-measure](scopes-01-basic-measure/) | Scopes 01 · Set up a channel and measure peak-to-peak voltage | Scopes 01 · 基本波形設定與峰對峰電壓量測 | Single Instrument | Beginner |
| [scopes-02-edge-single-wait](scopes-02-edge-single-wait/) | Scopes 02 · Wait for an edge trigger and handle a timeout | Scopes 02 · 邊緣觸發與單次觸發等待 | Single Instrument | Intermediate |
| [scopes-03-measure-validity](scopes-03-measure-validity/) | Scopes 03 · Check validity across multiple measurements | Scopes 03 · 多項波形量測與有效性判斷 | Single Instrument | Intermediate |
| [scopes-04-multichannel-capture](scopes-04-multichannel-capture/) | Scopes 04 · Capture waveforms from two channels | Scopes 04 · 多通道波形檔案擷取 | Single Instrument | Intermediate |
| [scopes-05-autoscale-screenshot](scopes-05-autoscale-screenshot/) | Scopes 05 · Run AutoScale and save a screenshot | Scopes 05 · 自動調整與螢幕截圖 | Single Instrument | Beginner |
| [scopes-06-background-cycles](scopes-06-background-cycles/) | Scopes 06 · Inspect background measurement cycles | Scopes 06 · 背景連續量測與資料品質 | Single Instrument | Intermediate |
| [serial-01-text-loopback](serial-01-text-loopback/) | Serial 01 · Send text and receive a fixed-length reply | Serial 01 · 文字傳送與固定長度接收 | Single Instrument | Beginner |
| [serial-02-byte-decode](serial-02-byte-decode/) | Serial 02 · Send one byte and decode the returned hex | Serial 02 · 單一位元組傳送與 HEX 解析 | Single Instrument | Intermediate |
| [serial-03-send-file](serial-03-send-file/) | Serial 03 · Send a file and verify the byte count | Serial 03 · 傳送檔案與位元組數確認 | Single Instrument | Beginner |
| [serial-04-query-parse](serial-04-query-parse/) | Serial 04 · Parse a delimited query reply | Serial 04 · 查詢、結束標記與數值解析 | Single Instrument | Intermediate |
| [serial-05-background-tx-rx](serial-05-background-tx-rx/) | Serial 05 · Send while receiving and inspect buffered events | Serial 05 · 背景接收、前景派送與緩衝區 | Single Instrument | Advanced |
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
| [electronicload-01-cc-measure](electronicload-01-cc-measure/) | Electronic Load 01 · Set a constant-current load and measure | Electronic Load 01 · 定電流負載與輸入控制 | Single Instrument | Beginner |
| [electronicload-02-mode-readback](electronicload-02-mode-readback/) | Electronic Load 02 · Compare fixed load modes by readback | Electronic Load 02 · 不同負載模式與設定回讀 | Single Instrument | Intermediate |
| [electronicload-03-current-steps](electronicload-03-current-steps/) | Electronic Load 03 · Measure a series of load current steps | Electronic Load 03 · 階梯式負載變化與量測 | Single Instrument | Intermediate |
| [electronicload-04-input-protection](electronicload-04-input-protection/) | Electronic Load 04 · Inspect load input and protection without writing | Electronic Load 04 · 唯讀檢查負載輸入與保護狀態 | Single Instrument | Intermediate |
| [integration-01-dc-voltage](integration-01-dc-voltage/) | Integration 01 · DC voltage measurement with Powers and Meters | 整合 01 · Powers 與 Meters 直流電壓量測 | Multi-Instrument Integration | Beginner |
| [integration-02-wavegen-scopes](integration-02-wavegen-scopes/) | Integration 02 · Frequency sweep with Wavegen and Scopes | 整合 02 · Wavegen 與 Scopes 掃頻量測 | Multi-Instrument Integration | Intermediate |
| [integration-03-wavegen-meters](integration-03-wavegen-meters/) | Integration 03 · Meter readings by frequency with Wavegen and Meters | 整合 03 · Wavegen 與 Meters 按頻率記錄讀值 | Multi-Instrument Integration | Intermediate |
| [integration-04-powers-load-sequence](integration-04-powers-load-sequence/) | Integration 04 · Start, measure and shut down a supply and load | 整合 04 · 電源與負載的啟動、量測及關閉 | Multi-Instrument Integration | Beginner |
| [integration-05-powers-meters-steps](integration-05-powers-meters-steps/) | Integration 05 · Pair voltage steps with meter readings | 整合 05 · 電壓階梯與電表讀值配對 | Multi-Instrument Integration | Intermediate |
| [integration-06-powers-scopes-capture](integration-06-powers-scopes-capture/) | Integration 06 · Capture a waveform after enabling the supply | 整合 06 · 電源輸出開啟後擷取波形 | Multi-Instrument Integration | Intermediate |
| [integration-07-load-meters-steps](integration-07-load-meters-steps/) | Integration 07 · Measure voltage at different load settings | 整合 07 · 負載變化與外部電壓量測 | Multi-Instrument Integration | Intermediate |
| [integration-08-serial-meters-check](integration-08-serial-meters-check/) | Integration 08 · Send a command and check the measured voltage | 整合 08 · 傳送指令後量測並判定電壓 | Multi-Instrument Integration | Intermediate |
| [integration-09-powers-load-meters](integration-09-powers-load-meters/) | Integration 09 · Measure voltage before, during and after loading | 整合 09 · 電源、負載與電表的三階段量測 | Multi-Instrument Integration | Advanced |

Single-instrument Examples have their own tool numbering (at most ten per tool);
multi-instrument Integration Examples are numbered separately. Empty series do
not need placeholders. Both editions use the same Template and resources.

- Meters 01–05 cover single readings, elapsed-time trends, inclusive limits,
  background capture, and Latest / Next background events.
- Powers 01–04 cover output enable/disable, voltage steps, two-channel
  sequencing, and read-only protection status.
- Scopes 01–06 cover setup/measurement, trigger outcome, validity, multichannel
  waveform files, screenshots, and background cycles. Waveform CSV, metadata
  and PNG are generated into the operator's local output folder, not packaged
  execution resources.
- Serial 01, 02, 04 and 05 cover loopback text, single-byte decoding, delimited
  queries, and background RX with foreground TX dispatch and buffer access.
- Electronic Load 01–04 cover CC control, fixed-mode readback, current steps,
  and read-only input/protection status.
- Background Datasets are distinct from foreground Output rows. Capture OFF
  stops recording; Worker OFF releases the source. Simulation exercises confirm
  software result flow only, not physical behavior, timing or safety.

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

- Integration 04 sequences supply and load ON, measurement and OFF. Integration
  05 pairs supply voltage requests and two independent measurements; 07 pairs
  load current steps with meter voltage. Integration 06 captures a waveform
  after supply output enable and inspects the newly generated CSV/metadata
  pair; it does not synchronize to the power-on edge. Integration 08 separates
  text transmission byte count from measurement and inclusive threshold
  judgement; sending is not receiver acknowledgement. Integration 09 compares
  three distinct meter readings before, during and after loading, with signed
  differences. Each Tool runs an independent Simulation: none models shared
  circuitry or proves physical safety.
