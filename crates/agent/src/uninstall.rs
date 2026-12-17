//! `nonet.exe --uninstall`: removes the per-user install. Settings in %APPDATA%\Nonet are kept.
use crate::util::wide;
use windows::core::{w, PCWSTR};
use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteKeyValueW, HKEY_CURRENT_USER};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, MessageBoxW, PostMessageW, IDYES, MB_ICONQUESTION, MB_YESNO, WM_CLOSE,
};

pub fn run(silent: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent().map(|p| p.to_path_buf()) else { return };
    // Never wipe a folder that is not our own install (for example a build output folder).
    let ours = dir.file_name().is_some_and(|n| n == "Nonet") && dir.join("nonet-settings.exe").exists();

    if !silent {
        let text = wide("Remove Nonet from this PC?\n\nYour settings in %APPDATA%\\Nonet are kept.");
        let ask = unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Uninstall Nonet"), MB_YESNO | MB_ICONQUESTION) };
        if ask != IDYES {
            return;
        }
    }

    unsafe {
        if let Ok(h) = FindWindowW(w!("NonetAgentWnd"), None) {
            let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
        }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), w!("Nonet"));
        let _ = RegDeleteKeyW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nonet"));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let _ = std::fs::remove_file(std::path::Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs\Nonet.lnk"));
    }
    kill("nonet-settings.exe");
    if ours {
        // The running exe cannot delete itself: let a detached shell do it after we exit.
        use std::os::windows::process::CommandExt;
        let clean: std::path::PathBuf = dir.components().collect();
        let cmd = format!("/c ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"", clean.display());
        let _ = std::process::Command::new("cmd").raw_arg(cmd).creation_flags(0x0800_0000 | 0x0000_0008).spawn();
    }
}

fn kill(image: &str) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("taskkill").args(["/F", "/IM", image]).creation_flags(0x0800_0000).status();
}
