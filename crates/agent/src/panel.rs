//! Flyout panels beside the wheel: Search, Clipboard and the other lists. One window at a time,
//! created when a slice is chosen and destroyed with the wheel. Keyboard and mouse arrive through
//! the hooks as messages, so the panel never takes focus from the app you are working in.

use crate::gfx::*;
use crate::wheel;
use nonet_core::theme::Rgba;
use nonet_core::Config;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const W: f32 = 420.0;
const MARGIN: f32 = 48.0;
const ROW_H: f32 = 48.0;
pub const MAX_ROWS: usize = 7;
const HEADER_H: f32 = 52.0;
const FOOTER_H: f32 = 34.0;
const EMPTY_H: f32 = 96.0;
const GAP: f32 = 12.0;

// Read by the hooks without touching any RefCell.
pub static OPEN: AtomicBool = AtomicBool::new(false);
pub static TEXT: AtomicBool = AtomicBool::new(false);
static L: AtomicI32 = AtomicI32::new(0);
static T: AtomicI32 = AtomicI32::new(0);
static R: AtomicI32 = AtomicI32::new(0);
static B: AtomicI32 = AtomicI32::new(0);

/// True when a screen point lies on the open panel card.
pub fn contains(x: i32, y: i32) -> bool {
    OPEN.load(Relaxed) && x >= L.load(Relaxed) && x < R.load(Relaxed) && y >= T.load(Relaxed) && y < B.load(Relaxed)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Search,
    Switch,
    Clipboard,
    Apps,
    Media,
    Shelf,
    Note,
}

impl Kind {
    pub fn from_slice(i: usize) -> Option<Kind> {
        Some(match i {
            0 => Kind::Search,
            1 => Kind::Switch,
            2 => Kind::Clipboard,
            4 => Kind::Apps,
            5 => Kind::Media,
            6 => Kind::Shelf,
            7 => Kind::Note,
            _ => return None,
        })
    }

    /// Kinds that take typed text from the keyboard.
    fn is_text(self) -> bool {
        matches!(self, Kind::Search | Kind::Switch | Kind::Note)
    }
}

pub enum IconSpec {
    Tile(String),
    Glyph(&'static [&'static str]),
}

pub struct Row {
    pub icon: IconSpec,
    pub title: String,
    pub sub: String,
    pub right: String,
}

#[derive(Default)]
pub struct Content {
    pub title: String,
    pub meta: String,
    /// Placeholder of the search box. None means a plain title header.
    pub input: Option<&'static str>,
    pub rows: Vec<Row>,
    pub empty: (String, String),
    pub footer: String,
    pub footer_error: bool,
}

struct Live {
    hwnd: HWND,
    gfx: Gfx,
    cfg: Config,
    kind: Kind,
    query: String,
    content: Content,
    sel: usize,
    top: usize,
    /// Wheel center and radius in screen pixels.
    anchor: (i32, i32, i32),
    /// Card position and size in screen pixels.
    pos: (i32, i32),
    size: (i32, i32),
}

thread_local! {
    static PANEL: RefCell<Option<Live>> = const { RefCell::new(None) };
}

const CLASS: PCWSTR = w!("NonetPanel");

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

fn build(kind: Kind, query: &str, cfg: &Config) -> Content {
    match kind {
        Kind::Search => crate::search::content(query, cfg),
        Kind::Clipboard => crate::clipboard::content(cfg),
        _ => Content {
            title: format!("{kind:?}"),
            empty: ("Not available yet".into(), "This panel arrives in a later step.".into()),
            footer: "Esc closes the wheel.".into(),
            ..Default::default()
        },
    }
}

fn card_size(c: &Content) -> (f32, f32) {
    let rows = c.rows.len().min(MAX_ROWS);
    let body = if c.rows.is_empty() { EMPTY_H } else { rows as f32 * ROW_H };
    (W, HEADER_H + body + 8.0 + FOOTER_H)
}

