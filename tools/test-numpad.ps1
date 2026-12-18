# End-to-end test of the numpad launcher with the real keyboard hook.
# Needs NONET_ACCEPT_INJECTED so the agent treats SendInput events as real keys.
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe", [string]$Mode = "hold")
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
  // Sink: installed BEFORE the agent so it runs after it. It records every key that
  // survives the agent and swallows it, so nothing reaches a real app during the test.
  delegate IntPtr Proc(int code, IntPtr wp, IntPtr lp);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc p, IntPtr mod, uint tid);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int c, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string n);
  static Proc keep; public static System.Text.StringBuilder Typed = new System.Text.StringBuilder();
  public static void InstallSink() {
    keep = (code, wp, lp) => {
      if (code == 0) {
        int vk = Marshal.ReadInt32(lp); int msg = wp.ToInt32();
        if (msg == 0x100 || msg == 0x104) {
          if (vk >= 0x60 && vk <= 0x69) Typed.Append((char)('0' + vk - 0x60));
          else if (vk >= 0x30 && vk <= 0x39) Typed.Append("top" + (char)vk);
          // Other keys (the real keyboard in use) are not part of the test.
        }
        return (IntPtr)1;
      }
      return CallNextHookEx(IntPtr.Zero, code, wp, lp);
    };
    SetWindowsHookEx(13, keep, GetModuleHandle(null), 0);
  }
  public static string Take() { var s = Typed.ToString(); Typed.Clear(); return s; }
}
"@

$work = Join-Path $env:TEMP "nonet-e2e"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$hits = Join-Path $work "hits.txt"
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[numpad]
hold_ms = 150
mode = "$Mode"
wait_ms = 600
"@ | Set-Content $cfg -Encoding utf8
foreach ($c in '1','12','123','2','78') {
  @"

[[shortcut]]
code = "$c"
name = "t$c"
kind = "app"
target = "cmd.exe"
args = '/c echo hit-$c >> "$hits"'
"@ | Add-Content $cfg -Encoding utf8
}

if (Get-Process nonet -ErrorAction SilentlyContinue) { Write-Host "Quit the running Nonet first: this test would clash with it."; exit 3 }
[Kb]::InstallSink()
$env:NONET_CONFIG = $cfg; $env:NONET_ACCEPT_INJECTED = "1"; $env:NONET_NO_AUTOSTART = "1"
$agent = Start-Process $Exe -PassThru
Start-Sleep -Milliseconds 800


function Pump($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { [Windows.Forms.Application]::DoEvents(); Start-Sleep -Milliseconds 5 } }
function Press($vk, $holdMs = 25) { [Kb]::Key($vk, $true); Pump $holdMs; [Kb]::Key($vk, $false); Pump 25 }
$N0 = 0x60
function Hold0($digits, $holdBefore = 350, $holdAfter = 150) {
  [Kb]::Key($N0, $true); Pump $holdBefore
  foreach ($d in $digits) { Press (0x60 + $d) }
  Pump $holdAfter; [Kb]::Key($N0, $false); Pump 400
}
$fail = 0
function Check($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:fail++ } }
function WaitHits($ms) { $end = [DateTime]::Now.AddMilliseconds($ms); while ([DateTime]::Now -lt $end) { Pump 20; if ((Hits) -ne '') { Pump 300; return } } }
function Fresh() { Pump 1500; Remove-Item $hits -ErrorAction SilentlyContinue }
function Hits() { if (Test-Path $hits) { ((Get-Content $hits) | ForEach-Object { $_.Trim() }) -join ',' } else { '' } }

