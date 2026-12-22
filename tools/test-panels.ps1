# End-to-end test of the Clipboard and Search panels with real hooks and injected input.
# Run with: powershell -STA -File tools\test-panels.ps1 [-Exe path]
param([string]$Exe = "$PSScriptRoot\..\target\debug\nonet.exe")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\e2e-input.ps1"
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Threading; using System.Text;
// Minimal stand-in for voidtools Everything: answers EVERYTHING_IPC_COPYDATAQUERYW over WM_COPYDATA.
public static class FakeEverything {
  delegate IntPtr WndProc(IntPtr h, uint m, IntPtr w, IntPtr l);
  [StructLayout(LayoutKind.Sequential)] struct CDS { public IntPtr dwData; public int cbData; public IntPtr lpData; }
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] struct WC { public uint style; public WndProc proc; public int cb, wb; public IntPtr inst, icon, cur, bg; public string menu, cls; }
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref WC c);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(uint ex, string cls, string name, uint st, int x, int y, int w, int h, IntPtr p, IntPtr m, IntPtr i, IntPtr a);
  [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMessage(out IntPtr msg, IntPtr h, uint a, uint b);
  [DllImport("user32.dll")] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
  static WndProc keep; static IntPtr hwnd; public static string Dir = "";
  public static string LastQuery = "";
  static IntPtr Proc(IntPtr h, uint m, IntPtr w, IntPtr l) {
    if (m == 0x4A) {
      var c = (CDS)Marshal.PtrToStructure(l, typeof(CDS));
      if (c.dwData.ToInt64() == 2) {
        int replyHwnd = Marshal.ReadInt32(c.lpData, 0), replyId = Marshal.ReadInt32(c.lpData, 4);
        LastQuery = Marshal.PtrToStringUni(c.lpData + 20);
        string[] names = { "run-me.cmd", "second.txt" }; string[] dirs = { Dir, Dir }; uint[] flags = { 0, 0 };
        var strs = new StringBuilder(); int head = 28 + 12 * 2; var offs = new int[4]; int pos = head;
        var buf = new byte[head + 2000]; int[] fo = new int[2], po = new int[2];
        for (int i = 0; i < 2; i++) {
          fo[i] = pos; foreach (char ch in names[i]) { buf[pos++] = (byte)ch; buf[pos++] = (byte)(ch >> 8); } pos += 2;
          po[i] = pos; foreach (char ch in dirs[i]) { buf[pos++] = (byte)ch; buf[pos++] = (byte)(ch >> 8); } pos += 2;
        }
        Action<int, uint> put = (o, v) => { BitConverter.GetBytes(v).CopyTo(buf, o); };
        put(0, 0); put(4, 2); put(8, 2); put(12, 0); put(16, 2); put(20, 2); put(24, 0);
        for (int i = 0; i < 2; i++) { put(28 + 12 * i, flags[i]); put(32 + 12 * i, (uint)fo[i]); put(36 + 12 * i, (uint)po[i]); }
        IntPtr mem = Marshal.AllocHGlobal(pos);
        Marshal.Copy(buf, 0, mem, pos);
        var reply = new CDS { dwData = (IntPtr)replyId, cbData = pos, lpData = mem };
        IntPtr rp = Marshal.AllocHGlobal(Marshal.SizeOf(typeof(CDS)));
        Marshal.StructureToPtr(reply, rp, false);
        SendMessageW((IntPtr)replyHwnd, 0x4A, h, rp);
        Marshal.FreeHGlobal(rp); Marshal.FreeHGlobal(mem);
        return (IntPtr)1;
      }
    }
    return DefWindowProcW(h, m, w, l);
  }
  public static void Start(string dir) {
    Dir = dir; var ready = new ManualResetEvent(false);
    var t = new Thread(() => {
      keep = Proc; var wc = new WC { proc = keep, cls = "EVERYTHING_TASKBAR_NOTIFICATION" };
      RegisterClassW(ref wc);
      hwnd = CreateWindowExW(0, "EVERYTHING_TASKBAR_NOTIFICATION", "", 0, 0, 0, 0, 0, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
      ready.Set(); IntPtr msg;
      while (GetMessage(out msg, IntPtr.Zero, 0, 0) > 0) { }
    });
    t.IsBackground = true; t.SetApartmentState(ApartmentState.STA); t.Start(); ready.WaitOne();
  }
  public static void Stop() { if (hwnd != IntPtr.Zero) { SendMessageW(hwnd, 0x10, IntPtr.Zero, IntPtr.Zero); hwnd = IntPtr.Zero; } }
}
"@

$work = Join-Path $env:TEMP "nonet-e2e-panels"; Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue; New-Item -ItemType Directory $work | Out-Null
$ran = Join-Path $work "ran.txt"
Set-Content (Join-Path $work "run-me.cmd") "@echo ran> `"$ran`""
$cfg = Join-Path $work "config.toml"
@"
[general]
start_with_windows = false
disable_in_fullscreen = false
[search]
roots = ["$($work.Replace('\', '/'))"]
"@ | Set-Content $cfg -Encoding utf8
$logdir = Join-Path $work "appdata"; New-Item -ItemType Directory $logdir | Out-Null
$log = Join-Path $logdir "Nonet\nonet.log"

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
# Everything is pasted into this window, never into whatever the person has open.
$target = New-Object Windows.Forms.Form; $target.Text = 'Nonet test window'; $target.TopMost = $true; $target.StartPosition = 'Manual'
$target.Location = New-Object Drawing.Point 40, 40; $target.Size = New-Object Drawing.Size 320, 200
function FrontTarget() {
  if (-not $target.Visible) { $target.Show(); Pump 200 }
  for ($i = 0; $i -lt 5 -and [In]::GetForegroundWindow() -ne $target.Handle; $i++) { $was = [In]::PassLeft; [In]::PassLeft = $true; [In]::MoveTo(200, 160); Pump 80; Click; [In]::PassLeft = $was }
  if ([In]::GetForegroundWindow() -ne $target.Handle) { throw 'the test window could not be brought to the front' }
}
function OpenSlice($k, $pat) {
  FrontTarget
  [In]::MoveTo($cx, $cy); Pump 80; ClearLog; [In]::Take() | Out-Null
  Hotkey; WaitLog 'wheel open' 3000
  $p = SlicePoint $k; [In]::MoveTo($p[0], $p[1]); Pump 150; Click
  WaitLog $pat 3000
}
function PanelRect() { $m = [regex]::Matches((Log), 'panel rect (-?\d+) (-?\d+) (\d+) (\d+)'); if ($m.Count -eq 0) { return $null }; $g = $m[$m.Count - 1].Groups; @([int]$g[1].Value, [int]$g[2].Value, [int]$g[3].Value, [int]$g[4].Value) }
function SetClip($t) { for ($i = 0; $i -lt 15; $i++) { try { [Windows.Forms.Clipboard]::SetDataObject($t, $true, 5, 50); return } catch { Pump 200 } } throw 'clipboard stayed locked' }
function ClickRow($i) { $r = PanelRect; $x = $r[0] + [int]($r[2] / 2); $y = $r[1] + [int]((52 + 48 * $i + 24) * $scale); [In]::MoveTo($x, $y); Pump 150; Click }

try {
  # Clipboard history.
  SetClip "alpha-one"; WaitLog 'clipboard stored' 2000
  Pump 300; SetClip "beta-two"; Pump 500
  Check "text copies are stored" ((Log) -match 'clipboard stored, 2 items')
  ClearLog
  $d = New-Object Windows.Forms.DataObject
  $d.SetText("secret-pw"); $d.SetData("ExcludeClipboardContentFromMonitorProcessing", [byte[]](1, 0, 0, 0))
  for ($i = 0; $i -lt 15; $i++) { try { [Windows.Forms.Clipboard]::SetDataObject($d, $true, 5, 50); break } catch { Pump 200 } }; Pump 600
  Check "private content is skipped" ((Log) -notmatch 'clipboard stored')
  SetClip "beta-two"; Pump 500   # moves beta-two back to the top
  OpenSlice 2 'panel rect'
  Check "clipboard panel opens" ((Log) -match 'panel open Clipboard')
  [In]::PassLeft = $true                                  # this panel takes real clicks
  ClickRow 1                                              # second row is alpha-one
  [In]::PassLeft = $false
  WaitLog 'clipboard paste' 2000; Pump 400
  Check "clicking a row pastes that item" ((Log) -match 'clipboard paste 1' -and [Windows.Forms.Clipboard]::GetText() -eq 'alpha-one')
  Check "Ctrl+V was sent" ([In]::Seen.ToString() -match 'KA2|K11' -and [In]::Seen.ToString() -match 'K56')
  Check "wheel closes after pasting" ((Log) -match 'wheel close')

  # Several rows at once: Space picks, Enter pastes them in the order they were picked.
  SetClip "gamma-three"; Pump 500
  OpenSlice 2 'panel rect'
  Tap 0x20; Tap 0x28; Tap 0x20
  Check "Space picks rows" ((Log) -match 'panel picked \[0, 1\]')
  Tap 0x0D; WaitLog 'clipboard paste' 2000; Pump 400
  Check "picked texts are pasted together" ([Windows.Forms.Clipboard]::GetText() -match '^gamma-three\r\n(alpha-one|beta-two)$')

  # Search with a stand-in for Everything.
  [FakeEverything]::Start($work)
  OpenSlice 0 'panel open Search'
  Check "search panel opens with recents" ((Log) -match 'search q="" ')
  foreach ($vk in 0x52, 0x45, 0x50) { Tap $vk }
  WaitLog 'search q="rep"' 2000
  Check "typed letters reach the panel" ((Log) -match 'search q="rep" hits=2 source=everything')
  Check "typed letters are swallowed" ([In]::Seen.ToString() -notmatch 'K52|K45|K50')
  Check "Everything received the query" ([FakeEverything]::LastQuery -eq 'rep')
  Tap 0x08; WaitLog 'search q="re"' 2000
  Check "backspace edits the query" ((Log) -match 'search q="re" ')
  Tap 0x0D; WaitLog 'search activate' 2000; for ($i = 0; $i -lt 60 -and -not (Test-Path $ran); $i++) { Pump 100 }
  Check "Enter opens the first result" ((Log) -match 'search activate .*run-me.cmd' -and (Test-Path $ran))
  Check "wheel closes after opening" ((Log) -match 'wheel close')

  # Without Everything the panel says so and falls back to recents.
  [FakeEverything]::Stop(); Pump 300
  OpenSlice 0 'panel open Search'
  foreach ($vk in 0x52, 0x45) { Tap $vk }
  WaitLog 'source=index' 4000
  Check "falls back to the file index when Everything is missing" ((Log) -match 'search q="re" hits=\d+ source=index')
  [In]::Key(0x1B, $true); [In]::Key(0x1B, $false); Pump 300
  Check "Esc closes the wheel and panel" ((Log) -match 'wheel close')
}
finally { [In]::ReleaseButtons(); Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue }
if ($fail -gt 0) { "$fail check(s) failed"; exit 1 } else { "all checks passed" }
