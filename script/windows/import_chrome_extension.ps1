<#
.SYNOPSIS
Copies an extension installed in Google Chrome into the Kikito browser, which loads it the next
time Kikito starts its browser.

.EXAMPLE
./script/windows/import_chrome_extension.ps1 -Id fcoeoabgfenejglbffodgkkbkcdhcgfn -Name claude
Imports Claude in Chrome.
#>
param(
    [Parameter(Mandatory = $true)][string]$Id,
    # Folder name inside the Kikito extensions folder; defaults to the extension id.
    [string]$Name = $Id,
    # Chrome profile folder that has the extension installed.
    [string]$ChromeProfile = 'Default',
    # Kikito data folder (the OSS channel by default).
    [string]$KikitoData = "$env:LOCALAPPDATA\warp\WarpOss\data"
)

$ErrorActionPreference = 'Stop'

$Installed = Join-Path $env:LOCALAPPDATA "Google\Chrome\User Data\$ChromeProfile\Extensions\$Id"
if (-not (Test-Path $Installed)) {
    throw "Extension $Id is not installed in the Chrome profile '$ChromeProfile' ($Installed)."
}
$Version = Get-ChildItem $Installed -Directory | Sort-Object Name -Descending | Select-Object -First 1
if (-not $Version) { throw "Extension $Id has no installed version in $Installed." }

$Target = Join-Path $KikitoData "browser\extensions\$Name"
if (Test-Path $Target) { Remove-Item -Recurse -Force $Target }
New-Item -ItemType Directory -Force $Target | Out-Null
Copy-Item (Join-Path $Version.FullName '*') $Target -Recurse -Force
# Chrome refuses to load an unpacked extension holding Web Store signatures.
Remove-Item -Recurse -Force (Join-Path $Target '_metadata') -ErrorAction SilentlyContinue

$Manifest = Get-Content (Join-Path $Target 'manifest.json') -Raw | ConvertFrom-Json
Write-Output "Imported $($Manifest.name) $($Manifest.version) into $Target."
if (-not $Manifest.key) {
    Write-Output 'The manifest has no key, so Kikito gives this extension a different id than Chrome.'
}
Write-Output 'Restart Kikito to load it.'
