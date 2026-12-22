# End-to-end test of Voice memo with its card, Create, Passwords and the tray click.
# Run with: powershell -STA -File tools\test-features.ps1 [-Exe path]
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe", [string]$Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"


Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Tray {
  [StructLayout(LayoutKind.Sequential)] struct R { public int l, t, r, b; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string c, string t);
  [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out R r);
  public static int Width(IntPtr h) { R r; GetClientRect(h, out r); return r.r; }
}
"@
$work = Join-Path $env:TEMP "nonet-e2e-features"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[wheel]
version = 2
slots = ["voice", "create", "passwords"]
[storage]
memo_dir = '$work\memos'
[[create]]
name = "Python script"
file = "main.py"
"@ | Set-Content $cfg -Encoding utf8
$logdir = Join-Path $work "appdata"; New-Item -ItemType Directory $logdir | Out-Null
$log = Join-Path $logdir "Nonet\nonet.log"
# A vault with a made-up password, sealed the way Nonet does it.
Add-Type -AssemblyName System.Security
$plain = [Text.Encoding]::UTF8.GetBytes("[[entry]]`nname = `"Test`"`nuser = `"me`"`nsecret = `"made-up-123`"`n")
New-Item -ItemType Directory (Join-Path $logdir "Nonet") | Out-Null
[IO.File]::WriteAllBytes((Join-Path $logdir "Nonet\passwords.bin"), [Security.Cryptography.ProtectedData]::Protect($plain, [Text.Encoding]::UTF8.GetBytes("Nonet quick passwords"), 'CurrentUser'))
$made = Join-Path $work "made"; New-Item -ItemType Directory $made | Out-Null
$rec = Join-Path $work "memos"

if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
[In]::InstallSinks()
$env:NONET_CREATE_DIR = $made; $env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"; $env:NONET_LOG = "1"; $env:APPDATA = $logdir
$agent = Start-Process $Exe -PassThru
Start-Sleep -Milliseconds 800

function Pump($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } }
function Log() { if (Test-Path $log) { (Get-Content $log) -join ' | ' } else { '' } }
function WaitLog($pat, $ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5; if ((Log) -match $pat) { return } } }
function ClearLog() { Remove-Item $log -ErrorAction SilentlyContinue }
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name   [log: $(Log)] [seen: $([In]::Seen)] [real input: $([In]::Real)]"; $script:fail++ } }
$scale = [In]::GetDpiForSystem() / 96.0
$cx = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Width / 2); $cy = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Height / 2)
function SlicePoint($k) { $a = $k * 45 * [Math]::PI / 180; @([int]($cx + 140 * $scale * [Math]::Sin($a)), [int]($cy - 140 * $scale * [Math]::Cos($a))) }
function Hotkey() { [In]::Key(0x12, $true); [In]::Key(0xC0, $true); [In]::Key(0xC0, $false); [In]::Key(0x12, $false) }
function Tap($vk) { [In]::Key($vk, $true); [In]::Key($vk, $false); Pump 60 }
function Click() { [In]::Mouse(2); Pump 30; [In]::Mouse(4); Pump 150 }
function OpenSlice($k, $pat) {
  [In]::MoveTo($cx, $cy); Pump 80; ClearLog; [In]::Take() | Out-Null
  Hotkey; WaitLog 'wheel open' 3000
  $p = SlicePoint $k; [In]::MoveTo($p[0], $p[1]); Pump 150; Click
  WaitLog $pat 3000
}

