//! Low-level keyboard and mouse hooks. Callbacks stay tiny: decide, then post messages to the
//! main window. Never send (only post) from here.

use crate::app;
use crate::msg::*;
use crate::numpad::{Act, Key, VK_BACK, VK_ESCAPE, VK_NUMPAD0};
use crate::panel;
use crate::trigger::{self, Phase as MPhase};
use crate::util;
use crate::wheel;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicIsize};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, SendInput, ToUnicodeEx, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEINPUT, VIRTUAL_KEY, VK_CAPITAL, VK_CONTROL, VK_LMENU, VK_LWIN,
    VK_MBUTTON, VK_MENU, VK_NUMLOCK, VK_RETURN, VK_RMENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, KillTimer, PostMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx,
    WindowFromPoint, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Marks input we injected ourselves, so the hooks skip it. Spells "NONT".
pub const TAG: usize = 0x4E4F4E54;

static KBD_HOOK: AtomicIsize = AtomicIsize::new(0);
static MOUSE_HOOK: AtomicIsize = AtomicIsize::new(0);
/// The click that opened a swallowed press must also have its release swallowed.
static SWALLOWED_CLICK: AtomicBool = AtomicBool::new(false);

pub fn install() -> windows::core::Result<()> {
    unsafe {
        let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_proc), None, 0)?;
        KBD_HOOK.store(k.0 as isize, Relaxed);
    }
    Ok(())
}

/// The mouse hook is needed for the middle-button trigger and while the wheel is open.
pub fn set_mouse_hook(on: bool) {
    unsafe {
        let cur = MOUSE_HOOK.load(Relaxed);
        if on && cur == 0 {
            if let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) {
                MOUSE_HOOK.store(h.0 as isize, Relaxed);
            }
        } else if !on && cur != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(cur as *mut _));
            MOUSE_HOOK.store(0, Relaxed);
        }
    }
}

