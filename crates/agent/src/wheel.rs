//! The radial wheel. Geometry and painting follow the approved design (logical pixels).
//! The window exists only while the wheel is open.

use crate::gfx::*;
use crate::glass;
use crate::icons;
use crate::popup;
use nonet_core::theme::{self, Rgba, ACCENT_ARC_R, CENTER_DIAMETER, INNER_R, LABEL_R, OUTER_R, SLICES, WHEEL_DIAMETER};
use nonet_core::Config;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MARGIN: f32 = 48.0;
pub const WIN: f32 = WHEEL_DIAMETER + MARGIN * 2.0;
const GAP: f32 = 8.0;
const DEAD_R: f32 = CENTER_DIAMETER / 2.0;

// State the low-level mouse hook reads without touching any RefCell.
pub static ACTIVE: AtomicBool = AtomicBool::new(false);
pub static HOLD_MODE: AtomicBool = AtomicBool::new(false);
pub static TEXT_FOCUS: AtomicBool = AtomicBool::new(false);
pub static CENTER_X: AtomicI32 = AtomicI32::new(0);
pub static CENTER_Y: AtomicI32 = AtomicI32::new(0);
pub static SCALE_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000);
pub static HOVER: AtomicI32 = AtomicI32::new(-1);

pub fn scale() -> f32 {
    f32::from_bits(SCALE_BITS.load(Relaxed))
}

/// Slice index for an offset from the wheel center in logical pixels.
pub fn slice_at(dx: f32, dy: f32) -> Option<usize> {
    let r = (dx * dx + dy * dy).sqrt();
    if !(DEAD_R..=WHEEL_DIAMETER / 2.0).contains(&r) {
        return None;
    }
    let mut a = dx.atan2(-dy).to_degrees();
    if a < 0.0 {
        a += 360.0;
    }
    Some((((a + 22.5) / 45.0) as usize) % 8)
}

/// Used by the hook: screen position to slice, or -1.
pub fn slice_at_screen(x: i32, y: i32) -> i32 {
    let s = scale();
    let dx = (x - CENTER_X.load(Relaxed)) as f32 / s;
    let dy = (y - CENTER_Y.load(Relaxed)) as f32 / s;
    slice_at(dx, dy).map(|i| i as i32).unwrap_or(-1)
}

pub fn inside_disc(x: i32, y: i32) -> bool {
    let s = scale();
    let dx = (x - CENTER_X.load(Relaxed)) as f32 / s;
    let dy = (y - CENTER_Y.load(Relaxed)) as f32 / s;
    (dx * dx + dy * dy).sqrt() <= WHEEL_DIAMETER / 2.0
}