try {
  if ($Mode -eq 'hold') {
    # 1. quick tap types a normal 0
    [Kb]::Take() | Out-Null; Press $N0 60; Pump 200
    Check "quick tap types 0 (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '0')

    # 2. 0300 typed fast types all four characters
    [Kb]::Take() | Out-Null
    [Kb]::Key($N0,$true); Pump 40; Press 0x63 20; [Kb]::Key($N0,$false); Pump 30
    Press $N0 40; Press $N0 40; Pump 300
    Check "0300 typed normally (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '0300')

    # 3. hold 0, type 1 2, release -> runs code 12, nothing typed
    Pump 1000; [Kb]::Take() | Out-Null; Hold0 @(1,2); WaitHits 4000
    Check "code 12 runs (hits '$(Hits)')" ((Hits) -eq 'hit-12')
    Check "command keys not typed (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '')

    # 4. prefix codes coexist: 1 runs on its own
    Remove-Item $hits -ErrorAction SilentlyContinue; Hold0 @(1); WaitHits 4000
    Check "code 1 runs alone (hits '$(Hits)')" ((Hits) -eq 'hit-1')

    # 5. three digits
    Remove-Item $hits -ErrorAction SilentlyContinue; Hold0 @(1,2,3); WaitHits 4000
    Check "code 123 runs (hits '$(Hits)')" ((Hits) -eq 'hit-123')

    # 6. unknown code runs nothing
    Remove-Item $hits -ErrorAction SilentlyContinue; Hold0 @(9,9); Pump 800
    Check "unknown code runs nothing (hits '$(Hits)')" ((Hits) -eq '')

    # 7. held with no digits then released does nothing
    Remove-Item $hits -ErrorAction SilentlyContinue; [Kb]::Take() | Out-Null; Hold0 @() 500; Pump 500
    Check "held without digits does nothing" ((Hits) -eq '' -and [Kb]::Typed.ToString() -eq '')

    # 8. Esc cancels
    Remove-Item $hits -ErrorAction SilentlyContinue
    [Kb]::Key($N0,$true); Pump 350; Press 0x61; Press 0x1B; Pump 100; [Kb]::Key($N0,$false); Pump 800
    Check "Esc cancels (hits '$(Hits)')" ((Hits) -eq '')

    # 9. Backspace removes a digit: 1, Backspace, 2 -> code 2
    Remove-Item $hits -ErrorAction SilentlyContinue
    [Kb]::Key($N0,$true); Pump 350; Press 0x61; Press 0x08; Press 0x62; Pump 100; [Kb]::Key($N0,$false); WaitHits 4000
    Check "Backspace edits the code (hits '$(Hits)')" ((Hits) -eq 'hit-2')

    # 10. top row digits are ignored by the launcher
    [Kb]::Take() | Out-Null; [Kb]::Key($N0,$true); Pump 350; Press 0x31; Pump 100; [Kb]::Key($N0,$false); Pump 600
    Check "top row 1 not swallowed (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq 'top1')
  } elseif ($Mode -eq 'direct') {
    # direct mode: no 0, the digits of a code run it
    Fresh; Press 0x67 40; Press 0x68 40; WaitHits 3000
    Check "78 runs without 0 (hits '$(Hits)')" ((Hits) -eq 'hit-78')
    Check "digits not typed (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '')

    Fresh; Press 0x62; WaitHits 3000
    Check "code 2 runs alone (hits '$(Hits)')" ((Hits) -eq 'hit-2')

    Fresh; Press 0x61; Press 0x62; WaitHits 3000
    Check "12 runs (hits '$(Hits)')" ((Hits) -eq 'hit-12')

    Fresh; Press 0x61; Press 0x62; Press 0x63; WaitHits 3000
    Check "123 runs at once (hits '$(Hits)')" ((Hits) -eq 'hit-123')

    Fresh; Press 0x61; WaitHits 3000
    Check "1 runs after the pause (hits '$(Hits)')" ((Hits) -eq 'hit-1')

    Fresh; [Kb]::Take() | Out-Null; Press 0x65; Press 0x66; Pump 1200
    Check "unknown digits type normally (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '56')
    Check "unknown digits run nothing" ((Hits) -eq '')

    Fresh; [Kb]::Take() | Out-Null; Pump 1000; Press 0x61; Press 0x65; Pump 1200
    Check "1 then 5 types 15 (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '15')

    [Kb]::Take() | Out-Null; Pump 1000
    Press 0x61 40; Press $N0 40; Press $N0 40; Press 0x65 40; Pump 1200
    Check "1005 types normally (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '1005')
  } else {
    # tap mode: tap 0, then type the code
    [Kb]::Take() | Out-Null; Press $N0 60; Pump 2300
    Check "lone tap still types 0 after the wait (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '0')

    Fresh; [Kb]::Take() | Out-Null
    Press $N0 60; Pump 250; Press 0x61; Press 0x62; WaitHits 4000
    Check "tap 0 then 12 runs after a pause (hits '$(Hits)')" ((Hits) -eq 'hit-12')
    Check "no literal 0 or digits typed (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '')

    Fresh
    Press $N0 60; Pump 200; Press 0x61; Press 0x62; Press 0x63; WaitHits 4000
    Check "three digits run at once (hits '$(Hits)')" ((Hits) -eq 'hit-123')

    Fresh
    Press $N0 60; Pump 200; Press 0x61; Press 0x0D; WaitHits 4000
    Check "Enter runs the code (hits '$(Hits)')" ((Hits) -eq 'hit-1')

    Fresh
    Press $N0 60; Pump 200; Press 0x61; Press 0x1B; Pump 1500
    Check "Esc cancels (hits '$(Hits)')" ((Hits) -eq '')

    Fresh
    Press $N0 60; Pump 1100; Press 0x61; Press 0x62; WaitHits 4000
    Check "slow first digit still counts (hits '$(Hits)')" ((Hits) -eq 'hit-12')

    Fresh
    Press $N0 250; Pump 200; Press 0x61; Press 0x62; WaitHits 4000
    Check "long press, release, then digits (hits '$(Hits)')" ((Hits) -eq 'hit-12')

    if ($Mode -eq 'either') {
      Fresh; Hold0 @(7,8); WaitHits 4000
      Check "hold still works in either mode (hits '$(Hits)')" ((Hits) -eq 'hit-78')
    }

    [Kb]::Take() | Out-Null
    Press 0x61 40; Press $N0 40; Press $N0 40; Press 0x65 40; Pump 1200
    Check "1005 types normally (got '$([Kb]::Typed)')" ([Kb]::Typed.ToString() -eq '1005')
  }
}
finally {
  Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue
}
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
