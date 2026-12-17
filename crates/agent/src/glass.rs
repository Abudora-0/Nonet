//! Backdrop for the glass look. When the wheel or a pop-up opens, the screen behind it is
//! copied once at a quarter of its size and blurred. The panels then draw the part that lies
//! behind them, so there is no live blur and nothing runs while the wheel is idle.

use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// Each backdrop pixel covers this many screen pixels.
pub const K: i32 = 6;

pub struct Backdrop {
    /// Screen position of the top-left corner, in pixels.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Premultiplied BGRA, top-down. Opaque, since it is a copy of the screen.
    pub bgra: Vec<u8>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Backdrop>>> = const { RefCell::new(None) };
}

pub fn current() -> Option<Rc<Backdrop>> {
    CURRENT.with(|c| c.borrow().clone())
}

pub fn release() {
    CURRENT.with(|c| *c.borrow_mut() = None);
}

/// The part of the screen the wheel and its flyout can cover: the wheel in the middle and a
/// panel on either side of it.
pub fn around_wheel(work: RECT, cx: i32, cy: i32, scale: f32) -> RECT {
    let (dx, dy) = ((810.0 * scale) as i32, (300.0 * scale) as i32);
    clip(RECT { left: cx - dx, top: cy - dy, right: cx + dx, bottom: cy + dy }, work)
}

/// The part of the screen the numpad list can cover.
pub fn around_popup(work: RECT, scale: f32) -> RECT {
    let mid = (work.left + work.right) / 2;
    let top = work.top + ((work.bottom - work.top) as f32 * 0.2) as i32;
    let (dx, up, down) = ((330.0 * scale) as i32, (60.0 * scale) as i32, (520.0 * scale) as i32);
    clip(RECT { left: mid - dx, top: top - up, right: mid + dx, bottom: top + down }, work)
}

fn clip(r: RECT, work: RECT) -> RECT {
    RECT { left: r.left.max(work.left), top: r.top.max(work.top), right: r.right.min(work.right), bottom: r.bottom.min(work.bottom) }
}

/// Captures the area if there is no backdrop yet. Call before showing any of our windows.
pub fn ensure(area: RECT) {
    if current().is_some() {
        return;
    }
    let t = std::time::Instant::now();
    if let Some(b) = capture(area) {
        crate::trace!("glass backdrop {}x{} in {:.1} ms", b.w, b.h, t.elapsed().as_secs_f64() * 1000.0);
        CURRENT.with(|c| *c.borrow_mut() = Some(Rc::new(b)));
    }
}

fn capture(area: RECT) -> Option<Backdrop> {
    let (sw, sh) = (area.right - area.left, area.bottom - area.top);
    let (w, h) = (sw / K, sh / K);
    if w < 8 || h < 8 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, COLORONCOLOR);
        let _ = SetBrushOrgEx(mem, 0, 0, None);
        let t0 = std::time::Instant::now();
        let ok = StretchBlt(mem, 0, 0, w, h, Some(screen), area.left, area.top, w * K, h * K, SRCCOPY).as_bool();
        crate::trace!("glass stretch {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
        let mut bgra = Vec::new();
        if ok && !bits.is_null() {
            bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        }
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if bgra.is_empty() {
            return None;
        }
        for p in bgra.chunks_exact_mut(4) {
            p[3] = 255;
        }
        let t1 = std::time::Instant::now();
        blur(&mut bgra, w as usize, h as usize, 3);
        blur(&mut bgra, w as usize, h as usize, 3);
        boost(&mut bgra);
        crate::trace!("glass blur {:.1} ms", t1.elapsed().as_secs_f64() * 1000.0);
        Some(Backdrop { x: area.left, y: area.top, w, h, bgra })
    }
}

/// One box blur pass in each direction, with edge pixels repeated.
fn blur(px: &mut [u8], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as u32;
    // Horizontal, one row at a time.
    let mut row = vec![0u8; w * 4];
    for y in 0..h {
        let line = &mut px[y * w * 4..(y + 1) * w * 4];
        row.copy_from_slice(line);
        let mut sum = [0u32; 3];
        for k in 0..=2 * r {
            let i = k.saturating_sub(r).min(w - 1) * 4;
            for c in 0..3 {
                sum[c] += row[i + c] as u32;
            }
        }
        for x in 0..w {
            let o = x * 4;
            for c in 0..3 {
                line[o + c] = ((sum[c] + n / 2) / n) as u8;
            }
            let add = (x + r + 1).min(w - 1) * 4;
            let sub = x.saturating_sub(r) * 4;
            for c in 0..3 {
                sum[c] = sum[c] + row[add + c] as u32 - row[sub + c] as u32;
            }
        }
    }
    // Vertical, all columns at once so memory is read row by row.
    let src = px.to_vec();
    let mut sums = vec![0u32; w * 3];
    for k in 0..=2 * r {
        let y = k.saturating_sub(r).min(h - 1);
        for x in 0..w {
            for c in 0..3 {
                sums[x * 3 + c] += src[(y * w + x) * 4 + c] as u32;
            }
        }
    }
    for y in 0..h {
        let add = (y + r + 1).min(h - 1);
        let sub = y.saturating_sub(r);
        for x in 0..w {
            let o = (y * w + x) * 4;
            for c in 0..3 {
                px[o + c] = ((sums[x * 3 + c] + n / 2) / n) as u8;
                sums[x * 3 + c] = sums[x * 3 + c] + src[(add * w + x) * 4 + c] as u32 - src[(sub * w + x) * 4 + c] as u32;
            }
        }
    }
}

/// A little extra saturation, which is most of what makes frosted glass feel alive.
fn boost(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let (b, g, r) = (p[0] as f32, p[1] as f32, p[2] as f32);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let f = |v: f32| (l + (v - l) * 1.35).clamp(0.0, 255.0) as u8;
        p[0] = f(b);
        p[1] = f(g);
        p[2] = f(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_flat_color_and_spreads_an_edge() {
        let (w, h) = (16usize, 16usize);
        let mut flat = vec![200u8; w * h * 4];
        blur(&mut flat, w, h, 3);
        assert!(flat.iter().all(|&v| v == 200));

        let mut edge = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in w / 2..w {
                let o = (y * w + x) * 4;
                edge[o..o + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
        blur(&mut edge, w, h, 3);
        let mid = |x: usize| edge[(8 * w + x) * 4];
        assert!(mid(7) > 0 && mid(7) < 255 && mid(8) > mid(7));
    }
}
