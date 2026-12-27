# Orchestrator Tool CLI 使用者指南

使用 CLI 診斷工具、驗證與執行已儲存的範本，並匯出結果。需要編輯流程時請開啟 Desktop。

## 選擇操作介面

Windows 發行版包含兩個 EXE：

| 程式 | 用途 |
| --- | --- |
| `orchestrator-tool.exe` | 使用 CLI 診斷工具、驗證與執行已儲存的範本。 |
| `Orchestrator Tool.exe` | Desktop：Workflow 編輯、Simulation／Live 執行及結果匯出。 |

本指南介紹 CLI；Desktop 的操作說明由 `Orchestrator Tool.exe` 右上角 **Help** 開啟。

## 開啟離線使用指南

```powershell
.\orchestrator-tool.exe user-guide
.\orchestrator-tool.exe user-guide --lang en
.\orchestrator-tool.exe user-guide --lang zh-TW
```

預設英文；指南隨 EXE 提供、由系統預設瀏覽器離線開啟，不需 Desktop 或儀器。

## 1. 開啟 CLI

在 Windows Release 的 `orchestrator-tool.exe` 所在資料夾開啟 PowerShell：

```powershell
.\orchestrator-tool.exe --help
.\orchestrator-tool.exe --version
.\orchestrator-tool.exe doctor
.\orchestrator-tool.exe tools list
```