/// Opens the panel for a slice, or closes it when that slice is already showing.
pub fn open(kind: Kind, cfg: &Config) {
    if PANEL.with(|p| p.borrow().as_ref().map(|l| l.kind == kind)).unwrap_or(false) {
        close();
        wheel::set_selected(None);
        return;
    }
    close();
    let Some(anchor) = wheel::disc_rect() else { return };
    ensure_class();
    let scale = wheel::scale();
    let Ok(gfx) = Gfx::new(cfg.appearance.theme == "dark" || (cfg.appearance.theme != "light" && system_is_dark()), scale) else {
        return;
    };
    let hwnd = unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        match CreateWindowExW(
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
        ) {
            Ok(h) => h,
            Err(_) => return,
        }
    };
    crate::search::reset();
    let content = build(kind, "", cfg);
    let mut live = Live {
        hwnd,
        gfx,
        cfg: cfg.clone(),
        kind,
        query: String::new(),
        content,
        sel: 0,
        top: 0,
        anchor,
        pos: (0, 0),
        size: (1, 1),
    };
    crate::trace!("panel open {:?}", kind);
    TEXT.store(kind.is_text(), Relaxed);
    wheel::TEXT_FOCUS.store(kind.is_text(), Relaxed);
    render(&mut live);
    OPEN.store(true, Relaxed);
    PANEL.with(|p| *p.borrow_mut() = Some(live));
}

pub fn close() {
    OPEN.store(false, Relaxed);
    TEXT.store(false, Relaxed);
    wheel::TEXT_FOCUS.store(false, Relaxed);
    if let Some(live) = PANEL.with(|p| p.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(live.hwnd);
        }
    }
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

fn render(live: &mut Live) {
    let (cw, ch) = card_size(&live.content);
    let s = live.gfx.scale;
    let Ok(surface) = Surface::new(&live.gfx, cw + MARGIN * 2.0, ch + MARGIN * 2.0) else { return };
    let (sel, top) = (live.sel, live.top);
    let _ = surface.draw(&live.gfx, |c| paint(c, &live.content, &live.query, cw, ch, sel, top));

    let (cx, cy, r) = live.anchor;
    let (work, _) = crate::popup::cursor_monitor();
    let (card_w, card_h) = ((cw * s) as i32, (ch * s) as i32);
    let gap = (GAP * s) as i32;
    let mut x = cx + r + gap;
    if x + card_w > work.right {
        x = cx - r - gap - card_w;
    }
    x = x.max(work.left);
    let y = (cy - r).min(work.bottom - card_h).max(work.top);
    live.pos = (x, y);
    live.size = (card_w, card_h);
    let m = (MARGIN * s) as i32;
    surface.present(live.hwnd, x - m, y - m);
    unsafe {
        let _ = ShowWindow(live.hwnd, SW_SHOWNOACTIVATE);
    }
    crate::trace!("panel rect {} {} {} {}", x, y, card_w, card_h);
    L.store(x, Relaxed);
    T.store(y, Relaxed);
    R.store(x + card_w, Relaxed);
    B.store(y + card_h, Relaxed);
}

fn visible(content: &Content, top: usize) -> usize {
    content.rows.len().saturating_sub(top).min(MAX_ROWS)
}

