# Shows which key codes your keyboard sends, so we can see what Nonet sees.
# Press keys during the run. It only reads keys, it changes nothing.
param([int]$Seconds = 20)
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices; using System.Collections.Concurrent;
public static class Probe {
  delegate IntPtr Proc(int code, IntPtr wp, IntPtr lp);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Proc p, IntPtr mod, uint tid);
  [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int c, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern IntPtr GetModuleHandle(string n);
  static Proc keep; static IntPtr hook;
  public static ConcurrentQueue<string> Lines = new ConcurrentQueue<string>();
  public static void Start() {
    keep = (code, wp, lp) => {
      if (code == 0) {
        int msg = wp.ToInt32();
        if (msg == 0x100 || msg == 0x104) {
          int vk = Marshal.ReadInt32(lp); int scan = Marshal.ReadInt32(lp, 4); int flags = Marshal.ReadInt32(lp, 8);
          Lines.Enqueue(string.Format("vk=0x{0:X2} scan=0x{1:X2} extended={2} injected={3}", vk, scan, (flags & 1) != 0, (flags & 0x10) != 0));
        }
      }
      return CallNextHookEx(hook, code, wp, lp);
    };
    hook = SetWindowsHookEx(13, keep, GetModuleHandle(null), 0);
  }
  public static void Stop() { UnhookWindowsHookEx(hook); }
}
"@
[Probe]::Start()
"Press numpad 0, then 1, 1 now. Listening for $Seconds seconds..."
$end = [DateTime]::Now.AddSeconds($Seconds)
while ([DateTime]::Now -lt $end) {
  [Windows.Forms.Application]::DoEvents()
  $l = $null
  while ([Probe]::Lines.TryDequeue([ref]$l)) { $l }
  Start-Sleep -Milliseconds 10
}
[Probe]::Stop()
"Done."
