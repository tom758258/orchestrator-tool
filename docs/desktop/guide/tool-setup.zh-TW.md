# 工具設定與實例

<!-- help-source -->

## 認識工具實例

工具實例（Tool Instance）是範本中具名的一組儀器設定。你可以在同一份範本建立多個同類型實例，例如兩個 Meters 分別量測電壓與電流。

| 資料 | 保存位置 |
| --- | --- |
| 工具實例、模擬型號及各實例的儀器設定 | 範本 |
| 執行檔路徑 | 本機，同類型共用 |
| 真實硬體資源（Live Resource） | 本機，各實例獨立 |

### 設定區塊

```text
Tool Instance
  +-- Simulation Model（僅模擬模式）
  +-- 工具專屬設定
  +-- Background Streaming（預設收合）
  +-- Live Device（預設展開）
```

每個工具實例預設展開，可用 **+ / −** 獨立收合。新增工具實例上方的 **Tool Instance Summary** 按工具類型統計實例數（包含未在本機設定的類型）；沒有實例時隱藏。

**Background Streaming**（背景擷取）與 **Live Device**（即時裝置）可獨立收合。勾選 Enable Background Streaming 後顯示適用設定；不支援的工具類型會停用並提示原因。使用 Worker 與 Capture 步驟控制資料來源及記錄。

編輯、切換頁籤或收合外層卡片時，展開狀態會保留。成功新增或開啟範本後，卡片與設定區塊恢復預設狀態，包含 External Tools。收合狀態不寫入範本或本機設定。

### 模擬型號

在 Simulation 模式，Tool Type 下方可選擇每個實例的**模擬型號（Simulation Model）**。
Meters、Powers、Scopes、Wavegen 支援切換型號；Electronic Load 固定顯示 IT8812C，
Serial 不新增儀器型號欄位。預設仍分別為 34461A、E36312A、DSOX4024A、33512B、IT8812C。
範本會保存各實例的選擇，舊範本沿用預設；收合卡片也會顯示型號。
切換型號立即更新能力，不會連線硬體或自動刪除既有設定；請處理設定警告後再執行。
切換至 Live 時隱藏欄位，但保留模擬型號，不改動已保存的實體資源、識別與後端。
模擬模式的手動狀態及錯誤佇列操作使用該實例的型號。Wavegen 模擬錯誤佇列使用新的模擬 Worker；Live 維持既有 CLI 診斷。

### 收合時的設定警告

已知的設定問題在區塊收合時仍會顯示。Meters、Powers 或 Scopes 的設定區塊收合時，標題下方會以簡短警告指出問題，例如不支援的觸發模式、目前型號不支援的保護設定，或超過型號通道數的通道；Wavegen 輸出警告同樣保持可見。展開區塊即可看到詳細提示並編輯設定。不支援的既有設定會保留，不會被刪除。

整張工具實例卡片收合且有這類警告時，標題會在執行模式標記旁顯示一個 **⚠ 設定警告**，原有摘要照常顯示。展開卡片即可看出是哪個區塊回報警告；卡片展開時標記消失，正常卡片不顯示標記或警告數量。修正最後一項警告後標記同步消失，展開狀態不變。

能力資訊載入中、尚未選擇真實硬體資源、一般說明與 Simulation 說明不會觸發標記。Electronic Load 只有能力查詢失敗會標記卡片；設備回讀與手動操作結果留在各自區塊，不會觸發。Serial 通信設定沒有這類警告。沒有標記不代表驗證通過，也不代表已完成實機驗證。

### 新增及命名實例

1. 在 **工具（Tools）** 設定所需外部工具。
2. 在 **設定（Setup）** 的 **工具類型** 下拉選單選擇類型，再按 **新增工具實例（Add Tool Instance）**。
3. 展開實例，可編輯 **顯示名稱（選填）（Display Name (optional)）**。留空使用原始 Instance ID。

已設定執行檔的類型即使為 Missing 或 Error 仍可新增實例；沒有任何已設定類型時新增按鈕停用。既有實例若缺少本機工具設定仍保留並顯示警告；重新設定後警告消失。