如果 EXE 已加入 `PATH`，可省略 `.\`，直接使用 `orchestrator-tool`。在開發專案根目錄也可使用 `cargo run --locked -- <arguments>`。

`doctor` 彙整外部 EXE 的可用性；`tools list` 顯示各註冊工具的狀態與路徑。這兩個指令都不會啟動 Workflow，也不代表已驗證實體儀器通訊。

### 常用指令

| 指令 | 用途 |
| --- | --- |
| --help / --version | 查閱語法及版本 |
| doctor | 環境及外部執行檔狀態 |
| docs export | 匯出離線開發文件及官方範例 |
| tools list | 列出工具及設定路徑 |
| tools inspect | 檢查工具識別資訊與相容性 |
| tools worker-check | 支援工具的模擬診斷（Meters、Powers、Scopes、Serial、Wavegen、Electronic Load） |
| validate | 驗證已儲存的範本，不啟動外部程式 |
| run | 以 Simulation 或 Live 執行已儲存的範本並匯出結果 |

## 2. 執行已儲存的範本

先在 Desktop 將範本另存為獨立 JSON 檔，儲存要使用的工具路徑與 Live 資源。若使用範例封裝，先依下方說明用 `example extract-template` 提取範本。CLI 只讀取檔案，保留原始內容。未儲存的草稿與上次結果留在 Desktop。CLI 可讀取含圖表定義的範本，但不繪圖。

```powershell
.\orchestrator-tool.exe validate .\test.json
.\orchestrator-tool.exe validate .\test.json --mode simulation --json
.\orchestrator-tool.exe run .\test.json --mode simulation
.\orchestrator-tool.exe run .\test.json --mode simulation --format xlsx --output-dir .\Results --json
.\orchestrator-tool.exe --config .\lab.toml run .\test.json --mode simulation --format stream-csv
```

- `validate` 只驗證範本，不啟動外部程式。模擬驗證另檢查 Wavegen 通道與 Serial Send File 依賴。Live 驗證檢查本機檔案與已儲存的目標。執行時會重新驗證並檢查必要工具，必須指定 `--mode simulation` 或 `--mode live`。
- 執行時預設讀取 Desktop 儲存的設定。Live 驗證僅在範本引用工具時才讀取預設設定。缺少預設檔仍可執行不使用工具的流程。若設定損壞，請在 Desktop 修正。指定 `--config` 後只使用該檔。範本、設定檔與輸出位置的相對路徑從呼叫目錄起算，EXE 相對路徑從 TOML 所在目錄起算。Serial Send File 須使用本機絕對檔案路徑。
- 每次執行在 `Results` 或指定的 `--output-dir` 下建立新資料夾。預設 `csv` 每個前景頁面一檔，`xlsx` 將各頁放入同一活頁簿。背景依資料集分檔。`stream-csv` 在執行中寫入 CSV。有 Serial 背景 RX 時，可加 `--serial-bin` 匯出原始位元組。Scopes 波形與截圖保留原生格式。波形 CSV、Metadata 檔或截圖若遺失或為空檔，該步驟會失敗。
- 在 Linux 上，範本名稱過長時，系統會縮短自動產生的串流資料夾名稱，以符合位元組上限。範本與頁面名稱維持原樣。
- 啟動執行用 Worker 前，CLI 會檢查前景、背景與 Scopes 的預計輸出路徑。前景與背景 CSV 同名時，背景檔名會加上序號，檢查時也會預留這段空間。路徑過長時，請改用較短的輸出資料夾路徑。若背景檔名過長，請縮短背景 ID，預留擷取序號的空間。實際檔名請以最終摘要為準。
- 請等最終摘要出現後再移動或編輯成果檔案。檔案若遺失、遭替換或大小改變，CLI 會回報匯出失敗。
- 按 Ctrl+C 請求停止，等待設備清理及最終摘要。請核對檔案、已提交列數與資料集品質。即使 Powers 已確認 OFF，仍可能發生清理錯誤，請先檢查錯誤訊息。停止或失敗後可能仍有部分結果。若流程已完成，但匯出或自動收尾寫入背景 CSV 失敗，請保留成果並檢查目的地。切勿自動重跑 Live。

### 執行 Live 前先核對

```powershell
.\orchestrator-tool.exe validate .\test.json --mode live
.\orchestrator-tool.exe run .\test.json --mode live --output-dir .\Results
```

逐一確認目標、後端、已儲存的識別、警告與接線。在終端輸入 `YES` 同意，直接按 Enter 取消。自動化時，先由操作者另行審閱流程及 Live 驗證內容，再用 `--confirm-live` 提交已核准的核對碼。切勿讓腳本即時產生新碼並自行核准。流程、引用目標、工具路徑或 Send File 內容變更後須重新審閱。核對碼無法驗證實體設備，也無法防止之後有人更換檔案。

```powershell
$result = .\orchestrator-tool.exe run .\test.json --mode live --confirm-live $approvedCode --json
$exitCode = $LASTEXITCODE
$result | ConvertFrom-Json
```

請持續分開讀取標準輸出與標準錯誤。Live 提示會寫到標準錯誤。步驟結束時，CLI 也會在標準錯誤顯示已結束的步驟數與已提交的列數，更新間隔至少 250 毫秒。單一步驟執行較久時，期間可能沒有更新。若標準錯誤來不及讀取，CLI 可能略過部分進度、Show Message 文字與 Worker 診斷，讓停止與安全收尾能繼續執行。請核對標準輸出的最終摘要及結束碼。若摘要寫入失敗，CLI 會以失敗結束。重跑 Live 前請先確認設備狀態及執行成果。

若 Live 顯示忙碌，請等待其他 CLI 執行或 Desktop 設備操作結束。同一帳號下採用此保護的版本即使指定不同工具或設定檔也會互斥。請自行確認其他帳號、舊版及獨立工具未占用設備。這段期間仍可模擬及驗證。

## 3. 指定工具 EXE

| 工具 | 選擇的執行檔 |
| --- | --- |
| Meters | meters-tool.exe |
| Powers | powers-tool.exe |
| Scopes | scopes-tool.exe |
| Serial | serial-tool.exe |
| Wavegen | wavegen-tool.exe |
| Electronic Load | electronicload-tool.exe |

選擇 CLI／Worker，而不是名稱含空格的 Desktop EXE、WebUI Launcher 或私用 Host。Meters、Powers、Scopes 的 onedir 發行包請完整解壓縮並保留 EXE 旁的 `_internal` 及其他檔案。Serial 的 Windows 發行包則提供兩個獨立 EXE。請選擇外部 Wavegen 工具安裝的 CLI。執行 `tools inspect wavegen` 核對命令表及離線能力。Worker Check 使用模擬 33512B 的識別與通道狀態。

沒有 `--config` 時，診斷指令使用空設定。若要檢查已安裝工具，可以建立 `orchestrator.toml`，例如：

```toml
[tools]
meters = "C:/Example/Meters/meters-tool.exe"
powers = "C:/Example/Powers/powers-tool.exe"
```

請將路徑改為實際安裝位置，再執行：

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml doctor
.\orchestrator-tool.exe --config .\orchestrator.toml tools list
```

