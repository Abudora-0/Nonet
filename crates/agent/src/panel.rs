//! Flyout panels beside the wheel: Search, Clipboard and the other lists. One window at a time,
//! created when a slice is chosen and destroyed with the wheel. Keyboard and mouse arrive through
//! the hooks as messages, so the panel never takes focus from the app you are working in.

use crate::gfx::*;
use crate::popup;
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
/// Clicks on the card go to the window itself (the Shelf needs real mouse input to start a drag).
pub static PASS: AtomicBool = AtomicBool::new(false);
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
    Downloads,
    Folders,
    Voice,
    Create,
}

impl Kind {
    pub fn from_feature(id: &str) -> Option<Kind> {
        Some(match id {
            "search" => Kind::Search,
            "switch" => Kind::Switch,
            "clipboard" => Kind::Clipboard,
            "apps" => Kind::Apps,
            "media" => Kind::Media,
            "shelf" => Kind::Shelf,
            "note" => Kind::Note,
            "downloads" => Kind::Downloads,
            "folders" => Kind::Folders,
            "voice" => Kind::Voice,
            "create" => Kind::Create,
            _ => return None,
        })
    }

    /// Panels whose rows can be dragged out of the card.
    fn draggable(self) -> bool {
        matches!(self, Kind::Shelf | Kind::Downloads)
    }

    /// Kinds that take typed text from the keyboard.
    fn is_text(self) -> bool {
        matches!(self, Kind::Search | Kind::Switch | Kind::Note | Kind::Create)
    }
}

pub enum IconSpec {
    /// A real shell icon, with the letter tile as the fallback.
    Shell { kind: nonet_core::Kind, target: String, name: String },
    Glyph(&'static [&'static str]),
}

impl IconSpec {
    /// The shell icon of a file or folder, with the matching glyph kept as the fallback tile.
    pub fn file(path: &str, dir: bool) -> IconSpec {
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let kind = if dir { nonet_core::Kind::Folder } else { nonet_core::Kind::File };
        IconSpec::Shell { kind, target: path.to_string(), name }
    }
}

pub struct Row {
    pub icon: IconSpec,
    pub title: String,
    pub sub: String,
    pub right: String,
    /// Shows a remove button at the right edge.
    pub removable: bool,
}

#[derive(Default)]
pub struct Content {
    pub title: String,
    pub meta: String,
    /// Placeholder of the search box. None means a plain title header.
    pub input: Option<String>,
    pub rows: Vec<Row>,
    pub empty: (String, String),
    pub footer: String,
    pub footer_error: bool,
    /// Text of a multi-line box, used by the quick note.
    pub area: Option<String>,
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
    /// Opened on its own (numpad /) and not beside the wheel.
    standalone: bool,
    /// Card position and size in screen pixels.
    pos: (i32, i32),
    size: (i32, i32),
    /// Row and screen point where the left button went down, for click versus drag.
    press: Option<(usize, (i32, i32))>,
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
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
    }
}

