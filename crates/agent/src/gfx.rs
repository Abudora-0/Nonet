//! Thin Direct2D / DirectWrite layer. One `Gfx` is created when a pop-up appears and dropped
//! when it goes away, so an idle agent holds none of this memory.

use nonet_core::theme::{self, Palette, Rgba, Style};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{w, Interface, Result, PCWSTR};
use windows::Foundation::Numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

/// Set by `--preview --glass` so the preview windows use the glass look too.
pub static PREVIEW_GLASS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub type Rect = (f32, f32, f32, f32); // x, y, w, h

pub struct Gfx {
    pub d2d: ID2D1Factory,
    pub dw: IDWriteFactory,
    pub pal: Palette,
    pub scale: f32,
    /// Frosted glass look is on and a backdrop is available.
    pub glass: bool,
    /// Screen position in pixels of the surface being drawn, used to find its backdrop.
    pub origin: std::cell::Cell<(i32, i32)>,
    family: Vec<u16>,
    geo: RefCell<HashMap<String, ID2D1PathGeometry>>,
}

pub fn system_is_dark() -> bool {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut v: u32 = 1;
        let mut len = 4u32;
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut len),
        );
        r.is_ok() && v == 0
    }
}

pub fn col(c: Rgba) -> D2D1_COLOR_F {
    let (r, g, b) = c.rgb();
    D2D1_COLOR_F { r, g, b, a: c.1 }
}

pub fn with_alpha(c: Rgba, a: f32) -> Rgba {
    Rgba(c.0, a)
}

fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

fn rc(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

impl Gfx {
    pub fn new(dark: bool, scale: f32) -> Result<Gfx> {
        Gfx::with_palette(theme::palette(dark), scale)
    }

    /// The Windows look, color theme and glass setting the user chose in the settings.
    pub fn for_config(cfg: &nonet_core::Config, scale: f32) -> Result<Gfx> {
        let mut g = Gfx::with_palette(theme::look(cfg.style(), &cfg.appearance.theme, system_is_dark()), scale)?;
        g.glass = cfg.glass();
        Ok(g)
    }

    pub fn with_palette(pal: Palette, scale: f32) -> Result<Gfx> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut family = pal.style.font().encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
            let mut coll = None;
            dw.GetSystemFontCollection(&mut coll, false)?;
            if let Some(c) = coll {
                let (mut idx, mut exists) = (0u32, windows::core::BOOL(0));
                let _ = c.FindFamilyName(PCWSTR(family.as_ptr()), &mut idx, &mut exists);
                if !exists.as_bool() {
                    family = "Segoe UI".encode_utf16().chain(Some(0)).collect();
                }
            }
            let glass = PREVIEW_GLASS.load(std::sync::atomic::Ordering::Relaxed) && !pal.style.solid_select();
            Ok(Gfx { d2d, dw, pal, scale, glass, origin: std::cell::Cell::new((0, 0)), family, geo: RefCell::new(HashMap::new()) })
        }
    }

    pub fn path(&self, d: &str, filled: bool) -> Result<ID2D1PathGeometry> {
        let key = format!("{}{}", filled as u8, d);
        if let Some(g) = self.geo.borrow().get(&key) {
            return Ok(g.clone());
        }
        let g = unsafe { self.d2d.CreatePathGeometry()? };
        unsafe {
            let sink = g.Open()?;
            build_path(&sink, d, filled);
            sink.Close()?;
        }
        self.geo.borrow_mut().insert(key, g.clone());
        Ok(g)
    }

    fn format(&self, size: f32, weight: i32) -> Result<IDWriteTextFormat> {
        unsafe {
            self.dw.CreateTextFormat(
                PCWSTR(self.family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )
        }
    }

    pub fn text_width(&self, s: &str, size: f32, weight: i32) -> f32 {
        let w16: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(fmt) = self.format(size, weight) else { return 0.0 };
            let Ok(layout) = self.dw.CreateTextLayout(&w16, &fmt, 10000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            m.widthIncludingTrailingWhitespace
        }
    }
}

