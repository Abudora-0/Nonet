# End-to-end test of Apps, Media, Quick note, Switch and the Shelf (including a drop mid-drag).
# Run with: powershell -STA -File tools\test-m5.ps1 [-Exe path]
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe", [string]$Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"
Add-Type @"
using System; using System.Threading; using System.Windows.Forms; using System.Drawing;
// A drag source and a drop target to stand in for Explorer.
public static class DragProbe {
  [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int c, uint f);
  // Keeps the test windows above everything else, including other topmost windows.
  static void Pin(Form f) { var tm = new System.Windows.Forms.Timer { Interval = 100 }; tm.Tick += (s, e) => SetWindowPos(f.Handle, (IntPtr)(-1), 0, 0, 0, 0, 0x13); tm.Start(); }
  public static string Dropped = ""; public static string Effect = "none"; public static bool Started;
  public static void StartTarget(int x, int y) {
    var ready = new ManualResetEvent(false);
    var t = new Thread(() => {
      var f = new Form { AllowDrop = true, FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Location = new Point(x, y), Size = new Size(300, 200), TopMost = true, ShowInTaskbar = false };
      f.DragEnter += (s, e) => { e.Effect = e.Data.GetDataPresent(DataFormats.FileDrop) ? DragDropEffects.Copy : DragDropEffects.None; };
      f.DragDrop += (s, e) => { Dropped = string.Join("|", (string[])e.Data.GetData(DataFormats.FileDrop)); };
      f.Shown += (s, e) => ready.Set(); Pin(f); f.Show(); Application.Run(f);
    });
    t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start(); ready.WaitOne(5000);
  }
  // The drag starts from a real mouse press on this window, the way it does in Explorer.
  public static void StartSource(string path, int cx, int cy) {
    var ready = new ManualResetEvent(false);
    var t = new Thread(() => {
      var f = new Form { FormBorderStyle = FormBorderStyle.None, StartPosition = FormStartPosition.Manual, Location = new Point(cx - 30, cy - 30), Size = new Size(60, 60), TopMost = true, ShowInTaskbar = false, BackColor = Color.Red };
      f.MouseDown += (s, e) => { Started = true; var r = f.DoDragDrop(new DataObject(DataFormats.FileDrop, new string[] { path }), DragDropEffects.Copy); Effect = r.ToString(); f.Close(); };
      f.Shown += (s, e) => { Info = f.Bounds.ToString() + " visible=" + f.Visible + " top=" + f.TopMost; ready.Set(); }; Pin(f); f.Show(); Application.Run(f);
    });
    t.SetApartmentState(ApartmentState.STA); t.IsBackground = true; t.Start(); Ready = ready.WaitOne(5000);
  }
  public static bool Ready; public static string Info = "";
}
"@ -ReferencedAssemblies System.Windows.Forms,System.Drawing

