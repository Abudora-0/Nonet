//! Create: new folders and files in the folder you were just looking at, without the right click.
//! The place is the folder of the Explorer window that had focus, or the Desktop.

use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, IShellWindows, IWebBrowserApp, SHGetKnownFolderPath, ShellWindows, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

struct Item {
    title: &'static str,
    sub: &'static str,
    glyph: &'static [&'static str],
    /// Default name and extension. None for a folder.
    file: Option<(&'static str, &'static str)>,
}

const ITEMS: [Item; 4] = [
    Item { title: "Folder", sub: "A new empty folder", glyph: icons::FOLDER, file: None },
    Item { title: "Text document", sub: "An empty .txt file", glyph: icons::TEXT, file: Some(("New text document", "txt")) },
    Item { title: "Markdown file", sub: "An empty .md file", glyph: icons::NOTE, file: Some(("New note", "md")) },
    Item { title: "Folder for today", sub: "Named with today's date", glyph: icons::FOLDER, file: None },
];

thread_local! {
    static WHERE_: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
}

fn desktop() -> PathBuf {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) else { return PathBuf::from(".") };
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
    }
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

/// file:///C:/a%20b to C:\a b, file://server/share to \\server\share.
fn path_from_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let (host, path) = match rest.strip_prefix('/') {
        Some(p) => ("", p),
        None => rest.split_once('/').unwrap_or((rest, "")),
    };
    let mut bytes = Vec::new();
    let raw = path.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Some(v) = std::str::from_utf8(&raw[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(raw[i]);
        i += 1;
    }
    let decoded = String::from_utf8(bytes).ok()?.replace('/', "\\");
    Some(PathBuf::from(if host.is_empty() { decoded } else { format!("\\\\{host}\\{decoded}") }))
}

/// The folder shown by the Explorer window `hwnd`.
fn explorer_folder(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let count = windows.Count().ok()?;
        for i in 0..count {
            let Ok(item) = windows.Item(&VARIANT::from(i)) else { continue };
            let Ok(app) = item.cast::<IWebBrowserApp>() else { continue };
            if app.HWND().map(|h| h.0 as isize) != Ok(hwnd.0 as isize) {
                continue;
            }
            let url = String::from_utf16_lossy(&app.LocationURL().ok()?);
            return path_from_url(&url).filter(|p| p.is_dir());
        }
        None
    }
}

/// Where new things go for the window that had focus before the wheel opened.
pub fn target_dir(prev: HWND) -> PathBuf {
    // Lets the end-to-end test keep its files out of the real Desktop.
    if let Some(p) = std::env::var_os("NONET_CREATE_DIR") {
        return PathBuf::from(p);
    }
    if !prev.0.is_null() && class_of(prev) == "CabinetWClass" {
        if let Some(p) = explorer_folder(prev) {
            return p;
        }
    }
    desktop()
}

