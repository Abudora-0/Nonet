//! Changing the icon of folders and shortcuts, with a way back. Every original icon is written
//! down before the first change, so Restore works even after a restart.

use crate::icon;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ, STGM_READWRITE};
use windows::Win32::UI::Shell::*;

pub struct Color {
    pub id: &'static str,
    pub name: &'static str,
    pub rgb: u32,
}

/// The wheel leaves the path of a chosen item here for the Icons page to pick up.
pub const WANTED_ITEM: &str = "customize.txt";

pub const COLORS: [Color; 10] = [
    Color { id: "red", name: "Red", rgb: 0xE5484D },
    Color { id: "orange", name: "Orange", rgb: 0xF2762E },
    Color { id: "green", name: "Green", rgb: 0x3FA65A },
    Color { id: "teal", name: "Teal", rgb: 0x17A398 },
    Color { id: "blue", name: "Blue", rgb: 0x3B82F6 },
    Color { id: "navy", name: "Navy", rgb: 0x3A4FA3 },
    Color { id: "purple", name: "Purple", rgb: 0x8B5CF6 },
    Color { id: "pink", name: "Pink", rgb: 0xE255A1 },
    Color { id: "brown", name: "Brown", rgb: 0x9A6B4B },
    Color { id: "gray", name: "Gray", rgb: 0x8A9099 },
];

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())])
}

pub fn icons_dir() -> PathBuf {
    crate::paths::data_dir().join("icons")
}

// Pictures

/// A square picture with straight alpha, top-down RGBA.
#[derive(Clone)]
pub struct Picture {
    pub size: u32,
    pub rgba: Vec<u8>,
}

const FULL: u32 = 256;

/// Fits any size into a 256 square and keeps the proportions.
fn square(w: u32, h: u32, rgba: &[u8]) -> Picture {
    let side = w.max(h) as f32;
    let (ox, oy) = ((side - w as f32) / 2.0, (side - h as f32) / 2.0);
    let step = side / FULL as f32;
    let mut out = vec![0u8; (FULL * FULL * 4) as usize];
    let at = |x: i64, y: i64| -> [f32; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0.0; 4];
        }
        let i = ((y as u32 * w + x as u32) * 4) as usize;
        let a = rgba[i + 3] as f32 / 255.0;
        [rgba[i] as f32 * a, rgba[i + 1] as f32 * a, rgba[i + 2] as f32 * a, a]
    };
    // Shrinking averages the pixels under each new one. Growing blends the four nearest.
    let n = (step.ceil() as usize).clamp(2, 8);
    for y in 0..FULL {
        for x in 0..FULL {
            let mut sum = [0f32; 4];
            for sy in 0..n {
                for sx in 0..n {
                    let fx = (x as f32 + (sx as f32 + 0.5) / n as f32) * step - ox - 0.5;
                    let fy = (y as f32 + (sy as f32 + 0.5) / n as f32) * step - oy - 0.5;
                    let (x0, y0) = (fx.floor(), fy.floor());
                    let (dx, dy) = (fx - x0, fy - y0);
                    for (px, py, k) in [(0, 0, (1.0 - dx) * (1.0 - dy)), (1, 0, dx * (1.0 - dy)), (0, 1, (1.0 - dx) * dy), (1, 1, dx * dy)] {
                        let c = at(x0 as i64 + px, y0 as i64 + py);
                        for i in 0..4 {
                            sum[i] += c[i] * k;
                        }
                    }
                }
            }
            put(&mut out, FULL, x, y, sum, (n * n) as f32);
        }
    }
    Picture { size: FULL, rgba: out }
}

