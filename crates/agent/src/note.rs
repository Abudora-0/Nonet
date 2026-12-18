//! Quick note: a small text box whose text is appended to notes.txt in the data folder.

use crate::panel::Content;
use std::cell::RefCell;
use std::io::Write;
use windows::Win32::System::SystemInformation::GetLocalTime;

thread_local! {
    /// Unsaved text survives closing the wheel, so an accidental Esc does not lose it.
    static DRAFT: RefCell<String> = const { RefCell::new(String::new()) };
}

pub fn draft() -> String {
    DRAFT.with(|d| d.borrow().clone())
}

pub fn set_draft(s: &str) {
    DRAFT.with(|d| *d.borrow_mut() = s.to_string());
}

pub fn content(text: &str) -> Content {
    Content {
        title: "Quick note".into(),
        meta: "Saved to notes.txt".into(),
        area: Some(text.to_string()),
        footer: "Enter adds a line. Ctrl+Enter saves. Esc keeps the draft.".into(),
        ..Default::default()
    }
}

/// Appends the note with a time stamp. Returns the file path on success.
pub fn save(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let path = crate::app::with(|a| a.cfg.notes_path()).unwrap_or_else(nonet_core::paths::notes_file);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let t = unsafe { GetLocalTime() };
    let stamp = format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()?;
    writeln!(f, "[{stamp}]\n{text}\n").ok()?;
    set_draft("");
    crate::trace!("note saved");
    Some(path.to_string_lossy().into_owned())
}