| 名稱規則 | 行為 |
| --- | --- |
| 允許值 | 中文、英文、數字、空格；不同實例可同名 |
| 留空或全空白 | 顯示原始 Instance ID；離開欄位或保存時去除前後空白 |
| 顯示位置 | Setup 標題、Workflow Target 及序列目標摘要即時更新；保留 ID、可用的型號及序號資訊 |
| 保存與執行 | 隨範本保存；忙碌時不可編輯。名稱不改變流程引用、執行模式或實體連線 |

數值欄位可直接輸入，或用上下方向鍵調整。

## Meters：量測設定

Meters 的 **量測設定（Measurement Setup）** 預設展開，可用 **− / +** 隱藏或顯示量測與觸發
設定，不影響 Background Streaming 或 Live Device。這些設定依所選模式供 Foreground
或 Background 使用。目前提供：

| 欄位 | 選項及用途 |
| --- | --- |
| 量測（Measurement） | 直流電壓（DC Voltage）、直流電流（DC Current） |
| 量程模式（Range Mode） | 自動（Auto）、手動（Manual） |
| 手動量程（Manual Range） | 依工具支援能力提供固定選項，不可任意輸入 |
| NPLC | 0.02、0.2、1、10、100；量測積分時間 |
| 自動歸零（Auto Zero） | 開啟（ON）（On）、關閉（OFF）（Off）、一次（Once） |
| 輸入阻抗（Input Impedance，DCV） | 直流電壓：未指定（Not specified）、預設值（Default）、10 MΩ、自動（Auto） |
| 電流端子（選填）（Current Terminal (optional)） | 直流電流：未指定（Not specified）、3 A 端子（3 A terminal）、10 A 端子（10 A terminal） |
| VM 完成斜率（VM Comp Slope） | 直流電壓／電流：未指定（Not specified）、正向（Positive）、負向（Negative）；未指定保留原設定 |

### 量測及觸發模式

先選擇是否啟用 Background Streaming。前景只能使用單次（Single），每次 Measure 取得一筆讀值。

| 模式 | 設定 |
| --- | --- |
| 單次（Single，前景） | 每次 Measure 觸發一次 |
| 軟體（Software）、立即（Immediate）、外部（External）（背景 Simple） | 有限筆數使用 Max Samples |
| 軟體自訂（Software Custom）、立即自訂（Immediate Custom）、外部自訂（External Custom）（背景） | 樣本數（Sample Count）、選用緩衝區讀取批次大小（選填）（Buffer Drain Size (optional)）、允許緩衝區溢位風險（Allow Buffer Overflow Risk）；有限來源使用 Trigger Count |
| 外部（External） / 外部自訂（External Custom） | 選用硬體觸發斜率（Hardware Trigger Slope）與硬體觸發延遲（s）（Hardware Trigger Delay (s)）；未指定使用工具預設 |

取得型號支援能力後，不支援的模式會停用。已知的讀值記憶體容量會顯示；預期筆數超過容量時顯示 Reading memory exceeded，須明確接受溢位風險。無上限的 Custom 擷取同樣須明確接受溢位風險；未接受時，收合的區塊與卡片會顯示設定警告。

- Measurement 欄位會固定顯示；不適用的欄位會 disabled。
- 實際 model capability 與 numeric limits 仍由 external meters-tool 最終驗證；Desktop 不會重新建立它的 capability database。
- Simulation 會使用 meter simulator profile 的 capability，不會受已保存的 Live meter identity 影響；Live 才使用已保存的 identity。

### 警告：Custom 量測可能遺失資料

- 在 Custom 模式勾選 **允許緩衝區溢位風險（Allow Buffer Overflow Risk）**，表示明確接受可能無法恢復的資料遺失。
- 勾選後即會顯示 **已接受高緩衝區溢位風險（High Buffer Overflow Risk Accepted）**，即使預期筆數未超限或尚未取得能力資料也一樣。
- 只要擷取速度超過 Worker 排空讀值記憶體的速度，就可能遺失 Samples；較低 NPLC 可能提高此風險。
- 反之，即使預期筆數超過容量，只要及時排空，仍可能完整取得資料。
- 預期超限本身不代表已發生 Overflow。