fn cursor() -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
    match msg {
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            return LRESULT(1);
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // The Shelf gets real mouse input so a press can turn into a drag out of the panel.
        WM_LBUTTONDOWN if PASS.load(Relaxed) => {
            let pt = cursor();
            with_live(|l| l.press = row_at(l, pt.0, pt.1).map(|r| (r, pt)));
            SetCapture(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE if PASS.load(Relaxed) && wp.0 & 1 != 0 => {
            let pt = cursor();
            let start = with_live(|l| l.press).flatten();
            if let Some((row, from)) = start {
                let (dx, dy) = ((pt.0 - from.0).abs(), (pt.1 - from.1).abs());
                if dx.max(dy) > 6 {
                    with_live(|l| l.press = None);
                    let _ = ReleaseCapture();
                    let kind = with_live(|l| l.kind);
                    let downloads = kind == Some(Kind::Downloads);
                    let path = if downloads { crate::downloads::item(row) } else { crate::shelf::item(row) };
                    if let Some(path) = path {
                        crate::shelf::drag_out_path(path, downloads);
                        if downloads {
                            crate::downloads::invalidate();
                        }
                        refresh_open();
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP if PASS.load(Relaxed) => {
            let _ = ReleaseCapture();
            let pt = cursor();
            if let Some((row, _)) = with_live(|l| l.press.take()).flatten() {
                let (kind, on_remove) = with_live(|l| {
                    let right = l.pos.0 + l.size.0;
                    (l.kind, pt.0 > right - (44.0 * l.gfx.scale) as i32)
                })
                .unwrap_or((Kind::Shelf, false));
                if kind == Kind::Shelf && on_remove {
                    crate::shelf::remove(row);
                } else {
                    crate::close_wheel();
                    if kind == Kind::Downloads {
                        crate::downloads::open(row);
                    } else {
                        crate::shelf::open(row);
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn build(kind: Kind, query: &str, cfg: &Config) -> Content {
    match kind {
        Kind::Search => crate::search::content(query, cfg),
        Kind::Clipboard => crate::clipboard::content(cfg),
        Kind::Switch => crate::switch::content(query),
        Kind::Apps => apps_content(cfg),
        Kind::Media => crate::media::content(),
        Kind::Shelf => crate::shelf::content(cfg),
        Kind::Note => crate::note::content(query),
        Kind::Downloads => crate::downloads::content(cfg),
        Kind::Folders => folders_content(cfg),
        Kind::Voice => crate::voice::content(),
        Kind::Create => crate::create::content(query),
    }
}

fn apps_content(cfg: &Config) -> Content {
    let rows = cfg
        .pinned
        .iter()
        .map(|a| Row { icon: IconSpec::Shell { kind: nonet_core::Kind::App, target: a.target.clone(), name: a.name.clone() }, title: a.name.clone(), sub: a.target.clone(), right: String::new(), removable: false })
        .collect();
    Content {
        title: "Apps".into(),
        meta: format!("{} pinned", cfg.pinned.len()),
        rows,
        empty: ("No pinned apps yet".into(), "Pin the apps you open most in Nonet settings, under Wheel.".into()),
        footer: "Click or press Enter to open.".into(),
        ..Default::default()
    }
}

fn folders_content(cfg: &Config) -> Content {
    let rows = cfg
        .folders
        .iter()
        .map(|a| Row {
            icon: IconSpec::Shell { kind: nonet_core::Kind::Folder, target: a.target.clone(), name: a.name.clone() },
            title: a.name.clone(),
            sub: String::new(),
            right: String::new(),
            removable: false,
        })
        .collect();
    Content {
        title: "Folders".into(),
        meta: format!("{} pinned", cfg.folders.len()),
        rows,
        empty: ("No pinned folders yet".into(), "Pin the folders you open most in Nonet settings, under Features.".into()),
        footer: "Click or press Enter to open.".into(),
        ..Default::default()
    }
}

const AREA_H: f32 = 168.0;

fn card_size(c: &Content) -> (f32, f32) {
    let rows = c.rows.len().min(MAX_ROWS);
    let body = if c.area.is_some() {
        AREA_H
    } else if c.rows.is_empty() {
        EMPTY_H
    } else {
        rows as f32 * ROW_H
    };
    (W, HEADER_H + body + 8.0 + FOOTER_H)
}

/// Opens the panel for a slice, or closes it when that slice is already showing.
pub fn open(kind: Kind, cfg: &Config) {
    open_at(kind, cfg, false);
}

/// Opens Search in the upper middle of the screen, without the wheel.
pub fn open_standalone(cfg: &Config) {
    open_at(Kind::Search, cfg, true);
}

fn open_at(kind: Kind, cfg: &Config, standalone: bool) {
    if PANEL.with(|p| p.borrow().as_ref().map(|l| l.kind == kind)).unwrap_or(false) {
        close();
        wheel::set_selected(None);
        return;
    }
    close();
    let anchor = if standalone {
        (0, 0, 0)
    } else {
        let Some(a) = wheel::disc_rect() else { return };
        a
    };
    ensure_class();
    let scale = wheel::scale();
    let Ok(gfx) = Gfx::for_config(cfg, scale) else {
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
    if kind == Kind::Switch {
        crate::switch::reset();
    }
    let query = if kind == Kind::Note { crate::note::draft() } else { String::new() };
    let content = build(kind, &query, cfg);
    let mut live = Live {
        hwnd,
        gfx,
        cfg: cfg.clone(),
        kind,
        query,
        content,
        sel: 0,
        top: 0,
        anchor,
        standalone,
        pos: (0, 0),
        size: (1, 1),
        press: None,
    };
    crate::trace!("panel open {:?}", kind);
    TEXT.store(kind.is_text(), Relaxed);
    wheel::TEXT_FOCUS.store(kind.is_text(), Relaxed);
    PASS.store(kind.draggable(), Relaxed);
    if kind == Kind::Shelf {
        crate::shelf::register_target(hwnd, crate::shelf::Area::Panel);
    }
    render(&mut live);
    OPEN.store(true, Relaxed);
    PANEL.with(|p| *p.borrow_mut() = Some(live));
}

pub fn close() {
    OPEN.store(false, Relaxed);
    TEXT.store(false, Relaxed);
    wheel::TEXT_FOCUS.store(false, Relaxed);
    PASS.store(false, Relaxed);
    if let Some(live) = PANEL.with(|p| p.borrow_mut().take()) {
        if live.kind == Kind::Search {
            crate::schedule_index_drop();
        }
        if live.kind == Kind::Shelf {
            crate::shelf::revoke_target(live.hwnd);
        }
        unsafe {
            let _ = DestroyWindow(live.hwnd);
        }
    }
}

/// Draws the open panel again, for example when an icon has arrived.
pub fn repaint() {
    with_live(|l| render(l));
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

fn render(live: &mut Live) {
    let (cw, ch) = card_size(&live.content);
    let s = live.gfx.scale;
    let Ok(surface) = Surface::new(&live.gfx, cw + MARGIN * 2.0, ch + MARGIN * 2.0) else { return };
    let (sel, top) = (live.sel, live.top);

    let (cx, cy, r) = live.anchor;
    let (work, _) = crate::popup::cursor_monitor();
    let (card_w, card_h) = ((cw * s) as i32, (ch * s) as i32);
    let gap = (GAP * s) as i32;
    let (x, y) = if live.standalone {
        let top = work.top + ((work.bottom - work.top) as f32 * 0.2) as i32;
        ((work.left + work.right - card_w) / 2, top.min(work.bottom - card_h).max(work.top))
    } else {
        let mut x = cx + r + gap;
        if x + card_w > work.right {
            x = cx - r - gap - card_w;
        }
        (x.max(work.left), (cy - r).min(work.bottom - card_h).max(work.top))
    };
    live.pos = (x, y);
    live.size = (card_w, card_h);
    let m = (MARGIN * s) as i32;
    live.gfx.origin.set((x - m, y - m));
    let _ = surface.draw(&live.gfx, |c| paint(c, &live.content, &live.query, cw, ch, sel, top));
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
    c.panel_fill(rect, 8.0, if p.dark { 0.96 } else { 0.97 });
    let clip = c.push_clip_rrect(rect, 8.0);

    // Header: a search box, or the panel title.
    match &ct.input {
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
    if let Some(text) = &ct.area {
        let bx = (x0 + 8.0, ry, w - 16.0, AREA_H - 4.0);
        c.fill_rrect(bx, 4.0, p.solid);
        c.stroke_rrect(bx, 4.0, p.border, 1.0);
        c.fill_rrect((bx.0 + 4.0, bx.1 + bx.3 - 2.0, bx.2 - 8.0, 2.0), 1.0, p.accent);
        let inner = (bx.0 + 12.0, bx.1 + 10.0, bx.2 - 24.0, bx.3 - 22.0);
        if text.is_empty() {
            c.text("Type your note", (inner.0, inner.1, inner.2, 22.0), 14.0, 400, p.secondary, Align::Left);
            c.fill_rect((inner.0, inner.1 + 2.0, 1.0, 18.0), p.text);
        } else {
            let (cx, cy, ch) = c.text_block(text, inner, 14.0, p.text);
            c.fill_rect((inner.0 + cx + 1.0, inner.1 + cy + 1.0, 1.0, ch - 2.0), p.text);
        }
    } else if ct.rows.is_empty() {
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
                IconSpec::Shell { kind, target, name } => c.app_icon(*kind, target, name, ix, iy, 32.0),
                IconSpec::Glyph(g) => {
                    c.fill_rrect((ix, iy, 32.0, 32.0), 6.0, p.hover);
                    c.icon(g, ix + 6.0, iy + 6.0, 20.0, p.text, 1.5);
                }
            }
            let tx = ix + 32.0 + 12.0;
            let right_w = if row.removable { 36.0 } else if row.right.is_empty() { 0.0 } else { 76.0 };
            let tw = w - (tx - x0) - 16.0 - right_w;
            c.text(&row.title, (tx, y + 5.0, tw, 20.0), 14.0, 400, p.text, Align::Left);
            c.text(&row.sub, (tx, y + 24.0, tw, 18.0), 12.0, 400, p.secondary, Align::Left);
            if row.removable {
                if lit {
                    c.icon(crate::icons::CLOSE, x0 + w - 16.0 - 24.0, y + (ROW_H - 16.0) / 2.0, 16.0, p.secondary, 1.5);
                }
            } else if right_w > 0.0 {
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
    if l.kind == Kind::Note {
        crate::note::set_draft(&l.query);
    }
    l.content = build(l.kind, &l.query, &l.cfg);
    keep_visible(l);
    render(l);
}

/// Rebuilds the open panel after its data changed, for example a file dropped on the Shelf.
/// Redraws the open Search panel, for example when the file index has grown.
pub fn refresh_search() {
    with_live(|l| {
        if l.kind == Kind::Search {
            refresh(l);
        }
    });
}

/// A background scan of recent downloads finished: redraw the panel if it is showing them.
pub fn refresh_downloads() {
    with_live(|l| {
        if l.kind == Kind::Downloads {
            refresh(l);
        }
    });
}

pub fn refresh_open() {
    with_live(refresh);
}

pub fn on_char(ch: char) {
    with_live(|l| {
        let max = if l.kind == Kind::Note { 4000 } else { 200 };
        if !l.kind.is_text() || ch.is_control() || l.query.chars().count() >= max {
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
    const DELETE: u32 = 0x2E;
    crate::trace!("panel key {:#04x} ctrl={}", vk, ctrl);
    if vk == RETURN {
        if !ctrl && with_live(|l| l.kind == Kind::Note).unwrap_or(false) {
            with_live(|l| {
                l.query.push('\n');
                refresh(l);
            });
            return;
        }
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
                if l.kind == Kind::Search && l.query.is_empty() {
                    crate::search::leave();
                } else {
                    l.query.pop();
                }
                l.sel = 0;
                l.top = 0;
                refresh(l);
                return;
            }
            DELETE if l.kind == Kind::Shelf => {
                let sel = l.sel;
                crate::shelf::remove(sel);
                return;
            }
            V if ctrl && l.kind.is_text() => {
                if let Some(t) = crate::clipboard::current_text() {
                    if l.kind == Kind::Note {
                        l.query.push_str(&t.replace('\r', ""));
                        l.query = l.query.chars().take(4000).collect();
                    } else {
                        let line: String = t.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).collect();
                        l.query.push_str(line.trim());
                        l.query = l.query.chars().take(200).collect();
                    }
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
    match kind {
        Kind::Search => {
            if ctrl && crate::search::enter(idx) {
                with_live(|l| {
                    l.query.clear();
                    l.sel = 0;
                    l.top = 0;
                    refresh(l);
                });
                return;
            }
            crate::close_wheel();
            crate::search::activate(idx, ctrl);
        }
        Kind::Clipboard => {
            let prev = wheel::previous_window();
            crate::close_wheel();
            crate::clipboard::paste(idx, prev);
        }
        Kind::Switch => {
            crate::close_wheel();
            crate::switch::activate(idx);
        }
        Kind::Apps => {
            let target = crate::app::with(|a| a.cfg.pinned.get(idx).map(|p| p.target.clone())).flatten();
            crate::close_wheel();
            if let Some(t) = target {
                crate::launch::open(&t, "");
            }
        }
        Kind::Media => {
            crate::media::activate(idx);
            // Volume changes land a moment later, so refresh again shortly.
            refresh_open();
            crate::schedule_panel_refresh();
        }
        Kind::Shelf => {
            crate::close_wheel();
            crate::shelf::open(idx);
        }
        Kind::Downloads => {
            crate::close_wheel();
            crate::downloads::open(idx);
        }
        Kind::Folders => {
            let target = crate::app::with(|a| a.cfg.folders.get(idx).map(|p| p.target.clone())).flatten();
            crate::close_wheel();
            if let Some(t) = target {
                crate::launch::open(&t, "");
            }
        }
        Kind::Note => {
            if ctrl {
                save_note(&query);
            }
        }
        Kind::Voice => voice_click(idx),
        Kind::Create => create_item(idx, &query),
    }
}

fn voice_click(idx: usize) {
    use crate::voice::Click;
    let cfg = crate::app::with(|a| a.cfg.clone());
    match crate::voice::click(idx) {
        Some(Click::Toggle) => {
            crate::close_wheel();
            let Some(cfg) = cfg else { return };
            if crate::voice::is_recording() {
                crate::stop_memo();
            } else {
                match crate::voice::start() {
                    Ok(_) => crate::pill::show(&cfg),
                    Err(e) => popup::show_message(&cfg, "", "Could not record", &e),
                }
            }
        }
        Some(Click::Play(path)) => {
            crate::close_wheel();
            crate::launch::open(&path.to_string_lossy(), "");
        }
        Some(Click::Folder) => {
            crate::close_wheel();
            let _ = std::fs::create_dir_all(crate::voice::folder());
            crate::launch::open(&crate::voice::folder().to_string_lossy(), "");
        }
        None => {}
    }
}

fn create_item(idx: usize, typed: &str) {
    let cfg = crate::app::with(|a| a.cfg.clone());
    match crate::create::make(idx, typed) {
        Ok(path) => {
            crate::close_wheel();
            crate::create::reveal(&path);
        }
        Err(e) => {
            with_live(|l| {
                l.content.footer = e;
                l.content.footer_error = true;
                render(l);
            });
            let _ = cfg;
        }
    }
}

/// Ctrl+Enter in the note: write it out and confirm with a short message.
fn save_note(text: &str) {
    let cfg = crate::app::with(|a| a.cfg.clone());
    match crate::note::save(text) {
        Some(path) => {
            crate::close_wheel();
            if let Some(cfg) = cfg {
                popup::show_message(&cfg, "", "Note saved", &path);
            }
        }
        None => {
            with_live(|l| {
                l.content.footer = "The note is empty. Type something first.".into();
                l.content.footer_error = true;
                render(l);
            });
        }
    }
}

/// `nonet --preview search|clipboard out.png [--dark] [--scale 1] [--hover 1]`
pub fn preview(path: &str, kind: &str, pal: nonet_core::theme::Palette, scale: f32, sel: usize) -> windows::core::Result<()> {
    let g = Gfx::with_palette(pal, scale)?;
    let file = |n: &str, d: &str, dir: bool| Row {
        icon: IconSpec::Glyph(if dir { crate::icons::FOLDER } else { crate::icons::FILE }),
        title: n.into(),
        sub: d.into(),
        right: String::new(),
        removable: false,
    };
    let (ct, query) = if kind == "media" {
        (crate::media::content(), "")
    } else if kind == "note" {
        (crate::note::content("Call the dentist about Thursday\nBuy milk and bread\nSend the draft to Sam"), "")
    } else if kind == "shelf" {
        let mut c = Content {
            title: "Shelf".into(),
            meta: "3 items".into(),
            footer: "Click opens. Drag a row out to drop the file somewhere else.".into(),
            ..Default::default()
        };
        for (n, d, dir) in [("Quarterly report.pdf", "D:\\Documents", false), ("Holiday photos", "D:\\Pictures", true), ("notes.txt", "C:\\Users\\you\\Desktop", false)] {
            let mut r = file(n, d, dir);
            r.removable = true;
            c.rows.push(r);
        }
        (c, "")
    } else if kind == "voice" {
        (crate::voice::content(), "")
    } else if kind == "create" {
        (crate::create::content(""), "")
    } else if kind == "downloads" {
        (crate::downloads::content(&Config::default()), "")
    } else if kind == "apps" {
        let mut c = Content { title: "Apps".into(), meta: "3 pinned".into(), footer: "Click or press Enter to open.".into(), ..Default::default() };
        for (n, t) in [("Visual Studio Code", "C:\\Program Files\\Microsoft VS Code\\Code.exe"), ("Chrome", "chrome.exe"), ("Notepad", "notepad.exe")] {
            c.rows.push(Row { icon: IconSpec::Shell { kind: nonet_core::Kind::App, target: t.into(), name: n.into() }, title: n.into(), sub: t.into(), right: String::new(), removable: false });
        }
        (c, "")
    } else if kind == "search" {
        (
            Content {
                title: "Search".into(),
                input: Some("Search files and recents".into()),
                rows: vec![
                    file("Invoice March.pdf", "D:\\Documents\\Finance", false),
                    file("invoices", "D:\\Documents", true),
                    file("Invoice template.docx", "C:\\Users\\you\\Downloads", false),
                    file("inventory.xlsx", "D:\\Work", false),
                ],
                footer: "Enter opens. Ctrl+Enter goes inside a folder.".into(),
                ..Default::default()
            },
            "inv",
        )
    } else {
        let text = |t: &str, s: &str, r: &str| Row { icon: IconSpec::Glyph(crate::icons::TEXT), title: t.into(), sub: s.into(), right: r.into(), removable: false };
        (
            Content {
                title: "Clipboard".into(),
                meta: "4 of 25".into(),
                rows: vec![
                    text("Meeting moved to 3 pm, see the agenda", "Text, 38 characters", "now"),
                    Row { icon: IconSpec::Glyph(crate::icons::IMAGE), title: "Image".into(), sub: "1920 x 1080 pixels".into(), right: "2 min ago".into(), removable: false },
                    Row { icon: IconSpec::Glyph(crate::icons::FILE), title: "report.pdf and 2 more".into(), sub: "3 files copied".into(), right: "9 min ago".into(), removable: false },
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
        c.fill_rect((0.0, 0.0, lw, lh), Rgba::solid(if pal.dark { 0x202024 } else { 0xD6D6DA }));
        paint(c, &ct, query, cw, ch, sel, 0);
    })
}
