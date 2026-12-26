#![windows_subsystem = "windows"]

mod http;
mod library;

use nonet_core::{art, codes, customize, templates, theme, vault, Config, Kind, Shortcut};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, PostMessageW, SetForegroundWindow, SetPropW, ShowWindow, SystemParametersInfoW, GetPropW, RemovePropW,
    SPI_GETWORKAREA, SW_MAXIMIZE, SW_RESTORE, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};

slint::include_modules!();

const WM_RELOAD: u32 = 0x8000 + 2;

struct St {
    cfg: Config,
    editing: Option<usize>,
    kind: Kind,
    target: String,
    name: String,
    code: String,
    filter: String,
    saved: Option<String>,
}

thread_local! {
    static ICONS: RefCell<std::collections::HashMap<String, Option<slint::Image>>> = RefCell::new(std::collections::HashMap::new());
    static LOADING: RefCell<std::collections::HashSet<String>> = RefCell::new(std::collections::HashSet::new());
    static REFRESH: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
    static REFRESH_TIMER: slint::Timer = slint::Timer::default();
}

static ICON_QUEUE: std::sync::Mutex<std::collections::VecDeque<(String, Kind, String)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
static ICON_WORKERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_ICON_WORKERS: usize = 3;

/// The shell icon of a shortcut target. Icons load on a few worker threads, so this returns
/// None until one is ready, and the lists are rebuilt when it arrives.
fn icon_of(kind: Kind, target: &str) -> Option<slint::Image> {
    if target.trim().is_empty() {
        return None;
    }
    let key = format!("{}|{}", kind.label(), target.to_ascii_lowercase());
    if let Some(hit) = ICONS.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    if LOADING.with(|l| !l.borrow_mut().insert(key.clone())) {
        return None;
    }
    ICON_QUEUE.lock().unwrap().push_back((key, kind, target.to_string()));
    use std::sync::atomic::Ordering::SeqCst;
    if ICON_WORKERS.load(SeqCst) < MAX_ICON_WORKERS {
        ICON_WORKERS.fetch_add(1, SeqCst);
        std::thread::spawn(|| {
            loop {
                let job = ICON_QUEUE.lock().unwrap().pop_front();
                let Some((key, kind, target)) = job else { break };
                let loaded = nonet_core::icon::load(kind, &target, 64).map(|i| (i.to_rgba(), i.w, i.h));
                let _ = slint::invoke_from_event_loop(move || {
                    let img = loaded.map(|(rgba, w, h)| {
                        slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&rgba, w, h))
                    });
                    ICONS.with(|c| c.borrow_mut().insert(key.clone(), img));
                    LOADING.with(|l| l.borrow_mut().remove(&key));
                    // Several icons usually arrive together, so rebuild once for the batch.
                    REFRESH_TIMER.with(|t| {
                        if !t.running() {
                            t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(120), || {
                                if let Some(f) = REFRESH.with(|r| r.borrow().clone()) {
                                    f();
                                }
                            });
                        }
                    });
                });
            }
            ICON_WORKERS.fetch_sub(1, SeqCst);
        });
    }
    None
}

/// Keeps the start and the end of a long path and drops the middle.
fn shorten_middle(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return s.to_string();
    }
    let tail = (max * 2 / 3).max(8);
    let head = max.saturating_sub(tail + 1);
    format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
}

thread_local! {
    static APPS: RefCell<Vec<nonet_core::apps::InstalledApp>> = const { RefCell::new(Vec::new()) };
    static APPS_VIEW: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static APPS_PIN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static APPS_LOADING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn target_view(st: &St) -> String {
    let t = st.target.as_str();
    if t.to_ascii_lowercase().starts_with("shell:appsfolder") {
        let found = APPS.with(|a| a.borrow().iter().find(|x| x.target.eq_ignore_ascii_case(t)).map(|x| x.name.clone()));
        return found.or_else(|| (!st.name.is_empty()).then(|| st.name.clone())).unwrap_or_else(|| "Installed app".into());
    }
    shorten_middle(t, 34)
}

/// Fills the picker list from the cached apps and the search text.
fn refresh_apps(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    let q = g.get_apps_query().to_string().to_lowercase();
    let mut view: Vec<usize> = Vec::new();
    let rows: Vec<AppRow> = APPS.with(|a| {
        let a = a.borrow();
        let mut rows = Vec::new();
        for (i, app) in a.iter().enumerate() {
            if !q.is_empty() && !app.name.to_lowercase().contains(&q) {
                continue;
            }
            view.push(i);
            let icon = icon_of(Kind::App, &app.target);
            rows.push(AppRow {
                name: app.name.clone().into(),
                letter: theme::tile_letter(&app.name).into(),
                tint: color_of(theme::tile_color(&app.name)),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
            });
        }
        rows
    });
    let status = if APPS_LOADING.with(|l| l.get()) {
        "Looking for apps...".to_string()
    } else {
        format!("{} apps. Pick one to use it.", rows.len())
    };
    g.set_apps_status(status.into());
    APPS_VIEW.with(|v| *v.borrow_mut() = view);
    g.set_apps(ModelRc::new(VecModel::from(rows)));
}

fn settings_window() -> Option<HWND> {
    unsafe { FindWindowW(None, w!("Nonet settings")).ok().filter(|h| IsWindowVisible(*h).as_bool()) }
}

/// The part of the main screen that the taskbar leaves free, in pixels.
fn work_area() -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    r
}

/// A window can carry the maximized flag and still be smaller than the screen, because the
/// toolkit applies its preferred size late. So this looks at the real size.
fn fills_screen(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return true;
        }
        let w = mi.rcWork;
        IsZoomed(h).as_bool() && r.right - r.left >= w.right - w.left && r.bottom - r.top >= w.bottom - w.top
    }
}

/// Shows a settings window full size and in front, whatever state it was left in.
fn bring_forward(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if !fills_screen(h) {
            // Windows ignores a second maximize, so leave that state first.
            if IsZoomed(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = ShowWindow(h, SW_MAXIMIZE);
        }
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
    }
}

/// Watches the first moments of the window and corrects it until it really fills the screen.
fn settle_window() {
    let timer = Rc::new(slint::Timer::default());
    let (t, ticks, good) = (timer.clone(), std::cell::Cell::new(0), std::cell::Cell::new(0));
    let front = std::cell::Cell::new(false);
    timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(40), move || {
        ticks.set(ticks.get() + 1);
        if let Some(h) = settings_window() {
            if !front.replace(true) || !fills_screen(h) {
                bring_forward(h);
                good.set(0);
            } else {
                good.set(good.get() + 1);
            }
        }
        if good.get() >= 12 || ticks.get() > 250 {
            t.stop();
        }
    });
}

/// Swaps in icons that arrived after the picker list was built, without resetting its scroll.
fn fill_app_icons(ui: &AppWindow) {
    use slint::Model;
    let g = ui.global::<Settings>();
    if !g.get_apps_open() {
        return;
    }
    let model = g.get_apps();
    let view = APPS_VIEW.with(|v| v.borrow().clone());
    for (row, &idx) in view.iter().enumerate() {
        let Some(mut data) = model.row_data(row) else { continue };
        if data.has_icon {
            continue;
        }
        let target = APPS.with(|a| a.borrow().get(idx).map(|x| x.target.clone()));
        let Some(target) = target else { continue };
        if let Some(icon) = icon_of(Kind::App, &target) {
            data.icon = icon;
            data.has_icon = true;
            model.set_row_data(row, data);
        }
    }
}

fn numpad_hint(mode: &str) -> &'static str {
    match mode {
        "hold" => "Hold 0, type a code, release.",
        "tap" => "Tap 0, then type a code. Pause or press Enter.",
        "direct" => "Type a code on the numpad, no 0 needed. Pause or press Enter.",
        _ => "Tap or hold 0, then type a code. Pause, Enter or release opens it.",
    }
}