/// Parses the SVG path subset we use (M L H V A C Z, absolute and relative) into a sink.
fn build_path(sink: &ID2D1GeometrySink, d: &str, filled: bool) {
    let b = d.as_bytes();
    let mut i = 0;
    let (mut x, mut y, mut sx, mut sy) = (0f32, 0f32, 0f32, 0f32);
    let mut open = false;
    let mut cmd = b'M';
    let begin = if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW };

    fn skip(b: &[u8], i: &mut usize) {
        while *i < b.len() && (b[*i] == b' ' || b[*i] == b',') {
            *i += 1;
        }
    }
    fn num(b: &[u8], i: &mut usize) -> f32 {
        skip(b, i);
        let s = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < b.len() {
            let c = b[*i];
            if c.is_ascii_digit() {
                *i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                *i += 1;
            } else {
                break;
            }
        }
        std::str::from_utf8(&b[s..*i]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }
    fn flag(b: &[u8], i: &mut usize) -> bool {
        skip(b, i);
        let v = *i < b.len() && b[*i] == b'1';
        *i += 1;
        v
    }

    unsafe {
        loop {
            skip(b, &mut i);
            if i >= b.len() {
                break;
            }
            if b[i].is_ascii_alphabetic() {
                cmd = b[i];
                i += 1;
            }
            let rel = cmd.is_ascii_lowercase();
            match cmd.to_ascii_uppercase() {
                b'M' => {
                    let (nx, ny) = (num(b, &mut i), num(b, &mut i));
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    (x, y) = if rel { (x + nx, y + ny) } else { (nx, ny) };
                    (sx, sy) = (x, y);
                    sink.BeginFigure(pt(x, y), begin);
                    open = true;
                    cmd = if rel { b'l' } else { b'L' };
                }
                b'L' => {
                    let (nx, ny) = (num(b, &mut i), num(b, &mut i));
                    (x, y) = if rel { (x + nx, y + ny) } else { (nx, ny) };
                    sink.AddLine(pt(x, y));
                }
                b'H' => {
                    let nx = num(b, &mut i);
                    x = if rel { x + nx } else { nx };
                    sink.AddLine(pt(x, y));
                }
                b'V' => {
                    let ny = num(b, &mut i);
                    y = if rel { y + ny } else { ny };
                    sink.AddLine(pt(x, y));
                }
                b'C' => {
                    let mut p = [0f32; 6];
                    for v in p.iter_mut() {
                        *v = num(b, &mut i);
                    }
                    if rel {
                        for k in 0..3 {
                            p[k * 2] += x;
                            p[k * 2 + 1] += y;
                        }
                    }
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: pt(p[0], p[1]), point2: pt(p[2], p[3]), point3: pt(p[4], p[5]) });
                    (x, y) = (p[4], p[5]);
                }
                b'A' => {
                    let (rx, ry, rot) = (num(b, &mut i), num(b, &mut i), num(b, &mut i));
                    let large = flag(b, &mut i);
                    let sweep = flag(b, &mut i);
                    let (nx, ny) = (num(b, &mut i), num(b, &mut i));
                    let (ex, ey) = if rel { (x + nx, y + ny) } else { (nx, ny) };
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(ex, ey),
                        size: D2D_SIZE_F { width: rx, height: ry },
                        rotationAngle: rot,
                        sweepDirection: if sweep { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    });
                    (x, y) = (ex, ey);
                }
                b'Z' => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        open = false;
                    }
                    (x, y) = (sx, sy);
                }
                _ => {
                    i += 1;
                }
            }
        }
        if open {
            sink.EndFigure(if filled { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Canvas<'a> {
    pub g: &'a Gfx,
    pub rt: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl<'a> Canvas<'a> {
    pub fn new(g: &'a Gfx, rt: ID2D1RenderTarget) -> Result<Canvas<'a>> {
        unsafe {
            // Windows 95 had no smoothed text.
            let smooth = if g.pal.style == Style::Classic { D2D1_TEXT_ANTIALIAS_MODE_ALIASED } else { D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE };
            rt.SetTextAntialiasMode(smooth);
            let brush = rt.CreateSolidColorBrush(&col(Rgba::solid(0)), None)?;
            Ok(Canvas { g, rt, brush })
        }
    }

    fn set(&self, c: Rgba) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&col(c)) };
        &self.brush
    }

    pub fn clear(&self) {
        unsafe { self.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 })) };
    }

    /// The corner radius as this Windows look draws it. Circles stay circles.
    fn corner(&self, (_, _, w, h): Rect, r: f32) -> f32 {
        if r * 2.0 >= w && r * 2.0 >= h {
            r
        } else {
            self.g.pal.style.radius(r)
        }
    }

    pub fn fill_rrect(&self, rect: Rect, r: f32, c: Rgba) {
        let (x, y, w, h) = rect;
        let r = self.corner(rect, r);
        unsafe {
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rc(x, y, w, h), radiusX: r, radiusY: r }, self.set(c));
        }
    }

    /// 1px style border drawn inside the rectangle.
    pub fn stroke_rrect(&self, rect: Rect, r: f32, c: Rgba, width: f32) {
        let (x, y, w, h) = rect;
        let r = self.corner(rect, r);
        let o = width / 2.0;
        unsafe {
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rc(x + o, y + o, w - width, h - width), radiusX: (r - o).max(0.0), radiusY: (r - o).max(0.0) },
                self.set(c),
                width,
                None,
            );
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, c: Rgba) {
        unsafe {
            self.rt.FillEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r, radiusY: r }, self.set(c));
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, c: Rgba, width: f32) {
        unsafe {
            self.rt.DrawEllipse(&D2D1_ELLIPSE { point: pt(cx, cy), radiusX: r - width / 2.0, radiusY: r - width / 2.0 }, self.set(c), width, None);
        }
    }

    pub fn fill_rect(&self, (x, y, w, h): Rect, c: Rgba) {
        unsafe { self.rt.FillRectangle(&rc(x, y, w, h), self.set(c)) };
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: Rgba, width: f32) {
        unsafe { self.rt.DrawLine(pt(x1, y1), pt(x2, y2), self.set(c), width, None) };
    }

    /// Soft drop shadow like CSS `box-shadow: 0 12px 32px rgba(0,0,0,.20)`, kept outside the shape.
    pub fn shadow(&self, shape: Shadow, dy: f32, blur: f32, alpha: f32) {
        const STEPS: i32 = 14;
        if self.g.pal.style == Style::Classic {
            return;
        }
        let shape = match shape {
            Shadow::RRect(rect, r) => Shadow::RRect(rect, self.corner(rect, r)),
            circle => circle,
        };
        unsafe {
            let outer = match self.shape_geometry(&shape, 0.0, 0.0) {
                Some(g) => g,
                None => return,
            };
            // Mask: everything except the shape itself.
            let Ok(big) = self.g.d2d.CreateRectangleGeometry(&rc(-2000.0, -2000.0, 6000.0, 6000.0)) else { return };
            let geos: [Option<ID2D1Geometry>; 2] = [big.cast().ok(), outer.cast().ok()];
            let Ok(group) = self.g.d2d.CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &geos) else { return };
            let Ok(layer) = self.rt.CreateLayer(None) else { return };
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: -1.0e7, top: -1.0e7, right: 1.0e7, bottom: 1.0e7 },
                geometricMask: std::mem::ManuallyDrop::new(group.cast::<ID2D1Geometry>().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt.PushLayer(&params, &layer);
            let per = 1.0 - (1.0 - alpha).powf(1.0 / STEPS as f32 * 1.6);
            for k in 0..STEPS {
                let e = blur * (0.5 - k as f32 / STEPS as f32) * 1.6;
                if let Some(g) = self.shape_geometry(&shape, e, dy) {
                    self.rt.FillGeometry(&g, self.set(Rgba(0x000000, per)), None);
                }
            }
            self.rt.PopLayer();
            std::mem::drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
        }
    }

    unsafe fn shape_geometry(&self, s: &Shadow, expand: f32, dy: f32) -> Option<ID2D1Geometry> {
        match *s {
            Shadow::RRect((x, y, w, h), r) => {
                let g = self
                    .g
                    .d2d
                    .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT {
                        rect: rc(x - expand, y - expand + dy, w + 2.0 * expand, h + 2.0 * expand),
                        radiusX: (r + expand).max(0.0),
                        radiusY: (r + expand).max(0.0),
                    })
                    .ok()?;
                g.cast().ok()
            }
            Shadow::Circle(cx, cy, r) => {
                let g = self
                    .g
                    .d2d
                    .CreateEllipseGeometry(&D2D1_ELLIPSE { point: pt(cx, cy + dy), radiusX: (r + expand).max(0.0), radiusY: (r + expand).max(0.0) })
                    .ok()?;
                g.cast().ok()
            }
        }
    }

    /// Clips following drawing to a rounded rectangle. Pair with `pop_clip`.
    pub fn push_clip_rrect(&self, rect: Rect, r: f32) -> Option<ID2D1Layer> {
        let (x, y, w, h) = rect;
        let r = self.corner(rect, r);
        unsafe {
            let g = self
                .g
                .d2d
                .CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: rc(x, y, w, h), radiusX: r, radiusY: r })
                .ok()?;
            let layer = self.rt.CreateLayer(None).ok()?;
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F { left: -1.0e7, top: -1.0e7, right: 1.0e7, bottom: 1.0e7 },
                geometricMask: std::mem::ManuallyDrop::new(g.cast::<ID2D1Geometry>().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt.PushLayer(&params, &layer);
            std::mem::drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
            Some(layer)
        }
    }

    pub fn pop_clip(&self) {
        unsafe { self.rt.PopLayer() };
    }

    pub fn text(&self, s: &str, (x, y, w, h): Rect, size: f32, weight: i32, c: Rgba, align: Align) {
        if s.is_empty() {
            return;
        }
        unsafe {
            let Ok(fmt) = self.g.format(size, weight) else { return };
            let _ = fmt.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if let Ok(sign) = self.g.dw.CreateEllipsisTrimmingSign(&fmt) {
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                let _ = fmt.SetTrimming(&trim, &sign);
            }
            let w16: Vec<u16> = s.encode_utf16().collect();
            self.rt.DrawText(&w16, &fmt, &rc(x, y, w, h), self.set(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Wrapped text anchored at the top. When it overflows the box the end stays visible.
    /// Returns the caret position (x, y, height) relative to the box, for text typed at the end.
    pub fn text_block(&self, s: &str, (x, y, w, h): Rect, size: f32, c: Rgba) -> (f32, f32, f32) {
        unsafe {
            let Ok(fmt) = self.g.format(size, 400) else { return (0.0, 0.0, size) };
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let w16: Vec<u16> = s.encode_utf16().collect();
            // A trailing line break would be ignored when measuring, so measure with a mark after it.
            let mut measured = w16.clone();
            measured.push(b'|' as u16);
            let Ok(layout) = self.g.dw.CreateTextLayout(&measured, &fmt, w, 10000.0) else { return (0.0, 0.0, size) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = layout.GetMetrics(&mut m);
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            let _ = layout.HitTestTextPosition(w16.len() as u32, false, &mut cx, &mut cy, &mut hit);
            let off = (cy + hit.height - h).max(0.0);
            self.rt.PushAxisAlignedClip(&rc(x, y, w, h), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if let Ok(shown) = self.g.dw.CreateTextLayout(&w16, &fmt, w, 10000.0) {
                self.rt.DrawTextLayout(pt(x, y - off), &shown, self.set(c), D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            self.rt.PopAxisAlignedClip();
            (cx, cy - off, hit.height)
        }
    }

    /// Draws the colorful icon of an older look into the square. False when there is none, as on
    /// Windows 11.
    pub fn art(&self, name: &str, (x, y, side, _): Rect) -> bool {
        let s = self.g.scale;
        let mut px = (side * s).round() as u32;
        if self.g.pal.style == Style::Classic {
            // Pixel art only stays sharp at its own sizes.
            px = (px + 4) / 16 * 16;
        }
        let Some(icon) = nonet_core::art::render(self.g.pal.style, name, px) else { return false };
        let drawn = px as f32 / s;
        // Centered and on whole pixels.
        let snap = |v: f32| ((v + (side - drawn) / 2.0) * s).round() / s;
        self.image(&icon, (snap(x), snap(y), drawn, drawn));
        true
    }

    /// Draws icon paths (24 unit grid) into a square of `size` at (x, y). Older looks get their
    /// colorful icon instead, and `c` only matters for symbols that have none.
    pub fn icon(&self, paths: &[&str], x: f32, y: f32, size: f32, c: Rgba, stroke: f32) {
        // The art fills more of its square than a line icon does.
        let pad = size * 0.05;
        if crate::icons::art_name(paths).is_some_and(|n| self.art(n, (x + pad, y + pad, size - pad * 2.0, size - pad * 2.0))) {
            return;
        }
        let s = size / 24.0;
        unsafe {
            let mut old = Matrix3x2::identity();
            self.rt.GetTransform(&mut old);
            let m = Matrix3x2 { m11: s, m12: 0.0, m21: 0.0, m22: s, m31: x, m32: y };
            self.rt.SetTransform(&m);
            let style = self.stroke_style();
            for d in paths {
                if let Ok(g) = self.g.path(d, false) {
                    self.rt.DrawGeometry(&g, self.set(c), stroke, style.as_ref());
                }
            }
            self.rt.SetTransform(&old);
        }
    }

    /// The Nonet mark: a ring of segments, a dot, and one segment pulled out in the accent.
    pub fn logo(&self, x: f32, y: f32, size: f32, ink: Rgba, accent: Rgba) {
        const RING: [&str; 7] = [
            "M76.6 34A70 70 0 0 1 123.4 34L112.7 64.2A38 38 0 0 0 87.3 64.2Z",
            "M166 76.6A70 70 0 0 1 166 123.4L135.8 112.7A38 38 0 0 0 135.8 87.3Z",
            "M163.2 130.1A70 70 0 0 1 130.1 163.2L116.4 134.3A38 38 0 0 0 134.3 116.4Z",
            "M123.4 166A70 70 0 0 1 76.6 166L87.3 135.8A38 38 0 0 0 112.7 135.8Z",
            "M69.9 163.2A70 70 0 0 1 36.8 130.1L65.7 116.4A38 38 0 0 0 83.6 134.3Z",
            "M34 123.4A70 70 0 0 1 34 76.6L64.2 87.3A38 38 0 0 0 64.2 112.7Z",
            "M36.8 69.9A70 70 0 0 1 69.9 36.8L83.6 65.7A38 38 0 0 0 65.7 83.6Z",
        ];
        const DOT: &str = "M78 100a22 22 0 1 0 44 0a22 22 0 1 0-44 0Z";
        const PULLED: &str = "M130.1 36.8A70 70 0 0 1 163.2 69.9L134.3 83.6A38 38 0 0 0 116.4 65.7Z";
        let s = size / 200.0;
        unsafe {
            let mut old = Matrix3x2::identity();
            self.rt.GetTransform(&mut old);
            self.rt.SetTransform(&Matrix3x2 { m11: s, m12: 0.0, m21: 0.0, m22: s, m31: x, m32: y });
            for d in RING.iter().chain(std::iter::once(&DOT)) {
                self.path(d, Some(ink), None);
            }
            self.rt.SetTransform(&Matrix3x2 { m11: s, m12: 0.0, m21: 0.0, m22: s, m31: x + 7.8 * s, m32: y - 7.8 * s });
            self.path(PULLED, Some(accent), None);
            self.rt.SetTransform(&old);
        }
    }

    fn stroke_style(&self) -> Option<ID2D1StrokeStyle> {
        let props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 4.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        unsafe { self.g.d2d.CreateStrokeStyle(&props, None).ok() }
    }

    /// A path in absolute coordinates, filled and/or stroked.
    pub fn path(&self, d: &str, fill: Option<Rgba>, stroke: Option<(Rgba, f32)>) {
        unsafe {
            let Ok(g) = self.g.path(d, fill.is_some()) else { return };
            if let Some(f) = fill {
                self.rt.FillGeometry(&g, self.set(f), None);
            }
            if let Some((c, wd)) = stroke {
                let style = self.stroke_style();
                self.rt.DrawGeometry(&g, self.set(c), wd, style.as_ref());
            }
        }
    }

    /// Union of a filled path and its widened outline, so a translucent fill is not doubled.
    pub fn fill_path_rounded(&self, d: &str, grow: f32, c: Rgba) {
        unsafe {
            let Ok(g) = self.g.path(d, true) else { return };
            let Ok(wide) = self.g.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = wide.Open() else { return };
            let style = self.stroke_style();
            if g.Widen(grow * 2.0, style.as_ref(), None, 0.25, &sink).is_err() {
                return;
            }
            let _ = sink.Close();
            let geos: [Option<ID2D1Geometry>; 2] = [g.cast().ok(), wide.cast().ok()];
            let Ok(group) = self.g.d2d.CreateGeometryGroup(D2D1_FILL_MODE_WINDING, &geos) else { return };
            self.rt.FillGeometry(&group, self.set(c), None);
        }
    }

    /// Keycap as in the design: white face, 1px border, 2px darker bottom edge. Older looks draw
    /// their own kind of button.
    pub fn keycap(&self, label: &str, rect: Rect, size: f32, edge: Rgba, dim: f32) {
        let p = &self.g.pal;
        let (x, y, w, h) = rect;
        let a = dim;
        match p.style {
            Style::Eleven | Style::Ten => {
                self.fill_rrect(rect, 4.0, with_alpha(p.solid, p.solid.1 * a));
                self.stroke_rrect(rect, 4.0, with_alpha(p.border, p.border.1 * a), 1.0);
                if p.style == Style::Eleven {
                    self.line(x + 3.0, y + h - 1.0, x + w - 3.0, y + h - 1.0, with_alpha(edge, a), 2.0);
                }
            }
            Style::Seven => {
                self.fill_gradient(rect, 3.0, Rgba(0xFDFDFD, a), Rgba(0xD3DCE8, a));
                self.stroke_rrect(rect, 3.0, with_alpha(edge, a), 1.0);
            }
            Style::Xp => {
                self.fill_gradient(rect, 3.0, Rgba(0xFFFFFF, a), Rgba(0xE3E0D0, a));
                self.stroke_rrect(rect, 3.0, with_alpha(edge, a), 1.0);
            }
            Style::Classic => {
                self.fill_rect(rect, Rgba::solid(0xC0C0C0));
                self.bevel(rect, true);
            }
        }
        self.text(label, (x, y - 1.0, w, h), size, 600, with_alpha(p.text, a), Align::Center);
    }

    /// The hard 3D edge of Windows 95: raised like a button, or sunken like a text box.
    pub fn bevel(&self, (x, y, w, h): Rect, raised: bool) {
        let (white, light, shade, black) = (Rgba::solid(0xFFFFFF), Rgba::solid(0xDFDFDF), Rgba::solid(0x808080), Rgba::solid(0x000000));
        let rings = if raised { [(white, black), (light, shade)] } else { [(shade, white), (black, light)] };
        for (i, (top_left, bottom_right)) in rings.into_iter().enumerate() {
            let i = i as f32;
            let (x, y, w, h) = (x + i, y + i, w - 2.0 * i, h - 2.0 * i);
            self.fill_rect((x, y, w, 1.0), top_left);
            self.fill_rect((x, y, 1.0, h), top_left);
            self.fill_rect((x, y + h - 1.0, w, 1.0), bottom_right);
            self.fill_rect((x + w - 1.0, y, 1.0, h), bottom_right);
        }
    }

    /// The outline of a panel, drawn over its contents.
    pub fn panel_edge(&self, rect: Rect, r: f32) {
        let p = &self.g.pal;
        let (x, y, w, h) = rect;
        match p.style {
            Style::Eleven => self.stroke_rrect(rect, r, p.border, 1.0),
            Style::Ten => self.stroke_rrect(rect, r, with_alpha(p.accent, 0.75), 1.0),
            Style::Seven => {
                self.stroke_rrect(rect, r, Rgba(0x35506E, 0.75), 1.0);
                self.stroke_rrect((x + 1.0, y + 1.0, w - 2.0, h - 2.0), r - 1.0, Rgba(0xFFFFFF, 0.85), 1.0);
            }
            Style::Xp => self.stroke_rrect(rect, r, Rgba::solid(0x0055E5), 3.0),
            Style::Classic => self.bevel(rect, true),
        }
    }

    /// A text box.
    pub fn field(&self, rect: Rect) {
        let p = &self.g.pal;
        let (x, y, w, h) = rect;
        self.fill_rrect(rect, 4.0, p.solid);
        match p.style {
            Style::Eleven => {
                self.stroke_rrect(rect, 4.0, p.border, 1.0);
                self.fill_rrect((x + 4.0, y + h - 2.0, w - 8.0, 2.0), 1.0, p.accent);
            }
            Style::Ten => self.stroke_rrect(rect, 4.0, p.accent, 1.5),
            Style::Seven => self.stroke_rrect(rect, 3.0, Rgba::solid(0x5A8BC8), 1.0),
            Style::Xp => self.stroke_rrect(rect, 0.0, Rgba::solid(0x7F9DB9), 1.0),
            Style::Classic => self.bevel(rect, false),
        }
    }

    /// The strip with the hint at the bottom of a panel. Windows 95 sinks it like a status bar.
    pub fn footer(&self, (x, y, w, h): Rect) {
        let p = &self.g.pal;
        self.fill_rect((x, y, w, h), p.footer);
        if p.style == Style::Classic {
            self.bevel((x + 6.0, y + 6.0, w - 12.0, h - 12.0), false);
        } else {
            self.fill_rect((x, y, w, 1.0), p.border);
        }
    }

    /// The highlight behind the chosen row. `mark` is where Windows 11 puts its accent bar.
    pub fn select_row(&self, rect: Rect, mark: Rect) {
        let p = &self.g.pal;
        match p.style {
            Style::Eleven => {
                self.fill_rrect(rect, 4.0, p.hover);
                self.fill_rrect(mark, 1.5, p.accent);
            }
            Style::Seven => {
                self.fill_gradient(rect, 3.0, Rgba::solid(0xE6F2FD), p.select);
                self.stroke_rrect(rect, 3.0, Rgba::solid(0x7DA2CE), 1.0);
            }
            _ => self.fill_rrect(rect, 4.0, p.select),
        }
    }

    /// Main and quiet text colors on a row, which turn white on a solid highlight.
    pub fn row_ink(&self, chosen: bool) -> (Rgba, Rgba) {
        let p = &self.g.pal;
        if chosen && p.style.solid_select() {
            (p.on_select, p.on_select)
        } else {
            (p.text, p.secondary)
        }
    }

    /// The XP and 95 title bar across the top of a panel, with its close button.
    pub fn title_bar(&self, panel: Rect, title: &str, meta: &str) {
        let p = &self.g.pal;
        let height = p.style.title_bar();
        if height == 0.0 {
            return;
        }
        let (x, y, w, _) = panel;
        let bar = (x + 3.0, y + 3.0, w - 6.0, height);
        self.fill_gradient(bar, 0.0, p.title, p.title_end);
        let white = Rgba::solid(0xFFFFFF);
        let close = close_box(p.style, panel);
        self.text(title, (bar.0 + 8.0, bar.1, w - 210.0, height), 13.0, 700, white, Align::Left);
        self.text(meta, (close.0 - 168.0, bar.1, 160.0, height), 12.0, 400, white, Align::Right);
        let (cx, cy, cw, ch) = close;
        let ink = if p.style == Style::Xp {
            self.fill_gradient(close, 3.0, Rgba::solid(0xE8795C), Rgba::solid(0xC03A1C));
            self.stroke_rrect(close, 3.0, white, 1.0);
            white
        } else {
            self.fill_rect(close, Rgba::solid(0xC0C0C0));
            self.bevel(close, true);
            Rgba::solid(0x000000)
        };
        let (mx, my) = (cx + cw / 2.0, cy + ch / 2.0);
        self.line(mx - 4.0, my - 4.0, mx + 4.0, my + 4.0, ink, 2.0);
        self.line(mx + 4.0, my - 4.0, mx - 4.0, my + 4.0, ink, 2.0);
    }

    /// Fills a panel or the wheel. With glass on it shows the blurred screen behind it under a
    /// translucent tint and a light rim, otherwise a plain translucent fill.
    pub fn panel_fill(&self, rect: Rect, r: f32, alpha: f32) {
        let p = &self.g.pal;
        // XP and 95 had nothing see-through.
        let alpha = if p.style.solid_select() { 1.0 } else { alpha };
        // The copy of the screen was made around the wheel or the list, not around everything.
        let backdrop = if self.g.glass { crate::glass::current().filter(|b| self.covered(b, rect)) } else { None };
        let Some(b) = backdrop else {
            self.fill_rrect(rect, r, Rgba(p.surface.0, alpha));
            self.aero_shade(rect, r, alpha);
            return;
        };
        self.glass_backdrop(&b, rect, r);
        let tint = if p.dark { 0.58 } else { 0.55 };
        self.fill_rrect(rect, r, Rgba(p.surface.0, tint));
        self.aero_shade(rect, r, 0.45);
        // Light rim: brighter than the usual border so the edge catches the eye.
        let (x, y, w, h) = rect;
        let rim = if p.dark { 0.22 } else { 0.85 };
        self.stroke_rrect((x + 0.5, y + 0.5, w - 1.0, h - 1.0), (r - 0.5).max(0.0), Rgba(0xFFFFFF, rim), 1.0);
        // A faint sheen across the top, like light on the glass edge.
        let sheen = self.push_clip_rrect(rect, r);
        let light = if p.dark { 0.07 } else { 0.28 };
        self.fill_gradient((x, y, w, (h * 0.4).min(160.0)), 0.0, Rgba(0xFFFFFF, light), Rgba(0xFFFFFF, 0.0));
        if sheen.is_some() {
            self.pop_clip();
        }
    }

    /// Windows 7 glass: white at the top, cool blue towards the bottom.
    fn aero_shade(&self, rect: Rect, r: f32, alpha: f32) {
        if self.g.pal.style == Style::Seven {
            self.fill_gradient(rect, r, Rgba(0xFFFFFF, alpha), Rgba(0xC3D8F1, alpha));
        }
    }

    /// A rounded rectangle that changes color from `top` to `bottom`.
    pub fn fill_gradient(&self, rect: Rect, r: f32, top: Rgba, bottom: Rgba) {
        let (x, y, w, h) = rect;
        let r = self.corner(rect, r);
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(top) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(bottom) },
            ];
            let Ok(coll) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { x, y },
                endPoint: Vector2 { x, y: y + h },
            };
            let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) else { return };
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rc(x, y, w, h), radiusX: r, radiusY: r }, &brush);
        }
    }

    fn covered(&self, b: &crate::glass::Backdrop, (x, y, w, h): Rect) -> bool {
        let (s, k) = (self.g.scale, crate::glass::K as f32);
        let (ox, oy) = self.g.origin.get();
        let (left, top) = (ox as f32 + x * s - b.x as f32, oy as f32 + y * s - b.y as f32);
        // The copy is a whole number of its own pixels, so it can end a little short.
        left >= -k && top >= -k && left + w * s <= b.w as f32 * k + k && top + h * s <= b.h as f32 * k + k
    }

    fn glass_backdrop(&self, b: &crate::glass::Backdrop, (x, y, w, h): Rect, r: f32) {
        let s = self.g.scale;
        let k = crate::glass::K;
        let (ox, oy) = self.g.origin.get();
        // The rectangle in screen pixels, then in backdrop pixels, grown to whole pixels.
        let (sx0, sy0) = (ox as f32 + x * s - b.x as f32, oy as f32 + y * s - b.y as f32);
        let (sx1, sy1) = (sx0 + w * s, sy0 + h * s);
        let x0 = ((sx0 / k as f32).floor() as i32).clamp(0, b.w - 1);
        let y0 = ((sy0 / k as f32).floor() as i32).clamp(0, b.h - 1);
        let x1 = ((sx1 / k as f32).ceil() as i32).clamp(x0 + 1, b.w);
        let y1 = ((sy1 / k as f32).ceil() as i32).clamp(y0 + 1, b.h);
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let off = ((y0 * b.w + x0) * 4) as usize;
            let Ok(bmp) = self.rt.CreateBitmap(
                D2D_SIZE_U { width: (x1 - x0) as u32, height: (y1 - y0) as u32 },
                Some(b.bgra[off..].as_ptr() as *const _),
                (b.w * 4) as u32,
                &props,
            ) else {
                return;
            };
            // Back to logical units of this surface.
            let dest = D2D_RECT_F {
                left: ((b.x + x0 * k - ox) as f32) / s,
                top: ((b.y + y0 * k - oy) as f32) / s,
                right: ((b.x + x1 * k - ox) as f32) / s,
                bottom: ((b.y + y1 * k - oy) as f32) / s,
            };
            let clip = self.push_clip_rrect((x, y, w, h), r);
            self.rt.DrawBitmap(&bmp, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            if clip.is_some() {
                self.pop_clip();
            }
        }
    }

    /// Draws a shell icon into the given square.
    pub fn image(&self, icon: &nonet_core::icon::Icon, (x, y, w, h): Rect) {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let Ok(bmp) = self.rt.CreateBitmap(D2D_SIZE_U { width: icon.w, height: icon.h }, Some(icon.bgra.as_ptr() as *const _), icon.w * 4, &props) else {
                return;
            };
            let dest = D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h };
            self.rt.DrawBitmap(&bmp, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }

    /// The real icon of a target when the shell has one, otherwise the letter tile.
    pub fn app_icon(&self, kind: nonet_core::Kind, target: &str, name: &str, x: f32, y: f32, size: f32) {
        match crate::appicon::get(kind, target) {
            Some(i) => self.image(&i, (x, y, size, size)),
            None => self.tile(name, x, y, size),
        }
    }

    /// Letter tile used in place of an app icon.
    pub fn tile(&self, name: &str, x: f32, y: f32, size: f32) {
        let color = Rgba::solid(theme::tile_color(name));
        self.fill_rrect((x, y, size, size), 6.0, color);
        self.text(&theme::tile_letter(name), (x, y, size, size), size * 0.5, 600, Rgba::solid(0xFFFFFF), Align::Center);
    }
}

