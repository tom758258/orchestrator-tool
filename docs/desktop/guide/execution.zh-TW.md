# 模擬與真實硬體執行

<!-- help-source -->

## 模擬與真實硬體有什麼不同？

| 項目 | Simulation | Live |
| --- | --- | --- |
| 用途 | 不操作實體硬體，測試流程 | 操作實際設備 |
| 外部工具執行檔 | 僅需流程引用的工具 | 僅需流程引用的工具 |
| 實體儀器及連線 | 不需要 | 使用外部工具時需要對應設備 |
| 已儲存真實硬體資源（Live Resource） | 不需要 | 使用外部工具時需要對應連線 |
| 執行確認 | 不需要 Live 確認 | 必須 |
| 啟動預設 | 是 | 否 |

只使用等待、變數、運算、輸出等內建步驟的流程，不需要設定外部工具或實體儀器。

> **注意：** 模擬成功只表示模擬流程通過，不代表真實儀器及接線已驗證。

## 執行模擬

1. 在 Tools 設定流程使用的執行檔。
2. 在 Setup 及 Workflow 完成設定。
3. 選擇 Simulation，必要時按 Validate。
4. 按 Run Simulation，查看 Output。

流程若引用外部工具，先確認對應執行檔的 Manifest 與 Worker 相容性檢查成功。按 Validate 可預先檢查範本；開始執行時也會驗證。

- Simulation 不使用 Live Resource，透過外部 Worker 的模擬介面執行，不應操作實體硬體。
- Powers 需要支援 Stateful SIM 的執行檔：同一 Worker 內的 Workflow 步驟共用模擬狀態，保護設定與最終 Safe-Off 實際模擬執行並驗證結果，必須具備該型號所有預期通道的 OFF 回讀及診斷結果；Live 專用確認欄位可以為 null，不代表真實硬體已驗證。
- Software Meters Measure 位於 Unlimited While 且無法預先推導量測筆數時，Simulation 不設定來源筆數上限。請使用支援非 Streaming Simple SIM 無限擷取的新版 Meters 執行檔。
- Custom 僅供背景擷取。

## 執行真實硬體

> **警告：** Live 會操作實體設備。請確認儀器型號、接線、電壓／電流限制與安全要求，再確認執行。

1. 在 Setup 儲存流程使用的各實例連線，確認沒有重複位址或未儲存的變更。
2. 選擇 Live，等待適用的 Live Preflight 檢查。
3. 修正錯誤，使用 Validate 檢查範本。
4. 按 Run Live，確認畫面列出的設備及警告，再開始執行。

### Live Preflight 狀態

| 狀態 | 意義 |
| --- | --- |
| Checking | 檢查中，暫時不能執行 |
| Passed | 可進入 Live 確認，並不保證執行成功 |
| Failed | 顯示不相容原因，修正及重新檢查前不能執行 |

- 在 Execution Mode 選擇 **真實硬體（Live）** 後，同一個 Run control 會變成 **執行真實硬體（Run Live）**。
- Desktop 會自動依每個 referenced instance 已保存的型號 Capability，檢查 Powers、Scopes、Wavegen 與 Electronic Load 的 Workflow 固定參數及 Setup。
- **Live Preflight: Checking** 表示檢查中，此時不能 Run；**Passed** 才能進入既有的 Live confirmation 流程。
- **Failed** 會以紅色顯示已發現的不相容設定，修正並重新檢查成功前不能 Run。
- 無法取得必要 Capability 或 Model ID 也會阻擋 Live。型號與能力檢查只針對引用的實例及必要欄位；未使用的選用 Capability 欄位不會阻擋。
- 未儲存的連線位址、後端或設備識別草稿會阻擋 Desktop Live Preflight，即使該實例未被流程引用。請先儲存或恢復原設定。

### 哪些變更會重新檢查？

- 更換 Template、修改 Workflow 參數或 Setup、保存 Resource／型號，或更換 Powers／Scopes／Electronic Load executable，都會使舊結果失效並重新檢查。
- Resource 或 identity draft 變更必須先保存。
- For／While／If 內的固定值也會檢查，但不執行迴圈；被 binding 覆蓋的值仍由 Worker 在執行時驗證。
- Preflight 不會修改 Template 或自動替換成支援的通道、模式或量程。
- 自動檢查不驗證 Workflow 引用或作用域；完整 Template 驗證只在 Validate 或 Run 執行。 Simulation 不受影響。

- 後端在啟動 Worker、建立 Powers 當次執行的寫入授權或替換 Last Run 前，會再次檢查當次已保存的設定。
- Preflight 拒絕執行時會保留原 Last Run、結果與 Output，並顯示為 Preflight failure，不會呈現成已執行 Workflow 的 failure。