- 有限 Custom 擷取若遺失 Samples，即使所有預定 Trigger 已完成，Worker 仍可能持續等待不足的 Samples，無法自然結束。
- 這不一定代表程式已無法回應：Worker 仍可能接受既有 Workflow 或 Worker Stop 控制。
- 請依需要使用這些控制結束作業； Stop 無法恢復已遺失的資料。
- 這些警告適用於 Simulation 與 Live。
- 持續等待的現象已在 Simulation 重現，尚未確認實體儀器是否有相同行為。

- `summary.ok=true` 或 Process Exit Code 0 都不保證取得全部預期讀值。
- 請一起核對 **Captured**、**Expected Readings**、**Stop Reason** 與 **Data Integrity**。
- Allow Risk 不保證已啟用 Overflow Monitoring，Meters Setup 也沒有獨立的監測控制項。
- 沒有監測結果時，未偵測到 Overflow 不能作為沒有資料遺失的證據。

## 設定實體儀器連線

真實硬體資源（Live Resource）是各實例實際要連接的設備位址，只儲存在本機。上次保存的型號及序號不代表現在已連線。

| 工具 | 如何指定連線 |
| --- | --- |
| Meters、Powers、Scopes | 選擇 VISA 後端（VISA Backend），再列出資源（List Resources）或手動輸入 |
| Serial | UART 的 COM 連接埠（COM Port）或 TCP 的 Host / Port；詳見 [Serial 步驟](../steps/serial.zh-TW.md) |
| Electronic Load | 僅支援系統 VISA（System VISA），列出資源或手動輸入 USB/ASRL INSTR 位址 |
| Wavegen | 系統 VISA USB／區域網路，33510B 和 33521B 也支援 @py 區域網路 |

1. 展開實例的即時裝置（Live Device）。
2. 選擇適用的後端或通訊方式。
3. 列出或輸入位址，確認儀器資訊。
4. 按 **儲存資源（Save Resource）**；若要移除連線設定，使用清除資源（Clear Resource）。

### VISA 後端（VISA Backend）與未儲存的設定

Electronic Load 固定使用系統 VISA（System VISA）。

- **列出資源（List Resources）**：新版執行檔合併搜尋 USB 與 ASRL INSTR 有回應的設備；舊版僅搜尋 USB。
- 即使編輯模式為模擬，此手動搜尋仍向真實連接埠送出識別查詢。請確認所有候選連接埠均已獲授權。
- 搜尋若未完整完成，已取得的結果仍會保留，並顯示相關提示或錯誤。必要時可手動輸入已知且已獲授權的位址。
- **儲存資源（Save Resource）**：重新識別所選受支援的設備後保存。

每個 Meters、Powers、Scopes 實例可獨立選擇 **系統 VISA（System VISA）**（預設，包含舊版設定）或 **PyVISA-py (@py)**，再按 **列出資源（List Resources）**。

- 切換後端會清除該實例的連線位址與設備識別草稿、探索結果、錯誤及舊 Powers 裝置狀態（Device Status），不影響其他實例。
- 重新列出或輸入連線位址後，按 **儲存資源（Save Resource）** 才會一起保存後端、位址與設備資訊。不同後端的位址不會自動轉換或比對。
- 未儲存變更會阻擋 Live 並使先前的 Live Preflight 失效。後端不可用時會明確報錯，不會自動替換。

後端及實體連線屬本機設定，不寫入範本。Simulation 不要求也不使用實體連線；仍可為未來的 Live 執行列出、編輯及保存連線，不會因此切換執行模式或建立假的模擬資源。

### 型號與支援功能

Powers 的設備探索可能提供標準型號識別碼（canonical model ID）。程式將它保存在本機，透過離線能力查詢取得支援的通道與保護功能；此查詢不會連線儀器。

Live 若缺少型號識別或能力資訊，請選擇並儲存受支援的資源後再新增保護設定。Simulation 使用 Powers 模擬器型號的能力，不需要探索或儲存連線。切換至不支援的型號時，範本既有設定仍會顯示。

### 讀取並排空錯誤佇列（Read & Drain Errors）

