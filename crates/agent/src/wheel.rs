//! The radial wheel. Geometry and painting follow the approved design (logical pixels).
//! The window exists only while the wheel is open.

use crate::gfx::*;
use crate::glass;
use crate::icons;
use crate::popup;
use nonet_core::theme::{self, Feature, Rgba, Style, ACCENT_ARC_R, CENTER_DIAMETER, INNER_R, LABEL_R, OUTER_R, SLOTS, WHEEL_DIAMETER};
use nonet_core::Config;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering::Relaxed};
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
/// How many slices hold a feature. Slices after it are empty.
pub static SLOT_COUNT: AtomicUsize = AtomicUsize::new(SLOTS);
/// The page in front, and the slice the Shelf is on, or -1.
static PAGE: AtomicUsize = AtomicUsize::new(0);
static SHELF_AT: AtomicI32 = AtomicI32::new(-1);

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
    slice_at(dx, dy).filter(|&i| i < SLOT_COUNT.load(Relaxed)).map(|i| i as i32).unwrap_or(-1)
}

pub fn is_shelf_at(x: i32, y: i32) -> bool {
    let s = slice_at_screen(x, y);
    s >= 0 && s == SHELF_AT.load(Relaxed)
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

pub struct View<'a> {
    pub hover: Option<usize>,
    pub selected: Option<usize>,
    pub slots: &'a [&'static Feature],
    /// Page in front and number of pages.
    pub page: (usize, usize),
}

/// The features shown on the wheel, in slice order.
pub fn features_of(cfg: &Config) -> Vec<&'static Feature> {
    theme::normalize_slots(&cfg.wheel.slots).iter().filter_map(|id| theme::feature(id)).collect()
}

