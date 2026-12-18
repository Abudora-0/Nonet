# End-to-end test of stand-alone Search (numpad /) with the file index.
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Kb {
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] struct U { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
  [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public U u; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  public static void Key(ushort vk, bool down) {
    var i = new INPUT[1]; i[0].type = 1; i[0].u.ki.vk = vk; i[0].u.ki.flags = down ? 0u : 2u;
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  delegate IntPtr Proc(int code, IntPtr wp, IntPtr lp);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc p, IntPtr mod, uint tid);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int c, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string n);
  static Proc keep; public static System.Text.StringBuilder Typed = new System.Text.StringBuilder();
  // Swallows every key that survives the agent so nothing reaches a real app.
  public static void InstallSink() {
    keep = (code, wp, lp) => {
      if (code == 0) { int vk = Marshal.ReadInt32(lp); int msg = wp.ToInt32(); if (vk == 0x11 || vk == 0xA2 || vk == 0xA3) return CallNextHookEx(IntPtr.Zero, code, wp, lp); if (msg == 0x100 || msg == 0x104) Typed.Append(vk.ToString("x") + ","); return (IntPtr)1; }
      return CallNextHookEx(IntPtr.Zero, code, wp, lp);
    };
    SetWindowsHookEx(13, keep, GetModuleHandle(null), 0);
  }
}
"@

$work = Join-Path $env:TEMP "nonet-e2e-search"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$root = Join-Path $work "files"
New-Item -ItemType Directory (Join-Path $root "Projects\alpha") | Out-Null
$hits = Join-Path $work "hits.txt"
Set-Content (Join-Path $root "budget plan.cmd") "@echo hit-plan>> `"$hits`""
Set-Content (Join-Path $root "Projects\alpha\budget notes.cmd") "@echo hit-notes>> `"$hits`""
$cfg = Join-Path $work "config.toml"
$rootToml = $root.Replace('\', '/')
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[search]
roots = ["$rootToml"]
numpad_slash = true
"@ | Set-Content $cfg -Encoding utf8
$log = Join-Path $env:APPDATA "Nonet\nonet.log"
Remove-Item $log -ErrorAction SilentlyContinue

if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
[Kb]::InstallSink()
$env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"; $env:NONET_LOG = "1"
$agent = Start-Process $Exe -PassThru
Start-Sleep -Milliseconds 800

function Pump($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } }
function Press($vk, $holdMs = 25) { [Kb]::Key($vk, $true); Pump $holdMs; [Kb]::Key($vk, $false); Pump 25 }
function TypeText($s) { foreach ($c in $s.ToUpper().ToCharArray()) { Press ([int]$c) 20 } }
function Hits() { if (Test-Path $hits) { ((Get-Content $hits) | ForEach-Object { $_.Trim() }) -join ',' } else { '' } }
function WaitHits($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { Pump 20; if ((Hits) -ne '') { Pump 300; return } } }
function Log() { if (Test-Path $log) { Get-Content $log -Raw } else { '' } }
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:fail++ } }
$DIV = 0x6F; $ENTER = 0x0D; $ESC = 0x1B; $BACK = 0x08; $CTRL = 0x11

try {
  Pump 1800
  # 1. open, type, Enter opens the best match
  Press $DIV; Pump 500
  Check "numpad / opens the panel" ((Log) -match 'panel open Search')
  TypeText "budget"; Pump 2500
  Check "search used the index (log has source=index)" ((Log) -match 'source=index')
  Press $ENTER; Pump 800
  Check "Enter opens the best match" ((Log) -match 'search activate .*files\\budget plan\.cmd')

  # 2. folder scope: Ctrl+Enter on a folder searches inside it
  Pump 1500; Remove-Item $hits -ErrorAction SilentlyContinue
  Press $DIV; Pump 500
  TypeText "alpha"; Pump 1500
  [Kb]::Key($CTRL, $true); Press $ENTER; [Kb]::Key($CTRL, $false); Pump 600
  TypeText "budget"; Pump 1500
  Check "scoped search found one hit" ((Log) -match 'search q="budget" hits=1 source=index')
  Press $ENTER; Pump 800
  Check "scoped Enter opens the file inside the folder" ((Log) -match 'search activate .*alpha\\budget notes\.cmd')

  # 3. Esc closes, / opens again
  Pump 1500
  Press $DIV; Pump 400; Press $ESC; Pump 400
  $before = ([regex]::Matches((Log), 'panel open Search')).Count
  Press $DIV; Pump 500
  $after = ([regex]::Matches((Log), 'panel open Search')).Count
  Check "Esc closes, / opens again" ($after -eq $before + 1)
  Press $ESC; Pump 300
}
finally {
  Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue
}
if ($fail -gt 0) { "$fail check(s) failed"; Log | Select-Object -Last 40; exit 1 } else { "all checks passed" }