fn paint(c: &Canvas, ct: &Content, query: &str, w: f32, h: f32, sel: usize, top: usize) {
    let p = &c.g.pal;
    let (x0, y0) = (MARGIN, MARGIN);
    let rect = (x0, y0, w, h);
    c.shadow(Shadow::RRect(rect, 8.0), 12.0, 32.0, 0.20);
    c.fill_rrect(rect, 8.0, Rgba(p.surface.0, if p.dark { 0.96 } else { 0.97 }));
    let clip = c.push_clip_rrect(rect, 8.0);

    // Header: a search box, or the panel title.
    match ct.input {
        Some(placeholder) => {
            let bx = (x0 + 8.0, y0 + 8.0, w - 16.0, 36.0);
            c.fill_rrect(bx, 4.0, p.solid);
            c.stroke_rrect(bx, 4.0, p.border, 1.0);
            c.fill_rrect((bx.0 + 4.0, bx.1 + bx.3 - 2.0, bx.2 - 8.0, 2.0), 1.0, p.accent);
            c.icon(crate::icons::SEARCH, bx.0 + 10.0, bx.1 + 8.0, 20.0, p.secondary, 1.5);
            let avail = bx.2 - 48.0;
            let mut shown: &str = query;
            while c.g.text_width(shown, 14.0, 400) > avail - 4.0 && !shown.is_empty() {
                let mut it = shown.chars();
                it.next();
                shown = it.as_str();
            }
            if query.is_empty() {
                c.text(placeholder, (bx.0 + 38.0, bx.1, avail, bx.3), 14.0, 400, p.secondary, Align::Left);
                c.fill_rect((bx.0 + 38.0, bx.1 + 9.0, 1.0, 18.0), p.text);
            } else {
                c.text(shown, (bx.0 + 38.0, bx.1, avail, bx.3), 14.0, 400, p.text, Align::Left);
                let tw = c.g.text_width(shown, 14.0, 400);
                c.fill_rect((bx.0 + 38.0 + tw + 1.0, bx.1 + 9.0, 1.0, 18.0), p.text);
            }
        }
        None => {
            c.text(&ct.title, (x0 + 20.0, y0 + 10.0, w - 40.0, 32.0), 15.0, 600, p.text, Align::Left);
            c.text(&ct.meta, (x0 + w - 20.0 - 160.0, y0 + 10.0, 160.0, 32.0), 12.0, 400, p.secondary, Align::Right);
        }
    }

    // Rows or the empty state.
    let ry = y0 + HEADER_H;
    if ct.rows.is_empty() {
        c.text(&ct.empty.0, (x0 + 20.0, ry + 20.0, w - 40.0, 24.0), 14.0, 600, p.text, Align::Center);
        c.text(&ct.empty.1, (x0 + 28.0, ry + 44.0, w - 56.0, 36.0), 12.0, 400, p.secondary, Align::Center);
    } else {
        for (i, row) in ct.rows.iter().skip(top).take(MAX_ROWS).enumerate() {
            let y = ry + i as f32 * ROW_H;
            let lit = top + i == sel;
            if lit {
                c.fill_rrect((x0 + 8.0, y + 2.0, w - 16.0, ROW_H - 4.0), 4.0, p.hover);
                c.fill_rrect((x0 + 8.0, y + 14.0, 3.0, 20.0), 1.5, p.accent);
            }
            let ix = x0 + 20.0;
            let iy = y + (ROW_H - 32.0) / 2.0;
            match &row.icon {
                IconSpec::Tile(name) => c.tile(name, ix, iy, 32.0),
                IconSpec::Glyph(g) => {
                    c.fill_rrect((ix, iy, 32.0, 32.0), 6.0, p.hover);
                    c.icon(g, ix + 6.0, iy + 6.0, 20.0, p.text, 1.5);
                }
            }
            let tx = ix + 32.0 + 12.0;
            let right_w = if row.right.is_empty() { 0.0 } else { 76.0 };
            let tw = w - (tx - x0) - 16.0 - right_w;
            c.text(&row.title, (tx, y + 5.0, tw, 20.0), 14.0, 400, p.text, Align::Left);
            c.text(&row.sub, (tx, y + 24.0, tw, 18.0), 12.0, 400, p.secondary, Align::Left);
            if right_w > 0.0 {
                c.text(&row.right, (x0 + w - 16.0 - right_w, y, right_w, ROW_H), 12.0, 400, p.secondary, Align::Right);
            }
        }
        if ct.rows.len() > MAX_ROWS {
            let track = MAX_ROWS as f32 * ROW_H - 12.0;
            let len = (track * MAX_ROWS as f32 / ct.rows.len() as f32).max(18.0);
            let off = (track - len) * top as f32 / (ct.rows.len() - MAX_ROWS) as f32;
            c.fill_rrect((x0 + w - 6.0, ry + 6.0 + off, 3.0, len), 1.5, Rgba(p.secondary.0, 0.45));
        }
    }

    // Footer.
    let fy = y0 + h - FOOTER_H;
    c.fill_rect((x0, fy, w, FOOTER_H), p.footer);
    c.fill_rect((x0, fy, w, 1.0), p.border);
    c.text(&ct.footer, (x0 + 20.0, fy, w - 40.0, FOOTER_H), 12.0, 400, if ct.footer_error { p.error } else { p.secondary }, Align::Left);

    if clip.is_some() {
        c.pop_clip();
    }
    c.stroke_rrect(rect, 8.0, p.border, 1.0);
}