fn pages(all: &[&'static Feature]) -> usize {
    all.len().div_ceil(SLOTS).max(1)
}

fn on_page(all: &[&'static Feature], page: usize) -> Vec<&'static Feature> {
    all.iter().skip(page * SLOTS).take(SLOTS).copied().collect()
}

/// Paints the wheel centered in a `WIN` x `WIN` canvas.
pub fn paint(c: &Canvas, v: &View) {
    let p = &c.g.pal;
    let (cx, cy) = (WIN / 2.0, WIN / 2.0);
    let r = WHEEL_DIAMETER / 2.0;
    c.shadow(Shadow::Circle(cx, cy, r), 12.0, 32.0, 0.20);
    c.panel_fill((cx - r, cy - r, r * 2.0, r * 2.0), r, p.surface.1);
    paint_rim(c, cx, cy, r);

    // Hairline dividers between the slices keep the ring readable.
    for k in 0..8 {
        let deg = k as f32 * 45.0 + 22.5;
        let (ax, ay) = polar(cx, cy, deg, INNER_R + 10.0);
        let (bx, by) = polar(cx, cy, deg, OUTER_R - 10.0);
        if p.style == Style::Classic {
            // A groove: a shadow line with a light one beside it.
            c.line(ax, ay, bx, by, Rgba::solid(0x808080), 1.0);
            c.line(ax + 1.0, ay + 1.0, bx + 1.0, by + 1.0, Rgba::solid(0xFFFFFF), 1.0);
        } else {
            c.line(ax, ay, bx, by, Rgba(p.border.0, p.border.1 * 0.7), 1.0);
        }
    }

    let lit = v.hover.or(v.selected);
    if let Some(k) = lit {
        paint_lit(c, cx, cy, k);
    }
    for (k, f) in v.slots.iter().enumerate() {
        let (bx, by) = polar(cx, cy, k as f32 * 45.0, LABEL_R);
        // Icon 38, gap 6, label line ~18: the column is centered on the label point.
        let top = by - 31.0;
        let on = lit == Some(k);
        let (ink, label) = match p.style {
            Style::Eleven if on => (p.accent, p.text),
            Style::Ten if on => (p.on_accent, p.on_accent),
            Style::Xp | Style::Classic if on => (p.on_select, p.on_select),
            _ => (p.text, p.text),
        };
        c.icon(icons::for_feature(f.id), bx - 19.0, top, 38.0, ink, 1.7);
        c.text(f.name, (bx - 50.0, top + 44.0, 100.0, 20.0), 14.0, if on { 600 } else { 500 }, label, Align::Center);
    }

    // Center: shows the hovered item.
    let chosen = lit.and_then(|k| v.slots.get(k));
    let orb = paint_hub(c, cx, cy, chosen.is_some());
    let rect = (cx - DEAD_R, cy - DEAD_R, DEAD_R * 2.0, DEAD_R * 2.0);
    match chosen {
        Some(f) => {
            c.text(f.name, (rect.0 + 8.0, cy - 22.0, rect.2 - 16.0, 22.0), 15.0, 600, p.text, Align::Center);
            c.text(f.hint, (rect.0 + 8.0, cy, rect.2 - 16.0, 18.0), 12.0, 400, p.secondary, Align::Center);
        }
        None => {
            let white = Rgba::solid(0xFFFFFF);
            let (ink, mark) = if orb { (white, Rgba::solid(0xFFD24A)) } else { (p.text, p.accent) };
            c.logo(cx - 38.0, cy - 38.0, 76.0, ink, mark);
        }
    }
    let (page, count) = v.page;
    if count > 1 {
        let x0 = cx - (count - 1) as f32 * 6.0;
        let (here, other) = if orb && chosen.is_none() {
            (Rgba::solid(0xFFFFFF), Rgba(0xFFFFFF, 0.45))
        } else {
            (p.accent, with_alpha(p.secondary, 0.4))
        };
        for i in 0..count {
            c.fill_circle(x0 + i as f32 * 12.0, cy + DEAD_R - 12.0, 3.0, if i == page { here } else { other });
        }
    }
}

/// The edge of the wheel in each Windows look.
fn paint_rim(c: &Canvas, cx: f32, cy: f32, r: f32) {
    let p = &c.g.pal;
    match p.style {
        Style::Eleven => c.stroke_circle(cx, cy, r, p.border, 1.0),
        Style::Ten => c.stroke_circle(cx, cy, r, with_alpha(p.accent, 0.75), 1.5),
        Style::Seven => {
            c.stroke_circle(cx, cy, r, Rgba(0x35506E, 0.75), 1.0);
            c.stroke_circle(cx, cy, r - 1.0, Rgba(0xFFFFFF, 0.9), 1.0);
        }
        Style::Xp => {
            c.stroke_circle(cx, cy, r, Rgba::solid(0x0055E5), 6.0);
            c.stroke_circle(cx, cy, r - 6.0, Rgba::solid(0x6FA8FF), 1.0);
        }
        Style::Classic => bevel_circle(c, cx, cy, r),
    }
}

/// The raised Windows 95 edge bent into a circle: lit from the top left.
fn bevel_circle(c: &Canvas, cx: f32, cy: f32, r: f32) {
    let rings = [(0xFFFFFF, 0x000000), (0xDFDFDF, 0x808080)];
    for (i, (top_left, bottom_right)) in rings.into_iter().enumerate() {
        let r = r - 0.75 - i as f32 * 1.5;
        for (from, color) in [(225.0, top_left), (45.0, bottom_right)] {
            let (ax, ay) = polar(cx, cy, from, r);
            let (bx, by) = polar(cx, cy, from + 180.0, r);
            c.path(&format!("M{ax:.2} {ay:.2}A{r} {r} 0 0 1 {bx:.2} {by:.2}"), None, Some((Rgba::solid(color), 1.5)));
        }
    }
}

/// The highlight of the slice under the pointer.
fn paint_lit(c: &Canvas, cx: f32, cy: f32, k: usize) {
    let p = &c.g.pal;
    let slice = slice_path(cx, cy, k);
    match p.style {
        Style::Eleven => {
            c.fill_path_rounded(&slice, 4.0, Rgba(p.accent.0, if p.dark { 0.20 } else { 0.13 }));
            c.path(&accent_arc(cx, cy, k), None, Some((p.accent, 3.5)));
        }
        // A flat tile in the accent color.
        Style::Ten => c.path(&slice, Some(p.accent), None),
        Style::Seven => {
            c.fill_path_rounded(&slice, 4.0, Rgba(0x8FC1F5, 0.55));
            c.path(&slice, None, Some((Rgba::solid(0x4A86C8), 1.0)));
        }
        Style::Xp => c.fill_path_rounded(&slice, 3.0, p.select),
        Style::Classic => c.path(&slice, Some(p.select), None),
    }
}

/// The disc in the middle. Returns true when it is a colored orb that needs a white logo.
fn paint_hub(c: &Canvas, cx: f32, cy: f32, busy: bool) -> bool {
    let p = &c.g.pal;
    let disc = (cx - DEAD_R, cy - DEAD_R, DEAD_R * 2.0, DEAD_R * 2.0);
    // Windows 7 has the blue Start orb, XP the green Start button.
    let orb = match p.style {
        Style::Seven => Some((0x6DB3F2, 0x17467F)),
        Style::Xp => Some((0x6CC25C, 0x256B1C)),
        _ => None,
    };
    match orb {
        Some((top, bottom)) if !busy => {
            c.fill_gradient(disc, DEAD_R, Rgba::solid(top), Rgba::solid(bottom));
            let shine = (cx - DEAD_R * 0.72, cy - DEAD_R + 4.0, DEAD_R * 1.44, DEAD_R * 0.8);
            c.fill_gradient(shine, DEAD_R * 0.4, Rgba(0xFFFFFF, 0.45), Rgba(0xFFFFFF, 0.04));
            c.stroke_circle(cx, cy, DEAD_R, Rgba(0xFFFFFF, 0.85), 2.0);
            true
        }
        _ => {
            c.fill_circle(cx, cy, DEAD_R, if p.style == Style::Classic { p.surface } else { p.solid });
            match p.style {
                Style::Classic => bevel_circle(c, cx, cy, DEAD_R),
                Style::Ten | Style::Seven | Style::Xp => c.stroke_circle(cx, cy, DEAD_R, with_alpha(p.accent, 0.8), 1.5),
                Style::Eleven => c.stroke_circle(cx, cy, DEAD_R, p.border, 1.0),
            }
            orb.is_some()
        }
    }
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
    slots: Vec<&'static Feature>,
    all: Vec<&'static Feature>,
}

thread_local! {
    static WHEEL: RefCell<Option<Live>> = const { RefCell::new(None) };
    static PREV_FG: RefCell<isize> = const { RefCell::new(0) };
    /// The folder window meant for new files, and the one meant for a paste.
    static FOLDERS: RefCell<(isize, isize)> = const { RefCell::new((0, 0)) };
}

/// Remembers which Explorer window the user means: the one under the mouse when the mouse opened
/// the wheel, otherwise the one in use.
fn note_folders(mode: Mode, pt: POINT) {
    use crate::explorer::{is_folder_window, window_at};
    let only = |h: HWND| if is_folder_window(h) { h.0 as isize } else { 0 };
    let (front, under) = (only(previous_window()), only(window_at(pt)));
    let or = |a: isize, b: isize| if a != 0 { a } else { b };
    let pair = if mode == Mode::Hold { (or(under, front), or(under, front)) } else { (or(front, under), front) };
    FOLDERS.with(|f| *f.borrow_mut() = pair);
}

fn some_window(h: isize) -> Option<HWND> {
    (h != 0).then_some(HWND(h as *mut _))
}

pub fn folder_window() -> Option<HWND> {
    some_window(FOLDERS.with(|f| f.borrow().0))
}

pub fn paste_folder() -> Option<HWND> {
    some_window(FOLDERS.with(|f| f.borrow().1))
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
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // The system can leave a busy cursor over a window that never asked for one.
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            LRESULT(1)
        }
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
    let view = View { hover: live.hover, selected: live.selected, slots: &live.slots, page: (PAGE.load(Relaxed), pages(&live.all)) };
    let _ = surface.draw(&live.gfx, |c| paint(c, &view));
    crate::trace!("redraw draw {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let half = surface.w / 2;
    surface.present(live.hwnd, live.center.0 - half, live.center.1 - surface.h / 2);
    crate::trace!("redraw present {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
}

fn note_page(page: usize, slots: &[&'static Feature]) {
    PAGE.store(page, Relaxed);
    SLOT_COUNT.store(slots.len(), Relaxed);
    SHELF_AT.store(slots.iter().position(|f| f.id == "shelf").map(|i| i as i32).unwrap_or(-1), Relaxed);
}

/// Turns to the next or previous page of features, around the end.
pub fn turn_page(forward: bool) {
    let count = WHEEL.with(|w| w.borrow().as_ref().map(|l| pages(&l.all))).unwrap_or(1);
    if count < 2 {
        return;
    }
    crate::panel::close();
    WHEEL.with(|w| {
        if let Some(live) = w.borrow_mut().as_mut() {
            let page = (PAGE.load(Relaxed) + if forward { 1 } else { count - 1 }) % count;
            live.slots = on_page(&live.all, page);
            live.selected = None;
            note_page(page, &live.slots);
            live.hover = live.hover.filter(|h| *h < live.slots.len());
            crate::trace!("wheel page {}", page);
            redraw(live);
        }
    });
}

/// Hides or shows the wheel while files are dragged out of a panel.
pub fn set_visible(on: bool) {
    WHEEL.with(|w| {
        if let Some(live) = w.borrow().as_ref() {
            let _ = unsafe { ShowWindow(live.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
        }
    });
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
        note_folders(mode, pt);
        if cfg.glass() {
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
        let all = features_of(cfg);
        let slots = on_page(&all, 0);
        note_page(0, &slots);
        let live = Live { hwnd, gfx, center: (cx, cy), hover: None, selected: None, code: String::new(), slots, all };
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
    if cfg.glass() {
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
    let Some(feature) = features_of(cfg).get(PAGE.load(Relaxed) * SLOTS + slice).copied() else { return };
    crate::trace!("wheel activate {}", feature.id);
    match feature.id {
        "screenshot" => {
            close();
            // Windows screen clipping: lighter than doing our own region capture.
            crate::launch::open("ms-screenclip:", "");
        }
        _ => {
            set_selected(Some(slice));
            // From here the wheel stays open and works by clicking.
            HOLD_MODE.store(false, Relaxed);
            if let Some(kind) = crate::panel::Kind::from_feature(feature.id) {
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
        let slots: Vec<&Feature> = theme::DEFAULT_SLOTS.iter().filter_map(|id| theme::feature(id)).collect();
        // A hover past the first page previews the second one.
        let page = hover.unwrap_or(0) / SLOTS;
        paint(c, &View { hover: hover.map(|h| h % SLOTS), selected: None, slots: &on_page(&slots, page), page: (page, 2) });
    })?;
    Ok(())
}