fn shown(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

pub fn content(query: &str) -> Content {
    if query.is_empty() {
        let dir = target_dir(crate::wheel::previous_window());
        WHERE_.with(|w| *w.borrow_mut() = dir);
    }
    let dir = WHERE_.with(|w| w.borrow().clone());
    let typed = query.trim();
    let mut rows: Vec<Row> = ITEMS
        .iter()
        .map(|it| Row {
            icon: IconSpec::Glyph(it.glyph),
            title: it.title.into(),
            sub: if typed.is_empty() || it.title == "Folder for today" { it.sub.into() } else { format!("Named \"{typed}\"") },
            right: String::new(),
            removable: false,
        })
        .collect();
    for it in custom() {
        rows.push(Row {
            icon: IconSpec::file(&it.file, false),
            title: it.name.clone(),
            sub: if typed.is_empty() { format!("A new {}", it.file) } else { format!("Named \"{}\"", with_ext(typed, &it.file)) },
            right: String::new(),
            removable: false,
        });
    }
    Content {
        title: "Create".into(),
        input: Some("Name it, or leave empty".into()),
        rows,
        footer: format!("Goes in {}. Enter creates it.", shown(&dir)),
        ..Default::default()
    }
}

/// A name that does not exist yet: "name", then "name (2)" and so on.
fn free(dir: &Path, stem: &str, ext: Option<&str>) -> PathBuf {
    let full = |n: &str| match ext {
        Some(e) => dir.join(format!("{n}.{e}")),
        None => dir.join(n),
    };
    let first = full(stem);
    if !first.exists() {
        return first;
    }
    (2..1000).map(|i| full(&format!("{stem} ({i})"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Characters Windows refuses in a name are dropped.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control()).collect::<String>().trim().trim_end_matches('.').to_string()
}

fn today() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

/// Makes the item for row `idx`. Returns the new path, or a sentence for the user.
pub fn make(idx: usize, typed: &str) -> Result<PathBuf, String> {
    let dir = WHERE_.with(|w| w.borrow().clone());
    if !dir.is_dir() {
        return Err("That folder is gone.".into());
    }
    let name = clean(typed);
    if idx >= ITEMS.len() {
        return make_custom(&dir, &custom().get(idx - ITEMS.len()).ok_or("Nothing to create.")?.clone(), &name);
    }
    let item = &ITEMS[idx];
    let path = match item.file {
        None if item.title == "Folder for today" => free(&dir, &if name.is_empty() { today() } else { format!("{} {}", today(), name) }, None),
        None => free(&dir, if name.is_empty() { "New folder" } else { &name }, None),
        Some((default, ext)) => free(&dir, if name.is_empty() { default } else { &name }, Some(ext)),
    };
    let made = match item.file {
        None => std::fs::create_dir(&path),
        Some(_) => std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ()),
    };
    made.map_err(|e| format!("Could not create it: {e}"))?;
    crate::trace!("create {}", path.display());
    Ok(path)
}

fn custom() -> Vec<nonet_core::CreateItem> {
    crate::app::with(|a| a.cfg.create_items.clone()).unwrap_or_default()
}

/// "report" plus the extension of "x.docx" gives "report.docx". A name that has an extension is kept.
fn with_ext(name: &str, default_file: &str) -> String {
    if Path::new(name).extension().is_some() {
        return name.to_string();
    }
    match Path::new(default_file).extension() {
        Some(e) => format!("{name}.{}", e.to_string_lossy()),
        None => name.to_string(),
    }
}

fn make_custom(dir: &Path, item: &nonet_core::CreateItem, typed: &str) -> Result<PathBuf, String> {
    let file = if typed.is_empty() { item.file.trim().to_string() } else { with_ext(typed, &item.file) };
    let p = Path::new(&file);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.clone());
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());
    let path = free(dir, &stem, ext.as_deref());
    let template = item.template.trim();
    if template.is_empty() {
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map(|_| ())
    } else {
        std::fs::copy(template, &path).map(|_| ())
    }
    .map_err(|e| format!("Could not create it: {e}"))?;
    crate::trace!("create {}", path.display());
    Ok(path)
}

/// Opens Explorer with the new item selected, so F2 renames it.
pub fn reveal(path: &Path) {
    if std::env::var_os("NONET_CREATE_DIR").is_some() {
        return;
    }
    crate::launch::open("explorer.exe", &format!("/select,\"{}\"", path.display()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_become_paths() {
        assert_eq!(path_from_url("file:///C:/My%20Docs/a"), Some(PathBuf::from("C:\\My Docs\\a")));
        assert_eq!(path_from_url("file://srv/share/x"), Some(PathBuf::from("\\\\srv\\share\\x")));
        assert_eq!(path_from_url("::{20D04FE0}"), None);
    }

    #[test]
    fn custom_names_get_the_extension() {
        assert_eq!(with_ext("report", "main.py"), "report.py");
        assert_eq!(with_ext("a.txt", "main.py"), "a.txt");
        assert_eq!(with_ext("x", "Makefile"), "x");
    }

    #[test]
    fn names_are_cleaned_and_unique() {
        assert_eq!(clean(" a:b*c?. "), "abc");
        let dir = std::env::temp_dir().join("nonet-create-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = free(&dir, "New folder", None);
        std::fs::create_dir(&a).unwrap();
        assert_eq!(free(&dir, "New folder", None), dir.join("New folder (2)"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