- 展開 Meters、Powers、Scopes、Wavegen 或 Electronic Load 實例的 **即時裝置（Live Device）**，在 **錯誤佇列** 按下 **讀取並排空錯誤佇列**。
- Meters 需要支援 `read-errors` 命令的 CLI。
- Desktop 會離線檢查 CLI 及已知的 Meters 保存型號。
- 若在同一路徑更換 Meters 執行檔，請在 **工具（Tools）** 選擇 **重新整理（Refresh）**，重新確認支援。
- Live 模式下，請選取並儲存搜尋到的 Scopes 資源，以便 Desktop 確認型號支援。
- Electronic Load 的實機診斷需要已確認可用的執行檔，以及已儲存、識別成功且受支援的 System VISA 資源。連線位址或型號有未儲存的變更時，操作會停用；請先儲存變更或恢復已儲存的選擇。

- **Simulation** 使用對應 Tool 的模擬器，結果顯示 **NO HARDWARE I/O**。
- **Live** 使用已儲存的 Live Resource 及 VISA Backend。Meters、Powers、Scopes 即使 Resource 欄位顯示草稿，仍使用已儲存的目標；Electronic Load 則依上述條件，要求目前位址及型號與已儲存的選擇一致。
- 真實硬體確認視窗會顯示已儲存的位址。讀取會從儀器佇列移除已回傳的項目，過程中不會執行 `*CLS` 或清除其他儀器狀態。

從 Workflow 啟動到停止與收尾完成，所有實例的按鈕都會停用。此診斷須手動操作，
結果僅顯示於 Setup。

結果依讀取順序顯示原始錯誤代碼及訊息。Electronic Load 使用一次排空請求，最多讀取 20 次（包含最後確認為空的讀取），並保留可取得的部分結果。

| 結果 | 意義 |
| --- | --- |
| 佇列原已為空 | 第一次讀取即確認為空 |
| 已確認排空 | 已讀取項目並確認佇列為空 |
| 尚未確認排空 | 達 20 次讀取上限，仍未確認為空 |
| 失敗 | 顯示原因並保留已回傳的項目 |

連線若在讀取途中失敗，儀器可能已移除項目，但尚未回傳。

## Powers：保護設定

- 保護設定（Protection Setup）為選用功能，預設收合。
- 展開後可查看保護欄位、裝置狀態（Device Status）、重新整理狀態（Refresh Status）、保護摘要（Protection Summary）、各通道狀態及清除操作；收合不會讀取或操作儀器，也不會清除設定及操作結果。
- 下方 Live Device、後端、資源探索及移除實例相關控制項仍可見。

- 勾選 **使用保護設定（Use Protection Setup）** 後才能編輯支援欄位；每個實例共用一個核取方塊，新實例預設未勾選。
- 只勾選而未指定值，不會寫入保護資料或勾選狀態。
- 表格列出工具回報的通道及範本既有通道；不支援欄位仍顯示但停用，既有不支援值會提示並保留。
- 實際型號能力與限制由外部工具驗證。

### 保護設定欄位

| 欄位 | 意義 |
| --- | --- |
| OVP 電壓（V）（OVP Voltage (V)） | 過電壓保護門檻；輸入型號支援的電壓值。 |
| OCP | 過電流保護：On／Off。 |
| OCP 延遲（s）（OCP Delay (s)） | 過電流保護延遲秒數；依型號限制。 |
| OCP 延遲觸發（OCP Delay Trigger） | 延遲起算條件：Setting Change（設定變更）或 CC Transition（進入定電流），依型號支援。 |

### 清除與儲存設定

- 數值欄位留白或選擇 **Unchanged** 表示保留儀器原有設定，不會寫入 Template。只保存有設定的通道與欄位。
- 開啟既有 Protection Setup 時，核取方塊會自動勾選。
- 清空某通道最後一項設定時，會移除該通道 record；全部清空後會回到空 setup，取消勾選 **使用保護設定（Use Protection Setup）** 並停用欄位。
- 取消勾選也會清除整個 Protection Setup，所有欄位回到 Unchanged。
- 通道列仍依 capability 顯示，不提供新增或移除 channel 的控制項。
- Protection Setup 與裝置狀態（Device Status）表格的 **Channel** 欄只顯示通道數字；確認訊息使用 **Channel 1**。
- Workflow Sequence 的 compact summary 保留 **CH1**。

