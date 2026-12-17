#![windows_subsystem = "windows"]

use nonet_core::{codes, theme, Config, Kind, Shortcut};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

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
            index: i as i32,
        });
    }
    ui.set_rows(ModelRc::new(VecModel::from(rows)));
    ui.set_subtitle(
        format!("Hold 0, type a code, release. {} of {} codes used.", st.cfg.shortcuts.len(), codes::TOTAL_CODES).into(),
    );
    ui.set_numpad_enabled(st.cfg.numpad.enabled);
    ui.set_editing(st.editing.map(|i| i as i32).unwrap_or(-1));
    ui.set_kind(kind_index(st.kind));
    ui.set_target(st.target.clone().into());
    ui.set_shortcut_name(st.name.clone().into());
    let digit = |i: usize| st.code.chars().nth(i).map(|c| c.to_string()).unwrap_or_default();
    ui.set_code1(digit(0).into());
    ui.set_code2(digit(1).into());
    ui.set_code3(digit(2).into());
    let label = if st.name.is_empty() { default_name(st.kind, &st.target) } else { st.name.clone() };
    ui.set_tile_letter(if label.is_empty() { "?".into() } else { theme::tile_letter(&label).into() });
    ui.set_tile_tint(color_of(if label.is_empty() { 0x5F5F5F } else { theme::tile_color(&label) }));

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

fn start_menu_dir() -> std::path::PathBuf {
    std::env::var_os("ProgramData")
        .map(|p| std::path::PathBuf::from(p).join(r"Microsoft\Windows\Start Menu\Programs"))
        .unwrap_or_default()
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
                if let Ok(h) = FindWindowW(None, w!("Nonet settings")) {
                    if IsIconic(h).as_bool() {
                        let _ = ShowWindow(h, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(h);
                }
                return;
            }
            std::mem::forget(m);
        }
    }

    let cfg = if let Some(p) = flag("--config") { Config::load_from(std::path::Path::new(&p)) } else { Config::load() };
    let ui = AppWindow::new().expect("window");
    if let Some(page) = flag("--page") {
        let p = match page.as_str() {
            "general" => 0,
            "wheel" => 1,
            "numpad" => 2,
            "clipboard" => 3,
            "search" => 4,
            "shelf" => 5,
            "appearance" => 6,
            n => n.parse().unwrap_or(2),
        };
        ui.set_page(p);
    }
    let mode = match flag("--theme").as_deref() {
        Some("dark") => 2,
        Some("light") => 1,
        _ => match cfg.appearance.theme.as_str() {
            "dark" => 2,
            "light" => 1,
            _ => 0,
        },
    };
    ui.global::<Theme>().set_mode(mode);

    let st = Rc::new(RefCell::new(St {
        cfg,
        editing: None,
        kind: Kind::App,
        target: String::new(),
        name: String::new(),
        code: String::new(),
        filter: String::new(),
        saved: None,
    }));
    rebuild(&ui, &st.borrow());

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

    if let Some(path) = screenshot {
        let weak = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_millis(900), move || {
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

    ui.run().expect("run");
}
