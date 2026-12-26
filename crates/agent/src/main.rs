#![windows_subsystem = "windows"]

mod app;
mod appicon;
mod autostart;
mod clipboard;
mod create;
mod downloads;
mod explorer;
mod gfx;
mod glass;
mod hooks;
mod hotkey;
mod icons;
mod index;
mod launch;
mod media;
mod msg;
mod note;
mod numpad;
mod panel;
mod passwords;
mod pill;
mod popup;
mod screentime;
mod search;
mod shelf;
mod style;
mod switch;
mod sysinfo;
mod tray;
mod touchpad;
mod trigger;
mod uninstall;
mod util;
mod voice;
mod wheel;

use app::App;
use msg::*;
use nonet_core::{Config, Kind, Shortcut};
use numpad::Numpad;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;
use trigger::Middle;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("NonetAgentWnd");

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--preview") {
        return preview(&args[2..]);
    }
    if args.get(1).map(String::as_str) == Some("--uninstall") {
        return uninstall::run(args.iter().any(|a| a == "--silent"));
    }
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\NonetAgent"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Already running: ask the first instance to open settings.
            if let Ok(h) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(Some(h), WM_SHOW_SETTINGS, WPARAM(0), LPARAM(0));
            }
            return;
        }

        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, w!("Nonet"), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
            .expect("window");
        appicon::set_notify(hwnd);

        let cfg = load_or_create_config();
        let hold = cfg.numpad.hold_ms;
        let instant = cfg.wheel.middle_instant;
        app::init(App {
            cfg,
            hwnd,
            numpad: Numpad::new(hold),
            middle: Middle::new(instant),
            paused: false,
            accept_injected: std::env::var_os("NONET_ACCEPT_INJECTED").is_some(),
        });
        apply_config(hwnd);
        if let Some(cfg) = app::with(|a| a.cfg.clone()) {
            shelf::load(&cfg);
        }
        tray::add(hwnd, false);
        first_run();
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            gfx::prewarm();
            util::trim_memory();
        });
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

