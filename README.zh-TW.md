[English](README.md)

# Orchestrator Tool

Orchestrator Tool 是一個以 Windows 為優先、使用 Rust 開發的工作流程執行工具，
透過可重複使用的 Template 協調獨立外部工具。專案包含共用 Core、工程與診斷 CLI，
以及 Tauri 2 Desktop 應用程式。Desktop 是編輯與執行 Workflow 的主要介面；
CLI 可在不開啟 Desktop 的情況下驗證與執行已儲存的範本。

Orchestrator 負責協調外部程式，不負責儀器驅動程式或設備專屬的 VISA／SCPI 邏輯。
本專案是執行工具，不是持久化的測試紀錄或 Run History 資料庫。

## 主要功能

- 建立、驗證、開啟及儲存包含 Tool Setup 與依序執行 Workflow 的可重複使用 Template； 支援多個 Tool Instance，包括同一 Tool Type 的不同 Instance。
- 組合 Tool Action、運算式、If、For、While、Output Page，以及 String、Byte、Array Process。
- 以 Simulation 或 Live 模式執行支援的 Meters、Powers、Scopes、Serial、Wavegen 與電子負載 Workflow， 檢視執行進度並停止 Run。
- 在各工具支援範圍內，使用 Meters、Scopes、Serial 的 Background Streaming、 Capture、Interaction 及選用的 Data Buffer。
- 檢視已提交的結果、統計資料、圖表與 Output Page；將可用資料匯出為 CSV 或 XLSX， 將支援的擷取資料串流寫入 CSV，並匯出失敗或未完成 Run 的已提交部分結果。
- 選擇是否將圖表定義與 Template 一起儲存；執行結果、外部 EXE 路徑及 Live Resource 不會保存於可攜式 Template。
- 設定外部工具，檢查狀態、Manifest 與 Worker 相容性；透過 CLI 執行有時間界線的 Meters、Powers、Scopes、Serial、Wavegen、電子負載 Worker Simulation 診斷。
- Desktop 支援英文與繁體中文介面、System／Light／Dark 外觀； Desktop 與 CLI 均提供雙語離線 Help。
- 透過 Desktop Example Library 使用教學文件與 Template，CLI 提供 Example 工程指令。

| 工具 | 主要整合範圍 |
| --- | --- |
| Meters | Foreground Single 量測、支援的 Background Trigger／Capture |
| Powers | 前景電源控制與量測、Run 層級 Safe-Off |
| Scopes | 前景控制、量測、擷取與讀回；支援的 Background 量測串流 |
| Serial | Foreground Send／Send File／Receive／Query、Background RX 與支援的 Send／Send File Interaction |
| Wavegen | 前景訊號產生、設定及讀回 |
| Electronic Load | 前景負載設定、輸入控制與量測 |

