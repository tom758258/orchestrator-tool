# Orchestrator Tool CLI

本文件是 `crates/orchestrator-tool-cli` 的工程與指令詳細參考。一般操作流程請看 [CLI 使用指南](USER_GUIDE.zh-TW.md)；機器可讀欄位及生命週期則以 [contracts](../contracts/) 為準，不以一般說明或翻譯取代正式 Schema。

`orchestrator-tool` 執行檔（Windows 為 `orchestrator-tool.exe`）是使用共用 Rust Core 的工程診斷介面，可檢查本機工具設定、EXE 狀態、外部工具 Manifest 與部分 Worker 啟動流程。CLI **不提供** Workflow Template 編輯或執行功能。根工作區套件 `orchestrator-tool-cli` 使用 Clap 並直接依賴 Core，不依賴 Desktop；入口為 `crates/orchestrator-tool-cli/src/main.rs`。

## 開發

從 Repository 根目錄執行：

```sh
cargo build --locked -p orchestrator-tool-cli
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -p orchestrator-tool-cli -- --help
cargo run --locked -p orchestrator-tool-cli -- --version
cargo run --locked -p orchestrator-tool-cli -- doctor
cargo run --locked -p orchestrator-tool-cli -- tools list
```

若使用已發行的 CLI，從完整 Windows 發行套件目錄以 `.\orchestrator-tool.exe` 直接帶入 `cargo run ... --` 後的 CLI 參數，無須 Cargo。Cargo build 與 test 指令仍須從原始碼副本執行。

Unit Test 位於 CLI 原始碼中，`crates/orchestrator-tool-cli/tests/` 包含 CLI 參數、Example 與需 CLI 執行檔的自訂 Fake Worker Harness。共用 Fixture 位於 `tests/fixtures/`。Core 的業務邏輯由 Core 測試負責。依上述開發指令選擇聚焦測試，再視修改範圍進行適用基準；預設不需要硬體。

## 文件與整合

- [CLI 使用指南](USER_GUIDE.zh-TW.md)：一般操作與問題排除。
- [Core README](../core/README.zh-TW.md)：共用 Runtime 所有權。
- [Repository 架構（英文）](../architecture/overview.md)：元件分工。
- [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)：外部執行規則。
- [Example 相關合約](../contracts/)：封裝、文件、元件及資源規格。
- [Common Worker v3](../contracts/common-worker-v3-integration.md)：共用 Worker 合約。
- [AGENTS.md](../../AGENTS.md)、[Testing Guidelines](../testing-guidelines.md)：所有權與測試規範。

## CLI 基本指令

在 Root Workspace 使用 `cargo run --locked -p orchestrator-tool-cli -- <command>`，或直接執行建置好的 `orchestrator-tool`；下列通用指令從 PATH 已包含執行檔的 Shell 執行，Windows 發行套件目錄亦可使用 `.\orchestrator-tool.exe`：

```sh
orchestrator-tool --help
orchestrator-tool --version
orchestrator-tool user-guide
orchestrator-tool user-guide --lang zh-TW
```

| 指令 | 功能 |
| --- | --- |
| `orchestrator-tool --help`／`--version` | 顯示指令說明或產品版本 |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | 不需要網路連線，以預設瀏覽器開啟內建離線 CLI 使用指南 |
| `orchestrator-tool doctor` | 彙整外部工具 EXE 的設定與可用性 |
| `orchestrator-tool tools list` | 列出註冊的 Tool ID、EXE 路徑、來源與狀態 |
| `orchestrator-tool tools inspect <TOOL_ID>` | 檢查單一工具；EXE 可用時探測 Manifest |
| `orchestrator-tool tools worker-check meters` | 執行有界的 Meters Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check powers` | 執行有界的 Powers Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check electronicload` | 執行有界的 Electronic Load Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check wavegen` | 執行有界的 Wavegen Worker Simulation 診斷 |

- **參數：** `--config <PATH>` 為上述指令可使用的全域選項；實際參數形式可用 `orchestrator-tool <command> --help` 查詢。
- **Registry：** 內建 Tool Registry 包含 `meters`、`powers`、`scopes`、`serial`、`wavegen`、`electronicload`，但列入 Registry 不表示每個工具都支援所有診斷或 Workflow Action。
- **語言：** 語言選項 `--lang` 僅供 `user-guide` 使用，預設 `en`，可指定 `zh-TW`。
- **設定檔：** 全域 `--config` 由診斷命令讀取，不是所有子命令都會使用。
- **Worker 診斷：** 目前 `worker-check` 只接受 `meters`、`powers`、`wavegen` 與 `electronicload`。

## 設定檔

未提供 `--config` 時，CLI 使用空的記憶體內設定，**不會**自動讀取 Desktop 的本機設定檔。若需檢查指定 EXE，請提供已存在的 TOML 檔：

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
```

上述路徑只是範例，應改成實際安裝位置。檔案內的相對 EXE 路徑以設定檔所在目錄為基準。未知 Tool ID、遺失設定檔或無效 TOML／設定會使讀取設定的指令失敗。未設定路徑時，不會自動搜尋其他執行檔。

## 工具診斷

從發行套件目錄執行，前兩個指令使用空的預設設定；第三個使用前述 `tools.toml` 設定檔。若要以 doctor 或 tools list 檢查已設定路徑，也可加上相同的全域 `--config .\tools.toml` 選項：

```powershell
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
.\orchestrator-tool.exe --config .\tools.toml tools inspect meters
```