/// `nonet --preview <popup|message|wheel> <out.png> [--code 7] [--hover 2] [--dark] [--scale 1.5]`
fn preview(args: &[String]) {
    let what = args.first().map(String::as_str).unwrap_or("popup");
    let out = args.get(1).cloned().unwrap_or_else(|| "preview.png".into());
    let dark = args.iter().any(|a| a == "--dark");
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let code = opt("--code").unwrap_or_default();
    let scale = opt("--scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let hover = opt("--hover").and_then(|s| s.parse().ok());
    let style = nonet_core::theme::style(opt("--style").as_deref().unwrap_or("11"));
    let theme = opt("--theme").unwrap_or_else(|| if dark { "dark" } else { "light" }.into());
    let pal = nonet_core::theme::look(style, &theme, dark);
    if args.iter().any(|a| a == "--glass") {
        gfx::PREVIEW_GLASS.store(true, std::sync::atomic::Ordering::Relaxed);
        let (w, h) = unsafe {
            use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
            (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
        };
        glass::ensure(windows::Win32::Foundation::RECT { left: 0, top: 0, right: w, bottom: h });
    }
    appicon::set_blocking(true);
    let r = match what {
        "popup" => popup::preview(&out, &code, pal, scale, false),
        "message" => popup::preview(&out, &code, pal, scale, true),
        "wheel" => wheel::preview(&out, hover, pal, scale),
        "pill" => pill::preview(&out, pal, scale),
        "search" | "clipboard" | "media" | "note" | "shelf" | "apps" | "downloads" | "voice" | "create" | "usage" | "stats" | "customize" => panel::preview(&out, what, pal, scale, hover.unwrap_or(0)),
        _ => Ok(()),
    };
    if let Err(e) = r {
        util::log(&format!("preview failed: {e}"));
        std::process::exit(1);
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
    let pin = |name: &str, target: &str| nonet_core::Pinned { name: name.into(), target: target.into() };
    cfg.folders = nonet_core::config::default_folders();
    cfg.pinned = vec![pin("File Explorer", "explorer.exe"), pin("Notepad", "notepad.exe"), pin("Calculator", "calc.exe")];
    let _ = cfg.save_to(&path);
    cfg
}

/// Applies the parts of the config that need Win32 calls.
fn apply_config(hwnd: HWND) {
    let (cfg, paused) = match app::with(|a| (a.cfg.clone(), a.paused)) {
        Some(v) => v,
        None => return,
    };
    app::with(|a| {
        a.numpad.hold_ms = cfg.numpad.hold_ms;
        a.numpad.mode = numpad::Mode::parse(&cfg.numpad.mode);
        popup::TAP.store(a.numpad.mode.typed(), std::sync::atomic::Ordering::Relaxed);
        a.numpad.codes = cfg.shortcuts.iter().map(|s| s.code.clone()).collect();
        a.numpad.wait_ms = cfg.numpad.wait_ms;
        a.middle.instant = cfg.wheel.middle_instant;
    });
    clipboard::apply(hwnd, cfg.clipboard.enabled);
    autostart::apply(cfg.general.start_with_windows);
    tray::update(hwnd, paused);
    touchpad::enable(hwnd, cfg.wheel.touchpad_tap);
    hooks::set_mouse_hook(cfg.wheel.middle_enabled || wheel::is_open());
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_WHEEL);
        // Screen time is only counted for people who can see it.
        if cfg.wheel.slots.iter().any(|s| s == "stats") {
            SetTimer(Some(hwnd), TIMER_SCREEN_TIME, 60_000, None);
        } else {
            let _ = KillTimer(Some(hwnd), TIMER_SCREEN_TIME);
        }
        if cfg.wheel.hotkey_enabled {
            if let Some((mods, vk)) = hotkey::parse(&cfg.wheel.hotkey) {
                if RegisterHotKey(Some(hwnd), HOTKEY_WHEEL, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).is_err() {
                    notice(&format!("{} is taken", cfg.wheel.hotkey), "Another app uses it. Pick another in Nonet settings.");
                }
            }
        }
    }
}

/// The first launch opens the settings once, on General, where the touchpad tip lives.
fn first_run() {
    if std::env::var_os("NONET_NO_AUTOSTART").is_some() {
        return;
    }
    let Some(mut cfg) = app::with(|a| a.cfg.clone()) else { return };
    if cfg.general.first_run_done {
        return;
    }
    cfg.general.first_run_done = true;
    let _ = cfg.save();
    app::with(|a| a.cfg = cfg);
    open_settings("general");
}

/// What must not be lost or left behind when Nonet stops.
fn shutdown() {
    let _ = voice::stop();
    screentime::save();
    clipboard::clear_secret();
}

/// Starts a one-shot or repeating timer on the main window.
pub fn start_timer(id: usize, ms: u32) {
    if let Some(h) = app::with(|a| a.hwnd) {
        unsafe { SetTimer(Some(h), id, ms, None) };
    }
}

static NOTICES: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Shows a short message. Works from any thread.
pub fn notice(title: &str, sub: &str) {
    if let Ok(mut n) = NOTICES.lock() {
        n.push((title.into(), sub.into()));
    }
    unsafe {
        if let Ok(h) = FindWindowW(CLASS, PCWSTR::null()) {
            let _ = PostMessageW(Some(h), WM_NOTICE, WPARAM(0), LPARAM(0));
        }
    }
}

/// A click on the tray arrives as several messages, and one window is enough.
fn tray_clicked() {
    use std::sync::Mutex;
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_none_or(|t| t.elapsed().as_millis() > 700) {
        *last = Some(Instant::now());
        open_settings("");
    }
}

fn open_settings(page: &str) {
    if let Ok(exe) = std::env::current_exe() {
        let settings = exe.with_file_name("nonet-settings.exe");
        let mut cmd = std::process::Command::new(settings);
        if !page.is_empty() {
            cmd.arg("--page").arg(page);
        }
        // Lets the settings window come to the front when it starts or is already open.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
        }
        let _ = cmd.spawn();
    }
}

