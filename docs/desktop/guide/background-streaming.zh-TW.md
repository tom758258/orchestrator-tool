# 背景擷取與 CSV

<!-- help-source -->

## 背景擷取的基本概念

當前景工作流程正在做其他事時，背景 Worker 可以持續量測或接收資料。Worker、Capture、Live Monitor 與 Data Buffer 是不同功能。

```text
Background Worker（持續取得資料）
    +-- Capture -> Dataset -> Output Data / 匯出
    +-- Live Monitor -> 即時監看（有限資料）
    +-- Data Buffer -> 前景流程取用
```

| 功能 | 用途 |
| --- | --- |
| Worker | 啟動及停止背景資料來源 |
| Capture | 將資料記錄為一組獨立 Dataset |
| Live Monitor | 即時查看最近資料，不是完整記錄 |
| Data Buffer | 選用的前景／背景資料交換區 |

Capture OFF 不等於 Worker OFF。關閉 Capture 時，Worker 及 Monitor 仍可繼續。

### 各工具支援的背景功能

| 功能 | Meters | Scopes | Serial | Powers / Electronic Load / Wavegen |
| --- | --- | --- | --- | --- |
| 背景來源 | 支援 | 數值量測 | RX | 不支援 |
| Capture / Monitor | 支援 | 支援 | 支援 | 不支援 |
| 背景命令（BG Command） | Software Simple | 不支援 | Send / Send File | 不支援 |
| 取得最新資料（Get Latest） / 等待下一筆（Wait Next） | 支援 | 支援 | 支援 | 不支援 |
| 數值背景圖表 | 支援 | 支援 | 不支援 | 不支援 |

Serial 的設定及通訊範例請參閱 [Serial 步驟](../steps/serial.zh-TW.md)。

### 啟用及設定背景來源

- 在 **Tool Setup** 中，Meters、Scopes 或 Serial 實例可勾選 **Enable Background Streaming**。
- Meters 提供六種背景量測模式； Scopes Background 支援唯讀的數值 Measure Cycle，不包含 Screenshot 或 Waveform Capture。
- Powers、Electronic Load 與 Wavegen 不支援 Background。
- 背景 Instance 不可同時供前景工具步驟使用。
- 切換用途時會保留既有步驟，請在執行前處理畫面提示的衝突；取消 Background 後，須選擇 Single 才能用於前景 Measure。
- 同一次執行中的兩個 Instance 不可共用同一個 Live Resource。

### Scopes：量測週期

- 來源可選 **Finite** 或 **Infinite**。
- Scopes 的 Finite **Cycles** 是完整量測 Cycle 數量，每個 Cycle 可包含多個 Channel／Item 組合；Infinite 持續執行，直到 Worker OFF 或 Stop Workflow。
- **Measure interval (seconds)** 預設 1 秒，代表每個完整 Cycle 結束後的等待時間，不保證固定採樣率。
- 在 **Measurements** 新增或移除量測項目，依 Scopes capabilities 為每個項目選擇 **Channel** 與 **Item**；每項有內部穩定 ID。
- Cycle 內的項目依序讀取，不是同時量測。
- 最終機型／項目／參數支援由 Scopes Tool 驗證。

### Meters：筆數及觸發

- Meters 的有限 Simple 模式設定 **Max Samples**；有限 Custom 模式設定 **Trigger Count**，每次觸發取得 **Sample Count** 筆。
- 無限 Custom 必須明確勾選 **Allow Buffer Overflow Risk**。
- 背景無限擷取不會套用隱藏的 Simulation 筆數上限。

- **Software** 與 **Software Custom** 預設使用 **Timer Interval (ms)**，初始值為 **1000**。
- 來源就緒後送出第一次觸發；收到一筆讀值或完整一批 Custom 讀值後，等待指定間隔才送出下一次。
- 這是完成量測後的等待時間，不保證固定取樣頻率。
- Capture OFF 後仍持續觸發，也可繼續更新 Live Monitor。
- Worker OFF、Stop Workflow、來源完成或失敗時停止觸發。
- 觸發遭拒或量測逾時會使執行失敗，並保留已取得的資料。
- Software Simple 可勾選 **Trigger with BG Command**，改由 Workflow 命令觸發；使用前請先在 Workflow 啟用 FG/BG Interaction。