fn kind_index(k: Kind) -> i32 {
    match k {
        Kind::App => 0,
        Kind::File => 1,
        Kind::Folder => 2,
        Kind::Url => 3,
    }
}

fn kind_from(i: i32) -> Kind {
    match i {
        1 => Kind::File,
        2 => Kind::Folder,
        3 => Kind::Url,
        _ => Kind::App,
    }
}

fn color_of(rgb: u32) -> slint::Color {
    slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Tells the running agent to re-read config.toml.
fn notify_agent() {
    unsafe {
        if let Ok(h) = FindWindowW(w!("NonetAgentWnd"), None) {
            let _ = PostMessageW(Some(h), WM_RELOAD, WPARAM(0), LPARAM(0));
        }
    }
}

fn persist(st: &St) {
    if st.cfg.save().is_ok() {
        notify_agent();
    }
}

fn default_name(kind: Kind, target: &str) -> String {
    match kind {
        Kind::Url => target
            .split("://")
            .last()
            .unwrap_or(target)
            .trim_start_matches("www.")
            .split('/')
            .next()
            .unwrap_or("")
            .to_string(),
        _ => std::path::Path::new(target).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
    }
}

fn normalize_target(kind: Kind, target: &str) -> String {
    let t = target.trim();
    if kind == Kind::Url && !t.contains("://") && !t.starts_with("mailto:") && !t.starts_with("ms-") {
        format!("https://{t}")
    } else {
        t.to_string()
    }
}

fn empty_row() -> RowData {
    RowData {
        header: false,
        title: SharedString::new(),
        name: SharedString::new(),
        kind: SharedString::new(),
        c1: SharedString::new(),
        c2: SharedString::new(),
        c3: SharedString::new(),
        letter: SharedString::new(),
        tint: color_of(0),
        icon: slint::Image::default(),
        has_icon: false,
        index: -1,
    }
}

fn rebuild(ui: &AppWindow, st: &St) {
    // Rows grouped by first digit.
    let q = st.filter.trim().to_lowercase();
    let mut idx: Vec<usize> = (0..st.cfg.shortcuts.len())
        .filter(|&i| {
            let s = &st.cfg.shortcuts[i];
            q.is_empty() || s.name.to_lowercase().contains(&q) || s.code.starts_with(&q)
        })
        .collect();
    idx.sort_by(|&a, &b| st.cfg.shortcuts[a].code.cmp(&st.cfg.shortcuts[b].code));
    let mut rows: Vec<RowData> = Vec::new();
    let mut last = ' ';
    for i in idx {
        let s = &st.cfg.shortcuts[i];
        let first = s.code.chars().next().unwrap_or('1');
        if first != last {
            last = first;
            rows.push(RowData {
                header: true,
                title: format!("Starts with {first}: {}", codes::group_label(first)).into(),
                ..empty_row()
            });
        }
        let icon = icon_of(s.kind, &s.target);
        let ch: Vec<String> = s.code.chars().map(|c| c.to_string()).collect();
        rows.push(RowData {
            header: false,
            title: SharedString::new(),
            name: s.name.clone().into(),
            kind: s.kind.label().into(),
            c1: ch.first().cloned().unwrap_or_default().into(),
            c2: ch.get(1).cloned().unwrap_or_default().into(),
            c3: ch.get(2).cloned().unwrap_or_default().into(),
            letter: theme::tile_letter(&s.name).into(),
            tint: color_of(theme::tile_color(&s.name)),
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            index: i as i32,
        });
    }
    sync_pages(ui, &st.cfg);
    ui.set_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_subtitle(
        format!("{} {} of {} codes used.", numpad_hint(&st.cfg.numpad.mode), st.cfg.shortcuts.len(), codes::TOTAL_CODES).into(),
    );
    ui.set_numpad_enabled(st.cfg.numpad.enabled);
    ui.set_editing(st.editing.map(|i| i as i32).unwrap_or(-1));
    ui.set_kind(kind_index(st.kind));
    ui.set_target(st.target.clone().into());
    ui.set_target_view(target_view(st).into());
    ui.set_shortcut_name(st.name.clone().into());
    let digit = |i: usize| st.code.chars().nth(i).map(|c| c.to_string()).unwrap_or_default();
    ui.set_code1(digit(0).into());
    ui.set_code2(digit(1).into());
    ui.set_code3(digit(2).into());
    let label = if st.name.is_empty() { default_name(st.kind, &st.target) } else { st.name.clone() };
    ui.set_tile_letter(if label.is_empty() { "?".into() } else { theme::tile_letter(&label).into() });
    ui.set_tile_tint(color_of(if label.is_empty() { 0x5F5F5F } else { theme::tile_color(&label) }));
    let form_icon = icon_of(st.kind, &st.target);
    ui.set_tile_has_icon(form_icon.is_some());
    ui.set_tile_icon(form_icon.unwrap_or_default());

    // Live status for the code.
    let owner = if st.code.is_empty() {
        None
    } else {
        st.cfg
            .shortcuts
            .iter()
            .enumerate()
            .find(|(i, s)| s.code == st.code && Some(*i) != st.editing)
            .map(|(_, s)| s.name.clone())
    };
    let (status, tone) = if st.code.is_empty() {
        match &st.saved {
            Some(m) => (m.clone(), 1),
            None => ("Press 1 to 3 number keys.".to_string(), 0),
        }
    } else if let Some(o) = owner.as_ref() {
        (format!("{} already opens {}. Pick another code.", st.code, o), 2)
    } else {
        (format!("{} is free.", st.code), 1)
    };
    ui.set_status(status.into());
    ui.set_tone(tone);
    ui.set_can_save(codes::is_valid(&st.code) && owner.is_none() && !st.target.trim().is_empty());
}

fn everything_running() -> bool {
    unsafe {
        FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).is_ok()
            || FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"), None).is_ok()
    }
}

fn set_everything_status(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    let ok = everything_running();
    g.set_everything_ok(ok);
    g.set_everything_status(if ok { "Running" } else { "Not running. Recent files only." }.into());
}

fn theme_index(name: &str) -> i32 {
    theme::theme_index(name) as i32
}

fn color_rgba(c: theme::Rgba) -> slint::Color {
    slint::Color::from_argb_u8((c.1 * 255.0).round() as u8, (c.0 >> 16) as u8, (c.0 >> 8) as u8, c.0 as u8)
}

/// Points the window at a Windows look and a color theme. The first three themes follow the
/// built-in light and dark values, unless the look brings its own colors.
/// Sidebar icons of the older looks, in page number order.
const PAGE_ART: [&str; 11] = ["general", "wheel", "numpad", "clipboard", "search", "shelf", "appearance", "features", "create", "customize", "passwords"];

fn apply_art(t: &Theme, style: theme::Style) {
    let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
    let px = (22.0 * scale).round() as u32;
    let icons: Vec<_> = PAGE_ART.iter().map(|name| art::render(style, name, px)).collect();
    if let Some(first) = icons.iter().flatten().next() {
        t.set_art_size(first.w as f32 / scale);
    }
    let images: Vec<slint::Image> = icons
        .iter()
        .map(|icon| match icon {
            Some(i) => slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&i.to_rgba(), i.w, i.h)),
            None => Default::default(),
        })
        .collect();
    t.set_art(ModelRc::new(VecModel::from(images)));
}

fn apply_theme(ui: &AppWindow, id: &str, style: &str) {
    let t = ui.global::<Theme>();
    let style = theme::style(style);
    apply_art(&t, style);
    t.set_look(theme::STYLES.iter().position(|s| s.style == style).unwrap_or(0) as i32);
    match id {
        "light" | "dark" | "system" if !style.own_colors() => {
            t.set_custom(false);
            t.set_mode(match id {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            });
        }
        _ => {
            let p = theme::look(style, id, false);
            t.set_custom(true);
            t.set_custom_dark(p.dark);
            t.set_c_bg(color_rgba(p.bg));
            t.set_c_card(color_rgba(p.card));
            t.set_c_card_alt(color_rgba(p.card_alt));
            t.set_c_field(color_rgba(p.field));
            t.set_c_text(color_rgba(p.text));
            t.set_c_secondary(color_rgba(p.secondary));
            t.set_c_accent(color_rgba(p.accent));
            t.set_c_on_accent(color_rgba(p.on_accent));
            t.set_c_ok(color_rgba(p.ok));
            t.set_c_error(color_rgba(p.error));
        }
    }
}

