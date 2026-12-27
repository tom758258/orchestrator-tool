# Orchestrator Tool CLI

本文件是 `crates/orchestrator-tool-cli` 的工程與指令詳細參考。一般操作流程請看 [CLI 使用指南](USER_GUIDE.zh-TW.md)；機器可讀欄位及生命週期則以 [contracts](../contracts/) 為準，不以一般說明或翻譯取代正式 Schema。

`orchestrator-tool` 執行檔（Windows 為 `orchestrator-tool.exe`）是使用共用 Rust Core 的工程診斷介面，可檢查本機工具設定、EXE 狀態、外部工具 Manifest 與部分 Worker 啟動流程。可直接驗證並執行已儲存的範本。根工作區套件 `orchestrator-tool-cli` 使用 Clap 並直接依賴 Core，不依賴 Desktop；入口為 `crates/orchestrator-tool-cli/src/main.rs`。

## 快速導覽

- [用途與目前支援範圍](#用途與目前支援範圍)
- [套件與進入點](#套件與進入點)
- [環境需求](#環境需求)
- [開發與建置](#開發與建置)
- [已儲存範本指令](#已儲存範本指令)
- [文件集](#文件集)
- [指令參考](#指令參考)
- [全域選項](#全域選項)
- [設定檔](#設定檔)
- [工具診斷](#工具診斷)
- [Worker 診斷](#worker-診斷)
- [診斷設定與探索細節](#診斷設定與探索細節)
- [Example 工程指令](#example-工程指令)
- [輸出與結束行為](#輸出與結束行為)
- [自動化與整合](#自動化與整合)
- [驗證](#驗證)
- [疑難排解](#疑難排解)

## 用途與目前支援範圍

CLI 負責工具診斷、Example 工程操作與執行獨立範本。Core 負責調度。Desktop 負責視覺化編輯。

## 套件與進入點

| 項目 | 值 |
| --- | --- |
| Cargo Package | `orchestrator-tool-cli` |
| 執行檔 | `orchestrator-tool` |
| Parser | `crates/orchestrator-tool-cli/src/main.rs`（Clap） |
| Example／Help | `crates/orchestrator-tool-cli/src/example_cli.rs`、`crates/orchestrator-tool-cli/src/cli_help.rs` |
| 相依 | 直接使用 Core、Workspace 的 `Cargo.lock`，不依賴 Tauri |

## 環境需求

- 原始碼：Rust Stable（edition 2024／鎖定相依）、Cargo 與相容的平台工具鏈。CLI 本身不需 Node/npm。
- Windows 發行版：完整解壓（含離線 Help 及授權）；另外配置所需外部 Tool EXE，沒有自動探索／安裝。
- Example 驗證與一般診斷不需實體儀器。Manifest Probe 與 Worker Check 會啟動已配置 EXE；只使用可信任的 Tool 發行版。Worker Check 使用 Simulation。

## 開發與建置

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

## 文件集

- [CLI 使用指南](USER_GUIDE.zh-TW.md)：一般操作與問題排除。
- [Core README](../core/README.zh-TW.md)：共用 Runtime 所有權。
- [Repository 架構（英文）](../architecture/overview.md)：元件分工。
- [External Tool Boundary（英文）](../architecture/external-tool-boundary.md)：外部執行規則。
- [Example 相關合約](../contracts/)：封裝、文件、元件及資源規格。
- [Common Worker v3](../contracts/common-worker-v3-integration.md)：共用 Worker 合約。
- [AGENTS.md](../../AGENTS.md)、[Testing Guidelines](../testing-guidelines.md)：所有權與測試規範。

## 指令參考

在 Root Workspace 使用 `cargo run --locked -p orchestrator-tool-cli -- <command>`，或直接執行建置好的 `orchestrator-tool`；下列通用指令從 PATH 已包含執行檔的 Shell 執行，Windows 發行套件目錄亦可使用 `.\orchestrator-tool.exe`：

```sh
orchestrator-tool --help
orchestrator-tool --version
orchestrator-tool user-guide
orchestrator-tool user-guide --lang zh-TW
```

| 指令 | 功能 |
| --- | --- |
| `orchestrator-tool validate <TEMPLATE> [--json]` | 驗證已儲存的獨立範本 |
| `orchestrator-tool run <TEMPLATE> --mode <MODE>` | 執行範本並匯出結果 |
| `orchestrator-tool --help`／`--version` | 顯示指令說明或產品版本 |
| `orchestrator-tool user-guide [--lang en\|zh-TW]` | 不需要網路連線，以預設瀏覽器開啟內建離線 CLI 使用指南 |
| `orchestrator-tool doctor [--json]` | 彙整外部工具 EXE 的設定與可用性 |
| `orchestrator-tool tools list [--json]` | 列出註冊的 Tool ID、EXE 路徑、來源與狀態 |
| `orchestrator-tool tools inspect <TOOL_ID> [--json]` | 檢查單一工具；EXE 可用時探測 Manifest |
| `orchestrator-tool docs export <NEW_DIR>` | 匯出離線文件、Schema 及官方範例至新目錄 |
| `orchestrator-tool tools worker-check meters [--json]` | 執行有界的 Meters Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check powers [--json]` | 執行有界的 Powers Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check electronicload [--json]` | 執行有界的 Electronic Load Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check wavegen [--json]` | 執行有界的 Wavegen Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check scopes [--json]` | 執行有界的 Scopes 擷取設定查詢 Worker Simulation 診斷 |
| `orchestrator-tool tools worker-check serial [--json]` | 執行有界的 Serial 前景 OK 回送 Worker Simulation 診斷 |

## 診斷 JSON

準備已儲存的範本和一份可信任的 TOML。以下假設範本引用 Serial。請逐步確認結果後再執行下一個指令。

```text
orchestrator-tool validate lab.json --mode simulation --json
orchestrator-tool --config tools.toml tools list --json
orchestrator-tool --config tools.toml doctor --json
orchestrator-tool --config tools.toml tools inspect serial --json
orchestrator-tool --config tools.toml tools worker-check serial --json
```

四項診斷各自接受 `--json`。全域 `--config` 可放在指令前後，省略時這四項診斷使用空設定。參數解析成功後，即使診斷失敗，標準輸出也應只有一個 UTF-8 物件和結尾換行。請分開收集標準錯誤。結束碼 0 表示指令完成，1 表示失敗，2 表示用法錯誤且不保證 JSON。這四項診斷及 `validate --json` 在 CLI 偵測到標準輸出預檢、寫入或 flush 失敗時均回傳 1。

在 Linux 上，若程序啟動前標準輸出已關閉，Rust 執行期可能在 CLI 預檢前用 `/dev/null` 補上。與明確重新導向到 `/dev/null` 一樣，寫入可能成功且結束碼為 0，但呼叫端收不到 JSON。請確認結束碼為 0、收到單一完整 JSON 物件，且必要狀態欄位均符合成功條件後再繼續。若輸出缺失、截斷、無法解析或結果矛盾，應視為無法確認。操作可能已完成，請勿因輸出缺失或不完整而自動重試。

四項診斷都回傳 `error_stage`（完成時為 null）與 `diagnostics`（字串陣列，無訊息時為空，失敗時至少一條）。程式依欄位和結束碼判斷。訊息可包含整合檢查拒絕原因。

| 指令 | 結果與判讀 |
| --- | --- |
| `tools list` | `tools` 每個註冊 ID 一筆，按 `tool` 字串比對。`executable_status` 為 `available`、`missing`、`not-file` 或 `not-configured`。`source` 為 `configured` 或 `not-configured`。`path` 為解析後的路徑字串，缺檔時仍保留，未設定才是 null。相對路徑以 TOML 目錄為準。 |
| `doctor` | `version`、`application_dir` 為字串，無法取得目錄時為 null。`config_path` 為指定的路徑字串或 null。`tools` 每筆只有 `tool` 和 `executable_status`。`summary` 使用四種狀態作鍵，統計同一批資料，包含零值。兩項清單指令都不啟動工具，缺檔仍可回傳 0。失敗時 `tools` 和 doctor 的統計均為 null。 |
| `tools inspect` | 清單的單筆欄位位於最外層。錯誤時保留輸入 ID，未完成檔案檢查時其餘三欄為 null。有效 Manifest 提供字串 `tool_version`、整數 `manifest_schema_version`。只有單一 Worker schema 時 `worker_protocol` 才是該整數，否則為 null。沒有有效 Manifest 時三欄均為 null。 |
| `tools worker-check` | `tool` 為輸入字串，`mode` 固定為 `simulation`。布林值 `passed` 只有在收尾成功且結束碼為 0 時為 true。失敗時請同時檢查操作與收尾錯誤。 |

| Inspect 結果 | `manifest_status` | `compatible` | 結束碼 |
| --- | --- | --- | --- |
| 檔案不可用／更早發生錯誤 | `not-probed` | null | 0／1 |
| 探測失敗或 Manifest 無效 | `error` | null | 1 |
| Manifest 有效 | `success` | Worker 及適用的 Wavegen 或 Electronic Load 整合檢查均通過才是 true，否則為 false | 0 |

失敗階段包括 `tool`（ID 無效、未知或不支援）、`context`（設定或應用程式目錄）、`inspection`（檔案系統）、`manifest`（inspect 探測）、`executable`（Worker 執行檔不可用）及 `worker-check`（診斷內部錯誤，含 Manifest 檢查與收尾）。`example inspect` 仍混合輸出 Manifest JSON 與診斷。

三種驗證範圍的 `referenced_tools` 都依首次引用順序列出不重複的工具 ID 字串，涵蓋兩側分支與迴圈，再補入背景設定，排除未使用的宣告。嚴格解析器須允許此新增欄位。請確認結束碼為 0、`valid=true` 且清單為陣列。`[]` 表示沒有引用，null 表示驗證失敗，缺欄表示舊版或非預期輸出。後兩者都應停止自動篩選。只對引用的工具逐一確認各項檢查結束碼為 0、`available`、`success`、`compatible=true` 和 `passed=true`。其他工具缺檔不影響篩選。模擬診斷無法保證流程成功，也不授權 Live。

## 已儲存範本指令

```text
validate <TEMPLATE> [--mode simulation|live] [--config PATH] [--json]
run <TEMPLATE> --mode simulation|live [--config PATH] [--output-dir DIR]
    [--format csv|xlsx|stream-csv] [--serial-bin] [--confirm-live CODE] [--json]
```

執行和需要工具綁定的 Live 驗證預設讀取使用者設定目錄（Windows 漫遊 AppData）下的 `io.github.tom758258.orchestrator-tool/orchestrator.toml`。只有缺少預設檔才採空設定。明確指定的檔案一律檢查。一般與模擬驗證未指定時不需設定。六套工具沿用 Core 支援的角色。CLI 的 `simulation` 對應 Core 的 `simulate`。預設以 CSV 輸出到 `./Results` 下的新子目錄。背景匯出使用 Scopes 純數值、Serial 十六進位。只有 Serial 背景 RX 可額外匯出 BIN。

請從標準輸出擷取單一完整的 UTF-8 JSON 物件，分開接收標準錯誤，搭配結束碼與必要欄位判斷。驗證也適用上述[標準輸出限制](#診斷-json)。

| 結束碼 | 意義 |
| --- | --- |
| 0 | 驗證通過，或流程、必要清理及匯出成功。仍須另查資料集品質。 |
| 1 | 驗證、準備、授權、流程、清理或匯出失敗。失敗優先於停止。 |
| 2 | 指令執行前的用法錯誤，不保證 JSON。 |
| 3 | 啟動前取消或流程已合作式停止，且無其他失敗。 |

- 驗證回傳 `valid`、`scope`（`template`、`simulation`、`live`）和字串陣列 `diagnostics`。Live 預覽成功時另含 `live.targets`、`live.confirmation_code`。SHA-256 核對碼涵蓋解析後的範本、引用的 EXE 路徑、綁定、識別、警告及按文件順序排列的 Send File 內容摘要。核對碼無法認證硬體。執行時先重新核對已儲存設定，再查詢能力及 Manifest。
- 執行回傳 `status`（`succeeded`、`failed`、`stopped`、`cancelled`）、`workflow_status`（`not_started`、`succeeded`、`failed`、`stopped`）、`mode` 及絕對路徑 `output_dir`（建立前為 null）。若只有匯出失敗，整體為 `failed`，`workflow_status` 仍為 `succeeded`，例如所有根步驟與背景指令完成後，提交前景資料列或自動收尾寫入背景 CSV 時出錯。若寫入失敗中斷執行中的步驟、迴圈或明確的 Worker OFF，流程狀態為 `failed`。請勿自動重跑。
- 啟動執行用 Worker 前，CLI 會在本次執行目錄測試預計匯出的各頁 CSV 或 `Results.xlsx`、Scopes 波形、中繼資料與截圖的完整路徑。前景串流 CSV 會直接開檔並寫入表頭。背景輸出則測試可能最長的檔名，擷取序號跨來源累計，分支取擷取次數較多的一邊，迴圈按次數上限計算，無上限迴圈保留計數器的最大位數。使用 `csv` 時，若前景頁面可能占用背景檔名，預檢也會計入避開同名所需的序號，例如 `-1`。路徑預檢失敗時回傳 1，錯誤階段為 `output`，`workflow_status=not_started`。串流初始化錯誤列為 `stream`。若後續分檔或同名序號使檔名過長，會縮短檔名前段，資料集 ID 維持不變。
- `pages[]` 列出 `name` 和 `committed_rows`。`backgrounds[]` 提供資料集 `id`、`background_id`、`tool`、`status`、`quality`、`rows` 和 `error`。`files[]` 提供相對路徑 `path`、寫出列數 `rows`（原生檔或無法確認時為 null）和 `complete`。CLI 在回報前會依寫入紀錄或 Scopes 交付時的檔案資訊，核對檔案身分與位元組數。遺失或遭替換的檔案不列入成果。遭截斷或追加內容的檔案標為部分成果，`rows` 為 null。Scopes 波形與中繼資料若有一檔核對失敗，另一檔也標為部分成果。上述情況會記錄 `export` 錯誤並回傳 1，保留原來的 `workflow_status`。部分成果可能只有表頭。串流僅保留計數，每個已提交列只寫一次。
- `cleanup[]` 記錄實例、工具、適用輸出、失敗及 `off` 狀態（`confirmed`、`unconfirmed`、`not_requested` 或 `simulated`）。Powers 確認 OFF 後，仍可能因無法核對儀器錯誤佇列而清理失敗，請同時檢查 `off` 和 `failure`。空陣列不代表設備已關閉。
- `errors[]` 逐項列出 `stage` 和 `message`。執行及收尾階段包括 `execution`（執行）、`stream`（串流寫入）、`cleanup`（清理）、`shutdown`（關閉 Worker）和 `export`（匯出）。無適用項目時回傳空陣列。背景 Worker 回報 Ready 後若準備失敗，且後續關閉也失敗，摘要會保留原始 `execution` 錯誤並另列 `shutdown`。
- CLI Live 在使用者的應用程式本機資料目錄取得獨占檔案鎖，持有到 Worker 關閉。Desktop Live、搜尋、識別與手動設備操作使用共用鎖。衝突立即失敗，鎖的位置不受設定檔及工作目錄影響。

## 全域選項

- **參數：** `--config <PATH>` 為上述指令可使用的全域選項；實際參數形式可用 `orchestrator-tool <command> --help` 查詢。
- **Registry：** 內建 Tool Registry 包含 `meters`、`powers`、`scopes`、`serial`、`wavegen`、`electronicload`，但列入 Registry 不表示每個工具都支援所有診斷或 Workflow Action。
- **語言：** 語言選項 `--lang` 僅供 `user-guide` 使用，預設 `en`，可指定 `zh-TW`。
- **設定檔：** 全域 `--config` 由診斷命令、`validate` 和 `run` 讀取，不是所有子命令都會使用。
- **Worker 診斷：** 目前 `worker-check` 只接受 `meters`、`powers`、`scopes`、`serial`、`wavegen` 與 `electronicload`。

## 設定檔

未提供 `--config` 時，診斷指令使用空的記憶體內設定，**不會**自動讀取 Desktop 的本機設定檔。若需檢查指定 EXE，請提供已存在的 TOML 檔：

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
scopes = "C:/Example/Scopes/scopes-tool.exe"
serial = "C:/Example/Serial/serial-tool.exe"
wavegen = "C:/Example/Wavegen/wavegen-tool.exe"
electronicload = "C:/Example/ElectronicLoad/electronicload-tool.exe"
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
| `scopes` | 是 | 是 |
| `serial` | 是 | 是 |
| `wavegen` | 是 | 是 |
| `electronicload` | 是 | 是 |

從發行套件目錄執行（先設定可用的 Meters EXE）：

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check meters
```

`worker-check` 需要已設定且可用的 EXE，執行有時間界線的 Worker Simulation 診斷；不支援的 Tool ID 或診斷失敗時會回傳失敗。Simulation 通過**不代表**實體硬體 Live 測試通過。診斷成功回傳 0，不支援的 Tool ID、Worker 失敗或設定錯誤回傳 1。

### Worker Check 階段

| 時限 | 適用範圍 |
| --- | --- |
| 10 秒啟動 | 取得相容 Manifest 後，等待 Worker 啟動／Ready 驗證。 |
| 10 秒操作 | Adapter 專屬操作時限；診斷可能包含多個操作。 |
| 5 秒關閉 | 取得操作結果後，有界 Worker 關閉嘗試。 |

這些是六個 Adapter 的診斷常數，不是使用者可設定的 Flag 或單一總耗時上限；Manifest Probe 等準備／清理也需時間。各檢查執行 Adapter 選定的 Simulation 操作、驗證結果並在操作失敗時嘗試關閉；非一般 Action 覆蓋或 Live 驗收。

- Meters 使用 Run-bound Single Measurement 設定。
- Powers 檢查 Simulation Worker Status 與關聯 Read-status Job，再關閉。
- Wavegen 以 Per-command Context 檢查 Identify／Status。
- Scopes 核對模擬模式與型號後，只查詢擷取設定。
- Serial 使用 UART 115200、loopback-v1 前景 Query，比對收發都是兩個位元組 4F 4B。讀取逾時即失敗。
- Electronic Load 檢查模擬設備操作與清理。
- HTTP ACK 不單獨證明 Job 完成，成功 Process Exit 不證明 Live 輸出安全。不要僅因終止證據缺失就再次送出請求。

## 診斷設定與探索細節

`doctor` 彙整已登錄 ID 的檔案可用性；`tools list` 顯示已配置來源與路徑；`tools inspect <TOOL_ID>` 於可用時另輸出 Manifest 身分／版本、Schema、Worker Protocol 版本及相容性。EXE 缺失是 not-probed，非探測失敗。實際探測使用已配置的路徑與 Manifest 輸出，非 Shell 搜尋或實體資源通訊。Wavegen／Electronic Load Adapter 另檢查所需整合命令及離線 Capability。

| 設定／選項 | 用途與邊界 |
| --- | --- |
| `--config <PATH>` | 可在指令前後指定 TOML 路徑。診斷指令預設使用空設定。 |
| `[tools]` | 支援 Tool ID 對應 EXE 路徑字串；未知 Key 拒絕。 |
| 絕對路徑 | 使用設定值（Windows 範例使用正斜線）。 |
| 相對路徑 | 由設定檔所在目錄解析，不是呼叫工作目錄。 |
| 檔案缺失／無效 | 診斷於載入設定時失敗，不使用隱含替代值。 |

Manifest Schema 2 與 Runtime HTTP／JSONL Schema 3、Job／Ready 證據及關閉責任見 [Common Worker v3 整合（英文）](../contracts/common-worker-v3-integration.md)。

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

`example validate --json` 提供結構化驗證診斷物件：`diagnostics` 中每個項目包含 `severity`（`error` 或 `warning`）、`code`、`location` 及 `message`。Tool JSON 的診斷項目則是字串。

## 自動化與整合

使用 Process Exit Code 判斷命令是否依定義完成，不以翻譯或顯示文字解析。診斷回傳 0 不代表所有 Tool 可用或相容。驗證 Example 時將 `example validate --json` 的結構化欄位與退出碼搭配使用；驗證失敗（含無法讀取來源）回傳 `valid: false` 與 `diagnostics`、Exit 1；Parser 用法錯誤發生於 Dispatch 前，不承諾此 JSON 格式。`example inspect` 輸出 Manifest JSON 加診斷，並非單一機器文件。

從 Windows 解壓發行版目錄對既有 Example 輸入執行 PowerShell：

```powershell
$result = .\orchestrator-tool.exe example validate demo-example --json
$code = $LASTEXITCODE
if ($code -eq 0) { $result | ConvertFrom-Json }
```

此例示範指令 Exit 處理；驗證非執行，不能證明工具／設備可用。無效 Example 請檢查 stderr 與已產生的診斷。CLI Help 與 Version 顯示目前 Parser／產品資訊。

## 驗證

從 Repository 根目錄，選擇相關 Package 或具名 Integration Test：

```sh
cargo test --locked -p orchestrator-tool-cli
cargo run --locked -p orchestrator-tool-cli -- example --help
```

依 [Testing Guidelines（英文）](../testing-guidelines.md)。一般 CLI 測試含 Fake Worker Fixture；實際外部 Tool Simulation、Windows Release 封裝及 Live 硬體為各自獨立的驗證證據。

## 疑難排解

| 現象 | 檢查 |
| --- | --- |
| 設定檔載入失敗 | 檢查明確路徑、TOML、已知 Tool ID 及相對路徑基準。 |
| 執行檔缺失／非檔案／未設定 | 使用 tools list 並修正所選設定的 [tools]。 |
| EXE 存在但無法啟動／探測錯誤 | 檢查檔案、權限、Manifest 身分／Schema 與 stderr。 |
| Manifest 不相容 | 檢查 Worker v3-only 與 Adapter 所需命令，不僅產品版本。 |
| 不支援 Worker Check | 請從 `tools list` 選用內建工具 ID。 |
| Worker Timeout | 分開查看啟動／操作／關閉診斷，重試前確認 Tool 狀態。 |
| Example／Strict 驗證失敗 | 檢查診斷、資源路徑、參照與 Normal／Strict 差異。 |
| 目的地存在／HTML 覆蓋被拒 | 使用新目的地或已記載允許的覆蓋；不得以 HTML 取代任意非 HTML。 |
| CLI 與 Desktop 不一致 | 比對指定的 TOML 與已儲存的設定。診斷時請明確傳入 --config。 |