/// Writes a premultiplied sum of `count` samples as a straight alpha pixel.
fn put(out: &mut [u8], size: u32, x: u32, y: u32, sum: [f32; 4], count: f32) {
    let i = ((y * size + x) * 4) as usize;
    if sum[3] > 0.001 {
        for c in 0..3 {
            out[i + c] = (sum[c] / sum[3]).round().clamp(0.0, 255.0) as u8;
        }
        out[i + 3] = (sum[3] / count * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

impl Picture {
    /// Any straight alpha RGBA picture, fitted into the square icons are made from.
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Picture> {
        (w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize).then(|| square(w, h, rgba))
    }

    /// Draws `top` over this picture, scaled to `side` pixels with its corner at (x, y).
    fn lay(&mut self, top: &Picture, x: u32, y: u32, side: u32) {
        let top = top.shrink(side);
        for ty in 0..side.min(self.size.saturating_sub(y)) {
            for tx in 0..side.min(self.size.saturating_sub(x)) {
                let from = ((ty * side + tx) * 4) as usize;
                let to = (((y + ty) * self.size + x + tx) * 4) as usize;
                let (a, under) = (top.rgba[from + 3] as f32 / 255.0, self.rgba[to + 3] as f32 / 255.0);
                let out = a + under * (1.0 - a);
                if out <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    let mixed = top.rgba[from + c] as f32 * a + self.rgba[to + c] as f32 * under * (1.0 - a);
                    self.rgba[to + c] = (mixed / out).round().clamp(0.0, 255.0) as u8;
                }
                self.rgba[to + 3] = (out * 255.0).round() as u8;
            }
        }
    }

    /// The picture scaled down to `size` pixels a side.
    pub fn shrink(&self, size: u32) -> Picture {
        if size == self.size {
            return self.clone();
        }
        let mut out = vec![0u8; (size * size * 4) as usize];
        let k = self.size as f32 / size as f32;
        for y in 0..size {
            for x in 0..size {
                let mut sum = [0f32; 4];
                let mut area = 0.0;
                let (x0, x1, y0, y1) = (x as f32 * k, (x + 1) as f32 * k, y as f32 * k, (y + 1) as f32 * k);
                for sy in y0 as u32..(y1.ceil() as u32).min(self.size) {
                    for sx in x0 as u32..(x1.ceil() as u32).min(self.size) {
                        let cover = ((sx as f32 + 1.0).min(x1) - (sx as f32).max(x0)) * ((sy as f32 + 1.0).min(y1) - (sy as f32).max(y0));
                        let i = ((sy * self.size + sx) * 4) as usize;
                        let a = self.rgba[i + 3] as f32 / 255.0 * cover;
                        for c in 0..3 {
                            sum[c] += self.rgba[i + c] as f32 * a;
                        }
                        sum[3] += a;
                        area += cover;
                    }
                }
                put(&mut out, size, x, y, sum, area);
            }
        }
        Picture { size, rgba: out }
    }

    /// Recolors the picture and keeps its light and shade. Works best on one-color art like folders.
    pub fn tint(&self, rgb: u32) -> Picture {
        let (th, ts, tl) = hsl([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]);
        // The usual lightness of the picture maps to the lightness of the wanted color.
        let (mut sum, mut n) = (0.0, 0.0);
        for p in self.rgba.chunks_exact(4).filter(|p| p[3] > 200) {
            sum += hsl([p[0], p[1], p[2]]).2;
            n += 1.0;
        }
        let mean = if n > 0.0 { sum / n } else { 0.5 };
        let mut rgba = self.rgba.clone();
        for p in rgba.chunks_exact_mut(4) {
            let l = hsl([p[0], p[1], p[2]]).2;
            let new = from_hsl(th, ts, (tl + (l - mean) * 0.9).clamp(0.04, 0.96));
            p[..3].copy_from_slice(&new);
        }
        Picture { size: self.size, rgba }
    }

    /// A Windows icon file with every size the shell asks for.
    pub fn to_ico(&self) -> Vec<u8> {
        const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
        let mut head = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
        let mut body = Vec::new();
        for s in SIZES {
            let p = self.shrink(s);
            let mask = s.div_ceil(32) * 4 * s;
            let len = 40 + s * s * 4 + mask;
            head.extend([s as u8, s as u8, 0, 0, 1, 0, 32, 0]);
            head.extend(len.to_le_bytes());
            head.extend((6 + 16 * SIZES.len() as u32 + body.len() as u32).to_le_bytes());
            body.extend(40u32.to_le_bytes());
            body.extend((s as i32).to_le_bytes());
            body.extend((s as i32 * 2).to_le_bytes());
            body.extend([1, 0, 32, 0]);
            body.extend([0u8; 24]);
            for y in (0..s).rev() {
                for x in 0..s {
                    let i = ((y * s + x) * 4) as usize;
                    body.extend([p.rgba[i + 2], p.rgba[i + 1], p.rgba[i], p.rgba[i + 3]]);
                }
            }
            body.extend(vec![0u8; mask as usize]);
        }
        head.extend(body);
        head
    }
}

fn hsl(c: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = c.map(|v| v as f32 / 255.0);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let h = if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|v| ((v + l - c / 2.0) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Reads a picture file, or the icon of a program, shortcut or .ico file.
pub fn read_picture(path: &str) -> Option<Picture> {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "ico" | "exe" | "dll" | "lnk") {
        let i = icon::load_path(path, FULL)?;
        return Some(square(i.w, i.h, &i.to_rgba()));
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let p = wide(path);
        let dec = wic.CreateDecoderFromFilename(PCWSTR(p.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &dec.GetFrame(0).ok()?).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h).ok()?;
        // Big photos are scaled down by Windows first, to keep memory small.
        let k = (1024.0 / w.max(h) as f32).min(1.0);
        let (nw, nh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&src, nw, nh, WICBitmapInterpolationModeFant).ok()?;
        let mut px = vec![0u8; (nw * nh * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), nw * 4, &mut px).ok()?;
        Some(square(nw, nh, &px))
    }
}

fn write_ico(name: &str, p: &Picture) -> Result<PathBuf, String> {
    let dir = icons_dir();
    let path = dir.join(format!("{name}.ico"));
    std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, p.to_ico())).map_err(|e| format!("Could not write the icon: {e}"))?;
    Ok(path)
}

/// A name that changes with the content, because Windows caches icons by file name.
fn hashed(prefix: &str, p: &Picture) -> String {
    let h = p.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{prefix}-{h:016x}")
}

/// The plain Windows folder icon.
fn windows_folder() -> Option<Picture> {
    let dir = icons_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let i = icon::load_path(&dir.to_string_lossy(), FULL)?;
    Some(square(i.w, i.h, &i.to_rgba()))
}

/// The Windows folder icon in one of the colors.
pub fn folder_picture(rgb: u32) -> Option<Picture> {
    Some(windows_folder()?.tint(rgb))
}

/// The Windows folder with a symbol on its front.
pub fn folder_with(symbol: &Picture, color: Option<u32>) -> Option<Picture> {
    let mut folder = windows_folder()?;
    if let Some(rgb) = color {
        folder = folder.tint(rgb);
    }
    // The front flap sits a little below the middle.
    let side = FULL * 44 / 100;
    folder.lay(symbol, (FULL - side) / 2, FULL * 36 / 100, side);
    Some(folder)
}

/// Gives a folder or a shortcut a picture that is already in memory.
pub fn use_picture(path: &Path, p: &Picture) -> Result<(), String> {
    if path.is_dir() {
        set_folder(path, &write_ico(&hashed("library", p), p)?)
    } else {
        set_link(path, "library", p)
    }
}

// Backups

#[derive(Clone, Serialize, Deserialize)]
struct Backup {
    path: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    index: i32,
}

#[derive(Default, Serialize, Deserialize)]
struct Backups {
    #[serde(default)]
    item: Vec<Backup>,
}

fn backup_file() -> PathBuf {
    crate::paths::data_dir().join("icon-backups.toml")
}

fn backups() -> Backups {
    std::fs::read_to_string(backup_file()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

fn store(b: &Backups) -> Result<(), String> {
    let path = backup_file();
    let tmp = path.with_extension("tmp");
    let _ = std::fs::create_dir_all(crate::paths::data_dir());
    let text = toml::to_string(b).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Could not save the original icon, so nothing was changed: {e}"))
}

fn same(a: &str, b: &Path) -> bool {
    a.eq_ignore_ascii_case(&b.to_string_lossy())
}

/// True when Nonet changed this folder or shortcut.
pub fn is_changed(path: &Path) -> bool {
    backups().item.iter().any(|b| same(&b.path, path))
}

fn remember(path: &Path, original: (String, i32)) -> Result<(), String> {
    let mut b = backups();
    if b.item.iter().any(|x| same(&x.path, path)) {
        return Ok(());
    }
    b.item.push(Backup { path: path.to_string_lossy().into_owned(), icon: original.0, index: original.1 });
    store(&b)
}

/// Puts the original icon of a folder or shortcut back.
pub fn restore(path: &Path) -> Result<(), String> {
    let mut b = backups();
    let old = b.item.iter().find(|x| same(&x.path, path)).cloned();
    let (icon, index) = old.map(|o| (o.icon, o.index)).unwrap_or_default();
    if path.is_dir() {
        write_folder_icon(path, &icon, index)?;
    } else {
        write_link_icon(path, &icon, index)?;
    }
    b.item.retain(|x| !same(&x.path, path));
    store(&b)
}

// Folders

fn notify(path: &Path) {
    let p = wide(&path.to_string_lossy());
    unsafe {
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW | SHCNF_FLUSH, Some(p.as_ptr() as *const _), None);
        if let Some(parent) = path.parent() {
            let d = wide(&parent.to_string_lossy());
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW, Some(d.as_ptr() as *const _), None);
        }
    }
}

fn read_folder_icon(dir: &Path) -> (String, i32) {
    let p = wide(&dir.to_string_lossy());
    let mut buf = [0u16; 520];
    let mut s = SHFOLDERCUSTOMSETTINGS { dwSize: size_of::<SHFOLDERCUSTOMSETTINGS>() as u32, dwMask: FCSM_ICONFILE, pszIconFile: PWSTR(buf.as_mut_ptr()), cchIconFile: buf.len() as u32, ..Default::default() };
    match unsafe { SHGetSetFolderCustomSettings(&mut s, PCWSTR(p.as_ptr()), FCS_READ) } {
        Ok(()) => (from_wide(&buf), s.iIconIndex),
        Err(_) => Default::default(),
    }
}

/// Writes the icon into the folder's desktop.ini. An empty name takes it out again.
fn write_folder_icon(dir: &Path, icon: &str, index: i32) -> Result<(), String> {
    let p = wide(&dir.to_string_lossy());
    let mut i = wide(icon);
    let mut s = SHFOLDERCUSTOMSETTINGS { dwSize: size_of::<SHFOLDERCUSTOMSETTINGS>() as u32, dwMask: FCSM_ICONFILE, iIconIndex: index, ..Default::default() };
    if !icon.is_empty() {
        s.pszIconFile = PWSTR(i.as_mut_ptr());
    }
    unsafe { SHGetSetFolderCustomSettings(&mut s, PCWSTR(p.as_ptr()), FCS_FORCEWRITE) }.map_err(|_| "Windows did not let Nonet change this folder.".to_string())?;
    notify(dir);
    Ok(())
}

fn set_folder(dir: &Path, ico: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err("That folder is gone.".into());
    }
    remember(dir, read_folder_icon(dir))?;
    write_folder_icon(dir, &ico.to_string_lossy(), 0)
}

