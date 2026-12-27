# Orchestrator Tool Desktop 使用者指南

本指南從第一次使用開始，介紹如何準備外部工具、建立範本與工作流程、執行測試，以及查看和匯出結果。不需要先了解程式內部架構。

<!-- help-navigation -->

## 選擇操作介面

Windows 發行包提供兩個使用者操作入口：

| 程式 | 用途 |
| --- | --- |
| `orchestrator-tool.exe` | CLI 可診斷工具、驗證與執行已儲存的範本，並匯出結果。 |
| `Orchestrator Tool.exe` | Desktop：建立及執行 Workflow、查看與匯出結果。 |

- Desktop：直接開啟 `Orchestrator Tool.exe`，不需要先啟動 CLI。按右上角 **使用說明（Help）** 開啟離線指南。
- 若 Live 顯示忙碌，請等同帳號的 CLI Live 執行完成並關閉工具，再重試執行、搜尋、識別或手動設備操作。仍可編輯範本、驗證或模擬。舊版及獨立工具可能不受此保護。
- CLI 說明：在 Windows PowerShell 執行 `.\orchestrator-tool.exe user-guide --lang zh-TW`。
- Windows 建置將兩個 EXE 放在 `dist/windows-x64/`；外部工具 EXE 須另外安裝。

## 使用指南章節

建議新手依序閱讀「第一次使用」，完成一次模擬後再查閱進階功能。

### 第一次使用

- [快速開始](guide/getting-started.zh-TW.md)
- [設定外部工具](guide/external-tools.zh-TW.md)
- [工具設定與實例](guide/tool-setup.zh-TW.md)，含模擬型號選擇、收合時的設定警告、手動讀取錯誤佇列及模擬 Powers 保護清除
- [工作流程編輯器](guide/workflow-editor.zh-TW.md)：選取、拖曳、長按指定貼上位置及模擬 Wavegen 通道驗證
- [模擬與真實硬體執行](guide/execution.zh-TW.md)，含 Meters 無限模擬

### 基本操作與步驟參考

- [輸入值與資料流](steps/input-values.zh-TW.md)
- [工作流程步驟](steps/workflow.zh-TW.md)，含 String Process、Byte Process 固定字串編輯及 Array Process
- [Meters 步驟](steps/meters.zh-TW.md)
- [Powers 步驟](steps/powers.zh-TW.md)
- [Scopes 步驟](steps/scopes.zh-TW.md)，包含擷取檔案遺失與空檔檢查
- [Serial 步驟](steps/serial.zh-TW.md)
- [Wavegen 步驟](steps/wavegen.zh-TW.md)說明波形與分組輸出設定、適用的讀回欄位及輸出檢查。
- [Electronic Load 步驟](steps/electronicload.zh-TW.md)

### 進階擷取

- [背景擷取與 CSV](guide/background-streaming.zh-TW.md)，包含 Worker 啟動與關閉錯誤
- [前景／背景互動步驟](steps/background.zh-TW.md)，含選用 Data Buffer

### 結果、範本與疑難排解

- [執行結果](guide/results.zh-TW.md)
- [圖表](guide/charts.zh-TW.md)
- [輸出資料與匯出](guide/results-and-export.zh-TW.md)
- [範本與偏好設定](guide/templates-and-settings.zh-TW.md)，包含未儲存範本保護、三欄範例庫（右上角與停駐閱讀器兩個入口）、含三種閱讀寬度的閱讀設定與跨來源搜尋、單一儀器與多儀器整合內建範例及工具／分類／難度交集篩選、切換內建語言（清除分類與清單選取，保留搜尋及仍可用的工具／難度篩選，使用中的範例保持開啟）、只載入範本、關閉範例（保留工作流程；若使用封裝內的執行檔案，可選擇儲存並保留、關閉並捨棄或取消）、匯出 HTML、文件語言、工作流程與圖表引用（含教學標題與步驟摘要），以及開啟範例時預設啟用、會定位到有效引用的自動跟隨
- [開發與自動化](guide/development-and-automation.zh-TW.md)
- [常見問題與安全](guide/troubleshooting.zh-TW.md)

結果及收尾回饋請參閱[結果](guide/results.zh-TW.md)、[背景串流](guide/background-streaming.zh-TW.md)與 [Powers](steps/powers.zh-TW.md)。
