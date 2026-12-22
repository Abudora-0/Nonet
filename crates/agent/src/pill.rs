//! The card shown while a voice memo records: time, a live level meter, pause, discard and stop.
//! It can be dragged anywhere and comes back to the same place. It exists only during a recording.

use crate::gfx::*;
use crate::icons;
use crate::msg::*;
use crate::voice;
use nonet_core::theme::Rgba;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

const MARGIN: f32 = 24.0;
const W: f32 = 356.0;
const H: f32 = 56.0;
const TIMER_FRAME: usize = 1;
const FRAME_MS: u32 = 50;
/// Opacity change per frame, so the card fades in and out in about 0.2 s.
const FADE: f32 = 0.25;
const CLASS: PCWSTR = w!("NonetRecordingPill");
/// How long the discard button waits for its second click.
const SURE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    Pause,
    Discard,
    Stop,
}

/// Buttons in card coordinates.
const BUTTONS: [(Button, Rect); 3] = [
    (Button::Pause, (W - 180.0, 11.0, 34.0, 34.0)),
    (Button::Discard, (W - 142.0, 11.0, 34.0, 34.0)),
    (Button::Stop, (W - 102.0, 11.0, 90.0, 34.0)),
];

struct Live {
    hwnd: HWND,
    gfx: Gfx,
    surface: Surface,
    x: i32,
    y: i32,
    hover: Option<Button>,
    down: Option<Button>,
    /// Cursor offset inside the window while the card is dragged.
    grab: Option<(i32, i32)>,
    alpha: f32,
    closing: bool,
    /// First click on discard. The second one does it.
    asked: Option<Instant>,
}

thread_local! {
    static PILL: RefCell<Option<Live>> = const { RefCell::new(None) };
}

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

fn with<R>(f: impl FnOnce(&mut Live) -> R) -> Option<R> {
    PILL.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.as_mut().map(f)))
}

fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

