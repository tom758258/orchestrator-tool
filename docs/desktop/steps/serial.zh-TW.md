# Serial 步驟

<!-- help-source -->

## Serial 通訊的基本概念

TX 是發送資料，RX 是接收資料。Serial 支援 UART（COM Port）及原始 TCP Client。它不會自行解析裝置協定或將 RX 事件組成完整封包。

| 模式 | 用途 |
| --- | --- |
| 前景（Foreground） | 依工作流程執行 Send、Send File、Receive 或 Query |
| 背景（Background） | 持續接收 RX；可以 Capture、Monitor 或使用互動步驟 |

## 背景 RX 與通訊設定

- 在 Tools 註冊 `serial-tool.exe`，再到 Setup 新增 Serial Tool Instance、設定串列埠參數，勾選 Enable Background Streaming。
- Background Simulation 使用 Serial Tool 的 `periodic-rx-v1`，不需 TX 也會自行產生 RX（約每 100 ms 一筆 4 Bytes 計數資料）；Foreground Simulation 維持 `loopback-v1`。
- Live 必須選擇並保存 COM Port 或 TCP Endpoint，執行前仍須明確確認。

### UART 與 TCP

| 通訊方式 | 真實硬體連線設定 |
| --- | --- |
| UART | COM 連接埠（COM Port）與串列埠參數 |
| TCP Client | Host、Port 及 TCP timeout；不提供 TCP 探索 |

兩者的本機連線位址須 Save Resource。

- Serial 同一個 Tool Instance 支援 UART（COM Port）及原始 TCP Client。
- 於預設展開的 **Communication Setup** 選擇 Transport，可用 **− / +** 隱藏或顯示 Transport 與所選 UART／TCP 設定，Background Streaming 和 Live Device 保持可見。
- 切換時 UART 參數及 TCP Timeout 設定皆保留於 Template。
- TCP Live 須在 Live Device 輸入 TCP Host 與 TCP Port 並按 Save Resource。
- COM Port 和 TCP Endpoint 僅儲存於本機，不寫入 Template。
- TCP Simulation 不需要 Host 或設備 Port；TCP 不提供 List Ports 探索。

### 開始接收、記錄及查看資料

- Worker ON／Worker OFF 控制持續 RX 來源；Capture ON／Capture OFF 可分段建立獨立 Dataset，不會停止來源。
- 每個 RX Event 在 Output Data 形成一列，同一列包含該次收到的所有 Bytes；接收分段不代表通訊封包。
- 選用的 RX-only Live Monitor 在 Capture OFF 時仍可繼續更新。

- Serial RX Live Monitor 的 Hex／Text 接收資料區固定高度並有獨立捲軸。
- 收到新資料時會自動追蹤底部；手動向上捲動可查看緩衝區內的舊資料，不會被新資料拉走，捲回底部即恢復自動追蹤。
- 切換 Hex／Text 會回到最新資料。
- 此處只顯示有限的 Monitor 緩衝資料，不能取代 Capture。

- Hex 位元組顯示與 Text（UTF-8）只切換顯示，不修改原始 Bytes。
- Serial Background 可手動匯出 CSV、XLSX 或 BIN；BIN 依接收順序寫入純原始 Bytes，沒有標頭、分隔符或時間戳記，也不能匯出 Meters／Scopes 數值 Dataset。
- 原有 Streaming Background CSV 仍可選用 Serial 顯示格式。

Serial 不提供 Numeric Charts。Worker 停止時仍核對 Stream 終止、Summary、EOF 和 Process Exit；若沒有更強的無遺失證據，Serial 資料品質保持 unknown，Worker／CSV 錯誤仍會使 Run Failed。

- Steps Palette 將 Background Worker ON/OFF 與 Background Capture ON/OFF 獨立歸類到 Background Workflow。
- Template 沒有任何 Background Binding 時分類鎖定；新增 Binding 後預設展開，可自行收合，收合不會刪除現有 Steps。

## 前景通訊步驟

