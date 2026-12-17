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
[In]::SetProcessDPIAware() | Out-Null   # work in physical pixels like the agent
