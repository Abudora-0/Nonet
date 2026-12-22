//! Quick passwords. The list is encrypted with the Windows data protection key of this user, so
//! the file is useless on another PC or to another account. It is not a full password manager:
//! a program that already runs as this user could ask Windows to decrypt it too.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    #[serde(default)]
    pub user: String,
    pub secret: String,
}

impl Drop for Entry {
    fn drop(&mut self) {
        // Do not leave the text behind in freed memory.
        unsafe { wipe(self.secret.as_bytes_mut()) }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    entry: Vec<Entry>,
}

fn wipe(b: &mut [u8]) {
    for x in b {
        unsafe { std::ptr::write_volatile(x, 0) }
    }
}

pub fn file() -> PathBuf {
    crate::paths::data_dir().join("passwords.bin")
}

const ENTROPY: &[u8] = b"Nonet quick passwords";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 }
}

/// Copies out what Windows allocated, clears it and frees it.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    let s = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
    let v = s.to_vec();
    wipe(s);
    LocalFree(Some(HLOCAL(out.pbData as *mut _)));
    v
}

/// A missing file is an empty list. A file that cannot be read is an error, so that nobody saves over it.
pub fn load_from(path: &Path) -> Result<Vec<Entry>, String> {
    let sealed = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Could not read the passwords: {e}")),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(&blob(&sealed), None, Some(&blob(ENTROPY)), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            .map_err(|_| "Windows could not unlock the passwords. They belong to another account or PC.".to_string())?;
        let mut plain = take(out);
        let book: Option<Book> = std::str::from_utf8(&plain).ok().and_then(|t| toml::from_str(t).ok());
        wipe(&mut plain);
        book.map(|b| b.entry).ok_or_else(|| "The password file is damaged.".to_string())
    }
}

pub fn save_to(path: &Path, entries: &[Entry]) -> Result<(), String> {
    let mut plain = toml::to_string(&Book { entry: entries.to_vec() }).map_err(|e| e.to_string())?.into_bytes();
    let mut out = CRYPT_INTEGER_BLOB::default();
    let sealed = unsafe {
        let r = CryptProtectData(&blob(&plain), w!("Nonet"), Some(&blob(ENTROPY)), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out);
        wipe(&mut plain);
        r.map_err(|_| "Windows could not encrypt the passwords, so nothing was saved.".to_string())?;
        take(out)
    };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, sealed).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Could not save the passwords: {e}"))
}

pub fn load() -> Result<Vec<Entry>, String> {
    load_from(&file())
}

pub fn save(entries: &[Entry]) -> Result<(), String> {
    save_to(&file(), entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_encrypted() {
        let p = std::env::temp_dir().join(format!("nonet-vault-{}.bin", std::process::id()));
        let _ = std::fs::remove_file(&p);
        assert!(load_from(&p).unwrap().is_empty());
        let e = Entry { name: "Wi-Fi".into(), user: "me".into(), secret: "p\"a=s\\s \u{20AC}\n1".into() };
        save_to(&p, std::slice::from_ref(&e)).unwrap();
        let raw = std::fs::read(&p).unwrap();
        assert!(!raw.windows(5).any(|w| w == b"Wi-Fi"));
        assert!(load_from(&p).unwrap() == vec![e]);
        std::fs::write(&p, b"junk").unwrap();
        assert!(load_from(&p).is_err());
        let _ = std::fs::remove_file(&p);
    }
}