/// Pushes the config into the shared Settings global used by the simple pages.
fn sync_pages(ui: &AppWindow, cfg: &Config) {
    use slint::Model;
    let g = ui.global::<Settings>();
    g.set_start_with_windows(cfg.general.start_with_windows);
    g.set_disable_in_fullscreen(cfg.general.disable_in_fullscreen);
    g.set_middle_enabled(cfg.wheel.middle_enabled);
    g.set_middle_instant(cfg.wheel.middle_instant);
    g.set_hotkey_enabled(cfg.wheel.hotkey_enabled);
    g.set_hold_release_selects(cfg.wheel.hold_release_selects);
    g.set_clipboard_enabled(cfg.clipboard.enabled);
    g.set_shelf_keep(cfg.shelf.keep_between_runs);
    g.set_middle_hold_ms(cfg.wheel.middle_hold_ms as i32);
    g.set_max_items(cfg.clipboard.max_items as i32);
    g.set_max_image_mb(cfg.clipboard.max_image_mb as i32);
    g.set_recent_count(cfg.search.recent_count as i32);
    g.set_numpad_mode(match cfg.numpad.mode.as_str() {
        "hold" => 1,
        "tap" => 2,
        "direct" => 3,
        _ => 0,
    });
    g.set_numpad_wait_ms(cfg.numpad.wait_ms as i32);
    g.set_touchpad_tap(cfg.wheel.touchpad_tap);
    g.set_search_index(cfg.search.index);
    g.set_search_slash(cfg.search.numpad_slash);
    let roots: Vec<SharedString> = cfg.search.roots.iter().map(|e| e.as_str().into()).collect();
    g.set_search_roots(ModelRc::new(VecModel::from(roots)));
    let skip: Vec<SharedString> = cfg.search.skip.iter().map(|e| e.as_str().into()).collect();
    g.set_search_skip(ModelRc::new(VecModel::from(skip)));
    g.set_codes_run_on(if cfg.wheel.codes_run_on == "enter" { 1 } else { 0 });
    g.set_theme_choice(theme_index(&cfg.appearance.theme));
    g.set_glass(cfg.appearance.glass);
    g.set_style_choice(theme::style_index(&cfg.appearance.style) as i32);
    let styles: Vec<SharedString> = theme::STYLES.iter().map(|s| s.name.into()).collect();
    g.set_styles(ModelRc::new(VecModel::from(styles)));
    let cards: Vec<ThemeCard> = theme::THEMES
        .iter()
        .map(|t| {
            let p = theme::resolve(t.id, false);
            // The system card shows half light and half dark.
            let dark = if t.id == "system" { theme::DARK } else { p };
            ThemeCard { name: t.name.into(), swatch: color_of(t.swatch), accent: color_of(t.accent), line: color_rgba(dark.text) }
        })
        .collect();
    g.set_themes(ModelRc::new(VecModel::from(cards)));
    g.set_hotkey(cfg.wheel.hotkey.clone().into());
    g.set_version(env!("CARGO_PKG_VERSION").into());
    let ex: Vec<SharedString> = cfg.wheel.excluded_apps.iter().map(|e| e.as_str().into()).collect();
    g.set_excluded(ModelRc::new(VecModel::from(ex)));
    let pins: Vec<PinRow> = cfg
        .pinned
        .iter()
        .map(|p| {
            let icon = icon_of(Kind::App, &p.target);
            PinRow {
            name: p.name.clone().into(),
            target: p.target.clone().into(),
            letter: theme::tile_letter(&p.name).into(),
            tint: color_of(theme::tile_color(&p.name)),
            has_icon: icon.is_some(),
            icon: icon.unwrap_or_default(),
            }
        })
        .collect();
    g.set_pinned(ModelRc::new(VecModel::from(pins)));
    let folders: Vec<PinRow> = cfg
        .folders
        .iter()
        .map(|p| {
            let icon = icon_of(Kind::Folder, &p.target);
            PinRow {
                name: p.name.clone().into(),
                target: p.target.clone().into(),
                letter: theme::tile_letter(&p.name).into(),
                tint: color_of(theme::tile_color(&p.name)),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
            }
        })
        .collect();
    g.set_folders(ModelRc::new(VecModel::from(folders)));
    let on = theme::normalize_slots(&cfg.wheel.slots);
    // Rows keep the catalog order, so a switch flips in place and the knob can slide.
    let rows: Vec<FeatureRow> = theme::FEATURES
        .iter()
        .map(|f| {
            let slot = on.iter().position(|o| o == f.id).map(|p| p as i32).unwrap_or(-1);
            FeatureRow { name: f.name.into(), hint: f.hint.into(), on: slot >= 0, slot }
        })
        .collect();
    let model = g.get_features();
    if model.row_count() == rows.len() {
        for (i, r) in rows.into_iter().enumerate() {
            model.set_row_data(i, r);
        }
    } else {
        g.set_features(ModelRc::new(VecModel::from(rows)));
    }
    g.set_notes_dir_view(shorten_middle(&cfg.notes_path().to_string_lossy(), 70).into());
    g.set_memo_dir_view(shorten_middle(&cfg.memo_folder().to_string_lossy(), 70).into());
    g.set_notes_custom(!cfg.storage.notes_dir.trim().is_empty());
    g.set_memo_custom(!cfg.storage.memo_dir.trim().is_empty());
    let items: Vec<PinRow> = cfg
        .create_items
        .iter()
        .map(|c| PinRow {
            name: c.name.clone().into(),
            target: match c.template.trim() {
                "" => format!("{}, starts empty", c.file),
                t if t.starts_with(templates::PREFIX) => format!("{}, ready to use", c.file),
                _ => format!("{}, a copy of your file", c.file),
            }
            .into(),
            letter: theme::tile_letter(&c.name).into(),
            tint: color_of(theme::tile_color(&c.name)),
            has_icon: false,
            icon: Default::default(),
        })
        .collect();
    g.set_create_items(ModelRc::new(VecModel::from(items)));
    let ready: Vec<TemplateRow> = templates::TEMPLATES
        .iter()
        .map(|t| TemplateRow { name: t.name.into(), file: t.file.into(), added: cfg.create_items.iter().any(|c| c.template == template_id(t)) })
        .collect();
    let model = g.get_templates();
    if model.row_count() == ready.len() {
        for (i, r) in ready.into_iter().enumerate() {
            model.set_row_data(i, r);
        }
    } else {
        g.set_templates(ModelRc::new(VecModel::from(ready)));
    }
    if g.get_features_status().is_empty() {
        g.set_features_status(format!("{} of {} on the wheel. Switch a feature on or off, and use the arrows to change its slot.", on.len(), theme::MAX_SLOTS).into());
    }
}

fn template_id(t: &templates::Template) -> String {
    format!("{}{}", templates::PREFIX, t.id)
}

/// Keeps a copy of a file the user picked, so it still works when the original moves.
fn keep_template(from: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let dir = nonet_core::paths::data_dir().join("templates");
    std::fs::create_dir_all(&dir)?;
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let to = (1..1000).map(|i| dir.join(if i == 1 { name.clone() } else { format!("{i} {name}") })).find(|p| !p.exists()).unwrap_or_else(|| dir.join(&name));
    std::fs::copy(from, &to)?;
    Ok(to)
}

