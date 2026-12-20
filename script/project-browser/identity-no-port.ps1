param([string]$BinaryPath)

$ErrorActionPreference = 'Stop'
$repoRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (!$BinaryPath) { $BinaryPath = Join-Path $repoRoot 'target/debug/examples/project_browser.exe' }
$BinaryPath = [IO.Path]::GetFullPath($BinaryPath)
if (!(Test-Path -LiteralPath $BinaryPath -PathType Leaf)) { throw 'Build the project_browser example first' }
$artifacts = Join-Path $repoRoot ('target/project-browser-identity-no-port/' + [Guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($artifacts)
$profile = Join-Path $artifacts 'profile'
$stdout = Join-Path $artifacts 'host.log'
$stderr = Join-Path $artifacts 'host-errors.log'
$probe = $null
$browserProcess = $null
$result = $null
$failure = $null
try {
    $probe = Start-Process -FilePath $BinaryPath -ArgumentList @('--profile-dir', ('"' + $profile + '"'), '--url', 'about:blank', '--url', 'about:blank', '--composed') -WindowStyle Hidden -RedirectStandardOutput $stdout -RedirectStandardError $stderr -PassThru
    [void]$probe.Handle
    $deadline = (Get-Date).AddSeconds(30)
    $ready = $null
    while ((Get-Date) -lt $deadline) {
        $probe.Refresh()
        if ($probe.HasExited) { throw "Probe exited before readiness: $($probe.ExitCode)" }
        $output = ''
        if (Test-Path -LiteralPath $stdout) {
            $stream = [IO.File]::Open($stdout, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::ReadWrite)
            $reader = [IO.StreamReader]::new($stream)
            try { $output = $reader.ReadToEnd() } finally { $reader.Dispose() }
        }
        $ready = [regex]::Match($output, 'Browser probe ready: 2 pages; shared process ([0-9]+)')
        if ($ready.Success) { break }
        Start-Sleep -Milliseconds 100
    }
    if (!$ready.Success) { throw 'Native identity lookup without a debugging port timed out' }
    $targets = @($output -split '\r?\n' | Where-Object { $_.StartsWith('Browser probe target: ') } | ForEach-Object { $_.Substring('Browser probe target: '.Length) | ConvertFrom-Json })
    if ($targets.Count -ne 2) { throw 'Expected two native target mappings' }
    foreach ($target in $targets) {
        if ($target.commands_drained -ne $true) { throw 'Native identity command did not drain before readiness' }
        if ($target.native_retirement_verified -ne $true) { throw 'Native controller retirement was not verified' }
    }
    foreach ($field in @('target_id', 'tab_id', 'session_id')) {
        if (@($targets | Select-Object -ExpandProperty $field | Where-Object { $_ } | Sort-Object -Unique).Count -ne 2) { throw "Native $field mappings are missing or ambiguous" }
    }
    $browserProcessId = [int]$ready.Groups[1].Value
    $browserProcess = Get-Process -Id $browserProcessId -ErrorAction Stop
    $listeners = @(Get-NetTCPConnection -State Listen -ErrorAction Stop | Where-Object { $_.OwningProcess -eq $browserProcessId })
    if ($listeners.Count -ne 0) { throw 'Probe browser unexpectedly exposes a TCP listener' }
    $result = @{ status = 'passed'; scope = 'Native target identity without a debug port; two equal about:blank URLs'; targets = $targets; debugPortProvided = $false; browserTcpListeners = 0; artifacts = $artifacts }
} catch {
    $failure = $_
} finally {
    try {
    if ($probe) {
        $probe.Refresh()
        if (!$probe.HasExited) {
            if (!$probe.CloseMainWindow() -or !$probe.WaitForExit(10000)) {
                if (!$probe.HasExited) { $probe.Kill() }
                throw 'Probe did not shut down gracefully'
            }
        }
        if ($probe.ExitCode -ne 0) { throw "Probe shutdown failed: $($probe.ExitCode)" }
    }
    if ($browserProcess -and !$browserProcess.WaitForExit(10000)) { throw 'Browser runtime did not exit after its host closed' }
    } catch { if (!$failure) { $failure = $_ } }
}
if ($failure) {
    @{ status = 'failed'; error = $failure.Exception.Message; artifacts = $artifacts } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $artifacts 'result.json') -Encoding UTF8
    throw $failure
}
$result | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $artifacts 'result.json') -Encoding UTF8
$result | ConvertTo-Json -Depth 5
