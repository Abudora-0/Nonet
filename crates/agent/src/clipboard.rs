//! Clipboard history. Lives in memory only and is gone when the agent exits. Items that password
//! managers mark as private are never stored. Images are kept as PNG to keep memory small.

use crate::panel::{Content, IconSpec, Row};
use crate::util::wide;
use nonet_core::Config;
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_HDROP: u32 = 15;
const MAX_TEXT_BYTES: usize = 512 * 1024;

#[derive(Clone)]
pub enum Data {
    Text(String),
    Files(Vec<String>),
    Image { png: Vec<u8>, w: u32, h: u32 },
}

struct Item {
    data: Data,
    at: Instant,
    hash: u64,
}

thread_local! {
    static HISTORY: RefCell<VecDeque<Item>> = const { RefCell::new(VecDeque::new()) };
}

static LISTENING: AtomicBool = AtomicBool::new(false);
/// Sequence number of the last clipboard write we made ourselves, so we skip our own paste.
static OWN_SEQ: AtomicU32 = AtomicU32::new(0);

/// Starts or stops listening to match the setting.
pub fn apply(hwnd: HWND, enabled: bool) {
    unsafe {
        if enabled && !LISTENING.swap(true, Relaxed) {
            let _ = AddClipboardFormatListener(hwnd);
        } else if !enabled && LISTENING.swap(false, Relaxed) {
            let _ = RemoveClipboardFormatListener(hwnd);
            HISTORY.with(|h| h.borrow_mut().clear());
        }
    }
}

fn format(name: &str) -> u32 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

fn available(f: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(f).is_ok() }
}

/// Clipboard owners flag sensitive content with these formats (password managers, mostly).
fn private() -> bool {
    if available(format("ExcludeClipboardContentFromMonitorProcessing")) || available(format("Clipboard Viewer Ignore")) {
        return true;
    }
    let f = format("CanIncludeInClipboardHistory");
    if available(f) {
        if let Some(b) = read_bytes(f) {
            return b.len() >= 4 && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0;
        }
    }
    false
}

fn read_bytes(f: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = GetClipboardData(f).ok()?;
        let g = HGLOBAL(h.0);
        let size = GlobalSize(g);
        let p = GlobalLock(g) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, size).to_vec();
        let _ = GlobalUnlock(g);
        Some(v)
    }
}

