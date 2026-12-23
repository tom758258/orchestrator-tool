[English](README.md) | [專案 README](../../README.zh-TW.md) | [Core](../core/README.zh-TW.md) | [Desktop 使用者指南](USER_GUIDE.zh-TW.md)

# Orchestrator Tool Desktop

## 用途與架構

Desktop 是 Tool Instance 設定、Template 與 Workflow 編輯、Simulation／Live 執行、進度、結果、Example 與匯出的主要應用程式。React／TypeScript／Vite 提供介面；Tauri 2 提供 Native Command 與應用狀態；共用 Core 負責驗證、協調執行與 Worker 生命週期。Desktop 在建置與執行時均直接依賴 Core，而非另外執行診斷 CLI。參閱 [Architecture Overview（英文）](../architecture/overview.md)。

## 開發環境

- Windows 優先；安裝 stable Rust 1.94 以上（目前鎖定 Desktop 依賴的需求，Rust Crate 使用 edition 2024）、Node.js／npm（CI 使用 Node.js 24）與目標平台的 Tauri 2 必要環境。確切解析版本以 Lockfile 為準；CI 使用版本不代表最低支援承諾。
- Windows Desktop 在建立 Tauri 視窗前檢查系統 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)。若無可用 Runtime，原生 Yes／No 對話框可開啟官方下載頁或結束應用程式，兩者皆不啟動 WebView。請安裝後重新啟動；不內附或自動安裝 Runtime。若後續 Tauri 啟動失敗，可能顯示附詳細資訊的原生錯誤。
- 根 Cargo 工作區包含 Core 與 CLI。位於工作區外的 Desktop Crate 有自己的 Manifest `apps/desktop/src-tauri/Cargo.toml` 及 Cargo.lock。前端依賴使用 `apps/desktop/package-lock.json`。

## 專案結構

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

## 安裝與開發

從 `apps/desktop` 以 PowerShell 執行：

```powershell
npm.cmd ci
npm.cmd run tauri -- dev
```

首次設定或 Lockfile 變更後安裝鎖定的前端依賴。Tauri 自動啟動 Vite 並提供原生後端。僅進行前端編輯時，可在同一目錄使用 `npm.cmd run dev`；瀏覽器沒有原生 Tauri Command、本機 Worker 執行或完整的 Workflow 操作能力。

## 前端架構

前端負責 Draft 編輯、控制項、UI State、語言／主題、進度及結果畫面。React Flow 呈現 Workflow，Apache ECharts 呈現圖表，Example 編輯器使用既有文件／圖形元件。原生操作透過 Tauri 邊界；UI 驗證及顯示不得成為第二套 Core Engine。

## Tauri 後端與 Core

`src-tauri/src/` 的 Native Command 負責本機檔案與設定、對話框、Example Library、Run 工作階段、IPC 轉換與保留結果的查詢。共用 Template 語意、排程、外部程序與 Worker 生命週期委派給 `orchestrator-tool-core`。外部執行檔仍為獨立安裝的 Tool 發行套件。診斷 CLI 不是 Desktop 執行依賴。

## Workflow 與執行狀態

Desktop 載入／編輯／儲存可攜式 Draft Template。驗證委派 Core；執行結合 Draft、本機設定及已選模式，Live 有明確 Preflight 與確認。Core 發出進度與已提交資料列；Tauri 批次傳送精簡 Metadata 並提供有界資料查詢。Rust 的目前 StoredRun 擁有 Template 快照、已提交 Foreground 資料列、執行紀錄與 Background Store。前端依該 Run 呈現結果、圖表與匯出控制項；後續 Draft 修改不重新解讀快照。Run 期間防護衝突操作與手動匯出。Stop 依循 Core 的 Graceful Stop 與清理契約，而非強制取消；結束後的失敗／未完成 Run 可保留已提交部分結果。

## 設定與資料保存