pub fn uninstall() {
    unsafe {
        let k = KBD_HOOK.swap(0, Relaxed);
        if k != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(k as *mut _));
        }
    }
    set_mouse_hook(false);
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

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 {
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if on_mouse(wp.0 as u32, m) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

fn modifiers_held() -> bool {
    unsafe { [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|v| GetAsyncKeyState(v.0 as i32) as u16 & 0x8000 != 0) }
}

fn main_hwnd() -> Option<HWND> {
    app::with(|a| a.hwnd)
}

fn post(msg: u32, wp: usize, lp: isize) {
    if let Some(h) = main_hwnd() {
        unsafe {
            let _ = PostMessageW(Some(h), msg, WPARAM(wp), LPARAM(lp));
        }
    }
}

/// Returns true when the key must be swallowed.
fn on_key(msg: u32, k: &KBDLLHOOKSTRUCT) -> bool {
    if k.dwExtraInfo == TAG {
        return false;
    }
    let vk = k.vkCode;
    let injected = k.flags.0 & LLKHF_INJECTED.0 != 0;
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    if !down && msg != WM_KEYUP && msg != WM_SYSKEYUP {
        return false;
    }

    if panel::DRAGGING.load(Relaxed) {
        return false;
    }
    // Keys with the wheel open: Esc closes, numpad digits type a code, Enter runs it.
    if wheel::ACTIVE.load(Relaxed) {
        if down {
            crate::trace!("hook key {:#04x} panel_open={} text={}", vk, panel::OPEN.load(Relaxed), panel::TEXT.load(Relaxed));
        }
        if panel::OPEN.load(Relaxed) && app::with(|a| !injected || a.accept_injected).unwrap_or(false) {
            if let Some(swallow) = panel_key(vk, down, k) {
                return swallow;
            }
        }
        let wheel_key = vk == VK_ESCAPE
            || (!wheel::TEXT_FOCUS.load(Relaxed)
                && ((VK_NUMPAD0 + 1..=0x69).contains(&vk) || vk == VK_BACK || vk == VK_RETURN.0 as u32));
        if wheel_key {
            let honour = app::with(|a| !injected || a.accept_injected).unwrap_or(false);
            if honour {
                if down {
                    post(if vk == VK_ESCAPE { WM_WHEEL_CLOSE } else { WM_WHEEL_KEY }, vk as usize, key_down(VK_CONTROL) as isize);
                }
                return true;
            }
        }
    }

    // Fast path: almost every key on the keyboard is not ours.
    let ours = (VK_NUMPAD0..=0x6F).contains(&vk)
        || vk == VK_BACK
        || vk == VK_ESCAPE
        || crate::numpad::BUSY.load(Relaxed);
    if !ours {
        return false;
    }

    let result = app::with(|a| {
        if injected && !a.accept_injected {
            return None;
        }
        if vk == VK_DIVIDE {
            return Some(slash(a, down, k.time));
        }
        let key = Key { vk, down, time: k.time };
        // Only look at the expensive conditions when 0 is about to start a command.
        let starts = vk == VK_NUMPAD0 || (a.numpad.mode == crate::numpad::Mode::Direct && crate::numpad::digit_of(vk).is_some());
        let allowed = if starts && down && a.numpad.is_idle() {
            a.cfg.numpad.enabled
                && !a.paused
                && !wheel::ACTIVE.load(Relaxed)
                && !modifiers_held()
                && !(a.cfg.general.disable_in_fullscreen && util::fullscreen_busy())
        } else {
            false
        };
        let before = a.numpad.phase;
        let out = a.numpad.on_key(key, allowed);
        if before != crate::numpad::Phase::Idle || allowed || out.swallow {
            crate::trace!("numpad vk={:#04x} down={} allowed={} {:?} -> {:?} swallow={}", vk, down, allowed, before, a.numpad.phase, out.swallow);
        }
        crate::numpad::BUSY.store(!a.numpad.is_idle(), Relaxed);
        Some((out, a.hwnd))
    });
    match result.flatten() {
        Some((out, hwnd)) => {
            exec(hwnd, out.acts);
            out.swallow
        }
        None => false,
    }
}

fn key_down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}

/// The character a key press types with the layout of the window in front.
fn typed_char(vk: u32, scan: u32) -> Option<char> {
    unsafe {
        let mut state = [0u8; 256];
        let altgr = key_down(VK_RMENU) && key_down(VK_CONTROL);
        if key_down(VK_SHIFT) {
            state[0x10] = 0x80;
        }
        if altgr {
            state[0x11] = 0x80;
            state[0x12] = 0x80;
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
            state[0x14] = 1;
        }
        if GetKeyState(VK_NUMLOCK.0 as i32) & 1 != 0 {
            state[0x90] = 1;
        }
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(tid);
        let mut buf = [0u16; 4];
        // Flag 4 leaves dead-key state untouched.
        let n = ToUnicodeEx(vk, scan, &state, &mut buf, 4, Some(layout));
        if n == 1 {
            char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
        } else {
            None
        }
    }
}

/// Keys while a panel is open. `None` leaves the key to the normal handling.
fn panel_key(vk: u32, down: bool, k: &KBDLLHOOKSTRUCT) -> Option<bool> {
    let ctrl = key_down(VK_CONTROL) as isize;
    if matches!(vk, 0x21..=0x24 | 0x26 | 0x28 | 0x2E) {
        if down {
            post(WM_PANEL_KEY, vk as usize, ctrl);
        }
        return Some(true);
    }
    if !panel::TEXT.load(Relaxed) {
        // Space picks a row, Ctrl+A picks all and Ctrl+C copies, where rows can be picked.
        let picks = panel::PASS.load(Relaxed) && (vk == 0x20 || (ctrl != 0 && matches!(vk, 0x41 | 0x43)));
        if picks && down {
            post(WM_PANEL_KEY, vk as usize, ctrl);
        }
        return picks.then_some(true);
    }
    if vk == VK_RETURN.0 as u32 || vk == VK_BACK || (vk == 0x56 && ctrl != 0) {
        if down {
            post(WM_PANEL_KEY, vk as usize, ctrl);
        }
        return Some(true);
    }
    let altgr = key_down(VK_RMENU) && ctrl != 0;
    if (ctrl != 0 && !altgr) || key_down(VK_LMENU) || key_down(VK_LWIN) || key_down(VK_RWIN) {
        return None;
    }
    let ch = typed_char(vk, k.scanCode)?;
    if down {
        post(WM_PANEL_CHAR, ch as usize, 0);
    }
    Some(true)
}

