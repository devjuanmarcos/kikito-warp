param(
    [Parameter(Mandatory = $true)][int]$HostProcessId,
    [Parameter(Mandatory = $true)][string]$OutputPath
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class KikitoBrowserCapture {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int X; public int Y; }
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left; public int Top; public int Right; public int Bottom; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int command);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
}
'@

[void][KikitoBrowserCapture]::SetThreadDpiAwarenessContext([IntPtr]::new(-4))
$hostProcess = Get-Process -Id $HostProcessId
$hostProcess.Refresh()
$windowHandle = $hostProcess.MainWindowHandle
if ($windowHandle -eq [IntPtr]::Zero) { throw 'Probe has no host window' }
[void][KikitoBrowserCapture]::ShowWindow($windowHandle, 9)
[void][KikitoBrowserCapture]::SetForegroundWindow($windowHandle)
Start-Sleep -Milliseconds 400
if ([KikitoBrowserCapture]::GetForegroundWindow() -ne $windowHandle) {
    throw 'Probe is not foreground; physical capture would be inconclusive'
}
$clientRect = New-Object KikitoBrowserCapture+Rect
$clientOrigin = New-Object KikitoBrowserCapture+Point
if (-not [KikitoBrowserCapture]::GetClientRect($windowHandle, [ref]$clientRect)) { throw 'GetClientRect failed' }
if (-not [KikitoBrowserCapture]::ClientToScreen($windowHandle, [ref]$clientOrigin)) { throw 'ClientToScreen failed' }
$scale = [KikitoBrowserCapture]::GetDpiForWindow($windowHandle) / 96.0
$bitmap = New-Object System.Drawing.Bitmap($clientRect.Right, $clientRect.Bottom)
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
try {
    $graphics.CopyFromScreen($clientOrigin.X, $clientOrigin.Y, 0, 0, $bitmap.Size)
    $bitmap.Save($OutputPath, [System.Drawing.Imaging.ImageFormat]::Png)
    $reference = $bitmap.GetPixel([int](100 * $scale), [int](48 * $scale))
    $overPage = $bitmap.GetPixel([int](100 * $scale), [int](120 * $scale))
    $pageReference = $bitmap.GetPixel([int](400 * $scale), [int](300 * $scale))
    $rightReference = $bitmap.GetPixel([int](1000 * $scale), [int](300 * $scale))
    $bottomReference = $bitmap.GetPixel([int](400 * $scale), [int](700 * $scale))
    @{
        width = $bitmap.Width
        height = $bitmap.Height
        scale = $scale
        reference = @($reference.R, $reference.G, $reference.B)
        overPage = @($overPage.R, $overPage.G, $overPage.B)
        pageReference = @($pageReference.R, $pageReference.G, $pageReference.B)
        rightReference = @($rightReference.R, $rightReference.G, $rightReference.B)
        bottomReference = @($bottomReference.R, $bottomReference.G, $bottomReference.B)
    } | ConvertTo-Json -Compress
} finally {
    $graphics.Dispose()
    $bitmap.Dispose()
}