診斷指令不會自動繼承 Desktop 已保存的 EXE 路徑。缺少或尚未設定 EXE 時會回報其狀態，但 `doctor` 和 `tools list` 仍可能成功結束。

## 4. 檢查單一工具

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools inspect meters
```

如果 EXE 可用，指令會執行 Manifest 探測並顯示 Worker 相容性資訊；不可用時則顯示 `not-probed`。Inspect EXE 不等於實體硬體 Live 測試。

## 5. 檢查支援的 Worker

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check meters
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check powers
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check electronicload
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check wavegen
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check scopes
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check serial
```

上述指令會啟動所設定的外部工具 EXE，執行有時間界線的 Worker Simulation 診斷，因此必須先安裝並設定對應工具。Scopes 只查詢擷取設定，Serial 用前景 loopback-v1 比對 OK 的收發位元組。兩者都須確認工作成功與正常關閉。完整流程另用 `run` 驗證。Simulation 通過不可視為已完成實體設備驗證。

### 依範本檢查工具

若 lab.json 引用 Serial，請使用同一份 tools.toml，逐步核對結果。

```powershell
.\orchestrator-tool.exe validate lab.json --mode simulation --json
.\orchestrator-tool.exe --config tools.toml tools list --json
.\orchestrator-tool.exe --config tools.toml doctor --json
.\orchestrator-tool.exe --config tools.toml tools inspect serial --json
.\orchestrator-tool.exe --config tools.toml tools worker-check serial --json
```

分開擷取標準輸出、標準錯誤與結束碼。CLI 偵測到標準輸出預檢、寫入或 flush 失敗時會回傳 1。在 Linux 上，若啟動前標準輸出已關閉，Rust 可能用 `/dev/null` 補上。與主動重新導向到 `/dev/null` 一樣，可能收到結束碼 0 卻沒有 JSON。只有結束碼為 0、收到單一完整 JSON 物件且必要狀態欄位均符合成功條件，才可繼續。輸出缺失或不完整時無法確認結果，請勿自動重試。

要求驗證成功且 `referenced_tools` 為陣列。`[]` 表示沒有引用，null 或缺欄時請停止。只檢查引用的 ID。doctor 提供概覽，結束碼 0 仍可能不相容。每步都要回傳 0，並確認 `available`、`manifest_status="success"`、`compatible=true` 和 `passed=true`。Simulation 通過不代表 Live 安全或已授權。

## 6. 常見問題與限制

| 現象 | 檢查方式 |
| --- | --- |
| `not-configured` | 用 `--config` 指定含 `[tools]` 的 TOML；診斷指令不會自動讀取 Desktop 設定 |
| `missing` 或 `not-file` | 修正 EXE 路徑，確認指向一般檔案 |
| Manifest `not-probed` | EXE 不可用，先處理其狀態再檢查 Manifest |
| Manifest 或 Worker 檢查失敗 | 確認外部工具可執行，且 Manifest／Worker 行為符合支援的 Contract |
| `worker check is not supported` | 僅接受 `meters`、`powers`、`scopes`、`serial`、`wavegen` 與 `electronicload` |
| 設定或 Tool ID 錯誤 | 檢查 TOML 語法、已註冊 ID 與指令拼字 |

完整語法與結束狀態請參閱 CLI README 及 `--help`。

## 7. 準備 Example 封裝

下列工程指令可建立及驗證 Example 原始資料夾與可攜式 `.example` 封裝，不會執行 Workflow 或啟動 Tool。