fn our_window_at(pt: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(pt);
        if h.0.is_null() {
            return false;
        }
        let mut buf = [0u16; 32];
        let n = GetClassNameW(h, &mut buf);
        let name = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        name.starts_with("Nonet")
    }
}

fn on_mouse(msg: u32, m: &MSLLHOOKSTRUCT) -> bool {
    if m.dwExtraInfo == TAG {
        return false;
    }
    if panel::DRAGGING.load(Relaxed) {
        return false;
    }
    let active = wheel::ACTIVE.load(Relaxed);
    if active && panel::contains(m.pt.x, m.pt.y) {
        let packed = ((m.pt.x & 0xFFFF) | (m.pt.y << 16)) as isize;
        match msg {
            WM_MOUSEMOVE => post(WM_PANEL_HOVER, 0, packed),
            WM_MOUSEWHEEL => {
                post(WM_PANEL_SCROLL, (m.mouseData >> 16) as u16 as usize, 0);
                return true;
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP if panel::PASS.load(Relaxed) => return false,
            WM_LBUTTONDOWN => {
                SWALLOWED_CLICK.store(true, Relaxed);
                post(WM_PANEL_CLICK, 0, packed);
                return true;
            }
            WM_RBUTTONDOWN => {
                SWALLOWED_CLICK.store(true, Relaxed);
                return true;
            }
            _ => {}
        }
    }
    match msg {
        WM_MOUSEMOVE => {
            if active {
                let s = wheel::slice_at_screen(m.pt.x, m.pt.y);
                if wheel::HOVER.swap(s, Relaxed) != s {
                    post(WM_WHEEL_HOVER, (s + 1) as usize, 0);
                }
            }
            false
        }
        WM_MOUSEWHEEL if active && wheel::inside_disc(m.pt.x, m.pt.y) => {
            post(WM_WHEEL_PAGE, ((m.mouseData >> 16) as u16 as i16 as i32 <= 0) as usize, 0);
            true
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => on_middle(msg == WM_MBUTTONDOWN, m.flags & 1 != 0),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if active => {
            if wheel::inside_disc(m.pt.x, m.pt.y) {
                SWALLOWED_CLICK.store(true, Relaxed);
                post(WM_WHEEL_CLICK, (wheel::slice_at_screen(m.pt.x, m.pt.y) + 1) as usize, 0);
                true
            } else {
                if !our_window_at(m.pt) {
                    post(WM_WHEEL_CLOSE, 0, 0);
                }
                false
            }
        }
        WM_LBUTTONUP | WM_RBUTTONUP => SWALLOWED_CLICK.swap(false, Relaxed),
        _ => false,
    }
}

fn excluded(list: &[String]) -> bool {
    match util::foreground_exe_name() {
        Some(name) => list.iter().any(|e| e.trim().eq_ignore_ascii_case(&name)),
        None => false,
    }
}

fn on_middle(down: bool, injected: bool) -> bool {
    let r = app::with(|a| {
        if injected && !a.accept_injected {
            return None;
        }
        let allowed = if down && a.middle.phase == MPhase::Idle {
            a.cfg.wheel.middle_enabled
                && !a.paused
                && !wheel::ACTIVE.load(Relaxed)
                && !excluded(&a.cfg.wheel.excluded_apps)
                && !(a.cfg.general.disable_in_fullscreen && util::fullscreen_busy())
        } else {
            false
        };
        a.middle.instant = a.cfg.wheel.middle_instant;
        let out = a.middle.on_button(down, allowed);
        Some((out, a.hwnd, a.cfg.wheel.middle_hold_ms))
    });
    match r.flatten() {
        Some((mut out, hwnd, hold)) => {
            // On a stalled PC Windows can give up waiting for the hook and deliver the press anyway.
            // Its release must then go through too, or the button stays down for every program.
            let stuck = !down && out.swallow && key_down(VK_MBUTTON);
            if stuck {
                out.swallow = false;
                out.acts.retain(|a| *a != trigger::Act::ReplayClick);
            }
            exec_mouse(hwnd, hold, out.acts);
            out.swallow
        }
        None => false,
    }
}

pub fn exec_mouse(hwnd: HWND, hold_ms: u32, acts: Vec<trigger::Act>) {
    for act in acts {
        unsafe {
            match act {
                trigger::Act::StartTimer => {
                    SetTimer(Some(hwnd), TIMER_MIDDLE_HOLD, hold_ms, None);
                }
                trigger::Act::StopTimer => {
                    let _ = KillTimer(Some(hwnd), TIMER_MIDDLE_HOLD);
                }
                // Our own hook sees this click too. Sent from this thread, the hook could not
                // answer in time and Windows would drop the press.
                trigger::Act::ReplayClick => {
                    std::thread::spawn(send_middle_click);
                }
                trigger::Act::OpenWheel => {
                    let _ = PostMessageW(Some(hwnd), WM_WHEEL_OPEN, WPARAM(0), LPARAM(0));
                }
                trigger::Act::ReleaseWheel => {
                    let _ = PostMessageW(Some(hwnd), WM_WHEEL_RELEASE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

fn send_middle_click() {
    let mk = |flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: flags, time: 0, dwExtraInfo: TAG } },
    };
    unsafe {
        SendInput(&[mk(MOUSEEVENTF_MIDDLEDOWN), mk(MOUSEEVENTF_MIDDLEUP)], std::mem::size_of::<INPUT>() as i32);
    }
}

const VK_DIVIDE: u32 = 0x6F;
/// A numpad / key-down was taken, so its release is taken too.
static SLASH_EATEN: AtomicBool = AtomicBool::new(false);

/// Numpad / opens Search. Left alone when it is part of a calculation being typed.
fn slash(a: &mut app::App, down: bool, time: u32) -> (crate::numpad::Out, HWND) {
    let mut out = crate::numpad::Out::default();
    if !down {
        out.swallow = SLASH_EATEN.swap(false, Relaxed);
        return (out, a.hwnd);
    }
    let free = a.cfg.search.numpad_slash
        && !a.paused
        && a.numpad.is_idle()
        && !a.numpad.typing_recent(time)
        && !modifiers_held()
        && !(a.cfg.general.disable_in_fullscreen && util::fullscreen_busy());
    if free {
        SLASH_EATEN.store(true, Relaxed);
        out.swallow = true;
        unsafe {
            let _ = PostMessageW(Some(a.hwnd), WM_SEARCH_TOGGLE, WPARAM(0), LPARAM(0));
        }
    }
    (out, a.hwnd)
}

/// Carries out the side effects of the numpad state machine. Only posts, never sends.
pub fn exec(hwnd: HWND, acts: Vec<Act>) {
    for act in acts {
        unsafe {
            match act {
                Act::Replay(keys) => send_keys(&keys),
                Act::StartTimer(ms) => {
                    SetTimer(Some(hwnd), TIMER_NUMPAD_HOLD, ms, None);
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
    format!("{:0>width$}", packed, width = len)
}
