# Orchestrator Tool CLI 使用者指南

CLI 用於診斷 Orchestrator 環境及已設定的外部工具 EXE。Workflow 編輯與 Simulation／Live Workflow 執行由 Desktop 負責，不是 CLI 功能。

## 選擇操作介面

Windows 發行版包含兩個 EXE：

| 程式 | 用途 |
| --- | --- |
| `orchestrator-tool.exe` | CLI：外部工具設定、Manifest、Worker 診斷。 |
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
| tools list | 列出工具及設定路徑 |
| tools inspect | 檢查工具識別資訊與相容性 |
| tools worker-check | 支援工具的模擬診斷（Meters、Powers、Wavegen、Electronic Load） |

## 2. 指定工具 EXE

| 工具 | 選擇的執行檔 |
| --- | --- |
| Meters | meters-tool.exe |
| Powers | powers-tool.exe |
| Scopes | scopes-tool.exe |
| Serial | serial-tool.exe |
| Wavegen | wavegen-tool.exe |
| Electronic Load | electronicload-tool.exe |

選擇 CLI／Worker，而不是名稱含空格的 Desktop EXE、WebUI Launcher 或私用 Host。Meters、Powers、Scopes 的 onedir 發行包請完整解壓縮並保留 EXE 旁的 `_internal` 及其他檔案。Serial 的 Windows 發行包則提供兩個獨立 EXE。請選擇外部 Wavegen 工具安裝的 CLI。執行 `tools inspect wavegen` 核對命令表及離線能力。Worker Check 使用模擬 33512B 的識別與通道狀態。

沒有 `--config` 時，CLI 使用空設定。若要檢查已安裝工具，可以建立 `orchestrator.toml`，例如：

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

CLI 不會自動繼承 Desktop 已保存的 EXE 路徑。缺少或尚未設定 EXE 時會回報其狀態，但 `doctor` 和 `tools list` 仍可能成功結束。

## 3. 檢查單一工具

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools inspect meters
```

如果 EXE 可用，指令會執行 Manifest 探測並顯示 Worker 相容性資訊；不可用時則顯示 `not-probed`。Inspect EXE 不等於實體硬體 Live 測試。

## 4. 檢查支援的 Worker

```powershell
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check meters
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check powers
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check electronicload
.\orchestrator-tool.exe --config .\orchestrator.toml tools worker-check wavegen
```

上述指令會啟動所設定的外部工具 EXE，執行有時間界線的 Worker Simulation 診斷，因此必須先安裝並設定對應工具。目前 `worker-check` **不支援** Scopes 或 Serial。Simulation 通過不可視為已完成實體設備驗證。

## 5. 常見問題與限制

| 現象 | 檢查方式 |
| --- | --- |
| `not-configured` | 用 `--config` 指定含 `[tools]` 的 TOML；CLI 不會自動讀取 Desktop 設定 |
| `missing` 或 `not-file` | 修正 EXE 路徑，確認指向一般檔案 |
| Manifest `not-probed` | EXE 不可用，先處理其狀態再檢查 Manifest |
| Manifest 或 Worker 檢查失敗 | 確認外部工具可執行，且 Manifest／Worker 行為符合支援的 Contract |
| `worker check is not supported` | 僅接受 `meters`、`powers`、`wavegen` 與 `electronicload` |
| 設定或 Tool ID 錯誤 | 檢查 TOML 語法、已註冊 ID 與指令拼字 |

CLI 沒有 `run` 或視覺化 Workflow Editor。完整語法與結束狀態請參閱 CLI README 及 `--help`。

## 6. 準備 Example 封裝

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

Normal 驗證會警告已刪除的教學引用；`--strict` 拒絕這些引用。必要素材缺失、非法結構及不安全封裝在兩種模式都會失敗。僅 `example validate` 支援 `--json`。合法封裝不代表 Simulation 或 Live 通過。Pack 預設需要新目的檔，僅明確加上 `--overwrite` 才覆蓋；unpack 與 extract-template 須使用新目的位置。匯出 Template 的資源會放在新 JSON 旁獨立的永久資料夾，不依賴暫存工作區。

HTML 匯出可將原始資料夾或封裝轉成單一離線閱讀文件，包含可見內容、內嵌繪圖與圖片。文件會列出附件在封裝內的相對路徑，不會內嵌執行檔案。請將 HTML 存在來源資料夾外，並選擇與來源封裝不同的路徑。`--overwrite` 僅用於取代既有 HTML 檔案；若目的地是範例封裝或其他非 HTML 檔案（包括 XML、SVG 與只有註解的檔案），匯出會拒絕並保留原檔。
