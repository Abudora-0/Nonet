# Shared by the end-to-end tests: injected input plus sink hooks that keep keys away from real apps.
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
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long pt);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint f);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int i);
  public static string ClassAt(int x, int y) { var h = WindowFromPoint(((long)y << 32) | (uint)x); var sb = new System.Text.StringBuilder(64); GetClassName(h, sb, 64); var r = GetAncestor(h, 2); var t = new System.Text.StringBuilder(80); GetWindowText(r, t, 80); var c2 = new System.Text.StringBuilder(64); GetClassName(r, c2, 64); return sb.ToString() + " / root " + c2 + " '" + t + "' topmost=" + ((GetWindowLong(r, -20) & 8) != 0); }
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
  public static volatile bool PassLeft, PassMiddle; static Proc k1, k2; static readonly System.Text.StringBuilder log = new System.Text.StringBuilder();
  static void Note(string s) { lock (log) log.Append(s); }
  public static string Seen { get { lock (log) return log.ToString(); } }
  [StructLayout(LayoutKind.Sequential)] struct MSG { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
  [DllImport("user32.dll")] static extern int GetMessage(out MSG m, IntPtr h, uint a, uint b);
  // Mouse and keyboard use by a person during a test. It can move the pointer off a target, so a failure with it needs a rerun.
  public static int Real;
  public static void InstallSinks() {
    k1 = (code, wp, lp) => { if (code == 0) { if ((Marshal.ReadInt32(lp, 8) & 0x10) == 0) Real++; int msg = wp.ToInt32(); if (msg == 0x100 || msg == 0x104) { int vk = Marshal.ReadInt32(lp); Note("K" + vk.ToString("X") + " "); } int v = Marshal.ReadInt32(lp); if (v == 0xA4 || v == 0xC0 || v == 0xA2 || v == 0x11) return CallNextHookEx(IntPtr.Zero, code, wp, lp); return (IntPtr)1; } return CallNextHookEx(IntPtr.Zero, code, wp, lp); };
    k2 = (code, wp, lp) => { if (code == 0) { if ((Marshal.ReadInt32(lp, 12) & 1) == 0) Real++; int msg = wp.ToInt32(); if (msg == 0x207 || msg == 0x208) Note(msg == 0x207 ? "MD " : "MU "); if (msg == 0x201) Note("LD "); if (msg == 0x202) Note("LU "); if ((msg == 0x202 && GetAsyncKeyState(1) < 0) || (msg == 0x208 && GetAsyncKeyState(4) < 0)) return CallNextHookEx(IntPtr.Zero, code, wp, lp); if ((PassLeft && (msg == 0x201 || msg == 0x202)) || (PassMiddle && (msg == 0x207 || msg == 0x208))) return CallNextHookEx(IntPtr.Zero, code, wp, lp); if (msg != 0x200) return (IntPtr)1; } return CallNextHookEx(IntPtr.Zero, code, wp, lp); };
    // On a thread of their own: a thread that sends input cannot answer its own hooks in time, and Windows then drops the click.
    var ready = new System.Threading.ManualResetEvent(false);
    var t = new System.Threading.Thread(() => {
      SetWindowsHookEx(13, k1, GetModuleHandle(null), 0);
      SetWindowsHookEx(14, k2, GetModuleHandle(null), 0);
      ready.Set(); MSG g; while (GetMessage(out g, IntPtr.Zero, 0, 0) > 0) { }
    });
    t.IsBackground = true; t.Start(); ready.WaitOne();
  }
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  // Leaves no button held down for the person using the PC.
  [DllImport("user32.dll")] static extern short GetAsyncKeyState(int vk);
  public static bool Held(int vk) { return GetAsyncKeyState(vk) < 0; }
  public static void ReleaseButtons() { if (Held(1)) Mouse(4); if (Held(4)) Mouse(0x40); }
  [DllImport("ntdll.dll")] public static extern int NtSuspendProcess(IntPtr h);
  [DllImport("ntdll.dll")] public static extern int NtResumeProcess(IntPtr h);
  public static string Take() { lock (log) { var s = log.ToString(); log.Clear(); return s; } }
}
"@ -ReferencedAssemblies System.Windows.Forms,System.Drawing
[In]::SetProcessDPIAware() | Out-Null   # work in physical pixels like the agent
