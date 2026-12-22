//! File Explorer and the Desktop: which folder a window shows, what is selected in it, and how to
//! put files there without opening another window.

use crate::util::wide;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{w, Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDataObject, IDispatch, IServiceProvider, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetAncestor, GetClassNameW, GetGUIThreadInfo, GetWindowThreadProcessId, SetForegroundWindow, WindowFromPoint, GA_ROOT, GUITHREADINFO};

pub fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

pub fn is_desktop(hwnd: HWND) -> bool {
    matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW")
}

/// An Explorer window or the Desktop itself.
pub fn is_folder_window(hwnd: HWND) -> bool {
    !hwnd.0.is_null() && matches!(class_of(hwnd).as_str(), "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW")
}

pub fn window_at(pt: POINT) -> HWND {
    unsafe { GetAncestor(WindowFromPoint(pt), GA_ROOT) }
}

/// True when a text box in the window has the caret, such as a rename or the address bar.
pub fn typing_in(hwnd: HWND) -> bool {
    unsafe {
        let tid = GetWindowThreadProcessId(hwnd, None);
        let mut gui = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(tid, &mut gui).is_err() || gui.hwndFocus.0.is_null() {
            return false;
        }
        !matches!(class_of(gui.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32" | "SHELLDLL_DefView" | "CabinetWClass" | "SysTreeView32" | "Progman" | "WorkerW" | "ShellTabWindowClass")
    }
}

unsafe fn take_string(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

unsafe fn browser(d: &IDispatch) -> Option<IShellBrowser> {
    d.cast::<IServiceProvider>().ok()?.QueryService(&SID_STopLevelBrowser).ok()
}

/// The file view of an Explorer window, taking the tab that is in front, or of the Desktop.
fn view_of(hwnd: HWND) -> Option<IShellView> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        if is_desktop(hwnd) {
            let mut h = 0;
            let d = windows.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH).ok()?;
            return browser(&d)?.QueryActiveShellView().ok();
        }
        // Every tab is listed with the same window. The one in front is the first child of its kind.
        let front = FindWindowExW(Some(hwnd), None, w!("ShellTabWindowClass"), PCWSTR::null()).ok();
        for i in 0..windows.Count().ok()? {
            let Ok(item) = windows.Item(&VARIANT::from(i)) else { continue };
            let Ok(app) = item.cast::<IWebBrowserApp>() else { continue };
            if app.HWND().map(|h| h.0) != Ok(hwnd.0 as isize) {
                continue;
            }
            let Some(b) = browser(&item) else { continue };
            if front.is_none() || b.GetWindow().ok() == front {
                return b.QueryActiveShellView().ok();
            }
        }
        None
    }
}

fn folder_of_view(view: &IShellView) -> Option<PathBuf> {
    unsafe {
        let folder: IPersistFolder2 = view.cast::<IFolderView>().ok()?.GetFolder().ok()?;
        let pidl = folder.GetCurFolder().ok()?;
        let name = SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH);
        CoTaskMemFree(Some(pidl as *const _));
        Some(PathBuf::from(take_string(name.ok()?))).filter(|p| p.is_dir())
    }
}

fn selection_of_view(view: &IShellView) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let Ok(items) = view.cast::<IFolderView>().and_then(|v| v.Items::<IShellItemArray>(SVGIO_SELECTION)) else { return out };
        for i in 0..items.GetCount().unwrap_or(0) {
            if let Ok(name) = items.GetItemAt(i).and_then(|it| it.GetDisplayName(SIGDN_FILESYSPATH)) {
                out.push(PathBuf::from(take_string(name)));
            }
        }
    }
    out
}

/// The folder a window shows. None for places without a path, such as This PC.
pub fn folder_of(hwnd: HWND) -> Option<PathBuf> {
    folder_of_view(&view_of(hwnd)?)
}

/// The selected files and folders of a window.
pub fn selection(hwnd: HWND) -> Vec<PathBuf> {
    view_of(hwnd).map(|v| selection_of_view(&v)).unwrap_or_default()
}

/// An id list that frees itself.
struct Pidl(*mut ITEMIDLIST);

impl Pidl {
    fn new(path: &Path) -> Option<Pidl> {
        let p = wide(&path.to_string_lossy());
        let mut out = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(p.as_ptr()), None, &mut out, 0, None).ok()? };
        Some(Pidl(out))
    }
}

impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
    }
}

/// Runs `f` on a thread that may use the shell.
pub fn on_shell_thread(f: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        let ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        f();
        if ok {
            CoUninitialize();
        }
    });
}