- **External** 與 **External Custom** 在 Live 使用接入的實體觸發訊號； Simulation 會對支援的型號自動產生虛擬觸發，例如 34461A。
- 34460A 不支援 External。
- Slope 與 Delay 設定會交給工具處理；Simulation 不驗證實體觸發時序。

### 選用即時監看

- **Live Monitor** 可選，預設不勾選。
- Scopes Monitor 可用 **Measurement** 選擇單一數值欄位繪圖，且獨立於 Capture；無效讀值不會當成 0 繪製。
- [Meters 量測設定](tool-setup.zh-TW.md) 的 Allow Risk 警告適用於背景 Custom 模式。
- Stop 無法恢復遺失的讀值；停止後請核對擷取筆數與資料品質。

## 背景步驟與執行順序

| 步驟 | 功能 |
| --- | --- |
| 背景 Worker ON（Background Worker ON） | 啟動資料來源；可選同時 Capture ON |
| 背景擷取 ON（Background Capture ON） | 開始一組新的 Dataset |
| 背景擷取 OFF（Background Capture OFF） | 完成該 Dataset，不停止 Worker |
| 背景 Worker OFF（Background Worker OFF） | 停止並釋放來源；可選同時 Capture OFF |

例如：Worker ON（同時 Capture ON）→ Wait → Capture OFF → Worker OFF（取消同時 Capture OFF）。有限來源必須遵守設定筆數；若需要提早結束，使用 Stop Workflow。

加入以下工作流程步驟，再於步驟屬性選擇 Background：

- **Worker ON**：執行到該 Step 才啟動來源。Scopes 會先啟動等待狀態的
  Streaming Worker、完成現有 Scopes Setup，再開始 Measure Streaming。
  「同時 Capture ON」預設不勾選；勾選可保留來源啟動時的第一批 Samples。
- **Capture ON**：在持續執行的 Worker 上建立新的獨立 Dataset。
- **Capture OFF**：完成該 Dataset 與選配的 Streaming CSV；不停止 Worker，
  也不自動另做 Manual Export。
- **Worker OFF**：釋放來源。「同時 Capture OFF」預設勾選；若先前已明確
  Capture OFF，請取消勾選。有限來源尚未達到設定筆數就執行 Worker OFF，
  會使執行失敗；若要提早結束並保留部分資料，請使用 **停止工作流程（Stop Workflow）**。

### 有限來源與停止限制

- 重複 ON/OFF 會造成 Step Error。
- 有限來源自然結束時會接收尾端資料並完成 Dataset。
- 之後第一次 Capture OFF 是確認自動收尾，第一次 Worker OFF 是釋放來源；第二次明確 OFF 才會失敗。
- 已結束的來源不能再 Capture ON，必須先 Worker OFF 再重新 Worker ON。
- 所有 Run 結束路徑（包含失敗）都會清理尚在執行的 Worker，並執行適用的 Electronic Load Input OFF 安全收尾與 Powers Safe-Off。安全規則請參閱[模擬與真實硬體執行](execution.zh-TW.md)。
- 若背景 Worker 準備失敗，後續關閉也失敗，執行結果會同時顯示兩項錯誤。再次執行 Live 前請先確認設備狀態。

選用的 FG/BG Data Buffer 與 Capture、Live Monitor 獨立。固定容量、
FIFO／Ring 模式、Overflow 與讀取規則請見
[前景／背景互動步驟](../steps/background.zh-TW.md)。

## 查看背景資料

- **輸出（Output）** 同頁包含 **圖表（Charts）**、有啟用 Monitor 才顯示的 **即時監視器（Live Monitors）**、**前景輸出（Foreground Output）**、**背景輸出（Background Output）**，各自可收合。
- 只有 Background 的 Run 也能使用 Charts 與 Background Output。
- 該次 Last Run 有 Background Binding 才顯示 Background Output；之後修改 Draft 不會隱藏既有結果。
- Background Output 的 Background／Capture Dataset 選擇控制其 Summary、Output Data 與匯出，與每張圖的選擇互相獨立。