/// Where the close button of an XP or 95 title bar sits, in the same units as the panel.
pub fn close_box(style: Style, (x, y, w, _): Rect) -> Rect {
    let (cw, ch) = if style == Style::Xp { (21.0, 21.0) } else { (18.0, 16.0) };
    (x + w - 3.0 - 5.0 - cw, y + 3.0 + (style.title_bar() - ch) / 2.0, cw, ch)
}

pub enum Shadow {
    RRect(Rect, f32),
    Circle(f32, f32, f32),
}

/// A DIB-backed render target for a per-pixel-alpha layered window.
pub struct Surface {
    pub w: i32,
    pub h: i32,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
}

impl Surface {
    pub fn new(g: &Gfx, lw: f32, lh: f32) -> Result<Surface> {
        let w = (lw * g.scale).ceil() as i32;
        let h = (lh * g.scale).ceil() as i32;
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
            let bmp = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            ReleaseDC(None, screen);
            let old = SelectObject(mem, bmp.into());
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0 * g.scale,
                dpiY: 96.0 * g.scale,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let rt = g.d2d.CreateDCRenderTarget(&props)?;
            rt.BindDC(mem, &RECT { left: 0, top: 0, right: w, bottom: h })?;
            Ok(Surface { w, h, mem, bmp, old, rt })
        }
    }

    pub fn draw<R>(&self, g: &Gfx, f: impl FnOnce(&Canvas) -> R) -> Result<R> {
        unsafe {
            let rt: ID2D1RenderTarget = self.rt.cast()?;
            let canvas = Canvas::new(g, rt.clone())?;
            rt.BeginDraw();
            canvas.clear();
            let r = f(&canvas);
            rt.EndDraw(None, None)?;
            Ok(r)
        }
    }

    /// Shows the pixels in `hwnd` at screen position (x, y).
    pub fn present(&self, hwnd: HWND, x: i32, y: i32) {
        self.present_faded(hwnd, x, y, 1.0);
    }

    pub fn present_faded(&self, hwnd: HWND, x: i32, y: i32, alpha: f32) {
        unsafe {
            let screen = GetDC(None);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                Some(&POINT { x, y }),
                Some(&SIZE { cx: self.w, cy: self.h }),
                Some(self.mem),
                Some(&POINT { x: 0, y: 0 }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
        }
    }
}

