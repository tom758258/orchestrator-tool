# Shared Windows release package creation and verification.
Set-StrictMode -Version Latest
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Get-OrchestratorWorkspaceVersion {
    param([string]$RepoRoot)
    # Read the declaration independently of member overrides. Python 3.12's
    # tomllib lacks TOML 1.1 support, so use the pinned release parser.
    $readVersion = @'
import sys, tomli
from pathlib import Path
manifest = tomli.loads(Path(sys.argv[1]).read_text(encoding='utf-8-sig'))
version = manifest.get('workspace', {}).get('package', {}).get('version')
if isinstance(version, str):
    print(version)
'@
    $version = & python -c $readVersion (Join-Path $RepoRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw "Unable to read Cargo.toml with tomli (scripts/requirements-release.txt)." }
    if ([string]::IsNullOrWhiteSpace($version)) { throw "Missing workspace package version." }
    return $version
}

function Get-OrchestratorReleasePayload {
    param([string]$RepoRoot)
    $dist = Join-Path $RepoRoot 'dist/windows-x64'
    $payload = [ordered]@{}
    foreach ($name in @(
        'orchestrator-tool.exe', 'Orchestrator Tool.exe', 'LICENSE',
        'THIRD_PARTY_NOTICES.txt', 'licenses/THIRD_PARTY_LICENSES.txt',
        'licenses/MPL-2.0.txt', 'licenses/echarts-6.1.0/LICENSE',
        'licenses/echarts-6.1.0/NOTICE', 'licenses/echarts-6.1.0/licenses/LICENSE-d3',
        'licenses/rolldown-1.2.5/LICENSE-modulepreload-polyfill'
    )) {
        $payload[$name] = Join-Path $dist $name
    }
    return $payload
}

function New-OrchestratorReleasePackage {
    param([string]$RepoRoot, [string]$CandidateDir, [string]$Version)
    $bundleName = "orchestrator-tool-$Version"
    $bundleDir = Join-Path $CandidateDir $bundleName
    $zipName = "$bundleName-windows-x64.zip"
    $zipPath = Join-Path $CandidateDir $zipName
    if (@(Get-ChildItem -LiteralPath $CandidateDir -Force).Count -ne 0) {
        throw "Release candidate directory must be empty."
    }
    $packageError = $null
    try {
        $payload = Get-OrchestratorReleasePayload -RepoRoot $RepoRoot
        foreach ($name in $payload.Keys) {
            $destination = Join-Path $bundleDir $name
            New-Item -ItemType Directory -Path (Split-Path -Parent $destination) -Force -ErrorAction Stop | Out-Null
            Copy-Item -LiteralPath $payload[$name] -Destination $destination -ErrorAction Stop
        }
        [IO.Compression.ZipFile]::CreateFromDirectory(
            $bundleDir, $zipPath, [IO.Compression.CompressionLevel]::Optimal, $true)
    } catch {
        $packageError = $_
        throw
    } finally {
        try {
            if (Test-Path -LiteralPath $bundleDir -ErrorAction Stop) {
                Remove-Item -LiteralPath $bundleDir -Recurse -Force -ErrorAction Stop
            }
        } catch {
            if ($null -eq $packageError) { throw }
            throw "$($packageError.Exception.Message) Bundle cleanup also failed: $($_.Exception.Message)"
        }
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
    [IO.File]::WriteAllLines(
        (Join-Path $CandidateDir 'checksums.txt'), [string[]]@("$hash  $zipName"),
        [System.Text.UTF8Encoding]::new($false))
}

function Assert-OrchestratorReleaseX64Executable {
    param([string]$Path)
    $name = Split-Path -Leaf $Path
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        # The DOS header stores the PE offset at 0x3c. The Machine field follows the PE signature.
        if ($reader.BaseStream.Length -lt 64 -or $reader.ReadUInt16() -ne 0x5a4d) {
            throw "Invalid Windows PE header: $name"
        }
        $reader.BaseStream.Position = 0x3c
        $peOffset = $reader.ReadInt32()
        if ($peOffset -lt 64 -or $peOffset -gt ($reader.BaseStream.Length - 6)) {
            throw "Invalid Windows PE header: $name"
        }
        $reader.BaseStream.Position = $peOffset
        if ($reader.ReadUInt32() -ne 0x00004550) { throw "Invalid Windows PE header: $name" }
        $machine = $reader.ReadUInt16()
        if ($machine -ne 0x8664) {
            throw ('Expected a Windows x64 EXE: {0} (PE Machine 0x{1:X4})' -f $name, $machine)
        }
    } finally {
        $reader.Dispose()
    }
}

