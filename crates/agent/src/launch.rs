use crate::util::{pcwstr, wide};
use nonet_core::{Kind, Shortcut};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn expand(s: &str) -> String {
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let w = wide(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(pcwstr(&w), None);
        if n == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; n as usize];
        ExpandEnvironmentStringsW(pcwstr(&w), Some(&mut buf));
        crate::util::from_wide(&buf)
    }
}

/// Opens a path, URL, app or `shell:` target the way Explorer would. Returns false on failure.
pub fn open(target: &str, args: &str) -> bool {
    let target = expand(target);
    let t = wide(&target);
    let a = wide(args);
    let verb = wide("open");
    let dir: Option<Vec<u16>> = std::path::Path::new(&target)
        .parent()
        .filter(|p| p.is_dir())
        .map(|p| wide(&p.to_string_lossy()));
    unsafe {
        let r = ShellExecuteW(
            None,
            pcwstr(&verb),
            pcwstr(&t),
            if args.is_empty() { PCWSTR::null() } else { pcwstr(&a) },
            dir.as_ref().map(|d| pcwstr(d)).unwrap_or(PCWSTR::null()),
            SW_SHOWNORMAL,
        );
        r.0 as isize > 32
    }
}

pub fn show_in_folder(path: &str) {
    let arg = format!("/select,\"{}\"", path);
    open("explorer.exe", &arg);
}

pub fn run(s: &Shortcut) -> bool {
    match s.kind {
        Kind::App | Kind::File | Kind::Folder | Kind::Url => open(&s.target, &s.args),
    }
}