try {
  # Voice memo: start, record for a moment, stop from the same panel.
  OpenSlice 0 'panel open Voice'
  Check "voice panel opens" ((Log) -match 'panel open Voice')
  Tap 0x0D; WaitLog 'voice start' 3000
  Check "Enter starts a recording" ((Log) -match 'voice start' -or (Log) -match 'Could not record')
  if ((Log) -match 'voice start') {
    Check "recording card is shown" ((Log) -match 'pill shown')
    Check "card says where it is" ((Log) -match 'pill shown -?\d+ -?\d+ (\d+) (\d+)')
    Pump 1600
    OpenSlice 0 'panel open Voice'
    Tap 0x0D; WaitLog 'voice saved' 4000
    Check "card goes away after stopping" ((Log) -match 'pill hidden')
    $wav = Get-ChildItem $rec -Filter *.wav -ErrorAction SilentlyContinue | Select-Object -First 1
    Check "stopping saves a wav file" ($wav -and $wav.Length -gt 20000)
  } else { "SKIP  no microphone on this PC" }

  # The card: pause, move, save, and a second one that is thrown away.
  function Card() { $m = [regex]::Matches((Log), 'pill shown (-?\d+) (-?\d+) (\d+) (\d+)'); $g = $m[$m.Count - 1].Groups; @([int]$g[1].Value, [int]$g[2].Value, ([int]$g[3].Value / 404.0)) }
  function ClickCard($c, $x) { [In]::MoveTo([int]($c[0] + $x * $c[2]), [int]($c[1] + 52 * $c[2])); Pump 150; Click }
  function Record() { OpenSlice 0 'panel open Voice'; Tap 0x0D; WaitLog 'pill shown' 3000; Pump 500 }
  if ($wav) {
    [In]::PassLeft = $true
    Record; $c = Card
    ClickCard $c 217; Check "pause works" ((Log) -match 'voice paused true')
    ClickCard $c 217; Pump 300
    $x = [int]($c[0] + 60 * $c[2]); $y = [int]($c[1] + 52 * $c[2])
    [In]::MoveTo($x, $y); Pump 100; [In]::Mouse(2); Pump 60; [In]::MoveTo($x + 60, $y + 50); Pump 60; [In]::MoveTo($x + 120, $y + 90); Pump 100; [In]::Mouse(4); Pump 200
    $moved = @(($c[0] + 120), ($c[1] + 90), $c[2])
    ClickCard $moved 323; WaitLog 'voice saved' 4000
    Check "the card can be moved, and Save still works there" ((Log) -match 'voice saved')
    $count = @(Get-ChildItem $rec -Filter *.wav).Count
    Record; $c = Card
    Check "the card remembers its place" ([Math]::Abs($c[0] - $moved[0]) -le 2 -and [Math]::Abs($c[1] - $moved[1]) -le 2)
    ClickCard $c 255; Pump 200
    Check "one click on discard only asks" ((Log) -notmatch 'voice discarded')
    ClickCard $c 255; WaitLog 'voice discarded' 3000
    Check "the second one discards the memo" ((Log) -match 'voice discarded' -and @(Get-ChildItem $rec -Filter *.wav).Count -eq $count)
    [In]::PassLeft = $false
  }

  # Passwords: Enter copies, the secret stays out of the log and Windows is told not to keep it.
  OpenSlice 2 'panel open Passwords'
  Tap 0x0D; Pump 500
  $data = [Windows.Forms.Clipboard]::GetDataObject()
  Check "Enter copies the password" ([Windows.Forms.Clipboard]::GetText() -eq 'made-up-123')
  Check "it is marked private" ($data.GetDataPresent('ExcludeClipboardContentFromMonitorProcessing') -and $data.GetDataPresent('CanIncludeInClipboardHistory'))
  Check "the log never has it" ((Log) -notmatch 'made-up')
  $copied = [DateTime]::Now

  # Create: a typed name makes a folder, and a file keeps its extension.
  OpenSlice 1 'panel open Create'
  Check "create panel opens" ((Log) -match 'panel open Create')
  foreach ($vk in 0x50, 0x52, 0x4F) { Tap $vk }
  Tap 0x0D; WaitLog 'create ' 3000
  Check "typed name makes a folder" (Test-Path (Join-Path $made 'pro') -PathType Container)
  OpenSlice 1 'panel open Create'
  Tap 0x28; Tap 0x0D; WaitLog 'create ' 3000
  Check "text document is created" (Test-Path (Join-Path $made 'New text document.txt'))
  OpenSlice 1 'panel open Create'
  Tap 0x28; Tap 0x0D; WaitLog 'create ' 3000
  Check "a second one gets a free name" (Test-Path (Join-Path $made 'New text document (2).txt'))
  # A custom item from the config sits after the built-in rows; a typed name keeps its extension.
  OpenSlice 1 'panel open Create'
  foreach ($vk in 0x54, 0x4F, 0x4F, 0x4C) { Tap $vk }
  1..4 | ForEach-Object { Tap 0x28 }
  Tap 0x0D; WaitLog 'create ' 3000
  Check "custom item uses the typed name and its extension" (Test-Path (Join-Path $made 'tool.py'))
  # A whole file name makes exactly that file, with a sensible start.
  OpenSlice 1 'panel open Create'
  foreach ($vk in 0x41, 0x50, 0x50, 0xBE, 0x50, 0x59) { Tap $vk }
  Tap 0x0D; WaitLog 'create ' 3000
  $app = Join-Path $made 'app.py'
  Check "a typed file name makes that file" ((Test-Path $app) -and ((Get-Content $app -Raw) -match 'def main'))
  # The clipboard is cleared half a minute after the copy.
  $left = 32000 - ([DateTime]::Now - $copied).TotalMilliseconds; if ($left -gt 0) { Pump $left }
  Check "the password is gone after 30 seconds" ([Windows.Forms.Clipboard]::GetText() -ne 'made-up-123')

  # A double click on the tray icon: one settings window, filling the screen.
  if (Test-Path (Join-Path (Split-Path $Exe) 'nonet-settings.exe')) {
    $area = [Windows.Forms.Screen]::PrimaryScreen.WorkingArea
    $agentWnd = [Tray]::FindWindowW('NonetAgentWnd', [NullString]::Value)
    foreach ($ev in 0x201, 0x202, 0x203, 0x202) { [Tray]::PostMessageW($agentWnd, 0x8001, [IntPtr]0, [IntPtr]$ev) | Out-Null }
    for ($i = 0; $i -lt 150; $i++) { Pump 100; $h = [Tray]::FindWindowW([NullString]::Value, 'Nonet settings'); if ([Tray]::IsWindowVisible($h)) { break } }
    Pump 1500
    Check "tray click opens settings at full size" ([Tray]::IsZoomed($h) -and [Tray]::Width($h) -ge $area.Width)
    Check "only one settings program runs" (@(Get-Process nonet-settings).Count -eq 1)
    [Tray]::ShowWindow($h, 9) | Out-Null; Pump 300; [Tray]::ShowWindow($h, 6) | Out-Null; Pump 700
    [Tray]::PostMessageW($agentWnd, 0x8001, [IntPtr]0, [IntPtr]0x202) | Out-Null; Pump 3000
    Check "and again after it was minimized" ([Tray]::IsZoomed($h) -and [Tray]::Width($h) -ge $area.Width -and [Tray]::GetForegroundWindow() -eq $h)
    [Tray]::PostMessageW($h, 0x10, [IntPtr]0, [IntPtr]0) | Out-Null; Pump 1000
  }
} finally { [In]::ReleaseButtons();
  Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue
  
}
if ($fail -eq 0) { "all checks passed" } else { "$fail check(s) failed"; exit 1 }
