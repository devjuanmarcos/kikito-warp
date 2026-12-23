#!/usr/bin/env powershell
#
# Frees disk space taken by old build output of this checkout. Everything it removes is recreated
# by the next build. Use -WhatIf to list what would be removed.
#
# Cargo never deletes superseded output: each new combination of features, dependencies or compiler
# flags leaves another copy behind, and one copy of the `warp` crate takes several GB.

[CmdletBinding(SupportsShouldProcess)]
Param (
    # Copies kept per workspace crate, newest first.
    [ValidateRange(1, 100)]
    [Int]$KeepPerCrate = 2,
    # When `target` is still larger than this, whole build folders are removed too: the release
    # builds first, then the incremental caches, then the debug build.
    [ValidateRange(0, 10000)]
    [Double]$MaxTargetGB = 40,
    # Defaults to `target` in this checkout.
    [String]$TargetDir = '',
    # Defaults to `Output` next to this script.
    [String]$InstallerDir = ''
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path "$PSScriptRoot\..\..").Path
# Windows PowerShell leaves $PSScriptRoot empty in parameter defaults when started with -File.
if (-not $TargetDir) { $TargetDir = Join-Path $RepoRoot 'target' }
if (-not $InstallerDir) { $InstallerDir = Join-Path $PSScriptRoot 'Output' }
$script:FreedBytes = 0

# The \\?\ prefix lifts the 260-character path limit that Cargo output exceeds.
function Get-TreeSize([String]$Path) {
    $total = [Int64]0
    $directory = New-Object IO.DirectoryInfo "\\?\$Path"
    if (-not $directory.Exists) { return $total }
    foreach ($file in $directory.EnumerateFiles('*', 'AllDirectories')) {
        try { $total += $file.Length } catch [IO.FileNotFoundException] { continue }
    }
    return $total
}

function Remove-Artifact([String]$Path, [String]$Reason) {
    $isDirectory = [IO.Directory]::Exists("\\?\$Path")
    $size = if ($isDirectory) { Get-TreeSize $Path } else { (New-Object IO.FileInfo "\\?\$Path").Length }
    if ($Path.StartsWith("$TargetDir\") -and (Test-BuildRunning)) {
        throw 'A cargo build started; stopping the cleanup.'
    }
    if (-not $PSCmdlet.ShouldProcess("$Path ($([Math]::Round($size / 1MB)) MB)", "Remove $Reason")) { return }
    try {
        if ($isDirectory) {
            [IO.Directory]::Delete("\\?\$Path", $true)
        } else {
            [IO.File]::Delete("\\?\$Path")
        }
        $script:FreedBytes += $size
    } catch {
        Write-Warning "Could not remove ${Path}: $($_.Exception.Message)"
    }
}

function Test-BuildRunning {
    [Bool](Get-Process -Name cargo, rustc -ErrorAction SilentlyContinue)
}

# Build folders are those holding a Cargo lock file: `target\<profile>` and
# `target\<triple>\<profile>`. Anything else in `target` is left alone.
function Get-ProfileDir {
    $candidates = @(Get-ChildItem -LiteralPath $TargetDir -Directory -Force)
    $candidates += @($candidates | ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -Directory -Force })
    $candidates | Where-Object {
        -not ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) -and
        (Test-Path -LiteralPath (Join-Path $_.FullName '.cargo-lock'))
    }
}

function Remove-SupersededCopy([IO.DirectoryInfo]$ProfileDir) {
    $incremental = Join-Path $ProfileDir.FullName 'incremental'
    if (Test-Path -LiteralPath $incremental) {
        Get-ChildItem -LiteralPath $incremental -Directory -Force |
            Group-Object { $_.Name -replace '-[^-]+$', '' } |
            ForEach-Object { $_.Group | Sort-Object LastWriteTime -Descending | Select-Object -Skip $KeepPerCrate } |
            ForEach-Object { Remove-Artifact $_.FullName 'superseded incremental cache' }
    }

    # Third-party crates are skipped: they rarely change, so their old files are usually in use.
    $deps = Join-Path $ProfileDir.FullName 'deps'
    if (Test-Path -LiteralPath $deps) {
        Get-ChildItem -LiteralPath $deps -File -Force |
            Where-Object {
                $_.Name -match '^(?:lib)?(?<crate>.+)-[0-9a-f]{16}\.(?:rlib|rmeta|exe|pdb|dll|lib)$' -and
                $WorkspaceCrates.Contains($Matches.crate)
            } |
            Group-Object { ($_.BaseName -replace '-[0-9a-f]{16}$', '') + $_.Extension } |
            ForEach-Object { $_.Group | Sort-Object LastWriteTime -Descending | Select-Object -Skip $KeepPerCrate } |
            ForEach-Object { Remove-Artifact $_.FullName 'superseded crate output' }
    }
}

if (Test-Path -LiteralPath $InstallerDir) {
    # The current installer has no suffix; dated copies are older versions, also kept as releases.
    Get-ChildItem -LiteralPath $InstallerDir -File |
        Where-Object { $_.Name -match '^KikitoTerminalSetup-\d{4}-\d{2}-\d{2}.*\.exe' } |
        ForEach-Object { Remove-Artifact $_.FullName 'old installer' }
}

if (-not (Test-Path -LiteralPath $TargetDir)) {
    Write-Output "Nothing to clean in $TargetDir"
} elseif (Test-BuildRunning) {
    Write-Warning 'A cargo build is running; the target folder was not cleaned.'
} else {
    $TargetDir = (Resolve-Path -LiteralPath $TargetDir).Path

    $WorkspaceCrates = New-Object 'Collections.Generic.HashSet[String]'
    Get-ChildItem "$RepoRoot\app\Cargo.toml", "$RepoRoot\crates\*\Cargo.toml" | ForEach-Object {
        $name = Select-String -LiteralPath $_.FullName -Pattern '^name\s*=\s*"([^"]+)"' | Select-Object -First 1
        if ($name) { [void]$WorkspaceCrates.Add($name.Matches[0].Groups[1].Value.Replace('-', '_')) }
    }

    Get-ProfileDir | ForEach-Object { Remove-SupersededCopy $_ }

    $maxBytes = $MaxTargetGB * 1GB
    $debugDir = Join-Path $TargetDir 'debug'
    $fallbacks = @(Get-ProfileDir | Where-Object { $_.FullName -ne $debugDir } | ForEach-Object { $_.FullName })
    $fallbacks += @((Join-Path $debugDir 'incremental'), $debugDir)
    $targetSize = Get-TreeSize $TargetDir
    foreach ($path in $fallbacks) {
        if ($targetSize -le $maxBytes) { break }
        if (-not (Test-Path -LiteralPath $path)) { continue }
        $size = Get-TreeSize $path
        Remove-Artifact $path "build folder (target is over $MaxTargetGB GB)"
        $targetSize -= $size
    }
}

Write-Output "Build cleanup freed $([Math]::Round($script:FreedBytes / 1GB, 2)) GB"
