# Hardware-free packaging contract smoke check; no real EXEs or full build.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'release-package.ps1')

function Write-ExecutableFixture {
    param([string]$Path, [uint16]$Machine = 0x8664)
    # A DOS header with a PE signature at offset 64, followed by the COFF Machine field.
    $header = [byte[]]::new(70)
    $header[0] = 0x4d
    $header[1] = 0x5a
    $header[0x3c] = 64
    $header[64] = 0x50
    $header[65] = 0x45
    [BitConverter]::GetBytes($Machine).CopyTo($header, 68)
    $label = [Text.Encoding]::UTF8.GetBytes((Split-Path -Leaf $Path))
    [IO.File]::WriteAllBytes($Path, ($header + $label))
}

$root = Join-Path ([IO.Path]::GetTempPath()) ("orchestrator-package-" + [guid]::NewGuid().ToString('N'))
try {
    $candidate = Join-Path $root 'candidate'
    New-Item -ItemType Directory -Path $candidate -Force | Out-Null
    $version = '1.2.3'
    $manifest = @'
[workspace.package]
authors = ["Ex\x61mple"]
version = '1.2.3'

[workspace.dependencies]
serde_json = {
    version = "1.0", features = ["unbounded_depth"],
}
'@
    [IO.File]::WriteAllText((Join-Path $root 'Cargo.toml'), $manifest)
    if ((Get-OrchestratorWorkspaceVersion -RepoRoot $root) -cne $version) {
        throw 'Incorrect workspace package version.'
    }
    $payload = Get-OrchestratorReleasePayload -RepoRoot $root
    foreach ($name in $payload.Keys) {
        $path = $payload[$name]
        New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force | Out-Null
        if ($name -like '*.exe') {
            Write-ExecutableFixture -Path $path
        } else {
            [IO.File]::WriteAllText($path, "fixture: $name")
        }
    }
    New-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version
    Assert-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version

    # Independently verify the end-user extraction layout, not just the shared validator.
    $extracted = Join-Path $root 'extracted'
    Expand-Archive -LiteralPath (Join-Path $candidate 'orchestrator-tool-1.2.3-windows-x64.zip') -DestinationPath $extracted
    $bundle = Join-Path $extracted 'orchestrator-tool-1.2.3'
    $expectedFiles = @('orchestrator-tool.exe', 'Orchestrator Tool.exe', 'LICENSE',
        'THIRD_PARTY_NOTICES.txt', 'licenses/THIRD_PARTY_LICENSES.txt',
        'licenses/MPL-2.0.txt', 'licenses/echarts-6.1.0/LICENSE',
        'licenses/echarts-6.1.0/NOTICE', 'licenses/echarts-6.1.0/licenses/LICENSE-d3',
        'licenses/rolldown-1.2.5/LICENSE-modulepreload-polyfill')
    $roots = @(Get-ChildItem -LiteralPath $extracted -Force)
    if ($roots.Count -ne 1 -or -not $roots[0].PSIsContainer -or $roots[0].Name -cne 'orchestrator-tool-1.2.3') {
        throw "Unexpected extracted root directory."
    }
    $extractedFiles = @(Get-ChildItem -LiteralPath $bundle -Recurse -File -Force)
    if ($extractedFiles.Count -ne $expectedFiles.Count) { throw "Unexpected extracted file count." }
    foreach ($name in $expectedFiles) {
        $file = Join-Path $bundle $name
        if (-not (Test-Path -LiteralPath $file -PathType Leaf) -or
            (Get-FileHash -LiteralPath $file).Hash -cne (Get-FileHash -LiteralPath $payload[$name]).Hash) {
            throw "Missing or incorrect extracted file: $name"
        }
    }

    function Assert-Rejected {
        param([string]$ExpectedError, [string]$CandidateDir = $candidate)
        try {
            Assert-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $CandidateDir -Version $version
        } catch {
            if (-not $_.Exception.Message.Contains($ExpectedError)) { throw }
            return
        }
        throw "Invalid package was accepted: $ExpectedError"
    }

    $checksumPath = Join-Path $candidate 'checksums.txt'
    $hashes = Get-OrchestratorReleaseArtifactHashes -CandidateDir $candidate -Version $version
    Assert-OrchestratorReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
    $checksum = [IO.File]::ReadAllBytes($checksumPath)
    [IO.File]::WriteAllText($checksumPath, 'invalid')
    Assert-Rejected 'checksum mismatch'
    [IO.File]::WriteAllBytes($checksumPath, $checksum)

    # A line-ending change keeps the ZIP checksum valid but changes the accepted checksum file.
    $checksumLine = @(Get-Content -LiteralPath $checksumPath)[0]
    [IO.File]::WriteAllText($checksumPath, $checksumLine)
    Assert-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $candidate -Version $version
    try {
        Assert-OrchestratorReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'Changed checksums.txt was accepted.'
    } catch {
        if ($_.Exception.Message -cne 'Release checksums.txt SHA-256 mismatch.') { throw }
    }
    [IO.File]::WriteAllBytes($checksumPath, $checksum)

    # Adding a directory entry after the snapshot leaves both artifact hashes unchanged.
    $extra = Join-Path $candidate 'unexpected.txt'
    [IO.File]::WriteAllText($extra, 'unexpected')
    try {
        Assert-OrchestratorReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'An extra file in the accepted candidate directory was allowed.'
    } catch {
        if (-not $_.Exception.Message.Contains('exactly the Windows ZIP')) { throw }
    }
    Remove-Item -LiteralPath $extra

    # Recompute the outer checksum after tampering; the source comparison must still reject it.
    $zipName = "orchestrator-tool-$version-windows-x64.zip"
    $zipPath = Join-Path $candidate $zipName
    $archive = [IO.Compression.ZipFile]::Open($zipPath, [IO.Compression.ZipArchiveMode]::Update)
    try {
        $entry = $archive.Entries | Where-Object {
            $_.FullName.Replace('\', '/') -ceq "orchestrator-tool-$version/orchestrator-tool.exe"
        }
        $entry.Delete()
        $replacement = $archive.CreateEntry("orchestrator-tool-$version/orchestrator-tool.exe")
        $stream = $replacement.Open()
        try {
            $bytes = [Text.Encoding]::UTF8.GetBytes('tampered')
            $stream.Write($bytes, 0, $bytes.Length)
        } finally {
            $stream.Dispose()
        }
    } finally {
        $archive.Dispose()
    }
    try {
        Assert-OrchestratorReleaseCandidateUnchanged -RepoRoot $root -CandidateDir $candidate -Version $version -ExpectedHashes $hashes
        throw 'Changed release ZIP was accepted.'
    } catch {
        if ($_.Exception.Message -cne 'Release ZIP SHA-256 mismatch.') { throw }
    }
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zipPath).Hash.ToLowerInvariant()
    [IO.File]::WriteAllLines($checksumPath, [string[]]@("$hash  $zipName"), [Text.UTF8Encoding]::new($false))
    Assert-Rejected 'ZIP payload mismatch'

    # Duplicate, missing and extra ZIP entries are rejected even with a
    # recomputed outer checksum (source comparison alone would miss these).
    foreach ($case in @('duplicate', 'missing', 'extra')) {
        $caseDir = (New-Item -ItemType Directory -Path (Join-Path $root "zip-$case")).FullName
        New-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $caseDir -Version $version
        $caseZip = Join-Path $caseDir $zipName
        $archive = [IO.Compression.ZipFile]::Open($caseZip, [IO.Compression.ZipArchiveMode]::Update)
        try {
            switch ($case) {
                'duplicate' {
                    $entry = $archive.CreateEntry("orchestrator-tool-$version/LICENSE")
                    $stream = $entry.Open()
                    try { $stream.WriteByte(0x78) } finally { $stream.Dispose() }
                }
                'missing' {
                    ($archive.Entries | Where-Object {
                        $_.FullName.Replace('\', '/') -ceq "orchestrator-tool-$version/LICENSE"
                    }).Delete()
                }
                'extra' {
                    $entry = $archive.CreateEntry("orchestrator-tool-$version/unexpected.txt")
                    $stream = $entry.Open()
                    try { $stream.WriteByte(0x78) } finally { $stream.Dispose() }
                }
            }
        } finally {
            $archive.Dispose()
        }
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $caseZip).Hash.ToLowerInvariant()
        [IO.File]::WriteAllLines((Join-Path $caseDir 'checksums.txt'),
            [string[]]@("$hash  $zipName"), [Text.UTF8Encoding]::new($false))
        $expected = switch ($case) {
            'duplicate' { 'Duplicate ZIP entry' }
            'missing' { 'Incomplete Windows ZIP payload' }
            'extra' { 'Unexpected or empty ZIP entry' }
        }
        Assert-Rejected $expected -CandidateDir $caseDir
    }

    foreach ($name in @('orchestrator-tool.exe', 'Orchestrator Tool.exe')) {
        # The package and checksums agree with the source, but the executable is ARM64.
        $wrongArch = (New-Item -ItemType Directory -Path (Join-Path $root "$name-arm64")).FullName
        Write-ExecutableFixture -Path $payload[$name] -Machine 0xaa64
        New-OrchestratorReleasePackage -RepoRoot $root -CandidateDir $wrongArch -Version $version
        Assert-Rejected "Expected a Windows x64 EXE: $name (PE Machine 0xAA64)" -CandidateDir $wrongArch
        Write-ExecutableFixture -Path $payload[$name]
    }
    Write-Host 'Release package smoke checks passed.'
} finally {
    if (Test-Path -LiteralPath $root) {
        Remove-Item -LiteralPath $root -Recurse -Force
    }
}