/// Turns a Slint key press into a hotkey string such as "Alt+`", or None if it is not a usable key.
fn hotkey_from(text: &str, ctrl: bool, alt: bool, shift: bool, win: bool) -> Option<String> {
    let c = text.chars().next()?;
    let key = match c {
        '\u{f704}'..='\u{f70f}' => format!("F{}", c as u32 - 0xf704 + 1),
        ' ' => "Space".to_string(),
        c if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
        c if "`-=[];',./\\".contains(c) => c.to_string(),
        _ => return None,
    };
    let is_fn = key.starts_with('F') && key.len() > 1;
    if !(ctrl || alt || win || is_fn) {
        return None;
    }
    let mut parts = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    if win {
        parts.push("Win");
    }
    parts.push(&key);
    Some(parts.join("+"))
}

fn shell_open(target: &str) {
    let t = nonet_core_wide(target);
    unsafe {
        ShellExecuteW(None, w!("open"), windows::core::PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

fn nonet_core_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn pick_program(title: &str) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Programs and shortcuts", &["exe", "lnk", "bat", "cmd"])
        .set_directory(start_menu_dir())
        .pick_file()
}

fn start_menu_dir() -> std::path::PathBuf {
    std::env::var_os("ProgramData")
        .map(|p| std::path::PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"))
        .unwrap_or_default()
}

/// Window property a second start uses to ask the open window for a page. Holds the page plus one.
const PAGE_WISH: windows::core::PCWSTR = w!("NonetPageWish");

fn page_number(name: &str) -> i32 {
    match name {
        "general" => 0,
        "wheel" => 1,
        "numpad" => 2,
        "clipboard" => 3,
        "search" => 4,
        "shelf" => 5,
        "appearance" => 6,
        "features" => 7,
        "create" => 8,
        "icons" => 9,
        "passwords" => 10,
        n => n.parse().unwrap_or(2),
    }
}

fn wished_page() -> Option<i32> {
    unsafe {
        let h = settings_window()?;
        let v = GetPropW(h, PAGE_WISH).0 as isize as i32;
        (v > 0).then(|| {
            let _ = RemovePropW(h, PAGE_WISH);
            v - 1
        })
    }
}

/// What the Icons page can change: taskbar pins, Desktop shortcuts and folders picked by hand.
struct IconItem {
    name: String,
    place: &'static str,
    path: std::path::PathBuf,
}

thread_local! {
    static ICON_ITEMS: RefCell<Vec<IconItem>> = const { RefCell::new(Vec::new()) };
    static ICON_CURRENT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static SECRETS: RefCell<Vec<vault::Entry>> = const { RefCell::new(Vec::new()) };
    static FOUND: RefCell<Vec<library::Entry>> = const { RefCell::new(Vec::new()) };
    /// Colors given to folders while the window is open, so a symbol goes on the same color.
    static FOLDER_COLORS: RefCell<std::collections::HashMap<std::path::PathBuf, u32>> = RefCell::new(std::collections::HashMap::new());
}

/// Counts searches, so answers to an earlier one are dropped.
static SEARCH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const RESULTS: usize = 36;
const PICTURE_WORKERS: usize = 4;

fn icon_kind(p: &std::path::Path) -> Kind {
    if p.is_dir() { Kind::Folder } else { Kind::App }
}

fn load_icon_items() {
    let mut list: Vec<IconItem> = Vec::new();
    for (place, links) in [("Taskbar", customize::taskbar_links()), ("Desktop", customize::desktop_links())] {
        list.extend(links.into_iter().map(|l| IconItem { name: l.name, place, path: l.path }));
    }
    ICON_ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        // Items picked by hand stay until the window closes.
        list.extend(i.drain(..).filter(|x| x.place == "Folder" || x.place == "Shortcut"));
        *i = list;
    });
}

fn show_icons(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    ICON_ITEMS.with(|items| {
        let items = items.borrow();
        let rows: Vec<PinRow> = items
            .iter()
            .map(|a| {
                let icon = icon_of(icon_kind(&a.path), &a.path.to_string_lossy());
                PinRow {
                    name: a.name.clone().into(),
                    target: a.place.into(),
                    letter: theme::tile_letter(&a.name).into(),
                    tint: color_of(theme::tile_color(&a.name)),
                    has_icon: icon.is_some(),
                    icon: icon.unwrap_or_default(),
                }
            })
            .collect();
        g.set_icon_rows(ModelRc::new(VecModel::from(rows)));
        let current = ICON_CURRENT.with(|c| c.get()).and_then(|i| items.get(i).map(|a| (i, a)));
        g.set_icon_current(current.map(|(i, _)| i as i32).unwrap_or(-1));
        if let Some((_, a)) = current {
            g.set_icon_name(a.name.clone().into());
            g.set_icon_changed(customize::is_changed(&a.path));
            g.set_icon_is_folder(a.path.is_dir());
        }
    });
}

fn current_icon_path() -> Option<std::path::PathBuf> {
    ICON_CURRENT.with(|c| c.get()).and_then(|i| ICON_ITEMS.with(|l| l.borrow().get(i).map(|a| a.path.clone())))
}

fn slint_image(p: &customize::Picture) -> slint::Image {
    slint::Image::from_rgba8(slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&p.rgba, p.size, p.size))
}

/// Searches the online library on a worker thread.
fn search_library(ui: &AppWindow, query: &str) {
    use std::sync::atomic::Ordering::SeqCst;
    let search = SEARCH.fetch_add(1, SeqCst) + 1;
    let g = ui.global::<Settings>();
    FOUND.with(|f| f.borrow_mut().clear());
    g.set_library(ModelRc::default());
    let query = query.trim().to_string();
    if query.is_empty() {
        g.set_library_status("Type a name to search for.".into());
        return;
    }
    g.set_library_status("Searching...".into());
    let weak = ui.as_weak();
    let folder = current_icon_path().is_some_and(|p| p.is_dir());
    std::thread::spawn(move || {
        let found = library::index().map(|all| library::search(&all, &query, RESULTS, folder).into_iter().cloned().collect::<Vec<_>>());
        let _ = slint::invoke_from_event_loop(move || {
            if search == SEARCH.load(SeqCst) {
                if let Some(ui) = weak.upgrade() {
                    show_found(&ui, search, found);
                }
            }
        });
    });
}

/// Lists what a search found, then fills in the pictures as they arrive.
fn show_found(ui: &AppWindow, search: usize, found: Result<Vec<library::Entry>, String>) {
    use std::sync::atomic::Ordering::SeqCst;
    let g = ui.global::<Settings>();
    let found = match found {
        Ok(f) if !f.is_empty() => f,
        Ok(_) => return g.set_library_status("Nothing found. Try another word, such as music or work.".into()),
        Err(e) => return g.set_library_status(e.into()),
    };
    g.set_library_status("Click an icon to use it.".into());
    let rows: Vec<LibraryRow> = found
        .iter()
        .map(|e| LibraryRow { title: e.title.clone().into(), source: e.collection().into(), icon: Default::default(), ready: false })
        .collect();
    g.set_library(ModelRc::new(VecModel::from(rows)));
    FOUND.with(|f| *f.borrow_mut() = found.clone());

    let queue = std::sync::Arc::new(std::sync::Mutex::new(found.into_iter().enumerate().collect::<std::collections::VecDeque<_>>()));
    for _ in 0..PICTURE_WORKERS {
        let (queue, weak) = (queue.clone(), ui.as_weak());
        std::thread::spawn(move || {
            while search == SEARCH.load(SeqCst) {
                let next = queue.lock().unwrap().pop_front();
                let Some((row, entry)) = next else { break };
                let Ok(picture) = library::picture(&entry, None) else { continue };
                let small = picture.shrink(96);
                let weak = weak.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    use slint::Model;
                    let Some(ui) = weak.upgrade() else { return };
                    let model = ui.global::<Settings>().get_library();
                    if search != SEARCH.load(SeqCst) {
                        return;
                    }
                    if let Some(mut data) = model.row_data(row) {
                        data.icon = slint_image(&small);
                        data.ready = true;
                        model.set_row_data(row, data);
                    }
                });
            }
        });
    }
}

