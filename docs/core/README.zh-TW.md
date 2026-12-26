# Orchestrator Tool Core

根工作區的 `orchestrator-tool-core` 套件在 `crates/orchestrator-tool-core/src/lib.rs` 提供 Rust 程式庫 `orchestrator_tool`。診斷 CLI、Desktop 後端與建置腳本均直接依賴 Core。Core 負責可攜式 Template 驗證、Workflow 執行、Run 協調、工具 Adapter 與結果處理；Clap、Tauri、React、TypeScript 與儀器驅動程式不屬於 Core。

## 用途與責任

Core 負責共用調度規則與資料，不負責 UI 或特定儀器協定。

## 套件內容

目前 Core 位於 `crates/orchestrator-tool-core/src/`：

| 模組 | 責任 |
| --- | --- |
| `template.rs`、`workflow.rs`、`executor.rs` | **定義與執行：** Template 結構、驗證、運算式及依序執行 |
| `live_run.rs`, `stream_csv.rs`, `run_preparation.rs`、`run.rs`、`run_failure.rs` | **Run 生命週期：** 確認執行需求、啟動 Worker 並協調完成與失敗 |
| `tool.rs`、`tool_instance.rs`、`config.rs`、`discovery.rs`、`inspection.rs` | **工具身分及設定：** 登錄類型、邏輯實例、本機設定與執行檔狀態 |
| `manifest.rs`、`manifest_probe.rs` | **相容性：** Manifest 解碼、探測及協定相容性 |
| `worker.rs`、`worker_http.rs`、`common_job.rs`、`common_v3.rs`、`process.rs` | **Worker 與 Process：** 共用協定、Job 追蹤、HTTP／JSONL 傳輸及有界程序生命週期 |
| `adapters/`、`meters_setup.rs`、`powers_setup.rs`、`scopes_setup.rs`、`serial_setup.rs`、`wavegen_setup.rs`、`electronicload_setup.rs` | **工具整合：** Orchestrator 端設定、驗證、指令及結果轉換 |
| `live_preflight.rs`、`live_resources.rs`、`simulation_model.rs` | **執行環境：** Live 準備、資源限制及 Simulation 型號選擇 |
| `background.rs`、`interaction.rs`、`background_export.rs` | **Background：** Streaming、Capture、Interaction 與匯出 |
| `data_context.rs`、`data_processing.rs`、`workflow_csv.rs`、`workflow_export.rs`、`output_time.rs` | **資料與結果：** 變數、String／Byte／Array 處理、已提交的輸出與序列化 |
| `example/`、`status.rs`、`error_queue.rs` | **Example 與診斷：** Example 封裝／文件處理、診斷狀態與 Error Queue 資料 |

上述模組分組並非新增 Package。詳細內容請參閱 [Architecture Overview（英文）](../architecture/overview.md) 與 [Template Format（英文）](../contracts/template-schema.md)。

Desktop 與 CLI 是使用同一 Core 的平行 Adapter；Core 不負責 CLI 參數、React 畫面或 Tauri 視窗。詳見 [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)。

## 公開 API 與主要入口

主要公開 Rust 入口（摘要，非完整 signature）；實際型別與所有權請參閱原始碼，並非對外 Wire API。

