//! Low-level keyboard hook. Callbacks stay tiny: decide, then post messages to the main window.

use crate::app;
use crate::msg::*;
use crate::numpad::{digit_of, Act, Key, VK_BACK, VK_ESCAPE, VK_NUMPAD0};
use crate::util;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, KillTimer, PostMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_INJECTED, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Marks input we injected ourselves, so the hooks skip it. Spells "NONT".
pub const TAG: usize = 0x4E4F4E54;

static mut KBD_HOOK: HHOOK = HHOOK(std::ptr::null_mut());

pub fn install() -> windows::core::Result<()> {
    unsafe {
        KBD_HOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), None, 0)?;
    }
    Ok(())
}

pub fn uninstall() {
    unsafe {
        let h = KBD_HOOK;
        if !h.0.is_null() {
            let _ = UnhookWindowsHookEx(h);
            KBD_HOOK = HHOOK(std::ptr::null_mut());
        }
    }
}

unsafe extern "system" fn kbd_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if on_key(wp.0 as u32, k) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

fn modifiers_held() -> bool {
    unsafe {
        [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|v| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0)
    }
}

/// Returns true when the key must be swallowed.
fn on_key(msg: u32, k: &KBDLLHOOKSTRUCT) -> bool {
    if k.dwExtraInfo == TAG {
        return false;
    }
    let vk = k.vkCode;
    // Fast path: almost every key on the keyboard is not ours.
    let ours = (VK_NUMPAD0..=0x69).contains(&vk) || vk == VK_BACK || vk == VK_ESCAPE;
    if !ours {
        return false;
    }
    let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    if !down && msg != WM_KEYUP && msg != WM_SYSKEYUP {
        return false;
    }

    let result = app::with(|a| {
        if injected && !a.accept_injected {
            return None;
        }
        let key = Key { vk, down, time: k.time };
        // Only look at the expensive conditions when 0 is about to start a command.
        let allowed = if vk == VK_NUMPAD0 && down && a.numpad.is_idle() {
            a.cfg.numpad.enabled
                && !a.paused
                && !modifiers_held()
                && !(a.cfg.general.disable_in_fullscreen && util::fullscreen_busy())
        } else {
            false
        };
        let out = a.numpad.on_key(key, allowed);
        Some((out, a.hwnd, a.cfg.numpad.hold_ms, a.numpad.code.clone()))
    });
    match result.flatten() {
        Some((out, hwnd, hold_ms, code)) => {
            exec(hwnd, hold_ms, &code, out.acts);
            out.swallow
        }
        None => false,
    }
}

/// Carries out the side effects of the state machine. Only posts, never sends.
pub fn exec(hwnd: HWND, hold_ms: u32, code: &str, acts: Vec<Act>) {
    for act in acts {
        unsafe {
            match act {
                Act::Replay(keys) => send_keys(&keys),
                Act::StartTimer => {
                    SetTimer(Some(hwnd), TIMER_NUMPAD_HOLD, hold_ms, None);
                    // Safety net in case the release of 0 is ever lost (e.g. secure desktop).
                    SetTimer(Some(hwnd), TIMER_NUMPAD_SAFETY, 60_000, None);
                }
                Act::StopTimer => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_HOLD);
                }
                Act::ShowPopup => {
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_POPUP, WPARAM(1), LPARAM(0));
                }
                Act::UpdatePopup => {
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_POPUP, WPARAM(2), LPARAM(0));
                }
                Act::HidePopup => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_SAFETY);
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_POPUP, WPARAM(0), LPARAM(0));
                }
                Act::Run(c) => {
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_RUN, WPARAM(c.len()), LPARAM(c.parse::<isize>().unwrap_or(0)));
                }
            }
        }
    }
    let _ = code;
}

pub fn send_keys(keys: &[(u32, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, down)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk as u16),
                    wScan: 0,
                    dwFlags: if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP },
                    time: 0,
                    dwExtraInfo: TAG,
                },
            },
        })
        .collect();
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn digit_code_from_msg(len: usize, packed: isize) -> String {
    let s = packed.to_string();
    let _ = digit_of;
    format!("{:0>width$}", s, width = len)
}