| 步驟 | 主要參數 | 結果與限制 |
| --- | --- | --- |
| Serial 傳送（Serial Send） | TX 格式與資料 | 發送文字或單一 Byte；不接收回覆。 |
| Serial 傳送檔案（Serial Send File） | 檔案絕對路徑 | 發送檔案原始內容；缺檔會阻擋執行或使步驟失敗。 |
| Serial 接收（Serial Receive） | RX 完成模式、長度／標記／間隔 | 回傳收到的資料；不發送。 |
| Serial 查詢（Serial Query） | TX 資料及 RX 完成條件 | 先發送再接收；不支援 Single Read。 |

**前景 Query 模擬範例**

1. 在 Setup 新增 Serial 實例，選擇 UART，保持 Background Streaming 關閉；若沿用前面的背景實例，先停用背景並處理既有背景步驟的衝突。
2. 在 Workflow 新增 Serial Query，指定該前景實例；TX Text 輸入 `OK`，RX Fixed Length 設為 2 Bytes，啟用 RX Text。
3. 執行 Simulation（使用 `loopback-v1`），預期讀回相同文字。這是模擬資料，並非真實 MCU 回覆。

- Serial Foreground 提供 Serial Send、Serial Send File、Serial Receive、Serial Query 四個步驟，使用一般非 Streaming Serial Worker。
- 同一 Serial Tool Instance 不可同時作為 Foreground 與 Background。
- 既有 Serial Background RX-only Capture／Monitor 不變。

### TX 格式

Send／Query 的傳送資料來源（TX Data Source）必須解析為所選傳送格式的型別。

| 來源 | 文字（UTF-8） | 單一位元組（整數輸入） |
| --- | --- | --- |
| 固定值（Fixed value） | String | 非負整數 |
| 變數（Variable）／先前步驟結果（Previous step result） | String | Number |
| 計算（Calculation） | 不可直接傳送數值或布林結果 | 數值四則運算或取整，不允許比較運算 |
| 經過時間（Elapsed time） | 不可直接傳送（Number） | 秒數（Number） |
| 時間戳記（Timestamp） | ISO-8601 String | 不支援（String） |

- Set Variable 的固定值可選 String。Text 不會將十六進位文字視為原始 Binary Bytes；RX Hex String 也不能直接當作多 Byte 原始 TX。
- 單一位元組只送最低 8 bits：十進位 4660（`0x1234`）送出 `0x34`（十進位 52）。固定值若有小數，Validate 會拒絕。
- 動態數值在執行時朝零截斷；轉換後為負數、型別錯誤或超出範圍時，步驟失敗且不傳送資料。

### RX 接收完成條件

| 模式 | 完成條件 | 適用步驟 |
| --- | --- | --- |
| Single Read（單次讀取） | 底層讀取一次 | Receive |
| Until Delimiter（結束標記） | 收到結束標記（結果包含標記） | Receive / Query |
| Fixed Length（固定長度） | 收滿指定 Bytes | Receive / Query |
| Idle Gap（資料靜默間隔） | 收到資料後達靜默間隔 | Receive / Query |

- RX Delimiter 與 TX 格式互相獨立；Until Delimiter 模式支援多 Byte Text／Hex，Text 可使用反斜線 r、反斜線 n 與跳脫反斜線。
- Receive 完全不發送 TX；Query 先發送 TX 再接收。
- 舊 Receive Template 預設 Single Read；舊 Query Template 預設 Until Delimiter。

- 第一次選擇 Fixed Length／Idle Gap 時，Expected RX Bytes／Idle Gap (ms) 預設空白，必須輸入正整數。
- Fixed Length 的 Expected RX Bytes 同時是目標與讀取上限；其他模式使用 Max RX Bytes（1～1048576，預設 1024），此值是上限而非必須讀滿的長度。
- Delimiter 或 Idle Gap 尚未完成就達上限時，Step Failed。

### 接收結果

