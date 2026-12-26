//! The icons of the older Windows looks. They are read from Windows' own files while Nonet runs,
//! so none of them ship with it. Windows 11 keeps Nonet's line icons.

use crate::icon::Icon;
use crate::theme::Style;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{
    FindResourceW, LoadLibraryExW, LoadResource, LockResource, SizeofResource, LOAD_LIBRARY_AS_DATAFILE, LOAD_LIBRARY_AS_IMAGE_RESOURCE,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, HICON, LR_DEFAULTCOLOR, RT_GROUP_ICON, RT_ICON};

/// A file that comes with Windows and the id of an icon inside it.
type Source = (&'static str, u16);

/// Each icon in the looks of Windows 8 and 10, 7, XP and 95. XP borrows from 7 where Windows no
/// longer carries an XP one.
#[rustfmt::skip]
const ICONS: [(&str, [Source; 4]); 33] = [
    ("search", [("imageres.dll", 177), ("ieframe.dll", 111), ("ieframe.dll", 20802), ("mmcndmgr.dll", 30541)]),
    ("switch", [("imageres.dll", 5322), ("explorer.exe", 258), ("explorer.exe", 258), ("mmcndmgr.dll", 30577)]),
    ("clipboard", [("shell32.dll", 16763), ("ieframe.dll", 38738), ("mssvp.dll", 506), ("mmcndmgr.dll", 30538)]),
    ("screenshot", [("imageres.dll", 57), ("wpdshext.dll", 702), ("wiashext.dll", 101), ("mmcndmgr.dll", 30602)]),
    ("apps", [("imageres.dll", 5308), ("appwiz.cpl", 250), ("appwiz.cpl", 250), ("shell32.dll", 37)]),
    ("media", [("imageres.dll", 108), ("wmploc.dll", 102), ("wmploc.dll", 102), ("mmcndmgr.dll", 30571)]),
    ("shelf", [("imageres.dll", 1306), ("mmcndmgr.dll", 30601), ("mmcndmgr.dll", 30601), ("mmcndmgr.dll", 30601)]),
    ("note", [("notepad.exe", 2), ("mssvp.dll", 509), ("mssvp.dll", 509), ("mmcndmgr.dll", 30513)]),
    ("downloads", [("imageres.dll", 184), ("ieframe.dll", 113), ("ieframe.dll", 113), ("mmcndmgr.dll", 30619)]),
    ("folders", [("imageres.dll", 3), ("main.cpl", 605), ("wiashext.dll", 105), ("mmcndmgr.dll", 30519)]),
    ("voice", [("ddores.dll", 2014), ("mmres.dll", 3014), ("mmres.dll", 3014), ("wiashext.dll", 118)]),
    ("create", [("shell32.dll", 16804), ("ieframe.dll", 31062), ("fxsresm.dll", 2101), ("mmcndmgr.dll", 30520)]),
    ("usage", [("taskmgr.exe", 30651), ("mstsc.exe", 13006), ("mstsc.exe", 13006), ("mmcndmgr.dll", 30597)]),
    ("stats", [("imageres.dll", 150), ("wmploc.dll", 550), ("wmploc.dll", 550), ("compstui.dll", 64057)]),
    ("passwords", [("imageres.dll", 82), ("mstsc.exe", 13011), ("mstsc.exe", 13011), ("mmcndmgr.dll", 30502)]),
    ("customize", [("themecpl.dll", 1), ("mstsc.exe", 13009), ("mstsc.exe", 13009), ("compstui.dll", 64040)]),
    ("general", [("shell32.dll", 16826), ("dsuiext.dll", 4137), ("dsuiext.dll", 4137), ("mmcndmgr.dll", 30572)]),
    ("wheel", [("ddores.dll", 2212), ("main.cpl", 100), ("main.cpl", 100), ("mmcndmgr.dll", 30547)]),
    ("features", [("optionalfeatures.exe", 1), ("optionalfeatures.exe", 1), ("appwiz.cpl", 1002), ("mmcndmgr.dll", 30604)]),
    ("numpad", [("ddores.dll", 2210), ("main.cpl", 200), ("main.cpl", 200), ("pifmgr.dll", 14)]),
    ("appearance", [("imageres.dll", 197), ("themeui.dll", 704), ("desk.cpl", 100), ("compstui.dll", 64016)]),
    ("file", [("imageres.dll", 2), ("inetcpl.cpl", 4443), ("shell32.dll", 1), ("mmcndmgr.dll", 30518)]),
    ("text", [("imageres.dll", 102), ("ieframe.dll", 102), ("fxsresm.dll", 2128), ("pifmgr.dll", 17)]),
    ("image", [("imageres.dll", 113), ("wmploc.dll", 29531), ("wiashext.dll", 116), ("wiashext.dll", 116)]),
    ("clock", [("shell32.dll", 16752), ("ieframe.dll", 112), ("timedate.cpl", 50), ("mmcndmgr.dll", 30511)]),
    ("wifi", [("imageres.dll", 25), ("netcenter.dll", 1), ("explorer.exe", 253), ("mmcndmgr.dll", 30525)]),
    ("battery", [("ddores.dll", 2143), ("wpdshext.dll", 713), ("powercfg.cpl", 202), ("stobject.dll", 200)]),
    ("power", [("shell32.dll", 28), ("powrprof.dll", 513), ("powrprof.dll", 513), ("mmcndmgr.dll", 30595)]),
    ("disk", [("imageres.dll", 35), ("dmdskres.dll", 362), ("dmdskres.dll", 362), ("mmcndmgr.dll", 30522)]),
    ("cpu", [("imageres.dll", 34), ("perfmon.exe", 105), ("perfmon.exe", 105), ("compstui.dll", 64011)]),
    ("memory", [("ddores.dll", 2302), ("mdsched.exe", 5000), ("mdsched.exe", 5000), ("compstui.dll", 64011)]),
    ("stop", [("imageres.dll", 98), ("wmploc.dll", 29611), ("wmploc.dll", 29611), ("mmcndmgr.dll", 30558)]),
    ("undo", [("imageres.dll", 5315), ("wmploc.dll", 29655), ("wmploc.dll", 29655), ("mmcndmgr.dll", 30528)]),
];

pub fn names() -> impl Iterator<Item = &'static str> {
    ICONS.iter().map(|(name, _)| *name)
}