六套工具的 FG／BG、Simulation／Live Action 與型號診斷範圍各異；Powers、Wavegen、Electronic Load 不支援 Background。各外部工具仍是獨立專案與
發行套件。Simulation 不進行實體儀器 I/O；Live 需要明確設定的資源及操作者確認。
支援的 Scopes 設定會進行讀回驗證；讀回失敗或不符設定時，受影響的 Setup 或 Step
會失敗。完整行為請參閱 [Scopes 整合契約（英文）](docs/contracts/scopes-integration.md#settings-readback)
、[電子負載整合合約（英文）](docs/contracts/electronicload-integration.md)、[Wavegen 整合合約（英文）](docs/contracts/wavegen-integration.md) 及 [Template Format（英文）](docs/contracts/template-schema.md)。

## 元件分工

- **Core**（`crates/orchestrator-tool-core`）：Template 驗證、Workflow 執行、本機設定、 外部 Process／Worker 生命週期、工具整合及結果。
- **CLI**（`crates/orchestrator-tool-cli`）：透過 Core 提供指令探索、 工具檢查、設定診斷及支援的 Worker 檢查。使用 `validate` 與 `run` 驗證或執行已儲存的範本，支援 Simulation 與 Live。
- **Desktop**（`apps/desktop`）：React／TypeScript 前端與 Tauri 2 Rust 應用程式， 負責 Tool Setup、Workflow 編輯與執行、結果及匯出。

Core 與 CLI 是根 Cargo 工作區中的兩個獨立套件，共用版本與 Cargo.lock。
Desktop 在工作區外保有自己的 Cargo.lock，建置與執行時都直接依賴 Core。
Desktop 不須透過 CLI 執行 Workflow；Tauri Commands 維持應用程式邊界。參閱 [Architecture Overview（英文）](docs/architecture/overview.md)
及 [External Tool Boundary（英文）](docs/architecture/external-tool-boundary.md)。

## 專案結構

```text
crates/
  orchestrator-tool-core/   # 共用 Rust 程式庫及其測試
  orchestrator-tool-cli/    # 診斷 CLI、內嵌 Help 及需要執行檔的測試
apps/desktop/
  src/                      # React / TypeScript 前端
  src-tauri/                # 獨立 Tauri Crate、Cargo.toml、Cargo.lock
  tests/                    # 前端測試
  package.json
  package-lock.json
docs/
  architecture/ core/ cli/ desktop/ contracts/ help/
examples/                   # 官方 Example 來源
scripts/                    # 建置、正式發布驗收與 Help 維護
tests/fixtures/             # 共用測試資料
.github/workflows/          # CI 與手動 Windows 建置
Cargo.toml
Cargo.lock
```

各層責任、Lockfile 與完整結構詳見 [Repository 架構（英文）](docs/architecture/overview.md)。

## 主要相依技術

| 元件 | 用途 |
| --- | --- |
| Rust（edition 2024） | Core、CLI 與 Desktop 後端 |
| Clap | CLI 參數解析 |
| Serde、serde_json、TOML | Template 資料與本機設定 |
| ureq、rust_decimal | Worker HTTP 通訊及十進位數值運算 |
| csv、rust_xlsxwriter | CSV 與 XLSX 匯出 |
| Tauri 2.13 | 直接使用 Core 的 Windows Desktop 外殼 |
| React、TypeScript、Vite | Desktop 介面及前端建置 |
| React SequenceEditor、Apache ECharts | Workflow 編輯器與圖表 |
| Microsoft Edge WebView2 Runtime | 須已安裝於 Windows 系統；不隨附，也不自動安裝 |
| Node.js、npm | 前端開發與建置 |
| Python | Help 維護及正式發布驗收 |

確切的相依套件版本見 [Cargo.lock](Cargo.lock)、
[Desktop Cargo.lock](apps/desktop/src-tauri/Cargo.lock) 及
[package-lock.json](apps/desktop/package-lock.json)。
發行與授權資訊請參閱 [第三方授權聲明](THIRD_PARTY_NOTICES.txt)。
Python 用於維護離線 Help 和驗證 Windows 發行套件，一般 Desktop 建置與使用者不需要 Python。

## 快速開始

### Windows 發行版（x64）

取得 Windows 發行套件後：

1. 完整解壓縮至資料夾。
2. 執行 `Orchestrator Tool.exe` 啟動 Desktop，或在同一資料夾開啟 PowerShell 並執行 `.\orchestrator-tool.exe --help` 使用 CLI。

- **套件：** ZIP 內 `orchestrator-tool-<version>/` 資料夾含兩個免安裝 EXE 與授權資訊。
- **Desktop 需求：** Windows 系統須已安裝 [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)；不隨附，也不自動安裝。
- **外部工具：** 依需求獨立安裝；選擇其 CLI／Worker EXE 並保留完整發行套件與相鄰執行期檔案。詳見 [設定外部工具](docs/desktop/guide/external-tools.zh-TW.md)。
- **Help：** 兩種介面均內建英文及繁體中文離線說明。首次 Simulation 教學請看 [Desktop 使用指南](docs/desktop/USER_GUIDE.zh-TW.md)，診斷與腳本執行請看 [CLI 使用指南](docs/cli/USER_GUIDE.zh-TW.md)。Desktop 不需另外啟動 CLI。

### 從原始碼建置

安裝支援 edition 2024 的 stable Rust。確切版本由鎖定依賴決定。從 Repository 根目錄：

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

這些診斷不會執行 Workflow 或驗證硬體。診斷預設使用空設定，`run` 和 `validate --mode live` 預設讀取 Desktop 已儲存的設定。診斷時可使用 `--config` 指定已存在的 TOML 檔以檢查已設定的 EXE。

### Desktop 開發

目前鎖定的 Desktop 依賴需 stable Rust 1.94 以上；另安裝 Node.js／npm（CI 使用 Node.js 24）、Tauri 2 平台必要環境及 Windows WebView2 Runtime。首次設定或 Lockfile 變更後，從 Repository 根目錄執行：

```sh
cd apps/desktop
npm ci
npm run tauri -- dev
```

Tauri 自動啟動 Vite。只修改前端時，可從 `apps/desktop` 執行 `npm run dev`；此模式沒有原生 Tauri Backend，無法執行完整 Workflow。詳見 [Desktop README](docs/desktop/README.zh-TW.md)。

## 建置

Root Cargo Workspace 包含 Core 與 CLI；`apps/desktop/src-tauri` 是另一個獨立 Workspace，並有自己的 Lockfile。在 Windows x64 主機的 PowerShell 中，於 Repository 根目錄執行 `.\scripts\build-all.ps1`，可產生不含安裝程式的 Windows CLI 與 Desktop EXE，將 `Orchestrator Tool.exe`、`orchestrator-tool.exe`、LICENSE、第三方聲明與授權檔案寫入 `dist/windows-x64/`。既有手動 **Build Windows CLI and Desktop** Workflow 的一般建置模式上傳 `orchestrator-tool-windows-x64-<short-sha>`，不建立 Tag／Release。請隨 EXE 保留完整授權與聲明文件。各元件的開發命令請參考 [Core](docs/core/README.zh-TW.md)、[CLI](docs/cli/README.zh-TW.md) 與 [Desktop](docs/desktop/README.zh-TW.md)。

## 測試與正式發布驗收

一般開發沿用既有 Linux／Windows Rust 與 Desktop CI；預設不需要實體硬體。聚焦驗證及測試選擇請參閱 [AGENTS.md](AGENTS.md) 與 [Testing Guidelines](docs/testing-guidelines.md)。

**僅在 Windows 正式發布候選版本**使用以下任一驗收入口：

| 入口 | 操作 |
| --- | --- |
| GitHub Actions | 於既有手動 **Build Windows CLI and Desktop** Workflow 選擇 **release-acceptance**；預設 **build** 維持原本一般建置流程。 |
| 本機 PowerShell | 在 Windows x64 主機的 PowerShell 中，於乾淨且已提交的 HEAD 執行 `python -m pip install -r scripts/requirements-release.txt` 安裝鎖定的 Help 與 Cargo Manifest 驗證相依套件，再執行 `.\scripts\release-acceptance.ps1`。 |

**建置前檢查：** 腳本檢查來源與鎖定版本後，執行一次 Rust Core／CLI、Tauri、Desktop 前端、離線說明及封裝的無硬體檢查。

**建置：** 測試通過後，由 `build-all.ps1 -SkipNpmCi` 建置兩個正式 EXE，各建置一次並寫入 `dist/windows-x64/`，再由驗收連同授權聲明封裝為發布 ZIP。

**封裝後驗證：** 驗收會比對 ZIP 內容，確認解壓縮後 CLI 的內嵌圖示及 Windows 檔案／產品版本，並對 CLI 與 Example 契約執行 Smoke Test。Workflow 上傳原始候選成品前，會核對報告，以及發布 ZIP 與 `checksums.txt` 兩者的 SHA-256 雜湊。

| 輸出 | 位置或內容 |
| --- | --- |
| 發布 ZIP | `orchestrator-tool-<version>-windows-x64.zip` 位於 `release/` 下獨立且被 Git 忽略的候選目錄。ZIP 內的 `orchestrator-tool-<version>/` 包含雙 EXE 及授權聲明。 |
| SHA-256 Checksum | 與發布 ZIP 同目錄的 `checksums.txt`。 |
| PASS／FAIL 報告 | `reports/release-acceptance/<run>/` 下的 `report.json` 與 `summary.md`，記錄工具版本、測試結果、階段耗時及可取得的產物雜湊。 |
| Actions 候選 Artifact | 名稱為 `orchestrator-tool-release-acceptance-<short-sha>`（GitHub 下載檔名為 `orchestrator-tool-release-acceptance-<short-sha>.zip`），內含已驗收的 ZIP 與 Checksum。 |
| Actions 驗收證據 | 獨立的 `orchestrator-tool-acceptance-evidence-<run-id>-<run-attempt>` Artifact。 |

此驗收不代表已驗證 GUI 操作、外部 Tool 或實體硬體，也不會建立 Tag／GitHub Release。一般 CI 依路徑篩選跳過的 Job 不等於通過；自動化、Fake Worker、實際 Tool Simulation、GUI 與 Live 硬體為不同驗證證據。

## 文件導覽

- [Core 說明](docs/core/README.zh-TW.md)
- [CLI 說明](docs/cli/README.zh-TW.md)
- [CLI 使用指南](docs/cli/USER_GUIDE.zh-TW.md)
- [Desktop 說明](docs/desktop/README.zh-TW.md)
- [Desktop 使用指南](docs/desktop/USER_GUIDE.zh-TW.md)
- [離線說明維護文件（英文）](docs/help/README.md)
- [貢獻指南（英文）](docs/CONTRIBUTING.md)
- [版本更新紀錄（英文）](CHANGELOG.md)

### 工程文件

- [Repository 架構（英文）](docs/architecture/overview.md)
- [External Tool Boundary（英文）](docs/architecture/external-tool-boundary.md)
- [Testing Guidelines（英文）](docs/testing-guidelines.md)
- [Template Format（英文）](docs/contracts/template-schema.md)
- [Common Worker v3（英文）](docs/contracts/common-worker-v3-integration.md)
- [Example Package（英文）](docs/contracts/example-package.md)
- [Example Document（英文）](docs/contracts/example-document.md)
- [Example Components（英文）](docs/contracts/example-components.md)
- [Example Resources（英文）](docs/contracts/example-resources.md)
- [Scopes 整合合約（英文）](docs/contracts/scopes-integration.md)
- [Wavegen 整合合約（英文）](docs/contracts/wavegen-integration.md)
- [Electronic Load 整合合約（英文）](docs/contracts/electronicload-integration.md)
- [Contracts 目錄（英文）](docs/contracts/)，包含共用 Common 合約。

機器可讀欄位、Template 語意、Worker 生命週期及 Example 資料以正式合約為準，而非翻譯後的指南。CLI `--help` 用於指令參數說明；`orchestrator-tool user-guide [--lang en|zh-TW]` 可透過預設瀏覽器開啟內建雙語 CLI 離線指南；Desktop 提供獨立雙語離線說明視窗。

## 參與開發

請先參考[貢獻指南（英文）](docs/CONTRIBUTING.md)。提交 Pull Request 前請先閱讀 [AGENTS.md](AGENTS.md)、[Testing Guidelines](docs/testing-guidelines.md) 及適用的[機器合約](docs/contracts/)。請保持變更範圍精簡及元件與安全邊界，不將模擬、CI 或打包測試宣稱為實機驗證。Live 驗證需要另外取得授權並遵守適用的外部工具安全要求。

## 授權與免責聲明

Copyright (c) 2026 tom758258。Orchestrator Tool 採用 [MIT License](LICENSE)
授權。第三方元件仍適用各自的授權條款，參閱
[THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)。

Orchestrator Tool 的應用程式圖示使用 ChatGPT 中的 OpenAI 圖像生成功能製作，並由專案維護者審查及挑選。

Orchestrator Tool 為獨立且非官方的專案，不宣稱與儀器製造商或第三方供應商有
隸屬、贊助或背書關係。Meters、Powers、Scopes、Serial、Wavegen、Electronic Load 及其他外部工具均為
獨立專案與發行套件，本 Repository 不包含或重新散布這些工具。第三方名稱與商標歸
各自所有者所有。使用者應遵守適用的軟體、驅動程式、儀器及文件授權條款。

Live 操作可能影響已連接的硬體。請遵循適用的外部工具及儀器安全要求。
本專案依 MIT License 提供，不附帶任何保證。