**輸出來源與資料呈現**

| 項目 | 前景輸出 | 背景輸出 |
| --- | --- | --- |
| 來源（Source） | 輸出頁面（Output Page）、目前頁面編號與提示 | Background、擷取資料集（Capture Dataset）、Worker 狀態 |
| 選擇影響 | 摘要（Summary）、輸出資料（Output Data）、選定 Page 的匯出 | Summary、Output Data、匯出；不影響各圖表選擇 |
| 匯出設定（Export settings） | 位於輸出資料（Output Data）下方；提示選擇檔案或資料夾 | 位於 Output Data 下方；一律選擇資料夾，匯出按鈕顯示格式 |

- 背景數值 Summary 與 Output Data 使用與前景相同樣式的表格；Auto、Fixed、Raw 數值顯示共用設定，不改變儲存資料或匯出精度。
- Summary 僅顯示 Dataset 已有的統計值（Scopes 包含有效及無效筆數）；Serial RX 顯示事件數及位元組數。
- 背景資料每頁 100 筆，獨立於前景 Output Pages；Dataset 超過 100 筆才顯示分頁控制。
- Background 與 Capture Dataset 在空間足夠時並排，窄視窗時換行。匯出完整選定或全部 Dataset，不只匯出可見資料列。

### 建立背景圖表

1. 在 **圖表（Charts）** 開啟 **圖表設定（Chart settings）**。
2. 將 **前景／背景（Ground）** 選為背景（Background）；若要繪製前景輸出頁面（Output Page），則選前景（Foreground）。
3. 在 **頁面（Page）** 選擇背景資料來源或前景輸出頁面（Output Page）。
4. 按 **+ 新增圖表（+ Add Chart）**。

- 每張圖表顯示彩色的 Foreground／Background 來源標籤及 Page／Background ID。
- Charts 右上角顯示 **將圖表儲存於範本（Save charts with template）** 與共用圖表數量。
- 前景及背景圖表集中依圖表編號排列，不因來源分組；背景圖表可全部移除至零張。

**背景圖表操作**

| 操作 | 用途 |
| --- | --- |
| 匯出 PNG（Export PNG） | 匯出圖表 |
| 設定（Settings） | 設定圖型及顯示方式 |
| 來源設定（Source settings） | 設定資料來源 |
| 移除（Remove） | 移除圖表 |

**來源設定（Source settings）**

| 欄位 | 說明 |
| --- | --- |
| 背景（Background） | 建立時指定，唯讀 |
| 擷取資料集（Capture Dataset） | 選擇擷取資料集 |
| X 軸資料（X-axis data） | 經過時間（Elapsed Time）、時間戳記（Timestamp）或樣本索引（Sample Index） |
| 量測（Measurement） | 僅 Scopes 提供；每張圖只繪製單一量測欄位 |
| 重新指定來源（Reassign source） | 原來源在目前 Draft 或 Last Run 中不再可用時，重新選擇兩者皆有效的背景（Background） |

變更立即套用，保留來源標籤與 **資料摘要（Data summary）**。不同量測單位請使用不同圖表，不混用同一條 Y 軸。

**圖型及即時更新**

| 背景圖型 | 執行中即時更新 |
| --- | --- |
| 折線圖（Line） | 支援 |
| XY 散佈圖（XY Scatter） | 不支援 |
| 直條圖（Column） | 不支援 |
| 面積圖（Area） | 不支援 |
| 橫條圖（Bar） | 不支援 |

Foreground 保留原有所有圖型。

**Dataset 選擇規則**

- 首次有資料時選擇該 Background 最新的 Dataset。
- 新增 Dataset 不會自動切換目前選擇。
- 新 Run 會重新選取。
- 沒有 Dataset 時等待擷取資料，不以 Monitor Samples 替代。

