# Captura nativa da pane de navegador (janela 1280x800), no estilo de native_project.ps1.
# uso: .\native_browser.ps1 -OutDir <pasta> [-Exe <warp-oss.exe>] [-Tag n] [-NavX <x> -NavY <y>]
#                           [-PreClicks "32,118;190,120"] [-ManualWaitSeconds 15] [-Keep]
# Autocontido (não chama native.ps1) porque o native.ps1 fixa o caminho do executável e aqui ele é parâmetro.
param(
  [string]$Exe = "D:\DEVJUANMARCOS\PROJETOS\KIKITO WARP\target\debug\warp-oss.exe",
  [string]$OutDir = $PSScriptRoot,
  [string]$Tag = "n",
  [string]$DataProfile = "parity",
  [int]$X = 0, [int]$Y = 0,
  [int]$W = 1280, [int]$H = 800,
  # Cliques (coordenadas de tela, com a janela em X,Y) feitos antes de abrir o navegador, ex.: selecionar
  # organização e projeto como em native_project.ps1 ("32,118;190,120"). Vazio = nenhum.
  [string]$PreClicks = "",
  # Centro do botão 'Navegador' da barra de abas. -1 = não clicar (ver PASSO OBRIGATÓRIO abaixo).
  [int]$NavX = -1, [int]$NavY = -1,
  [int]$ManualWaitSeconds = 0,
  [int]$SettleMs = 2500,
  [switch]$Keep
)
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WinB {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hh, bool repaint);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void SwitchToThisWindow(IntPtr h, bool altTab);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT p);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr h, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint f);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  public delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  public static System.Collections.Generic.List<string> Windows(uint pid) {
    var res = new System.Collections.Generic.List<string>();
    EnumWindows((h, l) => { uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) {
      var c = new System.Text.StringBuilder(256); GetClassName(h, c, 256);
      res.Add(h.ToInt64() + "|" + c); } return true; }, IntPtr.Zero);
    return res;
  }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
}
"@
[WinB]::SetProcessDPIAware() | Out-Null

if (-not (Test-Path -LiteralPath $Exe)) { Write-Output "ABORT: executável não encontrado: $Exe"; exit 1 }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$procName = [System.IO.Path]::GetFileNameWithoutExtension($Exe)
if (-not (Test-Path -LiteralPath $OutDir)) { New-Item -ItemType Directory -Force $OutDir | Out-Null }

