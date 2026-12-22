//! Screen time: once a minute, the program in front gets one more minute. Runs only while Stats is
//! on the wheel, and the counts stay in a small file on this PC.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::path::PathBuf;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// No key or mouse move for this long means nobody is there.
const AWAY_MS: u32 = 3 * 60_000;
const DAYS_KEPT: usize = 30;
const SAVE_EVERY: u32 = 5;

#[derive(Clone, Serialize, Deserialize)]
pub struct App {
    pub path: String,
    pub minutes: u32,
}

#[derive(Clone, Serialize, Deserialize)]
struct Day {
    date: String,
    #[serde(default)]
    app: Vec<App>,
}

#[derive(Default, Serialize, Deserialize)]
struct Log {
    #[serde(default)]
    day: Vec<Day>,
}

struct State {
    log: Log,
    unsaved: u32,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn file() -> PathBuf {
    nonet_core::paths::data_dir().join("screen-time.toml")
}

fn date() -> String {
    let t = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        f(s.get_or_insert_with(|| State { log: std::fs::read_to_string(file()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default(), unsaved: 0 }))
    })
}

fn count(log: &mut Log, date: &str, path: &str) {
    if log.day.last().map(|d| d.date.as_str()) != Some(date) {
        log.day.push(Day { date: date.into(), app: Vec::new() });
        let old = log.day.len().saturating_sub(DAYS_KEPT);
        log.day.drain(..old);
    }
    let Some(day) = log.day.last_mut() else { return };
    match day.app.iter_mut().find(|a| a.path.eq_ignore_ascii_case(path)) {
        Some(a) => a.minutes += 1,
        None => day.app.push(App { path: path.into(), minutes: 1 }),
    }
}

fn away() -> bool {
    let mut l = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe { GetLastInputInfo(&mut l).as_bool() && GetTickCount().wrapping_sub(l.dwTime) > AWAY_MS }
}

/// Called once a minute.
pub fn tick() {
    // A film or a game in full screen counts even when nobody touches the PC.
    if away() && !crate::util::fullscreen_busy() {
        return;
    }
    let Some(path) = crate::util::exe_of_window(unsafe { GetForegroundWindow() }) else { return };
    if path.to_ascii_lowercase().ends_with("\\lockapp.exe") {
        return;
    }
    let due = with(|s| {
        count(&mut s.log, &date(), &path);
        s.unsaved += 1;
        s.unsaved >= SAVE_EVERY
    });
    if due {
        save();
    }
}

pub fn save() {
    let loaded = STATE.with(|s| s.borrow().as_ref().is_some_and(|s| s.unsaved > 0));
    if !loaded {
        return;
    }
    with(|s| {
        s.unsaved = 0;
        let path = file();
        let tmp = path.with_extension("tmp");
        if let Ok(text) = toml::to_string(&s.log) {
            let _ = std::fs::create_dir_all(nonet_core::paths::data_dir());
            let _ = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, path));
        }
    });
}

/// Today's programs, the most used first.
pub fn today() -> Vec<App> {
    let mut v = with(|s| s.log.day.last().filter(|d| d.date == date()).map(|d| d.app.clone()).unwrap_or_default());
    v.sort_by(|a, b| b.minutes.cmp(&a.minutes));
    v
}

/// Minutes a day over the full days before today.
pub fn average() -> Option<u32> {
    with(|s| {
        let now = date();
        let days: Vec<u32> = s.log.day.iter().filter(|d| d.date != now).rev().take(7).map(|d| d.app.iter().map(|a| a.minutes).sum()).collect();
        (!days.is_empty()).then(|| days.iter().sum::<u32>() / days.len() as u32)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_add_up_per_day_and_old_days_go() {
        let mut log = Log::default();
        count(&mut log, "2026-01-01", r"C:\a.exe");
        count(&mut log, "2026-01-01", r"c:\A.exe");
        count(&mut log, "2026-01-01", r"C:\b.exe");
        assert_eq!((log.day.len(), log.day[0].app.len(), log.day[0].app[0].minutes), (1, 2, 2));
        for i in 0..40 {
            count(&mut log, &format!("d{i}"), "x");
        }
        assert_eq!(log.day.len(), DAYS_KEPT);
        let back: Log = toml::from_str(&toml::to_string(&log).unwrap()).unwrap();
        assert_eq!(back.day.len(), DAYS_KEPT);
    }
}
