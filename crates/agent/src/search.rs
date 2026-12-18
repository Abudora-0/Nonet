//! Search panel. Before you type it lists recent files; after that it asks voidtools Everything
//! when it is running, and filters the recents when it is not.

use crate::panel::{Content, IconSpec, Row};
use crate::util::{from_wide, pcwstr, wide};
use nonet_core::Config;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

const MAX_HITS: u32 = 20;
/// Id of the COPYDATA reply, chosen by us in the query.
const REPLY_ID: usize = 0;

#[derive(Clone)]
pub struct Hit {
    pub path: String,
    pub dir: bool,
}

thread_local! {
    static SCOPE: RefCell<Option<String>> = const { RefCell::new(None) };
    static HITS: RefCell<Vec<Hit>> = const { RefCell::new(Vec::new()) };
    static RECENTS: RefCell<Option<Vec<Hit>>> = const { RefCell::new(None) };
    static REPLY: RefCell<Option<Vec<Hit>>> = const { RefCell::new(None) };
}

/// Forgets cached recents. Called whenever the panel opens.
pub fn reset() {
    RECENTS.with(|r| *r.borrow_mut() = None);
    HITS.with(|h| h.borrow_mut().clear());
    SCOPE.with(|s| *s.borrow_mut() = None);
}

/// Searches inside the folder of the chosen row from now on. False when the row is a file.
pub fn enter(idx: usize) -> bool {
    let Some(hit) = HITS.with(|h| h.borrow().get(idx).cloned()) else { return false };
    if !hit.dir {
        return false;
    }
    SCOPE.with(|s| *s.borrow_mut() = Some(hit.path));
    true
}

/// Leaves the folder search. False when there was none.
pub fn leave() -> bool {
    SCOPE.with(|s| s.borrow_mut().take().is_some())
}

fn scope() -> Option<String> {
    SCOPE.with(|s| s.borrow().clone())
}

fn name_of(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

fn parent_of(path: &str) -> String {
    Path::new(path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

fn row(h: &Hit) -> Row {
    Row {
        icon: IconSpec::file(&h.path, h.dir),
        title: name_of(&h.path),
        sub: parent_of(&h.path),
        right: String::new(),
        removable: false,
    }
}

pub fn content(query: &str, cfg: &Config) -> Content {
    let q = query.trim();
    let scope = scope();
    let placeholder = match &scope {
        Some(p) => format!("Search in {}", name_of(p)),
        None => "Search files and recents".to_string(),
    };
    let mut ct = Content {
        title: "Search".into(),
        input: Some(placeholder),
        empty: ("Nothing found".into(), "Try another word, or part of the file name.".into()),
        ..Default::default()
    };
    let recent_count = cfg.search.recent_count.clamp(1, 20);

    let mut source = "recents";
    let hits: Vec<Hit> = if q.is_empty() {
        match &scope {
            Some(p) => {
                ct.footer = "Type to search in this folder. Backspace leaves it.".into();
                ct.empty = (format!("Search in {}", name_of(p)), "Type part of a file name. Everything below this folder is searched.".into());
                Vec::new()
            }
            None => {
                ct.footer = "Recent files. Start typing to search. Enter opens.".into();
                recents(recent_count)
            }
        }
    } else if let Some(found) = everything(q, scope.as_deref()) {
        source = "everything";
        ct.footer = "Enter opens. Ctrl+Enter goes inside a folder.".into();
        found
    } else if cfg.search.index {
        source = "index";
        let hwnd = crate::app::with(|a| a.hwnd.0 as isize).unwrap_or(0);
        crate::index::ensure(&cfg.search.roots, &cfg.search.skip, hwnd);
        let found = crate::index::search(q, scope.as_deref(), 40);
        match crate::index::status() {
            Some(st) if !st.done => {
                ct.footer = format!("Still indexing, {} files so far.", st.files);
            }
            _ => ct.footer = "Enter opens. Ctrl+Enter goes inside a folder.".into(),
        }
        found.into_iter().map(|h| Hit { path: h.path, dir: h.dir }).collect()
    } else {
        let needle = q.to_lowercase();
        ct.footer = "File index is off, so only recent files are searched.".into();
        recents(40).into_iter().filter(|h| name_of(&h.path).to_lowercase().contains(&needle)).collect()
    };
    if q.is_empty() && hits.is_empty() && scope.is_none() {
        ct.empty = ("No recent files".into(), "Files you open in Windows will show up here.".into());
    }
    crate::trace!("search q={:?} hits={} source={}", q, hits.len(), source);
    ct.rows = hits.iter().map(row).collect();
    HITS.with(|h| *h.borrow_mut() = hits);
    ct
}

pub fn activate(idx: usize, ctrl: bool) {
    let Some(hit) = HITS.with(|h| h.borrow().get(idx).cloned()) else { return };
    crate::trace!("search activate {} ctrl={}", hit.path, ctrl);
    if ctrl {
        // Folders are searched inside (see `enter`), so this is only reached for files.
        crate::launch::show_in_folder(&hit.path);
    } else {
        crate::launch::open(&hit.path, "");
    }
}

fn recents(limit: usize) -> Vec<Hit> {
    if let Some(r) = RECENTS.with(|r| r.borrow().clone()) {
        if r.len() >= limit {
            return r.into_iter().take(limit).collect();
        }
    }
    let list = read_recents(limit);
    RECENTS.with(|r| *r.borrow_mut() = Some(list.clone()));
    list
}

fn read_recents(limit: usize) -> Vec<Hit> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = PathBuf::from(appdata).join("Microsoft").join("Windows").join("Recent");
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut links: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));

    let mut out: Vec<Hit> = Vec::new();
    for (_, lnk) in links.into_iter().take(limit * 4 + 20) {
        if out.len() >= limit {
            break;
        }
        let Some(target) = resolve(&lnk) else { continue };
        let p = Path::new(&target);
        if !p.exists() || out.iter().any(|h| h.path.eq_ignore_ascii_case(&target)) {
            continue;
        }
        out.push(Hit { dir: p.is_dir(), path: target });
    }
    out
}

