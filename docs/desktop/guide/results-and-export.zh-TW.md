# 輸出資料與匯出

<!-- help-source -->

## 資料與統計

| 統計欄位 | 意義 |
| --- | --- |
| 計數（Count） | 資料筆數 |
| 最小值（Min） / 最大值（Max） | 最小值／最大值 |
| 平均值（Avg） | 平均值 |
| 範圍（最大值 − 最小值）（Range） | 最大值（Max） − 最小值（Min） |
| 標準差（σ）（Std Dev） | 樣本標準差 |
| 2σ / 3σ | 標準差的兩倍／三倍 |

### 顯示精度

**Output Data** 使用 committed ResultRows。大型 table 會使用 virtualization 顯示，
但 rows 仍保留，可供 charts 與 export 使用。

- **數值顯示（Number display）** 讓摘要（Summary）與輸出資料（Output Data）共用一組設定。
- **自動（Auto）**（預設）顯示最多 15 位有效數字並簡化浮點尾差；**固定小數（Fixed）** 顯示固定 0～12 位小數； **原始值（Raw）** 顯示原本 JavaScript Number 的字串。
- 切換立即生效，且可在目前 Desktop 使用期間跨執行頁面（Run Page）沿用。
- 計數（Count）維持整數，Elapsed Time／Timestamp 格式優先。
- 這些設定不會改變儲存值、統計結果、圖表（Charts）、匯出內容或 Template。

### 統計欄位選擇及限制

- **摘要（Summary）** 預設顯示計數（Count）、最小值（Min）、最大值（Max）與平均值（Avg）。
- **欄位 ▾（Columns ▾）** 可分別控制這些欄位，以及 Range（Max − Min）、Std Dev（σ）、2σ 與 3σ。
- Std Dev 為樣本標準差，計算式為 `sqrt(M2 / (n - 1))`；2σ 與 3σ 為其倍數。
- 只有一筆 sample 時，三個 σ 欄位均顯示 `—`，Range 仍可顯示；至少兩筆且全部相同的資料其 Std Dev = 0。
- Elapsed time Output 的 Min、Max、Avg、Range、Std Dev、2σ 與 3σ 依該次 run 的 Output Time Format 顯示，與 Output Data 和 Scatter X 一致。
- Count 維持整數，缺少的統計值維持 `—`。
- 格式化僅影響顯示，底層統計仍保留原始秒數與精度。
- 欄位選擇僅為暫時的 presentation 設定。
- 若 Page 沒有 numeric Outputs，則不會顯示 numeric summary。

## 手動匯出

| 方式 | 使用時機及用途 |
| --- | --- |
| 串流 CSV（Streaming CSV） | 執行中持續寫入資料 |
| 手動 CSV（Manual CSV） | 執行結束後匯出資料 |
| 手動 XLSX（Manual XLSX） | 執行結束後匯出 Excel 活頁簿 |
| PNG | 匯出可用圖表的圖片 |
| BIN | Serial Background RX 原始位元組 |
| 儲存範本（Save Template） | 保存流程設定，不是量測結果 |

### 前景匯出範圍及格式

- 前景手動匯出須符合兩項條件：執行已結束，且選取範圍有已提交的輸出資料列。
- 執行失敗或未完整結束時，保留原本的失敗或未完成狀態，但仍可將已提交的資料列作為部分結果匯出。

每次啟動 Application 時，前景手動匯出預設為 **XLSX**。你可以在當次使用期間
切換 **CSV** 與 **XLSX**，此選擇不會保存。Streaming CSV 行為維持不變。

選擇 **執行頁面（Run Page）** 或 **所有執行頁面（All Run Pages）**，再選 **CSV** 或 **XLSX**：

| 範圍 | CSV | XLSX |
| --- | --- | --- |
| 執行頁面（Run Page） | 所選 Page 一份 CSV | 所選 Page 一個工作表 |
| 所有執行頁面（All Run Pages） | 指定資料夾中每個 Page 各一份 CSV | 一個活頁簿，每個 Page 一個工作表 |

背景資料集不需要前景 Output rows；CSV、XLSX、Serial BIN 的選取條件及格式請參閱[背景擷取與匯出](background-streaming.zh-TW.md)。

### Excel 時間與儲存精度

- 所有 XLSX 時間格式都是可計算與繪圖的數值儲存格。
- Elapsed **Seconds** 儲存秒數；其他三種格式儲存秒數 / 86400（Excel 天數）。
- Timestamp 即使隱藏 Date，也保留完整日期時間序號；`T` 與 `+08:00` 是固定顯示文字。
- Excel 天數相減後乘以 86400 即可換算為秒。
- CSV 與 streaming 一律保留原始 Elapsed 秒數與完整 ISO Timestamp。

- Export 使用 committed ResultRows。
- XLSX 會將 Excel 支援範圍內的有限浮點數寫為 Number cells，不對儲存值額外 Round，可依 Excel 原生精度（約 15 位有效數字） 直接計算與繪圖。
- JSON 整數維持既有精度保護；不安全的整數與 Excel 範圍外的數值會以原本儲存的 JSON 表示保留為 Text。
- 看起來像數字的字串仍為 Text；布林值寫為 Boolean cells，null 寫為 Blank，Array／Object 保留為 compact JSON Text。
- Export 保留已儲存結果，無法還原 JSON 解析時已遺失的精度。
- 匯出不會加入 formulas 或 embedded charts。
- CSV 輸出維持不變，All-Pages CSV export 不會覆寫既有 Page CSV files。

### 失敗或提早停止的資料

- 迴圈 Stop 本身不是 failure。
- Stop Workflow 在清理成功後會產生 Stopped 結果。
- Execution 停止後，failure 或 incomplete termination 之前已 committed 的 rows 仍可 manual export；仍處於 staged 狀態、尚未通過 owning scope commit point 的 rows 不會被匯出。

寫入或最後 flush 失敗與獨立的 Run、收尾故障一併回報。已提交的記憶體資料保留，未成功寫入的內容不宣稱已落盤。
