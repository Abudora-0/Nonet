//! File index for Search. It is built in the background the first time Search opens and dropped
//! a few minutes after Search closes, so nothing stays in memory while you are not searching.
//!
//! Names live in one arena and every entry points at its parent folder, which keeps a few
//! hundred thousand files within a few tens of MB. System folders and caches are skipped, but
//! AppData is included.

use std::collections::VecDeque;
use std::os::windows::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const WORKERS: usize = 4;
const MAX_ENTRIES: usize = 2_000_000;
const NO_DIR: u32 = u32::MAX;

/// Skipped directly under a drive root.
const ROOT_SKIP: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "perflogs",
    "$windows.~bt",
    "$windows.~ws",
    "windows.old",
    "msocache",
    "config.msi",
    "boot",
    "documents and settings",
];

/// Skipped at any depth.
const ANY_SKIP: &[&str] = &[
    "node_modules",
    ".git",
    ".svn",
    ".hg",
    "__pycache__",
    ".gradle",
    ".cargo",
    ".rustup",
    ".nuget",
    "cache",
    "code cache",
    "gpucache",
    "shadercache",
    "crashpad",
    "crash reports",
    "service worker",
    "$recycle.bin",
    "system volume information",
];

/// Path endings (lowercase, backslashes) skipped as a whole.
const PATH_SKIP: &[&str] = &["appdata\\local\\temp", "appdata\\local\\packages", "appdata\\local\\microsoft\\windows", "appdata\\local\\microsoft\\edge\\user data\\default\\cache"];

struct Entry {
    name_off: u32,
    name_len: u16,
    /// The folder that contains this entry.
    parent: u32,
    /// The folder id when the entry is itself a folder.
    own: u32,
}

#[derive(Default)]
struct Data {
    dirs: Vec<String>,
    names: Vec<u8>,
    entries: Vec<Entry>,
}

struct State {
    data: Mutex<Data>,
    queue: Mutex<VecDeque<(u32, PathBuf, u8)>>,
    /// Folders queued or being read.
    pending: AtomicUsize,
    done: AtomicBool,
    cancel: AtomicBool,
    skip_extra: Vec<String>,
    started: Instant,
}

static CURRENT: Mutex<Option<Arc<State>>> = Mutex::new(None);

#[derive(Clone)]
pub struct Hit {
    pub path: String,
    pub dir: bool,
}

pub struct Status {
    pub files: usize,
    pub done: bool,
}

fn fixed_drives() -> Vec<String> {
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        // 3 is DRIVE_FIXED.
        if unsafe { GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) } == 3 {
            out.push(root);
        }
    }
    out
}

/// Starts building the index when there is none yet. Cheap to call on every search.
pub fn ensure(roots: &[String], skip: &[String], hwnd: isize) {
    let mut cur = CURRENT.lock().unwrap();
    if cur.is_some() {
        return;
    }
    let roots: Vec<String> = if roots.is_empty() { fixed_drives() } else { roots.iter().map(|r| r.replace('/', "\\")).collect() };
    let state = Arc::new(State {
        data: Mutex::new(Data::default()),
        queue: Mutex::new(VecDeque::new()),
        pending: AtomicUsize::new(0),
        done: AtomicBool::new(false),
        cancel: AtomicBool::new(false),
        skip_extra: skip.iter().map(|s| s.trim().trim_end_matches('\\').to_lowercase()).filter(|s| !s.is_empty()).collect(),
        started: Instant::now(),
    });
    {
        let mut d = state.data.lock().unwrap();
        let mut q = state.queue.lock().unwrap();
        for r in &roots {
            let id = d.dirs.len() as u32;
            d.dirs.push(r.clone());
            q.push_back((id, PathBuf::from(r), 0));
            state.pending.fetch_add(1, Relaxed);
        }
    }
    for _ in 0..WORKERS {
        let s = state.clone();
        std::thread::spawn(move || worker(s));
    }
    // Reports progress to the window now and then, and once more when done.
    let s = state.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        let finished = s.done.load(Relaxed) || s.cancel.load(Relaxed);
        notify(hwnd, finished);
        if finished {
            break;
        }
    });
    *cur = Some(state);
}

fn notify(hwnd: isize, done: bool) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), crate::msg::WM_INDEX, WPARAM(done as usize), LPARAM(0));
    }
}