fn resolve(lnk: &Path) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let w = wide(&lnk.to_string_lossy());
        file.Load(pcwstr(&w), STGM_READ).ok()?;
        let mut buf = [0u16; 520];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let s = from_wide(&buf);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

// Everything IPC (the "WM_COPYDATA" interface of voidtools Everything).

fn everything_window() -> Option<HWND> {
    let classes = [wide("EVERYTHING_TASKBAR_NOTIFICATION"), wide("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)")];
    for c in &classes {
        if let Ok(h) = unsafe { FindWindowW(pcwstr(c), PCWSTR::null()) } {
            if !h.0.is_null() {
                return Some(h);
            }
        }
    }
    None
}

fn everything(query: &str, scope: Option<&str>) -> Option<Vec<Hit>> {
    let target = everything_window()?;
    let scoped;
    let query = match scope {
        Some(p) => {
            scoped = format!("\"{}\\\" {}", p.trim_end_matches('\\'), query);
            scoped.as_str()
        }
        None => query,
    };
    let me = crate::app::with(|a| a.hwnd)?;
    // EVERYTHING_IPC_QUERYW: five DWORDs followed by the search text.
    let mut buf: Vec<u8> = Vec::new();
    for v in [me.0 as usize as u32, REPLY_ID as u32, 0, 0, MAX_HITS] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    for u in query.encode_utf16().chain(Some(0)) {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    let cds = COPYDATASTRUCT { dwData: 2, cbData: buf.len() as u32, lpData: buf.as_mut_ptr() as *mut _ };
    REPLY.with(|r| *r.borrow_mut() = None);
    let mut res = 0usize;
    unsafe {
        let sent = SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            WPARAM(me.0 as usize),
            LPARAM(&cds as *const _ as isize),
            SMTO_ABORTIFHUNG,
            500,
            Some(&mut res),
        );
        if sent.0 == 0 {
            return None;
        }
    }
    REPLY.with(|r| r.borrow_mut().take())
}

/// Handles the reply Everything sends to our window during the query.
pub fn on_reply(cds: &COPYDATASTRUCT) -> bool {
    if cds.dwData != REPLY_ID || cds.lpData.is_null() || (cds.cbData as usize) < 28 {
        return false;
    }
    let data = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
    let u32_at = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(data.get(o..o + 4)?.try_into().ok()?)) };
    let wstr_at = |o: usize| -> Option<String> {
        let rest = data.get(o..)?;
        let units: Vec<u16> =
            rest.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    };
    // EVERYTHING_IPC_LISTW: seven DWORDs, then one 12 byte item per result.
    let count = u32_at(20).unwrap_or(0).min(MAX_HITS) as usize;
    let mut hits = Vec::with_capacity(count);
    for i in 0..count {
        let base = 28 + i * 12;
        let (Some(flags), Some(name_off), Some(path_off)) = (u32_at(base), u32_at(base + 4), u32_at(base + 8)) else {
            break;
        };
        let (Some(name), Some(dir)) = (wstr_at(name_off as usize), wstr_at(path_off as usize)) else { continue };
        let path = if dir.is_empty() { name } else { format!("{dir}\\{name}") };
        hits.push(Hit { path, dir: flags & 1 != 0 });
    }
    REPLY.with(|r| *r.borrow_mut() = Some(hits));
    true
}
