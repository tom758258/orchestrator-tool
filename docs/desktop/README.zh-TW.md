# Orchestrator Tool Desktop

Desktop 是以 Windows 為優先的 Tauri 2／React／TypeScript／Vite 應用程式，負責 Tool Instance 設定、Template 與 Workflow 編輯、Simulation／Live 執行、進度、結果、Example 與匯出；透過 Tauri 2 Native Command 直接使用共用 Core，而非另外執行診斷 CLI。本文件提供開發設定、元件責任及技術限制；一般操作請參考 [Desktop 使用指南](USER_GUIDE.zh-TW.md)。

## 快速導覽

- [用途與架構](#用途與架構)
- [開發環境與安裝](#開發環境與安裝)
- [開發與建置](#開發與建置)
- [多語系與 Help](#多語系與-help)
- [套件與進入點](#套件與進入點)
- [前端模組分工](#前端模組分工)
- [Tauri Backend 整合](#tauri-backend-整合)
- [應用程式配置與 Workflow 編輯](#應用程式配置與-workflow-編輯)
- [Tool Setup 與資源](#tool-setup-與資源)
- [Run、停止與安全清理](#run停止與安全清理)
- [Foreground 與 Background](#foreground-與-background)
- [Runtime Results 與匯出](#runtime-results-與匯出)
- [Example Library](#example-library)
- [Tauri 命令參考](#tauri-命令參考)
- [事件與資料傳輸](#事件與資料傳輸)
- [設定與保存](#設定與保存)
- [驗證](#驗證)
- [疑難排解](#疑難排解)
- [文件導覽](#文件導覽)

## 用途與架構

| 層級 | 責任 |
| --- | --- |
| React／TypeScript | Draft、Sequence Editor、Tool Setup、Runtime 互動與結果呈現。 |
| Tauri | Native Command、本機檔案／設定、作用中操作鎖、IPC 轉換與保留結果。 |
| Core | Template 驗證、Registry／Adapter、執行、排程、Worker 通訊及清理。 |
| 外部工具 | 設備／協定專屬行為及實體 I/O。 |

CLI 與 Desktop 直接呼叫 Core 的 `run_prepared`。Desktop 取得共用鎖後才能接觸實機，並保留原有的執行中檢查。使用 Core，避免在 Frontend 建立第二套 Workflow Engine。Tauri State 及序列化 DTO 是應用內部邊界，非公開 HTTP API。

## 開發環境與安裝

- **開發需求：** 需安裝 Rust 1.94 以上（Desktop 鎖定相依的需求，目前為 Tauri 2.13）、Node.js、npm 及 Tauri 2 的平台需求；CI 使用 Node.js 24，Rust crates 使用 edition 2024。確切相依版本以 Lockfile 為準；CI 版本不代表最低支援承諾。Windows 使用**系統提供**的 Microsoft Edge WebView2 Runtime。
- **啟動檢查（Windows）：** Orchestrator Tool 在建立 Tauri 視窗前檢查是否可用。
- **缺少 Runtime（Windows）：** 若不存在，原生 Windows 對話框提供 Yes 開啟 [Microsoft 官方 WebView2 網頁](https://developer.microsoft.com/microsoft-edge/webview2/)，或 No 關閉 Orchestrator Tool；兩種選擇都不會建立應用視窗。
- **安裝方式（Windows）：** 程式不會自行下載、安裝或打包 WebView2；請安裝後重新啟動。
- **其他啟動錯誤（Windows）：** 若檢查通過但視窗初始化失敗，原生對話框會呈現實際 Tauri 錯誤。

## 開發與建置

在 `apps/desktop` 內執行：

```sh
npm ci
npm run tauri -- dev
npm test
npm run typecheck
npm run build
npm run tauri -- build --no-bundle -- --locked
```

首次設定或 Lockfile 變更後安裝鎖定的相依套件。Tauri 自動啟動 Vite 並提供 Native Backend；僅前端的 `npm run dev` 無 Native Command、本機 Worker 或完整 Workflow 能力。Frontend Build 只產生 `apps/desktop/dist/` 資源；Tauri Build 產生 `apps/desktop/src-tauri/target/release/` 下單獨的 Windows Desktop EXE。完整雙 EXE 及授權發行套件使用 Repository 根目錄 PowerShell 的 `.\scripts\build-all.ps1`（見[專案 README](../../README.zh-TW.md)），與正式發布驗收不同。

Tauri 位於 Root Workspace 外，有自己的 Cargo Manifest 與 `Cargo.lock`；Frontend 使用 `apps/desktop/package-lock.json`。先安裝並建置前端資源，再從 Repository 根目錄執行：

```sh
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

前端測試使用 Node Test 與 Vitest；Component Test 涵蓋 UI 行為並在 Tauri 邊界模擬 Native I/O。Tauri 測試涵蓋應用／IPC 及原生邊界；Core 測試負責共用 Workflow 與 Adapter 邏輯。依 [AGENTS.md（英文）](../../AGENTS.md) 與 [Testing Guidelines（英文）](../testing-guidelines.md) 先執行聚焦檢查，再進行適用基準。Build、前端模擬測試、Windows 原生 GUI、實際 Tool Simulation 與實體硬體各為不同驗證證據，不可由其他類別推論 Live 行為。

## 多語系與 Help

- `apps/desktop/src/` 管理 React UI、Workflow／Tool Setup／Runtime／Output／Example 呈現及 `en`／`zh-TW` 翻譯。
- `apps/desktop/src-tauri/` 是**獨立** Rust Cargo Workspace，直接使用 `orchestrator-tool-core`，不透過診斷 CLI 執行 Workflow。
- 語言使用 `orchestrator-tool.locale`、系統／淺色／深色外觀使用 `orchestrator-tool.theme`，兩者分開保存。英文與繁中 UI 文字位於 `src/i18n/en/`、`src/i18n/zh-TW/`，變更可見 UI 時同步維護兩種語言。
- Desktop Help 使用雙語 [使用者指南](USER_GUIDE.zh-TW.md)、[英文使用者指南](USER_GUIDE.md) 及其 Guide／Step 章節；CLI Help 使用自己的 [使用者指南](../cli/USER_GUIDE.zh-TW.md) 及 [英文版](../cli/USER_GUIDE.md)。[Help 維護 README（英文）](../help/README.md) 說明來源、Python 依賴及產生／檢查指令。Help 來源修改時，從 Repository 根目錄執行 `python scripts/generate_help.py --write` 更新已追蹤產物；不得手動修改已產生的 HTML／CSS。一般建置使用既有 Help，不需要 Python。

## 套件與進入點

以下為相對於 `apps/desktop/` 的路徑：

| 範圍 | 入口 |
| --- | --- |
| 應用程式 | `src/main.tsx`、`src/App.tsx` |
| Template 與 Workflow | `src/templateDraft.ts`、`src/workflow.ts`、`src/SequenceEditor.tsx`、`src/StepPropertiesEditor.tsx` |
| Tool Setup | `src/ToolSetupEditor.tsx`、`src/toolSetup/`、`src/LiveDeviceSetup.tsx` |
| Runtime | `src/runLifecycle.ts`、`src/useLivePreflight.ts`、`src/WorkflowRunSummary.tsx` |
| Output | `src/OutputCharts.tsx`、`src/BackgroundOutput.tsx`、`src/VirtualizedOutputTable.tsx` |
| Example | `src/example/` |
| 多語系與外觀 | `src/i18n/`、`src/theme.ts`、`src/styles.css` |
| 原生應用程式 | `src-tauri/src/main.rs`、`src-tauri/src/tool_commands.rs`、`src-tauri/src/template_commands.rs`、`src-tauri/src/stored_run.rs`、`src-tauri/src/examples.rs` |
| 測試與設定 | `tests/`、`package.json`、`vite.config.ts`、`src-tauri/tauri.conf.json` |

- 正式格式詳見 [contracts](../contracts/)、[Template Format](../contracts/template-schema.md)、[Example Package](../contracts/example-package.md)；架構詳 [Repository 架構（英文）](../architecture/overview.md) 及 [External Tool Boundary](../architecture/external-tool-boundary.md)。其他元件參閱 [Core README](../core/README.zh-TW.md)、[CLI README](../cli/README.zh-TW.md) 與 [貢獻指南（英文）](../CONTRIBUTING.md)。

## 前端模組分工

- **Frontend：** 前端負責 Draft 編輯、控制項、UI State、語言／主題、進度及結果畫面。SequenceEditor 呈現 Workflow，Apache ECharts 呈現圖表，Example 編輯器使用既有文件／圖形元件。原生操作透過 Tauri 邊界；UI 驗證及顯示不得成為第二套 Core Engine。
- **Adapter：** `src-tauri/src/` 的 Native Command 負責本機檔案與設定、對話框、Example Library、Run 工作階段、IPC 轉換與保留結果的查詢。共用 Template 語意、排程、外部程序與 Worker 生命週期委派給 `orchestrator-tool-core`。外部執行檔仍為獨立安裝的 Tool 發行套件。診斷 CLI 不是 Desktop 執行依賴。
- **Workflow 與 Runtime：** Desktop 載入／編輯／儲存可攜式 Draft Template。驗證委派 Core；執行結合 Draft、本機設定及已選模式，Live 有明確 Preflight 與確認。Core 發出進度與已提交資料列；Tauri 批次傳送精簡 Metadata 並提供有界資料查詢。Rust 的目前 StoredRun 擁有 Template 快照、已提交 Foreground 資料列、執行紀錄與 Background Store。前端依該 Run 呈現結果、圖表與匯出控制項；後續 Draft 修改不重新解讀快照。Run 期間防護衝突操作與手動匯出。Stop 依循 Core 的 Graceful Stop 與清理契約，而非強制取消；結束後的失敗／未完成 Run 可保留已提交部分結果。

| 資料 | 責任歸屬 |
| --- | --- |
| 可攜式 Template | 邏輯 Tool Instance、設定、支援的 Simulation 型號、依序執行的 Workflow 及選用的圖表定義 |
| 本機設定 | OS／Tauri 設定目錄內的 `orchestrator.toml`：每個 Tool Type 的 EXE 路徑、每個 Instance 的 Live Resource／Backend 與適用身分資訊 |
| 工作階段 | 模式、暫時 UI／圖表狀態及 Run 範圍內的授權 |
| Runtime Results | Rust 記憶體中的一個 Last Run；非永久 History，不混存於 Template |
| 匯出檔案 | 明確匯出的 CSV／XLSX 與其他支援的輸出檔案，獨立於 Template |

只有選擇將圖表定義與 Template 一起儲存時才保存定義；Runtime Sample、結果、載入狀態、匯出目的地皆不保存於其中。請勿將私密本機資源位址／身分與原始結果資料放入公開 Fixture。

## Tauri Backend 整合

| Backend 模組 | 責任 |
| --- | --- |
| `main.rs` | ActiveRun、Run／Stop、Live Preflight、進度 Channel、結果／Background 查詢與匯出、Help。 |
| `desktop_config.rs` | 本機 TOML 執行檔／資源／Backend／身分設定與識別儲存。 |
| `tool_commands.rs` | Tool Status、探索、Capability、指定設備診斷。 |
| `powers_commands.rs` | 手動電源 Protection／Status 與受防護 Clear。 |
| `template_commands.rs` | 建立／驗證 Draft、Template 檔案 I/O、Send File Preflight。 |
| `stored_run.rs` | 記憶體快照、已提交資料列、分頁查詢及圖表／統計 DTO。 |
| `orchestrator-tool-core/src/stream_csv.rs` | CSV Streaming 生命週期／Status 與寫入失敗處理。 |
| `example_library.rs / examples.rs` | 內建／Library 掃描、版本控管 Editor Session 及視窗／資源／剪貼簿操作。 |


## 應用程式配置與 Workflow 編輯

| UI 範圍 | Frontend 責任 |
| --- | --- |
| Tool Setup | ToolSetupEditor／toolSetup：邏輯 Instance、角色、模式專屬 Setup 及 Capability；LiveDeviceSetup 對應 Resource／Backend／Identity。 |
| Sequence Editor | SequenceEditor、StepPropertiesEditor、stepEditing/templateDraft：依序巢狀 Step、Tool Action、Variable、Binding、控制／資料處理與本機 Draft 編輯。 |
| Runtime | runLifecycle/useLivePreflight：Run 起始、Stop、結果快照關聯。 |
| Output／Chart | VirtualizedOutputTable、OutputCharts、chartData、chartPanels：有界查詢呈現已提交資料，不重作 Core。 |
| Background | BackgroundSetup、InteractionEditor、BackgroundOutput、BackgroundChartPanel：Worker／Capture 設定、Interaction 與記錄資料。 |
| Example | example/ 管理文件、資源檢視與 Library／Editor Session 控制。 |

Draft 於本機編輯；Native Create／Validate／Save／Load 經 Core 驗證。儲存的 Template 可攜式且可含圖表定義，不含實際 Run Data、Live Resource、EXE 路徑或授權。執行前確認 Serial Send File 依賴；Example 資源保留於執行生命週期。精確 JSON／Binding 規則見 Template 契約。

## Tool Setup 與資源

六種已登錄 Tool Type 為 Meters、Powers、Scopes、Serial、Wavegen、Electronic Load；相同 Type 可有多個獨立 Instance 共用其已配置 EXE。UI 區分 Setup 與依 Instance 的 Live Resource／Backend／Identity。探索及 Capability 本身不授權 Live Action；型號專屬欄位須受支援且身分符合目標。Power Protection Refresh／Clear、Wavegen／Electronic Load Identify、Load Settings 及 Error Queue 操作沿用適用 Adapter 與目標檢查。

- Simulation 使用支援的已選型號／Profile，不使用實體資源或變更 Live Binding。Foreground／Background 支援依 Tool Type 而異。
- Live 明確確認 Resource 選擇及 Preflight。Run Command 重新驗證已確認 Resource／Backend Map 並套用 Adapter 專屬身分／授權。未知或衝突目標拒絕，不默默代換。
- Meters／Scopes／Serial 支援適用模式 Background；Powers／Wavegen／Electronic Load 不支援。詳見 Core 與 Template 參考。

## Run、停止與安全清理

1. UI 建立 Draft 並驗證、檢查 Serial Send File 依賴、選擇模式；Live 另執行 Preflight 與明確確認。
2. Native Register／Example Lease 防護衝突作用中操作。驗證與準備可能在建立 StoredRun 前拒絕；建立 StoredRun 時確定目前 Run ID。
3. Core 使用已準備規格執行，Tauri 保留已提交事件並傳精簡進度。Native Result<RunMetadataDto, String> 可能成功回傳失敗／停止狀態 Metadata；須檢查 status/completed_successfully/error，不以 Promise Resolve 判定 Workflow 成功。
4. Loop Stop 指定 Loop Step；匹配的迭代邊界消耗請求。Global Stop 指定目前 Run ID 並送合作式停止訊號；過期／無作用中 Run／手動操作拒絕。重複接受請求不證明已終止，不保證 Force-kill 或立即中斷。
5. Worker、Capture、Background Output 與安全清理由 Core 負責。Native 操作完成後 ActiveRun 解除；UI 結果存取／匯出遵循終止狀態。失敗或停止仍保存已提交的部分資料列；未成功作用域的暫存資料列捨棄。

## Foreground 與 Background

FG Action 依 Workflow 順序執行。BG 由 Worker ON 啟動，獨立 Capture ON／OFF 期間記錄 Dataset；Worker OFF 結束。Capture OFF 不停止來源。Get Latest／Wait Next 及支援的 BG Command 不需 Capture ON，但須 Worker ON 與啟用 Interaction。Data Buffer 保留獨立於 Capture 與 Latest／Next；有限容量、Overflow 及品質錯誤須呈現。依 Run ID／Background ID／Dataset ID 查詢，而非目前 Draft 或任意檔案路徑。

## Runtime Results 與匯出

| 資料 | 存取與生命週期 |
| --- | --- |
| Current Run | StoredRuns 保存單一目前 StoredRun，新 Run 接收後取代先前 Run；非永久 History。Run ID 防護過期呼叫。 |
| Template Snapshot | StoredRun 於建立 Run 時擷取 Template；變更 Draft 不重新解讀結果。 |
| Execution／Messages | 精簡 Step 執行紀錄與依序訊息視窗，含 Offset／Limit 及 Metadata。 |
| Page Rows | 已提交 FG 資料列；Revision／Total 及有界 Page 視窗；Frontend Virtualized。 |
| Background | 記錄 Dataset Metadata、資料列、Monitor 與 Chart Series，含資料品質狀態。 |
| Charts | 依保留 Sample／Row 計算 Numeric Series、Histogram、Box Plot；Frontend 渲染 Chart PNG 位元組。Serial RX 不是數值圖表來源。 |
| Manual Export | 已提交 Output Page 的 CSV／XLSX（單一／全部）；Background Dataset 選取：CSV／XLSX 含適用分檔／Scopes／Serial 顯示選項；BIN 僅支援 Serial RX（串接原始位元組）。Run 中禁止。 |
| Streaming CSV | 選用執行中 Writer 及 Status；不同於終止後手動匯出。 |

使用結果查詢，避免每個進度事件傳完整 Dataset。匯出不重作設備 Action。失敗／停止的終止 Run 可有可匯出部分結果。後續錯誤前已寫入檔案不代表匯出完整。

## Example Library

內建 Example 有多語 Manifest 與共用 Template 資源。Directory Scan 可依 Request 取消，新掃描取代舊掃描。Example Library 選取來源並檢查執行資源是否需要目的地。Core 負責封裝／文件／參照／資源驗證；Editor Session Snapshot 使用 Version／Revision、Reference Sequence 與 Resource Token 防止過期編輯。匯入使用 Native Binary IPC，資源預覽／附件限制在視窗／Session。Example Viewer／Editor 生命週期與主 Workflow 操作分離；關閉 Viewer 可要求 Docking。Workflow Run 持有 Example Lease 直到清理完成，避免必要執行資源遺失。

## Tauri 命令參考

下列涵蓋 `apps/desktop/src-tauri/src/main.rs` 全部目前註冊命令。輸入使用 Frontend camelCase Argument 名稱；`?` 表示選用 Rust／IPC 參數，而非 Key 的字面字符。Tauri 注入 AppHandle、Window 與 State，非呼叫端 Payload 欄位。回傳值為摘要成功型別（Rust 名稱），非完整 JSON Schema。一般命令 Result 錯誤為 String（Draft 驗證使用 DraftValidationError）；Stop 回傳 Boolean、simulation_models 直接回傳型號 Slice。原始 Request／Response 路徑另註明。這些是內部命令，非對外支援 API。

### 工具探索、設定與診斷

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `get_tool_status`<br>`tool_commands.rs` | 輸入：—<br>回傳：`Vec<ToolStatusDto>` | 已登錄工具的 EXE 與 Manifest 檢查狀態。 |
| `list_live_resources`<br>`tool_commands.rs` | 輸入：`toolId`, `backend`<br>回傳：`Vec<LiveResourceCandidate>` | 由 Core 依 Tool 與 Backend 探索資源。 |
| `get_wavegen_capabilities`<br>`tool_commands.rs` | 輸入：`modelId?`, `executionMode`<br>回傳：`Value` | 依模式／型號查詢 Capability，非 Live 身分確認。 |
| `identify_and_save_wavegen_resource`<br>`desktop_config.rs` | 輸入：`instanceId`, `resource`, `backend`, `expectedModelId?`<br>回傳：`()` | 識別選取 Live Resource、驗證預期型號及儲存身分／Backend；互斥手動操作。 |
| `get_electronicload_capabilities`<br>`tool_commands.rs` | 輸入：`modelId?`, `executionMode`<br>回傳：`Value` | 依模式／型號離線查詢 Capability。 |
| `discover_electronicload_resources`<br>`tool_commands.rs` | 輸入：—<br>回傳：`Discovery` | 以已配置外部 Tool 互斥手動探索。 |
| `electronicload_settings_operation`<br>`tool_commands.rs` | 輸入：`instanceId`, `executionMode`, `command`, `confirm`, `confirmedResource?`, `confirmedModelId?`<br>回傳：`Value` | 互斥的設定操作；依情況檢查 Live 目標確認及 Confirm Flag。 |
| `identify_and_save_electronicload_resource`<br>`desktop_config.rs` | 輸入：`instanceId`, `resource`, `expectedModelId?`<br>回傳：`()` | 識別選取 Load Resource 並儲存預期身分；互斥手動操作。 |
| `read_and_drain_errors`<br>`tool_commands.rs` | 輸入：`toolId`, `instanceId`, `executionMode`, `simulationModelId?`, `confirmedResource?`, `confirmedModelId?`, `confirmedBackend?`, `confirmedSerial?`<br>回傳：`ErrorQueueResult` | 互斥手動 Error Queue 操作；選定模式／型號及適用 Live 目標防護。 |
| `check_meters_error_queue_support`<br>`tool_commands.rs` | 輸入：`instanceId`, `executionMode`, `simulationModelId?`<br>回傳：`()` | 驗證指定 Meters 上下文 Capability。 |
| `simulation_models`<br>`tool_commands.rs` | 輸入：—<br>回傳：`&'static [SimulationModel]` | 靜態型號列表；不啟動 EXE。 |
| `get_meters_capabilities`<br>`tool_commands.rs` | 輸入：`model?`, `executionMode`<br>回傳：`MetersCapabilities` | 模式／型號專屬 Capability 檢查；Simulation 回傳型號須符合選擇。 |
| `get_powers_capabilities`<br>`tool_commands.rs` | 輸入：`modelId?`, `executionMode`<br>回傳：`PowersCapabilities` | 模式／型號專屬 Capability 回覆。 |
| `get_scopes_capabilities`<br>`tool_commands.rs` | 輸入：`modelId?`, `executionMode`<br>回傳：`ScopesCapabilities` | 模式／型號專屬 Capability 回覆。 |
| `refresh_powers_status`<br>`powers_commands.rs` | 輸入：`instanceId`, `executionMode`, `simulationModelId?`<br>回傳：`PowersProtectionStatus` | 選定模式／Instance／型號的互斥手動 Protection Status。 |
| `clear_powers_protection`<br>`powers_commands.rs` | 輸入：`instanceId`, `channel`, `executionMode`, `simulationModelId?`<br>回傳：`PowersClearResult` | 指定 Channel 的互斥 Protection Clear，沿用 Adapter 檢查及讀回。 |
| `get_live_resources`<br>`desktop_config.rs` | 輸入：—<br>回傳：`BTreeMap<String, String>` | 載入已儲存 Instance Resource Map。 |
| `get_live_backends`<br>`desktop_config.rs` | 輸入：—<br>回傳：`BTreeMap<String, VisaBackend>` | 載入已儲存 Instance Backend Map。 |
| `get_live_resource_identities`<br>`desktop_config.rs` | 輸入：—<br>回傳：`BTreeMap<String, ResourceIdentity>` | 載入已儲存 Instance Identity Map。 |
| `set_live_resource`<br>`desktop_config.rs` | 輸入：`instanceId`, `resource`, `identity?`, `backend`<br>回傳：`()` | 儲存 Instance Resource、Backend 與選用 Identity。 |
| `remove_live_resource`<br>`desktop_config.rs` | 輸入：`instanceId`<br>回傳：`()` | 移除已儲存資源綁定與相關狀態。 |
| `set_tool_executable`<br>`desktop_config.rs` | 輸入：`toolId`, `path`<br>回傳：`()` | 儲存已登錄 Tool Type 的 EXE 路徑。 |
| `reset_tool_executable`<br>`desktop_config.rs` | 輸入：`toolId`<br>回傳：`()` | 移除 Tool Type 已配置的 EXE 路徑。 |

### Template 與 Run

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `check_live_preflight`<br>`main.rs` | 輸入：`templateJson`<br>回傳：`Vec<String>` | 依已配置 Live 上下文檢查 Draft Setup／Action Capability；回傳問題，非完整 Template 驗證或授權。 |
| `run_workflow_simulation`<br>`main.rs` | 輸入：`exampleVersion?`, `templateJson`, `onProgress`, `streamCsv?`, `scopesOutputFolder?`, `backgroundCsv?`<br>回傳：`RunMetadataDto` | 互斥 Simulation Run、進度 Channel、最終保留 Metadata；不使用硬體。 |
| `run_workflow_live`<br>`main.rs` | 輸入：`exampleVersion?`, `templateJson`, `confirmedResources`, `confirmedBackends`, `onProgress`, `streamCsv?`, `scopesOutputFolder?`, `backgroundCsv?`<br>回傳：`RunMetadataDto` | 互斥 Live Run；重新驗證已確認資源／Backend 及適用 Setup／授權。 |
| `request_workflow_stop`<br>`main.rs` | 輸入：`loopStepId`<br>回傳：`bool` | 依 Step ID 要求選定 Loop 停止；Boolean 表示請求接受，不代表完成。 |
| `request_global_workflow_stop`<br>`main.rs` | 輸入：`runId`<br>回傳：`bool` | 對匹配作用中 Run ID 要求合作式 Global Stop；過期／不存在／手動操作回傳 false。 |
| `create_workflow_draft`<br>`template_commands.rs` | 輸入：—<br>回傳：`String` | 依 Core Draft 預設建立初始 Template JSON。 |
| `validate_workflow_draft`<br>`template_commands.rs` | 輸入：`templateJson`<br>回傳：`String` | 解析及驗證 Draft；回傳標準 JSON 或 DraftValidationError。 |
| `save_workflow_template`<br>`template_commands.rs` | 輸入：`path`, `templateJson`<br>回傳：`String` | 驗證 Draft、於選取路徑儲存 JSON 並回傳標準 JSON；資源處理屬獨立檢查／Example 流程。 |
| `load_workflow_template`<br>`template_commands.rs` | 輸入：`path`<br>回傳：`String` | 載入、驗證並回傳 Template JSON；Send File 檢查另行執行。 |
| `check_serial_send_files`<br>`template_commands.rs` | 輸入：`templateJson`<br>回傳：`Vec<String>` | 檢查 Serial Send File 參照，回傳 Preflight 問題。 |

### Runtime Results 與匯出

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `get_background_output`<br>`main.rs` | 輸入：`runId`, `backgroundId`, `datasetId?`, `offset`, `limit`<br>回傳：`BackgroundOutputDto` | 查詢目前 Run 的 Background Dataset／Monitor Metadata 及有界資料列。 |
| `get_background_chart_series`<br>`main.rs` | 輸入：`runId`, `backgroundId`, `datasetId`, `query`<br>回傳：`BackgroundChartSeries` | 依目前 Run、Background、Dataset 查詢圖表資料。 |
| `export_background_datasets`<br>`main.rs` | 輸入：`runId`, `datasetIds`, `outputFolder`, `format`, `rowsPerFile`, `scopesMode?`, `serialFormat?`<br>回傳：`Vec<String>` | 執行結束後手動匯出選定已記錄 Dataset：CSV／XLSX，或僅適用 Serial RX 的 BIN（串接原始位元組）。BIN 遇到任何非 Serial 選取項目時，在建立檔案前即拒絕。回傳輸出路徑。 |
| `get_last_run_page_rows`<br>`main.rs` | 輸入：`runId`, `page`, `offset`, `limit`<br>回傳：`PageRowsDto` | 有界已提交 Page 資料列與 Offset／Total／Revision；僅匹配 Run。 |
| `get_last_run_executions`<br>`main.rs` | 輸入：`runId`, `offset`, `limit`<br>回傳：`ExecutionRowsDto` | 有界精簡執行紀錄；僅匹配 Run。 |
| `get_last_run_messages`<br>`main.rs` | 輸入：`runId`, `target`, `offset`, `limit`<br>回傳：`MessageRowsDto` | 依 Target 查詢有界訊息；匹配 Run 與 Revision。 |
| `get_last_run_chart_series`<br>`main.rs` | 輸入：`runId`, `page`, `outputs`, `startRow`, `limit`<br>回傳：`ChartSeriesDto` | 目前 Run 的指定 Output／Page 有界數值 Series。 |
| `get_last_run_histogram`<br>`main.rs` | 輸入：`runId`, `page`, `output`, `mode`, `value?`<br>回傳：`HistogramDto` | 對目前 Run 的一個 Output 與指定 Mode／Value 計算 Histogram。 |
| `get_last_run_box_plot`<br>`main.rs` | 輸入：`runId`, `page`, `outputs`<br>回傳：`BoxPlotDto` | 對目前 Run 指定 Output 名稱計算 Box Plot 統計。 |
| `clear_last_run`<br>`main.rs` | 輸入：`runId`<br>回傳：`()` | 清除匹配的保留結果（UI 於 Busy 時禁止 Clear）；過期 ID 拒絕，無結果不操作。 |
| `export_last_run_pages`<br>`main.rs` | 輸入：`runId`, `destinationPath`, `page?`, `format`<br>回傳：`()` | Run 後手動 CSV／XLSX 匯出已提交資料；單 Page 或全部、目的地路徑／目錄。 |
| `save_chart_png`<br>`main.rs` | 輸入：`destinationPath`, `pngBytes`<br>回傳：`()` | 將提供的 PNG 位元組寫至指定目的地；非 Capture／Run 操作。 |

### Example Library

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `example_built_ins`<br>`example_library.rs` | 輸入：—<br>回傳：`Vec<Manifest>` | 內嵌多語 Manifest，不掃描檔案系統。 |
| `example_library_scan`<br>`example_library.rs` | 輸入：`path`, `request`<br>回傳：`Scan` | 掃描選定目錄，取代先前掃描；關聯 Request。 |
| `example_library_cancel`<br>`example_library.rs` | 輸入：`request`<br>回傳：`()` | 僅合作式取消匹配的掃描 Request。 |
| `example_library_folder`<br>`example_library.rs` | 輸入：`path`<br>回傳：`PathBuf` | 解析來源目錄，拒絕無效來源。 |
| `example_library_open_folder`<br>`example_library.rs` | 輸入：`path`<br>回傳：`()` | 在 OS 檔案管理器開啟已驗證來源目錄。 |
| `example_library_template`<br>`example_library.rs` | 輸入：`source`<br>回傳：`TemplateInfo` | 開啟 Example Metadata；回傳 ID 與執行資源是否需要目的地。 |

### Example Session 與視窗

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `example_snapshot`<br>`examples.rs` | 輸入：—<br>回傳：`Snapshot` | 目前 Example 視窗／Session 的快照。 |
| `example_change`<br>`examples.rs` | 輸入：`version`, `change`, `request`<br>回傳：`Snapshot` | 版本控管的 Session 變更；Apply 檢查衝突 Run 並發布結果快照。 |
| `example_dependencies`<br>`examples.rs` | 輸入：`version`, `template`<br>回傳：`Vec<String>` | 對已檢查 Session 解析待處理 Template 資源來源。 |
| `example_references`<br>`examples.rs` | 輸入：`version`, `sequence`, `template`, `referenceView?`<br>回傳：`()` | 更新 Template／Reference View；拒絕過期版本並忽略舊 Sequence。 |
| `example_locate`<br>`examples.rs` | 輸入：`version`, `target`<br>回傳：`()` | 於主畫面定位 Step／Tool／Chart；須有 Editor 及有效目標。 |
| `example_image`<br>`examples.rs` | 輸入：`version`, `token`, `key`<br>回傳：`Response` | 依 Session Token 與 Key 取二進位預覽；檢查視窗權限。 |
| `example_attachment`<br>`examples.rs` | 輸入：`version`, `token`<br>回傳：`()` | 經原生對話框儲存附件；取消不操作。 |
| `example_import`<br>`examples.rs` | 輸入：`raw request`<br>回傳：`FileRef` | 以 Version／Key／Image Request Header 及已檢查 Editor Session 匯入原始資產；作用中操作時拒絕替換 Execution-bound 檔案。 |
| `example_picker_focus`<br>`examples.rs` | 輸入：—<br>回傳：`()` | 僅 Editor 的焦點恢復，依平台處理。 |
| `example_clipboard`<br>`examples.rs` | 輸入：`version`, `request`, `tokens?`<br>回傳：`BTreeMap<u64, FileRef>` | 將 Session 剪貼簿檔案 Token 映射 FileRef。 |
| `example_clipboard_image`<br>`examples.rs` | 輸入：`version`<br>回傳：`Response` | 讀原生剪貼簿圖片位元組；檢查 Editor 與 Version。 |
| `example_clipboard_marker`<br>`examples.rs` | 輸入：`version`, `request`, `write`<br>回傳：`bool` | Editor 範圍剪貼簿 Marker 檢查／寫入，檢查 Request 權限。 |
| `example_close`<br>`examples.rs` | 輸入：—<br>回傳：`()` | Example 視窗關閉流程；Viewer 改為要求停靠。 |
| `example_running`<br>`examples.rs` | 輸入：—<br>回傳：`bool` | 檢查作用中 Workflow／手動操作。 |
| `example_retain`<br>`examples.rs` | 輸入：`version`, `tokens`, `through?`<br>回傳：`()` | 保留被參照 Editor Resource Token，可指定 Through 上限；檢查 Version。 |
| `example_submit`<br>`examples.rs` | 輸入：`version`, `action`, `draft?`, `request`<br>回傳：`()` | 向主視窗送 Editor Action／Draft 或先前 Request Status；Status 除外檢查版本。 |
| `example_window`<br>`examples.rs` | 輸入：`label`, `action`, `title`, `epoch?`<br>回傳：`WindowReply` | 僅開啟／管理 Editor 或 Viewer；Epoch 關聯 Viewer 生命週期。 |

### Help

| Command／模組 | 輸入與成功回傳 | 用途及限制 |
| --- | --- | --- |
| `open_help`<br>`main.rs` | 輸入：`locale`, `theme`<br>回傳：`()` | 開啟指定語言／主題的離線 Help 視窗。 |


## 事件與資料傳輸

Workflow 的 Native Simulation／Live 命令使用 `Channel<WorkflowRunEventDto>`。Rust 序列化 Tagged Union，`type` 為 `progress-batch` 或 `csv-stream`（Kebab-case Variant），各 Variant 內欄位使用 Snake_case。Frontend 須將進度、查詢與最終回覆關聯至作用中 Run、忽略過期結果，並使用清理後最終快照。

| DTO／事件 | 主要資料 |
| --- | --- |
| ProgressBatch | `run`（RunMetadataDto）、`completed_step_ids`；精簡 Metadata，非完整結果資料列。 |
| CsvStream | `status` StreamCsvStatus；path、rows、error、finished、workflow_succeeded；Writer Status 與最終 RunMetadataDto 不同。 |
| RunMetadataDto | run_id、status、error、completed_successfully、manual_exportable、execution_count/revision、latest_execution、pages、step_summaries、messages、選用 Cleanup Lists。 |
| PageRowsDto | run_id/page/revision/total_rows/offset/rows。 |
| ExecutionRowsDto | run_id/total_executions/offset/executions。 |
| MessageRowsDto | run_id/target/revision/total_messages/offset/messages。 |
| BackgroundOutputDto | datasets/workers/rows/monitor/text_prefix_hex。 |
| ChartSeriesDto | run_id/page/start_row/row_count/series。 |
| HistogramDto／BoxPlotDto | Page／Run ID 與數值分布資料；指定 Output。 |
| DraftValidationError | 有型別的 Draft 驗證回饋，非通用成功文字。 |

來源：`src-tauri/src/main.rs`、`stored_run.rs`、`orchestrator-tool-core/src/stream_csv.rs`、`template_commands.rs`，Frontend `src/workflow.ts`、`src/runLifecycle.ts`、`src/App.tsx`。查詢限制及選取決定實際資料；避免複製 Wire Type 成新契約。

## 設定與保存

本機設定使用應用程式的 `orchestrator.toml`；可攜式 Template 含 Instance 與 Workflow，不含本機 Resource Mapping、Runtime State 或授權。語言與主題為前述獨立本機偏好。Example 資源由 Native Session／封裝操作管理，非公開路徑。StoredRun 是記憶體目前 Run，非可重用儲存 History。明確匯出產生其他檔案，不公開私密資源身分、原始結果及本機路徑。

## 驗證

見前述開發指令及 Repository 規範，優先聚焦檢查。Frontend 模擬 Native I/O；Tauri 驗證 IPC／DTO 及 App 邊界；Core 負責 Workflow 測試。實際 Windows Native GUI、實際 Tool Simulation、硬體及正式發布驗收不能由 TypeScript／Cargo 檢查證明。

## 疑難排解

| 現象 | 檢查 |
| --- | --- |
| 缺少 WebView2 | 安裝官方 Runtime 並重啟；程式不打包／安裝。 |
| npm／Tauri Dev 或 Build 失敗 | 確認 apps/desktop 工作目錄、鎖定相依與 Tauri 原生需求。 |
| Vite 正常但 Native 呼叫失敗 | 執行 Tauri Dev；Vite 單獨無 Native Command。 |
| EXE 缺失／Manifest 不相容 | 配置正確安裝的 Tool 路徑，檢查 Tool Status 與 Capability／Manifest 證據。 |
| Live Resource 不完整 | 檢查 Instance Resource、Backend、Identity 與 Preflight；Run 前重新確認。 |
| 無效 Template／Simulation Model | 修正驗證診斷；選擇支援型號及 Setup，不僅依 Tool Registry 推論支援。 |
| Worker 啟動／Run 失敗 | 檢查錯誤、Runtime 清理證據與外部工具狀態，不盲目重試。 |
| Stop 接受但仍執行 | 等待有界 Action／清理與 Terminal Run Status，非強制取消。 |
| 缺少或部分結果 | 檢查目前 Run ID、Page／Revision、已提交資料；失敗作用域的暫存資料可能捨棄。 |
| 匯出停用 | 等待 Terminal Run；選擇有資料的有效 Page／Dataset，檢查檔案錯誤。 |
| Example 載入／Dependency 失敗 | 驗證封裝／資源來源參照，確認執行資源目的地及 Session 有效。 |
| 離線 Help 過時 | 僅按需求更新正式 Guide／Help 來源，使用 Help 維護指引，不手改產物。 |

## 文件導覽

- [Desktop 使用指南](USER_GUIDE.zh-TW.md)
- [Core README](../core/README.zh-TW.md)
- [CLI README](../cli/README.zh-TW.md)
- [Template Format（英文）](../contracts/template-schema.md)
- [Example Package（英文）](../contracts/example-package.md)
- [Example Document（英文）](../contracts/example-document.md)
- [Example Components（英文）](../contracts/example-components.md)
- [Example Resources（英文）](../contracts/example-resources.md)
- [Common Worker v3（英文）](../contracts/common-worker-v3-integration.md)
- [Help 維護（英文）](../help/README.md)
- [專案 README](../../README.zh-TW.md)
- [Testing Guidelines（英文）](../testing-guidelines.md)
