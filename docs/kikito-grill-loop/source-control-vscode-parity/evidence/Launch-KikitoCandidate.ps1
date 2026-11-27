$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../../../../')).Path
$binary = Join-Path $repoRoot 'target/debug/warp-oss.exe'
$fixture = Join-Path $repoRoot 'target/git-parity-reference-fixture'
if ((Get-Item -LiteralPath $binary).LastWriteTime -lt [datetime]'2026-11-27T09:15:00') {
    throw 'Debug candidate has not finished building.'
}
$priorProfile = $env:WARP_DATA_PROFILE
try {
    $env:WARP_DATA_PROFILE = 'git-parity'
    $process = Start-Process -FilePath $binary -WorkingDirectory $fixture -WindowStyle Hidden -PassThru
    [pscustomobject]@{CandidatePid=$process.Id;Profile='git-parity';Binary=$binary}
} finally {
    $env:WARP_DATA_PROFILE = $priorProfile
}