fn read_text() -> Option<String> {
    let b = read_bytes(CF_UNICODETEXT)?;
    if b.len() > MAX_TEXT_BYTES * 2 {
        return None;
    }
    let units: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    let s = String::from_utf16_lossy(&units);
    if s.trim().is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_files() -> Option<Vec<String>> {
    unsafe {
        let h = GetClipboardData(CF_HDROP).ok()?;
        let drop = HDROP(h.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        let mut out = Vec::new();
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, i, Some(&mut buf));
            out.push(String::from_utf16_lossy(&buf[..len]));
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }
}

fn open_clipboard(hwnd: HWND) -> bool {
    for _ in 0..5 {
        if unsafe { OpenClipboard(Some(hwnd)).is_ok() } {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    false
}

fn hash_of(d: &Data) -> u64 {
    let mut h = DefaultHasher::new();
    match d {
        Data::Text(t) => t.hash(&mut h),
        Data::Files(f) => f.hash(&mut h),
        Data::Image { png, .. } => png.hash(&mut h),
    }
    h.finish()
}

/// Called on WM_CLIPBOARDUPDATE.
pub fn on_update(hwnd: HWND, cfg: &Config) {
    if !cfg.clipboard.enabled || unsafe { GetClipboardSequenceNumber() } == OWN_SEQ.load(Relaxed) {
        return;
    }
    if !open_clipboard(hwnd) {
        return;
    }
    let data = if private() {
        None
    } else if available(CF_HDROP) {
        read_files().map(Data::Files)
    } else if available(CF_UNICODETEXT) {
        read_text().map(Data::Text)
    } else if available(CF_DIB) {
        let max = cfg.clipboard.max_image_mb.max(1) * 1024 * 1024;
        read_bytes(CF_DIB).and_then(|dib| dib_to_png(&dib)).filter(|(png, _, _)| png.len() <= max).map(|(png, w, h)| Data::Image { png, w, h })
    } else {
        None
    };
    unsafe {
        let _ = CloseClipboard();
    }
    let Some(data) = data else { return };
    let hash = hash_of(&data);
    let max_items = cfg.clipboard.max_items.clamp(5, 100);
    let image_cap = cfg.clipboard.max_image_mb.max(1) * 1024 * 1024 * 3;
    HISTORY.with(|h| {
        let mut h = h.borrow_mut();
        h.retain(|i| i.hash != hash);
        h.push_front(Item { data, at: Instant::now(), hash });
        h.truncate(max_items);
        crate::trace!("clipboard stored, {} items", h.len());
        // Keep the memory for images bounded.
        let mut total = 0usize;
        h.retain(|i| match &i.data {
            Data::Image { png, .. } => {
                total += png.len();
                total <= image_cap
            }
            _ => true,
        });
    });
}

fn ago(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    match s {
        0..=4 => "now".into(),
        5..=59 => format!("{s} s ago"),
        60..=3599 => format!("{} min ago", s / 60),
        _ => format!("{} h ago", s / 3600),
    }
}

fn first_line(s: &str) -> String {
    let line = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    line.chars().take(100).collect()
}

pub fn content(cfg: &Config) -> Content {
    HISTORY.with(|h| {
        let h = h.borrow();
        crate::trace!("clipboard content {} items", h.len());
        let rows: Vec<Row> = h
            .iter()
            .map(|i| match &i.data {
                Data::Text(t) => Row {
                    icon: IconSpec::Glyph(crate::icons::TEXT),
                    title: first_line(t),
                    sub: format!("Text, {} characters", t.chars().count()),
                    right: ago(i.at),
                    removable: false,
                },
                Data::Files(f) => {
                    let name = std::path::Path::new(&f[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let title = if f.len() > 1 { format!("{name} and {} more", f.len() - 1) } else { name };
                    let dir = f.len() == 1 && std::path::Path::new(&f[0]).is_dir();
                    Row {
                        icon: IconSpec::Glyph(if dir { crate::icons::FOLDER } else { crate::icons::FILE }),
                        title,
                        sub: if f.len() > 1 { format!("{} files copied", f.len()) } else { "Copied file".into() },
                        right: ago(i.at),
                        removable: false,
                    }
                }
                Data::Image { w, h, .. } => Row {
                    icon: IconSpec::Glyph(crate::icons::IMAGE),
                    title: "Image".into(),
                    sub: format!("{w} x {h} pixels"),
                    right: ago(i.at),
                    removable: false,
                },
            })
            .collect();
        Content {
            title: "Clipboard".into(),
            meta: format!("{} of {}", rows.len(), cfg.clipboard.max_items.clamp(5, 100)),
            rows,
            empty: ("Nothing copied yet".into(), "Copy something and it will show up here. History stays in memory and is cleared when Nonet exits.".into()),
            footer: "Click or press Enter to paste into the window you were using.".into(),
            ..Default::default()
        }
    })
}

/// Text currently on the clipboard, for pasting into the search box.
pub fn current_text() -> Option<String> {
    let hwnd = crate::app::with(|a| a.hwnd)?;
    if !open_clipboard(hwnd) {
        return None;
    }
    let t = read_text();
    unsafe {
        let _ = CloseClipboard();
    }
    t
}

fn put(format: u32, bytes: &[u8]) -> bool {
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(g);
        SetClipboardData(format, Some(HANDLE(g.0))).is_ok()
    }
}

/// Puts the item back on the clipboard and presses Ctrl+V in the window that was in front.
pub fn paste(idx: usize, prev: HWND) {
    let Some(data) = HISTORY.with(|h| h.borrow().get(idx).map(|i| i.data.clone())) else { return };
    crate::trace!("clipboard paste {}", idx);
    let Some(hwnd) = crate::app::with(|a| a.hwnd) else { return };
    if !open_clipboard(hwnd) {
        return;
    }
    unsafe {
        let _ = EmptyClipboard();
    }
    let ok = match &data {
        Data::Text(t) => {
            let mut b: Vec<u8> = t.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect();
            b.shrink_to_fit();
            put(CF_UNICODETEXT, &b)
        }
        Data::Files(files) => {
            // DROPFILES header (20 bytes, wide characters) then the paths, double null terminated.
            let mut b = vec![0u8; 20];
            b[0] = 20;
            b[16] = 1;
            for f in files {
                b.extend(f.encode_utf16().flat_map(|u| u.to_le_bytes()));
                b.extend([0, 0]);
            }
            b.extend([0, 0]);
            put(CF_HDROP, &b)
        }
        Data::Image { png, .. } => {
            let a = put(format("PNG"), png);
            let b = png_to_dib(png).map(|d| put(CF_DIB, &d)).unwrap_or(false);
            a || b
        }
    };
    unsafe {
        let _ = CloseClipboard();
        OWN_SEQ.store(GetClipboardSequenceNumber(), Relaxed);
    }
    if ok {
        send_paste(prev);
    }
}

fn send_paste(prev: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};
    unsafe {
        if !prev.0.is_null() && GetForegroundWindow() != prev {
            let _ = SetForegroundWindow(prev);
        }
        let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: crate::hooks::TAG,
                },
            },
        };
        let v = VIRTUAL_KEY(0x56);
        SendInput(&[key(VK_CONTROL, false), key(v, false), key(v, true), key(VK_CONTROL, true)], std::mem::size_of::<INPUT>() as i32);
    }
}