/// Renders into a PNG file. Used by `nonet.exe --preview` so designs can be checked by eye.
pub fn render_png(g: &Gfx, lw: f32, lh: f32, path: &str, f: impl FnOnce(&Canvas)) -> Result<()> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let (pw, ph) = ((lw * g.scale).ceil() as u32, (lh * g.scale).ceil() as u32);
        let bitmap = wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * g.scale,
            dpiY: 96.0 * g.scale,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = g.d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
        let canvas = Canvas::new(g, rt.cast()?)?;
        rt.BeginDraw();
        canvas.clear();
        f(&canvas);
        rt.EndDraw(None, None)?;

        let wpath: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(PCWSTR(wpath.as_ptr()), 0x4000_0000)?; // GENERIC_WRITE
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(pw, ph)?;
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WriteSource(&bitmap, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        Ok(())
    }
}

/// Loads the graphics DLLs and the font cache once in the background, so the first
/// wheel open is as fast as later ones. Everything is released again.
pub fn prewarm() {
    let Ok(g) = Gfx::new(false, 1.0) else { return };
    let Ok(s) = Surface::new(&g, 64.0, 64.0) else { return };
    let _ = s.draw(&g, |c| c.text("Nonet", (0.0, 0.0, 64.0, 20.0), 13.0, 600, g.pal.text, Align::Center));
}
