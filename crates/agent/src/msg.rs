//! Custom window messages and ids shared inside the agent.
pub const WM_APP: u32 = 0x8000;
pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_RELOAD: u32 = WM_APP + 2;
pub const WM_NUMPAD_POPUP: u32 = WM_APP + 3; // wparam: 0 hide, 1 show, 2 update
pub const WM_NUMPAD_RUN: u32 = WM_APP + 4;
pub const WM_WHEEL_OPEN: u32 = WM_APP + 5; // wparam: 0 hold mode, 1 click mode; lparam: packed point
pub const WM_WHEEL_RELEASE: u32 = WM_APP + 6;
pub const WM_WHEEL_CLOSE: u32 = WM_APP + 7;
pub const WM_WHEEL_KEY: u32 = WM_APP + 8; // wparam: vk
pub const WM_SHOW_SETTINGS: u32 = WM_APP + 9;
pub const WM_PANEL_DONE: u32 = WM_APP + 10;
pub const WM_WHEEL_HOVER: u32 = WM_APP + 11; // wparam: slice + 1, 0 for none
pub const WM_WHEEL_CLICK: u32 = WM_APP + 12; // wparam: slice + 1, 0 for none

pub const TIMER_NUMPAD_HOLD: usize = 1;
pub const TIMER_MIDDLE_HOLD: usize = 2;
pub const TIMER_NUMPAD_SAFETY: usize = 3;
pub const TIMER_MESSAGE_HIDE: usize = 4;

pub const HOTKEY_WHEEL: i32 = 1;
pub const TRAY_UID: u32 = 1;
pub const TIMER_TRIM: usize = 5;
