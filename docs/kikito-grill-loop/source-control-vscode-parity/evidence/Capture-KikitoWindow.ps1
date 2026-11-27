param([long]$WindowHandle = 66760, [string]$OutputName = 'kikito-window-initial.png')

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class KikitoWindowCapture {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr window, out RECT rect);
    [DllImport("user32.dll")]
    public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
}
'@
$rect = New-Object KikitoWindowCapture+RECT
if (-not [KikitoWindowCapture]::GetWindowRect([IntPtr]$WindowHandle, [ref]$rect)) {
    throw 'Cannot read the selected window bounds.'
}
$bitmap = New-Object System.Drawing.Bitmap ($rect.Right - $rect.Left), ($rect.Bottom - $rect.Top)
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$dc = $graphics.GetHdc()
try {
    if (-not [KikitoWindowCapture]::PrintWindow([IntPtr]$WindowHandle, $dc, 2)) {
        throw 'PrintWindow failed for the selected window.'
    }
} finally {
    $graphics.ReleaseHdc($dc)
}
try {
    $bitmap.Save((Join-Path $PSScriptRoot $OutputName))
} finally {
    $graphics.Dispose()
    $bitmap.Dispose()
}