### 保護設定執行順序

兩種執行模式都對流程引用且有保護設定的 Powers 實例依序執行：

1. Safe-Off（關閉輸出）。
2. 讀取 Protection Status；若回報保護觸發，阻止執行且不自動清除。
3. 狀態正常時逐通道套用保護設定，才開始工作流程。
4. 流程結束仍執行最終 Safe-Off。

Simulation 透過 powers-tool 實際執行上述模擬輸出及保護操作，不進行真實硬體 I/O。若希望執行期間偵測到保護觸發也使流程失敗，請使用 **Power Protection Status** 與 **Assert**。

### 真實硬體安全檢查

Live 前，每個被流程引用的受支援工具實例都必須有已儲存且非空的連線資源。同次執行不可由不同引用實例共用同一資源。確認視窗列出實例、工具類型、後端、連線位址及可用設備資訊；若確認後後端或位址改變，必須重新確認。

Meters 直流電流使用 **10 A terminal** 時，還須確認實體導線接在 10 A 端子。

## Powers：狀態與清除保護

展開 Protection Setup 可查看 **裝置狀態（Device Status）**。它只在執行期間保留，不寫入範本；開啟 Setup 不會連線 Worker 或進行背景輪詢。Live Device 位於下方，兩種模式均保持可見。

- **保護摘要（Protection Summary）** 集中顯示整體保護、OVP、OCP；讀取前皆為 **—**，之後依回報顯示 CLEAR / OK 或 TRIPPED。
- 通道列來自離線能力、範本既有設定與成功 **重新整理狀態（Refresh Status）** 的回傳；重新整理也更新各列狀態。
- Simulation 使用模擬器通道，不需儲存連線；Live 依已保存的型號資訊建立通道列，不會因此連線儀器。能力不明時保留已設定通道，不猜測其他通道。即使無型號資訊，成功重新整理後也會顯示實際回傳通道，符合條件的保護觸發通道可使用 Clear Protection。
- 切換模式會清除舊狀態為 **—**，並顯示新模式已知的通道。

### 模擬：清除保護

在 Simulation 按重新整理狀態（Refresh Status），會啟動已設定的 powers-tool 模擬 Worker，不需真實硬體資源（Live Resource）。沒有操作執行中時，每個模擬器支援的通道皆可使用 **清除保護…（Clear Protection...）**，不要求保護已觸發。

- 確認後，程式驗證模擬 Safe-Off All，送出所選通道的 `clear-protection`，並在同一 Worker 重新讀取 Protection Status 後才關閉。
- 結果顯示模擬完成及回讀狀態，無硬體 I/O。
- 每次獨立手動操作會啟動新的模擬器；顯示的是該次操作完成時的狀態快照，不會改變真實保護狀態。

### 真實硬體：讀取及清除保護

1. 儲存後端及真實硬體資源（Live Resource）。若尚未儲存或有草稿，裝置狀態（Device Status）會提示；此時不能讀取或清除。
2. 按 **重新整理狀態（Refresh Status）**，使用已儲存的設定暫時連線 Powers。
3. 只有回報 OVP／OCP 觸發且沒有其他作業執行時，該通道的 **清除保護…（Clear Protection...）** 才可用；操作前必須明確確認。
4. 程式先 Safe-Off All，只清除所選通道的保護鎖定，再重新讀取完整狀態。

清除保護不會排除觸發原因，也不會重新開啟輸出。若保護仍觸發，畫面會顯示尚未解除；若回讀顯示輸出仍開啟，程式會顯示警告，不隱藏或自動改變。

流程或其他手動外部操作執行期間，重新整理狀態（Refresh Status）與 Clear Protection 不可用。型號若不支援遠端清除，請依儀器安全規則從面板清除，再按 Refresh Status。

## Scopes：示波器設定

