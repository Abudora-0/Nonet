# End-to-end test of the wheel triggers with the real hooks (injected input).
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class In {
  [StructLayout(LayoutKind.Sequential)] struct MOUSEINPUT { public int dx, dy; public uint mouseData, flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Sequential)] struct KEYBDINPUT { public ushort vk, scan; public uint flags, time; public IntPtr extra; }
  [StructLayout(LayoutKind.Explicit)] struct U { [FieldOffset(0)] public MOUSEINPUT mi; [FieldOffset(0)] public KEYBDINPUT ki; }
  [StructLayout(LayoutKind.Sequential)] struct INPUT { public uint type; public U u; }
  [DllImport("user32.dll")] static extern uint SendInput(uint n, INPUT[] i, int size);
  [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  public static void Key(ushort vk, bool down) {
    var i = new INPUT[1]; i[0].type = 1; i[0].u.ki.vk = vk; i[0].u.ki.flags = down ? 0u : 2u;
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  public static void Mouse(uint flags) {
    var i = new INPUT[1]; i[0].type = 0; i[0].u.mi.flags = flags;
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  public static void MoveTo(int x, int y) {
    int w = System.Windows.Forms.Screen.PrimaryScreen.Bounds.Width, h = System.Windows.Forms.Screen.PrimaryScreen.Bounds.Height;
    var i = new INPUT[1]; i[0].type = 0; i[0].u.mi.dx = (int)((x + 0.5) * 65535 / w); i[0].u.mi.dy = (int)((y + 0.5) * 65535 / h);
    i[0].u.mi.flags = 0x8001 | 0x4000; // move + absolute + virtual desk
    i[0].u.mi.flags = 0x8001;
    SendInput(1, i, Marshal.SizeOf(typeof(INPUT)));
  }
  // Sinks installed before the agent so they run after it and swallow whatever survives.
  delegate IntPtr Proc(int code, IntPtr wp, IntPtr lp);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc p, IntPtr mod, uint tid);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int c, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string n);
  static Proc k1, k2; public static System.Text.StringBuilder Seen = new System.Text.StringBuilder();
  public static void InstallSinks() {
    k1 = (code, wp, lp) => { if (code == 0) { int msg = wp.ToInt32(); if (msg == 0x100 || msg == 0x104) { int vk = Marshal.ReadInt32(lp); Seen.Append("K" + vk.ToString("X") + " "); } int v = Marshal.ReadInt32(lp); if (v == 0xA4 || v == 0xC0) return CallNextHookEx(IntPtr.Zero, code, wp, lp); return (IntPtr)1; } return CallNextHookEx(IntPtr.Zero, code, wp, lp); };
    k2 = (code, wp, lp) => { if (code == 0) { int msg = wp.ToInt32(); if (msg == 0x207 || msg == 0x208) Seen.Append(msg == 0x207 ? "MD " : "MU "); if (msg == 0x201) Seen.Append("LD "); if (msg == 0x202) Seen.Append("LU "); if (msg != 0x200) return (IntPtr)1; } return CallNextHookEx(IntPtr.Zero, code, wp, lp); };
    SetWindowsHookEx(13, k1, GetModuleHandle(null), 0);
    SetWindowsHookEx(14, k2, GetModuleHandle(null), 0);
  }
  public static string Take() { var s = Seen.ToString(); Seen.Clear(); return s; }
}
"@ -ReferencedAssemblies System.Windows.Forms,System.Drawing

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

Get-Process nonet -ErrorAction SilentlyContinue | Stop-Process -Force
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
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name   [log: $(Log)] [seen: $([In]::Seen)]"; $script:fail++ } }

$scale = [In]::GetDpiForSystem() / 96.0
$cx = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Width / 2); $cy = [int]([Windows.Forms.Screen]::PrimaryScreen.Bounds.Height / 2)
$MD = 0x20; $MU = 0x40; $LD = 2; $LU = 4
function SlicePoint($k) { $a = $k * 45 * [Math]::PI / 180; @([int]($cx + 140 * $scale * [Math]::Sin($a)), [int]($cy - 140 * $scale * [Math]::Cos($a))) }
function Reset() { [In]::MoveTo($cx, $cy); Pump 80; ClearLog; [In]::Take() | Out-Null }

try {
  # 1. A quick middle click passes through as a normal click.
  Reset; [In]::Mouse($MD); Pump 60; [In]::Mouse($MU); Pump 300
  Check "quick middle click passes through" ((Log) -notmatch 'wheel open' -and [In]::Seen.ToString() -match 'MD' -and [In]::Seen.ToString() -match 'MU')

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
  [In]::Key(0x0D, $true); [In]::Key(0x0D, $false); Pump 1200
  Check "code 78 runs from the wheel" ((Test-Path $hits) -and ((Get-Content $hits).Trim() -eq 'hit-78'))
  Check "code digits swallowed" ([In]::Seen.ToString() -notmatch 'K67|K68')
}
finally { ClearLog; $all | Where-Object { $_ -match 'open|redraw|ready' } | Out-Host; Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue }
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