| API | 用途、輸入及結果 |
| --- | --- |
| `template::Template` | 解析／驗證 JSON 或以型別定義建立；檔案儲存／載入及查詢參照 Instance、Workflow。回傳 Template 或 TemplateError。 |
| `run_preparation::prepare_worker_launch_specs` | Template、模式、程式目錄與 Config → 依 Instance 對應啟動規格；解析被參照的 EXE／設定／資源，拒絕不支援的需求。 |
| `run_preparation::validate_confirmed_live_resources` | 準備 Live Run 前，檢查當前設定與已確認 Live 資源／Backend。 |
| `run::run_workflow` | Template、ExecutionMode、Instance 啟動規格及啟動／Action／關閉時限 → 保留式 WorkflowRunResult 或 WorkflowRunError。負責 Worker 生命週期。 |
| `run::run_workflow_with_events` | 保留式入口加上 WorkflowRunEvent callback；適用仍需要完整結果的觀察者。 |
| `run::run_workflow_with_loop_stop` | 在事件及保留式 Run 上加入依 StepId 的 Loop Stop predicate；非全域程序取消。 |
| `run::run_simulated_workflow` | 以 ExecutionMode::Simulate 執行保留式 Run；呼叫端提供啟動規格，而非硬體。 |
| `live_run::live_targets`、`live_run::prepare_confirmed_live`、`live_run::authorize_live` | 共用目標與警告、重新核對、前置檢查及本次授權。 |
| `run::run_prepared` | CLI 與 Desktop 共用執行逾時、進度事件、停止、前景串流及最終判定。 |
| `run::run_workflow_streaming_controlled` | 加入 Scopes 輸出資料夾、RunOptions、事件 callback 與 Loop Stop predicate；呼叫端保留已提交資料，取得輕量 WorkflowRunSummary 或錯誤。 |
| `run::RunOptions` | Run 範圍 Background Store、RunFailure、選用 Background CSV 與 WorkflowStop；每次 Run 建立獨立狀態。 |
| `run::WorkflowStop` | 共用合作式停止訊號，request() 與 is_requested()；每次 Run 重新建立。 |
| `executor::execute_workflow` | 對 Template、傳入 Worker Sessions、模式及 Action 時限執行依序 Step；不同於 run_workflow，不負責 Worker 啟動／關閉協調。 |
| `run::WorkflowRunError` | 生命週期／Worker 啟動、關閉／退出、Workflow 執行、Setup、安全、Background 或複合錯誤。 |
| `workflow::{WorkflowRunResult, WorkflowRunSummary, WorkflowRunEvent}` | 保留 Step／資料列結果、輕量完成狀態及進度／已提交資料列／訊息／清理事件。 |

## 工具登錄與 Adapter

Registry 以穩定 Tool ID 識別六種已知工具。ToolInstanceId 則識別 Template 中一個邏輯 Instance。EXE 依 Tool ID 設定；Setup、角色、選用 Simulation Model 及 Live Resource 依個別 Instance 綁定。Registry 成員表示身分，並非允許任意命令。Adapter 驗證支援 Action、型號／Capability 與執行環境，不提供儀器命令的通用直通介面。

| Tool ID | Adapter／Setup | 責任 |
| --- | --- | --- |
| `meters` | `adapters/meters.rs`、`meters_setup.rs` | DMM 設定、Single 量測、支援的 Background Trigger 與 Sample 驗證 |
| `powers` | `adapters/powers.rs`、`powers_setup.rs` | 電源控制／量測、Protection 及 Safe-Off |
| `scopes` | `adapters/scopes.rs`、`scopes_setup.rs` | 示波器控制、擷取／讀回、數值 Streaming |
| `serial` | `adapters/serial.rs`、`serial_setup.rs` | 一般 Serial 操作及 RX Streaming／TX Interaction |
| `wavegen` | `adapters/wavegen.rs`、`wavegen_setup.rs` | 訊號設定、輸出與讀回，包含型號／Capability 檢查 |
| `electronicload` | `adapters/electronicload.rs`、`electronicload_setup.rs` | 負載設定、Input、量測／讀回與清理 |

## 設定與探索

- `Config` 將 EXE 路徑、Instance Live Resource、Backend 及身分資訊與可攜式 Template 分離。讀入設定檔中的相對 EXE 路徑，依該設定檔目錄解析。
- Discovery／Inspection 區分 `not-configured`、`available`、`missing`、`not-file`；沒有自動探索替代路徑，存在不代表能啟動。
- Manifest 探測為另外的 EXE 操作；無效 JSON、錯誤 Tool Identity 或不支援的 Schema 不表示資源探索成功。Common 契約只支援 v3，不從產品版本推論相容性。
- Runtime Feature Adoption 取決於 Ready 與一致 Status，而非靜態 Manifest；Adapter Capability 及精確型號／資源資訊限制有效 Action。

## Worker 生命週期

