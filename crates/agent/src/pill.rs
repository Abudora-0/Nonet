//! A small always-visible card shown while a voice memo is recording: a blinking dot, the
//! elapsed time and a Stop button. It exists only during a recording.

use crate::gfx::*;
use crate::msg::*;
use nonet_core::theme::Rgba;
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

const MARGIN: f32 = 24.0;
const W: f32 = 252.0;
const H: f32 = 52.0;
/// The Stop button inside the card, in card coordinates.
const BTN: (f32, f32, f32, f32) = (W - 12.0 - 78.0, 10.0, 78.0, 32.0);
const TIMER_TICK: usize = 1;
const CLASS: PCWSTR = w!("NonetRecordingPill");

struct Live {
    hwnd: HWND,
    gfx: Gfx,
    x: i32,
    y: i32,
    blink: bool,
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

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            LRESULT(1)
        }
        WM_TIMER if wp.0 == TIMER_TICK => {
            tick();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
            let scale = PILL.with(|p| p.borrow().as_ref().map(|l| l.gfx.scale)).unwrap_or(1.0);
            let (x, y) = (x / scale - MARGIN, y / scale - MARGIN);
            if x >= BTN.0 && x <= BTN.0 + BTN.2 && y >= BTN.1 && y <= BTN.1 + BTN.3 {
                if let Some(main) = crate::app::with(|a| a.hwnd) {
                    let _ = PostMessageW(Some(main), WM_VOICE_STOP, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn paint(c: &Canvas, secs: u64, blink: bool) {
    let p = &c.g.pal;
    let rect = (MARGIN, MARGIN, W, H);
    c.shadow(Shadow::RRect(rect, 12.0), 8.0, 24.0, 0.22);
    c.panel_fill(rect, 12.0, if p.dark { 0.97 } else { 0.98 });
    let red = Rgba::solid(0xD13438);
    c.fill_circle(MARGIN + 22.0, MARGIN + H / 2.0, 5.5, if blink { red } else { with_alpha(red, 0.35) });
    c.text("Recording", (MARGIN + 38.0, MARGIN + 8.0, 110.0, 20.0), 13.0, 600, p.text, Align::Left);
    c.text(&format!("{}:{:02}", secs / 60, secs % 60), (MARGIN + 38.0, MARGIN + 27.0, 110.0, 18.0), 12.0, 400, p.secondary, Align::Left);
    let b = (MARGIN + BTN.0, MARGIN + BTN.1, BTN.2, BTN.3);
    c.fill_rrect(b, 6.0, red);
    c.fill_rrect((b.0 + 14.0, b.1 + 11.0, 10.0, 10.0), 2.0, Rgba::solid(0xFFFFFF));
    c.text("Stop", (b.0 + 28.0, b.1, 44.0, b.3), 13.0, 600, Rgba::solid(0xFFFFFF), Align::Left);
}

fn render(live: &Live) {
    let secs = crate::voice::elapsed().unwrap_or(0);
    let Ok(surface) = Surface::new(&live.gfx, W + MARGIN * 2.0, H + MARGIN * 2.0) else { return };
    live.gfx.origin.set((live.x, live.y));
    let _ = surface.draw(&live.gfx, |c| paint(c, secs, live.blink));
    surface.present(live.hwnd, live.x, live.y);
}

fn tick() {
    if crate::voice::finished() {
        if let Some(main) = crate::app::with(|a| a.hwnd) {
            unsafe {
                let _ = PostMessageW(Some(main), WM_VOICE_STOP, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }
    PILL.with(|p| {
        if let Some(live) = p.borrow_mut().as_mut() {
            live.blink = !live.blink;
            render(live);
        }
    });
}

/// Shows the card at the top centre of the main screen.
pub fn show(cfg: &nonet_core::Config) {
    if PILL.with(|p| p.borrow().is_some()) {
        return;
    }
    ensure_class();
    let (work, scale) = unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (mi.rcWork, dx as f32 / 96.0)
    };
    let Ok(gfx) = Gfx::for_config(cfg, scale) else { return };
    let hwnd = unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None) else {
            return;
        };
        h
    };
    let width = ((W + MARGIN * 2.0) * scale) as i32;
    let x = (work.left + work.right) / 2 - width / 2;
    let y = work.top + ((16.0 - MARGIN) * scale) as i32;
    let live = Live { hwnd, gfx, x, y, blink: true };
    render(&live);
    crate::trace!("pill shown");
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TIMER_TICK, 1000, None);
    }
    PILL.with(|p| *p.borrow_mut() = Some(live));
}

pub fn hide() {
    PILL.with(|p| {
        if let Some(live) = p.borrow_mut().take() {
            crate::trace!("pill hidden");
            unsafe {
                let _ = KillTimer(Some(live.hwnd), TIMER_TICK);
                let _ = DestroyWindow(live.hwnd);
            }
        }
    });
}

/// `nonet --preview pill out.png`
pub fn preview(path: &str, pal: nonet_core::theme::Palette, scale: f32) -> windows::core::Result<()> {
    let g = Gfx::with_palette(pal, scale)?;
    let (lw, lh) = (W + MARGIN * 2.0, H + MARGIN * 2.0);
    render_png(&g, lw, lh, path, |c| {
        c.fill_rect((0.0, 0.0, lw, lh), Rgba::solid(if pal.dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, 75, true);
    })
}