- 正常接收保留 `/rx_hex`（Hex String）、`/rx_bytes`（Number）、`/outcome = completed`、`/timed_out = false`。
- 勾選 **Enable RX Text (UTF-8)** 後額外提供 `/rx_text`（String 或 null），結果包含 Delimiter。
- 無效 UTF-8 回傳 null，不影響接收成功，也不移除原始 Hex／Bytes。
- IF／ELSE、Assert、Set Variable 可使用上述欄位；Workflow 不會自動解析個別 Binary Bytes。

### 逾時、部分資料與錯誤

- Receive／Query 使用 Serial Setup 的 UART `timeout_ms` 或 TCP `io_timeout_ms`。
- Idle Gap 在首個 Byte 前使用 Read Timeout，收到資料後則依最後一次接收時間獨立計算靜默間隔。
- Delimiter／Fixed Length 在條件滿足或底層 Read Timeout 前持續接收，不另設整筆 RX Timeout。
- 未勾選 **讀取逾時時使步驟失敗（Fail on Read Timeout）** 時，已確認的 Read Timeout 回傳：

    - `/outcome = timeout`、`/timed_out = true`。
    - `/partial_rx_hex` 和 `/partial_rx_bytes`。
    - 啟用 UTF-8 時額外提供 `/partial_rx_text`（String 或 null）。
- 勾選「讀取逾時時使步驟失敗」則使步驟失敗。
- Timeout Result 不代表回覆完整或 MCU 測試通過。

- 普通 Worker Receive／Query 遇到 Read Timeout 或 ReadLimitExceeded 時，只消費 Session Buffer 中已回報的 Partial RX，保留未回報的後續 Bytes。
- 不會清空 OS／設備 RX 佇列；前一次延遲到達的資料可能被下一次 Receive／Query 讀到，使用者必須自行確認後續資料有效性。
- ReadLimitExceeded、斷線、其他 I/O 錯誤、Worker 失敗與 Action Deadline 到期仍會造成 Step Failed。

### Send File 檔案及限制

- Serial Send File 將 Worker 本機絕對路徑儲存於 Template。
- Template 載入時缺檔會提示但不阻止載入；Run 前有缺失或無效路徑時阻止啟動任何 Worker。
- 執行中檔案消失仍由 Worker 回報 Step Failed。
- 不提供 Serial run-sequence 工作流程步驟、Background Query 或 Workflow 原始 Bytes FIFO。

## 背景 RX 執行中的 Send／Send File

- 啟用 **前景／背景互動（FG/BG Interaction）**，加入 **背景 Worker ON（Background Worker ON）**，再新增指向 Serial Background 的 **背景命令（BG Command）**。
- Command 可選 **Send** 或 **Send File**；Text、單一位元組、傳送資料來源、Calculation 與選檔沿用 Serial Foreground 規則。
- Send File 會在任何 Worker 啟動前預檢，包含 Loop 或 IF 內的命令。
- Send／Send File 在同一 Worker、同一 COM／TCP Session 執行，RX 持續接收；Capture 可保持 OFF，需保存 RX 才開啟。

- 加入 **取得命令結果（Get Command Result）** 並選擇來源背景命令（BG Command），取得完整原生 `job_finished` 事件。
- Send 可用 `/result/tx_bytes`，Send File 可用 `/result/bytes_written`；BG Command 本身不提供資料。
- Status Snapshot 只能確認 TX 完成，若缺少原生事件，Get 會在自身期限到達時失敗。
- 完成不表示裝置已回覆或已執行命令；Get Latest／Wait Next 仍取得獨立的 RX 事件。

- 無法確認派送結果時不重送。
- 曾嘗試 BG TX 的 Worker 若無法確認 OFF，同一程序內禁止 Foreground 或 Background 重用相同 COM／TCP Endpoint。
- 重啟應用程式前，請先確認外部 Tool 已安全停止。
- 純 RX-only 維持原有行為；不提供 Background Query、自動 TX／RX 配對或 Recovery 畫面。

啟用 FG/BG Data Buffer 時，可透過 Get Buffer Data 取得完整 RX Event Array；不提供原始 Bytes FIFO、封包組裝或 TX/RX 自動配對。容量與 Overflow 規則請見 [前景／背景互動步驟](background.zh-TW.md)。
