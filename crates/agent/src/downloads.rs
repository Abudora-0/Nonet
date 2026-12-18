//! The Downloads panel: the latest files in your Downloads folder. Click opens one, and a row
//! can be dragged straight out to move or copy it somewhere else.

use crate::panel::{Content, IconSpec, Row};
use nonet_core::Config;
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::SystemTime;

const SHOWN: usize = 30;

thread_local! {
    static ITEMS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

/// The Downloads folder as Windows knows it, which can be moved away from the profile.
fn folder() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn partial(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [".crdownload", ".part", ".tmp", ".download", ".opdownload"].iter().any(|e| n.ends_with(e))
}

/// Newest first. Folders and half-finished downloads are left out.
fn latest(limit: usize) -> Vec<(PathBuf, SystemTime, u64)> {
    let Some(dir) = folder() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(PathBuf, SystemTime, u64)> = rd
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
    let files = latest(SHOWN);
    ITEMS.with(|i| *i.borrow_mut() = files.iter().map(|f| f.0.clone()).collect());
    let rows: Vec<Row> = files
        .iter()
        .map(|(p, t, len)| Row {
            icon: IconSpec::file(&p.to_string_lossy(), false),
            title: p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            sub: format!("{}  {}", ago(*t), size(*len)),
            right: String::new(),
            removable: false,
        })
        .collect();
    Content {
        title: "Downloads".into(),
        meta: format!("{} latest", rows.len()),
        rows,
        empty: ("No downloads yet".into(), "Files you download will show up here, newest first.".into()),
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