/// Gives the chosen folder or shortcut an icon from the library.
fn use_library_icon(ui: &AppWindow, row: usize) {
    let Some(entry) = FOUND.with(|f| f.borrow().get(row).cloned()) else { return };
    let Some(path) = current_icon_path() else { return };
    let g = ui.global::<Settings>();
    let on_folder = path.is_dir() && g.get_folder_style() == 0;
    let color = FOLDER_COLORS.with(|c| c.borrow().get(&path).copied());
    // White reads on a colored folder, dark amber on the usual yellow one.
    let bare = on_folder.then_some(if color.is_some() { 0xFFFFFF } else { 0x7A5200 });
    g.set_icon_failed(false);
    g.set_icon_status("Getting it...".into());
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let picture = library::picture(&entry, bare);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else { return };
            // The choice may have moved while the picture was on its way.
            if current_icon_path().as_deref() != Some(path.as_path()) {
                return;
            }
            change_icon(&ui, "Changed.", |p| {
                let picture = picture?;
                let picture = if on_folder { customize::folder_with(&picture, color).ok_or("Could not draw the folder.")? } else { picture };
                customize::use_picture(p, &picture)
            });
        });
    });
}

/// Runs a change on the chosen icon and reports how it went.
fn change_icon(ui: &AppWindow, done: &str, f: impl FnOnce(&std::path::Path) -> Result<(), String>) {
    let path = ICON_CURRENT.with(|c| c.get()).and_then(|i| ICON_ITEMS.with(|l| l.borrow().get(i).map(|a| a.path.clone())));
    let Some(path) = path else { return };
    let result = f(&path);
    let key = format!("{}|{}", icon_kind(&path).label(), path.to_string_lossy().to_ascii_lowercase());
    ICONS.with(|c| c.borrow_mut().remove(&key));
    let g = ui.global::<Settings>();
    g.set_icon_failed(result.is_err());
    g.set_icon_status(result.err().unwrap_or_else(|| done.to_string()).into());
    show_icons(ui);
}

/// Puts a folder or shortcut in the Icons list and returns its place there.
fn add_item(p: std::path::PathBuf) -> usize {
    ICON_ITEMS.with(|l| {
        let mut l = l.borrow_mut();
        l.iter().position(|a| a.path == p).unwrap_or_else(|| {
            let (place, name) = if p.is_dir() {
                ("Folder", default_name(Kind::Folder, &p.to_string_lossy()))
            } else {
                ("Shortcut", p.file_stem().unwrap_or_default().to_string_lossy().into_owned())
            };
            l.push(IconItem { name, place, path: p });
            l.len() - 1
        })
    })
}

/// Selects what the wheel's Customize panel asked for, if anything.
fn take_wanted_item(ui: &AppWindow) {
    let file = nonet_core::paths::data_dir().join(customize::WANTED_ITEM);
    let Ok(path) = std::fs::read_to_string(&file) else { return };
    let _ = std::fs::remove_file(&file);
    let path = std::path::PathBuf::from(path);
    if path.exists() {
        // The page may not have listed anything yet.
        load_icon_items();
        let at = add_item(path);
        choose_icon_item(ui, at);
    }
}

/// Selects an item and looks up icons that go with its name.
fn choose_icon_item(ui: &AppWindow, i: usize) {
    let Some(name) = ICON_ITEMS.with(|l| l.borrow().get(i).map(|a| a.name.clone())) else { return };
    ICON_CURRENT.with(|c| c.set(Some(i)));
    let g = ui.global::<Settings>();
    g.set_icon_status("".into());
    let name = name.trim_end_matches(" - Shortcut").to_string();
    g.set_library_query(name.as_str().into());
    show_icons(ui);
    search_library(ui, &name);
}

fn show_secrets(ui: &AppWindow) {
    let rows: Vec<SecretRow> = SECRETS.with(|s| s.borrow().iter().map(|e| SecretRow { name: e.name.clone().into(), user: e.user.clone().into() }).collect());
    ui.global::<Settings>().set_secrets(ModelRc::new(VecModel::from(rows)));
}

fn secret_status(ui: &AppWindow, text: &str, failed: bool) {
    let g = ui.global::<Settings>();
    g.set_secret_status(text.into());
    g.set_secret_failed(failed);
}

fn clear_secret_form(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    g.set_secret_editing(-1);
    g.set_secret_shown(false);
    g.set_secret_name("".into());
    g.set_secret_user("".into());
    g.set_secret_value("".into());
}

/// Reads the saved list fresh, applies `f` and saves it. A list that cannot be read is left alone.
fn edit_secrets(ui: &AppWindow, f: impl FnOnce(&mut Vec<vault::Entry>)) -> bool {
    let saved = vault::load().and_then(|mut list| {
        f(&mut list);
        vault::save(&list).map(|_| list)
    });
    match saved {
        Ok(list) => {
            SECRETS.with(|s| *s.borrow_mut() = list);
            show_secrets(ui);
            true
        }
        Err(e) => {
            secret_status(ui, &e, true);
            false
        }
    }
}