- Scopes Setup 為選用設定。
- 新的 instance 所有欄位都是 **Unchanged**。
- **擷取設定（Acquisition Setup）** 與 **通道設定（Channel Configuration）** 預設收合，可分別使用標題旁的 **+ / −** 獨立操作。
- 收合會保留設定，真實硬體資源（Live Resource）維持在兩個群組之外。
- **擷取類型（Acquisition Type）** 可選 **一般（Normal）**、**平均（Average）**、 **高解析度（High Resolution）** 或 **峰值偵測（Peak）**；只有選擇 **平均（Average）** 時才能編輯平均次數（Average Count）。
- 各通道列提供輸入耦合（Input Coupling）、探棒倍率（Probe Ratio）、頻寬限制（Bandwidth Limit）、波形反相（Waveform Invert）與通道單位（Channel Units）。
- 只保存、套用及回讀明確指定的值；留白或選擇 Unchanged 不會送出命令。

### 設定項目對照

| 欄位 | 用途及可用值 |
| --- | --- |
| 擷取類型（Acquisition Type） | 擷取方式：Normal、Average、High Resolution、Peak。依型號支援。 |
| 平均次數（Average Count） | 平均次數；僅 Average 可編輯，必須是型號支援的整數。 |
| 輸入耦合（Input Coupling） | 輸入耦合：AC 或 DC。 |
| 探棒倍率（Probe Ratio） | 探棒衰減倍率；依實際探棒及型號限制輸入數值。 |
| 頻寬限制（Bandwidth Limit） | 頻寬限制：On／Off。 |
| 波形反相（Waveform Invert） | 波形反相：On／Off。 |
| 通道單位（Channel Units） | 通道單位：Volt 或 Amp。 |

擷取設定（Acquisition Setup）包含前兩項；通道設定（Channel Configuration）按通道設定其餘欄位。所有欄位預設不變更（Unchanged／留白），只有明確指定的值才保存並送至儀器。實際支援範圍由工具提供。

### 型號、回讀確認及錯誤

- 控制項使用 Scopes 提供的離線 capabilities。
- Simulation 使用所選型號（預設 Keysight DSOX4024A）；Live 使用所選 Resource 一起保存的 canonical model ID。
- 資訊未知或不可取得時，會停用新的設定並顯示原因。
- 不支援的欄位仍顯示但反灰；切換型號會保留既有值。
- 實際型號支援與儀器限制由 Scopes 在套用 Setup 時驗證。
- 回讀失敗、缺少資料或與要求的值不符時，執行結果會顯示 Setup FAIL。
- 錯誤會指出 instance，若為通道設定也會指出 channel。
- Setup 成功後才會開始執行 Workflow Step。
- 例如將通道 2 的波形反相（Waveform Invert）設為 On，其餘維持 Unchanged，Setup 會先回讀確認通道 2 已反相，再開始 Workflow。

## Serial：通訊設定

在通訊設定（Communication Setup）選擇 UART（COM Port）或 TCP Client。通訊參數保存於範本，COM 連接埠（COM Port）或 TCP Host／Port 則在 Live Device 保存於本機。

| 介面 | 欄位 | 用途及選項 |
| --- | --- | --- |
| UART | 鮑率（Baud Rate） | 傳輸速率，正整數；新實例預設 115200，須與設備一致。 |
| UART | 資料位元（Data Bits） | 每字元資料位元數：5、6、7、8，預設 8。 |
| UART | 同位檢查（Parity） | 同位檢查：None（預設）、Odd、Even。 |
| UART | 停止位元（Stop Bits） | 停止位元數：1（預設）、2。 |
| UART | 流量控制（Flow Control） | 流量控制：None（預設）、軟體（Software）、Hardware。 |
| UART | UART I/O 逾時（ms）（UART I/O Timeout (ms)） | I/O 逾時毫秒數，非負整數，預設 1000。 |
| TCP | TCP 連線逾時（ms）（TCP Connect Timeout (ms)） | 建立連線的逾時，正整數；預設顯示 3000。 |
| TCP | TCP I/O 逾時（ms）（TCP I/O Timeout (ms)） | 通訊 I/O 逾時，正整數；預設顯示 1000。 |

UART 參數應與設備一致；TCP 不提供探索，模擬不需要 Host 或 Port。詳細接收完成條件及逾時規則見 [Serial 步驟](../steps/serial.zh-TW.md)。

## Wavegen 輸出設定