pub fn color_folder(dir: &Path, c: &Color) -> Result<(), String> {
    let ico = icons_dir().join(format!("folder-{}.ico", c.id));
    if !ico.is_file() {
        let p = folder_picture(c.rgb).ok_or("Could not draw the folder icon.")?;
        write_ico(&format!("folder-{}", c.id), &p)?;
    }
    set_folder(dir, &ico)
}

pub fn picture_folder(dir: &Path, picture: &str) -> Result<(), String> {
    let p = read_picture(picture).ok_or("That file is not a picture Nonet can read.")?;
    set_folder(dir, &write_ico(&hashed("picture", &p), &p)?)
}

// Shortcuts

fn open_link(path: &Path, write: bool) -> Option<(IShellLinkW, IPersistFile)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        let p = wide(&path.to_string_lossy());
        file.Load(PCWSTR(p.as_ptr()), if write { STGM_READWRITE } else { STGM_READ }).ok()?;
        Some((link, file))
    }
}

fn read_link_icon(path: &Path) -> Option<(String, i32)> {
    let (link, _) = open_link(path, false)?;
    let mut buf = [0u16; 520];
    let mut index = 0;
    unsafe { link.GetIconLocation(&mut buf, &mut index).ok()? };
    Some((from_wide(&buf), index))
}