### 圖表的資料量、縮放與原始值

- Background X 軸使用實際的 Elapsed Time（秒）、Timestamp 或 Sample Index；Hover 顯示實際繪製 Sample。
- 抽樣時 Line／Area 保留峰值、谷值與端點；Scatter／Column／Bar 顯示代表性觀測值。
- **資料摘要（Data summary）** 以 Total samples、In range、Plotted 顯示資料筆數及既有抽樣狀態。
- Line／Area／Column 的 Zoom 會重新查詢可視範圍；Scatter／Bar 沒有 Zoom。
- Line 的 **Settings → General → Show All Raw Data** 可完整顯示可視範圍內最多 **25,000** 筆 Samples；超限時不繪製資料，並提示縮小 Zoom 或關閉此選項。
- 完整 Dataset 保存與 CSV／XLSX 匯出不受繪圖上限影響。

- Last Run 圖表在目前 Workflow 移除 Binding 後仍可查看與修改顯示設定，不會重建或改寫 Draft Binding。
- 若啟用 **將圖表儲存於範本（Save charts with template）**，而圖表引用的 Background 已不在 Draft，Template Save 會被阻止並指出需修正的圖表。
- 可移除該圖、選擇有效來源，或關閉保存圖表設定。

### 即時監看與資料品質

Setup 啟用 **Live Monitor** 後，**即時監視器（Live Monitors）** 會在 Charts 下方獨立顯示，使用與 Charts 相同的外框與內部卡片樣式，兩區可各自收合；沒有啟用 Monitor 時整區隱藏。

每張 Monitor 使用精簡的 **監視器資訊（Monitor info）** 說明：數值 Monitor 為最新 1,000 筆 Worker Samples 的緩衝上限，Serial RX 則為最近的有限長度 Bytes；兩者皆獨立於 Capture。

數值 Monitor 保留原本 Line 外觀、Hover 與 Zoom，Capture OFF 時仍可更新；Worker OFF 後停止更新，新 Worker Runtime 會清空 Buffer。

它沒有 Chart Settings、Add／Remove、Saved Chart、PNG、 Dataset、Summary、CSV 或 XLSX，也不占圖表額度。

Background Output 的 Summary 對 Meters 顯示 Dataset 筆數、最小／最大／平均值、狀態與品質；Scopes 則依 **Measurement** 分別顯示有效／無效數量與有效值的最小／最大／平均值。

Scopes 的 Output Data 會顯示選定的多個量測欄位，無效值留空，並可將滑鼠移到欄位上查看無效原因。

**Output Data** 每頁 100 筆。
`no_loss_detected` 代表 Tool 的證據範圍，並非零遺失保證。

### 資料保留與取用

- Capture 邊界依接收事件的處理順序，不代表硬體採樣時刻。
- 完整 Samples 保留於本次 Run 的記憶體；新 Run 或 **清除上次執行（Clear Last Run）** 會釋放，沒有 History 或 Recovery Store。
- Capture Dataset 的 Samples 不會直接提供給 Workflow Variables、Calculation、 Assert 或 ResultRows；需透過 FG/BG Interaction Steps 取得背景資料。

## 背景 CSV 與手動匯出

- **CSV Export → Stream Background CSV during Capture** 與前景 CSV 獨立。
- 可選 All Backgrounds 或單一 Background，並各自選擇輸出資料夾；預設 `<application folder>/data`。
- Scopes 的 **Scopes CSV columns** 可在 Run 前選擇 **數值 + 單位（Values + units）**（精簡）或 **數值 + 單位 + 有效性 + 原因（Values + units + validity + reason）**（含品質），後者會額外輸出每個 Measurement 的有效性及無效原因。
- 兩種模式都不會把無效值寫成 0；Meters 原本的五欄 CSV 不變。
- 每次 Capture 建立新 CSV；只使用 Monitor 不產生 CSV。
- 所有啟用的 CSV 目的地適用下方失敗政策，並保留部分檔案。

### 手動匯出背景資料集

