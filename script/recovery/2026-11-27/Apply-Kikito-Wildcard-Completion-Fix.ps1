#Requires -Version 5.1
param([switch]$Apply)

$ErrorActionPreference = 'Stop'
$sourceExecutable = Join-Path $PSScriptRoot 'x86_64-pc-windows-msvc\rlto\warp-oss.exe'
$installedExecutable = 'D:\Program Files\KikitoTerminal\warp-oss.exe'
$expectedHash = 'C18EDE2ABA071C8194CE35B63410C9A0F017D1FCBD5073F8DA82004C9C20FE01'
$resultPath = Join-Path $PSScriptRoot 'kikito-wildcard-completion-update-result.json'

if ((Get-FileHash -LiteralPath $sourceExecutable).Hash -ne $expectedHash) {
    throw 'The built executable does not match the verified build.'
}

if (-not $Apply) {
    [PSCustomObject]@{
        Source = $sourceExecutable
        Destination = $installedExecutable
        ExpectedSHA256 = $expectedHash
        CurrentSHA256 = (Get-FileHash -LiteralPath $installedExecutable).Hash
        Action = 'Replace executable with a verified copy and preserve a timestamped backup.'
    } | Format-List
    exit 0
}

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $powershellExecutable = Join-Path ([Environment]::SystemDirectory) 'WindowsPowerShell\v1.0\powershell.exe'
    $elevatedArguments = '-NoProfile -ExecutionPolicy Bypass -File "{0}" -Apply' -f $PSCommandPath
    $updateProcess = Start-Process -FilePath $powershellExecutable -Verb RunAs -WindowStyle Hidden -ArgumentList $elevatedArguments -PassThru -Wait
    if ($updateProcess.ExitCode -ne 0) {
        throw "Administrator update exited with code $($updateProcess.ExitCode). See $resultPath."
    }
    Get-Content -LiteralPath $resultPath
    exit 0
}

$updateStamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$stagedExecutable = "$installedExecutable.$updateStamp.new"
$backupExecutable = "$installedExecutable.before-wildcard-completion-fix-$updateStamp.bak"
$previousHash = (Get-FileHash -LiteralPath $installedExecutable).Hash
$previousMoved = $false

try {
    Copy-Item -LiteralPath $sourceExecutable -Destination $stagedExecutable
    if ((Get-FileHash -LiteralPath $stagedExecutable).Hash -ne $expectedHash) {
        throw 'The staged executable does not match the verified build.'
    }
    Move-Item -LiteralPath $installedExecutable -Destination $backupExecutable
    $previousMoved = $true
    Move-Item -LiteralPath $stagedExecutable -Destination $installedExecutable
    $installedHash = (Get-FileHash -LiteralPath $installedExecutable).Hash
    $backupHash = (Get-FileHash -LiteralPath $backupExecutable).Hash
    if ($installedHash -ne $expectedHash -or $backupHash -ne $previousHash) {
        throw 'Executable or backup verification failed.'
    }
    [PSCustomObject]@{
        Status = 'installed'
        Installed = $installedExecutable
        SHA256 = $installedHash
        Backup = $backupExecutable
        PreviousSHA256 = $backupHash
        Timestamp = (Get-Date).ToString('o')
    } | ConvertTo-Json | Set-Content -LiteralPath $resultPath -Encoding UTF8
} catch {
    $updateError = $_.Exception.Message
    if ($previousMoved -and -not (Test-Path -LiteralPath $installedExecutable)) {
        Move-Item -LiteralPath $backupExecutable -Destination $installedExecutable
    }
    [PSCustomObject]@{
        Status = 'failed'
        Error = $updateError
        Installed = $installedExecutable
        Backup = $backupExecutable
        Timestamp = (Get-Date).ToString('o')
    } | ConvertTo-Json | Set-Content -LiteralPath $resultPath -Encoding UTF8
    throw
}