type Loaded = HashMap<(usize, &'static str, u32), Option<Arc<Icon>>>;

/// The icon `name` in this look, about `px` pixels a side. 95 icons come in whole multiples of
/// their own size. None on Windows 11, and where this Windows does not have the file.
pub fn render(style: Style, name: &str, px: u32) -> Option<Arc<Icon>> {
    static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);
    let look = match style {
        Style::Eleven => return None,
        Style::Ten => 0,
        Style::Seven => 1,
        Style::Xp => 2,
        Style::Classic => 3,
    };
    if px == 0 {
        return None;
    }
    let (name, sources) = ICONS.iter().find(|(n, _)| *n == name)?;
    let mut held = LOADED.lock().ok()?;
    held.get_or_insert_with(HashMap::new)
        .entry((look, *name, px))
        .or_insert_with(|| load(sources[look], px, style == Style::Classic).map(Arc::new))
        .clone()
}

/// One size of an icon, as its group lists it.
struct Picture {
    side: u32,
    bits: u16,
    id: u16,
}

/// A group is a 6 byte header and then 14 bytes per picture. A width of 0 means 256.
fn pictures(group: &[u8]) -> impl Iterator<Item = Picture> + '_ {
    group.get(6..).unwrap_or_default().chunks_exact(14).map(|e| Picture {
        side: if e[0] == 0 { 256 } else { e[0] as u32 },
        bits: u16::from_le_bytes([e[6], e[7]]),
        id: u16::from_le_bytes([e[12], e[13]]),
    })
}

