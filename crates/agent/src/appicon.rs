//! Cache of shell icons for the rows that show apps and files. Extracting an icon takes
//! tens of milliseconds, so it happens on short-lived worker threads: rows show their letter
//! tile first and the icon replaces it when it arrives. The cache is dropped when the panels
//! close, so an idle agent keeps none of it.

use nonet_core::icon::{self, Icon};
use nonet_core::Kind;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Pixels per icon. Large enough for 200% scaling of the 32 px tile.
const SIZE: u32 = 64;
const MAX_ENTRIES: usize = 120;

enum Slot {
    Loading,
    Ready(Option<Arc<Icon>>),
}

static CACHE: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
static POSTED: AtomicBool = AtomicBool::new(false);
/// Previews have no message loop, so they load on the calling thread.
static BLOCKING: AtomicBool = AtomicBool::new(false);

/// The window that is told when new icons are ready.
pub fn set_notify(hwnd: HWND) {
    NOTIFY.store(hwnd.0 as isize, Relaxed);
}

pub fn set_blocking(on: bool) {
    BLOCKING.store(on, Relaxed);
}

/// Called by the window when it has handled the "icons ready" message.
pub fn handled() {
    POSTED.store(false, Relaxed);
}

fn key(kind: Kind, target: &str) -> String {
    format!("{}|{}", kind.label(), target.to_ascii_lowercase())
}

/// The icon for a target when it is ready. None means draw the letter tile for now.
pub fn get(kind: Kind, target: &str) -> Option<Arc<Icon>> {
    let k = key(kind, target);
    {
        let mut g = CACHE.lock().unwrap();
        let map = g.get_or_insert_with(HashMap::new);
        match map.get(&k) {
            Some(Slot::Ready(i)) => return i.clone(),
            Some(Slot::Loading) => return None,
            None => {}
        }
        if map.len() >= MAX_ENTRIES {
            map.clear();
        }
        if !BLOCKING.load(Relaxed) {
            map.insert(k.clone(), Slot::Loading);
        }
    }
    let target = target.to_string();
    if BLOCKING.load(Relaxed) {
        let i = icon::load(kind, &target, SIZE).map(Arc::new);
        CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(k, Slot::Ready(i.clone()));
        return i;
    }
    std::thread::spawn(move || {
        let i = icon::load(kind, &target, SIZE).map(Arc::new);
        if let Some(map) = CACHE.lock().unwrap().as_mut() {
            map.insert(k, Slot::Ready(i));
        }
        notify();
    });
    None
}

fn notify() {
    if POSTED.swap(true, Relaxed) {
        return;
    }
    let h = NOTIFY.load(Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), crate::msg::WM_ICONS_READY, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn clear() {
    *CACHE.lock().unwrap() = None;
}
