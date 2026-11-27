param(
    [Parameter(Mandatory=$true)][long]$WindowHandle,
    [ValidateSet('show','activate','close','left','right','move','drag','key','text')][string]$Action = 'show',
    [int]$X = 0,
    [int]$Y = 0,
    [int]$X2 = 0,
    [int]$Y2 = 0,
    [int]$VirtualKey = 27,
    [string]$Text = ''
)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class KikitoCandidateInput {
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int s);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint k, uint t);
}
'@
$window = [IntPtr]$WindowHandle
$candidatePid = [uint32]0
[void][KikitoCandidateInput]::GetWindowThreadProcessId($window, [ref]$candidatePid)
$candidate = Get-Process -Id $candidatePid
$expected = (Resolve-Path (Join-Path $PSScriptRoot '../../../../target/debug/warp-oss.exe')).Path
if ($candidate.Path -ne $expected) { throw 'Input restricted to the owned debug candidate executable.' }
function Send-Message([uint32]$Message, [long]$WParam, [long]$LParam) {
    if (-not [KikitoCandidateInput]::PostMessage($window, $Message, [IntPtr]$WParam, [IntPtr]$LParam)) {
        throw 'Candidate input message failed.'
    }
}
$point = (($Y -band 0xffff) -shl 16) -bor ($X -band 0xffff)
switch ($Action) {
    'show' { [void][KikitoCandidateInput]::ShowWindow($window, 4) }
    'activate' {
        [void][KikitoCandidateInput]::ShowWindow($window, 9)
        if (-not [KikitoCandidateInput]::SetForegroundWindow($window)) {
            throw 'Windows did not activate the owned candidate; modal ownership was not verified.'
        }
    }
    'close' { Send-Message 0x0010 0 0 }
    'move' { Send-Message 0x0200 0 $point }
    'left' {
        Send-Message 0x0200 0 $point
        Send-Message 0x0201 1 $point
        Send-Message 0x0202 0 $point
    }
    'right' {
        Send-Message 0x0200 0 $point
        Send-Message 0x0204 2 $point
        Send-Message 0x0205 0 $point
    }
    'drag' {
        Send-Message 0x0200 0 $point
        Send-Message 0x0201 1 $point
        for ($step=1; $step -le 10; $step++) {
            $dragX = [int]($X + ($X2-$X)*$step/10)
            $dragY = [int]($Y + ($Y2-$Y)*$step/10)
            $dragPoint = (($dragY -band 0xffff) -shl 16) -bor ($dragX -band 0xffff)
            Send-Message 0x0200 1 $dragPoint
        }
        Send-Message 0x0202 0 $dragPoint
    }
    'key' {
        $scan = [long][KikitoCandidateInput]::MapVirtualKey($VirtualKey, 0)
        $down = 1 -bor ($scan -shl 16)
        Send-Message 0x0100 $VirtualKey $down
        Send-Message 0x0101 $VirtualKey ($down -bor 0xc0000000L)
    }
    'text' { foreach ($character in $Text.ToCharArray()) { Send-Message 0x0102 ([int]$character) 1 } }
}
[pscustomobject]@{CandidatePid=$candidatePid;Action=$Action;X=$X;Y=$Y}
