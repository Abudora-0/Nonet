//! The Shelf: a temporary holding area that keeps references to files, never copies. Files are
//! dropped onto the Shelf slice (even while another drag is in progress) or onto the panel, and
//! can be dragged out of the panel again.

use crate::panel::{Content, IconSpec, Row};
use nonet_core::Config;
use std::cell::RefCell;
use std::path::Path;
use windows::core::{implement, Ref, Result, BOOL, HRESULT};
use windows::Win32::Foundation::{
    DATA_S_SAMEFORMATETC, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC, E_NOTIMPL, HWND, OLE_E_ADVISENOTSUPPORTED, POINTL,
    S_OK,
};
use windows::Win32::System::Com::{IDataObject_Impl,
    IAdviseSink, IDataObject, IEnumFORMATETC, IEnumSTATDATA, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateStdEnumFmtEtc, HDROP};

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

pub fn remove(idx: usize) {
    ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        if idx < i.len() {
            i.remove(idx);
        }
    });
    save(keep());
    crate::panel::refresh_open();
}

pub fn clear() {
    ITEMS.with(|i| i.borrow_mut().clear());
    save(keep());
}

pub fn item(idx: usize) -> Option<String> {
    ITEMS.with(|i| i.borrow().get(idx).cloned())
}

pub fn open(idx: usize) {
    if let Some(p) = item(idx) {
        if !crate::launch::open(&p, "") {
            crate::trace!("shelf could not open {p}");
        }
    }
}

pub fn content(_cfg: &Config) -> Content {
    let rows: Vec<Row> = ITEMS.with(|i| {
        i.borrow()
            .iter()
            .map(|p| {
                let path = Path::new(p);
                let missing = !path.exists();
                Row {
                    icon: IconSpec::Glyph(if path.is_dir() { crate::icons::FOLDER } else { crate::icons::FILE }),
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
        footer: "Click opens. Drag a row out to drop the file somewhere else.".into(),
        ..Default::default()
    }
}

fn paths_from(data: &IDataObject) -> Vec<String> {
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
                Area::Wheel => crate::wheel::slice_at_screen(pt.x, pt.y) == 6,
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

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & 1 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// A data object that offers one file list as CF_HDROP, which every drop target understands.
#[implement(IDataObject)]
struct Files {
    paths: Vec<String>,
}

impl Files_Impl {
    fn format() -> FORMATETC {
        FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
    }
}

impl IDataObject_Impl for Files_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
        let f = unsafe { &*format };
        if f.cfFormat != CF_HDROP || f.tymed & TYMED_HGLOBAL.0 as u32 == 0 {
            return Err(DV_E_FORMATETC.into());
        }
        // DROPFILES header (20 bytes, wide characters), then the paths, double null terminated.
        let mut b = vec![0u8; 20];
        b[0] = 20;
        b[16] = 1;
        for p in &self.paths {
            b.extend(p.encode_utf16().flat_map(|u| u.to_le_bytes()));
            b.extend([0, 0]);
        }
        b.extend([0, 0]);
        unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE, b.len())?;
            let ptr = GlobalLock(g) as *mut u8;
            std::ptr::copy_nonoverlapping(b.as_ptr(), ptr, b.len());
            let _ = GlobalUnlock(g);
            Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, pUnkForRelease: std::mem::ManuallyDrop::new(None) })
        }
    }

    fn GetDataHere(&self, _format: *const FORMATETC, _medium: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        let f = unsafe { &*format };
        if f.cfFormat == CF_HDROP && f.tymed & TYMED_HGLOBAL.0 as u32 != 0 {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(&self, _in: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        unsafe { (*out).ptd = std::ptr::null_mut() };
        DATA_S_SAMEFORMATETC
    }

    fn SetData(&self, _format: *const FORMATETC, _medium: *const STGMEDIUM, _release: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let f = [Files_Impl::format()];
        unsafe { SHCreateStdEnumFmtEtc(&f) }
    }

    fn DAdvise(&self, _format: *const FORMATETC, _flags: u32, _sink: Ref<'_, IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _connection: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// Starts dragging a shelved file out. Returns when the drag ends.
pub fn drag_out(idx: usize) {
    let Some(path) = item(idx) else { return };
    let data: IDataObject = Files { paths: vec![path.clone()] }.into();
    let source: IDropSource = Source.into();
    let mut effect = DROPEFFECT_NONE;
    crate::trace!("shelf drag out {path}");
    unsafe {
        let _ = DoDragDrop(&data, &source, DROPEFFECT_COPY | DROPEFFECT_LINK, &mut effect);
    }
}
