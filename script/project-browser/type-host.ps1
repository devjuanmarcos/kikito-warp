param(
    [Parameter(Mandatory = $true)][int]$HostProcessId,
    [Parameter(Mandatory = $true, ParameterSetName = 'Text')][string]$Text,
    [Parameter(Mandatory = $true, ParameterSetName = 'Key')][ValidateSet('H', 'O', 'Tab', 'Backspace', 'Enter')][string]$Key
)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class KikitoBrowserKeyboard {
    [StructLayout(LayoutKind.Sequential)] public struct MouseInput { public int X; public int Y; public uint Data; public uint Flags; public uint Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Sequential)] public struct KeyboardInput { public ushort VirtualKey; public ushort Scan; public uint Flags; public uint Time; public UIntPtr Extra; }
    [StructLayout(LayoutKind.Explicit)] public struct InputUnion { [FieldOffset(0)] public MouseInput Mouse; [FieldOffset(0)] public KeyboardInput Keyboard; }
    [StructLayout(LayoutKind.Sequential)] public struct Input { public uint Type; public InputUnion Value; }
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint count, Input[] inputs, int size);
    public static void Type(string text) {
        foreach (char character in text) {
            var inputs = new Input[2];
            inputs[0].Type = inputs[1].Type = 1;
            inputs[0].Value.Keyboard.Scan = inputs[1].Value.Keyboard.Scan = character;
            inputs[0].Value.Keyboard.Flags = 4;
            inputs[1].Value.Keyboard.Flags = 6;
            if (SendInput(2, inputs, Marshal.SizeOf(typeof(Input))) != 2) throw new Exception("SendInput failed");
        }
    }
    public static void Press(ushort key) {
        var inputs = new Input[2];
        inputs[0].Type = inputs[1].Type = 1;
        inputs[0].Value.Keyboard.VirtualKey = inputs[1].Value.Keyboard.VirtualKey = key;
        inputs[1].Value.Keyboard.Flags = 2;
        if (SendInput(2, inputs, Marshal.SizeOf(typeof(Input))) != 2) throw new Exception("SendInput failed");
    }
}
'@
$hostProcess = Get-Process -Id $HostProcessId
$hostProcess.Refresh()
$windowHandle = $hostProcess.MainWindowHandle
if ($windowHandle -eq [IntPtr]::Zero) { throw 'Probe has no host window' }
if ([KikitoBrowserKeyboard]::GetForegroundWindow() -ne $windowHandle) { throw 'Probe is not foreground; refusing keyboard input' }
if ($PSCmdlet.ParameterSetName -eq 'Key') {
    $keyCodes = @{ H = 0x48; O = 0x4f; Tab = 9; Backspace = 8; Enter = 13 }
    [KikitoBrowserKeyboard]::Press($keyCodes[$Key])
} else {
    [KikitoBrowserKeyboard]::Type($Text)
}
@{ characters = $Text.Length; key = $Key; method = 'SendInput'; focusChangedByHelper = $false } | ConvertTo-Json -Compress