fn write_link_icon(path: &Path, icon: &str, index: i32) -> Result<(), String> {
    let denied = || "Windows did not let Nonet change this shortcut.".to_string();
    let (link, file) = open_link(path, true).ok_or_else(denied)?;
    let (i, p) = (wide(icon), wide(&path.to_string_lossy()));
    unsafe {
        link.SetIconLocation(PCWSTR(i.as_ptr()), index).map_err(|_| denied())?;
        file.Save(PCWSTR(p.as_ptr()), true).map_err(|_| denied())?;
        notify(path);
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

fn set_link(path: &Path, prefix: &str, p: &Picture) -> Result<(), String> {
    let original = read_link_icon(path).ok_or("Could not read that shortcut.")?;
    let ico = write_ico(&hashed(prefix, p), p)?;
    remember(path, original)?;
    write_link_icon(path, &ico.to_string_lossy(), 0)
}

pub fn picture_link(path: &Path, picture: &str) -> Result<(), String> {
    set_link(path, "picture", &read_picture(picture).ok_or("That file is not a picture Nonet can read.")?)
}

/// Recolors the app's own icon. Always starts from the original, so colors do not pile up.
pub fn color_link(path: &Path, c: &Color) -> Result<(), String> {
    if is_changed(path) {
        restore(path)?;
    }
    let p = read_picture(&path.to_string_lossy()).ok_or("Could not read the icon of that app.")?;
    set_link(path, "app", &p.tint(c.rgb))
}

pub struct Link {
    pub name: String,
    pub path: PathBuf,
}

fn links_in(dir: &Path) -> Vec<Link> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<Link> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .map(|p| Link { name: p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), path: p })
        .collect();
    v.sort_by_key(|l| l.name.to_lowercase());
    v
}