fn with_live<R>(f: impl FnOnce(&mut Live) -> R) -> Option<R> {
    PANEL.with(|p| p.borrow_mut().as_mut().map(f))
}

fn row_at(live: &Live, x: i32, y: i32) -> Option<usize> {
    let s = live.gfx.scale;
    let lx = (x - live.pos.0) as f32 / s;
    let ly = (y - live.pos.1) as f32 / s;
    let n = visible(&live.content, live.top);
    if lx < 0.0 || lx >= W || ly < HEADER_H || ly >= HEADER_H + n as f32 * ROW_H {
        return None;
    }
    Some(live.top + ((ly - HEADER_H) / ROW_H) as usize)
}

fn keep_visible(live: &mut Live) {
    let n = live.content.rows.len();
    if n == 0 {
        live.sel = 0;
        live.top = 0;
        return;
    }
    live.sel = live.sel.min(n - 1);
    if live.sel < live.top {
        live.top = live.sel;
    } else if live.sel >= live.top + MAX_ROWS {
        live.top = live.sel + 1 - MAX_ROWS;
    }
    live.top = live.top.min(n.saturating_sub(MAX_ROWS));
}

pub fn on_hover(x: i32, y: i32) {
    with_live(|l| {
        if let Some(i) = row_at(l, x, y) {
            if i != l.sel {
                l.sel = i;
                render(l);
            }
        }
    });
}

pub fn on_click(x: i32, y: i32) {
    let hit = with_live(|l| row_at(l, x, y)).flatten();
    crate::trace!("panel click {} {} row {:?}", x, y, hit);
    if let Some(i) = hit {
        activate(i, false);
    }
}

pub fn on_scroll(delta: i32) {
    with_live(|l| {
        let n = l.content.rows.len();
        if n <= MAX_ROWS {
            return;
        }
        let step = if delta > 0 { -1isize } else { 1 };
        let top = (l.top as isize + step).clamp(0, (n - MAX_ROWS) as isize) as usize;
        if top != l.top {
            l.top = top;
            l.sel = l.sel.clamp(top, top + MAX_ROWS - 1);
            render(l);
        }
    });
}

fn refresh(l: &mut Live) {
    l.content = build(l.kind, &l.query, &l.cfg);
    keep_visible(l);
    render(l);
}

pub fn on_char(ch: char) {
    with_live(|l| {
        if !l.kind.is_text() || ch.is_control() || l.query.chars().count() >= 200 {
            return;
        }
        l.query.push(ch);
        l.sel = 0;
        l.top = 0;
        refresh(l);
    });
}

