use crate::numpad::Numpad;
use crate::trigger::Middle;
use nonet_core::Config;
use std::cell::RefCell;
use windows::Win32::Foundation::HWND;

pub struct App {
    pub cfg: Config,
    pub hwnd: HWND,
    pub numpad: Numpad,
    pub middle: Middle,
    pub paused: bool,
    /// Test only: treat injected key events as real ones (NONET_ACCEPT_INJECTED=1).
    pub accept_injected: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn init(app: App) {
    APP.with(|a| *a.borrow_mut() = Some(app));
}

/// Runs `f` with the app state. Never call this from inside `f` again, and never send
/// (not post) messages while holding it, or the borrow will clash.
pub fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}
