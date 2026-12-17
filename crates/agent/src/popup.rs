//! The numpad pop-up: a list of launch codes that narrows as you type. Created when the hold
//! starts, destroyed when it ends.

use crate::gfx::*;
use crate::msg::*;
use crate::util::wide;
use nonet_core::theme::Rgba;
use nonet_core::{codes, Shortcut};
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

const MARGIN: f32 = 48.0;
const LIST_W: f32 = 500.0;
const MSG_W: f32 = 360.0;
const MAX_ROWS: usize = 8;

/// True when launch codes are typed after tapping 0, so the texts do not talk about holding it.
pub static TAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn tap() -> bool {
    TAP.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Row {
    pub code: String,
    pub name: String,
    pub kind: nonet_core::Kind,
    pub target: String,
    pub selected: bool,
}

pub enum Model {
    List { typed: String, rows: Vec<Row>, footer: String, footer_error: bool },
    Message { typed: String, title: String, sub: String },
}

pub fn build(shortcuts: &[Shortcut], typed: &str) -> Model {
    let all = codes::matching(shortcuts, typed);
    let total = all.len();
    let rows: Vec<Row> = all
        .iter()
        .take(MAX_ROWS)
        .map(|s| Row { code: s.code.clone(), name: s.name.clone(), kind: s.kind, target: s.target.clone(), selected: !typed.is_empty() && s.code == typed })
        .collect();
    let exact = all.iter().find(|s| s.code == typed);
    let longer = all.iter().find(|s| s.code.len() > typed.len());
    let more = if total > MAX_ROWS { format!(" {} more, keep typing.", total - MAX_ROWS) } else { String::new() };
    let (footer, footer_error) = if shortcuts.is_empty() {
        ("No shortcuts yet. Add some in Nonet settings.".to_string(), false)
    } else if typed.is_empty() {
        (format!("{} Esc to cancel.{more}", if tap() { "Type a code." } else { "Keep holding and type a code." }), false)
    } else if total == 0 {
        (format!("No shortcut starts with {typed}. Backspace removes a digit."), true)
    } else if let (Some(e), Some(l)) = (exact, longer) {
        (format!("{} for {}, or type {} for {}. Backspace removes a digit.", if tap() { "Pause or press Enter" } else { "Release 0" }, e.name, &l.code[typed.len()..], l.name), false)
    } else if let Some(e) = exact {
        (format!("{} to open {}. Backspace removes a digit.", if tap() { "Pause or press Enter" } else { "Release 0" }, e.name), false)
    } else {
        (format!("Keep typing to narrow it down. Esc to cancel.{more}"), false)
    };
    Model::List { typed: typed.to_string(), rows, footer, footer_error }
}

impl Model {
    pub fn size(&self) -> (f32, f32) {
        match self {
            Model::List { rows, .. } => (LIST_W, 66.0 + rows.len().max(1) as f32 * 44.0 + 8.0 + 38.0),
            Model::Message { .. } => (MSG_W, 66.0),
        }
    }
}

pub fn paint(c: &Canvas, m: &Model, alpha: f32) {
    let p = &c.g.pal;
    let (pw, ph) = m.size();
    let rect = (MARGIN, MARGIN, pw, ph);
    c.shadow(Shadow::RRect(rect, 8.0), 12.0, 32.0, 0.20);
    c.panel_fill(rect, 8.0, alpha);
    let clip = c.push_clip_rrect(rect, 8.0);
    match m {
        Model::List { typed, rows, footer, footer_error } => {
            let (x0, y0) = (MARGIN, MARGIN);
            // Header: the held 0 and the typed digits.
            let mut x = x0 + 20.0;
            c.keycap("0", (x, y0 + 16.0, 32.0, 34.0), 14.0, p.keycap_edge, 1.0);
            x += 40.0;
            for d in typed.chars() {
                c.keycap(&d.to_string(), (x, y0 + 16.0, 32.0, 34.0), 14.0, p.keycap_edge, 1.0);
                x += 40.0;
            }
            let label = match (tap(), typed.is_empty()) {
                (true, true) => "Type a code".to_string(),
                (true, false) => format!("Typed {typed}"),
                (false, true) => "Holding 0".to_string(),
                (false, false) => format!("Holding 0, typed {typed}"),
            };
            c.text(&label, (x + 0.0, y0 + 16.0, 300.0, 34.0), 13.0, 400, p.secondary, Align::Left);

            // Rows.
            let mut y = y0 + 66.0;
            if rows.is_empty() {
                y += 44.0;
            }
            for r in rows {
                let rx = x0 + 8.0;
                if r.selected {
                    c.fill_rrect((rx, y, pw - 16.0, 44.0), 4.0, p.hover);
                    c.fill_rrect((rx, y + 14.0, 3.0, 16.0), 1.5, p.accent);
                }
                let mut kx = rx + 12.0;
                for (i, d) in r.code.chars().enumerate() {
                    let dim = if i < typed.len() { 0.4 } else { 1.0 };
                    c.keycap(&d.to_string(), (kx, y + 7.0, 28.0, 30.0), 13.0, p.keycap_edge, dim);
                    kx += 32.0;
                }
                c.app_icon(r.kind, &r.target, &r.name, rx + 12.0 + 92.0 + 12.0, y + 8.0, 28.0);
                let nx = rx + 12.0 + 92.0 + 12.0 + 28.0 + 12.0;
                c.text(&r.name, (nx, y, pw - 16.0 - (nx - rx) - 140.0, 44.0), 14.0, 400, p.text, Align::Left);
                if r.selected {
                    c.text(if tap() { "Enter to open" } else { "Release 0 to open" }, (x0 + pw - 8.0 - 12.0 - 130.0, y, 130.0, 44.0), 12.0, 400, p.secondary, Align::Right);
                }
                y += 44.0;
            }
            // Footer.
            let fy = y0 + ph - 38.0;
            c.fill_rect((x0, fy, pw, 38.0), p.footer);
            c.fill_rect((x0, fy, pw, 1.0), p.border);
            c.text(footer, (x0 + 20.0, fy, pw - 40.0, 38.0), 12.0, 400, if *footer_error { p.error } else { p.secondary }, Align::Left);
        }
        Model::Message { typed, title, sub } => {
            let mut x = MARGIN + 16.0;
            for d in typed.chars() {
                c.keycap(&d.to_string(), (x, MARGIN + 16.0, 32.0, 34.0), 14.0, p.keycap_edge, 1.0);
                x += 40.0;
            }
            x += 2.0;
            c.text(title, (x, MARGIN + 14.0, MSG_W - (x - MARGIN) - 12.0, 20.0), 14.0, 600, p.text, Align::Left);
            c.text(sub, (x, MARGIN + 34.0, MSG_W - (x - MARGIN) - 12.0, 16.0), 12.0, 400, p.secondary, Align::Left);
        }
    }
    if clip.is_some() {
        c.pop_clip();
    }
    c.stroke_rrect(rect, 8.0, p.border, 1.0);
}

/// Everything a live pop-up owns. Dropping it frees the Direct2D objects and the bitmap.
struct Live {
    hwnd: HWND,
    gfx: Gfx,
    top: i32,
    left_center: i32,
}

thread_local! {
    static POPUP: RefCell<Option<Live>> = const { RefCell::new(None) };
    // The digits of the list on screen, so it can be drawn again when an icon arrives.
    static SHOWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub fn repaint(cfg: &nonet_core::Config) {
    if let Some(typed) = SHOWN.with(|s| s.borrow().clone()) {
        show(cfg, &typed);
    }
}

fn monitor_info(pt: POINT) -> (RECT, f32) {
    unsafe {
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcWork, dx as f32 / 96.0)
    }
}

use windows::Win32::Foundation::RECT;

pub fn cursor_monitor() -> (RECT, f32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    monitor_info(pt)
}

const CLASS: PCWSTR = w!("NonetPopup");

fn ensure_class() {
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let mut wc = WNDCLASSW::default();
        if GetClassInfoW(Some(inst.into()), CLASS, &mut wc).is_ok() {
            return;
        }
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wp.0 == TIMER_MESSAGE_HIDE => {
            hide();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn open_live(cfg: &nonet_core::Config) -> Option<Live> {
    ensure_class();
    let (work, scale) = cursor_monitor();
    if cfg.appearance.glass {
        crate::glass::ensure(crate::glass::around_popup(work, scale));
    }
    let gfx = Gfx::for_config(cfg, scale).ok()?;
    let hwnd = unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .ok()?
    };
    let work_h = (work.bottom - work.top) as f32;
    let top = work.top + (work_h * 0.2) as i32;
    let left_center = (work.left + work.right) / 2;
    Some(Live { hwnd, gfx, top, left_center })
}

fn render(live: &Live, model: &Model) {
    let (pw, ph) = model.size();
    let (lw, lh) = (pw + MARGIN * 2.0, ph + MARGIN * 2.0);
    let Ok(surface) = Surface::new(&live.gfx, lw, lh) else { return };
    let alpha = if live.gfx.pal.dark { 0.96 } else { 0.97 };
    let s = live.gfx.scale;
    let x = live.left_center - (surface.w / 2);
    let y = live.top - (MARGIN * s) as i32;
    live.gfx.origin.set((x, y));
    let _ = surface.draw(&live.gfx, |c| paint(c, model, alpha));
    surface.present(live.hwnd, x, y);
    unsafe {
        let _ = ShowWindow(live.hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Shows or refreshes the list for the typed digits.
pub fn show(cfg: &nonet_core::Config, typed: &str) {
    SHOWN.with(|s| *s.borrow_mut() = Some(typed.to_string()));
    let model = build(&cfg.shortcuts, typed);
    POPUP.with(|p| {
        let mut p = p.borrow_mut();
        if p.is_none() {
            *p = open_live(cfg);
        }
        if let Some(live) = p.as_ref() {
            render(live, &model);
        }
    });
}

pub fn show_message(cfg: &nonet_core::Config, typed: &str, title: &str, sub: &str) {
    SHOWN.with(|s| *s.borrow_mut() = None);
    let model = Model::Message { typed: typed.to_string(), title: title.to_string(), sub: sub.to_string() };
    POPUP.with(|p| {
        let mut p = p.borrow_mut();
        if p.is_none() {
            *p = open_live(cfg);
        }
        if let Some(live) = p.as_ref() {
            render(live, &model);
            unsafe {
                SetTimer(Some(live.hwnd), TIMER_MESSAGE_HIDE, 1400, None);
            }
        }
    });
}

pub fn hide() {
    SHOWN.with(|s| *s.borrow_mut() = None);
    if !crate::wheel::is_open() {
        crate::glass::release();
        crate::appicon::clear();
    }
    POPUP.with(|p| {
        if let Some(live) = p.borrow_mut().take() {
            unsafe {
                let _ = KillTimer(Some(live.hwnd), TIMER_MESSAGE_HIDE);
                let _ = DestroyWindow(live.hwnd);
            }
        }
    });
}

/// Sample data that matches the approved design, for `--preview`.
pub fn sample_shortcuts() -> Vec<Shortcut> {
    use nonet_core::Kind;
    let s = |c: &str, n: &str, k: Kind| Shortcut { code: c.into(), name: n.into(), kind: k, target: String::new(), args: String::new() };
    vec![
        s("1", "Chrome", Kind::App),
        s("12", "Gmail", Kind::Url),
        s("2", "University folder", Kind::Folder),
        s("23", "Timetable.pdf", Kind::File),
        s("7", "Terminal", Kind::App),
        s("789", "VS Code", Kind::App),
    ]
}

pub fn preview(path: &str, typed: &str, pal: nonet_core::theme::Palette, scale: f32, message: bool) -> windows::core::Result<()> {
    let g = Gfx::with_palette(pal, scale)?;
    let model = if message {
        Model::Message { typed: typed.to_string(), title: format!("No shortcut for {typed}"), sub: "Nothing was run.".into() }
    } else {
        build(&sample_shortcuts(), typed)
    };
    let (pw, ph) = model.size();
    let (lw, lh) = (pw + MARGIN * 2.0, ph + MARGIN * 2.0);
    let _ = wide;
    let bg_dark = pal.dark;
    render_png(&g, lw, lh, path, |c| {
        // Opaque backdrop like the design board so the translucent surface reads correctly.
        c.fill_rect((0.0, 0.0, lw, lh), Rgba::solid(if bg_dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, &model, if pal.dark { 0.96 } else { 0.97 });
    })
}
