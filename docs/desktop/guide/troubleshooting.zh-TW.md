# 常見問題與安全

<!-- help-source -->

## 常見問題速查

| 現象 | 建議先檢查 |
| --- | --- |
| 工具未設定或 EXE 被拒絕 | 正確的 CLI／Worker EXE、工具版本及相容性 |
| Missing / Not a file | 執行檔是否已搬移 |
| 真實硬體資源（Live Resource）遺失／未儲存／重複 | Setup 的連線位址及儲存資源（Save Resource） |
| Simulation 要求筆數 | Meters SIM Max Samples |
| Electronic Load 找不到 ASRL | 系統 VISA（System VISA）、授權的連接埠、支援合併搜尋的新版 EXE |
| Electronic Load 無法確認 OFF | 獨立確認實體狀態或使用切斷措施 |
| 無法匯出 | 是否已結束執行且有可匯出的資料 |
| CSV 失敗 | 錯誤詳情與輸出資料夾 |
| 無法開啟程式 | WebView2 Runtime 及啟動錯誤詳情 |

### 工具尚未設定

在 **工具（Tools）** 的 **選擇要加入的工具（Select tool to add）** 選擇工具類型，再按 **加入工具（Add Tool）** 指定正確的執行檔。

### 執行檔被拒絕

執行檔的 Manifest 可能回報錯誤的工具識別碼（Tool ID），或 Worker 介面不相容。請選擇對應工具的 CLI／Worker 執行檔，確認版本。

### 執行檔不存在或不是檔案

已儲存的路徑不存在，或指向的不是檔案。按 **變更路徑…（Change Path...）** 選擇目前的執行檔；程式不會自行搜尋替代檔案。

### 未設定真實硬體資源（Live Resource）

在 **設定（Setup）** 為工作流程使用的工具實例選擇或輸入實體連線位址，並在真實硬體執行前儲存。

### 實體連線設定尚未儲存

按 **儲存資源（Save Resource）** 後重新開始 Live，讓確認視窗使用已保存的後端、位址與設備識別資訊。切換後端會清空草稿，請重新列出或輸入位址再儲存。

### 實體連線重複

同一次 Live 執行中，工作流程引用的不同工具實例不可指向同一個連線資源。請分別指定不同資源。

### 模擬要求 Meters 量測筆數

填寫各實例的 SIM Max Samples，或按 Cancel 取消。這不會改變無限 While 迴圈的條件；Custom 模式僅供背景擷取使用。

### 無法手動匯出

先確認流程已結束，再依匯出來源檢查：

| 來源 | 檢查項目 |
| --- | --- |
| 前景輸出 | 選取範圍必須有已提交的資料列；零筆不可匯出。見[輸出資料與匯出](results-and-export.zh-TW.md)。 |
| 背景輸出 | 必須選取資料集或所有已結束擷取的資料集，不需要前景資料列。BIN 要求全部所選資料集為 Serial；XLSX 每檔樣本數必須有效。見[背景擷取與匯出](background-streaming.zh-TW.md)。 |

失敗或未完整結束的流程仍可匯出符合上述條件的部分結果。

### 即時 CSV 寫入失敗

CSV 建立、寫入或最後寫入緩衝資料失敗，會使流程失敗並執行安全收尾。已提交的資料列、收到的背景樣本及部分 CSV 仍可查看及手動匯出。

### 缺少 WebView2

- 在啟動警告按 Yes 開啟 Microsoft 官方下載頁，安裝或修復 WebView2 Runtime 後重新啟動程式。
- 如果檢查通過後仍顯示 Startup failed，請保留 Details 的錯誤資訊，確認 Windows 受支援且 WebView2 已安裝並更新。

### Electronic Load 找不到 ASRL 資源

- 確認使用 System VISA，且連接埠已獲授權。
- 舊版 EXE 只搜尋 USB；使用支援合併 USB／ASRL 搜尋的新版 EXE。
- 若搜尋未完整完成，先查看已取得的結果及錯誤提示。選取設備後按 **儲存資源（Save Resource）** 重新識別。

### Electronic Load 無法確認 OFF

- 不要將 Stop 或 Worker 結束視為 OFF。
- 請獨立確認負載的實體狀態，或使用獨立切斷措施。
- 安全收尾回饋請參閱[模擬與真實硬體執行](execution.zh-TW.md)；保護與 VON 設定請參閱 [工具設定與實例](tool-setup.zh-TW.md)。

## 安全注意事項

- 真實硬體（Live）模式可能影響已連線的設備。
- 確認執行前，逐一核對實體連線資源。
- Powers 的輸出寫入需要 Live 確認及該次執行的授權。
- Electronic Load 控制型實例必須從已確認的 Input OFF 開始；實機 Input ON 需要執行確認及步驟派送。備妥獨立切斷措施。
- 流程層級的 Powers `safe-off` 是安全收尾措施，不能取代外部工具或儀器本身的安全要求。
- Meters 使用 10 A 端子量測直流電流時，確認實體導線接對端子後再確認 Live。
- 儀器專屬的限制與安全行為仍由各外部工具負責。