- **外部工具：** 各外部工具都是獨立安裝的執行檔，其原生型號、協定、I/O、VISA／SCPI 與儀器專屬安全政策由各自專案負責。Core 僅解析已設定的路徑、探測 `manifest --json`、檢查 Manifest Schema 2 及 Common Worker HTTP／JSONL Schema 3 相容性，再使用對應 Adapter。所需 Runtime 功能須從已驗證的 Ready／Status 證據確認，不由套件版本推論。
- **Job 完成與關閉：** 共用 HTTP／JSONL 傳輸與 Client Job 關聯獨立於領域指令／結果檢查。非同步 Job 被接受不等於完成：必須關聯所提交 Job 的終止證據並驗證結果。Meters 使用 run-bound 協定，不使用 Common async Job。Stop 已接受不代表完成關閉；須依工具確認所需 Summary、EOF、實際程序退出及品質檢查。參閱 [Common Worker v3 整合（英文）](../contracts/common-worker-v3-integration.md) 與 [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)。

## Workflow 執行

Run 生命週期：

1. 驗證 Template，依選定模式準備實際參照的 EXE、設定及資源需求。在啟動所需 Worker 之前檢查 Manifest 與相容性。
2. 執行前啟動 Foreground Worker 並驗證 Ready 資訊；Background Worker 則由明確的 Worker ON Step 啟動。進行適用設定、身分與安全檢查，再依序執行 Step，發出進度與已提交資料列事件。
3. 完成、Stop 或失敗時，進行適用的 Background、設備安全請求及 Worker 關閉；後續 Worker 啟動失敗時也清理已啟動的 Worker。
4. 適用清理完成後判定 Run 結果。保留結果的 Core API 可能回傳含失敗 StepExecution 的 `Ok(WorkflowRunResult)`；僅有 `Ok` 不表示 Workflow 成功。須檢查 `step_executions()` 與各項 `StepOutcome`。生命週期或執行錯誤也可能直接回傳 `Err`。Desktop 使用 Core 串流路徑，其 Summary 區分成功、失敗及停止，並在 Run 失敗或停止時仍於目前 StoredRun 保留已提交資料。

## Foreground 與 Background

Foreground／Background 支援範圍：

| 工具 | Foreground | Background |
| --- | --- | --- |
| Meters | Single 量測 | 支援的 Trigger 模式、Capture 及適用 Interaction |
| Powers | 輸出／控制、量測與適用 Protection Setup | 不支援 |
| Scopes | 支援的控制、量測及擷取 Action，包含讀回 | 支援的量測 Streaming 與 Capture |
| Serial | 一般 Send、Send File、Receive 及 Query | RX Streaming、Capture 與支援的 Send／Send File Interaction |
| Wavegen | 訊號產生、設定、讀回與輸出 Action | 不支援 |
| Electronic Load | 負載設定、Input State／控制、量測與讀回 | 不支援 |

Background 綁定不能與 Foreground Action 共用 Instance。Worker 與 Capture 生命週期獨立：Capture OFF 不停止來源。Run 範圍內的 Background 管理器擁有 Dispatcher 與有界事件佇列；選用的 Data Buffer／Interaction 行為依來源及模式而異。不能從 Registry 成員推論所有 Action、串流格式或 Live 型號支援均相同。參閱 [Template Format（英文）](../contracts/template-schema.md)、[Scopes（英文）](../contracts/scopes-integration.md)、[Wavegen（英文）](../contracts/wavegen-integration.md) 及 [Electronic Load（英文）](../contracts/electronicload-integration.md)。

### Interaction 與 Data Buffer

| 操作 | 邊界 |
| --- | --- |
| Get Latest | 最新完整 Native Event；缺少或無效則失敗，不回退。 |
| Wait Next | 原子訂閱第一個後續事件。Source Ended 拒絕 Next，但保留 Latest 直到 Worker OFF。 |
| BG Command／Get Command Result | Meters Software Simple Command Trigger 關聯 ACK 與匹配 Sample；Serial Send／Send File 需原生關聯 Job 完成／結果。其他支援的 Meters 模式與 Scopes 支援資料取回，不支援 BG Command。 |
| Data Buffer | 須啟用 Interaction；FIFO／Ring、Fail Run／Continue；每個 Background 最多 1024 事件且 16 MiB，兩者均限制。Peek／Pop 取 Count／All；超大事件拒絕，不截斷。 |