/// Selects new files in a window that is already open. The view needs a moment to notice them.
fn select(hwnd: HWND, paths: &[PathBuf], rename: bool) {
    for _ in 0..40 {
        if let Some(view) = view_of(hwnd) {
            for (i, p) in paths.iter().enumerate() {
                let Some(pidl) = Pidl::new(p) else { continue };
                let first = SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0;
                unsafe {
                    let _ = view.SelectItem(ILFindLastID(pidl.0), if i == 0 { first } else { SVSI_SELECT.0 } as u32);
                }
            }
            if paths.iter().all(|p| selection_of_view(&view).contains(p)) {
                if let Some(pidl) = paths.first().filter(|_| rename).and_then(|p| Pidl::new(p)) {
                    unsafe {
                        let _ = view.SelectItem(ILFindLastID(pidl.0), SVSI_EDIT.0 as u32);
                    }
                }
                crate::trace!("explorer selected {} rename={}", paths.len(), rename);
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::trace!("explorer could not select");
}

fn announce(path: &Path) {
    let p = wide(&path.to_string_lossy());
    let what = if path.is_dir() { SHCNE_MKDIR } else { SHCNE_CREATE };
    unsafe { SHChangeNotify(what, SHCNF_PATHW | SHCNF_FLUSH, Some(p.as_ptr() as *const _), None) }
}

/// Points out a file Nonet just made, in the window that shows its folder.
pub fn show_new(hwnd: HWND, path: PathBuf, rename: bool) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
    let h = hwnd.0 as isize;
    on_shell_thread(move || {
        announce(&path);
        select(HWND(h as *mut _), &[path], rename);
    });
}

/// Copies files into the folder a window shows, with the usual Windows progress and questions.
/// `made` are new files that only exist in memory, such as a copied picture.
pub fn paste_into(hwnd: HWND, files: Vec<String>, made: Vec<(&'static str, &'static str, Vec<u8>)>) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
    let h = hwnd.0 as isize;
    on_shell_thread(move || {
        let hwnd = HWND(h as *mut _);
        let Some(dir) = folder_of(hwnd) else {
            crate::notice("Could not paste here", "This place is not a normal folder.");
            return;
        };
        let mut done = Vec::new();
        for (stem, ext, bytes) in made {
            let path = crate::create::free(&dir, stem, Some(ext));
            match std::fs::write(&path, bytes) {
                Ok(()) => {
                    announce(&path);
                    done.push(path);
                }
                Err(e) => crate::notice("Could not paste here", &e.to_string()),
            }
        }
        let found: Vec<PathBuf> = files.iter().map(PathBuf::from).filter(|p| p.exists()).collect();
        if found.len() < files.len() {
            crate::notice("Some files are gone", "They were moved or deleted after you copied them.");
        }
        if !found.is_empty() {
            match copy(hwnd, &found, &dir) {
                Ok(()) => done.extend(found.iter().filter(|p| p.parent() != Some(&dir)).filter_map(|p| p.file_name()).map(|n| dir.join(n)).filter(|p| p.exists())),
                Err(e) => crate::notice("Could not copy the files", &e.message()),
            }
        }
        crate::trace!("explorer pasted {} into {}", done.len(), dir.display());
        if !done.is_empty() {
            select(hwnd, &done, false);
        }
    });
}

fn copy(owner: HWND, files: &[PathBuf], dir: &Path) -> windows::core::Result<()> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let _ = op.SetOwnerWindow(owner);
        // A copy next to the original gets a new name, the way Ctrl+C and Ctrl+V do it.
        let here = files.iter().all(|f| f.parent() == Some(dir));
        let extra = if here { FOF_RENAMEONCOLLISION } else { FILEOPERATION_FLAGS(0) };
        op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOFX_ADDUNDORECORD | extra)?;
        let to = wide(&dir.to_string_lossy());
        let dest: IShellItem = SHCreateItemFromParsingName(PCWSTR(to.as_ptr()), None)?;
        for f in files {
            let from = wide(&f.to_string_lossy());
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(from.as_ptr()), None)?;
            op.CopyItem(&item, &dest, PCWSTR::null(), None)?;
        }
        op.PerformOperations()
    }
}

/// The same data object Explorer makes, so every drop target and the drag picture work.
fn data_object(paths: &[String]) -> Option<IDataObject> {
    let ids: Vec<Pidl> = paths.iter().filter_map(|p| Pidl::new(Path::new(p))).collect();
    if ids.is_empty() {
        return None;
    }
    let raw: Vec<*const ITEMIDLIST> = ids.iter().map(|p| p.0 as *const _).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&raw).ok()?.BindToHandler(None, &BHID_DataObject).ok() }
}

/// Drags files out of a Nonet window. Returns when the drag ends, true when something took them.
pub fn drag(hwnd: HWND, paths: &[String], allowed: DROPEFFECT) -> bool {
    let Some(data) = data_object(paths) else { return false };
    crate::trace!("drag out {} files, first {}", paths.len(), paths[0]);
    let effect = unsafe { SHDoDragDrop(Some(hwnd), &data, None, allowed) }.unwrap_or(DROPEFFECT_NONE);
    // A move inside one drive reports no effect, but the file is gone from its old place.
    effect != DROPEFFECT_NONE || paths.iter().any(|p| !Path::new(p).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_files_from_two_folders_offers_both() {
        let base = std::env::temp_dir().join(format!("nonet-drag-{}", std::process::id()));
        let paths: Vec<String> = ["a", "b"]
            .iter()
            .map(|d| {
                let dir = base.join(d);
                std::fs::create_dir_all(&dir).unwrap();
                let f = dir.join(format!("{d}.txt"));
                std::fs::write(&f, d).unwrap();
                f.to_string_lossy().into_owned()
            })
            .collect();
        unsafe {
            let _ = windows::Win32::System::Ole::OleInitialize(None);
        }
        let mut got = crate::shelf::paths_from(&data_object(&paths).expect("data object"));
        got.sort();
        assert_eq!(got, paths);
        let _ = std::fs::remove_dir_all(&base);
    }
}