fn setup_icons_and_passwords(ui: &AppWindow) {
    let g = ui.global::<Settings>();
    let swatches: Vec<Swatch> = customize::COLORS.iter().map(|c| Swatch { name: c.name.into(), tint: color_of(c.rgb) }).collect();
    g.set_swatches(ModelRc::new(VecModel::from(swatches)));
    let weak = ui.as_weak();
    g.on_page_opened(move |page| {
        let ui = weak.unwrap();
        match page {
            9 => {
                load_icon_items();
                show_icons(&ui);
            }
            10 => match vault::load() {
                Ok(list) => {
                    SECRETS.with(|s| *s.borrow_mut() = list);
                    show_secrets(&ui);
                }
                Err(e) => secret_status(&ui, &e, true),
            },
            _ => {
                // Nothing secret stays in memory while another page is open.
                SECRETS.with(|s| s.borrow_mut().clear());
                clear_secret_form(&ui);
                secret_status(&ui, "", false);
            }
        }
    });
    let weak = ui.as_weak();
    g.on_icon_pick(move |i| {
        let ui = weak.unwrap();
        choose_icon_item(&ui, i as usize);
    });
    let weak = ui.as_weak();
    g.on_library_search(move |query| search_library(&weak.unwrap(), &query));
    let weak = ui.as_weak();
    g.on_library_pick(move |i| use_library_icon(&weak.unwrap(), i as usize));
    let weak = ui.as_weak();
    g.on_icon_color(move |i| {
        let Some(c) = customize::COLORS.get(i as usize) else { return };
        if let Some(path) = current_icon_path().filter(|p| p.is_dir()) {
            FOLDER_COLORS.with(|f| f.borrow_mut().insert(path, c.rgb));
        }
        change_icon(&weak.unwrap(), &format!("{} it is.", c.name), |p| if p.is_dir() { customize::color_folder(p, c) } else { customize::color_link(p, c) });
    });
    let weak = ui.as_weak();
    g.on_secret_edit(move |i| {
        let ui = weak.unwrap();
        let Some(e) = SECRETS.with(|s| s.borrow().get(i as usize).cloned()) else { return };
        let g = ui.global::<Settings>();
        g.set_secret_editing(i);
        g.set_secret_shown(false);
        g.set_secret_name(e.name.clone().into());
        g.set_secret_user(e.user.clone().into());
        g.set_secret_value(e.secret.clone().into());
        secret_status(&ui, "", false);
    });
    let weak = ui.as_weak();
    g.on_secret_cancel(move || {
        let ui = weak.unwrap();
        clear_secret_form(&ui);
        secret_status(&ui, "", false);
    });
    let weak = ui.as_weak();
    g.on_secret_remove(move |i| {
        let ui = weak.unwrap();
        if edit_secrets(&ui, |list| {
            if (i as usize) < list.len() {
                list.remove(i as usize);
            }
        }) {
            clear_secret_form(&ui);
            secret_status(&ui, "Removed.", false);
        }
    });
    let weak = ui.as_weak();
    g.on_secret_save(move || {
        let ui = weak.unwrap();
        let g = ui.global::<Settings>();
        let (name, user, secret) = (g.get_secret_name().trim().to_string(), g.get_secret_user().trim().to_string(), g.get_secret_value().to_string());
        if name.is_empty() || secret.is_empty() {
            secret_status(&ui, "It needs a name and a password.", true);
            return;
        }
        let at = g.get_secret_editing();
        let entry = vault::Entry { name, user, secret };
        if edit_secrets(&ui, |list| match list.get_mut(at.max(0) as usize).filter(|_| at >= 0) {
            Some(e) => *e = entry,
            None => list.push(entry),
        }) {
            clear_secret_form(&ui);
            secret_status(&ui, "Saved. Open Passwords on the wheel to use it.", false);
        }
    });
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let screenshot = flag("--screenshot");

    // One settings window at a time: bring the existing one forward.
    if screenshot.is_none() {
        unsafe {
            let m = CreateMutexW(None, true, w!("Local\\NonetSettings"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                // Still starting up means it comes to the front by itself in a moment.
                if let Some(h) = settings_window() {
                    if let Some(page) = flag("--page") {
                        let _ = SetPropW(h, PAGE_WISH, Some(HANDLE((page_number(&page) + 1) as isize as *mut _)));
                    }
                    bring_forward(h);
                }
                return;
            }
            std::mem::forget(m);
        }
    }

    let cfg = if let Some(p) = flag("--config") { Config::load_from(std::path::Path::new(&p)) } else { Config::load() };
    let ui = AppWindow::new().expect("window");
    if let Some(page) = flag("--page") {
        ui.set_page(page_number(&page));
    }
    let style = flag("--style").unwrap_or_else(|| cfg.appearance.style.clone());
    apply_theme(&ui, &flag("--theme").unwrap_or_else(|| cfg.appearance.theme.clone()), &style);

    let st = Rc::new(RefCell::new(St {
        cfg,
        editing: None,
        kind: Kind::App,
        target: flag("--target").unwrap_or_default(),
        name: flag("--target").map(|t| default_name(Kind::App, &t)).unwrap_or_default(),
        code: String::new(),
        filter: String::new(),
        saved: None,
    }));
    rebuild(&ui, &st.borrow());
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        REFRESH.with(|r| {
            *r.borrow_mut() = Some(Rc::new(move || {
                if let (Some(ui), Ok(s)) = (weak.upgrade(), st.try_borrow()) {
                    rebuild(&ui, &s);
                    fill_app_icons(&ui);
                    if ui.get_page() == 9 {
                        show_icons(&ui);
                    }
                }
            }));
        });
    }

    let weak = ui.as_weak();
    macro_rules! on {
        ($st:ident, $setter:ident, |$($a:ident),*| $body:block) => {{
            let $st = $st.clone();
            let weak = weak.clone();
            ui.$setter(move |$($a),*| {
                let ui = weak.unwrap();
                {
                    let mut guard = $st.borrow_mut();
                    let $st: &mut St = &mut guard;
                    $body
                }
                rebuild(&ui, &$st.borrow());
            });
        }};
    }

    on!(st, on_toggle_enabled, |v| {
        st.cfg.numpad.enabled = v;
        persist(st);
    });
    on!(st, on_filter_changed, |t| {
        st.filter = t.to_string();
    });
    on!(st, on_edit, |i| {
        if let Some(s) = st.cfg.shortcuts.get(i as usize).cloned() {
            st.editing = Some(i as usize);
            st.kind = s.kind;
            st.target = s.target;
            st.name = s.name;
            st.code = s.code;
            st.saved = None;
        }
    });
    on!(st, on_remove, |i| {
        if (i as usize) < st.cfg.shortcuts.len() {
            let gone = st.cfg.shortcuts.remove(i as usize);
            persist(st);
            st.editing = None;
            st.saved = Some(format!("Removed {}.", gone.name));
            st.code.clear();
            st.name.clear();
            st.target.clear();
        }
    });
    on!(st, on_pick_kind, |k| {
        st.kind = kind_from(k);
        st.target.clear();
    });
    on!(st, on_browse, | | {
        let picked = match st.kind {
            Kind::App => rfd::FileDialog::new()
                .set_title("Choose an app")
                .add_filter("Apps and shortcuts", &["exe", "lnk", "bat", "cmd"])
                .set_directory(start_menu_dir())
                .pick_file(),
            Kind::File => rfd::FileDialog::new().set_title("Choose a file").pick_file(),
            Kind::Folder => rfd::FileDialog::new().set_title("Choose a folder").pick_folder(),
            Kind::Url => None,
        };
        if let Some(p) = picked {
            st.target = p.to_string_lossy().to_string();
            if st.name.is_empty() {
                st.name = default_name(st.kind, &st.target);
            }
        }
    });
    on!(st, on_target_edited, |t| {
        st.target = t.to_string();
    });
    on!(st, on_name_edited, |t| {
        st.name = t.to_string();
    });
    on!(st, on_key, |k| {
        let k = k.to_string();
        if k.len() == 1 && ('1'..='9').contains(&k.chars().next().unwrap()) {
            if st.code.len() >= 3 {
                st.code.clear();
            }
            st.code.push_str(&k);
            st.saved = None;
        } else if k == "\u{8}" {
            st.code.pop();
        }
    });
    on!(st, on_clear_code, | | {
        st.code.clear();
        st.saved = None;
    });
    on!(st, on_cancel_edit, | | {
        st.editing = None;
        st.code.clear();
        st.name.clear();
        st.target.clear();
        st.saved = None;
    });
    on!(st, on_save, | | {
        let target = normalize_target(st.kind, &st.target);
        let name = if st.name.trim().is_empty() { default_name(st.kind, &target) } else { st.name.trim().to_string() };
        let taken = st.cfg.shortcuts.iter().enumerate().any(|(i, s)| s.code == st.code && Some(i) != st.editing);
        if codes::is_valid(&st.code) && !taken && !target.is_empty() {
            let sc = Shortcut { code: st.code.clone(), name: name.clone(), kind: st.kind, target, args: String::new() };
            match st.editing {
                Some(i) if i < st.cfg.shortcuts.len() => st.cfg.shortcuts[i] = sc,
                _ => st.cfg.shortcuts.push(sc),
            }
            persist(st);
            st.saved = Some(format!("Saved. Hold 0 and type {} to open {}.", st.code, name));
            st.editing = None;
            st.code.clear();
            st.name.clear();
            st.target.clear();
        }
    });

    set_everything_status(&ui);
    let status_timer = slint::Timer::default();
    {
        let weak = ui.as_weak();
        status_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), move || {
            if let Some(ui) = weak.upgrade() {
                set_everything_status(&ui);
            }
        });
    }

    let g = ui.global::<Settings>();
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_set_bool(move |key, v| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                match key.as_str() {
                    "start_with_windows" => s.cfg.general.start_with_windows = v,
                    "disable_in_fullscreen" => s.cfg.general.disable_in_fullscreen = v,
                    "middle_enabled" => s.cfg.wheel.middle_enabled = v,
                    "middle_instant" => s.cfg.wheel.middle_instant = v,
                    "hotkey_enabled" => s.cfg.wheel.hotkey_enabled = v,
                    "hold_release_selects" => s.cfg.wheel.hold_release_selects = v,
                    "clipboard_enabled" => s.cfg.clipboard.enabled = v,
                    "shelf_keep" => s.cfg.shelf.keep_between_runs = v,
                    "touchpad_tap" => s.cfg.wheel.touchpad_tap = v,
                    "search_index" => s.cfg.search.index = v,
                    "search_slash" => s.cfg.search.numpad_slash = v,
                    "glass" => s.cfg.appearance.glass = v,
                    _ => {}
                }
                persist(&s);
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_set_int(move |key, v| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                match key.as_str() {
                    "middle_hold_ms" => s.cfg.wheel.middle_hold_ms = v.clamp(80, 1000) as u32,
                    "max_items" => s.cfg.clipboard.max_items = v.clamp(5, 100) as usize,
                    "max_image_mb" => s.cfg.clipboard.max_image_mb = v.clamp(1, 64) as usize,
                    "recent_count" => s.cfg.search.recent_count = v.clamp(1, 20) as usize,
                    "numpad_mode" => s.cfg.numpad.mode = ["either", "hold", "tap", "direct"][v.clamp(0, 3) as usize].into(),
                    "numpad_wait_ms" => s.cfg.numpad.wait_ms = v.clamp(300, 2000) as u32,
                    "codes_run_on" => s.cfg.wheel.codes_run_on = if v == 1 { "enter" } else { "release" }.into(),
                    "theme" => {
                        let id = theme::THEMES[v.clamp(0, theme::THEMES.len() as i32 - 1) as usize].id;
                        s.cfg.appearance.theme = id.into();
                        apply_theme(&ui, id, &s.cfg.appearance.style);
                    }
                    "style" => {
                        let id = theme::STYLES[v.clamp(0, theme::STYLES.len() as i32 - 1) as usize].id;
                        s.cfg.appearance.style = id.into();
                        apply_theme(&ui, &s.cfg.appearance.theme, id);
                    }
                    _ => {}
                }
                persist(&s);
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let weak = ui.as_weak();
        g.on_apps_query_changed(move |_| {
            if let Some(ui) = weak.upgrade() {
                refresh_apps(&ui);
            }
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_pick_app(move |i| {
            let ui = weak.unwrap();
            let Some(app) = APPS_VIEW
                .with(|v| v.borrow().get(i as usize).copied())
                .and_then(|n| APPS.with(|a| a.borrow().get(n).cloned()))
            else {
                return;
            };
            ui.global::<Settings>().set_apps_open(false);
            let mut s = st.borrow_mut();
            if APPS_PIN.with(|p| p.get()) {
                s.cfg.pinned.push(nonet_core::Pinned { name: app.name, target: app.target });
                persist(&s);
            } else {
                s.kind = Kind::App;
                s.target = app.target;
                s.name = app.name;
            }
            rebuild(&ui, &s);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_list_remove(move |which, i| {
            let ui = weak.unwrap();
            let mut s = st.borrow_mut();
            let list = if which.as_str() == "search_roots" { &mut s.cfg.search.roots } else { &mut s.cfg.search.skip };
            if (i as usize) < list.len() {
                list.remove(i as usize);
                persist(&s);
            }
            rebuild(&ui, &s);
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_act(move |what| {
            let ui = weak.unwrap();
            match what.as_str() {
                "open-touchpad" => shell_open("ms-settings:devices-touchpad"),
                "open-data" => {
                    if let Some(dir) = nonet_core::paths::config_file().parent() {
                        let _ = std::fs::create_dir_all(dir);
                        shell_open(&dir.to_string_lossy());
                    }
                }
                "open-apps" | "open-apps-pin" => {
                    APPS_PIN.with(|p| p.set(what.as_str() == "open-apps-pin"));
                    let g = ui.global::<Settings>();
                    g.set_apps_query(SharedString::new());
                    g.set_apps_open(true);
                    if APPS.with(|a| a.borrow().is_empty()) {
                        APPS_LOADING.with(|l| l.set(true));
                        let weak = ui.as_weak();
                        std::thread::spawn(move || {
                            let list = nonet_core::apps::installed();
                            let _ = slint::invoke_from_event_loop(move || {
                                APPS.with(|a| *a.borrow_mut() = list);
                                APPS_LOADING.with(|l| l.set(false));
                                if let Some(ui) = weak.upgrade() {
                                    refresh_apps(&ui);
                                }
                            });
                        });
                    }
                    refresh_apps(&ui);
                }
                "add-search-root" | "add-search-skip" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("Choose a folder").pick_folder() {
                        let p = p.to_string_lossy().to_string();
                        let mut s = st.borrow_mut();
                        let list = if what.as_str() == "add-search-root" { &mut s.cfg.search.roots } else { &mut s.cfg.search.skip };
                        if !list.iter().any(|e| e.eq_ignore_ascii_case(&p)) {
                            list.push(p);
                            persist(&s);
                        }
                    }
                }
                "add-folder" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("Pin a folder").pick_folder() {
                        let target = p.to_string_lossy().to_string();
                        let name = default_name(Kind::Folder, &target);
                        let mut s = st.borrow_mut();
                        s.cfg.folders.push(nonet_core::Pinned { name, target });
                        persist(&s);
                    }
                }
                "pick-notes-dir" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("Folder for quick notes").pick_folder() {
                        let mut s = st.borrow_mut();
                        s.cfg.storage.notes_dir = p.to_string_lossy().to_string();
                        persist(&s);
                    }
                }
                "reset-notes-dir" => {
                    let mut s = st.borrow_mut();
                    s.cfg.storage.notes_dir.clear();
                    persist(&s);
                }
                "pick-memo-dir" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("Folder for voice memos").pick_folder() {
                        let mut s = st.borrow_mut();
                        s.cfg.storage.memo_dir = p.to_string_lossy().to_string();
                        persist(&s);
                    }
                }
                "reset-memo-dir" => {
                    let mut s = st.borrow_mut();
                    s.cfg.storage.memo_dir.clear();
                    persist(&s);
                }
                "pick-create-file" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("New files start as a copy of").pick_file() {
                        let file = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let status = match keep_template(&p) {
                            Ok(to) => {
                                let mut s = st.borrow_mut();
                                let name = default_name(Kind::File, &file);
                                s.cfg.create_items.push(nonet_core::CreateItem { name: name.clone(), file, template: to.to_string_lossy().into_owned() });
                                persist(&s);
                                format!("Added {name}.")
                            }
                            Err(e) => format!("Could not copy that file: {e}"),
                        };
                        ui.global::<Settings>().set_create_status(status.into());
                    }
                }
                "icon-folder" => {
                    if let Some(p) = rfd::FileDialog::new().set_title("Choose a folder to customize").pick_folder() {
                        let at = add_item(p);
                        show_icons(&ui);
                        choose_icon_item(&ui, at);
                    }
                }
                "icon-picture" => {
                    let picked = rfd::FileDialog::new()
                        .set_title("Choose a picture or an icon")
                        .add_filter("Pictures, icons and programs", &["png", "jpg", "jpeg", "bmp", "gif", "webp", "ico", "exe", "lnk"])
                        .pick_file();
                    if let Some(pic) = picked {
                        let pic = pic.to_string_lossy().into_owned();
                        change_icon(&ui, "Changed.", |p| if p.is_dir() { customize::picture_folder(p, &pic) } else { customize::picture_link(p, &pic) });
                    }
                }
                "icon-restore" => {
                    if let Some(path) = current_icon_path() {
                        FOLDER_COLORS.with(|f| f.borrow_mut().remove(&path));
                    }
                    change_icon(&ui, "The original is back.", customize::restore);
                }
                "close-apps" => ui.global::<Settings>().set_apps_open(false),
                "add-pinned" => {
                    if let Some(p) = pick_program("Pin an app") {
                        let name = default_name(Kind::App, &p.to_string_lossy());
                        let mut s = st.borrow_mut();
                        s.cfg.pinned.push(nonet_core::Pinned { name, target: p.to_string_lossy().to_string() });
                        persist(&s);
                    }
                }
                "pick-excluded" => {
                    if let Some(p) = pick_program("Choose a program to exclude") {
                        if let Some(n) = p.file_name() {
                            let mut s = st.borrow_mut();
                            let n = n.to_string_lossy().to_string();
                            if !s.cfg.wheel.excluded_apps.iter().any(|e| e.eq_ignore_ascii_case(&n)) {
                                s.cfg.wheel.excluded_apps.push(n);
                                persist(&s);
                            }
                        }
                    }
                }
                _ => {}
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_add_excluded(move |name| {
            let ui = weak.unwrap();
            let n = name.trim().to_string();
            if !n.is_empty() {
                let mut s = st.borrow_mut();
                if !s.cfg.wheel.excluded_apps.iter().any(|e| e.eq_ignore_ascii_case(&n)) {
                    s.cfg.wheel.excluded_apps.push(n);
                    persist(&s);
                }
            }
            ui.global::<Settings>().set_new_excluded(SharedString::new());
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_remove_excluded(move |i| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                if (i as usize) < s.cfg.wheel.excluded_apps.len() {
                    s.cfg.wheel.excluded_apps.remove(i as usize);
                    persist(&s);
                }
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_feature_toggle(move |i| {
            let ui = weak.unwrap();
            let Some(feature) = theme::FEATURES.get(i as usize) else { return };
            let msg = {
                let mut s = st.borrow_mut();
                let mut slots = theme::normalize_slots(&s.cfg.wheel.slots);
                let msg = if let Some(pos) = slots.iter().position(|o| o == feature.id) {
                    if slots.len() == 1 {
                        format!("The wheel needs at least one feature, so {} stays on.", feature.name)
                    } else {
                        slots.remove(pos);
                        format!("{} is off. {} of {} on the wheel.", feature.name, slots.len(), theme::MAX_SLOTS)
                    }
                } else if slots.len() >= theme::MAX_SLOTS {
                    format!("The wheel holds {}. Turn another feature off to make room for {}.", theme::MAX_SLOTS, feature.name)
                } else {
                    slots.push(feature.id.to_string());
                    format!("{} is on, in slot {}. {} of {} on the wheel.", feature.name, slots.len(), slots.len(), theme::MAX_SLOTS)
                };
                s.cfg.wheel.slots = slots;
                persist(&s);
                msg
            };
            ui.global::<Settings>().set_features_status(msg.into());
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_feature_move(move |i, dir| {
            let ui = weak.unwrap();
            let Some(feature) = theme::FEATURES.get(i as usize) else { return };
            {
                let mut s = st.borrow_mut();
                let mut slots = theme::normalize_slots(&s.cfg.wheel.slots);
                if let Some(from) = slots.iter().position(|o| o == feature.id) {
                    let to = from as i32 + dir;
                    if to >= 0 && (to as usize) < slots.len() {
                        slots.swap(from, to as usize);
                        s.cfg.wheel.slots = slots;
                        persist(&s);
                    }
                }
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_add_create(move || {
            let ui = weak.unwrap();
            let g = ui.global::<Settings>();
            let file = g.get_create_file().trim().to_string();
            if !nonet_core::paths::valid_file_name(&file) {
                g.set_create_status("Type a name with an extension, such as todo.txt, and no slashes.".into());
                return;
            }
            let name = default_name(Kind::File, &file);
            g.set_create_status(format!("Added {name}.").into());
            {
                let mut s = st.borrow_mut();
                s.cfg.create_items.push(nonet_core::CreateItem { name, file, template: String::new() });
                persist(&s);
            }
            g.set_create_file("".into());
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_toggle_template(move |i| {
            let ui = weak.unwrap();
            let Some(t) = templates::TEMPLATES.get(i as usize) else { return };
            {
                let mut s = st.borrow_mut();
                let id = template_id(t);
                let before = s.cfg.create_items.len();
                s.cfg.create_items.retain(|c| c.template != id);
                if s.cfg.create_items.len() == before {
                    s.cfg.create_items.push(nonet_core::CreateItem { name: t.name.into(), file: t.file.into(), template: id });
                }
                persist(&s);
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_remove_create(move |i| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                if (i as usize) < s.cfg.create_items.len() {
                    s.cfg.create_items.remove(i as usize);
                    persist(&s);
                }
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_remove_folder(move |i| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                if (i as usize) < s.cfg.folders.len() {
                    s.cfg.folders.remove(i as usize);
                    persist(&s);
                }
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_remove_pinned(move |i| {
            let ui = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                if (i as usize) < s.cfg.pinned.len() {
                    s.cfg.pinned.remove(i as usize);
                    persist(&s);
                }
            }
            rebuild(&ui, &st.borrow());
        });
    }
    {
        let (st, weak) = (st.clone(), ui.as_weak());
        g.on_hotkey_key(move |text, ctrl, alt, shift, win| {
            let ui = weak.unwrap();
            let g = ui.global::<Settings>();
            if text.starts_with('\u{1b}') {
                g.set_recording(false);
                return;
            }
            if let Some(h) = hotkey_from(&text, ctrl, alt, shift, win) {
                {
                    let mut s = st.borrow_mut();
                    s.cfg.wheel.hotkey = h;
                    persist(&s);
                }
                g.set_recording(false);
                rebuild(&ui, &st.borrow());
            }
        });
    }

    setup_icons_and_passwords(&ui);
    g.invoke_page_opened(ui.get_page());
    if screenshot.is_none() && ui.get_page() == 9 {
        take_wanted_item(&ui);
    }
    let page_timer = slint::Timer::default();
    {
        let weak = ui.as_weak();
        page_timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), move || {
            if let (Some(ui), Some(p)) = (weak.upgrade(), wished_page()) {
                ui.set_page(p);
                if p == 9 {
                    take_wanted_item(&ui);
                }
            }
        });
    }

    let screenshot_off = screenshot.is_none();
    if let Some(path) = screenshot {
        if flag("--apps").is_some() {
            ui.global::<Settings>().invoke_act("open-apps".into());
        }
        let weak = ui.as_weak();
        if let Some(i) = flag("--pick").and_then(|i| i.parse().ok()) {
            choose_icon_item(&ui, i);
        }
        if let Some(dir) = flag("--folder") {
            choose_icon_item(&ui, add_item(dir.into()));
        }
        let wait = flag("--wait").and_then(|w| w.parse().ok()).unwrap_or(900);
        slint::Timer::single_shot(std::time::Duration::from_millis(wait), move || {
            if let Some(ui) = weak.upgrade() {
                if let Ok(buf) = ui.window().take_snapshot() {
                    if let Ok(f) = std::fs::File::create(&path) {
                        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), buf.width(), buf.height());
                        enc.set_color(png::ColorType::Rgba);
                        enc.set_depth(png::BitDepth::Eight);
                        if let Ok(mut w) = enc.write_header() {
                            let _ = w.write_image_data(buf.as_bytes());
                        }
                    }
                }
            }
            let _ = slint::quit_event_loop();
        });
    }

    if screenshot_off {
        let r = work_area();
        if r.right > r.left {
            ui.window().set_size(slint::PhysicalSize::new((r.right - r.left) as u32, (r.bottom - r.top) as u32));
        }
        // Maximizing before the first frame would show the window, hide it and show it again.
        settle_window();
    }
    ui.run().expect("run");
    drop((status_timer, page_timer));
}

#[cfg(test)]
mod tests {
    use super::hotkey_from;

    #[test]
    fn builds_hotkey_strings() {
        assert_eq!(hotkey_from("`", false, true, false, false).as_deref(), Some("Alt+`"));
        assert_eq!(hotkey_from("k", true, false, true, false).as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(hotkey_from("\u{f706}", false, false, false, false).as_deref(), Some("F3"));
        assert_eq!(hotkey_from(" ", false, false, false, true).as_deref(), Some("Win+Space"));
    }

    #[test]
    fn rejects_bare_and_modifier_only_keys() {
        assert_eq!(hotkey_from("a", false, false, false, false), None);
        assert_eq!(hotkey_from("a", false, false, true, false), None);
        assert_eq!(hotkey_from("\u{12}", false, true, false, false), None);
    }
}