fn polar(cx: f32, cy: f32, deg: f32, r: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Point where a slice side (offset `GAP` from the radial boundary) meets radius `r`.
fn side_point(cx: f32, cy: f32, boundary_deg: f32, r: f32, left: bool) -> (f32, f32) {
    let a = boundary_deg.to_radians();
    let (ux, uy) = (a.sin(), -a.cos());
    let (nx, ny) = (a.cos(), a.sin());
    let t = (r * r - GAP * GAP).sqrt();
    let sign = if left { 1.0 } else { -1.0 };
    (cx + t * ux + sign * GAP * nx, cy + t * uy + sign * GAP * ny)
}

fn slice_path(cx: f32, cy: f32, k: usize) -> String {
    let c = k as f32 * 45.0;
    let (o1x, o1y) = side_point(cx, cy, c - 22.5, OUTER_R, true);
    let (o2x, o2y) = side_point(cx, cy, c + 22.5, OUTER_R, false);
    let (i1x, i1y) = side_point(cx, cy, c - 22.5, INNER_R, true);
    let (i2x, i2y) = side_point(cx, cy, c + 22.5, INNER_R, false);
    format!(
        "M{o1x:.2} {o1y:.2}A{OUTER_R} {OUTER_R} 0 0 1 {o2x:.2} {o2y:.2}L{i2x:.2} {i2y:.2}A{INNER_R} {INNER_R} 0 0 0 {i1x:.2} {i1y:.2}Z"
    )
}

fn accent_arc(cx: f32, cy: f32, k: usize) -> String {
    let c = k as f32 * 45.0;
    let (ax, ay) = polar(cx, cy, c - 11.0, ACCENT_ARC_R);
    let (bx, by) = polar(cx, cy, c + 11.0, ACCENT_ARC_R);
    format!("M{ax:.2} {ay:.2}A{ACCENT_ARC_R} {ACCENT_ARC_R} 0 0 1 {bx:.2} {by:.2}")
}

pub struct View {
    pub hover: Option<usize>,
    pub selected: Option<usize>,
}

/// Paints the wheel centered in a `WIN` x `WIN` canvas.
pub fn paint(c: &Canvas, v: &View) {
    let p = &c.g.pal;
    let (cx, cy) = (WIN / 2.0, WIN / 2.0);
    let r = WHEEL_DIAMETER / 2.0;
    c.shadow(Shadow::Circle(cx, cy, r), 12.0, 32.0, 0.20);
    c.panel_fill((cx - r, cy - r, r * 2.0, r * 2.0), r, p.surface.1);
    c.stroke_circle(cx, cy, r, p.border, 1.0);

    let lit = v.hover.or(v.selected);
    if let Some(k) = lit {
        c.fill_path_rounded(&slice_path(cx, cy, k), 4.0, p.hover);
        c.path(&accent_arc(cx, cy, k), None, Some((p.accent, 3.5)));
    }
    for k in 0..8 {
        let (bx, by) = polar(cx, cy, k as f32 * 45.0, LABEL_R);
        // Icon 32, gap 5, label line ~17: the column is centered on the label point.
        let top = by - 27.5;
        c.icon(icons::WHEEL[k], bx - 16.0, top, 32.0, p.text, 1.5);
        c.text(SLICES[k].0, (bx - 48.0, top + 37.0, 96.0, 18.0), 13.0, 400, p.text, Align::Center);
    }

    // Center: shows the hovered item.
    let rect = (cx - DEAD_R, cy - DEAD_R, DEAD_R * 2.0, DEAD_R * 2.0);
    c.fill_circle(cx, cy, DEAD_R, p.solid);
    c.stroke_circle(cx, cy, DEAD_R, p.border, 1.0);
    let (name, hint) = match lit {
        Some(k) => SLICES[k],
        None => ("Nonet", "Move to choose"),
    };
    c.text(name, (rect.0 + 8.0, cy - 22.0, rect.2 - 16.0, 22.0), 15.0, 600, p.text, Align::Center);
    c.text(hint, (rect.0 + 8.0, cy, rect.2 - 16.0, 18.0), 12.0, 400, p.secondary, Align::Center);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// Opened by holding the middle button: release over a slice selects it.
    Hold,
    /// Opened by the hotkey: click a slice to select it.
    Click,
}

struct Live {
    hwnd: HWND,
    gfx: Gfx,
    /// Wheel center in screen pixels.
    center: (i32, i32),
    hover: Option<usize>,
    selected: Option<usize>,
    code: String,
}

thread_local! {
    static WHEEL: RefCell<Option<Live>> = const { RefCell::new(None) };
    static PREV_FG: RefCell<isize> = const { RefCell::new(0) };
}

pub fn previous_window() -> HWND {
    HWND(PREV_FG.with(|p| *p.borrow()) as *mut _)
}

const CLASS: PCWSTR = w!("NonetWheel");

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
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn is_open() -> bool {
    ACTIVE.load(Relaxed)
}

fn redraw(live: &Live) {
    let t = std::time::Instant::now();
    let Ok(surface) = Surface::new(&live.gfx, WIN, WIN) else { return };
    live.gfx.origin.set((live.center.0 - surface.w / 2, live.center.1 - surface.h / 2));
    crate::trace!("redraw surface {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let view = View { hover: live.hover, selected: live.selected };
    let _ = surface.draw(&live.gfx, |c| paint(c, &view));
    crate::trace!("redraw draw {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let half = surface.w / 2;
    surface.present(live.hwnd, live.center.0 - half, live.center.1 - surface.h / 2);
    crate::trace!("redraw present {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
}

/// Opens the wheel at the cursor. `t0` is when the trigger fired, for the timing log.
pub fn open(cfg: &Config, mode: Mode, t0: std::time::Instant) {
    if is_open() {
        return;
    }
    ensure_class();
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let (work, scale) = popup::cursor_monitor();
        let half = (WHEEL_DIAMETER / 2.0 * scale) as i32 + 4;
        let cx = pt.x.clamp(work.left + half, (work.right - half).max(work.left + half));
        let cy = pt.y.clamp(work.top + half, (work.bottom - half).max(work.top + half));

        PREV_FG.with(|p| *p.borrow_mut() = GetForegroundWindow().0 as isize);
        if cfg.appearance.glass {
            glass::ensure(glass::around_wheel(work, cx, cy, scale));
        }
        let Ok(gfx) = Gfx::for_config(cfg, scale) else { return };
        crate::trace!("wheel gfx ready {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
        ) else {
            return;
        };
        crate::shelf::register_target(hwnd, crate::shelf::Area::Wheel);
        let live = Live { hwnd, gfx, center: (cx, cy), hover: None, selected: None, code: String::new() };
        crate::trace!("wheel window ready {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
        redraw(&live);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        crate::trace!("wheel open: {:.1} ms from trigger", t0.elapsed().as_secs_f64() * 1000.0);

        CENTER_X.store(cx, Relaxed);
        CENTER_Y.store(cy, Relaxed);
        SCALE_BITS.store(scale.to_bits(), Relaxed);
        HOVER.store(-1, Relaxed);
        HOLD_MODE.store(mode == Mode::Hold, Relaxed);
        TEXT_FOCUS.store(false, Relaxed);
        ACTIVE.store(true, Relaxed);
        WHEEL.with(|w| *w.borrow_mut() = Some(live));
        // The wheel may open with the cursor already over a slice.
        let _ = SetCursorPos(pt.x, pt.y);
    }
}

/// Takes over the keyboard and mouse like an open wheel, but shows no wheel. Used by the
/// stand-alone Search, which is a panel on its own.
pub fn open_headless(cfg: &Config) {
    if is_open() {
        return;
    }
    let (work, scale) = popup::cursor_monitor();
    PREV_FG.with(|p| *p.borrow_mut() = unsafe { GetForegroundWindow() }.0 as isize);
    if cfg.appearance.glass {
        glass::ensure(glass::around_popup(work, scale));
    }
    // Far away, so no slice or disc is ever under the cursor.
    CENTER_X.store(-100_000, Relaxed);
    CENTER_Y.store(-100_000, Relaxed);
    SCALE_BITS.store(scale.to_bits(), Relaxed);
    HOVER.store(-1, Relaxed);
    HOLD_MODE.store(false, Relaxed);
    TEXT_FOCUS.store(false, Relaxed);
    ACTIVE.store(true, Relaxed);
}

pub fn close() {
    if ACTIVE.load(Relaxed) {
        crate::trace!("wheel close");
    }
    ACTIVE.store(false, Relaxed);
    TEXT_FOCUS.store(false, Relaxed);
    HOVER.store(-1, Relaxed);
    crate::panel::close();
    popup::hide();
    crate::glass::release();
    crate::appicon::clear();
    if let Some(live) = WHEEL.with(|w| w.borrow_mut().take()) {
        crate::shelf::revoke_target(live.hwnd);
        unsafe {
            let _ = DestroyWindow(live.hwnd);
        }
    }
}

pub fn hover(slice: i32) {
    WHEEL.with(|w| {
        if let Some(live) = w.borrow_mut().as_mut() {
            let new = if slice >= 0 { Some(slice as usize) } else { None };
            if live.hover != new {
                live.hover = new;
                redraw(live);
            }
        }
    });
}

pub fn hovered() -> Option<usize> {
    WHEEL.with(|w| w.borrow().as_ref().and_then(|l| l.hover))
}

pub fn code() -> String {
    WHEEL.with(|w| w.borrow().as_ref().map(|l| l.code.clone()).unwrap_or_default())
}

pub fn set_code(cfg: &Config, code: String) {
    WHEEL.with(|w| {
        if let Some(live) = w.borrow_mut().as_mut() {
            live.code = code.clone();
        }
    });
    if code.is_empty() {
        popup::hide();
    } else {
        popup::show(cfg, &code);
    }
}

pub fn set_selected(slice: Option<usize>) {
    WHEEL.with(|w| {
        if let Some(live) = w.borrow_mut().as_mut() {
            live.selected = slice;
            redraw(live);
        }
    });
}

/// Screen rectangle of the wheel disc, for placing flyouts.
pub fn disc_rect() -> Option<(i32, i32, i32)> {
    WHEEL.with(|w| w.borrow().as_ref().map(|l| (l.center.0, l.center.1, (WHEEL_DIAMETER / 2.0 * l.gfx.scale) as i32)))
}

/// Runs what a slice does. Slices that need a flyout open one beside the wheel.
pub fn activate(cfg: &Config, slice: usize) {
    crate::trace!("wheel activate {}", SLICES[slice].0);
    match slice {
        3 => {
            close();
            // Windows screen clipping: lighter than doing our own region capture.
            crate::launch::open("ms-screenclip:", "");
        }
        _ => {
            set_selected(Some(slice));
            // From here the wheel stays open and works by clicking.
            HOLD_MODE.store(false, Relaxed);
            if let Some(kind) = crate::panel::Kind::from_slice(slice) {
                crate::panel::open(kind, cfg);
            }
        }
    }
}

/// `nonet --preview wheel out.png [--hover 0] [--dark] [--scale 1]`
pub fn preview(path: &str, hover: Option<usize>, pal: nonet_core::theme::Palette, scale: f32) -> windows::core::Result<()> {
    let g = Gfx::with_palette(pal, scale)?;
    render_png(&g, WIN, WIN, path, |c| {
        c.fill_rect((0.0, 0.0, WIN, WIN), Rgba::solid(if pal.dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, &View { hover, selected: None });
    })?;
    let _ = theme::SLICES;
    Ok(())
}
