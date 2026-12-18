//! The Downloads panel: the latest files in your Downloads folder. Click opens one, and a row
//! can be dragged straight out to move or copy it somewhere else.

use crate::panel::{Content, IconSpec, Row};
use nonet_core::Config;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const SHOWN: usize = 30;

thread_local! {
    static ITEMS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// A user folder as Windows knows it, which can be moved away from the profile.
fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn folder() -> Option<PathBuf> {
    known(&windows::Win32::UI::Shell::FOLDERID_Downloads)
}

fn partial(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".crdownload", ".part", ".tmp", ".download", ".opdownload"].iter().any(|e| n.ends_with(e))
}

/// Newest first, from the Downloads folder only. Folders and half-finished downloads are left out.
fn latest(limit: usize) -> Vec<Found> {
    let Some(dir) = folder() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<Found> = rd
        .flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            if md.is_dir() || partial(&name) || name.eq_ignore_ascii_case("desktop.ini") {
                return None;
            }
            Some((e.path(), md.modified().ok()?, md.len()))
        })
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1));
    files.truncate(limit);
    files
}

type Found = (PathBuf, SystemTime, u64);

/// Files this recent count as "recently downloaded".
const RECENT_DAYS: u64 = 30;
/// A scan gives up after this long, so a slow disk never hangs the panel.
const SCAN_BUDGET: Duration = Duration::from_millis(2500);
const REFRESH_AFTER: Duration = Duration::from_secs(45);

static CACHE: Mutex<Option<(Instant, Vec<Found>)>> = Mutex::new(None);
static SCANNING: AtomicBool = AtomicBool::new(false);

const SKIP_DIRS: &[&str] = &[
    "windows", "program files", "program files (x86)", "programdata", "$recycle.bin", "system volume information", "appdata", "node_modules", "recovery",
];

/// Windows marks a file that came from the internet with a Zone.Identifier stream. Browsers and
/// most download tools set it, wherever they save the file.
fn from_internet(path: &Path) -> bool {
    std::fs::File::open(format!("{}:Zone.Identifier", path.display())).is_ok()
}

fn walk(root: &Path, depth: u8, downloads: &Path, cutoff: SystemTime, deadline: Instant, seen: &mut HashSet<PathBuf>, out: &mut Vec<Found>) {
    if Instant::now() > deadline || !seen.insert(root.to_path_buf()) {
        return;
    }
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        let path = e.path();
        if md.is_dir() {
            let lower = name.to_ascii_lowercase();
            if depth > 0 && !name.starts_with('.') && !SKIP_DIRS.contains(&lower.as_str()) && !md.file_type().is_symlink() {
                walk(&path, depth - 1, downloads, cutoff, deadline, seen, out);
            }
            continue;
        }
        let Ok(modified) = md.modified() else { continue };
        if modified < cutoff || md.len() == 0 || partial(&name) || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        if path.starts_with(downloads) || from_internet(&path) {
            out.push((path, modified, md.len()));
        }
    }
}

/// Looks through the user profile and the other drives for recent files that came from the internet.
fn scan() -> Vec<Found> {
    let downloads = folder().unwrap_or_default();
    let cutoff = SystemTime::now() - Duration::from_secs(RECENT_DAYS * 86_400);
    let deadline = Instant::now() + SCAN_BUDGET;
    let mut out = Vec::new();
    let mut roots: Vec<(PathBuf, u8)> = Vec::new();
    // The places downloads usually end up go first, so a slow disk cannot starve them.
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
    roots.push((downloads.clone(), 3));
    for id in [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music] {
        if let Some(p) = known(id) {
            roots.push((p, 4));
        }
    }
    if let Some(p) = std::env::var_os("USERPROFILE") {
        roots.push((PathBuf::from(p), 6));
    }
    for letter in b'C'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", letter as char));
        if root.is_dir() {
            roots.push((root, 3));
        }
    }
    let mut seen = HashSet::new();
    for (root, depth) in roots {
        walk(&root, depth, &downloads, cutoff, deadline, &mut seen, &mut out);
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.dedup_by(|a, b| a.0 == b.0);
    out.truncate(SHOWN);
    out
}

/// Forgets how fresh the last scan was, for after a file was moved away.
pub fn invalidate() {
    if let Ok(mut c) = CACHE.lock() {
        if let Some((t, _)) = c.as_mut() {
            *t = Instant::now().checked_sub(REFRESH_AFTER * 2).unwrap_or(*t);
        }
    }
}

/// Starts a scan in the background unless a fresh result is already there.
fn refresh() {
    let fresh = CACHE.lock().ok().and_then(|c| c.as_ref().map(|(t, _)| t.elapsed() < REFRESH_AFTER)).unwrap_or(false);
    if fresh || SCANNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let main = crate::app::with(|a| a.hwnd.0 as isize);
    std::thread::spawn(move || {
        let t = Instant::now();
        let found = scan();
        crate::trace!("downloads scan {} files in {} ms", found.len(), t.elapsed().as_millis());
        if let Ok(mut c) = CACHE.lock() {
            *c = Some((Instant::now(), found));
        }
        SCANNING.store(false, Ordering::SeqCst);
        if let Some(h) = main {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(windows::Win32::Foundation::HWND(h as *mut _)), crate::msg::WM_DOWNLOADS, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
            }
        }
    });
}

pub fn ago(t: SystemTime) -> String {
    let secs = SystemTime::now().duration_since(t).map(|d| d.as_secs()).unwrap_or(0);
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        86_400..=172_799 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

fn size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / KB / KB)
    } else {
        format!("{:.1} GB", b / KB / KB / KB)
    }
}

pub fn content(_cfg: &Config) -> Content {
    refresh();
    let scanned = CACHE.lock().ok().and_then(|c| c.as_ref().map(|(_, v)| v.clone()));
    let waiting = scanned.is_none();
    // Until the scan is done, show what is in the Downloads folder.
    let files = scanned.unwrap_or_else(|| latest(SHOWN));
    ITEMS.with(|i| *i.borrow_mut() = files.iter().map(|f| f.0.clone()).collect());
    let rows: Vec<Row> = files
        .iter()
        .map(|(p, t, len)| {
            let place = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            Row {
                icon: IconSpec::file(&p.to_string_lossy(), false),
                title: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                sub: format!("{}  {}  in {}", ago(*t), size(*len), place),
                right: String::new(),
                removable: false,
            }
        })
        .collect();
    Content {
        title: "Recent downloads".into(),
        meta: if waiting { "Looking on the PC".into() } else { format!("{} latest", rows.len()) },
        rows,
        empty: ("No downloads yet".into(), "Files you download show up here, wherever they were saved.".into()),
        footer: "Click opens. Drag a row into a folder to move it there.".into(),
        ..Default::default()
    }
}

pub fn item(idx: usize) -> Option<String> {
    ITEMS.with(|i| i.borrow().get(idx).map(|p| p.to_string_lossy().into_owned()))
}

pub fn open(idx: usize) {
    if let Some(p) = item(idx) {
        crate::launch::open(&p, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "walks the real disk"]
    fn scan_finds_recent_downloads() {
        let t = Instant::now();
        let found = scan();
        println!("{} files in {} ms", found.len(), t.elapsed().as_millis());
        for (p, when, len) in found.iter().take(12) {
            println!("{}  {}  {}", ago(*when), size(*len), p.display());
        }
        assert!(t.elapsed() < SCAN_BUDGET + Duration::from_secs(2));
    }
}