pub fn status() -> Option<Status> {
    let cur = CURRENT.lock().unwrap();
    let s = cur.as_ref()?;
    let files = s.data.lock().unwrap().entries.len();
    Some(Status { files, done: s.done.load(Relaxed) })
}

/// Forgets the index and frees its memory.
pub fn drop_index() {
    if let Some(s) = CURRENT.lock().unwrap().take() {
        s.cancel.store(true, Relaxed);
        crate::trace!("index dropped after {:.1} s", s.started.elapsed().as_secs_f64());
    }
}


fn worker(s: Arc<State>) {
    loop {
        if s.cancel.load(Relaxed) {
            return;
        }
        let job = s.queue.lock().unwrap().pop_front();
        match job {
            Some((id, path, depth)) => {
                read_dir(&s, id, path, depth);
                if s.pending.fetch_sub(1, Relaxed) == 1 {
                    s.done.store(true, Relaxed);
                    crate::trace!("index built in {:.1} s", s.started.elapsed().as_secs_f64());
                    return;
                }
            }
            None => {
                if s.pending.load(Relaxed) == 0 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

fn skipped(s: &State, name_lower: &str, path_lower: &str, depth: u8) -> bool {
    if depth == 0 && ROOT_SKIP.contains(&name_lower) {
        return true;
    }
    if ANY_SKIP.contains(&name_lower) || PATH_SKIP.iter().any(|p| path_lower.ends_with(p)) {
        return true;
    }
    s.skip_extra.iter().any(|x| if x.contains('\\') { path_lower == x || path_lower.ends_with(&format!("\\{x}")) } else { name_lower == x })
}

fn read_dir(s: &State, id: u32, path: PathBuf, depth: u8) {
    let Ok(rd) = std::fs::read_dir(&path) else { return };
    let base = path.to_string_lossy().into_owned();
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        let Ok(md) = e.metadata() else { continue };
        if md.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0 {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if ft.is_dir() {
            let full = if base.ends_with('\\') { format!("{base}{name}") } else { format!("{base}\\{name}") };
            if skipped(s, &name.to_lowercase(), &full.to_lowercase(), depth) {
                continue;
            }
            found.push((name, Some(full)));
        } else {
            found.push((name, None));
        }
    }
    if found.is_empty() {
        return;
    }
    let mut jobs: Vec<(u32, PathBuf)> = Vec::new();
    {
        let mut d = s.data.lock().unwrap();
        if d.entries.len() >= MAX_ENTRIES {
            return;
        }
        for (name, dir) in found {
            let off = d.names.len() as u32;
            d.names.extend_from_slice(name.as_bytes());
            let own = match dir {
                Some(full) => {
                    let n = d.dirs.len() as u32;
                    d.dirs.push(full.clone());
                    jobs.push((n, PathBuf::from(full)));
                    n
                }
                None => NO_DIR,
            };
            d.entries.push(Entry { name_off: off, name_len: name.len().min(u16::MAX as usize) as u16, parent: id, own });
        }
    }
    let mut q = s.queue.lock().unwrap();
    for (n, p) in jobs {
        s.pending.fetch_add(1, Relaxed);
        q.push_back((n, p, depth.saturating_add(1)));
    }
}

/// True when `hay` contains `needle` (already lowercase), ignoring case.
fn contains_ci(hay: &[u8], needle: &[u8], needle_ascii: bool) -> bool {
    if needle.is_empty() {
        return true;
    }
    if hay.is_ascii() && needle_ascii {
        if hay.len() < needle.len() {
            return false;
        }
        return hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle));
    }
    String::from_utf8_lossy(hay).to_lowercase().contains(&String::from_utf8_lossy(needle).to_string())
}

fn starts_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && hay[..needle.len()].eq_ignore_ascii_case(needle)
}

/// Finds names containing every word of `query`, best matches first. `scope` limits results to
/// one folder and everything below it.
pub fn search(query: &str, scope: Option<&str>, limit: usize) -> Vec<Hit> {
    let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let ascii: Vec<bool> = words.iter().map(|w| w.is_ascii()).collect();
    let Some(state) = CURRENT.lock().unwrap().clone() else { return Vec::new() };
    let d = state.data.lock().unwrap();
    let scope_lower = scope.map(|s| {
        let mut l = s.trim_end_matches('\\').to_lowercase();
        l.push('\\');
        l
    });

    // (score, folder first, name length, entry index)
    let mut found: Vec<(u32, u8, u16, u32)> = Vec::new();
    let first = words[0].as_bytes();
    for (i, e) in d.entries.iter().enumerate() {
        let name = &d.names[e.name_off as usize..e.name_off as usize + e.name_len as usize];
        // A filter on the first word keeps the common miss cheap.
        let mut all_in_name = true;
        let mut any = false;
        let mut missing: Vec<usize> = Vec::new();
        for (wi, w) in words.iter().enumerate() {
            if contains_ci(name, w.as_bytes(), ascii[wi]) {
                any = true;
            } else {
                all_in_name = false;
                missing.push(wi);
            }
        }
        if !any {
            continue;
        }
        let parent = &d.dirs[e.parent as usize];
        if !all_in_name {
            let pl = parent.to_lowercase();
            if !missing.iter().all(|&wi| pl.contains(&words[wi])) {
                continue;
            }
        }
        if let Some(sc) = &scope_lower {
            let mut pl = parent.to_lowercase();
            pl.push('\\');
            if !pl.starts_with(sc.as_str()) {
                continue;
            }
        }
        let score = if starts_ci(name, first) {
            if name.len() == first.len() { 0 } else { 1 }
        } else if name.iter().position(|_| true).is_some() && word_boundary(name, first) {
            2
        } else if all_in_name {
            3
        } else {
            4
        };
        found.push((score, (e.own == NO_DIR) as u8, e.name_len, i as u32));
        if found.len() >= 6000 {
            break;
        }
    }
    found.sort_unstable();
    found
        .into_iter()
        .take(limit)
        .map(|(_, _, _, i)| {
            let e = &d.entries[i as usize];
            let name = String::from_utf8_lossy(&d.names[e.name_off as usize..e.name_off as usize + e.name_len as usize]).into_owned();
            let parent = &d.dirs[e.parent as usize];
            let path = if parent.ends_with('\\') { format!("{parent}{name}") } else { format!("{parent}\\{name}") };
            Hit { path, dir: e.own != NO_DIR }
        })
        .collect()
}

/// True when `needle` starts a word in `hay`: after a space, dot, dash, underscore or bracket.
fn word_boundary(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || hay.len() < needle.len() {
        return false;
    }
    (1..=hay.len() - needle.len()).any(|i| {
        !hay[i - 1].is_ascii_alphanumeric() && hay[i..i + needle.len()].eq_ignore_ascii_case(needle)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_helpers() {
        assert!(contains_ci(b"Quarterly Report.xlsx", b"report", true));
        assert!(!contains_ci(b"Quarterly Report.xlsx", b"budget", true));
        assert!(starts_ci(b"Report final.docx", b"report"));
        assert!(word_boundary(b"final_report.docx", b"report"));
        assert!(!word_boundary(b"preport.docx", b"report"));
    }

    #[test]
    fn indexes_a_folder_and_ranks_names() {
        let root = std::env::temp_dir().join(format!("nonet-index-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Projects").join("alpha")).unwrap();
        std::fs::create_dir_all(root.join("node_modules").join("pkg")).unwrap();
        std::fs::write(root.join("Projects").join("alpha").join("budget notes.txt"), b"x").unwrap();
        std::fs::write(root.join("Projects").join("budget.xlsx"), b"x").unwrap();
        std::fs::write(root.join("node_modules").join("pkg").join("budget.js"), b"x").unwrap();
        drop_index();
        ensure(&[root.to_string_lossy().into_owned()], &[], 0);
        for _ in 0..200 {
            if status().is_some_and(|s| s.done) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let hits = search("budget", None, 10);
        let names: Vec<String> = hits.iter().map(|h| h.path.rsplit('\\').next().unwrap().to_string()).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(names[0], "budget.xlsx");
        let scoped = search("budget", Some(&root.join("Projects").join("alpha").to_string_lossy()), 10);
        assert_eq!(scoped.len(), 1);
        let folder = search("alpha", None, 10);
        assert!(folder[0].dir);
        drop_index();
        let _ = std::fs::remove_dir_all(&root);
    }
}
