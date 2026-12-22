//! Create: new folders and files in the folder you were just looking at, without the right click.
//! The place is the Explorer window you are working in, or the Desktop.

use crate::explorer;
use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use nonet_core::{templates, CreateItem};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// Where new things go, and the window that shows that folder.
#[derive(Clone, Default)]
struct Place {
    dir: PathBuf,
    window: isize,
}

#[derive(Clone)]
enum What {
    Folder,
    Today,
    /// Default name and extension of an empty file.
    Empty(&'static str, &'static str),
    /// The typed text is a whole file name, such as main.py.
    Typed(String),
    Custom(CreateItem),
}

thread_local! {
    static PLACE: RefCell<Place> = RefCell::new(Place::default());
    static ROWS: RefCell<Vec<What>> = const { RefCell::new(Vec::new()) };
}

fn desktop() -> PathBuf {
    unsafe {
        let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) else { return PathBuf::from(".") };
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
    }
}

fn find_place() -> Place {
    // Lets the end-to-end test keep its files out of the real Desktop.
    if let Some(p) = std::env::var_os("NONET_CREATE_DIR") {
        return Place { dir: PathBuf::from(p), window: 0 };
    }
    if let Some(h) = crate::wheel::folder_window() {
        if let Some(dir) = explorer::folder_of(h) {
            return Place { dir, window: h.0 as isize };
        }
    }
    Place { dir: desktop(), window: 0 }
}

fn shown(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

/// "main.py" is a file name. "v1.2" and "notes" are not.
fn is_file_name(typed: &str) -> bool {
    let ext = Path::new(typed).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    nonet_core::paths::valid_file_name(typed) && ext.len() <= 8 && ext.starts_with(|c: char| c.is_ascii_alphabetic()) && ext.chars().all(|c| c.is_ascii_alphanumeric())
}

pub fn content(query: &str) -> Content {
    if query.is_empty() {
        let p = find_place();
        PLACE.with(|w| *w.borrow_mut() = p);
    }
    let dir = PLACE.with(|w| w.borrow().dir.clone());
    let typed = query.trim();
    let named = |default: &str| if typed.is_empty() { default.to_string() } else { format!("Named \"{typed}\"") };
    let mut list: Vec<(What, Row)> = Vec::new();
    let mut add = |what: What, icon: IconSpec, title: &str, sub: String| list.push((what, Row { icon, title: title.into(), sub, right: String::new(), removable: false }));
    if is_file_name(typed) {
        add(What::Typed(typed.into()), IconSpec::file(typed, false), typed, "A new file with this name".into());
    }
    add(What::Folder, IconSpec::Glyph(icons::FOLDER), "Folder", named("A new empty folder"));
    add(What::Empty("New text document", "txt"), IconSpec::Glyph(icons::TEXT), "Text document", named("An empty .txt file"));
    add(What::Empty("New note", "md"), IconSpec::Glyph(icons::NOTE), "Markdown file", named("An empty .md file"));
    add(What::Today, IconSpec::Glyph(icons::FOLDER), "Folder for today", "Named with today's date".into());
    for it in crate::app::with(|a| a.cfg.create_items.clone()).unwrap_or_default() {
        let sub = if typed.is_empty() { format!("A new {}", it.file) } else { format!("Named \"{}\"", with_ext(typed, &it.file)) };
        let (icon, name) = (IconSpec::file(&it.file, false), it.name.clone());
        add(What::Custom(it), icon, &name, sub);
    }
    let (whats, rows) = list.into_iter().unzip();
    ROWS.with(|r| *r.borrow_mut() = whats);
    Content {
        title: "Create".into(),
        input: Some("Name it, for example report or main.py".into()),
        rows,
        footer: format!("Goes in {}. Enter creates it there.", shown(&dir)),
        ..Default::default()
    }
}

/// A name that does not exist yet: "name", then "name (2)" and so on.
pub fn free(dir: &Path, stem: &str, ext: Option<&str>) -> PathBuf {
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

fn free_file(dir: &Path, file: &str) -> PathBuf {
    let p = Path::new(file);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string());
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned());
    free(dir, &stem, ext.as_deref())
}

/// What a file with this name starts with when it matches a ready-made template.
fn starter(file: &str) -> Vec<u8> {
    let ext = |f: &str| Path::new(f).extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    templates::TEMPLATES.iter().find(|t| ext(t.file) == ext(file)).map(|t| templates::contents(t.id)).unwrap_or_default()
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(bytes)
}

/// Makes the item for row `idx`. Returns the new path, or a sentence for the user.
pub fn make(idx: usize, typed: &str) -> Result<PathBuf, String> {
    let dir = PLACE.with(|w| w.borrow().dir.clone());
    if !dir.is_dir() {
        return Err("That folder is gone.".into());
    }
    let what = ROWS.with(|r| r.borrow().get(idx).cloned()).ok_or("Nothing to create.")?;
    let name = clean(typed);
    let or = |default: &str| if name.is_empty() { default.to_string() } else { name.clone() };
    let (path, made) = match what {
        What::Folder => {
            let p = free(&dir, &or("New folder"), None);
            (p.clone(), std::fs::create_dir(p))
        }
        What::Today => {
            let p = free(&dir, format!("{} {}", today(), name).trim(), None);
            (p.clone(), std::fs::create_dir(p))
        }
        What::Empty(default, ext) => {
            let p = free(&dir, &or(default), Some(ext));
            (p.clone(), write_new(&p, b""))
        }
        What::Typed(file) => {
            let p = free_file(&dir, &file);
            (p.clone(), write_new(&p, &starter(&file)))
        }
        What::Custom(it) => {
            let p = free_file(&dir, &if name.is_empty() { it.file.trim().to_string() } else { with_ext(&name, &it.file) });
            let from = it.template.trim();
            let made = match from.strip_prefix(templates::PREFIX) {
                Some(id) => write_new(&p, &templates::contents(id)),
                None if from.is_empty() => write_new(&p, b""),
                None => std::fs::copy(from, &p).map(|_| ()),
            };
            (p, made)
        }
    };
    made.map_err(|e| format!("Could not create it: {e}"))?;
    crate::trace!("create {}", path.display());
    Ok(path)
}

/// Points out the new item in the window you are in. With no name typed, it is ready to rename.
pub fn reveal(path: PathBuf, unnamed: bool) {
    if std::env::var_os("NONET_CREATE_DIR").is_some() {
        return;
    }
    match PLACE.with(|p| p.borrow().window) {
        0 => crate::notice("Created on the Desktop", &shown(&path)),
        h => explorer::show_new(HWND(h as *mut _), path, unnamed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_names_get_the_extension() {
        assert_eq!(with_ext("report", "main.py"), "report.py");
        assert_eq!(with_ext("a.txt", "main.py"), "a.txt");
        assert_eq!(with_ext("x", "Makefile"), "x");
    }

    #[test]
    fn typed_file_names_are_recognised() {
        assert!(is_file_name("main.py") && is_file_name("My report.docx"));
        assert!(!is_file_name("v1.2") && !is_file_name("notes") && !is_file_name("a/b.txt") && !is_file_name(".txt"));
        assert!(starter("x.PY").starts_with(b"def main"));
        assert!(starter("x.zzz").is_empty());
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