function Get-AppProcs { Get-Process $procName -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $Exe } }
function Get-AppWindow {
  foreach ($p in Get-AppProcs) {
    foreach ($line in [WinB]::Windows([uint32]$p.Id)) {
      $f = $line.Split("|")
      # Mesma classe de janela usada por native.ps1 para achar a janela principal.
      if ($f[1] -eq "Window Class") { return [pscustomobject]@{ Id = $p.Id; Handle = [IntPtr][int64]$f[0] } }
    }
  }
  return $null
}
# Toda entrada precisa cair no warp-oss.exe do projeto, nunca nas janelas do usuário.
function Assert-AppAt([int]$px, [int]$py) {
  $app = Get-AppWindow
  if (-not $app) { Write-Output "ABORT: janela do app não encontrada"; exit 3 }
  $fgPid = [uint32]0
  [WinB]::GetWindowThreadProcessId([WinB]::GetForegroundWindow(), [ref]$fgPid) | Out-Null
  if ($fgPid -ne [uint32]$app.Id) { Write-Output "ABORT: o app não está em primeiro plano"; exit 3 }
  $pt = New-Object WinB+POINT; $pt.X = $px; $pt.Y = $py
  $ptPid = [uint32]0
  [WinB]::GetWindowThreadProcessId([WinB]::GetAncestor([WinB]::WindowFromPoint($pt), 2), [ref]$ptPid) | Out-Null
  if ($ptPid -ne [uint32]$app.Id) { Write-Output "ABORT: o ponto ($px,$py) não está sobre o app"; exit 3 }
}
function Move-Cursor([int]$tx, [int]$ty) {
  $c = [System.Windows.Forms.Cursor]::Position
  for ($i = 1; $i -le 12; $i++) {
    [WinB]::SetCursorPos([int]($c.X + ($tx - $c.X) * $i / 12), [int]($c.Y + ($ty - $c.Y) * $i / 12)) | Out-Null
    Start-Sleep -Milliseconds 20
  }
  Start-Sleep -Milliseconds 400
}
function Click([int]$cx, [int]$cy) {
  Move-Cursor $cx $cy; Start-Sleep -Milliseconds 700
  Assert-AppAt $cx $cy
  [WinB]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 200
  [WinB]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 1500
}
function Front {
  $p = Get-AppWindow
  [WinB]::ShowWindow($p.Handle, 9) | Out-Null
  [WinB]::SetWindowPos($p.Handle, [IntPtr](-1), $X, $Y, $W, $H, 0x40) | Out-Null
  [WinB]::SwitchToThisWindow($p.Handle, $true); [WinB]::SetForegroundWindow($p.Handle) | Out-Null
  Start-Sleep -Milliseconds 800
}
function Shot([string]$file) {
  $p = Get-AppWindow
  $r = New-Object WinB+RECT
  [WinB]::GetWindowRect($p.Handle, [ref]$r) | Out-Null
  $w = $r.R - $r.L; $h = $r.B - $r.T
  $bmp = New-Object System.Drawing.Bitmap $w, $h
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  # CopyFromScreen (e não PrintWindow) para incluir a superfície WebView2 composta sobre a janela.
  $g.CopyFromScreen($r.L, $r.T, 0, 0, (New-Object System.Drawing.Size $w, $h))
  $bmp.Save($file, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose()
  Write-Output "shot $w x $h at $($r.L),$($r.T) -> $file"
  if ($w -ne $W -or $h -ne $H) { Write-Output "AVISO: captura $w x $h difere de $W x $H; o browser_compare.py vai recusar" }
}

$orig = [System.Windows.Forms.Cursor]::Position

Get-AppProcs | Stop-Process -Force
$env:WARP_DATA_PROFILE = $DataProfile
$repo = Split-Path (Split-Path (Split-Path $Exe))
Start-Process $Exe -WorkingDirectory $repo
for ($i = 0; $i -lt 60; $i++) { Start-Sleep 1; if (Get-AppWindow) { break } }
$app = Get-AppWindow
if (-not $app) { Write-Output "NO WINDOW"; exit 1 }
[WinB]::ShowWindow($app.Handle, 9) | Out-Null
[WinB]::MoveWindow($app.Handle, $X, $Y, $W, $H, $true) | Out-Null
Start-Sleep 3
Write-Output "launched pid=$($app.Id)"

Front
Start-Sleep 3
Move-Cursor ($X + 700) ($Y + 500)
Start-Sleep 1

foreach ($pair in ($PreClicks -split ";" | Where-Object { $_.Trim() })) {
  $xy = $pair.Split(",")
  Click ([int]$xy[0]) ([int]$xy[1])
}

# PASSO OBRIGATÓRIO ANTES DA CAPTURA: a pane de navegador não abre sozinha. É preciso clicar no botão
# 'Navegador' da barra de abas (passe o centro do botão em -NavX/-NavY, em coordenadas de tela) ou despachar a
# ação correspondente no app. Sem -NavX/-NavY, use -ManualWaitSeconds para clicar à mão durante a espera; sem
# nenhum dos dois, a captura sai SEM a pane de navegador e a comparação não vale.
if ($NavX -ge 0 -and $NavY -ge 0) {
  Click $NavX $NavY
} elseif ($ManualWaitSeconds -gt 0) {
  Write-Output "aguardando $ManualWaitSeconds s: clique no botão 'Navegador' da barra de abas"
  Start-Sleep $ManualWaitSeconds
  Front
} else {
  Write-Output "AVISO: nem -NavX/-NavY nem -ManualWaitSeconds; a pane de navegador provavelmente NÃO está aberta"
}

# Estaciona o cursor sobre a área da página (mascarada na comparação) para não gerar hover no chrome.
Move-Cursor ($X + 900) ($Y + 600)
Start-Sleep -Milliseconds $SettleMs
Shot (Join-Path $OutDir "$Tag`_browser.png")

$p = Get-AppWindow
[WinB]::SetWindowPos($p.Handle, [IntPtr](-2), $X, $Y, $W, $H, 0x40) | Out-Null
[System.Windows.Forms.Cursor]::Position = $orig
if (-not $Keep) { Get-AppProcs | Stop-Process -Force }
