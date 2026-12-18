//! The apps installed on this PC, as Windows lists them in the Start menu. This includes
//! Store apps, which have no .exe path to browse to.

use windows::core::GUID;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN_NORMALDISPLAY,
    SIGDN_DESKTOPABSOLUTEPARSING,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    /// Something `ShellExecute` can start, such as `shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App`.
    pub target: String,
}

fn display(item: &IShellItem, kind: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    unsafe {
        let p = item.GetDisplayName(kind).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// All installed apps, sorted by name. Empty if the shell cannot be asked.
pub fn installed() -> Vec<InstalledApp> {
    let mut out: Vec<InstalledApp> = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder as *const GUID, KF_FLAG_DEFAULT, None) else {
            return out;
        };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut batch: [Option<IShellItem>; 16] = Default::default();
            let mut got = 0u32;
            let _ = en.Next(&mut batch, Some(&mut got));
            if got == 0 {
                break;
            }
            for item in batch.iter().take(got as usize).flatten() {
                let (Some(name), Some(parse)) = (display(item, SIGDN_NORMALDISPLAY), display(item, SIGDN_DESKTOPABSOLUTEPARSING)) else {
                    continue;
                };
                let lower = parse.to_ascii_lowercase();
                let junk = [".chm", ".txt", ".url", ".html", ".htm", ".pdf", ".rtf", ".lnk"];
                if name.trim().is_empty() || junk.iter().any(|j| lower.ends_with(j)) || name.to_ascii_lowercase().starts_with("uninstall") {
                    continue;
                }
                let target = if parse.to_ascii_lowercase().starts_with("shell:") { parse } else { format!("shell:AppsFolder\\{parse}") };
                out.push(InstalledApp { name, target });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_some_apps_with_launchable_targets() {
        let apps = installed();
        assert!(apps.len() > 5, "found {}", apps.len());
        assert!(apps.iter().all(|a| a.target.to_ascii_lowercase().starts_with("shell:")));
    }
}

#[cfg(test)]
mod icon_probe {
    #[test]
    #[ignore]
    fn probe() {
        let apps = super::installed();
        let mut bad = 0;
        for a in &apps {
            let t = std::time::Instant::now();
            let ok = crate::icon::load(crate::config::Kind::App, &a.target, 64).is_some();
            if !ok {
                bad += 1;
                println!("NO ICON {} | {} ({} ms)", a.name, a.target, t.elapsed().as_millis());
            }
        }
        println!("{} of {} without icon", bad, apps.len());
    }

    #[test]
    #[ignore]
    fn probe_threads() {
        let apps = std::sync::Arc::new(super::installed());
        let next = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let bad = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hs: Vec<_> = (0..3)
            .map(|_| {
                let (apps, next, bad) = (apps.clone(), next.clone(), bad.clone());
                std::thread::spawn(move || loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(a) = apps.get(i) else { break };
                    if crate::icon::load(crate::config::Kind::App, &a.target, 64).is_none() {
                        bad.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        println!("NO ICON {} | {}", a.name, a.target);
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        println!("{} without icon (threads)", bad.load(std::sync::atomic::Ordering::SeqCst));
    }
}