### 執行前確認

開始 Live 前，程式確認流程引用的工具實例、已保存的實體連線與後端；連線位址、後端或設備資訊有未保存變更時會拒絕執行。

確認視窗列出每個引用實例、工具類型、後端、資源位址與可用設備資訊，提醒 Powers 輸出可能改變；流程含 Electronic Load Input ON 時也會顯示安全提醒。若 Meters 使用 10 A 端子，另有接線警告。

請確認位址和實際設備相符。執行前會再次比對後端與位址是否與確認時完全一致；若改變或有資源重複使用，會拒絕執行並要求重新確認。

- 目前支援 Live 的外部工具為 Meters、Powers、Scopes、Serial、Wavegen、Electronic Load。
- Powers、Scopes、Wavegen 與 Electronic Load 的預檢使用已保存的標準型號識別碼。
- Scopes 使用原樣保存的連線位址；未知設備不會自動替換為其他型號。
- [Wavegen](../steps/wavegen.zh-TW.md) 開始時須先關閉受影響的輸出。實機確認會提醒訊號或同步輸出可能開啟。完成、失敗或停止時，摘要依實例分列 CH1、CH2 和同步接頭的自動關閉結果，顯示已確認、無須關閉或無法確認。若無法確認，請先檢查實體輸出。
- Scopes 關閉 Worker 時不重設或還原儀器設定。

## Powers：執行後的安全收尾

```text
流程完成／失敗 -> Safe-Off（已啟動的 Powers） -> 關閉 Worker -> 結果
```

Powers 真實硬體步驟包含設定值、`output-on` 與 `output-off`。Live
Powers write authorization 只存在於該次 Live run 的 runtime。

- Run 結束時，以及 Workflow failure 或後續 Worker startup failure path，orchestrator 會在 Worker shutdown 前對每個已啟動的 Powers instance 要求 `safe-off`。
- Cleanup failure 會使 run failure；若原本已有 Workflow failure，仍保留原始 failure。
- Temporary runtime authorization file 只用於該次 run，並會 best-effort remove。

明確的 Powers `output-off` 工具步驟不會取代 run-level cleanup。Simulation
會在相同 cleanup 位置透過 powers-tool 執行 simulated Safe-Off，並要求模擬回讀確認 OFF，
但不宣稱真實 outputs 已被改變。

## Electronic Load：執行與安全收尾

### 開始執行前

| 實例用途 | 起始 Input 狀態 |
| --- | --- |
| 可能執行控制步驟（包含分支或迴圈）或套用寫入設定 | 必須確認 OFF |
| 純唯讀步驟、沒有寫入設定 | 可觀察既有 ON 或 OFF，並維持原狀 |
| 無法確認狀態 | 阻擋執行 |

- 確認真實硬體執行且該實例的流程包含 Load Input ON，才允許當次執行開啟負載；步驟仍須明確派送並確認 ON。
- 開啟前確認電源與待測物的限制，備妥獨立切斷措施。Slow Rise、Timer、模式與 VON 等限制由外部工具檢查。

### 結束、停止或失敗時

| 情況 | 安全收尾 |
| --- | --- |
| 當次執行曾嘗試 ON，且尚未確認 OFF | 通訊可信且允許派送時，獨立要求 OFF，確認後再停止 Worker |
| 已確認 OFF | 不重複派送 OFF，除非之後再嘗試 ON |
| 純唯讀實例 | 不接管或改變既有 Input 狀態 |
| 通訊或派送無法確認、OFF 未確認 | 不視為安全關閉；須獨立確認實體狀態或使用切斷措施 |

正常結束、使用者停止及執行失敗都適用上述規則。無法確認明確的 OFF（即使此前未嘗試 ON）也需要獨立確認。原始失敗原因會保留；Worker Stop 或程序結束不代表負載已 OFF。

### 查看安全收尾結果

工作流程摘要（Workflow Summary）會按實例顯示本次受管理的 Electronic Load 安全收尾結果：

| 畫面訊息 | 意義與處置 |
| --- | --- |
| 自動關閉負載輸入已確認 OFF。 | 已確認自動關閉。 |
| 本次無須自動關閉負載輸入。 | 不需自動派送 OFF；不代表負載一定為 OFF，例如純唯讀實例可能維持 ON。 |
| 負載輸入 OFF 未確認，請獨立確認設備安全。 | 不可視為安全關閉；實機須獨立確認實體狀態或使用切斷措施，並查看錯誤詳情。 |

安全收尾失敗會使 Run 失敗；若已有流程失敗，原始原因仍會保留。

模擬驗證流程與安全收尾邏輯，不代表實體負載已關閉。步驟及設定請參閱 [Electronic Load 步驟](../steps/electronicload.zh-TW.md)。