Run 結束後，在背景輸出（Background Output）的匯出設定選擇資料集及格式。可匯出失敗 Run 已保留的部分 Dataset，不需要前景資料列。

| 格式 | 限制 |
| --- | --- |
| CSV | 選取的或所有已結束擷取的資料集 |
| XLSX | 同 CSV；每檔樣本數可調整 |
| BIN（Serial RX） | 所選資料集必須全部為 Serial；混合工具的選擇不可匯出 BIN。依接收順序寫入原始位元組，無標頭、分隔符或時間戳記。 |

- 選取目的資料夾，匯出完整 Dataset，而非僅目前顯示的資料列。
- 本次 Run 有 Scopes Dataset 時，**Scopes 匯出欄位（Scopes export columns）** 可在每次手動匯出獨立選擇精簡或含品質格式；不必與 Streaming CSV 相同。
- 記憶體中的 Dataset 始終保留 `value`、`unit`、`valid` 與 `reason`。
- XLSX 每檔預設 300,000 筆，**每個 XLSX 檔案的樣本數（Samples per XLSX file）** 可調整為 1 到 1,048,575。選取的 Dataset 超過 300,000 筆時顯示 XLSX 警告；較大的 Dataset 會分檔而不截斷。
- 檔名避免覆寫 Streaming 或先前 Manual 檔案。
- 若背景檔名過長，應用程式可縮短檔名前段，保留擷取序號與分檔序號。資料集 ID 維持不變。
- Capture OFF 與 Run 結束都不會自動執行 Manual Export。

## 前景 Streaming CSV

Streaming CSV 在 Workflow 區域的 **CSV 匯出（CSV Export）** panel 設定，和 run 完成後再做的
manual export 不同。此區塊在程式啟動時預設收合，點擊標題可展開或收合；收合只會
隱藏控制項，不會改變其設定值。

前景 Streaming 至少需要一個 Output；Background Streaming 不受此限制。
前景可選擇：

- **選取的頁面（Selected Page）** — 選一個 Output Page，可選擇是否指定輸出資料夾。
  Desktop 會自動產生 timestamped CSV 檔名。Run 開始後選取的頁面（Selected Page）會固定。
- **所有頁面（All Pages）** — 可選擇是否指定輸出資料夾。Desktop 會建立 timestamped
  destination directory，並為每個 Page 建立一份 CSV。

在 Linux 上，Desktop 可能會縮短自動產生的檔名或資料夾名稱中的範本名稱，為副檔名與避免覆寫所需的序號預留空間。已儲存的範本名稱維持原樣。

若未指定輸出資料夾，Streaming 資料會儲存在應用程式所在目錄的 data 資料夾。

預設輸出資料夾：`<application folder>/data`

Streaming behavior：

- Workflow execution 前建立並 flush header。
- 只有 committed ResultRows 會寫入。
- 每筆寫入的 row 都會 flush。
- 已啟用的 CSV 若建立、寫入或最後 flush 失敗，Run 會失敗，停止後續串流寫入及普通步驟。
- 對已啟動的 Worker 執行適用的清理，包含 Background 收尾、Electronic Load Input OFF、分別關閉本次負責的 Wavegen 通道或 Sync，以及 Powers Safe-Off。
- 若在 Worker 啟動前已失敗，則不需派送 OFF。
- 實機 Electronic Load 或 Wavegen 無法確認 OFF 時，須獨立確認實體狀態或使用切斷措施。請參閱[模擬與真實硬體執行](execution.zh-TW.md)。
- 此失敗處理與 Graceful Loop Stop 獨立，保留已提交的資料列、已收到的 Background Samples 與部分 CSV。
- Workflow failure、Stop Workflow 或迴圈 Stop 後，已寫入的 committed CSV data 不會被刪除。
- Streaming 不產生 XLSX。
- Run 進行中會鎖定 streaming settings。

有效的 Workflow Stop 須有正確終止證據才保留有意短少的當前未完成 Capture 與最後回報品質；先前已完成的 Scopes Capture 狀態與品質不變。Scopes Measurement ID 展開含品質字尾的欄名必須唯一。
