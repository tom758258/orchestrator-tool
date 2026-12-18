# Smoke check for the Example contract of the executable extracted from the
# Windows release ZIP. Uses only temporary files; no external Tool or hardware.
[CmdletBinding()]
param([Parameter(Mandatory = $true)][string]$Executable)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Invoke-ExampleChecked {
    param([string[]]$Arguments)
    $output = @(& $Executable @Arguments)
    if ($LASTEXITCODE -ne 0) {
        throw "example $($Arguments -join ' ') failed (exit $LASTEXITCODE)."
    }
    return ($output -join [Environment]::NewLine).Trim()
}

$root = Join-Path ([IO.Path]::GetTempPath()) ("orchestrator-example-" + [guid]::NewGuid().ToString('N'))
try {
    New-Item -ItemType Directory -Path $root -Force | Out-Null
    $source = Join-Path $root 'release-smoke'
    $archive = Join-Path $root 'release-smoke.example'
    $null = Invoke-ExampleChecked @(
        'example', 'init', $source, '--id', 'release-smoke', '--title', 'Release Smoke')

    $report = (Invoke-ExampleChecked @(
        'example', 'validate', $source, '--strict', '--json')) | ConvertFrom-Json
    if ($report.valid -ne $true) { throw 'Initialized Example did not validate as strict.' }

    $null = Invoke-ExampleChecked @('example', 'pack', $source, $archive, '--strict')
    if (-not (Test-Path -LiteralPath $archive -PathType Leaf) -or
        (Get-Item -LiteralPath $archive).Length -eq 0) {
        throw 'Packed Example archive is missing or empty.'
    }

    $report = (Invoke-ExampleChecked @(
        'example', 'validate', $archive, '--strict', '--json')) | ConvertFrom-Json
    if ($report.valid -ne $true) { throw 'Packed Example did not validate as strict.' }

    Write-Host 'Release Example smoke checks passed.'
} finally {
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
    }
}