| 狀態 | 意義 |
| --- | --- |
| `available` | 設定的路徑是檔案，尚不證明相容或啟動成功 |
| `missing` | 已設定路徑不存在 |
| `not-file` | 路徑不指向一般檔案 |
| `not-configured` | 尚未設定路徑 |
| `not-probed` | EXE 不可用，未探測 Manifest |
| `incompatible` | Manifest 或適用 Adapter 相容性要求不符 |

## Worker 診斷

| Tool ID | Registry | worker-check |
| --- | --- | --- |
| `meters` | 是 | 是 |
| `powers` | 是 | 是 |
| `scopes` | 是 | — |
| `serial` | 是 | — |
| `wavegen` | 是 | 是 |
| `electronicload` | 是 | 是 |

從發行套件目錄執行（先設定可用的 Meters EXE）：

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check meters
```

`worker-check` 需要已設定且可用的 EXE，執行有時間界線的 Worker Simulation 診斷；不支援的 Tool ID 或診斷失敗時會回傳失敗。Simulation 通過**不代表**實體硬體 Live 測試通過。診斷成功回傳 0，不支援的 Tool ID、Worker 失敗或設定錯誤回傳 1。一般 Tool 診斷是人類可讀文字，不是穩定的機器介面；只有 `example validate` 提供 `--json` 輸出選項（`example inspect` 會顯示 Manifest JSON 與診斷，非單一 JSON 輸出契約）。

## Example 工程指令

這些指令只操作原始資料夾或封裝，不操作實體硬體。
資料契約請見 [Example Package（英文）](../contracts/example-package.md)、[Document（英文）](../contracts/example-document.md)、
[Components（英文）](../contracts/example-components.md) 與 [Resources（英文）](../contracts/example-resources.md)。

| 指令 | 功能 |
| --- | --- |
| `example init <DESTINATION> --id <ID> --title <TITLE> [--template <PATH>] [--import-resources]` | 初始化新資料夾；明確核准本機依賴資源的複製 |
| `example validate <SOURCE> [--strict] [--json]` | 驗證資料夾或封裝；JSON 包含 valid 與 diagnostics |
| `example pack <SOURCE> <DESTINATION> [--strict] [--overwrite]` | 驗證並寫入 ZIP 封裝；僅明確指定時才覆蓋 |
| `example unpack <SOURCE> <DESTINATION>` | 驗證並解包至新資料夾 |
| `example inspect <SOURCE>` | 顯示 Manifest 與 Normal 驗證診斷 |
| `example extract-template <SOURCE> <DESTINATION>` | 寫入新的獨立 Template 及其永久資源 |
| `example export-html <SOURCE> <DESTINATION> [--overwrite]` | 匯出單一離線 HTML 文件 |

- **驗證模式：** `--strict` 適用於 validate 和 pack；預設 Normal。Strict 將無法解析的合法教學參照視為錯誤，未使用的檔案在兩種模式中均為警告；無效結構或不安全資源在兩種模式均失敗。
- **初始化：** 只有 init 搭配 `--template` 時才可指定 `--import-resources`；初始資料來源必須是獨立 Template。
- **新目的地：** unpack 與 extract-template 以新目的地輸出，不支援 overwrite。
- **封裝：** pack 在發布前驗證暫存 ZIP 封裝，須明確選擇 `--overwrite` 才可替換既有檔案。
- **HTML 匯出：** export-html 的 `--overwrite` 僅可替換可辨識的 HTML 文件或空白／僅有空白字元的占位檔；非 HTML 檔案（包括改名為 .html 的 Example 封裝）、不安全的目的地、Example 來源資料夾內的檔案，以及來源／已儲存的 Example 封裝均受到保護。請選擇獨立的 HTML 目的地。

從已解壓的 Windows 發行套件目錄執行（`demo-example`、ZIP 與 HTML 目的地原先不存在）：

```powershell
.\orchestrator-tool.exe example init demo-example --id demo --title "Demo"
.\orchestrator-tool.exe example validate demo-example --json
.\orchestrator-tool.exe example pack demo-example demo-example.example
.\orchestrator-tool.exe example inspect demo-example.example
.\orchestrator-tool.exe example export-html demo-example demo-example.html
```

要製作正式 Example，依 [Example Package（英文）](../contracts/example-package.md) 補完整內容並使用 Strict 驗證。

成功時退出碼為 0（Normal 允許警告），驗證或 I/O 失敗時為 1，無效參數則使用 Clap 的指令用法錯誤退出碼。
CLI 不提供 Example Run 或視覺化編輯器。Validate 不代表外部 Tool EXE 可用、Simulation 成功或實體硬體通訊成功。

## 輸出與結束行為

- **工具狀態：** `doctor` 與 `tools list` 會顯示 `available`、`missing`、`not-file`、`not-configured`；`doctor` 對可用項目顯示 `[OK]`。僅因外部工具不可用，不代表這兩個指令本身會回傳失敗。
- **Manifest：** `tools inspect` 遇到不可用的 EXE 時顯示 `not-probed`；EXE 可用時會呼叫該工具讀取 Manifest 並檢查相容性。Manifest 探測失敗時則回傳失敗。
- **相容性：** Electronic Load 與 Wavegen 另檢查 Adapter 所需命令與離線 Capability，相容性不足時顯示 `incompatible`，適用時附原因。若 Manifest 成功取得，即使不相容，inspect 仍回傳 0；未探測也回傳 0。
- **Exit Code：** 未知或無效 Tool ID、設定錯誤，以及 Manifest 探測失敗則回傳 1；Clap 參數用法錯誤為 2。
