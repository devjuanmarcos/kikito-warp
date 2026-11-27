$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '../../../../')).Path
$fixture = Join-Path $repoRoot 'target/git-parity-reference-fixture'
$profile = Join-Path $repoRoot 'target/git-parity-vscode-profile'
$code = Join-Path $env:LOCALAPPDATA 'Programs/Microsoft VS Code/Code.exe'
if (-not (Test-Path -LiteralPath $code)) { throw 'VS Code executable not found.' }

function Invoke-FixtureGit([string[]]$GitArguments) {
    & git -C $fixture @GitArguments
    if ($LASTEXITCODE -ne 0) { throw 'Fixture Git operation failed.' }
}

if (-not (Test-Path -LiteralPath $fixture)) {
    New-Item -ItemType Directory -Path $fixture | Out-Null
    Invoke-FixtureGit @('init', '-q', '-b', 'main')
    Invoke-FixtureGit @('config', 'user.name', 'Kikito Fixture')
    Invoke-FixtureGit @('config', 'user.email', 'fixture@example.invalid')
    Invoke-FixtureGit @('config', 'commit.gpgsign', 'false')
    Invoke-FixtureGit @('config', 'core.autocrlf', 'false')
    Set-Content (Join-Path $fixture 'tracked.txt') 'initial' -Encoding utf8
    Invoke-FixtureGit @('add', 'tracked.txt')
    Invoke-FixtureGit @('commit', '-qm', 'feat: initial fixture')
    Invoke-FixtureGit @('branch', 'task/fixture')
    Set-Content (Join-Path $fixture 'tracked.txt') 'staged' -Encoding utf8
    Invoke-FixtureGit @('add', 'tracked.txt')
    Set-Content (Join-Path $fixture 'tracked.txt') 'unstaged' -Encoding utf8
    Set-Content (Join-Path $fixture 'new.txt') 'untracked' -Encoding utf8
}
New-Item -ItemType Directory -Force (Join-Path $profile 'User') | Out-Null
@{
    'workbench.colorTheme' = 'cursor anysphere theme'
    'workbench.startupEditor' = 'none'
    'git.suggestSmartCommit' = $false
    'git.enableSmartCommit' = $true
    'git.confirmSync' = $false
    'git.autofetch' = $true
    'extensions.autoUpdate' = $false
    'extensions.autoCheckUpdates' = $false
} | ConvertTo-Json | Set-Content (Join-Path $profile 'User/settings.json') -Encoding utf8
$arguments = @(
    '--user-data-dir', ('"' + $profile + '"'),
    '--extensions-dir', ('"' + (Join-Path $env:USERPROFILE '.vscode/extensions') + '"'),
    '--new-window', '--skip-welcome', '--skip-release-notes',
    '--disable-workspace-trust', '--force-renderer-accessibility',
    '--remote-debugging-address=127.0.0.1', '--remote-debugging-port=9335',
    ('"' + $fixture + '"')
)
$process = Start-Process -FilePath $code -ArgumentList $arguments -WindowStyle Hidden -PassThru
[pscustomobject]@{LauncherPid=$process.Id;Fixture=$fixture;Profile=$profile}
