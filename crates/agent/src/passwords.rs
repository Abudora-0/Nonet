//! The Passwords panel. The list is decrypted when the panel opens and dropped when it closes.
//! Passwords are never drawn, logged or put in the clipboard history.

use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use nonet_core::vault::{self, Entry};
use std::cell::RefCell;

thread_local! {
    static LIST: RefCell<Option<Result<Vec<Entry>, String>>> = const { RefCell::new(None) };
    /// Index into the list for each row. None is the row that opens the settings.
    static ROWS: RefCell<Vec<Option<usize>>> = const { RefCell::new(Vec::new()) };
}

pub fn forget() {
    LIST.with(|l| *l.borrow_mut() = None);
}

pub fn content(query: &str) -> Content {
    let q = query.trim().to_lowercase();
    LIST.with(|l| {
        let mut l = l.borrow_mut();
        let list = l.get_or_insert_with(vault::load);
        let mut c = Content { title: "Passwords".into(), input: Some("Find a password".into()), ..Default::default() };
        let mut map = Vec::new();
        match list {
            Ok(list) => {
                for (i, e) in list.iter().enumerate().filter(|(_, e)| q.is_empty() || e.name.to_lowercase().contains(&q) || e.user.to_lowercase().contains(&q)) {
                    let sub = if e.user.is_empty() { "\u{2022}".repeat(8) } else { format!("{}  {}", e.user, "\u{2022}".repeat(8)) };
                    c.rows.push(Row { icon: IconSpec::Glyph(icons::KEY), title: e.name.clone(), sub, right: String::new(), removable: false });
                    map.push(Some(i));
                }
                c.footer = format!("Enter copies for {} seconds. Ctrl+Enter types it for you.", crate::clipboard::SECRET_SECONDS);
            }
            Err(e) => {
                c.footer = e.clone();
                c.footer_error = true;
            }
        }
        if q.is_empty() || c.rows.is_empty() {
            c.rows.push(Row { icon: IconSpec::Glyph(icons::CREATE), title: "Add or change passwords".into(), sub: "Opens Nonet settings".into(), right: String::new(), removable: false });
            map.push(None);
        }
        ROWS.with(|r| *r.borrow_mut() = map);
        c
    })
}

/// The chosen entry, or None for the row that opens the settings.
pub fn entry(row: usize) -> Option<Entry> {
    let i = ROWS.with(|r| r.borrow().get(row).copied()).flatten()?;
    LIST.with(|l| l.borrow().as_ref().and_then(|l| l.as_ref().ok()).and_then(|l| l.get(i).cloned()))
}