fn button_at(l: &Live) -> Option<Button> {
    let c = cursor();
    let (x, y) = ((c.0 - l.x) as f32 / l.gfx.scale - MARGIN, (c.1 - l.y) as f32 / l.gfx.scale - MARGIN);
    BUTTONS.iter().find(|(_, r)| x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3).map(|b| b.0)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let hand = with(|l| button_at(l).is_some()).unwrap_or(false);
            SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).ok());
            LRESULT(1)
        }
        WM_TIMER if wp.0 == TIMER_FRAME => {
            frame();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            with(|l| {
                let c = cursor();
                l.down = button_at(l);
                l.grab = if l.down.is_none() { Some((c.0 - l.x, c.1 - l.y)) } else { None };
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut t);
            with(|l| {
                let c = cursor();
                match l.grab {
                    Some(g) => {
                        (l.x, l.y) = (c.0 - g.0, c.1 - g.1);
                        let _ = SetWindowPos(hwnd, None, l.x, l.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    None => {
                        let over = button_at(l);
                        if over != l.hover {
                            l.hover = over;
                            render(l);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with(|l| l.hover = None);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            let clicked = with(|l| {
                if l.grab.take().is_some() {
                    let (work, _) = monitor(l.x + l.surface.w / 2, l.y + l.surface.h / 2);
                    (l.x, l.y) = keep_inside(l.x, l.y, l.surface.w, l.surface.h, work, l.gfx.scale);
                    let _ = SetWindowPos(hwnd, None, l.x, l.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    remember(l.x, l.y);
                    return None;
                }
                let over = button_at(l);
                l.down.take().filter(|d| Some(*d) == over)
            })
            .flatten();
            if let Some(b) = clicked {
                click(b);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn post(discard: usize) {
    if let Some(main) = crate::app::with(|a| a.hwnd) {
        let _ = unsafe { PostMessageW(Some(main), WM_VOICE_STOP, WPARAM(discard), LPARAM(0)) };
    }
}

fn click(b: Button) {
    crate::trace!("pill click {:?}", b);
    match b {
        Button::Stop => post(0),
        Button::Pause => voice::set_paused(!voice::paused()),
        Button::Discard => {
            let sure = with(|l| {
                let sure = l.asked.is_some_and(|t| t.elapsed() < SURE);
                l.asked = Some(Instant::now());
                sure
            });
            if sure == Some(true) {
                post(1);
            }
        }
    }
    with(render);
}

struct View<'a> {
    secs: u64,
    paused: bool,
    asking: bool,
    hover: Option<Button>,
    levels: &'a [f32],
    beat: f32,
}

fn paint(c: &Canvas, v: &View) {
    let p = &c.g.pal;
    let rect = (MARGIN, MARGIN, W, H);
    c.shadow(Shadow::RRect(rect, 14.0), 8.0, 24.0, 0.22);
    c.panel_fill(rect, 14.0, if p.dark { 0.97 } else { 0.98 });
    c.stroke_rrect(rect, 14.0, p.border, 1.0);
    let red = Rgba::solid(if p.dark { 0xFF6B70 } else { 0xD13438 });
    let mid = MARGIN + H / 2.0;
    c.fill_circle(MARGIN + 22.0, mid, 5.0, if v.paused { p.secondary } else { with_alpha(red, 0.45 + 0.55 * v.beat) });
    c.text(&format!("{}:{:02}", v.secs / 60, v.secs % 60), (MARGIN + 38.0, MARGIN, 52.0, H), 16.0, 600, p.text, Align::Left);
    if v.asking {
        c.text("Discard?", (MARGIN + 92.0, MARGIN, 80.0, H), 13.0, 500, red, Align::Left);
    } else if v.paused {
        c.text("Paused", (MARGIN + 92.0, MARGIN, 80.0, H), 13.0, 400, p.secondary, Align::Left);
    } else {
        // The newest sound is on the right and the bars walk to the left.
        const BARS: usize = 16;
        for i in 0..BARS {
            let level = v.levels.len().checked_sub(BARS - i).and_then(|k| v.levels.get(k)).copied().unwrap_or(0.0);
            let h = 3.0 + level * 25.0;
            c.fill_rrect((MARGIN + 92.0 + i as f32 * 5.0, mid - h / 2.0, 3.0, h), 1.5, with_alpha(p.accent, 0.35 + 0.65 * i as f32 / BARS as f32));
        }
    }
    for (b, r) in BUTTONS {
        let r = (MARGIN + r.0, MARGIN + r.1, r.2, r.3);
        let over = v.hover == Some(b);
        match b {
            Button::Stop => {
                c.fill_rrect(r, 8.0, if over { with_alpha(p.accent, 0.88) } else { p.accent });
                c.fill_rrect((r.0 + 16.0, r.1 + 12.0, 10.0, 10.0), 2.0, p.on_accent);
                c.text("Save", (r.0 + 34.0, r.1, 50.0, r.3), 13.0, 600, p.on_accent, Align::Left);
            }
            _ => {
                if over {
                    c.fill_rrect(r, 8.0, p.hover);
                }
                let icon = match b {
                    Button::Pause if v.paused => icons::PLAY,
                    Button::Pause => icons::PAUSE,
                    _ => icons::TRASH,
                };
                c.icon(icon, r.0 + 8.0, r.1 + 8.0, 18.0, if b == Button::Discard && v.asking { red } else { p.text }, 1.6);
            }
        }
    }
}

fn render(live: &mut Live) {
    let levels = voice::levels();
    let ms = voice::elapsed_ms().unwrap_or(0);
    let view = View {
        secs: ms / 1000,
        paused: voice::paused(),
        asking: live.asked.is_some_and(|t| t.elapsed() < SURE),
        hover: live.hover,
        levels: &levels,
        beat: 0.5 + 0.5 * (ms as f32 / 1000.0 * std::f32::consts::PI * 1.4).cos(),
    };
    live.gfx.origin.set((live.x, live.y));
    let _ = live.surface.draw(&live.gfx, |c| paint(c, &view));
    live.surface.present_faded(live.hwnd, live.x, live.y, live.alpha);
}

fn frame() {
    if voice::finished() {
        post(0);
        return;
    }
    let gone = with(|l| {
        l.alpha = (l.alpha + if l.closing { -FADE } else { FADE }).clamp(0.0, 1.0);
        if l.closing && l.alpha <= 0.0 {
            return true;
        }
        if l.closing {
            l.surface.present_faded(l.hwnd, l.x, l.y, l.alpha);
        } else {
            render(l);
        }
        false
    })
    .unwrap_or(false);
    if gone {
        destroy();
    }
}

fn destroy() {
    if let Some(live) = PILL.with(|p| p.borrow_mut().take()) {
        unsafe {
            let _ = KillTimer(Some(live.hwnd), TIMER_FRAME);
            let _ = DestroyWindow(live.hwnd);
        }
    }
}

fn monitor(x: i32, y: i32) -> (RECT, f32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcWork, dx as f32 / 96.0)
    }
}

/// Keeps the visible card, without its shadow, on the screen.
fn keep_inside(x: i32, y: i32, w: i32, h: i32, work: RECT, scale: f32) -> (i32, i32) {
    let m = ((MARGIN - 8.0) * scale) as i32;
    (x.clamp(work.left - m, (work.right - w + m).max(work.left - m)), y.clamp(work.top - m, (work.bottom - h + m).max(work.top - m)))
}

fn place_file() -> std::path::PathBuf {
    nonet_core::paths::data_dir().join("recording-card.txt")
}

fn remember(x: i32, y: i32) {
    let _ = std::fs::write(place_file(), format!("{x} {y}"));
}

fn remembered() -> Option<(i32, i32)> {
    let t = std::fs::read_to_string(place_file()).ok()?;
    let mut it = t.split_whitespace().map(|n| n.parse().ok());
    Some((it.next()??, it.next()??))
}

/// Shows the card where it was left, or at the top centre of the main screen.
pub fn show(cfg: &nonet_core::Config) {
    // A card that is still fading out makes room for the new one.
    destroy();
    ensure_class();
    let spot = remembered();
    let (work, scale) = spot.map(|(x, y)| monitor(x + 200, y + 50)).unwrap_or_else(|| monitor(0, 0));
    let Ok(gfx) = Gfx::for_config(cfg, scale) else { return };
    let Ok(surface) = Surface::new(&gfx, W + MARGIN * 2.0, H + MARGIN * 2.0) else { return };
    let hwnd = unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None) else {
            return;
        };
        h
    };
    let (x, y) = spot.unwrap_or(((work.left + work.right - surface.w) / 2, work.top + ((16.0 - MARGIN) * scale) as i32));
    let (x, y) = keep_inside(x, y, surface.w, surface.h, work, scale);
    let mut live = Live { hwnd, gfx, surface, x, y, hover: None, down: None, grab: None, alpha: FADE, closing: false, asked: None };
    render(&mut live);
    crate::trace!("pill shown {} {} {} {}", x, y, live.surface.w, live.surface.h);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TIMER_FRAME, FRAME_MS, None);
    }
    PILL.with(|p| *p.borrow_mut() = Some(live));
}

/// Fades the card out.
pub fn hide() {
    with(|l| {
        if !l.closing {
            l.closing = true;
            crate::trace!("pill hidden");
        }
    });
}

/// `nonet --preview pill out.png`
pub fn preview(path: &str, pal: nonet_core::theme::Palette, scale: f32) -> windows::core::Result<()> {
    let g = Gfx::with_palette(pal, scale)?;
    let (lw, lh) = (W + MARGIN * 2.0, H + MARGIN * 2.0);
    let levels: Vec<f32> = (0..16).map(|i| ((i as f32 * 1.3).sin().abs() * 0.8 + 0.1) * if i % 5 == 0 { 0.3 } else { 1.0 }).collect();
    render_png(&g, lw, lh, path, |c| {
        c.fill_rect((0.0, 0.0, lw, lh), Rgba::solid(if pal.dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, &View { secs: 75, paused: false, asking: false, hover: Some(Button::Pause), levels: &levels, beat: 1.0 });
    })
}
