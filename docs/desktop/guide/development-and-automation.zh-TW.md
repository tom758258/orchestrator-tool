# 開發與自動化

<!-- help-source -->

## 取得同版文件

在隨附 CLI 所在目錄開啟 PowerShell。選擇可寫入的父目錄和全新的目錄名稱。不需要瀏覽器、網路或儀器。Linux 請將執行檔改為 `./orchestrator-tool`。

```powershell
.\orchestrator-tool.exe docs export --help
.\orchestrator-tool.exe docs export .\kit
```

開啟 `kit/README.md` 和 `kit/docs/agent-guide.md`。若匯出失敗，保留現有資料，查看錯誤後換新路徑重試。即使是空目錄也不會覆寫。

- `kit/docs/contracts/template-schema.md` 的 Tool fields 和 Workflow steps 列出 meters、powers、scopes、serial、wavegen、electronicload 的設定、動作、結果與步驟格式。
- 在 `kit/examples/README.md` 找出範本及可封裝的單一語版。教材規則見 `kit/docs/contracts/example-package.md`，兩份 Example Schema 在同目錄的 `schemas/`。
- `kit/docs/cli/README.zh-TW.md` 說明結束碼和 JSON 摘要。離線說明也可用 `orchestrator-tool user-guide --lang zh-TW` 開啟。

## 驗證範本與教材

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