pub fn on_key(vk: u32, ctrl: bool) {
    const BACK: u32 = 0x08;
    const RETURN: u32 = 0x0D;
    const PRIOR: u32 = 0x21;
    const NEXT: u32 = 0x22;
    const END: u32 = 0x23;
    const HOME: u32 = 0x24;
    const UP: u32 = 0x26;
    const DOWN: u32 = 0x28;
    const V: u32 = 0x56;
    if vk == RETURN {
        let sel = with_live(|l| l.sel);
        if let Some(i) = sel {
            activate(i, ctrl);
        }
        return;
    }
    with_live(|l| {
        let n = l.content.rows.len();
        match vk {
            UP => l.sel = l.sel.saturating_sub(1),
            DOWN => l.sel = (l.sel + 1).min(n.saturating_sub(1)),
            PRIOR => l.sel = l.sel.saturating_sub(MAX_ROWS),
            NEXT => l.sel = (l.sel + MAX_ROWS).min(n.saturating_sub(1)),
            HOME => l.sel = 0,
            END => l.sel = n.saturating_sub(1),
            BACK if l.kind.is_text() => {
                l.query.pop();
                l.sel = 0;
                l.top = 0;
                refresh(l);
                return;
            }
            V if ctrl && l.kind.is_text() => {
                if let Some(t) = crate::clipboard::current_text() {
                    let line: String = t.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
                    l.query.push_str(line.trim());
                    l.query = l.query.chars().take(200).collect();
                    l.sel = 0;
                    l.top = 0;
                    refresh(l);
                }
                return;
            }
            _ => return,
        }
        keep_visible(l);
        render(l);
    });
}

/// Carries out the chosen row. The wheel closes first so the previous window is back in front.
fn activate(idx: usize, ctrl: bool) {
    let Some((kind, query)) = with_live(|l| (l.kind, l.query.clone())) else { return };
    let _ = query;
    match kind {
        Kind::Search => {
            crate::close_wheel();
            crate::search::activate(idx, ctrl);
        }
        Kind::Clipboard => {
            let prev = wheel::previous_window();
            crate::close_wheel();
            crate::clipboard::paste(idx, prev);
        }
        _ => {}
    }
}

/// `nonet --preview search|clipboard out.png [--dark] [--scale 1] [--hover 1]`
pub fn preview(path: &str, kind: &str, dark: bool, scale: f32, sel: usize) -> windows::core::Result<()> {
    let g = Gfx::new(dark, scale)?;
    let file = |n: &str, d: &str, dir: bool| Row {
        icon: IconSpec::Glyph(if dir { crate::icons::FOLDER } else { crate::icons::FILE }),
        title: n.into(),
        sub: d.into(),
        right: String::new(),
    };
    let (ct, query) = if kind == "search" {
        (
            Content {
                title: "Search".into(),
                input: Some("Search files and recents"),
                rows: vec![
                    file("Invoice March.pdf", "D:\\Documents\\Finance", false),
                    file("invoices", "D:\\Documents", true),
                    file("Invoice template.docx", "C:\\Users\\you\\Downloads", false),
                    file("inventory.xlsx", "D:\\Work", false),
                ],
                footer: "Enter opens. Ctrl+Enter shows in folder.".into(),
                ..Default::default()
            },
            "inv",
        )
    } else {
        let text = |t: &str, s: &str, r: &str| Row { icon: IconSpec::Glyph(crate::icons::TEXT), title: t.into(), sub: s.into(), right: r.into() };
        (
            Content {
                title: "Clipboard".into(),
                meta: "4 of 25".into(),
                rows: vec![
                    text("Meeting moved to 3 pm, see the agenda", "Text, 38 characters", "now"),
                    Row { icon: IconSpec::Glyph(crate::icons::IMAGE), title: "Image".into(), sub: "1920 x 1080 pixels".into(), right: "2 min ago".into() },
                    Row { icon: IconSpec::Glyph(crate::icons::FILE), title: "report.pdf and 2 more".into(), sub: "3 files copied".into(), right: "9 min ago".into() },
                    text("https://example.com/docs", "Text, 23 characters", "1 h ago"),
                ],
                footer: "Click or press Enter to paste into the window you were using.".into(),
                ..Default::default()
            },
            "",
        )
    };
    let (cw, ch) = card_size(&ct);
    let (lw, lh) = (cw + MARGIN * 2.0, ch + MARGIN * 2.0);
    render_png(&g, lw, lh, path, |c| {
        c.fill_rect((0.0, 0.0, lw, lh), Rgba::solid(if dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, &ct, query, cw, ch, sel, 0);
    })
}