// Image conversion between the clipboard DIB and PNG, through the Windows imaging component.

fn dib_to_png(dib: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    if dib.len() < 40 || dib.len() > 96 * 1024 * 1024 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes([dib[o], dib[o + 1], dib[o + 2], dib[o + 3]]);
    let hdr = u32_at(0) as usize;
    let (w, h) = (u32_at(4) as i32, u32_at(8) as i32);
    let bpp = u16::from_le_bytes([dib[14], dib[15]]) as usize;
    let comp = u32_at(16);
    let used = u32_at(32) as usize;
    if w <= 0 || h == 0 || !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) || hdr < 40 {
        return None;
    }
    let masks = if comp == 3 && hdr == 40 { 12 } else { 0 };
    let off = hdr + masks + used * 4;
    let (wu, hu) = (w as usize, h.unsigned_abs() as usize);
    let stride = (wu * bpp).div_ceil(32) * 4;
    if dib.len() < off + stride * hu {
        return None;
    }
    // WIC wants top-down rows; clipboard bitmaps are usually bottom-up.
    let mut rows = Vec::with_capacity(stride * hu);
    for y in 0..hu {
        let src = if h > 0 { hu - 1 - y } else { y };
        rows.extend_from_slice(&dib[off + src * stride..off + (src + 1) * stride]);
    }
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let fmt = if bpp == 32 { GUID_WICPixelFormat32bppBGR } else { GUID_WICPixelFormat24bppBGR };
        let bmp = wic.CreateBitmapFromMemory(wu as u32, hu as u32, &fmt, stride as u32, &rows).ok()?;
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(None)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).ok()?;
        let frame = frame?;
        frame.Initialize(None).ok()?;
        frame.SetSize(wu as u32, hu as u32).ok()?;
        let mut pf = fmt;
        frame.SetPixelFormat(&mut pf).ok()?;
        frame.WriteSource(&bmp, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        enc.Commit().ok()?;
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut out = vec![0u8; stat.cbSize as usize];
        let mut read = 0u32;
        stream.Read(out.as_mut_ptr() as *mut _, out.len() as u32, Some(&mut read)).ok().ok()?;
        out.truncate(read as usize);
        Some((out, wu as u32, hu as u32))
    }
}

fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(png))?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h).ok()?;
        let stride = w as usize * 4;
        let mut px = vec![0u8; stride * h as usize];
        conv.CopyPixels(std::ptr::null(), stride as u32, &mut px).ok()?;
        let mut out = Vec::with_capacity(40 + px.len());
        out.extend(40u32.to_le_bytes());
        out.extend((w as i32).to_le_bytes());
        out.extend((h as i32).to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(32u16.to_le_bytes());
        out.extend([0u8; 24]);
        for y in (0..h as usize).rev() {
            out.extend_from_slice(&px[y * stride..(y + 1) * stride]);
        }
        Some(out)
    }
}