**輸出設定**預設收合。按下 **+** 展開通道表格；再次收合不會清空已選設定。不支援通道或電壓上下限未成對的警告在收合時仍會顯示。每一列是一個通道。未勾選的欄位仍會顯示但反灰，且不會儲存；勾選欄位旁的核取方塊才會儲存並開放編輯。負載阻抗選取 High-Z 時，阻抗數值欄位保持可見但反灰。所有設定都不勾選時會跳過初始化。若要在第一個步驟之前更新部分設定，請按通道選取所需欄位。可選取負載阻抗（1 至 10000 Ω 或高阻抗）、極性、電壓限制及自動範圍。電壓上下限須成對設定，同時變更阻抗與上下限時也要指定是否啟用限制。啟用限制時須提供上下限。後續設定波形可能改變阻抗。

即使在模擬模式，也要先取得授權才能**列出資源**。系統 VISA 可能探測 ASRL。搜尋到設備不代表可以控制。**儲存資源**會再次識別所選位址。實機執行或讀取錯誤佇列前請先儲存目前位址及後端。若序號變更或無法重新載入已儲存的識別資料，請核對設備並重新儲存。讀取會消耗佇列，最多讀取 20 次，包含確認空佇列的查詢。若回報的設備資料矛盾，即使已讀到部分錯誤，也無法確認佇列狀態。達上限或讀取失敗時，請先檢查已取得的證據再決定是否繼續。詳見 [Wavegen 步驟](../steps/wavegen.zh-TW.md)。

## Electronic Load：保護與輔助設定

- 新增 Electronic Load 工具實例後，可分別展開預設收合的 **保護設定（Protection Setup）** 與 **輔助設定（Auxiliary Setup）**。
- 即時裝置（Live Device）是獨立區塊。
- 收合不會清空設定，工具實例摘要顯示已配置的保護、平均次數與 VON。

### Electronic Load 保護設定

| 欄位 | 用途 |
| --- | --- |
| 軟體過電流保護（Software overcurrent protection） | 選擇是否啟用，或保留原設定 |
| 軟體電流上限／延遲（Software current limit / delay） | 設定電流限制與延遲 |
| 軟體功率上限／延遲（Software power limit / delay） | 設定功率限制與延遲 |
| 硬體功率上限（Hardware power limit） | 設定硬體功率限制 |

僅在執行開始時套用已填寫且適用的欄位；留空或保留原設定不會改變設備原有值。依目前型號支援的欄位與範圍設定。

| 手動操作 | 行為 |
| --- | --- |
| 保護狀態（Protection Status） | 查看保護設定與目前作用中的保護條件 |
| 清除保護（Clear Protection） | 需明確確認且負載輸入為 OFF；結果顯示 Input 與保護條件 |

### Electronic Load 輔助設定

| 設定 | 用途及限制 |
| --- | --- |
| 平均次數（Average count） | 在執行開始時套用整數；遵守畫面顯示的型號範圍，留空則保留設備原設定 |
| 執行前套用 VON（Apply VON at Run setup） | 啟用後設定 VON 閾值（VON threshold）與 VON 鎖定（VON latch）；未設定則保留設備原值 |
| 平均次數狀態（Average Status） | 讀取目前平均次數，不更新範本 |
| VON 狀態（VON Status） | 讀取目前 VON 設定，不更新範本 |

> **限制：** 實機 VON 要求 Fixed CC，且 Input、Short、Transient、Timer 皆為 OFF。

- 手動查詢或清除在模擬模式下各使用新的模擬器；範本中的寫入設定在執行開始時套用。
- 保護狀態、清除保護、平均次數狀態與 VON 狀態均需要已確認可用的執行檔。實機操作前須先儲存識別成功且受支援的 System VISA 資源；目前位址及型號須與已儲存的選擇一致。未儲存的變更會停用操作，直到儲存或恢復原選擇。
- 讀取並排空錯誤請參閱本章共用說明。

Electronic Load 目前僅支援前景步驟；Slow Rise、Input Timer 控制及背景擷取不在整合範圍。

執行前及結束後的安全規則請參閱[模擬與真實硬體執行](execution.zh-TW.md)；步驟參數與範例請參閱 [Electronic Load 步驟](../steps/electronicload.zh-TW.md)。
