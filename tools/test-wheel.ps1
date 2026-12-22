# End-to-end test of the wheel triggers with the real hooks (injected input).
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"

$work = Join-Path $env:TEMP "nonet-e2e-wheel"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$hits = Join-Path $work "hits.txt"; $cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[wheel]
middle_hold_ms = 200
[[shortcut]]
code = "78"
name = "t78"
kind = "app"
target = "cmd.exe"
args = '/c echo hit-78 >> "$hits"'
"@ | Set-Content $cfg -Encoding utf8
$logdir = Join-Path $work "appdata"; New-Item -ItemType Directory $logdir | Out-Null
$log = Join-Path $logdir "Nonet\nonet.log"

if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
[In]::InstallSinks()
$env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"; $env:NONET_LOG = "1"; $env:APPDATA = $logdir
$agent = Start-Process $Exe -PassThru
Start-Sleep -Milliseconds 800
function Pump($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } }
function WaitLog($pat, $ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5; if ((Log) -match $pat) { return } } }
function Log() { if (Test-Path $log) { (Get-Content $log) -join ' | ' } else { '' } }
$all = New-Object System.Collections.ArrayList
function ClearLog() { if (Test-Path $log) { [void]$script:all.AddRange(@(Get-Content $log)) }; Remove-Item $log -ErrorAction SilentlyContinue }
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name   [log: $(Log)] [seen: $([In]::Seen)] [real input: $([In]::Real)]"; $script:fail++ } }

$scale = [In]::GetDpiForSystem() / 96.0
$cx = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Width / 2); $cy = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Height / 2)
$MD = 0x20; $MU = 0x40; $LD = 2; $LU = 4
function SlicePoint($k) { $a = $k * 45 * [Math]::PI / 180; @([int]($cx + 140 * $scale * [Math]::Sin($a)), [int]($cy - 140 * $scale * [Math]::Cos($a))) }
function Reset() { [In]::MoveTo($cx, $cy); Pump 80; ClearLog; [In]::Take() | Out-Null }

try {
  # 1. A quick middle click passes through as a normal click.
  Reset; [In]::Mouse($MD); Pump 60; [In]::Mouse($MU); Pump 300
  Check "quick middle click passes through" ((Log) -notmatch 'wheel open' -and [In]::Seen.ToString() -match 'MD' -and [In]::Seen.ToString() -match 'MU')

  $lost = 0
  for ($i = 0; $i -lt 12; $i++) { [In]::Take() | Out-Null; [In]::Mouse($MD); Pump 50; [In]::Mouse($MU); Pump 200; if ([In]::Seen.ToString() -ne 'MD MU ') { $lost++ } }
  Check "twelve quick middle clicks all arrive (lost $lost)" ($lost -eq 0)

  # 2. Hold middle: wheel opens, middle is swallowed.
  Reset; [In]::Mouse($MD); WaitLog 'wheel open' 2500
  Check "hold opens the wheel" ((Log) -match 'wheel open')
  Check "middle press swallowed while holding" ([In]::Seen.ToString() -notmatch 'MD')
  # 3. Move to the Clipboard slice (index 2, right) and release: it activates.
  $p = SlicePoint 2; [In]::MoveTo($p[0], $p[1]); Pump 200
  [In]::Mouse($MU); Pump 400
  Check "release over slice selects Clipboard" ((Log) -match 'wheel activate Clipboard')
  Check "middle release swallowed" ([In]::Seen.ToString() -notmatch 'MU')
  # 4. Esc closes.
  [In]::Key(0x1B, $true); [In]::Key(0x1B, $false); Pump 300
  Check "Esc closes the wheel" ((Log) -match 'wheel close')

  # 5. Release in the dead center selects nothing and closes.
  Reset; [In]::Mouse($MD); WaitLog 'wheel open' 2500; [In]::Mouse($MU); Pump 400
  Check "release in center cancels" ((Log) -match 'wheel close' -and (Log) -notmatch 'activate')

  # 6. Hotkey Alt+` opens in click mode; a click on Shelf (index 6) selects it.
  Reset; [In]::Key(0x12, $true); [In]::Key(0xC0, $true); [In]::Key(0xC0, $false); [In]::Key(0x12, $false); Pump 500
  Check "Alt+` opens the wheel" ((Log) -match 'wheel open')
  $p = SlicePoint 6; [In]::MoveTo($p[0], $p[1]); Pump 150; [In]::Mouse($LD); Pump 30; [In]::Mouse($LU); Pump 300
  Check "click selects Shelf" ((Log) -match 'wheel activate Shelf')
  Check "wheel click not passed to apps" ([In]::Seen.ToString() -notmatch 'LD')
  # 7. Alt+` again toggles it closed.
  ClearLog; [In]::Key(0x12, $true); [In]::Key(0xC0, $true); [In]::Key(0xC0, $false); [In]::Key(0x12, $false); Pump 400
  Check "hotkey toggles closed" ((Log) -match 'wheel close')

  # 8. Typing a code with the wheel open (no 0 held), run on Enter.
  Reset; [In]::Key(0x12, $true); [In]::Key(0xC0, $true); [In]::Key(0xC0, $false); [In]::Key(0x12, $false); Pump 400
  [In]::Take() | Out-Null
  foreach ($d in 0x67, 0x68) { [In]::Key($d, $true); [In]::Key($d, $false); Pump 80 }
  [In]::Key(0x0D, $true); [In]::Key(0x0D, $false); for ($i = 0; $i -lt 50 -and -not (Test-Path $hits); $i++) { Pump 100 }; Pump 200
  Check "code 78 runs from the wheel" ((Test-Path $hits) -and ((Get-Content $hits).Trim() -eq 'hit-78'))
  Check "code digits swallowed" ([In]::Seen.ToString() -notmatch 'K67|K68')

  # 9. Windows lets the press through when the agent hangs. The button must not stay down.
  $f = New-Object Windows.Forms.Form; $f.TopMost = $true; $f.StartPosition = 'Manual'; $f.Text = 'Nonet test window'
  $f.Location = New-Object Drawing.Point ($cx - 200), ($cy - 150); $f.Size = New-Object Drawing.Size 400, 300; $f.Show(); Pump 200
  Reset; [In]::PassMiddle = $true; [In]::NtSuspendProcess($agent.Handle) | Out-Null
  try { [In]::Mouse($MD); Pump 700 } finally { [In]::NtResumeProcess($agent.Handle) | Out-Null }
  Pump 60; $through = [In]::Held(4); [In]::Mouse($MU); Pump 500
  Check "a hang leaves no button held down (press got through: $through)" (-not [In]::Held(4))
  [In]::ReleaseButtons(); [In]::PassMiddle = $false; $f.Close()
}
finally { [In]::ReleaseButtons(); ClearLog; $all | Where-Object { $_ -match 'open|redraw|ready' } | Out-Host; Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue }
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