/// The apps pinned to the taskbar that use a normal shortcut.
pub fn taskbar_links() -> Vec<Link> {
    // NONET_PINS_DIR lets a test work on copies.
    if let Some(d) = std::env::var_os("NONET_PINS_DIR") {
        return links_in(Path::new(&d));
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    links_in(&base.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"))
}

pub fn desktop_links() -> Vec<Link> {
    let dir = unsafe {
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) else { return Vec::new() };
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s
    };
    links_in(Path::new(&dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(c: [u8; 4]) -> Picture {
        square(40, 20, &c.repeat(800))
    }

    #[test]
    fn pictures_are_centered_in_a_square() {
        let p = flat([10, 20, 30, 255]);
        let at = |x: usize, y: usize| p.rgba[(y * 256 + x) * 4 + 3];
        assert_eq!((at(128, 5), at(128, 128), at(3, 128)), (0, 255, 255));
        assert_eq!(p.rgba[(128 * 256 + 128) * 4..][..3], [10, 20, 30]);
    }

    #[test]
    fn a_symbol_is_laid_over_the_picture_under_it() {
        let mut p = flat([200, 0, 0, 255]);
        p.lay(&flat([0, 200, 0, 255]), 100, 100, 56);
        let at = |x: usize, y: usize| p.rgba[(y * 256 + x) * 4..][..3].to_vec();
        assert_eq!(at(128, 128), [0, 200, 0]);
        assert_eq!(at(90, 128), [200, 0, 0]);
    }

    #[test]
    fn ico_has_every_size() {
        let b = flat([1, 2, 3, 255]).to_ico();
        assert_eq!(b[..6], [0, 0, 1, 0, 8, 0]);
        let last = 6 + 16 * 7;
        let len = u32::from_le_bytes(b[last + 8..last + 12].try_into().unwrap());
        let at = u32::from_le_bytes(b[last + 12..last + 16].try_into().unwrap());
        assert_eq!((len + at) as usize, b.len());
    }

    #[test]
    fn tint_moves_the_hue() {
        let p = flat([240, 200, 80, 255]).tint(0x3B82F6);
        let c = &p.rgba[(128 * 256 + 128) * 4..][..3];
        assert!(c[2] > c[0] && c[2] > 200, "{c:?}");
        let back = from_hsl(217.0, 0.9, 0.6);
        let (h, s, l) = hsl(back);
        assert!((h - 217.0).abs() < 1.5 && (s - 0.9).abs() < 0.02 && (l - 0.6).abs() < 0.01);
    }

    /// Works on a scratch folder and shortcut, with its own data folder.
    #[test]
    #[ignore = "changes APPDATA for the process"]
    fn folder_and_shortcut_change_and_come_back() {
        let work = std::env::temp_dir().join(format!("nonet-customize-{}", std::process::id()));
        std::fs::create_dir_all(work.join("data")).unwrap();
        std::env::set_var("APPDATA", work.join("data"));
        let dir = work.join("My folder");
        std::fs::create_dir_all(&dir).unwrap();
        color_folder(&dir, &COLORS[4]).unwrap();
        assert!(read_folder_icon(&dir).0.ends_with("folder-blue.ico"), "{:?}", read_folder_icon(&dir));
        color_folder(&dir, &COLORS[0]).unwrap();
        assert!(is_changed(&dir));
        restore(&dir).unwrap();
        assert_eq!(read_folder_icon(&dir).0, "");
        assert!(!is_changed(&dir));

        let link = work.join("Notepad.lnk");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let t = wide(r"C:\Windows\notepad.exe");
            l.SetPath(PCWSTR(t.as_ptr())).unwrap();
            l.SetIconLocation(PCWSTR(t.as_ptr()), 0).unwrap();
            let p = wide(&link.to_string_lossy());
            l.cast::<IPersistFile>().unwrap().Save(PCWSTR(p.as_ptr()), true).unwrap();
        }
        let before = read_link_icon(&link).unwrap();
        color_link(&link, &COLORS[6]).unwrap();
        color_link(&link, &COLORS[2]).unwrap();
        assert!(read_link_icon(&link).unwrap().0.contains("app-"));
        restore(&link).unwrap();
        assert_eq!(read_link_icon(&link).unwrap(), before);
        let _ = std::fs::remove_dir_all(&work);
    }
}