$work = Join-Path $env:TEMP "nonet-e2e-m5"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$ran = Join-Path $work "ran.txt"
Set-Content (Join-Path $work "echo.cmd") "@echo ran> `"$ran`""
$dragFile = Join-Path $work "drag-me.txt"; Set-Content $dragFile "hello"
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[shelf]
keep_between_runs = false
[[pinned]]
name = "Echo"
target = '$work\echo.cmd'
"@ | Set-Content $cfg -Encoding utf8
$logdir = Join-Path $work "appdata"; New-Item -ItemType Directory $logdir | Out-Null
$log = Join-Path $logdir "Nonet\nonet.log"
$notes = Join-Path $logdir "Nonet\notes.txt"

if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
[In]::InstallSinks()
$env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"; $env:NONET_LOG = "1"; $env:APPDATA = $logdir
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
function PanelRect() { $m = [regex]::Matches((Log), 'panel rect (-?\d+) (-?\d+) (\d+) (\d+)'); if ($m.Count -eq 0) { return $null }; $g = $m[$m.Count - 1].Groups; @([int]$g[1].Value, [int]$g[2].Value, [int]$g[3].Value, [int]$g[4].Value) }
function RowPoint($i) { $r = PanelRect; @(($r[0] + [int]($r[2] / 2)), ($r[1] + [int]((52 + 48 * $i + 24) * $scale))) }
function ClickRow($i) { $p = RowPoint $i; [In]::MoveTo($p[0], $p[1]); Pump 150; Click }
function CloseWheel() { [In]::Key(0x1B, $true); [In]::Key(0x1B, $false); Pump 300 }

try {
  if ($Only -ne 'shelf') {
  # Apps: the pinned entry launches.
  OpenSlice 4 'panel rect'
  Check "apps panel opens" ((Log) -match 'panel open Apps')
  ClickRow 0; Pump 1500
  Check "clicking a pinned app launches it" (Test-Path $ran)

  # Media: a media key is sent and the wheel stays open.
  OpenSlice 5 'panel rect'
  ClickRow 0; Pump 300
  Check "play/pause sends the media key" ([In]::Seen.ToString() -match 'KB3')
  Check "wheel stays open after a media action" ((Log) -notmatch 'wheel close')
  CloseWheel

  # Quick note: typed text is saved on Ctrl+Enter.
  OpenSlice 7 'panel open Note'
  foreach ($vk in 0x48, 0x45, 0x4C, 0x4C, 0x4F, 0x20, 0x4E, 0x4F, 0x54, 0x45) { Tap $vk }
  [In]::Key(0x11, $true); Pump 40; [In]::Key(0x0D, $true); [In]::Key(0x0D, $false); [In]::Key(0x11, $false)
  WaitLog 'note saved' 3000; Pump 300
  Check "note text is typed and saved" ((Test-Path $notes) -and ((Get-Content $notes -Raw) -match 'hello note'))
  Check "note keys are swallowed" ([In]::Seen.ToString() -notmatch 'K48|K4C|K4F')
  Check "wheel closes after saving" ((Log) -match 'wheel close')

  # Switch lists open windows.
  $other = New-Object Windows.Forms.Form; $other.Text = 'Nonet test window'; $other.StartPosition = 'Manual'; $other.Location = New-Object Drawing.Point 40, 40; $other.Size = New-Object Drawing.Size 320, 200; $other.Show(); Pump 200
  $other.SendToBack(); Pump 100
  OpenSlice 1 'switch list'
  Check "switch lists windows" ((Log) -match 'switch list [1-9]\d* windows')
  $other.Close()
  CloseWheel

  }
  # Shelf: drop a file onto the Shelf slice while another drag is running.
  [In]::PassLeft = $true
  [DragProbe]::StartSource($dragFile, $cx, $cy); Pump 500
  [In]::MoveTo($cx, $cy); Pump 100; ClearLog; [In]::Take() | Out-Null
  [In]::Mouse(2); Pump 300                      # left button down on the source window starts the drag
  [In]::MoveTo($cx + 5, $cy + 5); Pump 100
  [In]::Mouse(0x20); WaitLog 'wheel open' 3000  # hold the middle button: the wheel opens mid-drag
  Check "wheel opens while a drag is running" ((Log) -match 'wheel open')
  $p = SlicePoint 6; [In]::MoveTo($p[0], $p[1]); Pump 200
  [In]::Mouse(4); WaitLog 'shelf added' 3000    # release over the Shelf slice: drop
  Check "drop on the Shelf slice adds the file" ((Log) -match 'shelf added, 1 items')
  Pump 300; Check "drag source reports a copy" ([DragProbe]::Effect -eq 'Copy')
  [In]::Mouse(0x40); WaitLog 'panel open Shelf' 3000   # release middle over the slice: opens the Shelf panel
  Check "releasing over the slice opens the Shelf" ((Log) -match 'panel open Shelf')

  # Drag a row out of the panel onto another window.
  [DragProbe]::StartTarget(60, 60); Pump 300
  $row = RowPoint 0
  [In]::MoveTo($row[0], $row[1]); Pump 200
  [In]::Mouse(2); Pump 100
  [In]::MoveTo($row[0] - 30, $row[1] - 30); Pump 100
  [In]::MoveTo(200, 150); Pump 300
  [In]::MoveTo(210, 160); Pump 300
  [In]::Mouse(4); Pump 800
  Check "dragging a row out drops the file on another window" ([DragProbe]::Dropped -eq $dragFile)
  [In]::PassLeft = $false
  CloseWheel
}
finally { [In]::ReleaseButtons(); [In]::PassLeft = $false; Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue; Get-Process | Where-Object { $_.MainWindowTitle -eq '' -and $_.ProcessName -eq 'nonet' } | Out-Null }
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
