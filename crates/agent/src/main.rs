#![windows_subsystem = "windows"]

mod app;
mod autostart;
mod hooks;
mod hotkey;
mod launch;
mod msg;
mod numpad;
mod tray;
mod util;

use app::App;
use msg::*;
use nonet_core::{Config, Kind, Shortcut};
use numpad::Numpad;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("NonetAgentWnd");

fn main() {
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\NonetAgent"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Already running: ask the first instance to open settings.
            if let Ok(h) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(h), WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }

        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Nonet"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .expect("window");

        let cfg = load_or_create_config();
        let hold = cfg.numpad.hold_ms;
        app::init(App {
            cfg,
            hwnd,
            numpad: Numpad::new(hold),
            paused: false,
            accept_injected: std::env::var_os("NONET_ACCEPT_INJECTED").is_some(),
        });
        apply_config(hwnd);
        tray::add(hwnd, false);
        if let Err(e) = hooks::install() {
            util::log(&format!("hook failed: {e}"));
        }

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        hooks::uninstall();
    }
}

fn load_or_create_config() -> Config {
    let path = nonet_core::paths::config_file();
    if path.exists() {
        return Config::load_from(&path);
    }
    let mut cfg = Config::default();
    let sample = |code: &str, name: &str, kind: Kind, target: &str| Shortcut {
        code: code.into(),
        name: name.into(),
        kind,
        target: target.into(),
        args: String::new(),
    };
    cfg.shortcuts = vec![
        sample("1", "Notepad", Kind::App, "notepad.exe"),
        sample("2", "Calculator", Kind::App, "calc.exe"),
        sample("3", "Downloads", Kind::Folder, "shell:Downloads"),
        sample("12", "Windows Settings", Kind::App, "ms-settings:"),
        sample("4", "Task Manager", Kind::App, "taskmgr.exe"),
    ];
    let _ = cfg.save_to(&path);
    cfg
}

/// Applies the parts of the config that need Win32 calls.
fn apply_config(hwnd: HWND) {
    let (cfg, paused) = match app::with(|a| (a.cfg.clone(), a.paused)) {
        Some(v) => v,
        None => return,
    };
    app::with(|a| a.numpad.hold_ms = cfg.numpad.hold_ms);
    autostart::apply(cfg.general.start_with_windows);
    tray::update(hwnd, paused);
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_WHEEL);
        if cfg.wheel.hotkey_enabled {
            if let Some((mods, vk)) = hotkey::parse(&cfg.wheel.hotkey) {
                let _ = RegisterHotKey(Some(hwnd), HOTKEY_WHEEL, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk);
            }
        }
    }
}

fn open_settings(page: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let settings = exe.with_file_name("nonet-settings.exe");
        let mut cmd = std::process::Command::new(settings);
        if !page.is_empty() {
            cmd.arg("--page").arg(page);
        }
        let _ = cmd.spawn();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            match wp.0 {
                TIMER_NUMPAD_HOLD => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_HOLD);
                    if let Some((acts, hold)) = app::with(|a| (a.numpad.on_timer(), a.cfg.numpad.hold_ms)) {
                        hooks::exec(hwnd, hold, "", acts);
                    }
                }
                TIMER_NUMPAD_SAFETY => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_SAFETY);
                    app::with(|a| a.numpad.reset());
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_POPUP, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_NUMPAD_POPUP => LRESULT(0),
        WM_NUMPAD_RUN => {
            let code = hooks::digit_code_from_msg(wp.0, lp.0);
            let sc = app::with(|a| nonet_core::codes::find(&a.cfg.shortcuts, &code).cloned()).flatten();
            match sc {
                Some(s) => {
                    if !launch::run(&s) {
                        trace!("failed to open {}", s.target);
                    }
                }
                None => trace!("unknown code {code}"),
            }
            LRESULT(0)
        }
        WM_RELOAD => {
            let cfg = Config::load();
            app::with(|a| a.cfg = cfg);
            apply_config(hwnd);
            LRESULT(0)
        }
        WM_SHOW_SETTINGS => {
            open_settings("");
            LRESULT(0)
        }
        WM_TRAY => {
            let ev = (lp.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                open_settings("");
            } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let paused = app::with(|a| a.paused).unwrap_or(false);
                tray::show_menu(hwnd, paused);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wp.0 & 0xFFFF {
                tray::ID_SETTINGS => open_settings(""),
                tray::ID_PAUSE => {
                    let paused = app::with(|a| {
                        a.paused = !a.paused;
                        a.numpad.reset();
                        a.paused
                    })
                    .unwrap_or(false);
                    tray::update(hwnd, paused);
                }
                tray::ID_FOLDER => {
                    launch::open(&nonet_core::paths::data_dir().to_string_lossy(), "");
                }
                tray::ID_EXIT => {
                    tray::remove(hwnd);
                    PostQuitMessage(0);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            tray::remove(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
