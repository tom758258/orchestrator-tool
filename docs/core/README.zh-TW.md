[English](README.md) | [專案 README](../../README.zh-TW.md) | [CLI](../cli/README.zh-TW.md) | [Desktop](../desktop/README.zh-TW.md)

# Orchestrator Tool Core

## 用途與責任

根工作區的 `orchestrator-tool-core` 套件在 `crates/orchestrator-tool-core/src/lib.rs` 提供 Rust 程式庫 `orchestrator_tool`。診斷 CLI、Desktop 後端與建置腳本均直接依賴 Core。Core 負責可攜式 Template 驗證、Workflow 執行、Run 協調、工具 Adapter 與結果處理；Clap、Tauri、React、TypeScript 與儀器驅動程式不屬於 Core。

## 模組結構

位於 `crates/orchestrator-tool-core/src/`：

| 範圍 | 主要模組 | 職責 |
| --- | --- | --- |
| 定義與執行 | `template.rs`、`workflow.rs`、`executor.rs` | Template 結構、驗證、運算式及依序執行 |
| Run 生命週期 | `run_preparation.rs`、`run.rs`、`run_failure.rs` | 確認執行需求、啟動 Worker 並協調完成與失敗 |
| 工具身分及設定 | `tool.rs`、`tool_instance.rs`、`config.rs`、`discovery.rs`、`inspection.rs` | 登錄類型、邏輯實例、本機設定與執行檔狀態 |
| 相容性 | `manifest.rs`、`manifest_probe.rs` | Manifest 解碼、探測及協定相容性 |
| Worker 與 Process | `worker.rs`、`worker_http.rs`、`common_job.rs`、`common_v3.rs`、`process.rs` | 共用協定、Job 追蹤、HTTP／JSONL 傳輸及有界程序生命週期 |
| 工具整合 | `adapters/`、`meters_setup.rs`、`powers_setup.rs`、`scopes_setup.rs`、`serial_setup.rs`、`wavegen_setup.rs`、`electronicload_setup.rs` | Orchestrator 端設定、驗證、指令及結果轉換 |
| 執行環境 | `live_preflight.rs`、`live_resources.rs`、`simulation_model.rs` | Live 準備、資源限制及 Simulation 型號選擇 |
| Background | `background.rs`、`interaction.rs`、`background_export.rs` | Streaming、Capture、Interaction 與匯出 |
| 資料與結果 | `data_context.rs`、`data_processing.rs`、`workflow_csv.rs`、`workflow_export.rs`、`output_time.rs` | 變數、String／Byte／Array 處理、已提交的輸出與序列化 |
| Example 與診斷 | `example/`、`status.rs`、`error_queue.rs` | Example 封裝／文件處理、診斷狀態與 Error Queue 資料 |

上述分組並非新增 Package。詳細內容請參閱 [Architecture Overview（英文）](../architecture/overview.md) 與 [Template Format（英文）](../contracts/template-schema.md)。

## Template 與 Workflow

Template 描述 Tool Instance（身分、設定及適用的 Simulation 型號）與依序執行的 Workflow Step。同一 Tool Type 的多個 Instance 共用已設定的 EXE，但可有獨立設定與執行工作階段。執行前驗證結構、參照、Binding 與控制流程規則。運算式、If、For、While、資料處理 Step 與 Output Page 使用有作用域的變數及結果；Executor 依序執行控制流程。

Template 可攜式：EXE 路徑、Live Resource、Live Backend 選擇、執行模式、授權與 Runtime Results 不屬於 Template。可選擇儲存圖表定義，但不儲存實際資料。詳見 [Template Format（英文）](../contracts/template-schema.md) 及 [Schemas](../contracts/schemas/)。

## Run 生命週期

1. 驗證 Template，依選定模式準備實際參照的 EXE、設定及資源需求。在啟動所需 Worker 之前檢查 Manifest 與相容性。
2. 執行前啟動 Foreground Worker 並驗證 Ready 資訊；Background Worker 則由明確的 Worker ON Step 啟動。進行適用設定、身分與安全檢查，再依序執行 Step，發出進度與已提交資料列事件。
3. 完成、Stop 或失敗時，進行適用的 Background、設備安全請求及 Worker 關閉；後續 Worker 啟動失敗時也清理已啟動的 Worker。
4. 適用清理完成後判定 Run 結果。保留結果的 Core API 可能回傳含失敗 StepExecution 的 `Ok(WorkflowRunResult)`；僅有 `Ok` 不表示 Workflow 成功。須檢查 `step_executions()` 與各項 `StepOutcome`。生命週期或執行錯誤也可能直接回傳 `Err`。Desktop 使用 Core 串流路徑，其 Summary 區分成功、失敗及停止，並在 Run 失敗或停止時仍於目前 StoredRun 保留已提交資料。

## 外部工具與 Worker

各外部工具都是獨立安裝的執行檔，其原生型號、協定、I/O、VISA／SCPI 與儀器專屬安全政策由各自專案負責。Core 僅解析已設定的路徑、探測 `manifest --json`、檢查 Manifest Schema 2 及 Common Worker v3 相容性，再使用對應 Adapter。所需 Runtime 功能須從已驗證的 Ready／Status 證據確認，不由套件版本推論。

