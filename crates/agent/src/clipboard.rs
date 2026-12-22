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
                        icon: IconSpec::file(&f[0], dir),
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
            footer: "Click or press Enter to paste. Ctrl+click picks several.".into(),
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

fn text_bytes(t: &str) -> Vec<u8> {
    t.encode_utf16().chain(Some(0)).flat_map(|u| u.to_le_bytes()).collect()
}

/// DROPFILES header (20 bytes, wide characters), then the paths, double null terminated.
fn drop_bytes(files: &[String]) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    b[0] = 20;
    b[16] = 1;
    for f in files {
        b.extend(f.encode_utf16().flat_map(|u| u.to_le_bytes()));
        b.extend([0, 0]);
    }
    b.extend([0, 0]);
    b
}

fn write(data: &Data) -> bool {
    match data {
        Data::Text(t) => put(CF_UNICODETEXT, &text_bytes(t)),
        Data::Files(files) => {
            // Without the effect, some folder windows ignore the paste.
            put(format("Preferred DropEffect"), &5u32.to_le_bytes());
            put(CF_HDROP, &drop_bytes(files))
        }
        Data::Image { png, .. } => {
            let a = put(format("PNG"), png);
            let b = png_to_dib(png).map(|d| put(CF_DIB, &d)).unwrap_or(false);
            a || b
        }
    }
}

/// Replaces the clipboard with whatever `f` writes. Returns the sequence number after it.
fn replace(f: impl FnOnce() -> bool) -> Option<u32> {
    let hwnd = crate::app::with(|a| a.hwnd)?;
    if !open_clipboard(hwnd) {
        return None;
    }
    unsafe {
        let _ = EmptyClipboard();
        let ok = f();
        let _ = CloseClipboard();
        ok.then(|| GetClipboardSequenceNumber())
    }
}

fn put_back(data: &Data) -> bool {
    match replace(|| write(data)) {
        Some(seq) => {
            OWN_SEQ.store(seq, Relaxed);
            true
        }
        None => false,
    }
}

fn picked(rows: &[usize]) -> Vec<Data> {
    HISTORY.with(|h| {
        let h = h.borrow();
        rows.iter().filter_map(|&i| h.get(i)).map(|i| i.data.clone()).collect()
    })
}

/// Files become one list and texts one text, each in the order they were picked.
fn merge(items: Vec<Data>) -> Vec<Data> {
    let (mut files, mut texts, mut rest) = (Vec::<String>::new(), Vec::<String>::new(), Vec::new());
    for d in items {
        match d {
            Data::Files(f) => files.extend(f.into_iter().filter(|x| !files.contains(x)).collect::<Vec<_>>()),
            Data::Text(t) => texts.push(t),
            d => rest.push(d),
        }
    }
    let mut out = Vec::new();
    if !files.is_empty() {
        out.push(Data::Files(files));
    }
    if !texts.is_empty() {
        out.push(Data::Text(texts.join("\r\n")));
    }
    out.extend(rest);
    out
}

/// The files of a history row, for dragging them out.
pub fn files_of(idx: usize) -> Vec<String> {
    match picked(&[idx]).pop() {
        Some(Data::Files(f)) => f,
        _ => Vec::new(),
    }
}

pub fn remove(rows: &[usize]) {
    HISTORY.with(|h| {
        let mut i = 0;
        h.borrow_mut().retain(|_| {
            i += 1;
            !rows.contains(&(i - 1))
        });
    });
}

/// Puts rows on the clipboard without pasting them.
pub fn copy(rows: &[usize]) -> bool {
    merge(picked(rows)).first().map(put_back).unwrap_or(false)
}

/// Copies files the way Explorer does, so they can be pasted anywhere and show up in the history.
pub fn copy_files(files: &[String]) -> bool {
    !files.is_empty() && replace(|| write(&Data::Files(files.to_vec()))).is_some()
}

thread_local! {
    /// Items of a mixed paste that still have to go out, one at a time.
    static QUEUE: RefCell<(isize, VecDeque<Data>)> = const { RefCell::new((0, VecDeque::new())) };
}

/// Pastes history rows into the window that was in use. A folder window gets real files.
pub fn paste(rows: &[usize]) {
    let items = merge(picked(rows));
    let Some(first) = items.first() else { return };
    let prev = crate::wheel::previous_window();
    crate::trace!("clipboard paste {} into {}", rows[0], crate::explorer::class_of(prev));
    let folder = match first {
        // Text only turns into a file when the folder itself has the focus.
        Data::Text(_) if items.len() == 1 => Some(prev).filter(|h| crate::explorer::is_folder_window(*h) && !crate::explorer::typing_in(*h)),
        _ => crate::wheel::paste_folder(),
    };
    if let Some(hwnd) = folder {
        // Leave the items on the clipboard as well, for a second paste by hand.
        put_back(first);
        let (mut files, mut made) = (Vec::new(), Vec::new());
        for d in items {
            match d {
                Data::Files(f) => files = f,
                Data::Text(t) => made.push(("Copied text", "txt", t.into_bytes())),
                Data::Image { png, .. } => made.push(("Copied image", "png", png)),
            }
        }
        crate::explorer::paste_into(hwnd, files, made);
        return;
    }
    QUEUE.with(|q| *q.borrow_mut() = (prev.0 as isize, items.into()));
    paste_next();
}

/// Sends the next waiting item. The window needs a moment to read one before the next replaces it.
pub fn paste_next() {
    let (prev, data, more) = QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let d = q.1.pop_front();
        (HWND(q.0 as *mut _), d, !q.1.is_empty())
    });
    if data.is_some_and(|d| put_back(&d)) {
        send_paste(prev);
    }
    if more {
        crate::start_timer(crate::msg::TIMER_PASTE_NEXT, 400);
    }
}

/// Sequence number of a copied password, so only that gets cleared.
static SECRET_SEQ: AtomicU32 = AtomicU32::new(0);
pub const SECRET_SECONDS: u32 = 30;

/// Copies a password. It stays out of every clipboard history and is cleared after a while.
pub fn copy_secret(secret: &str) -> bool {
    let seq = replace(|| {
        put(format("ExcludeClipboardContentFromMonitorProcessing"), &[0; 4]);
        put(format("CanIncludeInClipboardHistory"), &[0; 4]);
        put(format("CanUploadToCloudClipboard"), &[0; 4]);
        put(CF_UNICODETEXT, &text_bytes(secret))
    });
    let Some(seq) = seq else { return false };
    OWN_SEQ.store(seq, Relaxed);
    SECRET_SEQ.store(seq, Relaxed);
    crate::start_timer(crate::msg::TIMER_SECRET, SECRET_SECONDS * 1000);
    true
}

pub fn clear_secret() {
    let seq = SECRET_SEQ.swap(0, Relaxed);
    if seq != 0 && seq == unsafe { GetClipboardSequenceNumber() } {
        if let Some(seq) = replace(|| true) {
            OWN_SEQ.store(seq, Relaxed);
        }
        crate::trace!("secret cleared");
    }
}

pub fn send_paste(prev: HWND) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_items_are_merged_by_kind() {
        let f = |v: &[&str]| Data::Files(v.iter().map(|s| s.to_string()).collect());
        let got = merge(vec![Data::Text("b".into()), f(&["x", "y"]), Data::Text("a".into()), f(&["y", "z"])]);
        assert_eq!(got.len(), 2);
        assert!(matches!(&got[0], Data::Files(v) if v.join("") == "xyz"));
        assert!(matches!(&got[1], Data::Text(t) if t == "b\r\na"));
    }
}
