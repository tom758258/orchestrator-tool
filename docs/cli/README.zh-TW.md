# Orchestrator Tool CLI

[CLI 使用者指南](USER_GUIDE.zh-TW.md) | [Core](../core/README.zh-TW.md) | [專案 README](../../README.zh-TW.md)
`orchestrator-tool` 執行檔（Windows 為 `orchestrator-tool.exe`）是使用共用 Rust Core 的工程診斷介面，可檢查本機工具設定、EXE 狀態、外部工具 Manifest 與部分 Worker 啟動流程。CLI **不提供** Workflow Template 編輯或執行功能。

## 指令

| 指令 | 功能 |
| --- | --- |
| `orchestrator-tool --help`／`--version` | 顯示指令說明或產品版本 |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | 以預設瀏覽器開啟內建離線 CLI 使用者指南 |
| `orchestrator-tool doctor` | 彙整外部工具 EXE 的設定與可用性 |
| `orchestrator-tool tools list` | 列出註冊的 Tool ID、EXE 路徑、來源與狀態 |
| `orchestrator-tool tools inspect <TOOL_ID>` | 檢查單一工具；EXE 可用時探測 Manifest |
| `orchestrator-tool tools worker-check meters` | 執行有界的 Meters Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check powers` | 執行有界的 Powers Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check electronicload` | 執行有界的 Electronic Load Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check wavegen` | 執行有界的 Wavegen Worker Simulation 診斷 |

`--config <PATH>` 為上述指令可使用的全域選項；實際參數形式可用 `orchestrator-tool <command> --help` 查詢。內建 Tool Registry 包含 `meters`、`powers`、`scopes`、`serial`、`wavegen`、`electronicload`，但列入 Registry 不表示每個工具都支援所有診斷或 Workflow Action。目前 `worker-check` 只接受 `meters`、`powers`、`wavegen` 與 `electronicload`。

## Example 工程指令

這些指令只操作原始資料夾或封裝，不操作實體硬體。
資料契約請見 [Example Package](../contracts/example-package.md)、[Document](../contracts/example-document.md)、
[Components](../contracts/example-components.md) 與 [Resources](../contracts/example-resources.md)。

| 指令 | 功能 |
| --- | --- |
| `example init <DESTINATION> --id <ID> --title <TITLE> [--template <PATH>] [--import-resources]` | 初始化新資料夾；明確核准本機依賴資源的複製 |
| `example validate <SOURCE> [--strict] [--json]` | 驗證資料夾或封裝；JSON 包含 valid 與 diagnostics |
| `example pack <SOURCE> <DESTINATION> [--strict] [--overwrite]` | 驗證並寫入 ZIP 封裝；僅明確指定時才覆蓋 |
| `example unpack <SOURCE> <DESTINATION>` | 驗證並解包至新資料夾 |
| `example inspect <SOURCE>` | 顯示 Manifest 與 Normal 驗證診斷 |
| `example extract-template <SOURCE> <DESTINATION>` | 寫入新的獨立 Template 及其永久資源 |
| `example export-html <SOURCE> <DESTINATION> [--overwrite]` | 匯出單一離線 HTML 文件 |

成功時退出碼為 0（Normal 允許警告），驗證或 I/O 失敗時為 1，無效參數則使用 Clap 的指令用法錯誤退出碼。
CLI 不提供 Example Run 或視覺化編輯器。Validate 不代表外部 Tool EXE 可用、Simulation 成功或實體硬體通訊成功。

## 設定檔

未提供 `--config` 時，CLI 使用空的記憶體內設定，**不會**自動讀取 Desktop 的本機設定檔。若需檢查指定 EXE，請提供已存在的 TOML 檔：

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
```

上述路徑只是範例，應改成實際安裝位置。檔案內的相對 EXE 路徑以設定檔所在目錄為基準。未知 Tool ID 或無效設定會造成驗證失敗。未設定路徑時，不會自動搜尋其他執行檔。

## 狀態與結束結果

`doctor` 與 `tools list` 會顯示 `available`、`missing`、`not-file`、`not-configured`；`doctor` 對可用項目顯示 `[OK]`。僅因外部工具不可用，不代表這兩個指令本身會回傳失敗。`tools inspect` 遇到不可用的 EXE 時顯示 `not-probed`；EXE 可用時會呼叫該工具讀取 Manifest 並檢查相容性。Manifest 探測失敗時則回傳失敗。Electronic Load 與 Wavegen 另檢查 Adapter 所需命令與離線 Capability，相容性不足時顯示 `incompatible` 及原因。

`worker-check` 需要已設定且可用的 EXE，執行有時間界線的 Worker Simulation 診斷；不支援的 Tool ID 或診斷失敗時會回傳失敗。Simulation 通過**不代表**實體硬體 Live 測試通過。Tool 診斷仍為人類可讀文字。僅 `example validate` 提供 `--json` 輸出選項。

## 開發與參考

根工作區的 `orchestrator-tool-cli` 套件以 `crates/orchestrator-tool-cli/src/main.rs` 為入口。從 Repository 根目錄建置、測試或執行 CLI。測試包含需要 CLI 執行檔的 Example 與模擬 Worker。

```sh
cargo build --locked -p orchestrator-tool-cli
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -- --help
cargo run --locked -- doctor
cargo run --locked -- tools list
```

PowerShell 實際操作與問題排除請見 [CLI 使用者指南](USER_GUIDE.zh-TW.md)。Core／模組職責見 [Core README](../core/README.zh-TW.md)，外部執行規則見 [External Tool Boundary](../architecture/external-tool-boundary.md)。修改程式時請遵守 [AGENTS.md](../../AGENTS.md) 與 [Testing Guidelines](../testing-guidelines.md)。
