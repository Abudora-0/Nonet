//! The Shelf: a temporary holding area that keeps references to files, never copies. Files are
//! dropped onto the Shelf slice (even while another drag is in progress) or onto the panel, and
//! can be dragged out of the panel again.

use crate::panel::{Content, IconSpec, Row};
use nonet_core::Config;
use std::cell::RefCell;
use std::path::Path;
use windows::core::{implement, Ref, Result};
use windows::Win32::Foundation::{HWND, POINTL, S_OK};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

const CF_HDROP: u16 = 15;

thread_local! {
    static ITEMS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub fn load(cfg: &Config) {
    if !cfg.shelf.keep_between_runs {
        return;
    }
    let text = std::fs::read_to_string(nonet_core::paths::shelf_file()).unwrap_or_default();
    ITEMS.with(|i| *i.borrow_mut() = text.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect());
}

fn save(keep: bool) {
    let path = nonet_core::paths::shelf_file();
    if !keep {
        let _ = std::fs::remove_file(path);
        return;
    }
    let text = ITEMS.with(|i| i.borrow().join("\n"));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

fn keep() -> bool {
    crate::app::with(|a| a.cfg.shelf.keep_between_runs).unwrap_or(false)
}

pub fn add(paths: Vec<String>) {
    let n = ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        for p in paths {
            if !i.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                i.push(p);
            }
        }
        i.len()
    });
    crate::trace!("shelf added, {} items", n);
    save(keep());
    crate::panel::refresh_open();
}

pub fn remove(rows: &[usize]) {
    ITEMS.with(|i| {
        let mut n = 0;
        i.borrow_mut().retain(|_| {
            n += 1;
            !rows.contains(&(n - 1))
        });
    });
    save(keep());
    crate::panel::refresh_open();
}

pub fn item(idx: usize) -> Option<String> {
    ITEMS.with(|i| i.borrow().get(idx).cloned())
}

pub fn content(_cfg: &Config) -> Content {
    let rows: Vec<Row> = ITEMS.with(|i| {
        i.borrow()
            .iter()
            .map(|p| {
                let path = Path::new(p);
                let missing = !path.exists();
                Row {
                    icon: IconSpec::file(p, path.is_dir()),
                    title: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone()),
                    sub: if missing { "Missing, it was moved or deleted".into() } else { path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default() },
                    right: String::new(),
                    removable: true,
                }
            })
            .collect()
    });
    Content {
        title: "Shelf".into(),
        meta: format!("{} items", rows.len()),
        rows,
        empty: (
            "The shelf is empty".into(),
            "Drag files here or onto the Shelf slice. They stay as references, nothing is copied.".into(),
        ),
        footer: "Click opens. Drag it into any folder. Ctrl+click picks several.".into(),
        ..Default::default()
    }
}

pub fn paths_from(data: &IDataObject) -> Vec<String> {
    let fmt = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let mut out = Vec::new();
    unsafe {
        let Ok(mut medium) = data.GetData(&fmt) else { return out };
        let drop = HDROP(medium.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, i, Some(&mut buf));
            out.push(String::from_utf16_lossy(&buf[..len]));
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}

fn has_files(data: &IDataObject) -> bool {
    let fmt = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    unsafe { data.QueryGetData(&fmt) == S_OK }
}

/// Where a drop is accepted: anywhere on the panel, or over the Shelf slice of the wheel.
#[derive(Clone, Copy)]
pub enum Area {
    Wheel,
    Panel,
}

#[implement(IDropTarget)]
struct Target {
    area: Area,
    files: std::sync::atomic::AtomicBool,
}

impl Target_Impl {
    fn effect(&self, pt: &POINTL) -> DROPEFFECT {
        let ok = self.files.load(std::sync::atomic::Ordering::Relaxed)
            && match self.area {
                Area::Panel => true,
                Area::Wheel => crate::wheel::is_shelf_at(pt.x, pt.y),
            };
        if ok {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, pdataobj: Ref<'_, IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.files.store(pdataobj.as_ref().map(has_files).unwrap_or(false), std::sync::atomic::Ordering::Relaxed);
        crate::trace!("shelf drag enter, files={}", self.files.load(std::sync::atomic::Ordering::Relaxed));
        unsafe { *effect = self.effect(pt) };
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { *effect = self.effect(pt) };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        Ok(())
    }

    fn Drop(&self, pdataobj: Ref<'_, IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let e = self.effect(pt);
        crate::trace!("shelf drop, effect {}", e.0);
        if e != DROPEFFECT_NONE {
            if let Some(d) = pdataobj.as_ref() {
                add(paths_from(d));
            }
        }
        unsafe { *effect = e };
        Ok(())
    }
}

/// Makes a window accept file drops for the Shelf.
pub fn register_target(hwnd: HWND, area: Area) {
    let t: IDropTarget = Target { area, files: std::sync::atomic::AtomicBool::new(false) }.into();
    unsafe {
        let _ = RegisterDragDrop(hwnd, &t);
    }
}

pub fn revoke_target(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
