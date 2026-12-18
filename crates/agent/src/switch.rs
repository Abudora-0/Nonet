//! Switch: a list of open windows to jump to.

use crate::panel::{Content, IconSpec, Row};
use std::cell::RefCell;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
struct Win {
    hwnd: isize,
    title: String,
    exe: String,
}

thread_local! {
    static ALL: RefCell<Vec<Win>> = const { RefCell::new(Vec::new()) };
    static SHOWN: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    let list = &mut *(lp.0 as *mut Vec<Win>);
    if !IsWindowVisible(h).as_bool() || h == crate::wheel::previous_window() {
        return true.into();
    }
    let len = GetWindowTextLengthW(h);
    if len == 0 {
        return true.into();
    }
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let owned = GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false);
    if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
        return true.into();
    }
    if owned && ex & WS_EX_APPWINDOW.0 == 0 {
        return true.into();
    }
    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
    if cloaked != 0 {
        return true.into();
    }
    let mut buf = [0u16; 32];
    let n = GetClassNameW(h, &mut buf);
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    if class.starts_with("Nonet") || class == "Progman" || class == "WorkerW" || class == "Shell_TrayWnd" {
        return true.into();
    }
    let mut t = vec![0u16; len as usize + 1];
    let n = GetWindowTextW(h, &mut t);
    let title = String::from_utf16_lossy(&t[..n.max(0) as usize]);
    let exe = crate::util::exe_of_window(h).unwrap_or_default();
    list.push(Win { hwnd: h.0 as isize, title, exe });
    true.into()
}

pub fn reset() {
    let mut list: Vec<Win> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut list as *mut _ as isize));
    }
    ALL.with(|a| *a.borrow_mut() = list);
}

pub fn content(query: &str) -> Content {
    let q = query.trim().to_lowercase();
    let shown: Vec<Win> = ALL.with(|a| {
        a.borrow().iter().filter(|w| q.is_empty() || w.title.to_lowercase().contains(&q) || w.exe.to_lowercase().contains(&q)).cloned().collect()
    });
    SHOWN.with(|s| *s.borrow_mut() = shown.iter().map(|w| w.hwnd).collect());
    crate::trace!("switch list {} windows", shown.len());
    let rows = shown
        .iter()
        .map(|w| {
            let app = w.exe.trim_end_matches(".exe").trim_end_matches(".EXE").to_string();
            Row { icon: IconSpec::Shell { kind: nonet_core::Kind::App, target: w.exe.clone(), name: app.clone() }, title: w.title.clone(), sub: app, right: String::new(), removable: false }
        })
        .collect();
    Content {
        title: "Switch".into(),
        input: Some("Switch to a window".into()),
        rows,
        empty: ("No matching windows".into(), "Open windows show up here. Type to filter them.".into()),
        footer: "Enter or click switches to the window.".into(),
        ..Default::default()
    }
}

pub fn activate(idx: usize) {
    let Some(h) = SHOWN.with(|s| s.borrow().get(idx).copied()) else { return };
    let hwnd = HWND(h as *mut _);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // Windows only lets the foreground process change focus; a tap on Alt satisfies that.
        let alt = |up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_MENU,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: crate::hooks::TAG,
                },
            },
        };
        SendInput(&[alt(false), alt(true)], std::mem::size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}