| 資料 | 責任歸屬 |
| --- | --- |
| 可攜式 Template | 邏輯 Tool Instance、設定、支援的 Simulation 型號、依序執行的 Workflow 及選用的圖表定義 |
| 本機設定 | OS／Tauri 設定目錄內的 `orchestrator.toml`：每個 Tool Type 的 EXE 路徑、每個 Instance 的 Live Resource／Backend 與適用身分資訊 |
| 工作階段 | 模式、暫時 UI／圖表狀態及 Run 範圍內的授權 |
| Runtime Results | Rust 記憶體中的一個 Last Run；非永久 History，不混存於 Template |
| 匯出檔案 | 明確匯出的 CSV／XLSX 與其他支援的輸出檔案，獨立於 Template |

只有選擇將圖表定義與 Template 一起儲存時才保存定義；Runtime Sample、結果、載入狀態、匯出目的地皆不保存於其中。請勿將私密本機資源位址／身分與原始結果資料放入公開 Fixture。

## 多語系與離線說明

英文與繁中 UI 文字位於 `src/i18n/en/`、`src/i18n/zh-TW/`，共用 Provider／Locale 處理位於 `src/i18n/`。語言及 System／Light／Dark 偏好獨立（`orchestrator-tool.locale`、`orchestrator-tool.theme`）。變更可見 UI 時應同步維護兩種語言。

Desktop Help 使用雙語 [使用者指南](USER_GUIDE.zh-TW.md)、[英文使用者指南](USER_GUIDE.md) 及其 Guide／Step 章節；CLI Help 使用自己的 [使用者指南](../cli/USER_GUIDE.zh-TW.md) 及 [英文版](../cli/USER_GUIDE.md)。[Help 維護 README（英文）](../help/README.md) 說明來源、Python 依賴及產生／檢查指令。Help 來源修改時，從 Repository 根目錄執行 `python scripts/generate_help.py --write` 更新已追蹤產物；不得手動修改已產生的 HTML／CSS。一般建置使用既有 Help，不需要 Python。

## 建置

從 `apps/desktop` 執行（先完成 `npm.cmd ci`）：

```powershell
npm.cmd run build
npm.cmd run tauri -- build --no-bundle -- --locked
```

第一個指令建置 `apps/desktop/dist/` 前端資源，不產生 EXE。第二個建置單獨的 Windows Desktop EXE（位於 `apps/desktop/src-tauri/target/release/`），不是完整發行套件。若需 CLI、Desktop 及授權文件，從 Repository 根目錄以 Windows PowerShell 執行共用建置腳本：

```powershell
.\scripts\build-all.ps1
```

完整產物配置及正式 Windows 發布驗收請看 [專案 README](../../README.zh-TW.md)，與一般建置不同。

## 測試與驗證

從 `apps/desktop` 執行：

```powershell
npm.cmd test
npm.cmd run typecheck
npm.cmd run build
```

前端測試使用 Node Test 與 Vitest；Component Test 涵蓋 UI 行為並在 Tauri 邊界模擬 Native I/O。先安裝並建置前端資源，再從 Repository 根目錄執行 Tauri 檢查：

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Tauri 測試涵蓋應用／IPC 及原生邊界；Core 測試負責共用 Workflow 與 Adapter 邏輯。依 [AGENTS.md（英文）](../../AGENTS.md) 與 [Testing Guidelines（英文）](../testing-guidelines.md) 先執行聚焦檢查，再進行適用基準。Build、前端模擬測試、Windows 原生 GUI、實際 Tool Simulation 與實體硬體各為不同驗證證據，不可由其他類別推論 Live 行為。

## 工程參考文件

- [Core README](../core/README.zh-TW.md)、[CLI README](../cli/README.zh-TW.md)、[Architecture Overview（英文）](../architecture/overview.md)、[External Tool Boundary（英文）](../architecture/external-tool-boundary.md)
- [Template Format（英文）](../contracts/template-schema.md)、[Contracts（英文）](../contracts/)、[Example Package（英文）](../contracts/example-package.md)
- [Desktop 使用者指南](USER_GUIDE.zh-TW.md)、[Contributing（英文）](../CONTRIBUTING.md)、[Offline Help（英文）](../help/README.md)