```powershell
orchestrator-tool example init .\demo --id demo --title "Demo"
orchestrator-tool example validate .\demo --strict --json
orchestrator-tool example pack .\demo .\demo.example --strict
orchestrator-tool example inspect .\demo.example
orchestrator-tool example unpack .\demo.example .\unpacked
orchestrator-tool example extract-template .\demo.example .\template.json
orchestrator-tool example export-html .\demo.example .\demo.html
```

依 Example 契約編輯原始 JSON。`init` 可加上 `--template <PATH>` 從既有獨立 Template 開始。若找到 Serial Send File 依賴，指令會列出來源，須明確加上 `--import-resources` 才複製。Example 保存自己的檔案快照，原始檔案的變更不會自動更新快照。

Normal 驗證會警告已刪除的教學引用；`--strict` 拒絕這些引用。必要素材缺失、非法結構及不安全封裝在兩種模式都會失敗。Example 指令中僅 `example validate` 支援 `--json`。合法封裝不代表 Simulation 或 Live 通過。Pack 預設需要新目的檔，僅明確加上 `--overwrite` 才覆蓋；unpack 與 extract-template 須使用新目的位置。匯出 Template 的資源會放在新 JSON 旁獨立的永久資料夾，不依賴暫存工作區。

HTML 匯出可將原始資料夾或封裝轉成單一離線閱讀文件，包含可見內容、內嵌繪圖與圖片。文件會列出附件在封裝內的相對路徑，不會內嵌執行檔案。請將 HTML 存在來源資料夾外，並選擇與來源封裝不同的路徑。`--overwrite` 僅用於取代既有 HTML 檔案；若目的地是範例封裝或其他非 HTML 檔案（包括 XML、SVG 與只有註解的檔案），匯出會拒絕並保留原檔。

## 8. 開發與自動化

### 取得同版文件

在隨附 CLI 所在目錄開啟 PowerShell。選擇可寫入的父目錄和全新的目錄名稱。不需要瀏覽器、網路或儀器。Linux 請將執行檔改為 `./orchestrator-tool`。

```powershell
.\orchestrator-tool.exe docs export --help
.\orchestrator-tool.exe docs export .\kit
```

開啟 `kit/README.md` 和 `kit/docs/agent-guide.md`。若匯出失敗，保留現有資料，查看錯誤後換新路徑重試。即使是空目錄也不會覆寫。

- `kit/docs/contracts/template-schema.md` 的 Tool fields 和 Workflow steps 列出 meters、powers、scopes、serial、wavegen、electronicload 的設定、動作、結果與步驟格式。
- 在 `kit/examples/README.md` 找出範本及可封裝的單一語版。教材規則見 `kit/docs/contracts/example-package.md`，兩份 Example Schema 在同目錄的 `schemas/`。
- `kit/docs/cli/README.zh-TW.md` 說明結束碼和 JSON 摘要。離線說明也可用 `orchestrator-tool user-guide --lang zh-TW` 開啟。

### 驗證範本與教材

先複製 Serial 回送範本，再檢查繁中教材並封裝。需要修改教材時，請另複製整個語版目錄。

```powershell
Copy-Item .\kit\examples\templates\serial-01-text-loopback\template.json .\lab.json
.\orchestrator-tool.exe validate .\lab.json --json
.\orchestrator-tool.exe validate .\lab.json --mode simulation --json
$lesson = ".\kit\examples\packages\serial-01-text-loopback\zh-TW"
.\orchestrator-tool.exe example validate $lesson --strict --json
.\orchestrator-tool.exe example pack $lesson .\lab.example --strict
.\orchestrator-tool.exe example validate .\lab.example --strict --json
```

每步確認結束碼為 0，驗證摘要的 `valid` 為 true。備妥 Serial 工具和本機 TOML 後，再用 Simulation 檢查實際回送和匯出檔。不要自行授權 Live。

```powershell
.\orchestrator-tool.exe --config .\tools.toml tools worker-check serial
.\orchestrator-tool.exe --config .\tools.toml run .\lab.json --mode simulation --output-dir Results --json
```
