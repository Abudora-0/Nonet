//! The Customize panel: colors and pictures for the folders and shortcuts selected in Explorer.

use crate::explorer;
use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use nonet_core::customize::{self, COLORS};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};

thread_local! {
    static ITEMS: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn can_change(p: &Path) -> bool {
    // A drive has no parent, and its icon cannot be set this way.
    p.parent().is_some() && (p.is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")))
}

/// Looks at what is selected. With nothing selected, the open folder itself counts.
pub fn find() {
    let mut items = Vec::new();
    if let Some(h) = crate::wheel::folder_window() {
        items = explorer::selection(h).into_iter().filter(|p| can_change(p)).collect();
        if items.is_empty() && !explorer::is_desktop(h) {
            items.extend(explorer::folder_of(h).filter(|p| can_change(p)));
        }
    }
    ITEMS.with(|i| *i.borrow_mut() = items);
}

const APPS_ROW: &str = "Change app icons";
const LIBRARY_ROW: &str = "Find in the icon library";

pub fn content() -> Content {
    let items = ITEMS.with(|i| i.borrow().clone());
    let apps = Row { icon: IconSpec::Glyph(icons::APPS), title: APPS_ROW.into(), sub: "Taskbar and Desktop icons, in Nonet settings".into(), right: String::new(), removable: false };
    let Some(first) = items.first() else {
        return Content {
            title: "Customize".into(),
            rows: vec![apps],
            footer: "To color a folder, select it in Explorer first.".into(),
            ..Default::default()
        };
    };
    let name = first.file_stem().filter(|_| !first.is_dir()).or(first.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let meta = if items.len() > 1 { format!("{} selected", items.len()) } else { name };
    let row = |icon, title: &str, sub: &str| Row { icon, title: title.into(), sub: sub.into(), right: String::new(), removable: false };
    let mut rows: Vec<Row> = Vec::new();
    if items.iter().any(|p| customize::is_changed(p)) {
        rows.push(row(IconSpec::Glyph(icons::UNDO), "Put the original icon back", ""));
    }
    rows.push(row(IconSpec::Glyph(icons::SEARCH), LIBRARY_ROW, "Thousands of icons, in Nonet settings"));
    rows.extend(COLORS.iter().map(|c| row(IconSpec::Swatch(c.rgb), c.name, "")));
    rows.push(row(IconSpec::Glyph(icons::IMAGE), "Use a picture", "PNG, JPG, or an icon from a program"));
    rows.push(apps);
    Content { title: "Customize".into(), meta, rows, footer: "Click a color to use it. You can always go back.".into(), ..Default::default() }
}

/// Applies the row called `title`. Returns true when it belongs in the settings window.
pub fn activate(title: &str) -> bool {
    if title == APPS_ROW {
        return true;
    }
    let items = ITEMS.with(|i| i.borrow().clone());
    if title == LIBRARY_ROW {
        if let Some(p) = items.first() {
            let _ = std::fs::write(nonet_core::paths::data_dir().join(customize::WANTED_ITEM), p.to_string_lossy().as_bytes());
        }
        return true;
    }
    let title = title.to_string();
    explorer::on_shell_thread(move || {
        let color = COLORS.iter().find(|c| c.name == title);
        let picture = if color.is_none() && title == "Use a picture" {
            let Some(p) = pick_picture() else { return };
            p
        } else {
            String::new()
        };
        for p in &items {
            let r = match color {
                Some(c) if p.is_dir() => customize::color_folder(p, c),
                Some(c) => customize::color_link(p, c),
                None if picture.is_empty() => customize::restore(p),
                None if p.is_dir() => customize::picture_folder(p, &picture),
                None => customize::picture_link(p, &picture),
            };
            if let Err(e) = r {
                crate::notice("Could not change the icon", &e);
                return;
            }
        }
        crate::trace!("customize done for {}", items.len());
    });
    false
}

fn pick_picture() -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let _ = d.SetTitle(w!("Choose a picture or an icon"));
        let _ = d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures, icons and programs"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.webp;*.ico;*.exe;*.lnk") }]);
        d.Show(None).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        s
    }
}