共用 HTTP／JSONL 傳輸與 Client Job 關聯獨立於領域指令／結果檢查。非同步 Job 被接受不等於完成：必須關聯所提交 Job 的終止證據並驗證結果。Meters 使用 run-bound 協定，不使用 Common async Job。Stop 已接受不代表完成關閉；須依工具確認所需 Summary、EOF、實際程序退出及品質檢查。參閱 [Common Worker v3 整合（英文）](../contracts/common-worker-v3-integration.md) 與 [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)。

## Simulation 與 Live

Simulation 使用外部工具本身的模擬器及支援的 Instance 型號／Profile，不需要 Live Resource、不接觸實體硬體，也不改寫本機資源綁定。Live 使用明確設定的資源、Preflight 檢查及操作者確認，以及適用的輸出授權與目標身分防護。Capability 資料或 Worker Ready 本身並非 Live 身分或安全證據。

## 前景與背景執行

| 工具 | Foreground | Background |
| --- | --- | --- |
| Meters | Single 量測 | 支援的 Trigger 模式、Capture 及適用 Interaction |
| Powers | 輸出／控制、量測與適用 Protection Setup | 不支援 |
| Scopes | 支援的控制、量測及擷取 Action，包含讀回 | 支援的量測 Streaming 與 Capture |
| Serial | 一般 Send、Send File、Receive 及 Query | RX Streaming、Capture 與支援的 Send／Send File Interaction |
| Wavegen | 訊號產生、設定、讀回與輸出 Action | 不支援 |
| Electronic Load | 負載設定、Input State／控制、量測與讀回 | 不支援 |

Background 綁定不能與 Foreground Action 共用 Instance。Worker 與 Capture 生命週期獨立：Capture OFF 不停止來源。Run 範圍內的 Background 管理器擁有 Dispatcher 與有界事件佇列；選用的 Data Buffer／Interaction 行為依來源及模式而異。不能從 Registry 成員推論所有 Action、串流格式或 Live 型號支援均相同。參閱 [Template Format（英文）](../contracts/template-schema.md)、[Scopes（英文）](../contracts/scopes-integration.md)、[Wavegen（英文）](../contracts/wavegen-integration.md) 及 [Electronic Load（英文）](../contracts/electronicload-integration.md)。

## 資料與結果

DataContext 解析有作用域的輸入與輸出。資料列僅在其所屬作用域提交成功後才能顯示或匯出；失敗或停止作用域內暫存的資料列會捨棄。Background Store 獨立擁有 Capture 與資料品質狀態。CSV 串流與手動 CSV／XLSX 匯出使用已提交資料，而非重新執行 Step；Background 匯出使用已記錄的 Dataset。已結束的失敗／未完成 Run 可能仍有可匯出的已提交部分資料。Desktop Last Run 是記憶體內的當前快照，而非永久 Run History；執行中不可手動匯出。

## 錯誤處理與安全清理

Graceful Stop 依循 Workflow 停止邊界，不是任意暫停或強制取消。致命 Run／資料錯誤阻止後續普通 Step，並觸發適用清理；進行中的 Action 遵守既有有界契約。主操作失敗後仍嘗試清理：所有已啟動的 Powers Instance 在 Worker 關閉前均收到有界 Safe-Off；Wavegen、Electronic Load 依各自輸出／輸入責任與清理規則處理。即使主操作成功，清理失敗仍可能使 Run 失敗，並保留原始錯誤及已提交資料。Worker 退出本身不表示資料完整或硬體安全。未解決的失敗應先確認設備安全再重新啟動。

## 開發與驗證

從 Repository 根目錄執行：

```powershell
cargo build --locked -p orchestrator-tool-core
cargo test --locked -p orchestrator-tool-core
cargo test --locked -p orchestrator-tool-core <TEST_FILTER>
```

將 `<TEST_FILTER>` 替換成相關測試名稱。Unit Test 與 Core 原始碼同處，Integration Test 位於 `crates/orchestrator-tool-core/tests/`，共用輸入位於 `tests/fixtures/`。需 CLI 執行檔的 Integration Test（包含自訂 Worker Harness）屬於 CLI 套件。預設測試無須硬體；Fake Worker、實際 Tool Simulation 與 Live 硬體為不同驗證證據。優先執行聚焦檢查，再依 [AGENTS.md（英文）](../../AGENTS.md) 和 [Testing Guidelines（英文）](../testing-guidelines.md) 執行適用基準。

## 工程參考文件

- [Architecture Overview（英文）](../architecture/overview.md) 與 [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)
- [Template Format（英文）](../contracts/template-schema.md)、[Common Worker v3（英文）](../contracts/common-worker-v3-integration.md) 與 [Contracts（英文）](../contracts/)
- [CLI README](../cli/README.zh-TW.md)、[Desktop README](../desktop/README.zh-TW.md) 及 [Contributing（英文）](../CONTRIBUTING.md)
