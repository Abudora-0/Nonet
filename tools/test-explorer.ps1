# End-to-end test of everything that touches File Explorer: pasting and dragging files into an open
# folder, Create in the window you are in, folder colors, and big files in Downloads.
# Works only in its own temp folders, and closes only the Explorer windows it opened.
# Run with: powershell -STA -File tools\test-explorer.ps1 [-Exe path]
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int c, bool r);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
}
"@
$work = Join-Path $env:TEMP "nonet-e2e-explorer"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$dirs = @{}; foreach ($n in 'from', 'one', 'two', 'downloads', 'appdata') { $dirs[$n] = Join-Path $work $n; New-Item -ItemType Directory $dirs[$n] | Out-Null }
Set-Content (Join-Path $dirs.from 'a.txt') 'a'; Set-Content (Join-Path $dirs.from 'b.txt') 'b'
fsutil file createnew (Join-Path $dirs.downloads 'big movie.mkv') 734003200 | Out-Null
(Get-Item (Join-Path $dirs.downloads 'big movie.mkv')).LastWriteTime = [DateTime]'2020-01-01'   # the server's date
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[wheel]
version = 2
slots = ["clipboard", "create", "downloads", "customize", "usage", "stats", "passwords", "voice", "search"]
"@ | Set-Content $cfg -Encoding utf8
$log = Join-Path $dirs.appdata "Nonet\nonet.log"
if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }

function Windows($dir) { @((New-Object -ComObject Shell.Application).Windows() | Where-Object { try { $_.Document.Folder.Self.Path -eq $dir } catch { $false } }) }
function ExplorerCount() { @((New-Object -ComObject Shell.Application).Windows()).Count }
function OpenFolder($dir, $x) {
  Start-Process explorer.exe $dir
  for ($i = 0; $i -lt 100; $i++) { Start-Sleep -Milliseconds 200; $w = @(Windows $dir); if ($w.Count) { break } }
  $h = [IntPtr]$w[0].HWND; [Win]::ShowWindow($h, 9) | Out-Null; [Win]::MoveWindow($h, $x, 40, 620, 620, $true) | Out-Null; $h
}
$one = OpenFolder $dirs.one 20
$two = OpenFolder $dirs.two 1240

[In]::InstallSinks()
$env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"; $env:NONET_LOG = "1"
$env:NONET_DOWNLOADS_DIR = $dirs.downloads; $env:APPDATA = $dirs.appdata
$agent = Start-Process $Exe -PassThru
Start-Sleep -Milliseconds 800

function Pump($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } }
function Log() { if (Test-Path $log) { (Get-Content $log) -join ' | ' } else { '' } }
function WaitLog($pat, $ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5; if ((Log) -match $pat) { return } } }
function WaitFile($p, $ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { Pump 50; if (Test-Path $p) { return $true } }; $false }
function ClearLog() { Remove-Item $log -ErrorAction SilentlyContinue }
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name   [log: $(Log)]"; $script:fail++ } }
$scale = [In]::GetDpiForSystem() / 96.0
$cx = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Width / 2); $cy = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Height / 2)
function SlicePoint($k) { $a = $k * 45 * [Math]::PI / 180; @([int]($cx + 140 * $scale * [Math]::Sin($a)), [int]($cy - 140 * $scale * [Math]::Cos($a))) }
function Hotkey() { [In]::Key(0x12, $true); [In]::Key(0xC0, $true); [In]::Key(0xC0, $false); [In]::Key(0x12, $false) }
function Tap($vk) { [In]::Key($vk, $true); [In]::Key($vk, $false); Pump 60 }
function Click() { [In]::Mouse(2); Pump 30; [In]::Mouse(4); Pump 150 }
function Front($h) { for ($i = 0; $i -lt 20; $i++) { [Win]::SetForegroundWindow($h) | Out-Null; Pump 100; if ([Win]::GetForegroundWindow() -eq $h) { return } } }
function OpenWheel($h) { Front $h; [In]::MoveTo($cx, $cy); Pump 80; ClearLog; Hotkey; WaitLog 'wheel open' 3000 }
function OpenSlice($h, $k, $pat) { OpenWheel $h; $p = SlicePoint $k; [In]::MoveTo($p[0], $p[1]); Pump 150; Click; WaitLog $pat 3000 }
function RowPoint($i) { $m = [regex]::Matches((Log), 'panel rect (-?\d+) (-?\d+) (\d+) (\d+)'); $g = $m[$m.Count - 1].Groups; @(([int]$g[1].Value + [int]([int]$g[3].Value / 2)), ([int]$g[2].Value + [int]((52 + 48 * $i + 24) * $scale))) }
function DragRowTo($i, $x, $y) {
  $r = RowPoint $i; [In]::MoveTo($r[0], $r[1]); Pump 200; [In]::Mouse(2); Pump 100
  [In]::MoveTo($r[0] - 30, $r[1] - 20); Pump 200
  foreach ($t in 0.3, 0.6, 0.9, 1) { [In]::MoveTo([int]($r[0] + ($x - $r[0]) * $t), [int]($r[1] + ($y - $r[1]) * $t)); Pump 150 }
  Pump 300; [In]::Mouse(4); Pump 500
}
function CopyFiles($files) { $c = New-Object Collections.Specialized.StringCollection; $files | ForEach-Object { $c.Add($_) | Out-Null }; for ($i = 0; $i -lt 15; $i++) { try { [Windows.Forms.Clipboard]::SetFileDropList($c); return } catch { Pump 200 } } }