/// Opens whatever a code points at, or tells the user why nothing happened.
fn run_code(code: &str) {
    trace!("run code {code}");
    let Some(cfg) = app::with(|a| a.cfg.clone()) else { return };
    match nonet_core::codes::find(&cfg.shortcuts, code) {
        Some(s) => {
            if !launch::run(s) {
                popup::show_message(&cfg, code, &format!("Could not open {}", s.name), "Check the target in Nonet settings.");
            }
        }
        None => popup::show_message(&cfg, code, &format!("No shortcut for {code}"), "Nothing was run."),
    }
}

/// Media actions change the volume a moment after the key press, so the panel redraws once more.
fn schedule_panel_refresh() {
    if let Some(h) = app::with(|a| a.hwnd) {
        unsafe { SetTimer(Some(h), TIMER_PANEL_REFRESH, 160, None) };
    }
}

/// Ends the voice memo, takes the recording card away and says where the file went.
fn stop_memo() {
    pill::hide();
    voice::set_paused(false);
    if let (Some(path), Some(cfg)) = (voice::stop(), app::with(|a| a.cfg.clone())) {
        popup::show_message(&cfg, "", "Memo saved", &path.to_string_lossy());
    }
}

/// Numpad / : opens Search on its own, or closes it again.
fn toggle_search() {
    if wheel::is_open() {
        close_wheel();
        return;
    }
    let Some((cfg, blocked)) = app::with(|a| (a.cfg.clone(), a.paused || (a.cfg.general.disable_in_fullscreen && util::fullscreen_busy()))) else {
        return;
    };
    if blocked {
        return;
    }
    hooks::set_mouse_hook(true);
    wheel::open_headless(&cfg);
    panel::open_standalone(&cfg);
    if !panel::is_open() {
        close_wheel();
    }
}

/// Drops the file index a few minutes after Search was last open.
pub fn schedule_index_drop() {
    if let Some(h) = app::with(|a| a.hwnd) {
        unsafe { SetTimer(Some(h), TIMER_INDEX_DROP, 180_000, None) };
    }
}

fn close_wheel() {
    wheel::close();
    // Trim a little later so the window teardown is done first.
    unsafe { SetTimer(Some(app::with(|a| a.hwnd).unwrap_or_default()), TIMER_TRIM, 3000, None) };
    let keep = app::with(|a| {
        a.middle.reset();
        a.cfg.wheel.middle_enabled
    })
    .unwrap_or(false);
    if !keep {
        hooks::set_mouse_hook(false);
    }
}

