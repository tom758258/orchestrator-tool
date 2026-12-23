# Orchestrator Tool Desktop

Desktop 是以 Windows 為優先的 Tauri 2／React／TypeScript／Vite 應用程式，負責 Tool Instance 設定、Template 與 Workflow 編輯、Simulation／Live 執行、進度、結果、Example 與匯出；透過 Tauri 2 Native Command 直接使用共用 Core，而非另外執行診斷 CLI。本文件提供開發設定、元件責任及技術限制；一般操作請參考 [Desktop 使用指南](USER_GUIDE.zh-TW.md)。

## 開發環境

- **開發需求：** 需安裝 Rust 1.94 以上（Desktop 鎖定相依的需求，目前為 Tauri 2.13）、Node.js、npm 及 Tauri 2 的平台需求；CI 使用 Node.js 24，Rust crates 使用 edition 2024。確切相依版本以 Lockfile 為準；CI 版本不代表最低支援承諾。Windows 使用**系統提供**的 Microsoft Edge WebView2 Runtime。
- **啟動檢查（Windows）：** Orchestrator Tool 在建立 Tauri 視窗前檢查是否可用。
- **缺少 Runtime（Windows）：** 若不存在，原生 Windows 對話框提供 Yes 開啟 [Microsoft 官方 WebView2 網頁](https://developer.microsoft.com/microsoft-edge/webview2/)，或 No 關閉 Orchestrator Tool；兩種選擇都不會建立應用視窗。
- **安裝方式（Windows）：** 程式不會自行下載、安裝或打包 WebView2；請安裝後重新啟動。
- **其他啟動錯誤（Windows）：** 若檢查通過但視窗初始化失敗，原生對話框會呈現實際 Tauri 錯誤。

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

## Frontend、多語系與 Contracts

- `apps/desktop/src/` 管理 React UI、Workflow／Tool Setup／Runtime／Output／Example 呈現及 `en`／`zh-TW` 翻譯。
- `apps/desktop/src-tauri/` 是**獨立** Rust Cargo Workspace，直接使用 `orchestrator-tool-core`，不透過診斷 CLI 執行 Workflow。
- 語言使用 `orchestrator-tool.locale`、系統／淺色／深色外觀使用 `orchestrator-tool.theme`，兩者分開保存。英文與繁中 UI 文字位於 `src/i18n/en/`、`src/i18n/zh-TW/`，變更可見 UI 時同步維護兩種語言。
- Desktop Help 使用雙語 [使用者指南](USER_GUIDE.zh-TW.md)、[英文使用者指南](USER_GUIDE.md) 及其 Guide／Step 章節；CLI Help 使用自己的 [使用者指南](../cli/USER_GUIDE.zh-TW.md) 及 [英文版](../cli/USER_GUIDE.md)。[Help 維護 README（英文）](../help/README.md) 說明來源、Python 依賴及產生／檢查指令。Help 來源修改時，從 Repository 根目錄執行 `python scripts/generate_help.py --write` 更新已追蹤產物；不得手動修改已產生的 HTML／CSS。一般建置使用既有 Help，不需要 Python。

以下為相對於 `apps/desktop/` 的路徑：

| 範圍 | 入口 |
| --- | --- |
| 應用程式 | `src/main.tsx`、`src/App.tsx` |
| Template 與 Workflow | `src/templateDraft.ts`、`src/workflow.ts`、`src/WorkflowCanvas.tsx`、`src/StepPropertiesEditor.tsx` |
| Tool Setup | `src/ToolSetupEditor.tsx`、`src/toolSetup/`、`src/LiveDeviceSetup.tsx` |
| Runtime | `src/runLifecycle.ts`、`src/useLivePreflight.ts`、`src/WorkflowRunSummary.tsx` |
| Output | `src/OutputCharts.tsx`、`src/BackgroundOutput.tsx`、`src/VirtualizedOutputTable.tsx` |
| Example | `src/example/` |
| 多語系與外觀 | `src/i18n/`、`src/theme.ts`、`src/styles.css` |
| 原生應用程式 | `src-tauri/src/main.rs`、`src-tauri/src/tool_commands.rs`、`src-tauri/src/template_commands.rs`、`src-tauri/src/stored_run.rs`、`src-tauri/src/examples.rs` |
| 測試與設定 | `tests/`、`package.json`、`vite.config.ts`、`src-tauri/tauri.conf.json` |

- 正式格式詳見 [contracts](../contracts/)、[Template Format](../contracts/template-schema.md)、[Example Package](../contracts/example-package.md)；架構詳 [Repository 架構（英文）](../architecture/overview.md) 及 [External Tool Boundary](../architecture/external-tool-boundary.md)。其他元件參閱 [Core README](../core/README.zh-TW.md)、[CLI README](../cli/README.zh-TW.md) 與 [貢獻指南（英文）](../CONTRIBUTING.md)。

## 所有權與共用 Runtime

- **Frontend：** 前端負責 Draft 編輯、控制項、UI State、語言／主題、進度及結果畫面。React Flow 呈現 Workflow，Apache ECharts 呈現圖表，Example 編輯器使用既有文件／圖形元件。原生操作透過 Tauri 邊界；UI 驗證及顯示不得成為第二套 Core Engine。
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
