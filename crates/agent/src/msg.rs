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
pub const WM_WHEEL_HOVER: u32 = WM_APP + 11; // wparam: slice + 1, 0 for none
pub const WM_WHEEL_CLICK: u32 = WM_APP + 12; // wparam: slice + 1, 0 for none
pub const WM_PANEL_HOVER: u32 = WM_APP + 13; // lparam: screen point, packed x | y << 16
pub const WM_PANEL_CLICK: u32 = WM_APP + 14; // lparam: screen point, packed
pub const WM_PANEL_SCROLL: u32 = WM_APP + 15; // wparam: wheel delta as i16
pub const WM_PANEL_CHAR: u32 = WM_APP + 16; // wparam: character
pub const WM_PANEL_KEY: u32 = WM_APP + 17; // wparam: vk, lparam: 1 when Ctrl is held
pub const WM_ICONS_READY: u32 = WM_APP + 18;
pub const WM_INDEX: u32 = WM_APP + 19; // wparam: 1 when the scan has finished
pub const WM_SEARCH_TOGGLE: u32 = WM_APP + 20;
pub const WM_DOWNLOADS: u32 = WM_APP + 22; // the recent downloads scan finished
pub const WM_VOICE_STOP: u32 = WM_APP + 21; // from the recording card's Stop button

pub const TIMER_NUMPAD_HOLD: usize = 1;
pub const TIMER_MIDDLE_HOLD: usize = 2;
pub const TIMER_NUMPAD_SAFETY: usize = 3;
pub const TIMER_MESSAGE_HIDE: usize = 4;

pub const HOTKEY_WHEEL: i32 = 1;
pub const TRAY_UID: u32 = 1;
pub const TIMER_TRIM: usize = 5;
pub const TIMER_PANEL_REFRESH: usize = 6;
pub const TIMER_INDEX_DROP: usize = 7;
