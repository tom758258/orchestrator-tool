[English](README.md)

# Orchestrator Tool

Orchestrator Tool 是一個以 Windows 為優先、使用 Rust 開發的工作流程執行工具，
透過可重複使用的 Template 協調獨立外部工具。專案包含共用 Core、工程與診斷 CLI，
以及 Tauri 2 Desktop 應用程式。Desktop 是編輯與執行 Workflow 的主要介面；
CLI 不提供 Workflow 編輯或執行功能。

Orchestrator 負責協調外部程式，不負責儀器驅動程式或設備專屬的 VISA／SCPI 邏輯。
本專案是執行工具，不是持久化的測試紀錄或 Run History 資料庫。

## 主要功能

- 建立、驗證、開啟及儲存包含 Tool Setup 與依序執行 Workflow 的可重複使用 Template；
  支援多個 Tool Instance，包括同一 Tool Type 的不同 Instance。
- 組合 Tool Action、運算式、If、For、While、Output Page，以及 String、Byte、Array Process。
- 以 Simulation 或 Live 模式執行支援的 Meters、Powers、Scopes、Serial、Wavegen 與電子負載 Workflow，
  檢視執行進度並停止 Run。
- 在各工具支援範圍內，使用 Meters、Scopes、Serial 的 Background Streaming、
  Capture、Interaction 及選用的 Data Buffer。
- 檢視已提交的結果、統計資料、圖表與 Output Page；將可用資料匯出為 CSV 或 XLSX，
  將支援的擷取資料串流寫入 CSV，並匯出失敗或未完成 Run 的已提交部分結果。
- 選擇是否將圖表定義與 Template 一起儲存；執行結果、外部 EXE 路徑及 Live Resource
  不會保存於可攜式 Template。
- 設定外部工具，檢查狀態、Manifest 與 Worker 相容性；透過 CLI 執行有時間界線的
  Meters、Powers、Wavegen、電子負載 Worker Simulation 診斷。
- Desktop 支援英文與繁體中文介面、System／Light／Dark 外觀；
  Desktop 與 CLI 均提供雙語離線 Help。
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

- **Core**（`crates/orchestrator-tool-core/src/lib.rs`）：Template 驗證、Workflow 執行、本機設定、
  外部 Process／Worker 生命週期、工具整合及結果。
- **CLI**（`crates/orchestrator-tool-cli/src/main.rs`）：透過 Core 提供指令探索、
  工具檢查、設定診斷及支援的 Worker 檢查。CLI 不負責執行 Workflow。
- **Desktop**（`apps/desktop`）：React／TypeScript 前端與 Tauri 2 Rust 應用程式，
  負責 Tool Setup、Workflow 編輯與執行、結果及匯出。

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
  core/ cli/ desktop/       # 元件參考文件與使用者指南
  architecture/ contracts/  # 架構與正式契約
  help/                     # 離線 Help 維護
