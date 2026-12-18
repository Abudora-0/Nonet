#![windows_subsystem = "windows"]
//! Tiny per-user installer. No admin rights: everything goes to the current user's folders.
//!
//! Flags: `--silent` skips every dialog, `--no-launch` does not start Nonet afterwards,
//! `--dir <path>` installs somewhere else (used by tests).

use std::path::{Path, PathBuf};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MessageBoxW, PostMessageW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, MB_OK, WM_CLOSE,
};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn message(text: &str, title: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
    let (t, c) = (wide(text), wide(title));
    unsafe { MessageBoxW(Some(HWND::default()), PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), flags) }
}

/// Yields (file name, bytes) for each packed file.
fn unpack() -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut at = 0usize;
    let rd = |at: &mut usize, n: usize| -> Result<&[u8], String> {
        let s = PAYLOAD.get(*at..*at + n).ok_or("The installer is damaged.")?;
        *at += n;
        Ok(s)
    };
    let u32le = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
    let count = u32le(rd(&mut at, 4)?);
    if count == 0 {
        return Err("This installer was built without Nonet inside it.".into());
    }
    let mut out = Vec::new();
    for _ in 0..count {
        let n = rd(&mut at, 1)?[0] as usize;
        let name = String::from_utf8_lossy(rd(&mut at, n)?).to_string();
        let raw_len = u32le(rd(&mut at, 4)?);
        let packed_len = u32le(rd(&mut at, 4)?);
        let packed = rd(&mut at, packed_len)?;
        let data = miniz_oxide::inflate::decompress_to_vec(packed).map_err(|_| "The installer is damaged.".to_string())?;
        if data.len() != raw_len {
            return Err("The installer is damaged.".into());
        }
        out.push((name, data));
    }
    Ok(out)
}

fn stop_running() {
    unsafe {
        if let Ok(h) = FindWindowW(w!("NonetAgentWnd"), None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
        }
    }
    // Give the agent a moment to leave, then make sure the exes are free to overwrite.
    use std::os::windows::process::CommandExt;
    std::thread::sleep(std::time::Duration::from_millis(600));
    for image in ["nonet.exe", "nonet-settings.exe"] {
        let _ = std::process::Command::new("taskkill").args(["/F", "/IM", image]).creation_flags(0x0800_0000).status();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
}

fn set_str(key: HKEY, name: PCWSTR, value: &str) {
    let v = wide(value);
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(key, name, None, REG_SZ, Some(bytes));
    }
}

fn register_uninstall(dir: &Path, size_kb: u32) {
    unsafe {
        let mut key = HKEY::default();
        let sub = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nonet");
        if RegCreateKeyExW(HKEY_CURRENT_USER, sub, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None).is_err() {
            return;
        }
        let exe = dir.join("nonet.exe");
        set_str(key, w!("DisplayName"), "Nonet");
        set_str(key, w!("DisplayVersion"), VERSION);
        set_str(key, w!("Publisher"), "Nonet");
        set_str(key, w!("InstallLocation"), &dir.to_string_lossy());
        set_str(key, w!("DisplayIcon"), &exe.to_string_lossy());
        set_str(key, w!("UninstallString"), &format!("\"{}\" --uninstall", exe.display()));
        for (name, val) in [(w!("NoModify"), 1u32), (w!("NoRepair"), 1u32), (w!("EstimatedSize"), size_kb)] {
            let _ = RegSetValueExW(key, name, None, REG_DWORD, Some(&val.to_le_bytes()));
        }
        let _ = RegCloseKey(key);
    }
}

/// Virtual key N in the low byte, Ctrl and Alt in the high byte.
const START_HOTKEY: u16 = 0x4E | ((0x02 | 0x04) << 8);

fn start_menu_link(target: &Path) -> windows::core::Result<()> {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let link = appdata.join(r"Microsoft\Windows\Start Menu\Programs\Nonet.lnk");
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let t = wide(&target.to_string_lossy());
        sl.SetPath(PCWSTR(t.as_ptr()))?;
        let d = wide(&target.parent().unwrap_or(Path::new("")).to_string_lossy());
        sl.SetWorkingDirectory(PCWSTR(d.as_ptr()))?;
        sl.SetDescription(w!("Nonet"))?;
        // Ctrl+Alt+N starts Nonet when it is closed, or opens its settings when it is running.
        sl.SetHotkey(START_HOTKEY)?;
        let file: IPersistFile = sl.cast()?;
        let l = wide(&link.to_string_lossy());
        file.Save(PCWSTR(l.as_ptr()), true)
    }
}

fn install(dir: &Path) -> Result<(), String> {
    let files = unpack()?;
    stop_running();
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let mut total = 0usize;
    for (name, data) in &files {
        total += data.len();
        std::fs::write(dir.join(name), data).map_err(|e| format!("Could not write {name}: {e}"))?;
    }
    let _ = start_menu_link(&dir.join("nonet.exe"));
    register_uninstall(dir, (total / 1024) as u32);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let silent = args.iter().any(|a| a == "--silent");
    let launch = !args.iter().any(|a| a == "--no-launch");
    let dir = args
        .iter()
        .position(|a| a == "--dir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Nonet"));

    if !silent {
        let ask = format!("Install Nonet {VERSION}?\n\nIt installs for your account only, in:\n{}\n\nNo admin rights needed.", dir.display());
        if message(&ask, "Nonet setup", MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
    }
    match install(&dir) {
        Ok(()) => {
            if launch {
                let _ = std::process::Command::new(dir.join("nonet.exe")).spawn();
            }
            if !silent {
                message("Nonet is installed and running in the tray.\n\nHold the middle mouse button, or press Alt + `, to open the wheel.", "Nonet setup", MB_OK | MB_ICONINFORMATION);
            }
        }
        Err(e) => {
            if !silent {
                message(&e, "Nonet setup", MB_OK | MB_ICONERROR);
            }
            std::process::exit(1);
        }
    }
}