function Assert-OrchestratorReleasePackage {
    param([string]$RepoRoot, [string]$CandidateDir, [string]$Version)
    $bundleName = "orchestrator-tool-$Version"
    $zipName = "$bundleName-windows-x64.zip"
    $zipPath = Join-Path $CandidateDir $zipName
    $checksumPath = Join-Path $CandidateDir 'checksums.txt'
    $entries = @(Get-ChildItem -LiteralPath $CandidateDir -Force)
    $expected = @($zipName, 'checksums.txt')
    if ($entries.Count -ne $expected.Count -or
        @($entries | Where-Object { $_.PSIsContainer -or $_.Name -cnotin $expected -or $_.Length -eq 0 }).Count -ne 0) {
        throw "Release candidate must contain exactly the Windows ZIP and checksums.txt."
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
    $lines = @(Get-Content -LiteralPath $checksumPath)
    if ($lines.Count -ne 1 -or $lines[0] -cne "$hash  $zipName") {
        throw "Windows ZIP checksum mismatch."
    }

    $payload = Get-OrchestratorReleasePayload -RepoRoot $RepoRoot
    # The payload hashes below also require the packaged EXEs to match these checked files.
    foreach ($name in @('orchestrator-tool.exe', 'Orchestrator Tool.exe')) {
        Assert-OrchestratorReleaseX64Executable -Path $payload[$name]
    }
    $expectedFiles = @($payload.Keys | ForEach-Object { "$bundleName/$_" })
    $allowedDirectories = @("$bundleName/", "$bundleName/licenses/",
        "$bundleName/licenses/echarts-6.1.0/", "$bundleName/licenses/echarts-6.1.0/licenses/",
        "$bundleName/licenses/rolldown-1.2.5/")
    $seen = @()
    $files = @()
    $archive = [IO.Compression.ZipFile]::OpenRead($zipPath)
    try {
        foreach ($entry in $archive.Entries) {
            $name = $entry.FullName.Replace('\', '/')
            if ($seen -ccontains $name) { throw "Duplicate ZIP entry: $name" }
            $seen += $name
            if ($name -cin $allowedDirectories -and $entry.Length -eq 0) { continue }
            if ($name -cnotin $expectedFiles -or $entry.Length -eq 0) {
                throw "Unexpected or empty ZIP entry: $name"
            }
            $relative = $name.Substring($bundleName.Length + 1)
            $sourceHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $payload[$relative]).Hash
            $stream = $entry.Open()
            try {
                $entryHash = (Get-FileHash -Algorithm SHA256 -InputStream $stream).Hash
            } finally {
                $stream.Dispose()
            }
            if ($entryHash -cne $sourceHash) { throw "ZIP payload mismatch: $name" }
            $files += $name
        }
        if ($files.Count -ne $expectedFiles.Count) { throw "Incomplete Windows ZIP payload." }
    } finally {
        $archive.Dispose()
    }
}

function Get-OrchestratorReleaseArtifactHashes {
    param([string]$CandidateDir, [string]$Version)
    $zipPath = Join-Path $CandidateDir "orchestrator-tool-$Version-windows-x64.zip"
    $checksumPath = Join-Path $CandidateDir 'checksums.txt'
    return [pscustomobject]@{
        zip_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
        checksums_sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $checksumPath).Hash.ToLowerInvariant()
    }
}

function Assert-OrchestratorReleaseArtifactHashes {
    param([string]$CandidateDir, [string]$Version, [pscustomobject]$Expected)
    $actual = Get-OrchestratorReleaseArtifactHashes -CandidateDir $CandidateDir -Version $Version
    if ($actual.zip_sha256 -cne $Expected.zip_sha256) { throw 'Release ZIP SHA-256 mismatch.' }
    if ($actual.checksums_sha256 -cne $Expected.checksums_sha256) { throw 'Release checksums.txt SHA-256 mismatch.' }
}

function Assert-OrchestratorReleaseCandidateUnchanged {
    param([string]$RepoRoot, [string]$CandidateDir, [string]$Version, [pscustomobject]$ExpectedHashes)
    Assert-OrchestratorReleaseArtifactHashes -CandidateDir $CandidateDir -Version $Version -Expected $ExpectedHashes
    Assert-OrchestratorReleasePackage -RepoRoot $RepoRoot -CandidateDir $CandidateDir -Version $Version
}