fn open_wheel(mode: wheel::Mode) {
    let t0 = Instant::now();
    let Some((cfg, blocked)) = app::with(|a| {
        (a.cfg.clone(), a.paused || (a.cfg.general.disable_in_fullscreen && util::fullscreen_busy()))
    }) else {
        return;
    };
    if blocked && mode == wheel::Mode::Click {
        return;
    }
    hooks::set_mouse_hook(true);
    wheel::open(&cfg, mode, t0);
    if !wheel::is_open() {
        close_wheel();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            match wp.0 {
                TIMER_NUMPAD_HOLD => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_HOLD);
                    if let Some(acts) = app::with(|a| {
                        let acts = a.numpad.on_timer();
                        crate::numpad::BUSY.store(!a.numpad.is_idle(), Relaxed);
                        acts
                    }) {
                        hooks::exec(hwnd, acts);
                    }
                }
                TIMER_NUMPAD_SAFETY => {
                    let _ = KillTimer(Some(hwnd), TIMER_NUMPAD_SAFETY);
                    app::with(|a| a.numpad.reset());
                    crate::numpad::BUSY.store(false, Relaxed);
                    let _ = PostMessageW(Some(hwnd), WM_NUMPAD_POPUP, WPARAM(0), LPARAM(0));
                }
                TIMER_INDEX_DROP => {
                    let _ = KillTimer(Some(hwnd), TIMER_INDEX_DROP);
                    if panel::is_open() {
                        schedule_index_drop();
                    } else {
                        index::drop_index();
                        util::trim_memory();
                    }
                }
                TIMER_PANEL_REFRESH => {
                    let _ = KillTimer(Some(hwnd), TIMER_PANEL_REFRESH);
                    panel::refresh_open();
                }
                TIMER_PANEL_LIVE => {
                    if panel::tick_live() {
                        SetTimer(Some(hwnd), TIMER_PANEL_LIVE, 1000, None);
                    } else {
                        let _ = KillTimer(Some(hwnd), TIMER_PANEL_LIVE);
                    }
                }
                TIMER_SCREEN_TIME => screentime::tick(),
                TIMER_PASTE_NEXT => {
                    let _ = KillTimer(Some(hwnd), TIMER_PASTE_NEXT);
                    clipboard::paste_next();
                }
                TIMER_SECRET => {
                    let _ = KillTimer(Some(hwnd), TIMER_SECRET);
                    clipboard::clear_secret();
                }
                TIMER_TRIM => {
                    let _ = KillTimer(Some(hwnd), TIMER_TRIM);
                    util::trim_memory();
                }
                TIMER_MIDDLE_HOLD => {
                    let _ = KillTimer(Some(hwnd), TIMER_MIDDLE_HOLD);
                    if let Some((acts, hold)) = app::with(|a| (a.middle.on_timer(), a.cfg.wheel.middle_hold_ms)) {
                        hooks::exec_mouse(hwnd, hold, acts);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_NUMPAD_POPUP => {
            match wp.0 {
                0 => popup::hide(),
                _ => {
                    if let Some((cfg, code)) = app::with(|a| (a.cfg.clone(), a.numpad.code.clone())) {
                        popup::show(&cfg, &code);
                    }
                }
            }
            LRESULT(0)
        }
        WM_NUMPAD_RUN => {
            run_code(&hooks::digit_code_from_msg(wp.0, lp.0));
            LRESULT(0)
        }
        WM_WHEEL_OPEN => {
            open_wheel(wheel::Mode::Hold);
            LRESULT(0)
        }
        WM_WHEEL_HOVER => {
            wheel::hover(wp.0 as i32 - 1);
            LRESULT(0)
        }
        WM_WHEEL_CLICK => {
            let slice = wp.0 as i32 - 1;
            if slice >= 0 {
                if let Some(cfg) = app::with(|a| a.cfg.clone()) {
                    wheel::activate(&cfg, slice as usize);
                }
            } else {
                // The middle of the wheel turns the page.
                wheel::turn_page(true);
            }
            LRESULT(0)
        }
        WM_WHEEL_RELEASE => {
            if !wheel::is_open() {
                return LRESULT(0);
            }
            let Some(cfg) = app::with(|a| a.cfg.clone()) else { return LRESULT(0) };
            let code = wheel::code();
            if !code.is_empty() && cfg.wheel.codes_run_on != "enter" {
                close_wheel();
                run_code(&code);
            } else if cfg.wheel.hold_release_selects {
                match wheel::hovered() {
                    Some(s) => wheel::activate(&cfg, s),
                    None => close_wheel(),
                }
            } else {
                // Keep it open and let the user click, like the hotkey mode.
                wheel::HOLD_MODE.store(false, Relaxed);
            }
            LRESULT(0)
        }
        WM_WHEEL_KEY => {
            let Some(cfg) = app::with(|a| a.cfg.clone()) else { return LRESULT(0) };
            let mut code = wheel::code();
            let vk = wp.0 as u32;
            if let Some(d) = numpad::digit_of(vk) {
                if code.len() < 3 {
                    code.push(d);
                }
                wheel::set_code(&cfg, code);
            } else if vk == numpad::VK_BACK {
                code.pop();
                wheel::set_code(&cfg, code);
            } else if !code.is_empty() {
                close_wheel();
                run_code(&code);
            } else if vk == 0x0D && panel::is_open() {
                panel::on_key(vk, lp.0 != 0);
            }
            LRESULT(0)
        }
        WM_WHEEL_CLOSE => {
            close_wheel();
            LRESULT(0)
        }
        WM_SEARCH_TOGGLE => {
            toggle_search();
            LRESULT(0)
        }
        WM_DOWNLOADS => {
            panel::refresh_downloads();
            LRESULT(0)
        }
        WM_INDEX => {
            panel::refresh_search();
            LRESULT(0)
        }
        WM_ICONS_READY => {
            appicon::handled();
            panel::repaint();
            if let Some(cfg) = app::with(|a| a.cfg.clone()) {
                popup::repaint(&cfg);
            }
            LRESULT(0)
        }
        WM_PANEL_HOVER => {
            panel::on_hover((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16) as i16 as i32);
            LRESULT(0)
        }
        WM_PANEL_CLICK => {
            panel::on_click((lp.0 & 0xFFFF) as i16 as i32, (lp.0 >> 16) as i16 as i32);
            LRESULT(0)
        }
        WM_PANEL_SCROLL => {
            panel::on_scroll(wp.0 as i16 as i32);
            LRESULT(0)
        }
        WM_PANEL_CHAR => {
            if let Some(c) = char::from_u32(wp.0 as u32) {
                panel::on_char(c);
            }
            LRESULT(0)
        }
        WM_PANEL_KEY => {
            panel::on_key(wp.0 as u32, lp.0 != 0);
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            if let Some(cfg) = app::with(|a| a.cfg.clone()) {
                clipboard::on_update(hwnd, &cfg);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = &*(lp.0 as *const windows::Win32::System::DataExchange::COPYDATASTRUCT);
            LRESULT(search::on_reply(cds) as isize)
        }
        WM_INPUT => {
            let now = windows::Win32::System::SystemInformation::GetTickCount();
            if touchpad::on_input(lp, now) {
                crate::trace!("touchpad three-finger tap");
                if wheel::is_open() {
                    close_wheel();
                } else {
                    open_wheel(wheel::Mode::Click);
                }
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_HOTKEY => {
            if wheel::is_open() {
                close_wheel();
            } else {
                open_wheel(wheel::Mode::Click);
            }
            LRESULT(0)
        }
        WM_RELOAD => {
            let cfg = Config::load();
            app::with(|a| a.cfg = cfg);
            apply_config(hwnd);
            LRESULT(0)
        }
        WM_WHEEL_PAGE => {
            wheel::turn_page(wp.0 != 0);
            LRESULT(0)
        }
        WM_NOTICE => {
            let last = NOTICES.lock().ok().and_then(|mut n| n.drain(..).last());
            if let (Some((title, sub)), Some(cfg)) = (last, app::with(|a| a.cfg.clone())) {
                popup::show_message(&cfg, "", &title, &sub);
            }
            LRESULT(0)
        }
        WM_VOICE_STOP => {
            if wp.0 == 1 {
                pill::hide();
                voice::discard();
            } else {
                stop_memo();
            }
            LRESULT(0)
        }
        WM_SHOW_SETTINGS => {
            open_settings("");
            LRESULT(0)
        }
        WM_TRAY => {
            let ev = (lp.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                tray_clicked();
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
                        a.middle.reset();
                        a.paused
                    })
                    .unwrap_or(false);
                    tray::update(hwnd, paused);
                }
                tray::ID_FOLDER => {
                    launch::open(&nonet_core::paths::data_dir().to_string_lossy(), "");
                }
                tray::ID_EXIT => {
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ENDSESSION if wp.0 != 0 => {
            shutdown();
            LRESULT(0)
        }
        // Exit in the tray menu, and the installer or uninstaller closing the window.
        WM_DESTROY => {
            shutdown();
            tray::remove(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
