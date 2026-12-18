# End-to-end test of Voice memo and Create.
# Run with: powershell -STA -File tools\test-features.ps1 [-Exe path]
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe", [string]$Only = '')
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"


$work = Join-Path $env:TEMP "nonet-e2e-features"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[wheel]
slots = ["voice", "create"]
[storage]
memo_dir = '$work\memos'
[[create]]
name = "Python script"
file = "main.py"
"@ | Set-Content $cfg -Encoding utf8
$logdir = Join-Path $work "appdata"; New-Item -ItemType Directory $logdir | Out-Null
$log = Join-Path $logdir "Nonet\nonet.log"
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
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name   [log: $(Log)] [seen: $([In]::Seen)]"; $script:fail++ } }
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
    Pump 1600
    OpenSlice 0 'panel open Voice'
    Tap 0x0D; WaitLog 'voice saved' 4000
    Check "card goes away after stopping" ((Log) -match 'pill hidden')
    $wav = Get-ChildItem $rec -Filter *.wav -ErrorAction SilentlyContinue | Select-Object -First 1
    Check "stopping saves a wav file" ($wav -and $wav.Length -gt 20000)
  } else { "SKIP  no microphone on this PC" }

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
} finally {
  Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue
  
}
if ($fail -eq 0) { "all checks passed" } else { "$fail check(s) failed"; exit 1 }