examples/                   # 官方 Example 來源
scripts/                    # 建置、正式發布驗收與 Help 維護
tests/fixtures/             # 共用測試資料
.github/workflows/          # CI 與手動 Windows 建置
Cargo.toml
Cargo.lock
```

## 主要相依技術

| 元件 | 用途 |
| --- | --- |
| Rust（edition 2024） | Core、CLI 與 Desktop 後端 |
| Clap | CLI 參數解析 |
| Serde、serde_json、TOML | Template 資料與本機設定 |
| ureq、rust_decimal | Worker HTTP 通訊及十進位數值運算 |
| csv、rust_xlsxwriter | CSV 與 XLSX 匯出 |
| Tauri 2、React、TypeScript、Vite | Desktop 應用程式及前端 |
| React Flow（@xyflow/react）、Apache ECharts | Workflow 編輯器與圖表 |
| Microsoft Edge WebView2 Runtime | Windows 系統提供的 Desktop 執行環境 |
| Node.js、npm | 前端開發與建置 |
| Python | Help 維護及正式發布驗收 |

確切的相依套件版本見 [Cargo.lock](Cargo.lock)、
[Desktop Cargo.lock](apps/desktop/src-tauri/Cargo.lock) 及
[package-lock.json](apps/desktop/package-lock.json)。
發行與授權資訊請參閱 [第三方授權聲明](THIRD_PARTY_NOTICES.txt)。
Python 用於維護離線 Help 和驗證 Windows 發行套件，一般 Desktop 建置與使用者不需要 Python。

## 快速開始

### Windows 發行版（x64）

若使用預先建置的 Windows x64 套件，請完整解壓縮，包括授權與聲明文件。正式 ZIP 內的 `orchestrator-tool-<version>/` 包含兩個 EXE 與授權檔案，
不需要安裝程式。Desktop 需要系統的
[Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)；
應用程式不包含或自動安裝此執行環境。依 Workflow 需求另外安裝外部工具，
選擇其 CLI／Worker 執行檔，並保留完整外部工具發行套件及相鄰的執行期檔案。
參閱 [設定外部工具](docs/desktop/guide/external-tools.zh-TW.md)。

執行 `Orchestrator Tool.exe` 即可編輯及執行 Workflow，不需要先啟動 CLI。
初次使用請依照 [Desktop 使用者指南](docs/desktop/USER_GUIDE.zh-TW.md) 的
首次 Simulation 教學；也可在 Desktop 選擇 **Help** 開啟離線說明。

在發行套件目錄開啟 PowerShell，查看 CLI：

```powershell
.\orchestrator-tool.exe --help
.\orchestrator-tool.exe --version
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
.\orchestrator-tool.exe user-guide --lang zh-TW
```

這些指令不會執行 Workflow 或驗證硬體。CLI 不會自動讀取 Desktop 設定；
使用 `--config` 指定已存在的 TOML 檔以檢查已設定的 EXE。
參閱 [CLI 使用者指南](docs/cli/USER_GUIDE.zh-TW.md)。

### 從原始碼建置

安裝支援 edition 2024 的 stable Rust。確切版本由鎖定依賴決定。從 Repository 根目錄：

```powershell
cargo build --workspace --locked
cargo test --workspace --locked
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

### Desktop 開發

目前鎖定的 Desktop 依賴需 stable Rust 1.94 以上；另安裝 Node.js／npm（CI 使用 Node.js 24）、Tauri 2 平台必要環境及 Windows WebView2 Runtime。首次設定或 Lockfile 變更後，從 Repository 根目錄執行：

```powershell
cd apps\desktop
npm.cmd ci
npm.cmd run tauri -- dev
```

Tauri 自動啟動 Vite。只修改前端時，可從 `apps/desktop` 執行 `npm.cmd run dev`；此模式沒有原生 Tauri Backend，無法執行完整 Workflow。詳見 [Desktop README](docs/desktop/README.zh-TW.md)。

## 建置

安裝前述 Rust、Node.js／npm 與 Tauri 必要環境後，在 Windows PowerShell 中從 Repository 根目錄執行：

```powershell
.\scripts\build-all.ps1
```

腳本依 Lockfile 建置 CLI 與 Desktop、檢查 CLI 啟動，並準備不含安裝程式的
Windows x64 發行套件：

```text
dist/windows-x64/
  Orchestrator Tool.exe
  orchestrator-tool.exe
  LICENSE
  THIRD_PARTY_NOTICES.txt
  licenses/
```

授權目錄獨立保留 ECharts、Rolldown modulepreload polyfill 與 MPL-2.0 的上游原文。
其餘蒐集的套件授權聲明及套件與來源索引集中於
`licenses/THIRD_PARTY_LICENSES.txt`，位元組完全相同的原文只收錄一次。
請將這些文件與 EXE 一併保留，散布前應審查索引。

現有 GitHub Actions **Build Windows CLI and Desktop** 可手動觸發，並上傳
發行套件，Artifact 名稱為 `orchestrator-tool-windows-x64-<short-sha>`。不會建立 Release 或 Tag。
建置成功不代表 GUI 或硬體測試通過。

## 測試與正式發布驗收

### 日常開發測試

