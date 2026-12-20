param(
    [Parameter(Mandatory = $true)][int]$HostProcessId,
    [Parameter(Mandatory = $true)][double]$X,
    [Parameter(Mandatory = $true)][double]$Y,
    [ValidateSet('Click', 'Move', 'Wheel', 'HorizontalWheel')][string]$Action = 'Click',
    [int]$WheelDelta = -120
)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class KikitoBrowserInput {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X; public int Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct MouseInput { public int X; public int Y; public uint Data; public uint Flags; public uint Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct InputUnion { [FieldOffset(0)] public MouseInput Mouse; }
    [StructLayout(LayoutKind.Sequential)] public struct Input { public uint Type; public InputUnion Value; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint count, Input[] inputs, int size);
    public static void Wheel(int delta, bool horizontal) {
        var inputs = new Input[1];
        inputs[0].Value.Mouse.Flags = horizontal ? 0x1000u : 0x0800u;
        inputs[0].Value.Mouse.Data = unchecked((uint)delta);
        if (SendInput(1, inputs, Marshal.SizeOf(typeof(Input))) != 1) throw new Exception("SendInput failed");
    }
    public static void Click() {
        var inputs = new Input[2];
        inputs[0].Value.Mouse.Flags = 0x0002;
        inputs[1].Value.Mouse.Flags = 0x0004;
        if (SendInput(2, inputs, Marshal.SizeOf(typeof(Input))) != 2) throw new Exception("SendInput failed");
    }
}
'@
[void][KikitoBrowserInput]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
$hostProcess = Get-Process -Id $HostProcessId
$hostProcess.Refresh()
$windowHandle = $hostProcess.MainWindowHandle
if ($windowHandle -eq [IntPtr]::Zero) { throw 'Probe has no host window' }
function Assert-ProbeForeground([string]$Message, [string]$Phase) {
    $foreground = [KikitoBrowserInput]::GetForegroundWindow()
    if ($foreground -eq $windowHandle) { return }
    [uint32]$foregroundProcessId = 0
    [void][KikitoBrowserInput]::GetWindowThreadProcessId($foreground, [ref]$foregroundProcessId)
    $snapshot = [ordered]@{
        phase = $Phase
        action = $Action
        probeProcessId = $HostProcessId
        foregroundProcessId = $foregroundProcessId
        hostWindow = $windowHandle.ToInt64().ToString('X')
        foregroundWindow = $foreground.ToInt64().ToString('X')
        hostRoot = [KikitoBrowserInput]::GetAncestor($windowHandle, 2).ToInt64().ToString('X')
        foregroundRoot = [KikitoBrowserInput]::GetAncestor($foreground, 2).ToInt64().ToString('X')
        foregroundRequestAccepted = $foregroundRequested
    }
    throw ($Message + "`n" + ($snapshot | ConvertTo-Json -Compress))
}
$foregroundRequested = [KikitoBrowserInput]::SetForegroundWindow($windowHandle)
Start-Sleep -Milliseconds 300
Assert-ProbeForeground 'Probe is not foreground; refusing physical input' 'before-pointer'
$scale = [KikitoBrowserInput]::GetDpiForWindow($windowHandle) / 96.0
$point = New-Object KikitoBrowserInput+Point
$point.X = [int][Math]::Round($X * $scale)
$point.Y = [int][Math]::Round($Y * $scale)
$rect = New-Object KikitoBrowserInput+Rect
if (-not [KikitoBrowserInput]::GetClientRect($windowHandle, [ref]$rect)) { throw 'GetClientRect failed' }
if ($point.X -lt 0 -or $point.Y -lt 0 -or $point.X -ge $rect.Right -or $point.Y -ge $rect.Bottom) { throw 'Click is outside the probe client area' }
if (-not [KikitoBrowserInput]::ClientToScreen($windowHandle, [ref]$point)) { throw 'ClientToScreen failed' }
if (-not [KikitoBrowserInput]::SetCursorPos($point.X, $point.Y)) { throw 'SetCursorPos failed' }
Assert-ProbeForeground 'Foreground changed; refusing physical input' 'before-input'
switch ($Action) {
    'Click' { [KikitoBrowserInput]::Click() }
    'Wheel' { [KikitoBrowserInput]::Wheel($WheelDelta, $false) }
    'HorizontalWheel' { [KikitoBrowserInput]::Wheel($WheelDelta, $true) }
    'Move' { }
}
@{ x = $X; y = $Y; scale = $scale; action = $Action; wheelDelta = $WheelDelta; method = 'Win32 input' } | ConvertTo-Json -Compress
