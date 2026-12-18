//! Real icons for apps, files and folders, taken from the Windows shell.

use crate::config::Kind;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, IShellItemImageFactory, SHCreateItemFromParsingName, ASSOCF_NONE, ASSOCSTR_EXECUTABLE, SIIGBF_BIGGERSIZEOK,
    SIIGBF_ICONONLY,
};

/// A square icon, top-down BGRA with premultiplied alpha.
pub struct Icon {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

impl Icon {
    /// Straight (not premultiplied) RGBA, which is what UI toolkits usually want.
    pub fn to_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.bgra.len());
        for p in self.bgra.chunks_exact(4) {
            let a = p[3] as u32;
            let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
            out.extend([un(p[2]), un(p[1]), un(p[0]), p[3]]);
        }
        out
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The program that handles a URL scheme, such as the default browser for https.
fn handler_exe(scheme: &str) -> Option<String> {
    let s = wide(scheme);
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    unsafe {
        let hr = AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, PCWSTR(s.as_ptr()), PCWSTR::null(), Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut len);
        if hr.is_err() {
            return None;
        }
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// Protocols handled by a Store app have no exe, so point at the app itself.
fn store_handler(scheme: &str) -> Option<String> {
    match scheme.to_ascii_lowercase().as_str() {
        "ms-settings" => Some("shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel".into()),
        "ms-screenclip" | "ms-screensketch" => Some("shell:AppsFolder\\Microsoft.ScreenSketch_8wekyb3d8bbwe!App".into()),
        "ms-clock" => Some("shell:AppsFolder\\Microsoft.WindowsAlarms_8wekyb3d8bbwe!App".into()),
        "ms-photos" => Some("shell:AppsFolder\\Microsoft.Windows.Photos_8wekyb3d8bbwe!App".into()),
        "ms-windows-store" => Some("shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App".into()),
        _ => None,
    }
}

/// Finds a bare program name such as notepad.exe on the search path.
fn search_path(name: &str) -> Option<String> {
    let n = wide(name);
    let mut buf = [0u16; 520];
    let len = unsafe { SearchPathW(PCWSTR::null(), PCWSTR(n.as_ptr()), w!(".exe"), Some(&mut buf), None) };
    (len > 0 && (len as usize) < buf.len()).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

/// What to ask the shell to draw for a shortcut target.
fn resolve(kind: Kind, target: &str) -> Option<String> {
    let t = target.trim().trim_matches('"');
    if t.is_empty() {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if kind == Kind::Url || lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return handler_exe("https");
    }
    if lower.starts_with("mailto:") {
        return handler_exe("mailto");
    }
    if lower.starts_with("shell:") {
        return Some(t.to_string());
    }
    if let Some((scheme, _)) = t.split_once(':') {
        // A protocol such as ms-settings:, not a drive letter.
        if scheme.len() > 1 {
            return handler_exe(scheme).or_else(|| store_handler(scheme));
        }
    }
    let expanded = expand_env(t);
    if !expanded.contains(['\\', '/']) {
        return search_path(&expanded).or(Some(expanded));
    }
    Some(expanded)
}

fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].find('%') {
            Some(j) => {
                let name = &rest[i + 1..i + 1 + j];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => out.push_str(&rest[i..i + j + 2]),
                }
                rest = &rest[i + j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// The shell icon for a shortcut target at about `size` pixels. None when there is no good icon.
pub fn load(kind: Kind, target: &str, size: u32) -> Option<Icon> {
    let path = resolve(kind, target)?;
    load_path(&path, size)
}

pub fn load_path(path: &str, size: u32) -> Option<Icon> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let p = wide(path);
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(p.as_ptr()), None).ok()?;
        // The shell can fail a request now and then when it is busy, so try a few times.
        let mut got = None;
        for attempt in 0..3 {
            if let Ok(h) = factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) {
                got = Some(h);
                break;
            }
            if attempt < 2 {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }
        let hbm = got?;
        let icon = bitmap_to_bgra(hbm);
        let _ = DeleteObject(HGDIOBJ(hbm.0));
        icon
    }
}

/// Store apps come with a square colored plate behind the glyph. When all four corners are
/// opaque, round them so the plate reads as a tile and not as a stray box.
fn round_plate(icon: &mut Icon) {
    let (w, h) = (icon.w as usize, icon.h as usize);
    if w < 16 || h < 16 {
        return;
    }
    let alpha = |x: usize, y: usize| icon.bgra[(y * w + x) * 4 + 3];
    if [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().any(|&(x, y)| alpha(x, y) < 250) {
        return;
    }
    let r = (w.min(h) as f32 * 0.2).max(3.0);
    for y in 0..h {
        for x in 0..w {
            // Distance to the rectangle shrunk by the radius: zero away from the corners.
            let dx = x as f32 + 0.5 - (x as f32 + 0.5).clamp(r, w as f32 - r);
            let dy = y as f32 + 0.5 - (y as f32 + 0.5).clamp(r, h as f32 - r);
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover < 1.0 {
                for c in 0..4 {
                    let i = (y * w + x) * 4 + c;
                    icon.bgra[i] = (icon.bgra[i] as f32 * cover) as u8;
                }
            }
        }
    }
}

unsafe fn bitmap_to_bgra(hbm: HBITMAP) -> Option<Icon> {
    let mut bm = BITMAP::default();
    if GetObjectW(HGDIOBJ(hbm.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight);
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut info = BITMAPINFO::default();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    let got = GetDIBits(dc, hbm, 0, h as u32, Some(buf.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
    let _ = DeleteDC(dc);
    ReleaseDC(None, screen);
    if got == 0 {
        return None;
    }
    // Some icons come back without alpha at all; treat an all-zero alpha channel as opaque.
    if buf.chunks_exact(4).all(|p| p[3] == 0) {
        for p in buf.chunks_exact_mut(4) {
            p[3] = 255;
        }
    }
    let mut icon = Icon { w: w as u32, h: h as u32, bgra: buf };
    round_plate(&mut icon);
    Some(icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notepad_has_an_icon() {
        let i = load(Kind::App, "notepad.exe", 32).expect("icon");
        assert!(i.w >= 16 && i.bgra.iter().any(|&b| b != 0));
    }

    #[test]
    fn folder_and_shell_paths_have_icons() {
        assert!(load(Kind::Folder, r"C:\Windows", 32).is_some());
        assert!(load(Kind::Folder, "shell:Downloads", 32).is_some());
    }

    #[test]
    fn env_vars_expand() {
        std::env::set_var("NONET_T", "x");
        assert_eq!(expand_env("%NONET_T%\\a"), "x\\a");
        assert_eq!(expand_env("100%"), "100%");
    }

    #[test]
    fn settings_protocol_gets_an_icon() {
        assert!(load(Kind::App, "ms-settings:", 64).is_some());
    }
}
