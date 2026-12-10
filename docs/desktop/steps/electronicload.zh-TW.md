# Electronic Load 步驟

<!-- help-source -->

## 電子負載步驟總覽

Electronic Load 支援前景（Foreground）的模擬與真實硬體執行，不支援背景擷取或 FG/BG Interaction。

### 使用前準備

1. 在 **工具（Tools）** 註冊完整解壓縮後的 `electronicload-tool.exe`，保留發行包內全部檔案。
2. 在 **設定（Setup）** 新增 Electronic Load 實例，可新增多個。
3. 如需保護、平均次數、VON 或實體連線，參閱 [工具設定與實例](../guide/tool-setup.zh-TW.md)。模擬不需實體設備。
4. 在工作流程加入步驟，於屬性選擇目標實例。

| 步驟 | 主要參數 | 結果／用途 |
| --- | --- | --- |
| 設定負載（Load Set） | 模式、對應設定值、適用量程 | 已驗證的 Fixed 負載組態及負載輸入狀態 |
| 開啟負載輸入（ON）（Load Input ON） | 無額外參數 | 開啟並確認 ON；負載輸入狀態 |
| 關閉負載輸入（OFF）（Load Input OFF） | 無額外參數 | 關閉並確認 OFF；負載輸入狀態 |
| 電子負載量測（Load Measure） | 無額外參數 | 電壓、電流、功率 |
| 負載輸入狀態（Load Input State） | 無額外參數 | 讀取實際 Input 狀態 |
| 負載設定回讀（Load Readback） | 無額外參數 | 讀取目前負載組態 |
| 負載保護狀態（Load Protection Status） | 無額外參數 | 讀取設定與保護條件，不消耗保護事件 |

## 設定負載（Load Set）

依目前型號支援的模式與量程設定，選擇 Fixed 負載模式。

| 模式 | 主要設定值 | 其他設定 |
| --- | --- | --- |
| CC | 電流（Current） | 量程、選用成對的上升／下降斜率（Rise / Fall slew） |
| CV | 電壓（Voltage） | 量程 |
| CR | 電阻（Resistance） | 量程 |
| CW | 功率（Power） | 不需量程 |
| CR-LED | 電阻（Resistance） | 量程、順向壓降（Vdrop）必填 |

- 模式與適用量程使用固定選項；設定值、Vdrop 與斜率可使用下列數值來源（參閱[輸入值與資料流](input-values.zh-TW.md)）：

| 數值來源 | 要求 |
| --- | --- |
| 固定值（Fixed value） | 僅限數字（Number） |
| 變數（Variable） | 必須解析為數值 |
| 先前步驟結果（Previous step result） | 選擇數值結果欄位 |
| 計算（Calculation） | 算術或 Round、Floor、Ceil、Trunc 取整運算；運算元須為數值 |
| 經過時間（Elapsed time） | 數值秒數 |
| 時間戳記（Timestamp） | 不支援 |

不接受比較運算及非數值資料。動態來源在執行時必須解析為有效數值。

- CC 斜率須成對設定。步驟會驗證儀器回讀；不支援的設定或回讀失敗會使步驟失敗。
- 實機從 CR 切換至 CC 受限；Slow Rise 啟用時要求 Fixed CC，Timer 也可能限制非 CC 操作。外部工具會檢查限制，不會為了繞過限制而自動解除保護或切換到其他模式。

- 設定負載成功後，可在 **先前步驟結果（Previous step result）** 選擇 **負載輸入狀態（Input State）**（`/input_state`）。
- 步驟也會回傳已驗證的各模式設定；如需另外讀取目前負載組態，使用負載設定回讀（Load Readback）。

## 開啟／關閉負載輸入（Load Input ON / OFF）

| 步驟 | 行為 |
| --- | --- |
| Load Input ON | 明確要求 ON 並確認狀態；實機需已確認包含該實例 ON 步驟的執行 |
| Load Input OFF | 明確要求 OFF 並確認狀態 |

兩個步驟皆回傳已確認的 **負載輸入狀態（Input State）**（`/input_state`，ON 或 OFF），可在 **先前步驟結果（Previous step result）** 選擇。步驟本身會確認狀態，不需額外加入 Assert 才能確認執行結果。

> **警告：** CR-LED 啟用時，實機不能開啟負載輸入。請先確認電源、待測物限制及獨立切斷措施。無法確認 OFF 時，不得僅憑 Stop 判定設備安全。

## 電子負載量測（Load Measure）

取得一筆電壓、電流、功率數值。從 **先前步驟結果（Previous step result）** 選擇量測欄位：

| 結果欄位（介面名稱） | 單位 | 結果路徑 |
| --- | --- | --- |
| 電壓（V） | V | `/voltage_v` |
| 電流（A） | A | `/current_a` |
| 功率（W） | W | `/power_w` |

功率可能採用另一次取得的最近讀值，與本次電壓及電流未必同步。量測步驟本身不會建立 Output 資料欄。

## 負載輸入狀態（Load Input State）

讀取實際 Input 狀態（`/input_state`），不改變輸入。可引用結果作為 If／Assert 條件，確認目前狀態為 ON 或 OFF。

## 負載設定回讀（Load Readback）

讀取作用中模式（`/active_mode`）、功能模式（`/function`）、負載輸入狀態（`/input_state`）及模式專屬組態（`/configuration`）。此唯讀步驟不會改變儀器設定。

## 負載保護狀態（Load Protection Status）

- 讀取 `/input_state`、保護條件（`/condition`）及保護設定（`/settings`）。
- 此步驟不會清除保護或消耗保護事件；保護條件與步驟執行失敗是不同概念。
- 若需清除保護，依 [工具設定與實例](../guide/tool-setup.zh-TW.md) 的手動操作執行。

## 模擬範例與資料輸出

1. 加入 **設定負載（Load Set）**，選擇支援的負載模式及設定值。
2. 加入 **開啟負載輸入（ON）**，再加入 **電子負載量測**。
3. 在量測之後加入 Output；來源選擇先前步驟結果，指定量測步驟及 **電壓（V）**、**電流（A）** 或 **功率（W）**。需要多個資料欄時，分別新增 Output。
4. 在 Output 步驟之後加入 **關閉負載輸入（OFF）**。
5. 執行模擬，在 Output 查看資料、建立圖表或匯出 CSV。

## 使用限制與安全

- 控制型或套用寫入設定的實例須從已確認 Input OFF 開始。純唯讀實例可讀取既有負載並維持原狀。
- 保護狀態、平均次數、VON 等手動設定與診斷請參閱 [工具設定與實例](../guide/tool-setup.zh-TW.md)。
- 正常結束、停止與失敗的安全收尾，以及 OFF 未確認時的處理請參閱[模擬與真實硬體執行](../guide/execution.zh-TW.md)。