try {
  # Paste copied files from the history into the folder window in front.
  CopyFiles @((Join-Path $dirs.from 'a.txt')); Pump 500
  CopyFiles @((Join-Path $dirs.from 'b.txt')); Pump 500
  OpenSlice $one 0 'panel rect'
  Check "history keeps copied files" ((Log) -match 'panel open Clipboard')
  Tap 0x20; Tap 0x28; Tap 0x20; Tap 0x0D
  $a = WaitFile (Join-Path $dirs.one 'a.txt') 5000; $b = WaitFile (Join-Path $dirs.one 'b.txt') 3000
  Check "two picked files are pasted into the folder" ($a -and $b)
  WaitLog 'explorer (selected|could)' 4000
  Check "the new files are selected there" ((Log) -match 'explorer selected 2')

  # Create in the window in front, without another window.
  $before = ExplorerCount
  OpenSlice $one 1 'panel open Create'
  foreach ($vk in 0x54, 0x4F, 0x44, 0x4F, 0xBE, 0x54, 0x58, 0x54) { Tap $vk }
  Tap 0x0D
  Check "Create makes the file in the open folder" (WaitFile (Join-Path $dirs.one 'todo.txt') 3000)
  WaitLog 'explorer (selected|could)' 4000; Pump 700
  Check "it is selected in that same window" ((Log) -match 'explorer selected 1')
  Check "no other Explorer window opens" ((ExplorerCount) -eq $before)

  # Drag a big download out of the panel.
  [In]::PassLeft = $true
  OpenSlice $two 2 'panel rect'
  Check "downloads panel opens" ((Log) -match 'panel open Downloads')
  DragRowTo 0 1550 590
  Check "a big old-dated download is listed and dragged" ((Log) -match 'drag out 1 files, first .*big movie\.mkv')
  Check "it lands in the other folder" (WaitFile (Join-Path $dirs.two 'big movie.mkv') 5000)
  # And a file out of the clipboard history, which must stay where it was.
  OpenSlice $two 0 'panel rect'
  DragRowTo 0 1550 590
  Check "a file can be dragged out of the clipboard panel" (WaitFile (Join-Path $dirs.two 'b.txt') 4000)
  Check "its original stays" (Test-Path (Join-Path $dirs.from 'b.txt'))
  [In]::PassLeft = $false

  # Color the open folder, then put it back.
  $ini = Join-Path $dirs.two 'desktop.ini'
  Front $two; @(Windows $dirs.two)[0].Document.SelectedItems() | ForEach-Object { @(Windows $dirs.two)[0].Document.SelectItem($_, 0) }
  OpenSlice $two 3 'panel open Customize'
  Tap 0x0D; WaitLog 'customize done' 5000; Pump 300
  Check "a folder gets a color" ((Get-Content $ini -Force -Raw -ErrorAction SilentlyContinue) -match 'IconResource')
  OpenSlice $two 3 'panel open Customize'
  Tap 0x0D; WaitLog 'customize done' 5000; Pump 300
  Check "and its own icon back" (-not (Test-Path $ini))

  # The panels that only show things, and the second page.
  OpenSlice $one 4 'panel open Usage'; Pump 900
  Check "usage opens" ((Log) -match 'panel open Usage')
  Tap 0x1B; Pump 200
  OpenSlice $one 5 'panel open Stats'; Tap 0x1B; Pump 200
  Check "stats opens" ((Log) -match 'panel open Stats')
  OpenSlice $one 6 'panel open Passwords'; Tap 0x1B; Pump 200
  Check "passwords opens" ((Log) -match 'panel open Passwords')
  OpenWheel $one; Click
  Check "a click in the middle turns the page" ((Log) -match 'wheel page 1')
  $p = SlicePoint 0; [In]::MoveTo($p[0], $p[1]); Pump 150; Click; WaitLog 'panel open Search' 3000
  Check "the second page works" ((Log) -match 'panel open Search')
  Tap 0x1B; Pump 200
  Check "still running" (-not $agent.HasExited)
}
finally { [In]::ReleaseButtons();
  [In]::PassLeft = $false
  Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue
  # Explorer can ignore the first request while it is still busy with the last check.
  for ($i = 0; $i -lt 50; $i++) {
    $left = @(Windows $dirs.one) + @(Windows $dirs.two); if (-not $left.Count) { break }
    $left | ForEach-Object { try { $_.Quit() } catch {} }; Start-Sleep -Milliseconds 200
  }
  if ($left.Count) { "$($left.Count) test window(s) could not be closed" }
}
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