從 Repository 根目錄執行以下指令可檢查 Core 與 CLI。若只需建置或測試單一套件，
可在 `cargo build` 或 `cargo test` 加上 `-p orchestrator-tool-core` 或 `-p orchestrator-tool-cli`。

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
```

安裝前端依賴後，從 `apps/desktop` 執行：

```powershell
npm.cmd test
npm.cmd run typecheck
npm.cmd run build
```

根工作區測試不包含 Desktop Tauri。先安裝及建置前端資源，再從 Repository 根目錄執行適用 Tauri 檢查：

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

優先執行與修改相關的聚焦檢查，參閱 [AGENTS.md（英文）](AGENTS.md)；
測試分工及驗證證據的界線請參閱 [Testing Guidelines（英文）](docs/testing-guidelines.md)。
現有 CI 在 Pull Request 與推送至 `main` 時依既有路徑篩選於 Linux、Windows 執行適用檢查；跳過的 Job 不等於通過。
預設測試不需要實體硬體。自動化測試、Fake Worker、實際 Tool Simulation、
Windows 建置、GUI 檢查及 Live 硬體驗證屬於不同種類的證據。

### 正式發布驗收（僅限 Windows 正式候選版）

日常 CI 執行產品測試；Workflow 預設 **build** 模式只產生 EXE。正式候選版請在
同一手動 Workflow 選擇 **release-acceptance**，或在 Windows x64 主機、乾淨且已
提交的 HEAD 上安裝 Help 與 Cargo 設定檔驗證所需的指定版本 Python 套件
（`python -m pip install -r scripts/requirements-release.txt`）後執行
`.\scripts\release-acceptance.ps1`。它驗證來源與鎖定版本，無硬體執行前端、
Help、封裝、Rust 與 Tauri 測試一次，經 `build-all.ps1 -SkipNpmCi` 建置，產生
`orchestrator-tool-<version>-windows-x64.zip` 與 `checksums.txt`，驗證 ZIP 內容
與 SHA-256，並對解壓縮後 CLI 與 Example 契約做 Smoke Test。報告
（`report.json`、`summary.md`）存於 `reports/release-acceptance/<run>/` 並以
獨立 Evidence 上傳；Candidate 經報告與產物雜湊再次驗證後才上傳，Artifact 名稱為 `orchestrator-tool-release-acceptance-<short-sha>`，獨立 Evidence 名稱為 `orchestrator-tool-acceptance-evidence-<run-id>-<run-attempt>`。Acceptance
不測試 GUI、外部 Tool 或實體硬體，也不建立 Tag 或 GitHub Release。

## 文件導覽

### 開發者文件

- [Core README](docs/core/README.zh-TW.md)、[CLI README](docs/cli/README.zh-TW.md)、[Desktop README](docs/desktop/README.zh-TW.md)
- [Contributing（英文）](docs/CONTRIBUTING.md)、[Testing Guidelines（英文）](docs/testing-guidelines.md)、[離線 Help 維護（英文）](docs/help/README.md)

### 使用者文件

- [Desktop 使用者指南](docs/desktop/USER_GUIDE.zh-TW.md)、[CLI 使用者指南](docs/cli/USER_GUIDE.zh-TW.md)

### 工程文件

- [Architecture Overview（英文）](docs/architecture/overview.md)、[External Tool Boundary（英文）](docs/architecture/external-tool-boundary.md)
- [Template Format（英文）](docs/contracts/template-schema.md)、[Common Worker v3（英文）](docs/contracts/common-worker-v3-integration.md)
- [Example Package（英文）](docs/contracts/example-package.md)、[Document（英文）](docs/contracts/example-document.md)、[Components（英文）](docs/contracts/example-components.md)、[Resources（英文）](docs/contracts/example-resources.md)
- [Scopes（英文）](docs/contracts/scopes-integration.md)、[Wavegen（英文）](docs/contracts/wavegen-integration.md)、[Electronic Load（英文）](docs/contracts/electronicload-integration.md)、[Contracts（英文）](docs/contracts/)
- [Changelog（英文）](CHANGELOG.md)

## 參與開發

請先閱讀 [Contributing（英文）](docs/CONTRIBUTING.md)、[AGENTS.md（英文）](AGENTS.md) 及適用的
[Testing Guidelines（英文）](docs/testing-guidelines.md) 與正式契約。
保持修改聚焦，維持元件與安全邊界，記錄已驗證及未驗證的項目。
Live 驗證需要另外取得授權，並遵守適用的外部工具安全要求。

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