Worker ON／OFF 重置其 Runtime 生命週期；Capture ON／OFF 獨立控制記錄 Dataset。新 Worker 生命週期使先前 Latest 及 Command Reference 失效。Admission 在 Dispatch 前保留 Active Status 容量（1–65,536，預設 4096）；Busy、Result Slot 被占用或容量耗盡在 I/O 前拒絕，不排隊。不明確的 Admission 使 Run 失敗並隔離 Runtime，不重試；遲到證據不能取消失敗。Get Command Result 需 Completed 及 Result Ready，並消耗保留的原生結果。正常結束於共用 Action Timeout 等待有限命令；Stop／失敗時略過一般等待並執行適用清理。精確設定與作用域規則見 [FG/BG 契約（英文）](../contracts/template-schema.md#fgbg-interaction-internal-version-030)。

## 資料處理與結果

- **資料與結果：** DataContext 解析有作用域的輸入與輸出。資料列僅在其所屬作用域提交成功後才能顯示或匯出；失敗或停止作用域內暫存的資料列會捨棄。Background Store 獨立擁有 Capture 與資料品質狀態。CSV 串流與手動 CSV／XLSX 匯出使用已提交資料，而非重新執行 Step；Background 匯出使用已記錄的 Dataset。已結束的失敗／未完成 Run 可能仍有可匯出的已提交部分資料。Desktop Last Run 是記憶體內的當前快照，而非永久 Run History；執行中不可手動匯出。
## 停止、失敗與安全清理

- **錯誤處理與安全清理：** Graceful Stop 依循 Workflow 停止邊界，不是任意暫停或強制取消。致命 Run／資料錯誤阻止後續普通 Step，並觸發適用清理；進行中的 Action 遵守既有有界契約。主操作失敗後仍嘗試清理：所有已啟動的 Powers Instance 在 Worker 關閉前均收到有界 Safe-Off；Wavegen、Electronic Load 依各自輸出／輸入責任與清理規則處理。即使主操作成功，清理失敗仍可能使 Run 失敗，並保留原始錯誤及已提交資料。Worker 退出本身不表示資料完整或硬體安全。未解決的失敗應先確認設備安全再重新啟動。

| Run 情境 | 結果與清理 |
| --- | --- |
| 正常完成 | 完成適用待處理命令／Capture、執行設備專屬清理並關閉已啟動 Worker；清理後回傳結果。 |
| Loop Stop | 合作式停止於選定作用中 Loop 的迭代邊界；保留已提交資料。 |
| Global Stop | 要求合作式 Workflow 停止，不保證立即中斷進行中的 Action。 |
| 啟動失敗 | 清理先前已啟動的 Worker；啟動失敗非正常完成。 |
| Step 失敗／Background 錯誤 | 依情況停止一般執行、保留已提交資料與原始失敗；Sticky RunFailure 記錄第一個致命原因。 |
| Safe-Off／關閉失敗 | 清理失敗可使原已成功的操作轉為失敗 Run；適用時保留主錯誤與清理細節（SafetyCleanup prior_failure、Multiple、Background）。 |
| Job 僅 Accepted | 需 Terminal Evidence 與有效結果；不應將不明結果宣告成功或盲目重試。 |

串流呼叫端檢查 `WorkflowRunSummary::succeeded()`、`stopped()`、`failure()`；保留式 API 應檢查個別 StepOutcome。資料列及訊息事件不保證最終成功。

## Simulation 與 Live

- **Simulation：** 使用外部工具本身的模擬器及支援的 Instance 型號／Profile，不需要 Live Resource、不接觸實體硬體，也不改寫本機資源綁定。
- **Live：** 使用明確設定的資源、Preflight 檢查及操作者確認，以及適用的輸出授權與目標身分防護。Capability 資料或 Worker Ready 本身並非 Live 身分或安全證據。

Simulation Model ID 依 Tool 分組；未選擇使用第一個已登錄預設，明確未知型號則失敗。目前 Catalog 提供 Meters 兩種、Powers 四種、Scopes 七種、Wavegen 三種選項，Electronic Load 一種型號，Serial 無型號選單。這是 Model Catalog，不承諾 Live Capability。

## Template 與 Workflow

- **執行：** Template 描述 Tool Instance（身分、設定及適用的 Simulation 型號）與依序執行的 Workflow Step。同一 Tool Type 的多個 Instance 共用已設定的 EXE，但可有獨立設定與執行工作階段。執行前驗證結構、參照、Binding 與控制流程規則。運算式、If、For、While、資料處理 Step 與 Output Page 使用有作用域的變數及結果；Executor 依序執行控制流程。
- **不保存的設定：** Template 可攜式：EXE 路徑、Live Resource、Live Backend 選擇、執行模式、授權與 Runtime Results 不屬於 Template。可選擇儲存圖表定義，但不儲存實際資料。詳見 [Template Format（英文）](../contracts/template-schema.md) 及 [Schemas](../contracts/schemas/)。

### 運算式與控制流程

| 結構 | 執行邊界 |
| --- | --- |
| Tool Instance／Step ID | 邏輯身分與參照驗證，非路徑或資源位址。 |
| Binding／Expression | 解析 Literal、有作用域的 Variable 與可用的先前 Step Output；型別／範圍接收仍由 Action 與驗證負責。 |
| Variable／Set Variable | 宣告及有作用域的讀寫；Loop 迭代上下文控制可見性。 |
| If／For／While | 依序評估分支／迭代；Loop Stop 有作用域，Global Stop 對 Workflow 採合作式停止。 |
| Output Page／Process | String、Byte、Array 操作產生有作用域輸出；未成功作用域的資料列不提交。 |

執行前驗證拒絕未解析或無效的結構／參照；Runtime 值仍可能在接收或計算時失敗。精確 Operand／Step 變體見 [Template Format（英文）](../contracts/template-schema.md)。

## Example 封裝

Core 負責 Normal／Strict 驗證、Manifest／文件／資源參照、安全資料夾／封裝 Staging、Extract Template 與離線 HTML 匯出。Example Library 及編輯器由 Adapter 負責；驗證與封裝均不執行 Template。Runtime 資源解析須在實際執行生命週期保留依賴（含 Serial Send File），不僅是預覽成功。

- [Example Package（英文）](../contracts/example-package.md)
- [Example Document（英文）](../contracts/example-document.md)
- [Example Components（英文）](../contracts/example-components.md)
- [Example Resources（英文）](../contracts/example-resources.md)

## 開發與驗證

Core 屬於 Root Cargo Workspace；從根目錄執行：

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
```

- **聚焦測試：** 使用 `cargo build --locked -p orchestrator-tool-core`、`cargo test --locked -p orchestrator-tool-core` 或在測試指令後加入測試名稱作為篩選；Unit Test 與 Core 原始碼同處，Integration Test 位於 `crates/orchestrator-tool-core/tests/`，共用輸入位於 `tests/fixtures/`。需 CLI 執行檔的測試（含自訂 Worker Harness）屬於 [CLI 套件](../cli/README.zh-TW.md)。
- **免硬體測試：** 預設自動化測試不需硬體；Fake Worker、實際 Tool Simulation 與 Live 硬體驗證是不同證據。
- **範圍及證據：** 優先執行聚焦檢查，再依 [AGENTS.md](../../AGENTS.md) 和 [Testing Guidelines](../testing-guidelines.md) 執行適用基準。本文件解釋元件責任；正式格式與生命週期以 [contracts](../contracts/) 為準，並參考 [貢獻指南（英文）](../CONTRIBUTING.md)、[Desktop 說明](../desktop/README.zh-TW.md)。

## 相關文件

- [CLI README](../cli/README.zh-TW.md)
- [Desktop README](../desktop/README.zh-TW.md)
- [Template 契約（英文）](../contracts/template-schema.md)
- [Common Worker v3 整合（英文）](../contracts/common-worker-v3-integration.md)
- [Testing Guidelines（英文）](../testing-guidelines.md)