fn best(group: &[u8], px: u32, pixel_art: bool) -> Option<Picture> {
    if pixel_art {
        let want = if px < 24 { 16 } else { 32 };
        // The 16 color drawing, not a smoothed one added later.
        pictures(group).min_by_key(|p| (p.side.abs_diff(want), p.bits < 4, p.bits))
    } else {
        // The smallest that is big enough, else the biggest, in the most colors.
        pictures(group).min_by_key(|p| (p.side < px, p.side.abs_diff(px), u16::MAX - p.bits))
    }
}

fn load((file, id): Source, px: u32, pixel_art: bool) -> Option<Icon> {
    let windows = std::env::var("SystemRoot").ok()?;
    let path = [format!("{windows}\\System32\\{file}"), format!("{windows}\\{file}")].into_iter().find(|p| std::path::Path::new(p).exists())?;
    unsafe {
        let module = LoadLibraryExW(&HSTRING::from(path), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok()?;
        let icon = (|| {
            let picture = best(resource(module, RT_GROUP_ICON, id)?, px, pixel_art)?;
            let data = resource(module, RT_ICON, picture.id)?;
            let side = picture.side as i32;
            let handle = CreateIconFromResourceEx(data, true, 0x0003_0000, side, side, LR_DEFAULTCOLOR).ok()?;
            // Pixel art only stays sharp at whole multiples of its size.
            let out = if pixel_art { picture.side * ((px + picture.side / 4) / picture.side).max(1) } else { px };
            let icon = scaled(handle, out, pixel_art);
            let _ = DestroyIcon(handle);
            icon
        })();
        let _ = FreeLibrary(module);
        icon
    }
}

/// The bytes of a resource, valid while the module is loaded.
unsafe fn resource<'a>(module: HMODULE, kind: PCWSTR, id: u16) -> Option<&'a [u8]> {
    let found = FindResourceW(Some(module), PCWSTR(id as usize as *const u16), kind);
    if found.is_invalid() {
        return None;
    }
    let size = SizeofResource(Some(module), found) as usize;
    let data = LockResource(LoadResource(Some(module), found).ok()?) as *const u8;
    (!data.is_null()).then(|| std::slice::from_raw_parts(data, size))
}

unsafe fn scaled(icon: HICON, side: u32, pixel_art: bool) -> Option<Icon> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let premultiplied = wic.CreateFormatConverter().ok()?;
    let source = wic.CreateBitmapFromHICON(icon).ok()?;
    premultiplied.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let scaler = wic.CreateBitmapScaler().ok()?;
    let how = if pixel_art { WICBitmapInterpolationModeNearestNeighbor } else { WICBitmapInterpolationModeHighQualityCubic };
    scaler.Initialize(&premultiplied, side, side, how).ok()?;
    let mut bgra = vec![0u8; (side * side * 4) as usize];
    scaler.CopyPixels(std::ptr::null(), side * 4, &mut bgra).ok()?;
    Some(Icon { w: side, h: side, bgra })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Windows 11 has every file and icon in the table.
    #[test]
    fn every_icon_loads_in_every_older_look() {
        let mut missing = Vec::new();
        for style in [Style::Ten, Style::Seven, Style::Xp, Style::Classic] {
            for name in names() {
                match render(style, name, 32) {
                    Some(i) => {
                        let (seen, solid) = (i.bgra.chunks_exact(4).filter(|p| p[3] > 100).count(), i.bgra.chunks_exact(4).filter(|p| p[3] == 255).count());
                        if seen < 60 {
                            missing.push(format!("{style:?} {name}: {seen} seen, {solid} solid"));
                        }
                    }
                    None => missing.push(format!("{style:?} {name}")),
                }
            }
        }
        assert!(missing.is_empty(), "{missing:?}");
        assert!(render(Style::Eleven, "search", 32).is_none());
    }

    #[test]
    fn classic_icons_keep_their_own_pixels() {
        let i = render(Style::Classic, "folders", 28).unwrap();
        assert_eq!(i.w, 32);
        assert!(i.bgra.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
        assert_eq!(render(Style::Classic, "folders", 56).unwrap().w, 64);
    }
}
