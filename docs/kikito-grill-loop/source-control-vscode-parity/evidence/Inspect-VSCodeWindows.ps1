param([int[]]$ProcessIds = @())
Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class KikitoReferenceWindows {
    public delegate bool EnumWindow(IntPtr window, IntPtr context);
    [DllImport("user32.dll")]
    public static extern bool EnumWindows(EnumWindow callback, IntPtr context);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowText(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassName(IntPtr window, StringBuilder text, int size);
    [DllImport("user32.dll")]
    public static extern bool IsWindowVisible(IntPtr window);
}
'@
$referencePids = if ($ProcessIds.Count) { $ProcessIds } else { @(Get-Process Code -ErrorAction SilentlyContinue | ForEach-Object Id) }
$windows = New-Object System.Collections.Generic.List[object]
$callback = [KikitoReferenceWindows+EnumWindow]{
    param($window, $context)
    $owner = [uint32]0
    [void][KikitoReferenceWindows]::GetWindowThreadProcessId($window, [ref]$owner)
    if ($owner -in $referencePids) {
        $title = New-Object System.Text.StringBuilder 1024
        $className = New-Object System.Text.StringBuilder 256
        [void][KikitoReferenceWindows]::GetWindowText($window, $title, $title.Capacity)
        [void][KikitoReferenceWindows]::GetClassName($window, $className, $className.Capacity)
        $windows.Add([pscustomobject]@{
            Handle=$window.ToInt64();Pid=$owner;Title=$title.ToString()
            Class=$className.ToString();Visible=[KikitoReferenceWindows]::IsWindowVisible($window)
        })
    }
    return $true
}
[void][KikitoReferenceWindows]::EnumWindows($callback, [IntPtr]::Zero)
$windows
