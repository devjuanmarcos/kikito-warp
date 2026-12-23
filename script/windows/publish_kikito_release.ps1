#!/usr/bin/env powershell
#
# Builds the Kikito Terminal installer and publishes it as a GitHub release, which the Kikito MCP
# tools `kikito_update_check` / `kikito_update` install from. Tags follow `vYYYY.MM.DD.N`.

Param (
    # Release tag; defaults to today's date plus the next free sequence number.
    [String]$Tag = '',
    # Release notes (Markdown). Defaults to the commit subjects since the previous release tag.
    [String]$Notes = '',
    # Reuse the installer already in script\windows\Output instead of building a new one.
    [Switch]$SkipBuild = $False,
    # GitHub repository that hosts the releases.
    [String]$Repo = 'devjuanmarcos/kikito-warp',
    # GitHub account that owns $Repo; its token is used only for the gh calls below.
    [String]$GitHubUser = 'devjuanmarcos'
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path "$PSScriptRoot\..\..").Path
$Installer = Join-Path $PSScriptRoot 'Output\KikitoTerminalSetup.exe'

$env:GH_TOKEN = gh auth token --hostname github.com --user $GitHubUser
if (-not $env:GH_TOKEN) {
    throw "No gh token for $GitHubUser; run 'gh auth login' for that account first."
}

if (-not $Tag) {
    $Today = Get-Date -Format 'yyyy.MM.dd'
    $Existing = @(git -C $RepoRoot tag --list "v$Today.*") +
        @(gh release list -R $Repo --limit 100 --json tagName --jq '.[].tagName' | Where-Object { $_ -like "v$Today.*" })
    $Next = 1 + (($Existing | ForEach-Object { [int]($_ -replace "^v$([regex]::Escape($Today))\.", '') } |
        Measure-Object -Maximum).Maximum)
    $Tag = "v$Today.$Next"
}
if ($Tag -notmatch '^v\d{4}\.\d{2}\.\d{2}\.\d+$') {
    throw "Tag '$Tag' must look like vYYYY.MM.DD.N"
}

if (-not $SkipBuild) {
    Write-Output "Building installer $Tag..."
    & "$PSScriptRoot\bundle.ps1" -CHANNEL oss -RELEASE_TAG $Tag
    if (-not $?) { throw 'Installer build failed' }
}
if (-not (Test-Path $Installer)) {
    throw "Installer not found: $Installer"
}

$Hash = (Get-FileHash $Installer -Algorithm SHA256).Hash.ToLowerInvariant()
$HashFile = "$Installer.sha256"
"$Hash  KikitoTerminalSetup.exe" | Set-Content -Path $HashFile -Encoding ascii -NoNewline

if (-not $Notes) {
    # Releases are tagged on GitHub, so the previous tag may exist only on the remote.
    git -C $RepoRoot fetch --tags --quiet 2> $null
    $Previous = try { git -C $RepoRoot describe --tags --abbrev=0 --match 'v[0-9][0-9][0-9][0-9].*' 2> $null } catch { $null }
    $Range = if ($Previous) { "$Previous..HEAD" } else { 'HEAD~20..HEAD' }
    $Notes = (git -C $RepoRoot log $Range --pretty='- %s' | Out-String).Trim()
    if (-not $Notes) { $Notes = "Kikito Terminal $Tag" }
}

$Commit = (git -C $RepoRoot rev-parse HEAD).Trim()
Write-Output "Publishing $Tag ($Commit) to $Repo..."
# Windows PowerShell splits native arguments that contain double quotes, so notes go in a file.
$NotesFile = "$Installer.notes.md"
[IO.File]::WriteAllText($NotesFile, $Notes)
gh release create $Tag $Installer $HashFile -R $Repo --target $Commit --title "Kikito Terminal $Tag" --notes-file $NotesFile
if (-not $?) { throw 'gh release create failed' }
Write-Output "Published $Tag. SHA-256 $Hash"

# The release is already out, so a cleanup problem must not report it as failed.
try {
    & "$PSScriptRoot\clean_build_artifacts.ps1"
} catch {
    Write-Warning "Build cleanup failed: $($_.Exception.Message)"
}
